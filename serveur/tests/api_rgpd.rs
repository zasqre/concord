//! RGPD : politique, âge, export, effacement sans trace, durées de conservation.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::{AGE_MINIMUM, VERSION_POLITIQUE};
use concord_serveur::rgpd;
use concord_serveur::util::maintenant_ms;
use reqwest::Method;
use serde_json::{json, Value};

const JOUR_MS: i64 = 24 * 3600 * 1000;

// ───────────────────────────── Inscription ─────────────────────────────

#[tokio::test]
async fn l_inscription_exige_l_age_et_la_politique() {
    let s = demarrer().await;
    let (_, info) = s.req(Method::GET, "/info", None, None).await;
    assert_eq!(info["politique_version"], VERSION_POLITIQUE);
    assert_eq!(info["age_minimum"], AGE_MINIMUM);
    s.inscrire("alice").await;

    let base = |extra: Value| {
        let mut o = json!({"pseudo": "bobby", "mot_de_passe": MDP});
        for (k, v) in extra.as_object().unwrap() {
            o[k] = v.clone();
        }
        o
    };
    let cas = [
        ("rien du tout", base(json!({}))),
        ("âge non confirmé", base(json!({"politique_acceptee": VERSION_POLITIQUE, "age_confirme": false}))),
        ("âge seul", base(json!({"age_confirme": true}))),
        ("politique seule", base(json!({"politique_acceptee": VERSION_POLITIQUE}))),
        ("politique d'une autre version", base(json!({"age_confirme": true, "politique_acceptee": VERSION_POLITIQUE + 1}))),
        ("politique version 0", base(json!({"age_confirme": true, "politique_acceptee": 0}))),
    ];
    for (nom, corps) in cas {
        let (st, v) = s.req(Method::POST, "/inscription", None, Some(corps)).await;
        assert_eq!(st, 400, "{nom} : {v}");
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs"), 1, "un refus ne doit rien créer");

    let (st, v) = s.req(Method::POST, "/inscription", None, Some(insc(base(json!({}))))).await;
    assert_eq!(st, 201, "{v}");
    assert_eq!(v["moi"]["politique_acceptee"], VERSION_POLITIQUE);
    assert_eq!(v["moi"]["a_code_secours"], true);
    let code = v["code_secours"].as_str().expect("le code de secours est montré à l'inscription");
    assert_eq!(code.len(), 24);
    // Les preuves (acceptation, âge) sont datées, et le code n'est stocké qu'en empreinte.
    assert_eq!(s.compter("SELECT COUNT(*) FROM utilisateurs WHERE pseudo = 'bobby' AND politique_acceptee_le IS NOT NULL AND age_confirme_le IS NOT NULL"), 1);
    let hash: String = s.e.db.avec(|c| Ok(c.query_row("SELECT code_secours_hash FROM utilisateurs WHERE pseudo = 'bobby'", [], |r| r.get(0))?)).unwrap();
    assert!(!hash.contains(&code.replace('-', "")) && !hash.contains(code));
    // Une simple connexion ne remontre JAMAIS le code.
    let (_, c) = s.req(Method::POST, "/connexion", None, Some(json!({"pseudo": "bobby", "mot_de_passe": MDP}))).await;
    assert!(c.get("code_secours").is_none_or(|x| x.is_null()), "{c}");
}

// ───────────────────────────── Politique ─────────────────────────────

#[tokio::test]
async fn la_politique_est_publique_et_reflete_les_vrais_reglages() {
    let s = demarrer_avec(|c| {
        c.responsable = "Marie Dupont".into();
        c.contact = "marie@exemple.fr".into();
        c.conservation_journal_jours = 200;
        c.conservation_mp_jours = 30;
        c.stun = vec!["stun:stun.exemple.test:3478".into()];
    })
    .await;
    // Lisible SANS compte : on doit pouvoir la lire avant de s'inscrire.
    let (st, v) = s.req(Method::GET, "/confidentialite", None, None).await;
    assert_eq!(st, 200);
    assert_eq!(v["version"], VERSION_POLITIQUE);
    assert_eq!(v["responsable"], "Marie Dupont");
    let t = v["texte"].as_str().unwrap();
    for attendu in ["Marie Dupont", "marie@exemple.fr", "200 jours", "30 jours", "stun.exemple.test:3478", "15 ans", "CNIL", "Argon2id"] {
        assert!(t.contains(attendu), "la politique ne dit pas « {attendu} »");
    }
    assert!(!t.contains("Aucun serveur d'aide"));

    // Sans responsable ni serveur d'appel, elle le dit franchement au lieu de faire semblant.
    let s2 = demarrer_avec(|c| {
        c.responsable = String::new();
        c.contact = String::new();
    })
    .await;
    let (_, v) = s2.req(Method::GET, "/confidentialite", None, None).await;
    let t = v["texte"].as_str().unwrap();
    assert!(t.contains("pas encore indiqué"));
    assert!(t.contains("Aucun serveur d'aide à la connexion n'est configuré"));
}

#[tokio::test]
async fn une_nouvelle_version_de_la_politique_se_reaccepte() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    // Comme si la politique avait changé depuis son inscription.
    s.e.db.avec(|c| Ok(c.execute("UPDATE utilisateurs SET politique_version = 0", [])?)).unwrap();
    let (_, moi) = s.get("/moi", &a).await;
    assert_eq!(moi["politique_acceptee"], 0);
    assert_eq!(s.post("/moi/politique", &a, json!({"version": 0})).await.0, 400, "pas la version en vigueur");
    assert_eq!(s.post("/moi/politique", &a, json!({"version": VERSION_POLITIQUE + 5})).await.0, 400);
    assert_eq!(s.post("/moi/politique", &a, json!({"version": VERSION_POLITIQUE, "autre": 1})).await.0, 400);
    assert_eq!(s.req(Method::POST, "/moi/politique", None, Some(json!({"version": VERSION_POLITIQUE}))).await.0, 401);
    let (st, moi) = s.post("/moi/politique", &a, json!({"version": VERSION_POLITIQUE})).await;
    assert_eq!(st, 200, "{moi}");
    assert_eq!(moi["politique_acceptee"], VERSION_POLITIQUE);
}

