//! Fichiers et messages vocaux des messages privés : le serveur ne garde que des octets opaques,
//! lisibles seulement par l'expéditeur et le destinataire.
mod commun;
use commun::*;
use reqwest::Method;
use serde_json::json;

struct Trio { s: Srv, a: U, b: U, c: U }

async fn trio() -> Trio {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let c = s.inscrire("carol").await; // ne partage aucune communauté avec alice
    let (comm, _) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    Trio { s, a, b, c }
}

#[tokio::test]
async fn envoyer_lire_supprimer() {
    let Trio { s, a, b, c } = trio().await;
    let secret: Vec<u8> = (0..3000u32).map(|i| (i % 251) as u8).collect();

    // Alice envoie à Bobby.
    let (st, rep) = s.octets(Method::POST, &format!("/mp/fichiers?a={}", b.id), Some(&a.jeton), secret.clone()).await;
    assert_eq!(st, 201, "{rep}");
    let id = rep["id"].as_str().unwrap().to_string();

    // L'expéditeur et le destinataire le lisent, octet pour octet.
    for u in [&a, &b] {
        let (st, h, o) = s.lire_octets(&format!("/mp/fichiers/{id}"), Some(&u.jeton)).await;
        assert_eq!(st, 200);
        assert_eq!(o, secret);
        assert_eq!(h.get("content-type").unwrap(), "application/octet-stream");
        assert!(h.get("content-security-policy").unwrap().to_str().unwrap().contains("sandbox"));
    }
    // Quelqu'un d'autre, ou personne : introuvable / refusé.
    let (st, _, _) = s.lire_octets(&format!("/mp/fichiers/{id}"), Some(&c.jeton)).await;
    assert_eq!(st, 404);
    let (st, _, _) = s.lire_octets(&format!("/mp/fichiers/{id}"), None).await;
    assert_eq!(st, 401);
    // Carol ne peut pas l'effacer non plus.
    assert_eq!(s.delete(&format!("/mp/fichiers/{id}"), &c).await.0, 404);
    assert_eq!(s.lire_octets(&format!("/mp/fichiers/{id}"), Some(&a.jeton)).await.0, 200);

    // Le destinataire peut l'effacer (quand il supprime le message) ; après, plus personne ne le lit.
    assert_eq!(s.delete(&format!("/mp/fichiers/{id}"), &b).await.0, 204);
    assert_eq!(s.lire_octets(&format!("/mp/fichiers/{id}"), Some(&a.jeton)).await.0, 404);
    assert_eq!(s.delete(&format!("/mp/fichiers/{id}"), &a).await.0, 404);
}

#[tokio::test]
async fn refus_et_limites() {
    let Trio { s, a, b, c } = trio().await;
    let chemin = |u: &U| format!("/mp/fichiers?a={}", u.id);

    // Pas à quelqu'un qu'on ne connaît pas, pas à soi-même, pas à un inconnu, pas de fichier vide.
    assert_eq!(s.octets(Method::POST, &chemin(&c), Some(&a.jeton), vec![1; 10]).await.0, 404);
    assert_eq!(s.octets(Method::POST, &chemin(&a), Some(&a.jeton), vec![1; 10]).await.0, 400);
    assert_eq!(s.octets(Method::POST, "/mp/fichiers?a=pas%20un%20id", Some(&a.jeton), vec![1; 10]).await.0, 404);
    assert_eq!(s.octets(Method::POST, &chemin(&b), Some(&a.jeton), vec![]).await.0, 400);
    assert_eq!(s.octets(Method::POST, &chemin(&b), None, vec![1; 10]).await.0, 401);

    // Trop gros (la limite des tests est de 1 Mio).
    let (st, _) = s.octets(Method::POST, &chemin(&b), Some(&a.jeton), vec![1; 1024 * 1024 + 200]).await;
    assert!(st == 413 || st == 400, "statut {st}");

    // Une personne bloquée ne reçoit plus rien.
    assert_eq!(s.put_vide(&format!("/bloques/{}", b.id), &a).await.0, 204);
    assert_eq!(s.octets(Method::POST, &chemin(&b), Some(&a.jeton), vec![1; 10]).await.0, 404);
    assert_eq!(s.octets(Method::POST, &chemin(&a), Some(&b.jeton), vec![1; 10]).await.0, 404);
}

#[tokio::test]
async fn effaces_avec_le_compte_et_comptes_dans_l_export() {
    let Trio { s, a, b, .. } = trio().await;
    // Bobby (qui ne possède aucune communauté) envoie à Alice.
    let (st, rep) = s.octets(Method::POST, &format!("/mp/fichiers?a={}", a.id), Some(&b.jeton), vec![7; 500]).await;
    assert_eq!(st, 201);
    let id = rep["id"].as_str().unwrap().to_string();
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_fichiers"), 1);

    let (st, export) = s.get("/moi/export", &a).await;
    assert_eq!(st, 200);
    assert_eq!(export["fichiers_prives_chiffres_chez_le_serveur"], json!(1));
    // L'identifiant du fichier n'est pas dans l'export : il ne sert à rien hors de l'application.
    assert!(!export.to_string().contains(&id));

    // Quand l'expéditeur supprime son compte, ses fichiers partent avec lui.
    let (st, _) = s.post("/moi/suppression", &b, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await;
    assert_eq!(st, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_fichiers"), 0);
    assert_eq!(s.lire_octets(&format!("/mp/fichiers/{id}"), Some(&a.jeton)).await.0, 404);
}
