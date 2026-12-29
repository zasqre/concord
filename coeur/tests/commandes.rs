//! Les commandes de l'interface, de bout en bout : vraie couche de commandes, vrai cœur, vrai serveur.

mod commun;
use commun::*;
use concord_coeur::commandes::{Appli, Emetteur};
use concord_coeur::stockage::{Coffre, CoffreMemoire};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Journal = Arc<Mutex<Vec<(String, Value)>>>;

struct Poste2 {
    dossier: std::path::PathBuf,
    coffre: Arc<dyn Coffre>,
}

fn poste() -> Poste2 {
    let p = Poste::nouveau();
    let dossier = p.dossier.clone();
    std::mem::forget(p); // le dossier est nettoyé par le système ; on le garde pour relancer l'appli
    Poste2 { dossier, coffre: Arc::new(CoffreMemoire::default()) }
}

fn appli(p: &Poste2) -> (Appli, Journal) {
    let journal: Journal = Arc::default();
    let j = journal.clone();
    let em: Emetteur = Arc::new(move |nom, v| j.lock().unwrap().push((nom.to_string(), v)));
    (Appli::nouvelle(p.dossier.clone(), p.coffre.clone(), em), journal)
}

async fn attendre(j: &Journal, nom: &str, pred: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..300 {
        if let Some((_, v)) = j.lock().unwrap().iter().find(|(n, v)| n == nom && pred(v)) {
            return v.clone();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("événement {nom} attendu non reçu ; reçu : {:?}", j.lock().unwrap().iter().map(|(n, v)| format!("{n}:{v}")).collect::<Vec<_>>());
}

#[tokio::test]
async fn parcours_complet_par_les_commandes() {
    let m = demarrer().await;
    let (pa, pb) = (poste(), poste());
    let (alice, ja) = appli(&pa);
    let (bob, jb) = appli(&pb);

    let info = alice.executer("info_serveur", json!({"adresse": m.url})).await.unwrap();
    assert_eq!(info["premier_demarrage"], true);
    assert!(alice.executer("session_enregistree", json!({})).await.unwrap().is_null());

    // Avant connexion : tout est refusé proprement.
    let e = alice.executer("moi", json!({})).await.unwrap_err();
    assert_eq!(e.genre, "non_connecte");
    let e = alice.executer("api", json!({"methode": "GET", "chemin": "/moi"})).await.unwrap_err();
    assert_eq!(e.genre, "non_connecte");

    let code = m.code_premier();
    let r = alice
        .executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true}))
        .await
        .unwrap();
    let ida = r["moi"]["id"].as_str().unwrap().to_string();
    assert!(r.get("jeton").is_none() && !r.to_string().contains("jeton"), "le jeton ne doit jamais atteindre l'interface");
    attendre(&ja, "concord-evt", |v| v["type"] == "connecte").await;

    let r = bob
        .executer("inscrire", json!({"adresse": m.url, "pseudo": "bobby", "mot_de_passe": MDP, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true}))
        .await
        .unwrap();
    let idb = r["moi"]["id"].as_str().unwrap().to_string();
    attendre(&jb, "concord-evt", |v| v["type"] == "connecte").await;

    // Communauté + invitation par la commande générique.
    let c = alice.executer("api", json!({"methode": "POST", "chemin": "/communautes", "corps": {"nom": "Maison"}})).await.unwrap();
    let comm = c["communaute"]["id"].as_str().or(c["id"].as_str()).unwrap().to_string();
    let inv = alice
        .executer("api", json!({"methode": "post", "chemin": format!("/communautes/{comm}/invitations"), "corps": {}}))
        .await
        .unwrap();
    let lien = inv["code"].as_str().unwrap().to_string();
    bob.executer("api", json!({"methode": "POST", "chemin": format!("/invitations/{lien}/rejoindre"), "corps": {}})).await.unwrap();

    // Message de salon : Bob le voit arriver en direct.
    let detail = alice.executer("api", json!({"methode": "GET", "chemin": format!("/communautes/{comm}")})).await.unwrap();
    let salon = detail["salons"][0]["id"].as_str().unwrap().to_string();
    alice
        .executer("api", json!({"methode": "POST", "chemin": format!("/salons/{salon}/messages"), "corps": {"texte": "coucou le salon"}}))
        .await
        .unwrap();
    let evt = attendre(&jb, "concord-evt", |v| v["evenement"].get("message_cree").is_some() || v["evenement"].to_string().contains("coucou le salon")).await;
    assert_eq!(evt["type"], "serveur");

    // Message privé chiffré : Bob reçoit un événement `concord-mp` avec le texte déjà déchiffré.
    let env = alice.executer("mp_envoyer", json!({"a": idb, "texte": "psst, c'est secret"})).await.unwrap();
    assert_eq!(env["message"]["texte"], "psst, c'est secret");
    let recu = attendre(&jb, "concord-mp", |v| v["nouveaux"].as_array().is_some_and(|a| !a.is_empty())).await;
    assert_eq!(recu["nouveaux"][0]["texte"], "psst, c'est secret");
    assert_eq!(recu["nouveaux"][0]["conversation"], ida);
    let conv = bob.executer("mp_conversation", json!({"avec": ida})).await.unwrap();
    assert_eq!(conv.as_array().unwrap().len(), 1);
    assert_eq!(bob.executer("mp_conversations", json!({})).await.unwrap(), json!([ida]));
    let code_a = alice.executer("mp_code", json!({"avec": idb})).await.unwrap();
    let code_b = bob.executer("mp_code", json!({"avec": ida})).await.unwrap();
    assert_eq!(code_a["code"], code_b["code"]);
    alice.executer("mp_verifier", json!({"avec": idb, "code": code_a["code"]})).await.unwrap();
    assert_eq!(alice.executer("mp_code", json!({"avec": idb})).await.unwrap()["verifie"], true);

    // Commande temps réel : une frappe sur un salon inconnu renvoie une erreur en événement.
    alice.executer("ws", json!({"t": "frappe", "d": {"salon_id": "0".repeat(32)}})).await.unwrap();
    attendre(&ja, "concord-evt", |v| v["evenement"].to_string().contains("erreur")).await;
    // On ne peut pas se ré-authentifier à la main.
    assert_eq!(alice.executer("ws", json!({"t": "auth", "d": {"jeton": "x", "appareil_id": null}})).await.unwrap_err().genre, "invalide");

    // Appareils.
    let ap = alice.executer("appareils", json!({})).await.unwrap();
    assert_eq!(ap["appareils"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn l_interface_ne_peut_pas_contourner_le_noyau() {
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    for (methode, chemin) in [
        ("GET", "/mp/boite?appareil=abcdefgh"),
        ("POST", "/mp/accuser"),
        ("POST", "/mp/envoyer"),
        ("POST", "/connexion"),
        ("POST", "/inscription"),
        ("POST", "/deconnexion"),
        ("GET", "/ws"),
        ("GET", "/utilisateurs/abc/appareils"),
        ("PUT", "/moi/avatar"),
        ("GET", "/utilisateurs/abc/avatar"),
        ("DELETE", "/communautes/abc/icone"),
        ("GET", "http://evil.example/x"),
        ("GET", "//evil.example/x"),
        ("GET", "/../../etc/passwd"),
        ("GET", "/moi#x"),
        ("TRACE", "/moi"),
        ("CONNECT", "/moi"),
    ] {
        let e = a.executer("api", json!({"methode": methode, "chemin": chemin})).await.unwrap_err();
        assert_eq!(e.genre, "invalide", "{methode} {chemin} : {e:?}");
    }
    assert_eq!(a.executer("commande_inconnue", json!({})).await.unwrap_err().genre, "invalide");
    // Arguments en trop ou de mauvais type : refusés.
    assert_eq!(a.executer("mp_envoyer", json!({"a": "x", "texte": "y", "en_trop": 1})).await.unwrap_err().genre, "invalide");
    assert_eq!(a.executer("mp_envoyer", json!({"a": 5, "texte": "y"})).await.unwrap_err().genre, "invalide");
    // Le chemin « /moi » (permis) fonctionne toujours.
    assert_eq!(a.executer("api", json!({"methode": "GET", "chemin": "/moi"})).await.unwrap()["pseudo"], "alice");
}

#[tokio::test]
async fn reprise_apres_relance_et_deconnexion() {
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    let s = a.executer("session_enregistree", json!({})).await.unwrap();
    assert_eq!(s["pseudo"], "alice");
    assert!(!s.to_string().contains("jeton") && !s.to_string().contains(MDP));
    // Le fichier de session ne contient aucun secret.
    let brut = std::fs::read_to_string(p.dossier.join("session.json")).unwrap();
    assert!(!brut.contains(MDP) && !brut.contains("jeton"), "{brut}");
    drop(a);
    // L'application est relancée : on reprend sans mot de passe.
    let (a2, j2) = appli(&p);
    let r = a2.executer("reprendre", json!({})).await.unwrap();
    assert_eq!(r["moi"]["pseudo"], "alice");
    attendre(&j2, "concord-evt", |v| v["type"] == "connecte").await;
    // Déconnexion : la session est oubliée, plus de reprise possible.
    a2.executer("deconnecter", json!({})).await.unwrap();
    assert!(a2.executer("session_enregistree", json!({})).await.unwrap().is_null());
    assert_eq!(a2.executer("reprendre", json!({})).await.unwrap_err().genre, "non_connecte");
    assert_eq!(a2.executer("moi", json!({})).await.unwrap_err().genre, "non_connecte");
}

#[tokio::test]
async fn supprimer_son_compte_efface_aussi_les_donnees_de_cet_appareil() {
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    // Il y a des données locales (dossier du compte avec la base chiffrée) et une clé dans le coffre.
    let dossiers = |p: &Poste2| -> Vec<String> {
        std::fs::read_dir(&p.dossier)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect()
    };
    assert_eq!(dossiers(&p).len(), 1, "le dossier du compte devrait exister");
    // Mauvais mot de passe : rien n'est effacé.
    let e = a
        .executer("api", json!({"methode": "POST", "chemin": "/moi/suppression", "corps": {"mot_de_passe": "mauvais-mot-de-passe-1", "supprimer_messages": false}}))
        .await;
    assert!(e.is_err());
    assert_eq!(dossiers(&p).len(), 1, "un refus ne doit rien effacer");
    assert_eq!(a.executer("moi", json!({})).await.unwrap()["pseudo"], "alice");
    // Bon mot de passe : le compte, la session et le dossier local disparaissent.
    a.executer("api", json!({"methode": "POST", "chemin": "/moi/suppression", "corps": {"mot_de_passe": MDP, "supprimer_messages": true}}))
        .await
        .unwrap();
    assert!(dossiers(&p).is_empty(), "le dossier local doit être effacé : {:?}", dossiers(&p));
    assert!(a.executer("session_enregistree", json!({})).await.unwrap().is_null());
    assert_eq!(a.executer("moi", json!({})).await.unwrap_err().genre, "non_connecte");
}

#[tokio::test]
async fn session_revoquee_ailleurs_est_signalee_et_oubliee() {
    let m = demarrer().await;
    let (p1, p2) = (poste(), poste());
    let (a1, j1) = appli(&p1);
    let (a2, _) = appli(&p2);
    let code = m.code_premier();
    a1.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    attendre(&j1, "concord-evt", |v| v["type"] == "connecte").await;
    a2.executer("connecter", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP})).await.unwrap();
    a2.executer("api", json!({"methode": "POST", "chemin": "/deconnexion-partout"})).await.unwrap();
    attendre(&j1, "concord-evt", |v| v["type"] == "session_terminee").await;
    // Les appels suivants échouent en 401 ; une relance ne reprend plus la session.
    let e = a1.executer("api", json!({"methode": "GET", "chemin": "/moi"})).await.unwrap_err();
    assert_eq!(e.statut, Some(401));
    drop(a1);
    let (a1b, _) = appli(&p1);
    let e = a1b.executer("reprendre", json!({})).await.unwrap_err();
    assert_eq!(e.statut, Some(401));
    assert!(a1b.executer("session_enregistree", json!({})).await.unwrap().is_null(), "une session refusée est oubliée");
}

