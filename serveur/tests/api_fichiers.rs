//! Fichiers et images : droits, types, taille, espace, chiffrement.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use serde_json::json;

fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend((0..200u8).collect::<Vec<_>>());
    v
}

#[tokio::test]
async fn envoyer_un_fichier_le_joindre_a_un_message_et_le_telecharger() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let intrus = s.inscrire("intrus").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;

    let (st, f) = s.televerser(&salon, &alice, "photo de vacances.png", png()).await;
    assert_eq!(st, 201, "{f}");
    assert_eq!(f["genre"], "image/png");
    assert_eq!(f["taille"], png().len());
    assert_eq!(f["nom"], "photo de vacances.png");
    let fid = f["id"].as_str().unwrap().to_string();

    // Tant qu'il n'est pas attaché à un message, SEUL son auteur le voit.
    assert_eq!(s.telecharger(&fid, Some(&alice.jeton)).await.0, 200);
    assert_eq!(s.telecharger(&fid, Some(&bobby.jeton)).await.0, 404);
    assert_eq!(s.telecharger(&fid, None).await.0, 401);

    // Un message peut n'avoir QUE des fichiers (pas de texte).
    let (st, m) = s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "", "fichiers": [fid]})).await;
    assert_eq!(st, 201, "{m}");
    assert_eq!(m["fichiers"][0]["id"], fid.as_str());
    assert_eq!(m["fichiers"][0]["nom"], "photo de vacances.png");
    // Un fichier ne se joint qu'à UN message.
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "encore", "fichiers": [fid]})).await.0, 400);
    // Sans fichier, un message vide reste refusé.
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "  "})).await.0, 400);

    // L'historique le montre ; les membres le téléchargent, tel quel ; un inconnu non.
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &bobby).await;
    assert_eq!(h[0]["fichiers"][0]["id"], fid.as_str());
    let (st, en_tetes, octets) = s.telecharger(&fid, Some(&bobby.jeton)).await;
    assert_eq!(st, 200);
    assert_eq!(octets, png());
    assert_eq!(en_tetes["content-type"], "image/png");
    assert!(en_tetes["content-disposition"].to_str().unwrap().starts_with("inline"));
    assert_eq!(en_tetes["x-content-type-options"], "nosniff");
    assert!(en_tetes["content-security-policy"].to_str().unwrap().contains("sandbox"));
    assert_eq!(s.telecharger(&fid, Some(&intrus.jeton)).await.0, 404);

    // Le contenu est chiffré dans la base, jamais en clair.
    let brut: Vec<u8> = s.e.db.avec(|c| Ok(c.query_row("SELECT chiffre FROM fichiers", [], |r| r.get(0))?)).unwrap();
    assert!(!brut.windows(8).any(|w| w == b"\x89PNG\r\n\x1a\n"), "le fichier est stocké en clair");
    assert_eq!(brut.len(), png().len() + 16, "contenu chiffré + étiquette d'authentification");

    // Quelqu'un qui perd la lecture du salon ne peut plus télécharger.
    assert_eq!(s.put(&format!("/salons/{salon}/droits/membre/{}", bobby.id), &alice, json!({"autoriser": 0, "refuser": VOIR_SALON})).await.0, 204);
    assert_eq!(s.telecharger(&fid, Some(&bobby.jeton)).await.0, 404);

    // Supprimer le message supprime le fichier.
    let mid = m["id"].as_str().unwrap();
    assert_eq!(s.delete(&format!("/messages/{mid}"), &alice).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM fichiers"), 0);
    assert_eq!(s.telecharger(&fid, Some(&alice.jeton)).await.0, 404);
}