// ───────────────────────────── Export ─────────────────────────────

#[tokio::test]
async fn l_export_contient_mes_donnees_et_aucun_secret_ni_donnee_d_autrui() {
    let s = demarrer_avec(|c| c.limites.export = (2, 3600)).await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let m_alice = s.message(&alice, &salon, "message d'alice, privé pour les autres").await;
    let m_bobby = s.message(&bobby, &salon, "bonjour, ceci est le texte de bobby").await;
    assert_eq!(s.put_vide(&format!("/messages/{}/reactions/%F0%9F%91%8D", m_alice["id"].as_str().unwrap()), &bobby).await.0, 200);
    assert_eq!(s.post(&format!("/messages/{}/signalement", m_alice["id"].as_str().unwrap()), &bobby, json!({"motif": "spam", "details": "pub"})).await.0, 204);
    assert_eq!(s.put_vide(&format!("/bloques/{}", alice.id), &bobby).await.0, 204);

    let (st, v) = s.get("/moi/export", &bobby).await;
    assert_eq!(st, 200, "{v}");
    let txt = v.to_string();
    assert_eq!(v["profil"]["pseudo"], "bobby");
    assert_eq!(v["profil"]["id"], bobby.id.as_str());
    assert_eq!(v["profil"]["politique_version_acceptee"], VERSION_POLITIQUE);
    assert_eq!(v["communautes"][0]["nom"], "Maison");
    assert_eq!(v["messages"].as_array().unwrap().len(), 1);
    assert_eq!(v["messages"][0]["texte"], "bonjour, ceci est le texte de bobby");
    assert_eq!(v["messages"][0]["id"], m_bobby["id"]);
    assert_eq!(v["messages_coupes"], false);
    assert_eq!(v["reactions"].as_array().unwrap().len(), 1);
    assert_eq!(v["signalements_faits"].as_array().unwrap().len(), 1);
    assert_eq!(v["signalements_faits"][0]["motif"], "spam");
    assert_eq!(v["personnes_bloquees"][0]["pseudo"], "alice");
    assert!(!v["sessions"].as_array().unwrap().is_empty());
    // Aucun secret : ni empreinte de mot de passe, ni jeton, ni code de secours.
    assert!(!txt.contains("$argon2"), "une empreinte de mot de passe est sortie");
    assert!(!txt.contains(&bobby.jeton), "un jeton est sorti");
    assert!(!txt.contains(&bobby.secours) && !txt.contains(&bobby.secours.replace('-', "")), "le code de secours est sorti");
    assert!(!txt.contains("jeton_hash"));
    // Aucune donnée d'une AUTRE personne que celles qu'il a lui-même bloquées : pas le message d'Alice.
    assert!(!txt.contains("message d'alice"));

    // Alice : elle voit qu'un signalement existe contre elle, mais pas QUI l'a fait.
    let (_, va) = s.get("/moi/export", &alice).await;
    assert_eq!(va["signalements_contre_tes_messages"], 1);
    assert!(!va.to_string().contains("bobby"), "l'identité de la personne qui signale ne doit pas fuiter");

    // Limité (c'est lourd) et réservé aux connectés.
    assert_eq!(s.get("/moi/export", &bobby).await.0, 200);
    assert_eq!(s.get("/moi/export", &bobby).await.0, 429);
    assert_eq!(s.req(Method::GET, "/moi/export", None, None).await.0, 401);
}

