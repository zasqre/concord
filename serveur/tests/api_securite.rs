//! Attaques classiques : injection SQL, accès aux données des autres (BOLA/IDOR),
//! escalade de privilèges, champs en trop, corps énormes.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use reqwest::Method;
use serde_json::{json, Value};

fn encoder(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

const CHARGES: &[&str] = &[
    "' OR '1'='1",
    "' OR 1=1 --",
    "admin'--",
    "\"; DROP TABLE utilisateurs; --",
    "'; DROP TABLE messages;--",
    "1; DELETE FROM sessions",
    "%",
    "_",
    "' UNION SELECT mdp_hash,1,1,1 FROM utilisateurs --",
    "Robert'); DROP TABLE membres;--",
    "' || (SELECT mdp_hash FROM utilisateurs) || '",
    "\\'; --",
    "0x27 OR 1=1",
    "𝕊𝔼𝕃𝔼ℂ𝕋 * FROM utilisateurs",
];

const TABLES: &[&str] = &[
    "utilisateurs", "sessions", "invitations_instance", "communautes", "roles", "membres", "membre_roles", "salons",
    "salon_droits", "messages", "reactions", "invitations", "bannis", "journal", "bloques", "appareils", "cles_uniques", "mp_boite", "signalements", "fichiers",
];

fn verifier_tables(s: &Srv) {
    for t in TABLES {
        assert_eq!(
            s.compter(&format!("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='{t}'")),
            1,
            "la table {t} a disparu !"
        );
    }
}

fn pas_de_fuite(v: &Value) {
    let t = v.to_string();
    assert!(!t.contains("$argon2"), "une empreinte de mot de passe a fuité : {t}");
    assert!(!t.contains("jeton_hash"), "fuite : {t}");
}

#[tokio::test]
async fn injection_sql_partout() {
    // On désactive le frein anti-force-brute ici : ce test fait exprès des dizaines d'échecs.
    let s = demarrer_avec(|c| {
        c.limites.echec_compte_ip = (100_000, 900);
        c.limites.echec_compte = (100_000, 3600);
    })
    .await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let msg = s.message(&a, &salon, "un vrai message").await;
    let mid = msg["id"].as_str().unwrap().to_string();
    let utilisateurs_avant = s.compter("SELECT COUNT(*) FROM utilisateurs");
    let messages_avant = s.compter("SELECT COUNT(*) FROM messages");

    let mut statuts: Vec<(String, u16)> = vec![];
    let mut noter = |nom: String, (st, v): (u16, Value)| {
        pas_de_fuite(&v);
        statuts.push((nom, st));
        (st, v)
    };

    for p in CHARGES {
        // 1. Connexion et inscription
        let (st, _) = noter(format!("connexion pseudo {p}"), s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": p, "mot_de_passe": "x"}))).await);
        assert_eq!(st, 401, "connexion avec {p:?}");
        let (st, _) = noter(format!("connexion mdp {p}"), s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "alice", "mot_de_passe": p}))).await);
        assert_eq!(st, 401, "connexion (mdp) avec {p:?}");
        noter(format!("inscription {p}"), s.req(Method::POST, "/inscription", None, Some(insc(json!({"pseudo": p, "mot_de_passe": MDP})))).await);
        // 2. Contenus : doivent être gardés tels quels
        let (st, v) = noter(format!("message {p}"), s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": p})).await);
        if st == 201 {
            assert_eq!(v["texte"], *p, "le texte doit revenir tel quel");
        }
        noter(format!("communaute {p}"), s.post("/communautes", &a, json!({"nom": p})).await);
        noter(format!("salon {p}"), s.post(&format!("/communautes/{comm}/salons"), &a, json!({"nom": p, "genre": "texte"})).await);
        noter(format!("role {p}"), s.post(&format!("/communautes/{comm}/roles"), &a, json!({"nom": p})).await);
        noter(format!("surnom {p}"), s.patch(&format!("/communautes/{comm}/membres/{}", b.id), &b, json!({"surnom": p})).await);
        noter(format!("statut {p}"), s.patch("/moi", &b, json!({"statut_texte": p, "apropos": p})).await);
        // 3. Dans l'adresse
        let e = encoder(p);
        for chemin in [
            format!("/invitations/{e}"),
            format!("/utilisateurs/{e}"),
            format!("/communautes/{e}"),
            format!("/salons/{e}/messages"),
            format!("/messages/{e}/fil"),
            format!("/communautes/{comm}/recherche?q={e}"),
            format!("/communautes/{comm}/recherche?q=a&salon={e}&auteur={e}"),
            format!("/salons/{salon}/messages?avant={e}"),
            format!("/salons/{salon}/messages?apres={e}&limite={e}"),
            format!("/communautes/{comm}/membres?avant={e}"),
            format!("/communautes/{comm}/journal?avant={e}"),
        ] {
            let (st, _) = noter(format!("GET {chemin}"), s.get(&chemin, &a).await);
            assert!(st == 400 || st == 404 || st == 200, "GET {chemin} → {st}");
        }
        noter(format!("reaction {p}"), s.put_vide(&format!("/messages/{mid}/reactions/{e}"), &a).await);
        noter(format!("id dans le corps {p}"), s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "x", "reponse_a": p, "fil_de": p})).await);
        noter(format!("rejoindre {p}"), s.post(&format!("/invitations/{e}/rejoindre"), &b, json!({})).await);
    }

    for (nom, st) in &statuts {
        assert!(*st != 0 && *st < 500, "erreur serveur ({st}) pour {nom}");
    }
    verifier_tables(&s);
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs"), utilisateurs_avant, "des comptes ont été créés par une injection");
    assert!(s.compter("SELECT COUNT(*) FROM messages") >= messages_avant);
    // L'accès d'Alice marche encore, ses données sont intactes.
    assert_eq!(s.get("/moi", &a).await.0, 200);
}

