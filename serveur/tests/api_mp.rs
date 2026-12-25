//! Messages privés chiffrés de bout en bout : le serveur ne voit que des clés publiques et des octets opaques.
mod commun;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::Engine;
use commun::*;
use serde_json::{json, Value};

fn b64(octets: usize, graine: u8) -> String {
    STANDARD_NO_PAD.encode(vec![graine; octets])
}

fn appareil(id: &str, g: u8) -> Value {
    json!({"appareil_id": id, "cle_identite": b64(32, g), "cle_signature": b64(32, g.wrapping_add(1)), "signature": b64(64, g.wrapping_add(2))})
}

fn cles(n: usize, g: u8) -> Vec<Value> {
    (0..n).map(|i| json!({"cle_id": format!("k{i}"), "cle": b64(32, g.wrapping_add(i as u8)), "signature": b64(64, g)})).collect()
}

async fn enregistrer(s: &Srv, u: &U, id: &str, g: u8, n: usize) -> (u16, Value) {
    s.put("/mp/appareil", u, json!({"appareil": appareil(id, g), "cles_uniques": cles(n, g), "cle_secours": {"cle_id": "secours", "cle": b64(32, 99), "signature": b64(64, 98)}})).await
}

#[allow(dead_code)]
struct Duo { s: Srv, a: U, b: U, c: U, comm: String }

async fn duo() -> Duo {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let c = s.inscrire("carol").await; // ne partage aucune communauté avec alice
    let (comm, _) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    Duo { s, a, b, c, comm }
}

#[tokio::test]
async fn annuaire_de_cles_et_reclamation_unique() {
    let d = duo().await;
    let s = &d.s;
    assert_eq!(enregistrer(s, &d.a, "alice-mac-01", 10, 5).await.0, 200);
    let (st, v) = enregistrer(s, &d.b, "bobby-mac-01", 50, 3).await;
    assert_eq!(st, 200);
    assert_eq!(v["cles_uniques_restantes"], 3);
    // Alice voit les appareils de Bobby (clés PUBLIQUES seulement).
    let (st, v) = s.get(&format!("/utilisateurs/{}/appareils", d.b.id), &d.a).await;
    assert_eq!(st, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["appareil_id"], "bobby-mac-01");
    // Chaque réclamation consomme une clé différente ; à l'épuisement, on reçoit la clé de secours.
    let mut vues = std::collections::HashSet::new();
    for _ in 0..3 {
        let (st, v) = s.post("/mp/cles/reclamer", &d.a, json!({"utilisateur_id": d.b.id, "appareil_id": "bobby-mac-01"})).await;
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["secours"], false);
        assert!(vues.insert(v["cle"]["cle_id"].as_str().unwrap().to_string()), "une clé à usage unique a été servie deux fois");
    }
    let (st, v) = s.post("/mp/cles/reclamer", &d.a, json!({"utilisateur_id": d.b.id, "appareil_id": "bobby-mac-01"})).await;
    assert_eq!((st, &v["secours"]), (200, &json!(true)), "{v}");
    assert_eq!(s.compter("SELECT COUNT(*) FROM cles_uniques WHERE utilisateur_id = (SELECT id FROM utilisateurs WHERE pseudo='bobby')"), 0);
    // Les clés d'identité d'un appareil ne peuvent pas être remplacées en douce.
    let (st, _) = s.put("/mp/appareil", &d.b, json!({"appareil": appareil("bobby-mac-01", 77), "cles_uniques": []})).await;
    assert_eq!(st, 409);
    // On peut réapprovisionner avec les MÊMES clés d'identité.
    let (st, v) = s.put("/mp/appareil", &d.b, json!({"appareil": appareil("bobby-mac-01", 50), "cles_uniques": cles(4, 120)})).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["cles_uniques_restantes"], 4);
    // Un identifiant d'appareil déjà pris par quelqu'un d'autre n'écrase rien (chaque utilisateur a son espace).
    assert_eq!(enregistrer(s, &d.a, "bobby-mac-01", 30, 1).await.0, 200);
    let (_, v) = s.get(&format!("/utilisateurs/{}/appareils", d.b.id), &d.a).await;
    assert_eq!(v[0]["cle_identite"], b64(32, 50), "les clés de Bobby ne doivent pas avoir changé");
}

