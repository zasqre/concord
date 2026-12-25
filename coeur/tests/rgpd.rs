//! RGPD côté client, de bout en bout : politique, âge, code de secours, fichiers, export des données.

mod commun;
use base64::Engine;
use commun::*;
use concord_coeur::commandes::{Appli, Emetteur};
use concord_coeur::stockage::{Coffre, CoffreMemoire};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

fn b64(o: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(o)
}

struct Poste2 {
    dossier: PathBuf,
    telechargements: PathBuf,
    coffre: Arc<dyn Coffre>,
}

fn poste() -> Poste2 {
    let p = Poste::nouveau();
    let dossier = p.dossier.clone();
    std::mem::forget(p);
    let telechargements = dossier.join("telechargements-test");
    Poste2 { dossier: dossier.join("reseau"), telechargements, coffre: Arc::new(CoffreMemoire::default()) }
}

fn appli(p: &Poste2) -> Appli {
    let em: Emetteur = Arc::new(|_, _| {});
    Appli::nouvelle(p.dossier.clone(), p.coffre.clone(), em).avec_telechargements(p.telechargements.clone())
}

async fn inscrire(a: &Appli, m: &Monde, pseudo: &str) -> Value {
    let code = m.code_premier();
    a.executer(
        "inscrire",
        json!({"adresse": m.url, "pseudo": pseudo, "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": true}),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn la_politique_se_lit_avant_de_s_inscrire_et_l_inscription_la_demande() {
    let m = demarrer().await;
    let p = poste();
    let a = appli(&p);
    // Lisible sans compte.
    let pol = a.executer("politique", json!({"adresse": m.url})).await.unwrap();
    assert_eq!(pol["version"], concord_protocole::VERSION_POLITIQUE);
    assert!(pol["texte"].as_str().unwrap().contains("Tes droits"), "{pol}");
    // Sans accepter la politique : l'interface ne peut même pas envoyer la demande.
    let e = a.executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP})).await.unwrap_err();
    assert_eq!(e.genre, "invalide");
    // Âge non confirmé : le serveur refuse.
    let code = m.code_premier();
    let e = a
        .executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": concord_protocole::VERSION_POLITIQUE, "age_confirme": false}))
        .await
        .unwrap_err();
    assert_eq!((e.statut, e.code.as_deref()), (Some(400), Some("invalide")), "{e:?}");
    assert!(e.message.contains("15 ans"), "{e:?}");
    // Mauvaise version de politique : refusé aussi.
    let e = a
        .executer("inscrire", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP, "code_invitation": code, "politique_acceptee": 0, "age_confirme": true}))
        .await
        .unwrap_err();
    assert_eq!((e.statut, e.code.as_deref()), (Some(400), Some("invalide")), "{e:?}");
}

#[tokio::test]
async fn mot_de_passe_oublie_le_code_de_secours_rend_l_acces() {
    let m = demarrer().await;
    let p = poste();
    let a = appli(&p);
    let r = inscrire(&a, &m, "alice").await;
    let code1 = r["code_secours"].as_str().expect("un code de secours à l'inscription").to_string();
    assert_eq!(code1.len(), 24, "XXXX-XXXX-XXXX-XXXX-XXXX : {code1}");
    assert!(!r.to_string().contains("jeton"));
    // Une connexion normale ne redonne jamais de code.
    let p2 = poste();
    let b = appli(&p2);
    let r = b.executer("connecter", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP})).await.unwrap();
    assert!(r["code_secours"].is_null());
    b.executer("deconnecter", json!({})).await.unwrap();

    // Mauvais code : refusé, et le message ne dit pas si le pseudo existe.
    let e1 = b
        .executer("recuperer", json!({"adresse": m.url, "pseudo": "alice", "code_secours": "AAAA-AAAA-AAAA-AAAA-AAAA", "nouveau_mot_de_passe": "nouveau-mot-de-passe-99"}))
        .await
        .unwrap_err();
    let e2 = b
        .executer("recuperer", json!({"adresse": m.url, "pseudo": "inconnu", "code_secours": "AAAA-AAAA-AAAA-AAAA-AAAA", "nouveau_mot_de_passe": "nouveau-mot-de-passe-99"}))
        .await
        .unwrap_err();
    assert_eq!(e1.message, e2.message, "pseudo inconnu et mauvais code doivent se ressembler");

    // Bon code : nouveau mot de passe, nouveau code, l'ancien mot de passe ne marche plus.
    let r = b
        .executer("recuperer", json!({"adresse": m.url, "pseudo": "alice", "code_secours": code1, "nouveau_mot_de_passe": "nouveau-mot-de-passe-99"}))
        .await
        .unwrap();
    let code2 = r["code_secours"].as_str().expect("nouveau code").to_string();
    assert_ne!(code1, code2);
    assert_eq!(b.executer("moi", json!({})).await.unwrap()["pseudo"], "alice");
    b.executer("deconnecter", json!({})).await.unwrap();
    let e = b.executer("connecter", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": MDP})).await.unwrap_err();
    assert_eq!(e.statut, Some(401), "{e:?}");
    b.executer("connecter", json!({"adresse": m.url, "pseudo": "alice", "mot_de_passe": "nouveau-mot-de-passe-99"})).await.unwrap();
    // Un code ne sert qu'une fois.
    let e = b
        .executer("recuperer", json!({"adresse": m.url, "pseudo": "alice", "code_secours": code1, "nouveau_mot_de_passe": "encore-un-autre-mdp-77"}))
        .await
        .unwrap_err();
    assert!(e.message.contains("incorrect"), "{e:?}");
}

