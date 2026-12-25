//! Code de secours : retrouver son compte sans mot de passe, sans ouvrir de porte aux attaquants.
mod commun;
use commun::*;
use reqwest::Method;
use serde_json::{json, Value};

const NOUVEAU: &str = "un-tout-nouveau-mot-de-passe-77";

async fn recuperer(s: &Srv, pseudo: &str, code: &str, mdp: &str) -> (u16, Value) {
    s.req(
        Method::POST,
        "/compte/recuperation",
        None,
        Some(json!({"pseudo": pseudo, "code_secours": code, "nouveau_mot_de_passe": mdp})),
    )
    .await
}

#[tokio::test]
async fn le_code_de_secours_rend_l_acces_au_compte_et_ne_sert_qu_une_fois() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let ancien_code = alice.secours.clone();
    assert!(s.get("/moi", &alice).await.0 == 200);

    // Un mauvais code ne donne rien.
    let (st, v) = recuperer(&s, "alice", "AAAA-BBBB-CCCC-DDDD-EEEE", NOUVEAU).await;
    assert_eq!(st, 401, "{v}");
    // Le bon code, tapé n'importe comment (minuscules, espaces) : accepté.
    let tape = ancien_code.to_lowercase().replace('-', " ");
    let (st, v) = recuperer(&s, "Alice", &tape, NOUVEAU).await;
    assert_eq!(st, 200, "{v}");
    let jeton = v["jeton"].as_str().unwrap().to_string();
    let nouveau_code = v["code_secours"].as_str().expect("un NOUVEAU code est donné").to_string();
    assert_ne!(nouveau_code, ancien_code);

    // L'ancien mot de passe ne marche plus, le nouveau oui.
    assert_eq!(s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "alice", "mot_de_passe": MDP}))).await.0, 401);
    assert_eq!(s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "alice", "mot_de_passe": NOUVEAU}))).await.0, 200);
    // L'ancienne session (celle qu'un voleur aurait pu garder) est fermée ; la nouvelle fonctionne.
    assert_eq!(s.get("/moi", &alice).await.0, 401);
    assert_eq!(s.req(Method::GET, "/moi", Some(&jeton), None).await.0, 200);
    // L'ancien code est mort, le nouveau est bon.
    assert_eq!(recuperer(&s, "alice", &ancien_code, "encore-un-autre-mdp-91").await.0, 401);
    assert_eq!(recuperer(&s, "alice", &nouveau_code, "encore-un-autre-mdp-91").await.0, 200);
}

#[tokio::test]
async fn un_pseudo_inconnu_et_un_mauvais_code_sont_indiscernables() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let (st1, v1) = recuperer(&s, "alice", "0000-0000-0000-0000-0000", NOUVEAU).await;
    let (st2, v2) = recuperer(&s, "personne", &alice.secours, NOUVEAU).await;
    let (st3, v3) = recuperer(&s, "personne", "ça n'a pas la bonne forme", NOUVEAU).await;
    assert_eq!((st1, &v1), (st2, &v2));
    assert_eq!((st1, &v1), (st3, &v3));
    assert_eq!(st1, 401);
    // Un nouveau mot de passe trop faible est refusé AVANT de toucher au compte.
    assert_eq!(recuperer(&s, "alice", &alice.secours, "court").await.0, 400);
    assert_eq!(s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "alice", "mot_de_passe": MDP}))).await.0, 200, "le compte n'a pas bougé");
}

#[tokio::test]
async fn les_essais_de_code_sont_limites_meme_avec_le_bon_code() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    for _ in 0..5 {
        assert_eq!(recuperer(&s, "alice", "1111-1111-1111-1111-1111", NOUVEAU).await.0, 401);
    }
    // Le 6e essai est bloqué, même avec le BON code : on ne peut pas tester en boucle.
    let (st, v) = recuperer(&s, "alice", &alice.secours, NOUVEAU).await;
    assert_eq!(st, 429, "{v}");
    assert_eq!(s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "alice", "mot_de_passe": MDP}))).await.0, 200, "la connexion normale n'est pas bloquée");
}

#[tokio::test]
async fn les_essais_sont_aussi_limites_par_adresse() {
    let s = demarrer_avec(|c| c.limites.recuperation_ip = (4, 3600)).await;
    s.inscrire("alice").await;
    let mut refuses = 0;
    for i in 0..8 {
        // Chaque essai vise un compte différent : seule la limite par adresse peut l'arrêter.
        if recuperer(&s, &format!("victime{i}"), "1111-1111-1111-1111-1111", NOUVEAU).await.0 == 429 {
            refuses += 1;
        }
    }
    assert!(refuses >= 4, "seulement {refuses} refus");
}

#[tokio::test]
async fn refaire_un_code_demande_le_mot_de_passe() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    assert_eq!(s.post("/moi/code-secours", &alice, json!({"mot_de_passe": "pas-le-bon-mot-de-passe-1"})).await.0, 403);
    assert_eq!(s.req(Method::POST, "/moi/code-secours", None, Some(json!({"mot_de_passe": MDP}))).await.0, 401);
    let (st, v) = s.post("/moi/code-secours", &alice, json!({"mot_de_passe": MDP})).await;
    assert_eq!(st, 200, "{v}");
    let neuf = v["code"].as_str().unwrap().to_string();
    assert_ne!(neuf, alice.secours);
    // L'ancien ne marche plus, le nouveau marche.
    assert_eq!(recuperer(&s, "alice", &alice.secours, NOUVEAU).await.0, 401);
    assert_eq!(recuperer(&s, "alice", &neuf, NOUVEAU).await.0, 200);
}

#[tokio::test]
async fn un_compte_ancien_sans_code_ne_peut_pas_etre_recupere_et_un_compte_desactive_non_plus() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    s.e.db.avec(|c| Ok(c.execute("UPDATE utilisateurs SET code_secours_hash = NULL WHERE pseudo = 'alice'", [])?)).unwrap();
    assert_eq!(recuperer(&s, "alice", &alice.secours, NOUVEAU).await.0, 401);
    s.e.db.avec(|c| Ok(c.execute("UPDATE utilisateurs SET desactive = 1 WHERE pseudo = 'bobby'", [])?)).unwrap();
    assert_eq!(recuperer(&s, "bobby", &bobby.secours, NOUVEAU).await.0, 401);
}