#[tokio::test]
async fn erreurs_lisibles_pour_l_interface() {
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let e = a.executer("connecter", json!({"adresse": m.url, "pseudo": "personne", "mot_de_passe": "n'importe-quoi-123"})).await.unwrap_err();
    assert_eq!(e.genre, "serveur");
    assert_eq!(e.statut, Some(401));
    assert!(!e.message.is_empty());
    let e = a.executer("connecter", json!({"adresse": "http://exemple.org", "pseudo": "a", "mot_de_passe": "b"})).await.unwrap_err();
    assert_eq!(e.genre, "invalide");
    let e = a.executer("connecter", json!({"adresse": "http://127.0.0.1:1", "pseudo": "a", "mot_de_passe": "b"})).await.unwrap_err();
    assert_eq!(e.genre, "reseau");
}

fn png_de_test() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&16u32.to_be_bytes());
    v.extend_from_slice(&16u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend(std::iter::repeat_n(0x42u8, 100));
    v
}

#[tokio::test]
async fn photo_de_profil_envoyee_lue_et_retiree_par_les_commandes() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    let moi = a.executer("moi", json!({})).await.unwrap();
    let id = moi["id"].as_str().unwrap().to_string();

    let r = a.executer("image_envoyer", json!({"genre": "avatar", "donnees": b64.encode(png_de_test())})).await.unwrap();
    assert_eq!(r["version"], 1, "{r}");
    let lu = a.executer("image_lire", json!({"genre": "avatar", "id": id})).await.unwrap();
    assert_eq!(lu["genre"], "image/png");
    assert_eq!(b64.decode(lu["donnees"].as_str().unwrap()).unwrap(), png_de_test());
    // Pas de bannière : « introuvable », proprement.
    let e = a.executer("image_lire", json!({"genre": "banniere", "id": id})).await.unwrap_err();
    assert_eq!(e.statut, Some(404), "{e:?}");
    // Refus côté application : vide, ou mal encodé, ou icône sans communauté, ou identifiant piégé.
    for corps in [
        json!({"genre": "avatar", "donnees": ""}),
        json!({"genre": "avatar", "donnees": "pas du base64 !!"}),
        json!({"genre": "icone", "donnees": b64.encode(png_de_test())}),
        json!({"genre": "avatar", "donnees": b64.encode(vec![0u8; 3 * 1024 * 1024])}),
    ] {
        assert_eq!(a.executer("image_envoyer", corps.clone()).await.unwrap_err().genre, "invalide", "{corps}");
    }
    assert_eq!(a.executer("image_lire", json!({"genre": "avatar", "id": "../../etc/passwd"})).await.unwrap_err().genre, "invalide");
    assert_eq!(a.executer("image_lire", json!({"genre": "avatar"})).await.unwrap_err().genre, "invalide");
    assert_eq!(a.executer("image_lire", json!({"genre": "gif", "id": id})).await.unwrap_err().genre, "invalide");
    a.executer("image_retirer", json!({"genre": "avatar"})).await.unwrap();
    assert_eq!(a.executer("image_lire", json!({"genre": "avatar", "id": id})).await.unwrap_err().statut, Some(404));
}