// ───────────────────────────── Effacement sans reste ─────────────────────────────

/// Le contenu de TOUTES les tables, à plat, pour y chercher ce qui n'aurait pas dû rester.
fn tout_le_contenu(s: &Srv) -> String {
    use rusqlite::types::ValueRef;
    s.e.db
        .avec(|c| {
            let mut out = String::new();
            let tables: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for t in tables {
                // Le nom vient de sqlite_master, jamais d'un utilisateur.
                let mut st = c.prepare(&format!("SELECT * FROM \"{t}\""))?;
                let n = st.column_count();
                let mut rows = st.query([])?;
                while let Some(r) = rows.next()? {
                    out.push_str(&t);
                    for i in 0..n {
                        out.push('|');
                        match r.get_ref(i)? {
                            ValueRef::Null => {}
                            ValueRef::Integer(x) => out.push_str(&x.to_string()),
                            ValueRef::Real(x) => out.push_str(&x.to_string()),
                            ValueRef::Text(b) | ValueRef::Blob(b) => out.push_str(&String::from_utf8_lossy(b)),
                        }
                    }
                    out.push('\n');
                }
            }
            Ok(out)
        })
        .unwrap()
}

async fn scenario_zoe(supprimer_messages: bool) {
    let s = demarrer().await;
    // Zoé est la PREMIÈRE inscrite : propriétaire du serveur, donc elle a aussi créé une invitation d'instance.
    let zoe = s.inscrire("zoe_a_effacer").await;
    assert_eq!(s.post("/invitations-serveur", &zoe, json!({"utilisations": 2})).await.0, 201);
    let bobby = s.inscrire("bobby").await;
    let carl = s.inscrire("carlito").await;
    let (comm, salon) = s.communaute(&bobby, "Maison").await;
    s.faire_rejoindre(&bobby, &comm, &zoe).await;
    s.faire_rejoindre(&bobby, &comm, &carl).await;
    let modo = s.role(&bobby, &comm, "Modo", GERER_MESSAGES | BANNIR | CREER_INVITATION | METTRE_EN_SOURDINE).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{modo}", zoe.id), &bobby).await.0, 204);

    // Ce que Zoé a fait.
    let m_bobby = s.message(&bobby, &salon, "salut tout le monde").await;
    let mid_bobby = m_bobby["id"].as_str().unwrap().to_string();
    s.message(&zoe, &salon, "premier message de zoé").await;
    let (st, rep) = s.post(&format!("/salons/{salon}/messages"), &zoe, json!({"texte": "en réponse", "reponse_a": mid_bobby})).await;
    assert_eq!(st, 201, "{rep}");
    assert_eq!(s.put_vide(&format!("/messages/{mid_bobby}/reactions/%F0%9F%91%8D"), &zoe).await.0, 200);
    assert_eq!(s.patch(&format!("/communautes/{comm}/membres/{}", zoe.id), &zoe, json!({"surnom": "Zozo"})).await.0, 200);
    assert_eq!(s.post(&format!("/messages/{mid_bobby}/signalement"), &zoe, json!({"motif": "autre", "details": "test"})).await.0, 204);
    assert_eq!(s.post(&format!("/communautes/{comm}/invitations"), &zoe, json!({})).await.0, 201);
    assert_eq!(s.put(&format!("/communautes/{comm}/bannis/{}", carl.id), &zoe, json!({"raison": "décision de zoé"})).await.0, 204);
    assert_eq!(s.put_vide(&format!("/bloques/{}", bobby.id), &zoe).await.0, 204);
    // Un fichier envoyé mais jamais attaché à un message.
    let png = b"\x89PNG\r\n\x1a\n0123456789".to_vec();
    let rep = s.televerser(&salon, &zoe, "joint.png", png).await;
    assert_eq!(rep.0, 201, "{:?}", rep.1);

    // Ce que les autres ont fait À PROPOS de Zoé (dans le journal, avec son pseudo dans la raison).
    assert_eq!(
        s.put(&format!("/communautes/{comm}/membres/{}/sourdine", zoe.id), &bobby, json!({"duree_s": 60, "raison": "zoe_a_effacer a été désagréable"})).await.0,
        204
    );
    assert_eq!(
        s.put(&format!("/salons/{salon}/droits/membre/{}", zoe.id), &bobby, json!({"autoriser": REAGIR, "refuser": 0})).await.0,
        204
    );
    assert_eq!(s.put_vide(&format!("/bloques/{}", zoe.id), &bobby).await.0, 204);

    // Messages privés (chiffrés : le serveur ne voit que des boîtes de réception).
    s.e.db
        .avec(|c| {
            for (de, a, id) in [(&zoe.id, &bobby.id, "mp1"), (&bobby.id, &zoe.id, "mp2")] {
                c.execute(
                    "INSERT INTO appareils (utilisateur_id, appareil_id, cle_identite, cle_signature, signature, cree_le) VALUES (?1, 'app1', 'k', 'k', 's', 1)",
                    [de],
                )
                .ok();
                c.execute(
                    "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le) VALUES (?1, ?2, 'app1', ?3, 'app1', 0, 'chiffre', 1)",
                    rusqlite::params![id, de, a],
                )?;
            }
            Ok(())
        })
        .unwrap();

    // Avant : le tableau contient bien des traces de Zoé (sinon le test ne prouverait rien).
    let avant = tout_le_contenu(&s).to_lowercase();
    assert!(avant.contains(&zoe.id.to_lowercase()));
    assert!(avant.contains("zoe_a_effacer"));
    assert!(avant.contains("zozo"));

    // Suppression.
    let (st, v) = s.post("/moi/suppression", &zoe, json!({"mot_de_passe": MDP, "supprimer_messages": supprimer_messages})).await;
    assert_eq!(st, 204, "{v}");

    // Après : plus AUCUNE trace, dans AUCUNE table.
    let apres = tout_le_contenu(&s).to_lowercase();
    for (quoi, motif) in [("son identifiant", zoe.id.to_lowercase()), ("son pseudo", "zoe_a_effacer".to_string()), ("son surnom", "zozo".to_string())] {
        if let Some(i) = apres.find(&motif) {
            let debut = apres[..i].rfind('\n').map_or(0, |x| x + 1);
            let fin = apres[i..].find('\n').map_or(apres.len(), |x| i + x);
            panic!("{quoi} est resté dans la base : {}", &apres[debut..fin]);
        }
    }
    // L'historique de la communauté, lui, reste utile : il dit seulement qu'« une personne » a été visée.
    assert!(s.compter("SELECT COUNT(*) FROM journal WHERE action = 'membre_banni' AND acteur_id IS NULL") >= 1);
    assert!(s.compter("SELECT COUNT(*) FROM journal WHERE action = 'membre_sourdine' AND cible_id IS NULL AND details = ''") >= 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_boite"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_instance WHERE cree_par IS NOT NULL"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM fichiers"), 0);
    let messages_de_zoe_restants = s.compter("SELECT COUNT(*) FROM messages WHERE auteur_id IS NULL");
    if supprimer_messages {
        assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 1, "seul le message de bobby doit rester");
        assert_eq!(messages_de_zoe_restants, 0);
    } else {
        assert_eq!(messages_de_zoe_restants, 2, "ses messages restent, sans nom");
        let (_, h) = s.get(&format!("/salons/{salon}/messages"), &bobby).await;
        let anonymes = h.as_array().unwrap().iter().filter(|m| m["auteur_id"].is_null()).count();
        assert_eq!(anonymes, 2);
        assert!(h.to_string().contains("Utilisateur supprimé"));
    }
    // Elle n'existe plus nulle part : ni en session, ni en profil, ni en membre.
    assert_eq!(s.get("/moi", &zoe).await.0, 401);
    assert_eq!(s.get(&format!("/utilisateurs/{}", zoe.id), &bobby).await.0, 404);
    let (_, membres) = s.get(&format!("/communautes/{comm}/membres"), &bobby).await;
    assert!(!membres.to_string().contains("zoe_a_effacer"));
}

