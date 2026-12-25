//! Photos de profil, bannières, icônes de communauté, bots, nouveaux droits.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::{CommandeWs, Evenement};
use reqwest::Method;
use serde_json::json;

fn png(l: u32, h: u32, remplissage: usize) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&l.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend(std::iter::repeat_n(0x5Au8, remplissage));
    v
}

#[tokio::test]
async fn photo_de_profil_envoi_lecture_droits_et_versions() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let mut wb = Ws::ouvrir(&s, &bobby).await;

    assert_eq!(s.get("/moi", &alice).await.1["avatar"], 0);
    let img = png(64, 64, 300);
    let (st, v) = s.octets(Method::PUT, "/moi/avatar", Some(&alice.jeton), img.clone()).await;
    assert_eq!((st, v["version"].as_u64()), (200, Some(1)), "{v}");
    // Bobby (même communauté) est prévenu en direct et voit la nouvelle version partout.
    let ev = wb.attendre(|e| matches!(e, Evenement::ProfilMaj(u) if u.pseudo == "alice")).await;
    assert!(matches!(ev, Evenement::ProfilMaj(u) if u.avatar == 1));
    assert_eq!(s.get(&format!("/utilisateurs/{}", alice.id), &bobby).await.1["avatar"], 1);
    let (_, membres) = s.get(&format!("/communautes/{comm}/membres"), &bobby).await;
    assert_eq!(membres.as_array().unwrap().iter().find(|m| m["utilisateur"]["pseudo"] == "alice").unwrap()["utilisateur"]["avatar"], 1);

    // Lecture : soi-même, un membre de la même communauté ; pas un inconnu, pas sans connexion.
    let (st, h, o) = s.lire_octets(&format!("/utilisateurs/{}/avatar", alice.id), Some(&bobby.jeton)).await;
    assert_eq!((st, o.as_slice()), (200, img.as_slice()));
    assert_eq!(h["content-type"], "image/png");
    assert!(h["content-security-policy"].to_str().unwrap().contains("sandbox"));
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", alice.id), Some(&alice.jeton)).await.0, 200);
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", alice.id), Some(&carol.jeton)).await.0, 404);
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", alice.id), None).await.0, 401);
    // Pas de bannière : 404.
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/banniere", alice.id), Some(&bobby.jeton)).await.0, 404);

    // Chiffrée dans la base : la signature PNG n'y apparaît pas en clair.
    let brut: Vec<u8> = s.e.db.avec(|c| Ok(c.query_row("SELECT chiffre FROM images", [], |r| r.get(0))?)).unwrap();
    assert!(!brut.windows(4).any(|w| w == b"IHDR"));

    // Retrait puis nouvel envoi : le numéro de version ne revient JAMAIS en arrière (sinon le cache montrerait l'ancienne image).
    assert_eq!(s.delete("/moi/avatar", &alice).await.0, 204);
    assert_eq!(s.get("/moi", &alice).await.1["avatar"], 0);
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", alice.id), Some(&bobby.jeton)).await.0, 404);
    let (_, v) = s.octets(Method::PUT, "/moi/avatar", Some(&alice.jeton), png(32, 32, 10)).await;
    assert_eq!(v["version"], 3);
    // Remplacer ne laisse qu'une seule ligne.
    assert_eq!(s.compter("SELECT COUNT(*) FROM images"), 1);

    // Bannière : même chose avec sa propre limite de poids.
    let (st, v) = s.octets(Method::PUT, "/moi/banniere", Some(&alice.jeton), png(1200, 400, 500_000)).await;
    assert_eq!((st, v["version"].as_u64()), (200, Some(1)), "{v}");
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/banniere", alice.id), Some(&bobby.jeton)).await.0, 200);
    // Une photo de profil de plus de 1 Mio est refusée, une bannière de plus de 2 Mio aussi.
    assert_eq!(s.octets(Method::PUT, "/moi/avatar", Some(&alice.jeton), png(64, 64, 1_100_000)).await.0, 413);
    assert_eq!(s.octets(Method::PUT, "/moi/banniere", Some(&alice.jeton), png(64, 64, 2_200_000)).await.0, 413);
}