#[tokio::test]
async fn les_recherches_et_pagination_ne_sont_pas_detournables() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    for i in 0..5 {
        s.message(&a, &salon, &format!("message numéro {i}")).await;
    }
    // « % » et « _ » sont des caractères ordinaires dans la recherche (pas des jokers SQL).
    let (st, v) = s.get(&format!("/communautes/{comm}/recherche?q=%25"), &a).await;
    assert_eq!(st, 200);
    assert_eq!(v.as_array().unwrap().len(), 0);
    // Limites absurdes : bornées, pas d'erreur serveur ni de réponse géante.
    let (st, v) = s.get(&format!("/salons/{salon}/messages?limite=999999999"), &a).await;
    assert!(st == 200 || st == 400);
    if st == 200 { assert!(v.as_array().unwrap().len() <= 100); }
    let (st, _) = s.get(&format!("/salons/{salon}/messages?limite=-5"), &a).await;
    assert!(st == 200 || st == 400);
}

// ───────────────────────────── BOLA / IDOR ─────────────────────────────

#[tokio::test]
async fn un_inconnu_ne_voit_rien_et_ne_peut_pas_deviner_ce_qui_existe() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let intrus = s.inscrire("intrus").await;
    let (comm, salon) = s.communaute(&a, "Secrets").await;
    let msg = s.message(&a, &salon, "contenu confidentiel").await;
    let mid = msg["id"].as_str().unwrap().to_string();
    let faux = concord_serveur::util::nouvel_id();
    let faux2 = concord_serveur::util::nouvel_id();
    let faux3 = concord_serveur::util::nouvel_id();
    let emoji = "%F0%9F%91%8D";

    // (méthode, modèle de chemin avec {c} {s} {m} {u}, corps)
    let cas: Vec<(Method, &str, Option<Value>)> = vec![
        (Method::GET, "/communautes/{c}", None),
        (Method::PATCH, "/communautes/{c}", Some(json!({"nom": "pirate"}))),
        (Method::POST, "/communautes/{c}/suppression", Some(json!({"confirmation": "Secrets"}))),
        (Method::POST, "/communautes/{c}/transfert", Some(json!({"utilisateur_id": "{i}"}))),
        (Method::POST, "/communautes/{c}/quitter", Some(json!({}))),
        (Method::GET, "/communautes/{c}/membres", None),
        (Method::PATCH, "/communautes/{c}/membres/{u}", Some(json!({"surnom": "x"}))),
        (Method::POST, "/communautes/{c}/membres/{u}/exclusion", Some(json!({}))),
        (Method::PUT, "/communautes/{c}/membres/{u}/sourdine", Some(json!({"duree_s": 60}))),
        (Method::PUT, "/communautes/{c}/bannis/{u}", Some(json!({}))),
        (Method::GET, "/communautes/{c}/bannis", None),
        (Method::POST, "/communautes/{c}/salons", Some(json!({"nom": "x", "genre": "texte"}))),
        (Method::POST, "/communautes/{c}/roles", Some(json!({"nom": "x"}))),
        (Method::POST, "/communautes/{c}/invitations", Some(json!({}))),
        (Method::GET, "/communautes/{c}/invitations", None),
        (Method::GET, "/communautes/{c}/journal", None),
        (Method::GET, "/communautes/{c}/recherche?q=confidentiel", None),
        (Method::PATCH, "/salons/{s}", Some(json!({"nom": "x"}))),
        (Method::DELETE, "/salons/{s}", None),
        (Method::GET, "/salons/{s}/droits", None),
        (Method::GET, "/salons/{s}/messages", None),
        (Method::POST, "/salons/{s}/messages", Some(json!({"texte": "intrusion"}))),
        (Method::GET, "/messages/{m}/fil", None),
        (Method::PATCH, "/messages/{m}", Some(json!({"texte": "modifié"}))),
        (Method::DELETE, "/messages/{m}", None),
        (Method::PUT, "/messages/{m}/reactions/EMOJI", None),
        (Method::DELETE, "/messages/{m}/reactions/EMOJI", None),
        (Method::GET, "/utilisateurs/{u}", None),
        (Method::GET, "/utilisateurs/{u}/appareils", None),
        (Method::POST, "/communautes/{c}/regles/acceptation", Some(json!({}))),
        (Method::GET, "/communautes/{c}/signalements", None),
        (Method::GET, "/communautes/{c}/signalements?traites=true", None),
        (Method::POST, "/messages/{m}/signalement", Some(json!({"motif": "spam"}))),
        (Method::POST, "/signalements/{m}/traitement", Some(json!({"decision": "traite"}))),
        (Method::GET, "/fichiers/{m}", None),
    ];
    for (m, modele, corps) in cas {
        let rendre = |c: &str, sa: &str, mi: &str, u: &str| -> (String, Option<Value>) {
            let chemin = modele.replace("{c}", c).replace("{s}", sa).replace("{m}", mi).replace("{u}", u).replace("EMOJI", emoji);
            let corps = corps.clone().map(|v| Value::String(v.to_string().replace("{i}", &intrus.id))).map(|v| serde_json::from_str(v.as_str().unwrap()).unwrap());
            (chemin, corps)
        };
        let (chemin_vrai, corps_vrai) = rendre(&comm, &salon, &mid, &a.id);
        let (chemin_faux, corps_faux) = rendre(&faux, &faux2, &faux3, &faux);
        let (st1, v1) = s.req(m.clone(), &chemin_vrai, Some(&intrus.jeton), corps_vrai).await;
        let (st2, v2) = s.req(m.clone(), &chemin_faux, Some(&intrus.jeton), corps_faux).await;
        assert!(st1 == 404 || st1 == 403, "{m} {chemin_vrai} → {st1} {v1} (un inconnu a eu accès !)");
        assert_eq!((st1, &v1), (st2, &v2), "{m} {modele} : la réponse change selon que la ressource existe (fuite d'information)");
        pas_de_fuite(&v1);
    }
    // Et rien n'a bougé.
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM communautes"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM membres WHERE utilisateur_id = (SELECT id FROM utilisateurs WHERE pseudo='intrus')"), 0);
    let (_, d) = s.get(&format!("/communautes/{comm}"), &a).await;
    assert_eq!(d["communaute"]["nom"], "Secrets");
}