#[tokio::test]
async fn fichiers_envoi_affichage_enregistrement_sans_ecrasement() {
    let m = demarrer().await;
    let p = poste();
    let a = appli(&p);
    inscrire(&a, &m, "alice").await;
    let c = a.executer("api", json!({"methode": "POST", "chemin": "/communautes", "corps": {"nom": "Maison"}})).await.unwrap();
    let comm = c["communaute"]["id"].as_str().or(c["id"].as_str()).unwrap().to_string();
    let detail = a.executer("api", json!({"methode": "GET", "chemin": format!("/communautes/{comm}")})).await.unwrap();
    let salon = detail["salons"][0]["id"].as_str().unwrap().to_string();

    // Un petit PNG (en-tête valide).
    let png: Vec<u8> = [&[0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], &[7u8; 64][..]].concat();
    let f = a.executer("fichier_envoyer", json!({"salon": salon, "nom": "../../chat.png", "donnees": b64(&png)})).await.unwrap();
    assert_eq!(f["genre"], "image/png");
    assert!(!f["nom"].as_str().unwrap().contains(".."), "{f}");
    let id = f["id"].as_str().unwrap().to_string();

    // On l'attache à un message (texte vide permis avec un fichier).
    let msg = a
        .executer("api", json!({"methode": "POST", "chemin": format!("/salons/{salon}/messages"), "corps": {"texte": "", "fichiers": [id]}}))
        .await
        .unwrap();
    assert_eq!(msg["fichiers"][0]["id"], id.as_str());

    // Affichage : contenu et type.
    let d = a.executer("fichier_telecharger", json!({"id": id})).await.unwrap();
    assert_eq!(d["genre"], "image/png");
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(d["donnees"].as_str().unwrap()).unwrap(), png);

    // Enregistrement : dans « Téléchargements », deux fois de suite sans écraser.
    let r1 = a.executer("fichier_enregistrer", json!({"id": id, "nom": "../../evil/chat.png"})).await.unwrap();
    let r2 = a.executer("fichier_enregistrer", json!({"id": id, "nom": "chat.png"})).await.unwrap();
    let (c1, c2) = (PathBuf::from(r1["chemin"].as_str().unwrap()), PathBuf::from(r2["chemin"].as_str().unwrap()));
    assert_ne!(c1, c2);
    assert!(c1.starts_with(&p.telechargements) && c2.starts_with(&p.telechargements), "{c1:?} {c2:?}");
    assert_eq!(std::fs::read(&c1).unwrap(), png);
    assert_eq!(std::fs::read(&c2).unwrap(), png);

    // Mauvaises entrées : base64 invalide, identifiant non conforme (pas d'injection de chemin).
    assert_eq!(a.executer("fichier_envoyer", json!({"salon": salon, "nom": "x", "donnees": "%%%"})).await.unwrap_err().genre, "invalide");
    assert!(a.executer("fichier_telecharger", json!({"id": "../moi"})).await.is_err());
    // La commande générique ne peut pas faire ces appels à la place.
    for (methode, chemin) in [("GET", format!("/fichiers/{id}")), ("POST", format!("/salons/{salon}/fichiers?nom=x")), ("GET", "/moi/export".to_string())] {
        let e = a.executer("api", json!({"methode": methode, "chemin": chemin})).await.unwrap_err();
        assert_eq!(e.genre, "invalide", "{methode} {chemin} : {e:?}");
    }
}