#[tokio::test]
async fn images_refusees_et_blocage() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let mauvais: Vec<(&str, Vec<u8>)> = vec![
        ("vide", vec![]),
        ("svg", b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec()),
        ("html", b"<html><script>alert(1)</script>".to_vec()),
        ("texte", b"coucou".to_vec()),
        ("géante", png(100_000, 100_000, 10)),
        ("zéro", png(0, 10, 10)),
        ("tronquée", png(10, 10, 0)[..14].to_vec()),
        ("exécutable", b"MZ\x90\x00\x03\x00".to_vec()),
    ];
    for (nom, octets) in mauvais {
        let (st, v) = s.octets(Method::PUT, "/moi/avatar", Some(&alice.jeton), octets).await;
        assert_eq!(st, 400, "{nom} : {v}");
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM images"), 0);
    assert_eq!(s.octets(Method::PUT, "/moi/avatar", None, png(8, 8, 0)).await.0, 401);
    // Si on se bloque, on ne voit plus la photo de l'autre.
    s.octets(Method::PUT, "/moi/avatar", Some(&bobby.jeton), png(8, 8, 0)).await;
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", bobby.id), Some(&alice.jeton)).await.0, 200);
    s.put_vide(&format!("/bloques/{}", bobby.id), &alice).await;
    assert_eq!(s.lire_octets(&format!("/utilisateurs/{}/avatar", bobby.id), Some(&alice.jeton)).await.0, 404);
}

#[tokio::test]
async fn couleur_de_profil() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let (st, v) = s.patch("/moi", &alice, json!({"couleur": "#AA33cc"})).await;
    assert_eq!((st, v["couleur"].as_str()), (200, Some("#aa33cc")));
    for mauvaise in ["rouge", "#12345", "#gggggg", "javascript:alert(1)", "#aa33cc; background:url(x)"] {
        assert_eq!(s.patch("/moi", &alice, json!({"couleur": mauvaise})).await.0, 400, "{mauvaise}");
    }
    assert_eq!(s.patch("/moi", &alice, json!({"couleur": ""})).await.1["couleur"], "");
}

#[tokio::test]
async fn icone_et_description_de_communaute() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/communautes/{comm}/icone");
    // Seuls ceux qui gèrent la communauté changent l'icône.
    assert_eq!(s.octets(Method::PUT, &url, Some(&bobby.jeton), png(32, 32, 0)).await.0, 403);
    let (st, v) = s.octets(Method::PUT, &url, Some(&alice.jeton), png(32, 32, 0)).await;
    assert_eq!((st, v["version"].as_u64()), (200, Some(1)), "{v}");
    assert_eq!(s.get(&format!("/communautes/{comm}"), &bobby).await.1["communaute"]["icone"], 1);
    // Les membres la voient ; un étranger non ; quelqu'un d'invité oui.
    assert_eq!(s.lire_octets(&url, Some(&bobby.jeton)).await.0, 200);
    assert_eq!(s.lire_octets(&url, Some(&carol.jeton)).await.0, 404);
    s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": carol.id})).await;
    assert_eq!(s.lire_octets(&url, Some(&carol.jeton)).await.0, 200);
    // Description : texte propre, 300 caractères au plus.
    let (st, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"description": "Notre coin tranquille"})).await;
    assert_eq!((st, v["description"].as_str()), (200, Some("Notre coin tranquille")));
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"description": "x".repeat(301)})).await.0, 400);
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &bobby, json!({"description": "pirate"})).await.0, 403);
    assert_eq!(s.delete(&url, &alice).await.0, 204);
    assert_eq!(s.get(&format!("/communautes/{comm}"), &bobby).await.1["communaute"]["icone"], 0);
}

#[tokio::test]
async fn role_d_arrivee_les_regles_de_son_choix() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    let defaut = s.role_defaut(&alice, &comm).await;
    let modo = s.role(&alice, &comm, "Modo", EXCLURE).await;
    let (st, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"role_arrivee": defaut})).await;
    assert_eq!(st, 400, "« tout le monde » ne peut pas être le rôle d'arrivée : {v}");
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"role_arrivee": concord_serveur::util::nouvel_id()})).await.0, 400);
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &bobby, json!({"role_arrivee": modo})).await.0, 404);
    let (st, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"role_arrivee": modo})).await;
    assert_eq!((st, v["role_arrivee_id"].as_str()), (200, Some(modo.as_str())));
    // Le rôle d'arrivée est donné à ceux qui rejoignent après.
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let (_, membres) = s.get(&format!("/communautes/{comm}/membres"), &alice).await;
    assert!(membres.to_string().contains(&modo));
    // « Aucun » le retire.
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"role_arrivee": ""})).await.1["role_arrivee_id"], json!(null));
}