// ───────────────────────────── Escalade de privilèges ─────────────────────────────

struct Decor {
    s: Srv,
    o: U,
    modo: U,
    gest: U,
    p: U,
    p2: U,
    comm: String,
    salon: String,
    r_modo: String,
    r_gest: String,
}

async fn decor() -> Decor {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let modo = s.inscrire("modo").await;
    let gest = s.inscrire("gestion").await;
    let p = s.inscrire("simple").await;
    let p2 = s.inscrire("simple2").await;
    let (comm, salon) = s.communaute(&o, "Cité").await;
    for u in [&modo, &gest, &p, &p2] {
        s.faire_rejoindre(&o, &comm, u).await;
    }
    let r_modo = s.role(&o, &comm, "Modo", EXCLURE | BANNIR | METTRE_EN_SOURDINE | GERER_MESSAGES | CREER_INVITATION).await;
    let r_gest = s.role(&o, &comm, "Gestionnaire", GERER_ROLES | GERER_SALONS).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r_modo}", modo.id), &o).await.0, 204);
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r_gest}", gest.id), &o).await.0, 204);
    Decor { s, o, modo, gest, p, p2, comm, salon, r_modo, r_gest }
}

#[tokio::test]
async fn un_membre_ordinaire_ne_peut_rien_administrer() {
    let d = decor().await;
    let (s, c) = (&d.s, &d.comm);
    let p = &d.p;
    let interdit = |st: u16, quoi: &str| assert!(st == 403 || st == 404, "{quoi} → {st} (devrait être refusé)");
    interdit(s.patch(&format!("/communautes/{c}"), p, json!({"nom": "Piraté"})).await.0, "renommer");
    interdit(s.post(&format!("/communautes/{c}/suppression"), p, json!({"confirmation": "Cité"})).await.0, "supprimer");
    interdit(s.post(&format!("/communautes/{c}/transfert"), p, json!({"utilisateur_id": p.id})).await.0, "se faire donner la communauté");
    interdit(s.post(&format!("/communautes/{c}/salons"), p, json!({"nom": "x", "genre": "texte"})).await.0, "créer un salon");
    interdit(s.delete(&format!("/salons/{}", d.salon), p).await.0, "supprimer un salon");
    interdit(s.patch(&format!("/salons/{}", d.salon), p, json!({"nom": "x"})).await.0, "modifier un salon");
    interdit(s.put(&format!("/salons/{}/droits/role/{}", d.salon, d.r_modo), p, json!({"autoriser": TOUTES, "refuser": 0})).await.0, "règles de salon");
    interdit(s.post(&format!("/communautes/{c}/roles"), p, json!({"nom": "x", "permissions": ADMINISTRATEUR})).await.0, "créer un rôle admin");
    interdit(s.put_vide(&format!("/communautes/{c}/membres/{}/roles/{}", p.id, d.r_modo), p).await.0, "se donner le rôle Modo");
    interdit(s.put_vide(&format!("/communautes/{c}/membres/{}/roles/{}", p.id, d.r_gest), p).await.0, "se donner le rôle Gestionnaire");
    interdit(s.patch(&format!("/communautes/{c}/roles/{}", d.r_modo), p, json!({"permissions": TOUTES})).await.0, "modifier un rôle");
    interdit(s.get(&format!("/communautes/{c}/journal"), p).await.0, "journal");
    interdit(s.get(&format!("/communautes/{c}/bannis"), p).await.0, "liste des bannis");
    interdit(s.post(&format!("/communautes/{c}/membres/{}/exclusion", d.p2.id), p, json!({})).await.0, "exclure");
    interdit(s.put(&format!("/communautes/{c}/bannis/{}", d.p2.id), p, json!({})).await.0, "bannir");
    interdit(s.put(&format!("/communautes/{c}/membres/{}/sourdine", d.p2.id), p, json!({"duree_s": 600})).await.0, "sourdine");
    interdit(s.patch(&format!("/communautes/{c}/membres/{}", d.o.id), p, json!({"surnom": "chef"})).await.0, "changer le surnom d'un autre");
    // … mais il peut changer son propre surnom.
    assert_eq!(s.patch(&format!("/communautes/{c}/membres/{}", p.id), p, json!({"surnom": "Pierrot"})).await.0, 200);
    // Supprimer ou modifier les messages des autres : non.
    let m = s.message(&d.p2, &d.salon, "message de simple2").await;
    let mid = m["id"].as_str().unwrap();
    interdit(s.delete(&format!("/messages/{mid}"), p).await.0, "supprimer le message d'un autre");
    interdit(s.patch(&format!("/messages/{mid}"), p, json!({"texte": "falsifié"})).await.0, "modifier le message d'un autre");
    // Même le propriétaire ne peut pas réécrire ce que quelqu'un d'autre a dit.
    interdit(s.patch(&format!("/messages/{mid}"), &d.o, json!({"texte": "falsifié"})).await.0, "propriétaire modifie le message d'un autre");
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages WHERE salon_id IS NOT NULL"), 1);
    let (_, det) = s.get(&format!("/communautes/{c}"), &d.o).await;
    assert_eq!(det["communaute"]["nom"], "Cité");
}