#[tokio::test]
async fn supprimer_son_compte_et_ses_messages_ne_laisse_aucune_trace() {
    scenario_zoe(true).await;
}

#[tokio::test]
async fn supprimer_son_compte_en_gardant_ses_messages_les_rend_anonymes() {
    scenario_zoe(false).await;
}

// ───────────────────────────── Durées de conservation ─────────────────────────────

#[tokio::test]
async fn les_donnees_trop_vieilles_sont_effacees_les_autres_restent() {
    let s = demarrer_avec(|c| {
        c.conservation_journal_jours = 30;
        c.conservation_mp_jours = 7;
    })
    .await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let m = s.message(&alice, &salon, "un message signalé").await;
    let mid = m["id"].as_str().unwrap();
    assert_eq!(s.post(&format!("/messages/{mid}/signalement"), &bobby, json!({"motif": "spam"})).await.0, 204);
    let (_, liste) = s.get(&format!("/communautes/{comm}/signalements"), &alice).await;
    let sid = liste[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&format!("/signalements/{sid}/traitement"), &alice, json!({"decision": "classe"})).await.0, 204);
    // Un deuxième signalement, lui, n'est pas traité.
    let m2 = s.message(&alice, &salon, "un autre message signalé").await;
    assert_eq!(s.post(&format!("/messages/{}/signalement", m2["id"].as_str().unwrap()), &bobby, json!({"motif": "spam"})).await.0, 204);

    let png = b"\x89PNG\r\n\x1a\n0123456789".to_vec();
    assert_eq!(s.televerser(&salon, &alice, "vieux.png", png.clone()).await.0, 201);
    assert_eq!(s.televerser(&salon, &alice, "recent.png", png).await.0, 201);
    let maintenant = maintenant_ms();
    s.e.db
        .avec(|c| {
            // Journal : un vieux, un récent.
            for (id, age) in [("j-vieux", 40), ("j-recent", 5)] {
                c.execute(
                    "INSERT INTO journal (id, communaute_id, acteur_id, action, cible_id, details, cree_le) VALUES (?1, ?2, NULL, 'x', NULL, '', ?3)",
                    rusqlite::params![id, comm, maintenant - age * JOUR_MS],
                )?;
            }
            // Messages privés en attente : un de 10 jours, un de 2 jours.
            for (id, age) in [("mp-vieux", 10), ("mp-recent", 2)] {
                c.execute(
                    "INSERT INTO mp_boite (id, de_utilisateur, de_appareil, a_utilisateur, a_appareil, genre, corps, cree_le) VALUES (?1, ?2, 'a', ?3, 'a', 0, 'c', ?4)",
                    rusqlite::params![id, bobby.id, alice.id, maintenant - age * JOUR_MS],
                )?;
            }
            // Le signalement traité date de 100 jours ; le fichier « vieux.png » d'il y a 2 heures.
            c.execute("UPDATE signalements SET traite_le = ?1 WHERE traite_le IS NOT NULL", [maintenant - 100 * JOUR_MS])?;
            c.execute("UPDATE fichiers SET cree_le = ?1 WHERE nom = 'vieux.png'", [maintenant - 2 * 3600 * 1000])?;
            // Une session expirée.
            c.execute("UPDATE sessions SET expire_le = ?1 WHERE utilisateur_id = ?2", rusqlite::params![maintenant - 1000, bobby.id])?;
            Ok(())
        })
        .unwrap();

    let p = rgpd::purger(&s.e).unwrap();
    assert_eq!(p.journal, 1);
    assert_eq!(p.messages_prives, 1);
    assert_eq!(p.signalements, 1);
    assert_eq!(p.fichiers_orphelins, 1);
    assert_eq!(p.sessions, 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM journal WHERE id = 'j-recent'"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM journal WHERE id = 'j-vieux'"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM mp_boite WHERE id = 'mp-recent'"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM signalements WHERE traite_le IS NULL"), 1, "le signalement en cours doit rester");
    assert_eq!(s.compter("SELECT COUNT(*) FROM fichiers WHERE nom = 'recent.png'"), 1);
    // Rien d'autre à faire : un deuxième passage ne trouve plus rien.
    assert_eq!(rgpd::purger(&s.e).unwrap(), rgpd::Purge::default());
}