#[tokio::test]
async fn le_type_est_deduit_du_contenu_jamais_du_nom() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&alice, "Maison").await;
    let cas: Vec<(&str, Vec<u8>, &str)> = vec![
        ("a.png", png(), "image/png"),
        ("a.jpg", [&[0xFF, 0xD8, 0xFF, 0xE0][..], b"suite"].concat(), "image/jpeg"),
        ("a.gif", b"GIF89a....".to_vec(), "image/gif"),
        ("a.webp", [&b"RIFF"[..], &[1, 2, 3, 4], b"WEBPVP8 "].concat(), "image/webp"),
        // Une page web qui se déguise en image : ce n'est PAS une image.
        ("innocente.png", b"<html><script>alert(1)</script></html>".to_vec(), "application/octet-stream"),
        // Un SVG peut contenir du code : jamais servi comme image.
        ("logo.svg", b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec(), "application/octet-stream"),
        ("notes.txt", b"du texte".to_vec(), "application/octet-stream"),
        ("faux.png", b"\x89PNG\r\n".to_vec(), "application/octet-stream"), // en-tête tronqué
    ];
    for (nom, octets, attendu) in cas {
        let (st, f) = s.televerser(&salon, &alice, nom, octets.clone()).await;
        assert_eq!(st, 201, "{nom} : {f}");
        assert_eq!(f["genre"], attendu, "{nom}");
        let (st, h, rendu) = s.telecharger(f["id"].as_str().unwrap(), Some(&alice.jeton)).await;
        assert_eq!(st, 200);
        assert_eq!(rendu, octets);
        assert_eq!(h["content-type"], attendu);
        let dispo = h["content-disposition"].to_str().unwrap();
        assert!(dispo.starts_with(if attendu.starts_with("image/") { "inline" } else { "attachment" }), "{nom} : {dispo}");
    }
}

#[tokio::test]
async fn les_noms_de_fichiers_sont_nettoyes() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&alice, "Maison").await;
    for (brut, attendu) in [
        ("../../etc/passwd", "passwd"),
        ("C:\\Windows\\system32\\cmd.exe", "cmd.exe"),
        ("évasion.pdf", "évasion.pdf"),
        ("gnp.\u{202E}exe", "gnp._exe"), // le caractère qui retourne le texte est neutralisé
        ("a\u{0}b\nc.txt", "a_b_c.txt"),
        (".bashrc", "bashrc"),
        ("", "fichier"),
        ("   ", "fichier"),
    ] {
        let (st, f) = s.televerser(&salon, &alice, brut, png()).await;
        assert_eq!(st, 201, "{brut:?} : {f}");
        assert_eq!(f["nom"], attendu, "{brut:?}");
    }
    let long = format!("{}.png", "x".repeat(300));
    let (_, f) = s.televerser(&salon, &alice, &long, png()).await;
    assert_eq!(f["nom"].as_str().unwrap().chars().count(), 100);
    assert!(f["nom"].as_str().unwrap().ends_with(".png"));
}