#[tokio::test]
async fn validation_des_cles() {
    let d = duo().await;
    let s = &d.s;
    // Mauvaises tailles, mauvais encodage, doublons, trop de clés, identifiants absurdes.
    let mauvais = vec![
        json!({"appareil": {"appareil_id": "appareil-ok-1", "cle_identite": b64(31, 1), "cle_signature": b64(32, 1), "signature": b64(64, 1)}, "cles_uniques": []}),
        json!({"appareil": {"appareil_id": "appareil-ok-1", "cle_identite": "pas du base64 !!", "cle_signature": b64(32, 1), "signature": b64(64, 1)}, "cles_uniques": []}),
        json!({"appareil": {"appareil_id": "x", "cle_identite": b64(32, 1), "cle_signature": b64(32, 1), "signature": b64(64, 1)}, "cles_uniques": []}),
        json!({"appareil": {"appareil_id": "a'; DROP TABLE appareils;--", "cle_identite": b64(32, 1), "cle_signature": b64(32, 1), "signature": b64(64, 1)}, "cles_uniques": []}),
        json!({"appareil": appareil("appareil-ok-1", 1), "cles_uniques": cles(101, 1)}),
        json!({"appareil": appareil("appareil-ok-1", 1), "cles_uniques": [{"cle_id": "k", "cle": b64(32,1), "signature": b64(64,1)}, {"cle_id": "k", "cle": b64(32,2), "signature": b64(64,1)}]}),
        json!({"appareil": appareil("appareil-ok-1", 1), "cles_uniques": [{"cle_id": "k", "cle": b64(10,1), "signature": b64(64,1)}]}),
    ];
    for (i, corps) in mauvais.into_iter().enumerate() {
        // (les gros corps restent sous la limite de 64 Kio pour cette route)
        let (st, v) = s.put("/mp/appareil", &d.a, corps).await;
        assert_eq!(st, 400, "cas {i} accepté : {v}");
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM appareils"), 0);
    // Pas plus de 10 appareils.
    for i in 0..10 {
        assert_eq!(enregistrer(s, &d.a, &format!("appareil-{i:02}-xx"), i as u8 * 3, 1).await.0, 200);
    }
    assert_eq!(enregistrer(s, &d.a, "appareil-11-xx", 90, 1).await.0, 409);
}

#[tokio::test]
async fn envoi_relais_aveugle_et_accuse_de_reception() {
    let d = duo().await;
    let s = &d.s;
    enregistrer(s, &d.a, "alice-mac-01", 10, 5).await;
    enregistrer(s, &d.b, "bobby-mac-01", 50, 5).await;
    enregistrer(s, &d.b, "bobby-tel-02", 60, 5).await;
    let opaque = "AQIDBAUGBwgJCgsMDQ4PEA"; // ce que le serveur voit : des octets sans signification
    let (st, ids) = s
        .post("/mp/envoyer", &d.a, json!({"a_utilisateur": d.b.id, "de_appareil": "alice-mac-01", "messages": [
            {"appareil_id": "bobby-mac-01", "genre": 1, "corps": opaque},
            {"appareil_id": "bobby-tel-02", "genre": 1, "corps": "ZZZZ"},
        ]}))
        .await;
    assert_eq!(st, 201, "{ids}");
    assert_eq!(ids.as_array().unwrap().len(), 2);
    // Chaque appareil de Bobby ne reçoit QUE sa copie.
    let (st, boite) = s.get("/mp/boite?appareil=bobby-mac-01", &d.b).await;
    assert_eq!(st, 200);
    assert_eq!(boite.as_array().unwrap().len(), 1);
    assert_eq!(boite[0]["corps"], opaque);
    assert_eq!(boite[0]["de_utilisateur"], d.a.id);
    assert_eq!(boite[0]["de_appareil"], "alice-mac-01");
    let (_, b2) = s.get("/mp/boite?appareil=bobby-tel-02", &d.b).await;
    assert_eq!(b2[0]["corps"], "ZZZZ");
    // Alice ne peut pas lire la boîte de Bobby : elle ne voit que SA boîte (vide).
    let (_, vide) = s.get("/mp/boite?appareil=bobby-mac-01", &d.a).await;
    assert_eq!(vide.as_array().unwrap().len(), 0);
    // Carol (sans lien) ne peut pas supprimer les messages de Bobby en les « accusant ».
    let id1 = boite[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.post("/mp/accuser", &d.c, json!({"ids": [id1]})).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_boite"), 2, "Carol n'a rien pu supprimer");
    assert_eq!(s.post("/mp/accuser", &d.a, json!({"ids": [id1]})).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_boite"), 2, "l'expéditeur non plus");
    // Bobby accuse réception : le message disparaît du serveur.
    assert_eq!(s.post("/mp/accuser", &d.b, json!({"ids": [id1]})).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_boite"), 1);
    // Le serveur ne garde aucune trace lisible : seulement l'identifiant, les appareils et le corps opaque.
    let cols: Vec<String> = s.e.db.avec(|c| {
        let mut st = c.prepare("SELECT name FROM pragma_table_info('mp_boite')")?;
        let v = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }).unwrap();
    assert!(!cols.iter().any(|c| c.contains("texte") || c.contains("clair")), "{cols:?}");
}

#[tokio::test]
async fn pas_de_mp_sans_communaute_commune_ni_apres_blocage() {
    let d = duo().await;
    let s = &d.s;
    enregistrer(s, &d.a, "alice-mac-01", 10, 3).await;
    enregistrer(s, &d.b, "bobby-mac-01", 50, 3).await;
    enregistrer(s, &d.c, "carol-mac-01", 70, 3).await;
    let envoyer = |de: &U, de_app: &str, a: &U, a_app: &str| {
        let corps = json!({"a_utilisateur": a.id, "de_appareil": de_app, "messages": [{"appareil_id": a_app, "genre": 1, "corps": "AAAA"}]});
        let de = de.clone();
        async move { s.post("/mp/envoyer", &de, corps).await.0 }
    };
    // Carol ne connaît personne : ni clés, ni envoi.
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", d.a.id), &d.c).await.0, 404);
    assert_eq!(s.post("/mp/cles/reclamer", &d.c, json!({"utilisateur_id": d.a.id, "appareil_id": "alice-mac-01"})).await.0, 404);
    assert_eq!(envoyer(&d.c, "carol-mac-01", &d.a, "alice-mac-01").await, 404);
    // On ne peut pas envoyer depuis un appareil qui n'est pas à soi.
    assert_eq!(envoyer(&d.a, "bobby-mac-01", &d.b, "bobby-mac-01").await, 400);
    // Vers un appareil qui n'existe pas.
    assert_eq!(envoyer(&d.a, "alice-mac-01", &d.b, "inconnu-xxxx").await, 400);
    // Alice → Bobby : OK.
    assert_eq!(envoyer(&d.a, "alice-mac-01", &d.b, "bobby-mac-01").await, 201);
    // Bobby bloque Alice : plus rien ne passe dans AUCUN sens, et Alice ne voit plus ses clés.
    assert_eq!(s.put_vide(&format!("/bloques/{}", d.a.id), &d.b).await.0, 204);
    assert_eq!(envoyer(&d.a, "alice-mac-01", &d.b, "bobby-mac-01").await, 404);
    assert_eq!(envoyer(&d.b, "bobby-mac-01", &d.a, "alice-mac-01").await, 404);
    assert_eq!(s.post("/mp/cles/reclamer", &d.a, json!({"utilisateur_id": d.b.id, "appareil_id": "bobby-mac-01"})).await.0, 404);
    let (st, liste) = s.get("/bloques", &d.b).await;
    assert_eq!(st, 200);
    assert_eq!(liste.as_array().unwrap().len(), 1);
    // Débloqué : ça repasse.
    assert_eq!(s.delete(&format!("/bloques/{}", d.a.id), &d.b).await.0, 204);
    assert_eq!(envoyer(&d.a, "alice-mac-01", &d.b, "bobby-mac-01").await, 201);
    // Bloquer soi-même ou quelqu'un d'inexistant : refusé.
    assert_eq!(s.put_vide(&format!("/bloques/{}", d.b.id), &d.b).await.0, 400);
    assert_eq!(s.put_vide(&format!("/bloques/{}", concord_serveur::util::nouvel_id()), &d.b).await.0, 404);
}

#[tokio::test]
async fn limites_des_mp() {
    let d = duo().await;
    let s = &d.s;
    enregistrer(s, &d.a, "alice-mac-01", 10, 3).await;
    enregistrer(s, &d.b, "bobby-mac-01", 50, 3).await;
    let base = |corps: Value| json!({"a_utilisateur": d.b.id, "de_appareil": "alice-mac-01", "messages": [corps]});
    // Corps trop grand (> 32 Kio), genre inconnu, caractères interdits dans le corps.
    let enorme = "A".repeat(33 * 1024);
    for (corps, nom) in [
        (json!({"appareil_id": "bobby-mac-01", "genre": 1, "corps": enorme}), "corps trop gros"),
        (json!({"appareil_id": "bobby-mac-01", "genre": 7, "corps": "AAAA"}), "genre inconnu"),
        (json!({"appareil_id": "bobby-mac-01", "genre": 1, "corps": "<script>alert(1)</script>"}), "caractères interdits"),
        (json!({"appareil_id": "bobby-mac-01", "genre": 1, "corps": ""}), "vide"),
    ] {
        let (st, _) = s.post("/mp/envoyer", &d.a, base(corps)).await;
        assert!(st == 400 || st == 413, "{nom} accepté ({st})");
    }
    assert_eq!(s.post("/mp/envoyer", &d.a, json!({"a_utilisateur": d.b.id, "de_appareil": "alice-mac-01", "messages": []})).await.0, 400);
    // La boîte d'un appareil est plafonnée (pas de remplissage infini du disque).
    for i in 0..5000 {
        s.e.db.avec(|c| {
            c.execute(
                "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le)
                 SELECT ?1, ?2, 'alice-mac-01', ?3, 'bobby-mac-01', 1, 'AAAA', 0",
                rusqlite::params![format!("{i:032x}"), d.a.id, d.b.id],
            )?;
            Ok(())
        }).unwrap();
    }
    let (st, _) = s.post("/mp/envoyer", &d.a, base(json!({"appareil_id": "bobby-mac-01", "genre": 1, "corps": "AAAA"}))).await;
    assert_eq!(st, 409, "boîte pleine");
    // Le corps de la requête reste limité : 600 Kio refusés.
    let st = s.brut(reqwest::Method::POST, "/mp/envoyer", Some(&d.a.jeton), vec![b' '; 600 * 1024]).await;
    assert_eq!(st, 413);
}