#[tokio::test]
async fn la_hierarchie_des_roles_est_respectee() {
    let d = decor().await;
    let (s, c) = (&d.s, &d.comm);
    // Le modérateur ne peut ni exclure, ni bannir, ni mettre en sourdine le propriétaire…
    for (m, chemin, corps) in [
        (Method::POST, format!("/communautes/{c}/membres/{}/exclusion", d.o.id), json!({})),
        (Method::PUT, format!("/communautes/{c}/bannis/{}", d.o.id), json!({})),
        (Method::PUT, format!("/communautes/{c}/membres/{}/sourdine", d.o.id), json!({"duree_s": 600})),
    ] {
        let (st, v) = s.req(m.clone(), &chemin, Some(&d.modo.jeton), Some(corps)).await;
        assert_eq!(st, 403, "{m} {chemin} : {v}");
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM bannis"), 0);
    // … ni se donner plus de droits qu'il n'en a : modifier son propre rôle (pas le droit de gérer les rôles).
    let (st, _) = s.patch(&format!("/communautes/{c}/roles/{}", d.r_modo), &d.modo, json!({"permissions": TOUTES})).await;
    assert_eq!(st, 403);
    // Le gestionnaire (GERER_ROLES) ne peut pas créer un rôle avec des droits qu'il n'a pas.
    let (st, v) = s.post(&format!("/communautes/{c}/roles"), &d.gest, json!({"nom": "Super", "permissions": ADMINISTRATEUR})).await;
    assert_eq!(st, 403, "{v}");
    let (st, _) = s.post(&format!("/communautes/{c}/roles"), &d.gest, json!({"nom": "Super2", "permissions": EXCLURE})).await;
    assert_eq!(st, 403, "il n'a pas EXCLURE, il ne peut pas l'accorder");
    // Il ne peut pas non plus modifier @everyone pour y mettre ADMINISTRATEUR.
    let (_, det) = s.get(&format!("/communautes/{c}"), &d.o).await;
    let defaut = det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let (st, _) = s.patch(&format!("/communautes/{c}/roles/{defaut}"), &d.gest, json!({"permissions": ADMINISTRATEUR})).await;
    assert_eq!(st, 403);
    // Ni donner à quelqu'un le rôle Modo (qui contient des droits qu'il n'a pas).
    let (st, _) = s.put_vide(&format!("/communautes/{c}/membres/{}/roles/{}", d.p.id, d.r_modo), &d.gest).await;
    assert_eq!(st, 403);
    // Mais il peut créer un rôle limité à ce qu'il possède.
    let (st, v) = s.post(&format!("/communautes/{c}/roles"), &d.gest, json!({"nom": "Salons", "permissions": GERER_SALONS})).await;
    assert_eq!(st, 201, "{v}");
    // Un modérateur exclut bien un membre ordinaire.
    let (st, _) = s.post(&format!("/communautes/{c}/membres/{}/exclusion", d.p2.id), &d.modo, json!({"raison": "test"})).await;
    assert_eq!(st, 204);
    // Un modérateur ne peut pas toucher un autre rôle équivalent ou supérieur (le gestionnaire est au même niveau ou au-dessus).
    // On vérifie surtout qu'il n'y a jamais eu de permission ADMINISTRATEUR créée.
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM roles WHERE permissions & {ADMINISTRATEUR} <> 0")), 0);
    // Valeurs de droits hors limites.
    let (st, _) = s.post(&format!("/communautes/{c}/roles"), &d.o, json!({"nom": "Hors", "permissions": 1u64 << 63})).await;
    assert_eq!(st, 400);
}

#[tokio::test]
async fn bannissement_expulsion_et_retour() {
    let d = decor().await;
    let (s, c) = (&d.s, &d.comm);
    let (st, _) = s.put(&format!("/communautes/{c}/bannis/{}", d.p2.id), &d.modo, json!({"raison": "spam"})).await;
    assert_eq!(st, 204);
    assert_eq!(s.get(&format!("/communautes/{c}"), &d.p2).await.0, 404, "un banni n'a plus accès");
    // Il ne peut pas revenir avec une invitation.
    let (_, inv) = s.post(&format!("/communautes/{c}/invitations"), &d.o, json!({})).await;
    let code = inv["code"].as_str().unwrap().to_string();
    let (st, _) = s.post(&format!("/invitations/{code}/rejoindre"), &d.p2, json!({})).await;
    assert!(st == 403 || st == 404 || st == 409, "un banni a pu revenir ({st})");
    assert_eq!(s.get(&format!("/communautes/{c}"), &d.p2).await.0, 404);
    // Il apparaît dans la liste des bannis (pour les modérateurs).
    let (st, v) = s.get(&format!("/communautes/{c}/bannis"), &d.modo).await;
    assert_eq!(st, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    // Débanni : il peut revenir.
    assert_eq!(s.delete(&format!("/communautes/{c}/bannis/{}", d.p2.id), &d.modo).await.0, 204);
    let (st, _) = s.post(&format!("/invitations/{code}/rejoindre"), &d.p2, json!({})).await;
    assert!(st == 200 || st == 201, "{st}");
    // Tout est journalisé.
    let (st, j) = s.get(&format!("/communautes/{c}/journal"), &d.o).await;
    assert_eq!(st, 200);
    let actions: Vec<String> = j.as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap().to_string()).collect();
    assert!(actions.iter().any(|a| a.contains("banni")), "{actions:?}");
}

// ───────────────────────────── Tailles et formats ─────────────────────────────

#[tokio::test]
async fn corps_enormes_ou_mal_formes_refuses_proprement() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&a, "Maison").await;
    let chemin = format!("/salons/{salon}/messages");
    // Corps de 1 Mio : refusé avant même d'être lu en entier.
    let st = s.brut(Method::POST, &chemin, Some(&a.jeton), vec![b'a'; 1024 * 1024]).await;
    assert_eq!(st, 413);
    // JSON valide mais énorme (200 Kio de texte).
    let gros = json!({"texte": "x".repeat(200_000)}).to_string().into_bytes();
    assert_eq!(s.brut(Method::POST, &chemin, Some(&a.jeton), gros).await, 413);
    // Messages trop longs (4001 caractères), vides, ou faits de blancs.
    for t in ["x".repeat(4001), String::new(), "   \n\t  ".into()] {
        assert_eq!(s.post(&chemin, &a, json!({"texte": t})).await.0, 400);
    }
    assert_eq!(s.post(&chemin, &a, json!({"texte": "x".repeat(4000)})).await.0, 201);
    // JSON cassé, mauvais types, imbrication profonde, champs inconnus, tableau au lieu d'objet.
    for corps in [
        b"{".to_vec(), b"null".to_vec(), b"[]".to_vec(), br#"{"texte": 12}"#.to_vec(), br#"{"texte": "a", "extra": true}"#.to_vec(),
        format!("{}1{}", "[".repeat(5000), "]".repeat(5000)).into_bytes(), vec![0xff, 0xfe, 0x00],
    ] {
        let st = s.brut(Method::POST, &chemin, Some(&a.jeton), corps).await;
        assert_eq!(st, 400, "corps invalide accepté ou erreur serveur");
    }
    // Sans en-tête JSON : refusé proprement.
    let (st, _) = s.req(Method::POST, &chemin, Some(&a.jeton), None).await;
    assert!(st == 400 || st == 415, "{st}");
    // Caractères de contrôle et marques de direction (usurpation visuelle).
    assert_eq!(s.post(&chemin, &a, json!({"texte": "a\u{0000}b"})).await.0, 400);
    assert_eq!(s.post(&chemin, &a, json!({"texte": "a\u{202e}b"})).await.0, 400);
    // Emoji trop long.
    let m = s.message(&a, &salon, "x").await;
    let mid = m["id"].as_str().unwrap();
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/{}", encoder(&"😀".repeat(10))), &a).await.0, 400);
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/{}", encoder("abc")), &a).await.0, 400);
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/{}", encoder("👍")), &a).await.0, 200);
}