#[tokio::test]
async fn nouveaux_droits_joindre_des_fichiers_et_surnom() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    assert_eq!(s.televerser(&salon, &bobby, "a.png", png(8, 8, 0)).await.0, 201);
    // Retirer « joindre des fichiers » à tout le monde dans CE salon : l'envoi est refusé, l'écriture reste permise.
    let defaut = s.role_defaut(&alice, &comm).await;
    let (st, v) = s.put(&format!("/salons/{salon}/droits/role/{defaut}"), &alice, json!({"autoriser": 0, "refuser": JOINDRE_FICHIERS})).await;
    assert_eq!(st, 204, "{v}");
    assert_eq!(s.televerser(&salon, &bobby, "b.png", png(8, 8, 0)).await.0, 403);
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &bobby, json!({"texte": "toujours là"})).await.0, 201);
    // Surnom : le droit se retire au niveau de la communauté.
    assert_eq!(s.patch(&format!("/communautes/{comm}/membres/{}", bobby.id), &bobby, json!({"surnom": "Bob"})).await.0, 200);
    let (st, _) = s.patch(&format!("/communautes/{comm}/roles/{defaut}"), &alice, json!({"permissions": DEFAUT & !CHANGER_SURNOM})).await;
    assert_eq!(st, 200);
    assert_eq!(s.patch(&format!("/communautes/{comm}/membres/{}", bobby.id), &bobby, json!({"surnom": "Robert"})).await.0, 403);
    // Des bits inconnus restent refusés.
    assert_eq!(s.patch(&format!("/communautes/{comm}/roles/{defaut}"), &alice, json!({"permissions": 1u64 << 22})).await.0, 400);
}