#[tokio::test]
async fn l_export_contient_tout_et_aucun_secret() {
    let m = demarrer().await;
    let (pa, pb) = (poste(), poste());
    let (alice, bob) = (appli(&pa), appli(&pb));
    let r = inscrire(&alice, &m, "alice").await;
    let ida = r["moi"]["id"].as_str().unwrap().to_string();
    let r = inscrire(&bob, &m, "bobby").await;
    let idb = r["moi"]["id"].as_str().unwrap().to_string();

    let c = alice.executer("api", json!({"methode": "POST", "chemin": "/communautes", "corps": {"nom": "Maison"}})).await.unwrap();
    let comm = c["communaute"]["id"].as_str().or(c["id"].as_str()).unwrap().to_string();
    let inv = alice.executer("api", json!({"methode": "POST", "chemin": format!("/communautes/{comm}/invitations"), "corps": {}})).await.unwrap();
    bob.executer("api", json!({"methode": "POST", "chemin": format!("/invitations/{}/rejoindre", inv["code"].as_str().unwrap()), "corps": {}})).await.unwrap();
    let detail = alice.executer("api", json!({"methode": "GET", "chemin": format!("/communautes/{comm}")})).await.unwrap();
    let salon = detail["salons"][0]["id"].as_str().unwrap().to_string();

    alice
        .executer("api", json!({"methode": "POST", "chemin": format!("/salons/{salon}/messages"), "corps": {"texte": "message-public-d-alice"}}))
        .await
        .unwrap();
    let f = alice.executer("fichier_envoyer", json!({"salon": salon, "nom": "note.txt", "donnees": b64(b"contenu du fichier")})).await.unwrap();
    alice
        .executer("api", json!({"methode": "POST", "chemin": format!("/salons/{salon}/messages"), "corps": {"texte": "avec fichier", "fichiers": [f["id"]]}}))
        .await
        .unwrap();
    // Un message privé chiffré de bout en bout : seul l'appareil d'Alice le garde en clair.
    alice.executer("mp_envoyer", json!({"a": idb, "texte": "secret-prive-d-alice"})).await.unwrap();
    bob.executer("mp_relever", json!({})).await.unwrap();
    let _ = ida;

    let res = alice.executer("exporter_donnees", json!({})).await.unwrap();
    assert!(res["nb_messages"].as_u64().unwrap() >= 2, "{res}");
    assert_eq!(res["nb_messages_prives"], 1, "{res}");
    assert_eq!(res["nb_fichiers"], 1, "{res}");
    assert_eq!(res["fichiers_manquants"], 0, "{res}");

    let dossier = PathBuf::from(res["dossier"].as_str().unwrap());
    assert!(dossier.starts_with(&pa.telechargements), "l'export doit rester dans Téléchargements : {dossier:?}");
    let serveur = std::fs::read_to_string(dossier.join("serveur.json")).unwrap();
    let prives = std::fs::read_to_string(dossier.join("messages-prives.json")).unwrap();
    assert!(serveur.contains("message-public-d-alice") && serveur.contains("avec fichier"));
    assert!(prives.contains("secret-prive-d-alice"), "les messages privés de cet appareil doivent être exportés");
    assert!(!serveur.contains("secret-prive-d-alice"), "le serveur ne connaît pas les messages privés");
    assert!(dossier.join("LISEZMOI.txt").exists());
    let fichiers: Vec<_> = std::fs::read_dir(dossier.join("fichiers")).unwrap().filter_map(|e| e.ok()).collect();
    assert_eq!(fichiers.len(), 1);
    assert_eq!(std::fs::read(fichiers[0].path()).unwrap(), b"contenu du fichier");
    // Aucun secret nulle part dans le dossier exporté.
    for entree in walk(&dossier) {
        let t = String::from_utf8_lossy(&std::fs::read(&entree).unwrap()).to_string();
        for interdit in [MDP, "mot_de_passe_hash", "argon2", "code_secours_hash", "jeton"] {
            assert!(!t.contains(interdit), "{interdit} trouvé dans {entree:?}");
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dossier).unwrap().permissions().mode() & 0o077, 0, "dossier d'export privé");
    }
}

fn walk(d: &std::path::Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).unwrap().filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}