#[tokio::test]
async fn en_tetes_de_securite_sur_toutes_les_reponses() {
    let s = demarrer().await;
    for chemin in ["/info", "/moi", "/n-importe-quoi"] {
        let (_, _, h) = s.req_complet(Method::GET, chemin, None, None).await;
        assert_eq!(h.get("x-content-type-options").map(|v| v.to_str().unwrap()), Some("nosniff"), "{chemin}");
        assert_eq!(h.get("cache-control").map(|v| v.to_str().unwrap()), Some("no-store"), "{chemin}");
        assert!(h.get("content-security-policy").is_some(), "{chemin}");
        assert!(h.get("access-control-allow-origin").is_none(), "pas de CORS : l'API n'est pas appelable depuis une page web quelconque");
        assert!(h.get("server").is_none(), "ne pas annoncer le logiciel");
    }
    // Pas de cookie : aucune attaque CSRF possible.
    let (_, _, h) = s.req_complet(Method::POST, "/connexion", None, Some(json!({"pseudo":"x","mot_de_passe":"y"}))).await;
    assert!(h.get("set-cookie").is_none());
}

#[tokio::test]
async fn les_codes_d_invitation_ne_sont_pas_lisibles_dans_la_base() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&o, "Cité").await;
    let (st, inv) = s.post(&format!("/communautes/{comm}/invitations"), &o, json!({"utilisations_max": 2})).await;
    assert_eq!(st, 201, "{inv}");
    let code = inv["code"].as_str().unwrap().to_string();
    // Dans la base : ni le code, ni rien qui ressemble au code.
    let lisible = s
        .e
        .db
        .avec(|c| {
            let mut st = c.prepare("SELECT code_hash, code_nonce, code_chiffre FROM invitations")?;
            let lignes: Vec<(String, Vec<u8>, Vec<u8>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
            let brut = code.replace('-', "");
            Ok(lignes.iter().any(|(h, n, ch)| {
                h.contains(&code) || ch.windows(4).any(|w| code.as_bytes().windows(4).any(|x| x == w)) || n.len() != 24 && h.contains(&brut)
            }))
        })
        .unwrap();
    assert!(!lisible, "le code d'invitation est lisible dans la base");
    // Les gestionnaires peuvent quand même le revoir, mais pas un membre ordinaire.
    let (st, liste) = s.get(&format!("/communautes/{comm}/invitations"), &o).await;
    assert_eq!(st, 200);
    assert_eq!(liste[0]["code"], code.as_str());
    s.faire_rejoindre(&o, &comm, &b).await;
    assert_eq!(s.get(&format!("/communautes/{comm}/invitations"), &b).await.0, 403);
    // Saisie tolérante (minuscules, sans tirets) mais toujours le même code.
    let c = s.inscrire("carol").await;
    let saisi = code.replace('-', "").to_lowercase();
    assert_eq!(s.get(&format!("/invitations/{saisi}"), &c).await.0, 200);
    // Révoquer : le code ne marche plus.
    assert_eq!(s.delete(&format!("/invitations/{code}"), &b).await.0, 403, "seul le créateur ou un gestionnaire révoque");
    assert_eq!(s.delete(&format!("/invitations/{code}"), &o).await.0, 204);
    assert_eq!(s.get(&format!("/invitations/{code}"), &c).await.0, 404);
    assert_eq!(s.post(&format!("/invitations/{code}/rejoindre"), &c, json!({})).await.0, 400);
}