fn contient(octets: &[u8], motif: &[u8]) -> bool {
    octets.windows(motif.len()).any(|f| f == motif)
}

fn tous_les_fichiers(d: &std::path::Path, sortie: &mut Vec<std::path::PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { tous_les_fichiers(&p, sortie) } else { sortie.push(p) }
        }
    }
}

#[tokio::test]
async fn donnees_d_interface_scellees_et_cloisonnees() {
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    // Pas connecté : refusé.
    assert_eq!(a.executer("ui_lire", json!({"nom": "ui_brouillons"})).await.unwrap_err().genre, "non_connecte");
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();

    assert!(a.executer("ui_lire", json!({"nom": "ui_brouillons"})).await.unwrap().is_null(), "rien au départ");
    let secret = "Rendez-vous-secret-au-phare-de-minuit";
    a.executer("ui_ecrire", json!({"nom": "ui_brouillons", "valeur": format!("{{\"mp:x\":\"{secret}\"}}")})).await.unwrap();
    let v = a.executer("ui_lire", json!({"nom": "ui_brouillons"})).await.unwrap();
    assert!(v.as_str().unwrap().contains(secret));
    // Remplacer écrase.
    a.executer("ui_ecrire", json!({"nom": "ui_brouillons", "valeur": format!("{{\"mp:x\":\"{secret}\"}}")})).await.unwrap();

    // Seuls les noms « ui_… » passent : jamais les clés de chiffrement ni le jeton.
    for mauvais in ["jeton", "compte", "ui_", "UI_x", "ui_../x", "ui_a b", "ui_é", &format!("ui_{}", "a".repeat(41)), ""] {
        assert_eq!(a.executer("ui_lire", json!({"nom": mauvais})).await.unwrap_err().genre, "invalide", "lire {mauvais}");
        assert_eq!(a.executer("ui_ecrire", json!({"nom": mauvais, "valeur": "x"})).await.unwrap_err().genre, "invalide", "écrire {mauvais}");
    }
    // Trop gros : refusé. Arguments en trop : refusés.
    let gros = "x".repeat(256 * 1024 + 1);
    assert_eq!(a.executer("ui_ecrire", json!({"nom": "ui_gros", "valeur": gros})).await.unwrap_err().genre, "invalide");
    assert_eq!(a.executer("ui_ecrire", json!({"nom": "ui_a", "valeur": "x", "en_trop": 1})).await.unwrap_err().genre, "invalide");

    // Sur le disque, le texte n'apparaît nulle part en clair (ni dans la base, ni dans son journal WAL).
    let mut fichiers = vec![];
    tous_les_fichiers(&p.dossier, &mut fichiers);
    assert!(!fichiers.is_empty());
    for f in &fichiers {
        let o = std::fs::read(f).unwrap();
        assert!(!contient(&o, secret.as_bytes()), "{f:?} contient le texte en clair");
    }

    // L'application est relancée : la donnée est toujours là.
    drop(a);
    let (a2, _) = appli(&p);
    a2.executer("reprendre", json!({})).await.unwrap();
    assert!(a2.executer("ui_lire", json!({"nom": "ui_brouillons"})).await.unwrap().as_str().unwrap().contains(secret));
}