#[tokio::test]
async fn taille_vide_droits_et_espace_limites() {
    let s = demarrer().await; // fichier max : 1 Mio dans les tests
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let intrus = s.inscrire("intrus").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let vocal = s.salon(&alice, &comm, "voix", "vocal").await;

    assert_eq!(s.televerser(&salon, &alice, "vide", vec![]).await.0, 400);
    assert_eq!(s.televerser(&salon, &alice, "gros", vec![0u8; 1024 * 1024 + 1]).await.0, 413);
    assert_eq!(s.televerser(&salon, &alice, "limite", vec![7u8; 1024 * 1024]).await.0, 201);
    // Pas connecté, pas membre, mauvais type de salon, salon qui n'existe pas.
    assert_eq!(s.televerser_complet(&salon, None, "x", png()).await.0, 401);
    assert_eq!(s.televerser(&salon, &intrus, "x", png()).await.0, 404);
    assert_eq!(s.televerser(&vocal, &alice, "x", png()).await.0, 400);
    assert_eq!(s.televerser(&concord_serveur::util::nouvel_id(), &alice, "x", png()).await.0, 404);
    // Sans le droit d'écrire : pas de fichier non plus.
    assert_eq!(s.put(&format!("/salons/{salon}/droits/membre/{}", bobby.id), &alice, json!({"autoriser": 0, "refuser": ENVOYER_MESSAGES})).await.0, 204);
    assert_eq!(s.televerser(&salon, &bobby, "x", png()).await.0, 403);
    // En sourdine : non plus.
    s.e.db.avec(|c| Ok(c.execute("UPDATE membres SET sourdine_jusqua = ?1 WHERE utilisateur_id = ?2", rusqlite::params![concord_serveur::util::maintenant_ms() + 100_000, alice.id])?)).unwrap();
    assert_eq!(s.televerser(&salon, &alice, "x", png()).await.0, 403);
    s.e.db.avec(|c| Ok(c.execute("UPDATE membres SET sourdine_jusqua = NULL", [])?)).unwrap();

    // Espace de 100 Mio par personne.
    s.e.db
        .avec(|c| {
            Ok(c.execute(
                "UPDATE fichiers SET taille = ?1 WHERE auteur_id = ?2",
                rusqlite::params![100 * 1024 * 1024 - 10, alice.id],
            )?)
        })
        .unwrap();
    assert_eq!(s.televerser(&salon, &alice, "trop", vec![1u8; 100]).await.0, 409);
    assert_eq!(s.televerser(&salon, &bobby, "ok", png()).await.0, 403, "bobby est toujours sans droit d'écrire");
}

#[tokio::test]
async fn pas_plus_de_fichiers_en_attente_ni_par_message_et_pas_ceux_des_autres() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let autre_salon = s.salon(&alice, &comm, "autre", "texte").await;

    let mut ids = vec![];
    for i in 0..5 {
        let (st, f) = s.televerser(&salon, &alice, &format!("f{i}.png"), png()).await;
        assert_eq!(st, 201);
        ids.push(f["id"].as_str().unwrap().to_string());
    }
    // 5 fichiers : trop pour un seul message (4 au maximum).
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "tous", "fichiers": ids})).await.0, 400);
    // Le même fichier deux fois : refusé.
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "x", "fichiers": [ids[0], ids[0]]})).await.0, 400);
    // Le fichier de quelqu'un d'autre : refusé, et le message n'est PAS créé à moitié.
    let (_, fb) = s.televerser(&salon, &bobby, "b.png", png()).await;
    let avant = s.compter("SELECT COUNT(*) FROM messages");
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "vol", "fichiers": [fb["id"]]})).await.0, 400);
    // Un fichier d'un AUTRE salon : refusé.
    assert_eq!(s.post(&format!("/salons/{autre_salon}/messages"), &alice, json!({"texte": "x", "fichiers": [ids[0]]})).await.0, 400);
    // Un identifiant qui n'existe pas : refusé.
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "x", "fichiers": [concord_serveur::util::nouvel_id()]})).await.0, 400);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), avant, "un message refusé ne doit rien laisser");
    // Jusqu'à 4, c'est bon.
    let (st, m) = s.post(&format!("/salons/{salon}/messages"), &alice, json!({"texte": "quatre", "fichiers": &ids[..4]})).await;
    assert_eq!(st, 201, "{m}");
    assert_eq!(m["fichiers"].as_array().unwrap().len(), 4);

    // Trop de fichiers en attente (20) : refusé.
    for i in 0..20 {
        let (st, _) = s.televerser(&salon, &bobby, &format!("b{i}.png"), png()).await;
        assert_eq!(st, if i < 19 { 201 } else { 409 }, "n° {i}");
    }
}

#[tokio::test]
async fn les_envois_de_fichiers_sont_limites_en_nombre() {
    let s = demarrer_avec(|c| c.limites.fichiers_envoi = (3, 600)).await;
    let alice = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&alice, "Maison").await;
    let mut st = vec![];
    for _ in 0..5 {
        st.push(s.televerser(&salon, &alice, "x.png", png()).await.0);
    }
    assert_eq!(st, vec![201, 201, 201, 429, 429]);
}