#[tokio::test]
async fn bots_creation_jeton_actions_limites_et_suppression() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    let (autre, _) = s.communaute(&alice, "Autre").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/communautes/{comm}/bots");

    // Il faut le droit « gérer les bots ».
    assert_eq!(s.post(&url, &bobby, json!({"nom": "robot"})).await.0, 403);
    assert_eq!(s.get(&url, &bobby).await.0, 403);
    for (mauvais, raison) in [("a", "trop court"), ("nom avec espaces", "espaces"), ("admin", "réservé"), ("é-accent", "accent")] {
        assert_eq!(s.post(&url, &alice, json!({"nom": mauvais})).await.0, 400, "{raison}");
    }
    assert_eq!(s.post(&url, &alice, json!({"nom": "bobby"})).await.0, 409, "pseudo déjà pris par une personne");

    let (st, b) = s.post(&url, &alice, json!({"nom": "robot-meteo", "description": "Donne la météo"})).await;
    assert_eq!(st, 201, "{b}");
    assert_eq!(b["bot"]["utilisateur"]["bot"], true);
    assert_eq!(b["bot"]["description"], "Donne la météo");
    let jeton = b["jeton"].as_str().unwrap().to_string();
    let bid = b["bot"]["utilisateur"]["id"].as_str().unwrap().to_string();
    let robot = U { id: bid.clone(), pseudo: "robot-meteo".into(), jeton: jeton.clone(), secours: String::new() };
    assert_eq!(s.post(&url, &alice, json!({"nom": "robot-meteo"})).await.0, 409);
    // La liste ne remontre jamais le jeton.
    let (_, l) = s.get(&url, &alice).await;
    assert_eq!(l.as_array().unwrap().len(), 1);
    assert!(!l.to_string().contains(&jeton));

    // Il est membre, et ses droits sont ceux de ses rôles : il écrit comme tout le monde.
    let (_, membres) = s.get(&format!("/communautes/{comm}/membres"), &alice).await;
    assert!(membres.as_array().unwrap().iter().any(|m| m["utilisateur"]["bot"] == true));
    let (st, m) = s.post(&format!("/salons/{salon}/messages"), &robot, json!({"texte": "Il fait beau"})).await;
    assert_eq!(st, 201, "{m}");
    assert_eq!(s.get("/moi", &robot).await.1["pseudo"], "robot-meteo");
    // Mais jamais de privilèges en plus : pas d'accès aux réglages, aux bots, ni à une autre communauté.
    assert_eq!(s.post(&format!("/communautes/{comm}/roles"), &robot, json!({"nom": "x"})).await.0, 403);
    assert_eq!(s.get(&url, &robot).await.0, 403);
    assert_eq!(s.get(&format!("/communautes/{autre}"), &robot).await.0, 404);
    // Ce qui est réservé aux personnes lui est refusé.
    assert_eq!(s.post("/communautes", &robot, json!({"nom": "Mienne"})).await.0, 403);
    assert_eq!(s.post(&format!("/communautes/{comm}/invitations"), &alice, json!({})).await.0, 201);
    let code = s.get(&format!("/communautes/{comm}/invitations"), &alice).await.1[0]["code"].as_str().unwrap().to_string();
    assert_eq!(s.post(&format!("/invitations/{code}/rejoindre"), &robot, json!({})).await.0, 403);
    assert_eq!(s.get("/mp/boite?appareil=robot-mac-01", &robot).await.0, 403);
    assert_eq!(s.patch("/moi", &robot, json!({"apropos": "pirate"})).await.0, 403);
    assert_eq!(s.put_vide(&format!("/contacts/{}", alice.id), &robot).await.0, 403);
    assert_eq!(s.get("/personnes?q=a", &robot).await.0, 403);
    // On ne peut pas l'inviter, le contacter, ni le trouver comme une personne.
    assert_eq!(s.post(&format!("/communautes/{autre}/inviter"), &alice, json!({"utilisateur_id": bid})).await.0, 404);
    assert_eq!(s.put_vide(&format!("/contacts/{bid}"), &alice).await.0, 404);
    assert!(s.get("/personnes?q=robot-meteo", &alice).await.1.as_array().unwrap().is_empty());
    // Il ne se connecte pas avec un mot de passe : aucun ne marche.
    for mdp in [MDP, "!", ""] {
        assert_eq!(s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "robot-meteo", "mot_de_passe": mdp}))).await.0, 401);
    }
    // Pas de vocal ni d'appel par le temps réel.
    let mut w = Ws::ouvrir(&s, &robot).await;
    w.envoyer(CommandeWs::AppelInviter { a: alice.id.clone() }).await;
    w.attendre(|e| matches!(e, Evenement::Erreur { code, .. } if code == "interdit")).await;

    // Son jeton ne s'use pas avec le temps (une personne, elle, perdrait sa session après 90 jours).
    let tres_vieux = concord_serveur::util::maintenant_ms() - 400 * 24 * 3600 * 1000;
    s.e.db.avec(|c| Ok(c.execute("UPDATE sessions SET cree_le = ?1, expire_le = ?2, derniere_activite = ?1 WHERE utilisateur_id = ?3", rusqlite::params![tres_vieux, tres_vieux + 1000, bid])?)).unwrap();
    assert_eq!(s.get("/moi", &robot).await.0, 200);
    s.e.db.avec(|c| Ok(c.execute("UPDATE sessions SET cree_le = ?1, expire_le = ?2, derniere_activite = ?1 WHERE utilisateur_id = ?3", rusqlite::params![tres_vieux, tres_vieux + 1000, alice.id])?)).unwrap();
    assert_eq!(s.get("/moi", &alice).await.0, 401);

    // Réinitialiser : l'ancien jeton meurt tout de suite, le nouveau marche.
    assert_eq!(s.post(&format!("{url}/{bid}/jeton"), &bobby, json!({})).await.0, 403);
    let alice = s.connecter("alice").await;
    let (st, r) = s.post(&format!("{url}/{bid}/jeton"), &alice, json!({})).await;
    assert_eq!(st, 200, "{r}");
    let nouveau = r["jeton"].as_str().unwrap().to_string();
    assert_ne!(nouveau, jeton);
    assert_eq!(s.get("/moi", &robot).await.0, 401);
    let robot2 = U { jeton: nouveau, ..robot.clone() };
    assert_eq!(s.get("/moi", &robot2).await.0, 200);
    // Un bot d'une autre communauté est introuvable depuis celle-ci.
    assert_eq!(s.post(&format!("/communautes/{autre}/bots/{bid}/jeton"), &alice, json!({})).await.0, 404);
    assert_eq!(s.delete(&format!("/communautes/{autre}/bots/{bid}"), &alice).await.0, 404);

    // Suppression : plus de compte, plus de session, ses messages restent sans nom.
    assert_eq!(s.delete(&format!("{url}/{bid}"), &alice).await.0, 204);
    assert_eq!(s.get("/moi", &robot2).await.0, 401);
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots"), 0);
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM utilisateurs WHERE id = '{bid}'")), 0);
    let (_, msgs) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    assert!(msgs.to_string().contains("Il fait beau"));
}

#[tokio::test]
async fn un_bot_recoit_les_evenements_de_sa_communaute_et_le_nombre_de_bots_est_limite() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    let (_, b) = s.post(&format!("/communautes/{comm}/bots"), &alice, json!({"nom": "ecouteur"})).await;
    let robot = U { id: b["bot"]["utilisateur"]["id"].as_str().unwrap().into(), pseudo: "ecouteur".into(), jeton: b["jeton"].as_str().unwrap().into(), secours: String::new() };
    let mut w = Ws::ouvrir(&s, &robot).await;
    s.message(&alice, &salon, "salut le bot").await;
    let ev = w.attendre(|e| matches!(e, Evenement::MessageCree(_))).await;
    assert!(matches!(ev, Evenement::MessageCree(m) if m.texte == "salut le bot"));
    for i in 1..concord_protocole::limites::BOTS_PAR_COMMUNAUTE {
        assert_eq!(s.post(&format!("/communautes/{comm}/bots"), &alice, json!({"nom": format!("robot{i:02}")})).await.0, 201);
    }
    assert_eq!(s.post(&format!("/communautes/{comm}/bots"), &alice, json!({"nom": "de-trop"})).await.0, 409);
}