#[tokio::test]
async fn emojis_de_communaute_envoyes_et_lus_par_les_commandes() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let m = demarrer().await;
    let p = poste();
    let (a, _) = appli(&p);
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();
    let comm = a.executer("api", json!({"methode": "POST", "chemin": "/communautes", "corps": {"nom": "Labo"}})).await.unwrap();
    let cid = comm["communaute"]["id"].as_str().unwrap().to_string();

    let r = a.executer("emoji_envoyer", json!({"communaute": cid, "nom": "chat_ravi", "donnees": b64.encode(png_de_test())})).await.unwrap();
    let eid = r["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    let liste = a.executer("api", json!({"methode": "GET", "chemin": format!("/communautes/{cid}/emojis")})).await.unwrap();
    assert_eq!(liste[0]["nom"], "chat_ravi");
    let lu = a.executer("emoji_lire", json!({"communaute": cid, "id": eid})).await.unwrap();
    assert_eq!(lu["genre"], "image/png");
    assert_eq!(b64.decode(lu["donnees"].as_str().unwrap()).unwrap(), png_de_test());

    // Refus côté application : nom piégé ou trop court, image vide ou trop grosse, mal encodée, identifiant piégé.
    for corps in [
        json!({"communaute": cid, "nom": "../x", "donnees": b64.encode(png_de_test())}),
        json!({"communaute": cid, "nom": "a", "donnees": b64.encode(png_de_test())}),
        json!({"communaute": cid, "nom": "avec espace", "donnees": b64.encode(png_de_test())}),
        json!({"communaute": cid, "nom": "ok_nom", "donnees": ""}),
        json!({"communaute": cid, "nom": "ok_nom", "donnees": "pas du base64 !!"}),
        json!({"communaute": cid, "nom": "ok_nom", "donnees": b64.encode(vec![0u8; 129 * 1024])}),
        json!({"communaute": cid, "donnees": b64.encode(png_de_test())}),
        json!({"communaute": "../..", "nom": "ok_nom", "donnees": b64.encode(png_de_test())}),
    ] {
        assert_eq!(a.executer("emoji_envoyer", corps.clone()).await.unwrap_err().genre, "invalide", "{corps}");
    }
    assert_eq!(a.executer("emoji_lire", json!({"communaute": cid, "id": "../../etc/passwd"})).await.unwrap_err().genre, "invalide");
    assert_eq!(a.executer("emoji_lire", json!({"communaute": cid})).await.unwrap_err().genre, "invalide");
    // Le serveur refuse ce que la page ne devrait de toute façon pas envoyer (ce n'est pas une image).
    let e = a.executer("emoji_envoyer", json!({"communaute": cid, "nom": "pas_image", "donnees": b64.encode(b"hello world, not an image")})).await.unwrap_err();
    assert_eq!(e.statut, Some(400), "{e:?}");
}