fn petit_png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&32u32.to_be_bytes());
    v.extend_from_slice(&32u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend(std::iter::repeat_n(0x5Au8, 200));
    v
}

#[tokio::test]
async fn contacts_images_invitations_et_bots_sont_exportes_puis_effaces_avec_le_compte() {
    let s = demarrer().await;
    let owner = s.inscrire("proprio").await;
    let zoe = s.inscrire("zoe_a_effacer").await;
    let bobby = s.inscrire("bobby").await;
    let carl = s.inscrire("carlito").await;
    let dana = s.inscrire("danadana").await;
    let (comm, _) = s.communaute(&owner, "Maison").await;
    s.faire_rejoindre(&owner, &comm, &zoe).await;

    // Zoé : photo + bannière + couleur, un contact accepté, une demande envoyée, une demande reçue,
    // une invitation reçue, une invitation envoyée, un bot créé.
    assert_eq!(s.octets(Method::PUT, "/moi/avatar", Some(&zoe.jeton), petit_png()).await.0, 200);
    assert_eq!(s.octets(Method::PUT, "/moi/banniere", Some(&zoe.jeton), petit_png()).await.0, 200);
    assert_eq!(s.patch("/moi", &zoe, json!({"couleur": "#aa3355"})).await.0, 200);
    s.put_vide(&format!("/contacts/{}", bobby.id), &zoe).await;
    s.put_vide(&format!("/contacts/{}", zoe.id), &bobby).await; // contacts
    s.put_vide(&format!("/contacts/{}", carl.id), &zoe).await; // envoyée
    s.put_vide(&format!("/contacts/{}", zoe.id), &dana).await; // reçue
    let (c2, _) = s.communaute(&bobby, "Chez Bobby").await;
    assert_eq!(s.post(&format!("/communautes/{c2}/inviter"), &bobby, json!({"utilisateur_id": zoe.id})).await.0, 201);
    let modo = s.role(&owner, &comm, "Admin", GERER_BOTS | CREER_INVITATION).await;
    s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{modo}", zoe.id), &owner).await;
    assert_eq!(s.post(&format!("/communautes/{comm}/inviter"), &zoe, json!({"utilisateur_id": carl.id})).await.0, 201);
    let (st, bot) = s.post(&format!("/communautes/{comm}/bots"), &zoe, json!({"nom": "robotzoe"})).await;
    assert_eq!(st, 201, "{bot}");

    let (st, v) = s.get("/moi/export", &zoe).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["profil"]["couleur_de_profil"], "#aa3355");
    let genres: Vec<&str> = v["images_de_profil"].as_array().unwrap().iter().map(|i| i["genre"].as_str().unwrap()).collect();
    assert_eq!(genres, ["avatar", "banniere"]);
    assert_eq!(v["contacts"][0]["pseudo"], "bobby");
    let sens: Vec<&str> = v["demandes_de_contact"].as_array().unwrap().iter().map(|d| d["sens"].as_str().unwrap()).collect();
    assert!(sens.contains(&"envoyee") && sens.contains(&"recue"), "{sens:?}");
    let inv: Vec<&str> = v["invitations_a_des_communautes"].as_array().unwrap().iter().map(|d| d["sens"].as_str().unwrap()).collect();
    assert!(inv.contains(&"recue") && inv.contains(&"envoyee"), "{inv:?}");
    assert_eq!(v["bots_crees"][0]["nom"], "robotzoe");
    // L'export ne contient ni les octets de l'image ni le jeton du bot.
    assert!(!v.to_string().contains(bot["jeton"].as_str().unwrap()));

    // Zoé est administratrice d'une communauté qu'elle ne possède pas : elle peut supprimer son compte.
    let avant = tout_le_contenu(&s).to_lowercase();
    assert!(avant.contains(&zoe.id.to_lowercase()));
    assert_eq!(s.post("/moi/suppression", &zoe, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await.0, 204);
    let apres = tout_le_contenu(&s).to_lowercase();
    for (quoi, motif) in [("son identifiant", zoe.id.to_lowercase()), ("son pseudo", "zoe_a_effacer".to_string())] {
        if let Some(i) = apres.find(&motif) {
            let debut = apres[..i].rfind('\n').map_or(0, |x| x + 1);
            let fin = apres[i..].find('\n').map_or(apres.len(), |x| i + x);
            panic!("{quoi} est resté dans la base : {}", &apres[debut..fin]);
        }
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM images"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM contacts"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM demandes_contact"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 0);
    // Le bot qu'elle a créé reste (il appartient à la communauté), mais sans lien avec elle.
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots WHERE cree_par IS NULL"), 1);
}
