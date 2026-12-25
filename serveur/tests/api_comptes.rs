//! Comptes, sessions, mots de passe, force brute.
mod commun;
use commun::*;
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn le_premier_compte_exige_le_code_de_demarrage_et_devient_proprietaire() {
    let s = demarrer().await;
    let (st, v) = s.req(Method::GET, "/info", None, None).await;
    assert_eq!(st, 200);
    assert_eq!(v["premier_demarrage"], true);
    // Sans code, ou avec un faux code : refusé (personne ne peut « voler » un serveur neuf).
    for corps in [json!({"pseudo":"alice","mot_de_passe":MDP}), json!({"pseudo":"alice","mot_de_passe":MDP,"code_invitation":"FAUX-FAUX-FAUX"})] {
        let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(corps))).await;
        assert_eq!(st, 400);
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs"), 0);
    s.inscrire("alice").await;
    assert_eq!(s.compter("SELECT proprietaire_instance FROM utilisateurs WHERE pseudo = 'alice'"), 1);
    let (_, v) = s.req(Method::GET, "/info", None, None).await;
    assert_eq!(v["premier_demarrage"], false);
}

#[tokio::test]
async fn inscription_sur_invitation_seulement() {
    let s = demarrer_avec(|c| c.inscription_ouverte = false).await;
    let alice = s.inscrire("alice").await;
    // Sans invitation : refusé.
    let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"bob","mot_de_passe":MDP})))).await;
    assert_eq!(st, 400);
    // Seul le propriétaire du serveur crée des invitations.
    let (st, v) = s.post("/invitations-serveur", &alice, json!({"utilisations": 1})).await;
    assert_eq!(st, 201, "{v}");
    let code = v["code"].as_str().unwrap().to_string();
    let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"bob","mot_de_passe":MDP,"code_invitation":code})))).await;
    assert_eq!(st, 201);
    // Le code n'a servi qu'une fois.
    let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"carl","mot_de_passe":MDP,"code_invitation":code})))).await;
    assert_eq!(st, 400);
    // Bob n'est pas propriétaire : il ne peut pas inviter.
    let bob = s.connecter("bob").await;
    let (st, _) = s.post("/invitations-serveur", &bob, json!({})).await;
    assert_eq!(st, 403);
    // Les codes ne sont pas stockés en clair.
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM invitations_instance WHERE code_hash = '{code}'")), 0);
}

#[tokio::test]
async fn pseudos_et_mots_de_passe_refuses() {
    let s = demarrer().await;
    s.inscrire("alice").await;
    let mauvais_pseudos = ["ab", "a b c d", "élodie", "ali\u{200b}ce", "аlice" /* a cyrillique */, "admin", "x".repeat(25).as_str().to_string().leak() as &str, "alice", "ALICE"];
    for p in mauvais_pseudos {
        let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":p,"mot_de_passe":MDP})))).await;
        assert!(st == 400 || st == 409, "pseudo {p:?} accepté ({st})");
    }
    for mdp in ["court", "1234567890", "aaaaaaaaaaaa", "bobbybobbybobby"] {
        let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"bobby","mot_de_passe":mdp})))).await;
        assert_eq!(st, 400, "mot de passe {mdp:?} accepté");
    }
    // Le mot de passe ne doit pas être stocké en clair, mais en Argon2id.
    let h: String = s.e.db.avec(|c| Ok(c.query_row("SELECT mdp_hash FROM utilisateurs LIMIT 1", [], |r| r.get(0))?)).unwrap();
    assert!(h.starts_with("$argon2id$"), "{h}");
    assert!(!h.contains(MDP));
}

#[tokio::test]
async fn connexion_sans_fuite_sur_les_pseudos_existants() {
    let s = demarrer().await;
    s.inscrire("alice").await;
    let (s1, v1) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":"alice","mot_de_passe":"mauvais-mot-de-passe"}))).await;
    let (s2, v2) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":"personne","mot_de_passe":"mauvais-mot-de-passe"}))).await;
    assert_eq!((s1, &v1), (s2, &v2), "la réponse doit être identique");
    assert_eq!(s1, 401);
}

#[tokio::test]
async fn sessions_jetons_et_deconnexion() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    // Rien sans jeton, ou avec un faux jeton.
    assert_eq!(s.req(Method::GET, "/moi", None, None).await.0, 401);
    assert_eq!(s.req(Method::GET, "/moi", Some("pas-un-jeton"), None).await.0, 401);
    assert_eq!(s.req(Method::GET, "/moi", Some(&"A".repeat(43)), None).await.0, 401);
    assert_eq!(s.req(Method::GET, "/moi", Some(&"A".repeat(5000)), None).await.0, 401);
    assert_eq!(s.get("/moi", &a).await.0, 200);
    // Seule l'empreinte du jeton est gardée : lire la base ne permet pas de se connecter.
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM sessions WHERE jeton_hash = '{}'", a.jeton)), 0);
    // Déconnexion : le jeton ne marche plus.
    assert_eq!(s.post("/deconnexion", &a, json!({})).await.0, 204);
    assert_eq!(s.get("/moi", &a).await.0, 401);
    // Un nouveau jeton à chaque connexion.
    let b = s.connecter("alice").await;
    assert_ne!(a.jeton, b.jeton);
    // Expiration : on fait vieillir la session dans la base.
    s.e.db.avec(|c| { c.execute("UPDATE sessions SET expire_le = 1", [])?; Ok(()) }).unwrap();
    assert_eq!(s.get("/moi", &b).await.0, 401);
}