/// Garder un fichier fabriqué par la page (enregistrement d'appel, export de messages) : toujours dans « Téléchargements »,
/// nom assaini, jamais d'écrasement ; et lister une conversation entière pour l'exporter.
#[tokio::test]
async fn fichiers_locaux_gardes_dans_telechargements_sans_ecraser() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let m = demarrer().await;
    let p = poste();
    let tele = p.dossier.join("telechargements-local");
    let journal: Journal = Arc::default();
    let j = journal.clone();
    let em: Emetteur = Arc::new(move |nom, v| j.lock().unwrap().push((nom.to_string(), v)));
    let a = Appli::nouvelle(p.dossier.clone(), p.coffre.clone(), em).avec_telechargements(tele.clone());
    let code = m.code_premier();
    a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true})).await.unwrap();

    let r1 = a.executer("enregistrer_local", json!({"nom": "Appel avec bob.webm", "donnees": b64.encode(b"premier")})).await.unwrap();
    let r2 = a.executer("enregistrer_local", json!({"nom": "Appel avec bob.webm", "donnees": b64.encode(b"second")})).await.unwrap();
    let (c1, c2) = (std::path::PathBuf::from(r1["chemin"].as_str().unwrap()), std::path::PathBuf::from(r2["chemin"].as_str().unwrap()));
    assert!(c1.starts_with(&tele) && c2.starts_with(&tele), "{c1:?} {c2:?}");
    assert_ne!(c1, c2, "le deuxième fichier ne doit pas écraser le premier");
    assert_eq!(std::fs::read(&c1).unwrap(), b"premier");
    assert_eq!(std::fs::read(&c2).unwrap(), b"second");

    // Un nom piégé reste dans Téléchargements.
    let r3 = a.executer("enregistrer_local", json!({"nom": "../../evil.txt", "donnees": b64.encode(b"x")})).await.unwrap();
    assert!(std::path::PathBuf::from(r3["chemin"].as_str().unwrap()).starts_with(&tele));
    // Vide, mal encodé, champ inconnu : refusés.
    for corps in [json!({"nom": "a.txt", "donnees": ""}), json!({"nom": "a.txt", "donnees": "%%%"}), json!({"nom": "a.txt", "donnees": b64.encode(b"x"), "dossier": "/tmp"})] {
        assert!(a.executer("enregistrer_local", corps.clone()).await.is_err(), "{corps}");
    }
    // Une conversation vide se liste sans erreur ; un identifiant piégé est refusé.
    let v = a.executer("mp_toutes", json!({"avec": "0123456789abcdef0123456789abcdef"})).await.unwrap();
    assert_eq!(v, json!([]));
    assert!(a.executer("mp_toutes", json!({"avec": "../x"})).await.is_err());
}