#[tokio::test]
async fn changer_le_mot_de_passe_ferme_les_autres_sessions() {
    let s = demarrer().await;
    let a1 = s.inscrire("alice").await;
    let a2 = s.connecter("alice").await;
    // Mauvais ancien mot de passe.
    let (st, _) = s.put("/mot-de-passe", &a1, json!({"ancien":"faux-faux-faux-faux","nouveau":"un-autre-mot-de-passe-9"})).await;
    assert_eq!(st, 403);
    let (st, _) = s.put("/mot-de-passe", &a1, json!({"ancien":MDP,"nouveau":"un-autre-mot-de-passe-9"})).await;
    assert_eq!(st, 204);
    assert_eq!(s.get("/moi", &a1).await.0, 200, "la session qui a changé le mot de passe reste ouverte");
    assert_eq!(s.get("/moi", &a2).await.0, 401, "les autres sont fermées");
    let (st, _) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":"alice","mot_de_passe":MDP}))).await;
    assert_eq!(st, 401);
}

#[tokio::test]
async fn force_brute_bloquee_meme_avec_le_bon_mot_de_passe() {
    let s = demarrer_avec(|c| c.limites.echec_compte_ip = (5, 900)).await;
    s.inscrire("alice").await;
    for _ in 0..5 {
        let (st, _) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":"alice","mot_de_passe":"devine-moi-vite-12"}))).await;
        assert_eq!(st, 401);
    }
    // Le 6e essai, même avec le BON mot de passe, est refusé : on ne peut pas tester en boucle.
    let (st, v, h) = s.req_complet(Method::POST, "/connexion", None, Some(json!({"pseudo":"alice","mot_de_passe":MDP}))).await;
    assert_eq!(st, 429, "{v}");
    assert!(h.get("retry-after").is_some(), "il faut dire quand réessayer");
    // Ça ne bloque pas les autres comptes.
    s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"bob","mot_de_passe":MDP})))).await;
    let (st, _) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":"bob","mot_de_passe":MDP}))).await;
    assert_eq!(st, 200);
}

#[tokio::test]
async fn pulverisation_de_mots_de_passe_limitee_par_adresse() {
    // Un attaquant qui essaie UN mot de passe sur MANY comptes est arrêté par la limite par adresse.
    let s = demarrer_avec(|c| c.limites.auth_ip = (15, 600)).await;
    let mut refuses = 0;
    for i in 0..30 {
        let (st, _) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo":format!("victime{i}"),"mot_de_passe":"Printemps2026!!"}))).await;
        if st == 429 { refuses += 1; }
    }
    assert!(refuses >= 10, "seulement {refuses} refus");
}

#[tokio::test]
async fn profil_et_champs_inconnus_refuses() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    // Mass assignment : on ne peut pas s'attribuer des champs qu'on n'a pas le droit de régler.
    for corps in [
        json!({"proprietaire_instance": true}),
        json!({"id": "autre", "statut": "absent"}),
        json!({"statut_texte": "ok", "desactive": 0}),
    ] {
        let (st, _) = s.patch("/moi", &a, corps).await;
        assert_eq!(st, 400);
    }
    let (st, v) = s.patch("/moi", &a, json!({"statut":"ne-pas-deranger","statut_texte":"en réunion","apropos":"salut"})).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(s.compter("SELECT proprietaire_instance FROM utilisateurs WHERE pseudo = 'alice'"), 1);
    // Inscription avec des champs en trop
    let (st, _) = s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo":"mallory","mot_de_passe":MDP,"proprietaire_instance":true})))).await;
    assert_eq!(st, 400);
    // Trop long ou caractères de contrôle.
    assert_eq!(s.patch("/moi", &a, json!({"statut_texte": "x".repeat(500)})).await.0, 400);
    assert_eq!(s.patch("/moi", &a, json!({"statut_texte": "a\u{0007}b"})).await.0, 400);
}

#[tokio::test]
async fn suppression_de_compte() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    s.message(&b, &salon, "bonjour tout le monde").await;
    // Mauvais mot de passe.
    assert_eq!(s.post("/moi/suppression", &b, json!({"mot_de_passe":"mauvais-mauvais-1","supprimer_messages":false})).await.0, 403);
    // Le propriétaire d'une communauté doit d'abord la transférer.
    assert_eq!(s.post("/moi/suppression", &a, json!({"mot_de_passe":MDP,"supprimer_messages":false})).await.0, 409);
    // Bobby part en effaçant ses messages.
    assert_eq!(s.post("/moi/suppression", &b, json!({"mot_de_passe":MDP,"supprimer_messages":true})).await.0, 204);
    assert_eq!(s.get("/moi", &b).await.0, 401);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM membres WHERE utilisateur_id <> (SELECT proprietaire_id FROM communautes LIMIT 1)"), 0);
    // Son pseudo peut être repris, mais ce n'est PAS le même compte (autre identifiant).
    let b2 = s.inscrire("bobby").await;
    assert_ne!(b.id, b2.id);
}
