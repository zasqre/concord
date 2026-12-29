//! Bots importables : analyse automatique, approbation par une personne, plafond de droits, liens limités,
//! suspension, listes du serveur (vérifiés / interdits), et bots intégrés (Bienvenue, Rappels).

mod commun;
use commun::*;
use serde_json::{json, Value};

fn manifeste(nom: &str, droits: &[&str], hotes: &[&str]) -> Value {
    json!({
        "schema": "concord-bot/1",
        "nom": nom,
        "description": "Un petit bot de test",
        "auteur": "Équipe de test",
        "version": "1.0.0",
        "droits": droits,
        "hotes": hotes,
        "commandes": [{"nom": "salut", "description": "Dit bonjour"}]
    })
}

async fn analyser(s: &Srv, u: &U, comm: &str, m: &Value) -> (u16, Value) {
    s.post(&format!("/communautes/{comm}/bots/analyse"), u, json!({"manifeste": m.to_string()})).await
}

fn constats(a: &Value, code: &str) -> bool {
    a["constats"].as_array().unwrap().iter().any(|c| c["code"] == code)
}

#[tokio::test]
async fn l_analyse_refuse_ce_qui_est_dangereux_et_explique_pourquoi() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;

    // Sans le droit « gérer les bots », rien : ni analyse, ni demande.
    let bon = manifeste("meteo-bot", &["ENVOYER_MESSAGES"], &[]);
    assert_eq!(analyser(&s, &bobby, &comm, &bon).await.0, 403);

    // Un manifeste raisonnable : risque « moyen » (il écrit), aucun blocage.
    let (st, a) = analyser(&s, &alice, &comm, &bon).await;
    assert_eq!(st, 200, "{a}");
    assert_eq!(a["refuse"], false);
    assert_eq!(a["risque"], "moyen");
    assert_eq!(a["empreinte"].as_str().unwrap().len(), 64);
    assert!(a["droits"].as_array().unwrap().contains(&json!("ENVOYER_MESSAGES")));
    // Lecture seule : risque faible.
    let (_, a) = analyser(&s, &alice, &comm, &manifeste("lecteur", &["LIRE_HISTORIQUE", "REAGIR"], &[])).await;
    assert_eq!(a["risque"], "faible");

    let cas: Vec<(&str, Value, &str)> = vec![
        ("administrateur", manifeste("pirate", &["ADMINISTRATEUR"], &[]), "droit_interdit"),
        ("gérer les rôles", manifeste("pirate", &["GERER_ROLES"], &[]), "droit_interdit"),
        ("gérer les bots", manifeste("pirate", &["GERER_BOTS"], &[]), "droit_interdit"),
        ("inviter", manifeste("pirate", &["CREER_INVITATION"], &[]), "droit_interdit"),
        ("droit inventé", manifeste("pirate", &["TOUT_FAIRE"], &[]), "droit_inconnu"),
        ("http", manifeste("pirate", &[], &["http://exemple.fr"]), "hote_invalide"),
        ("adresse IP", manifeste("pirate", &[], &["10.0.0.5"]), "hote_invalide"),
        ("réseau privé", manifeste("pirate", &[], &["nas.local"]), "hote_prive"),
        ("localhost", manifeste("pirate", &[], &["localhost"]), "hote_invalide"),
        ("imitation de lettres", manifeste("pirate", &[], &["xn--pple-43d.com"]), "hote_punycode"),
        ("raccourcisseur", manifeste("pirate", &[], &["bit.ly"]), "hote_raccourcisseur"),
        ("nom d'équipe", manifeste("Support", &[], &[]), "nom"),
        ("nom d'équipe maquillé", manifeste("4dm1n", &[], &[]), "nom_reserve"),
        ("nom pris", manifeste("bobby", &[], &[]), "nom_pris"),
    ];
    for (quoi, m, code) in cas {
        let (st, a) = analyser(&s, &alice, &comm, &m).await;
        assert_eq!(st, 200, "{quoi}: {a}");
        assert_eq!(a["refuse"], true, "{quoi} aurait dû être refusé : {a}");
        assert_eq!(a["risque"], "refuse", "{quoi}");
        assert!(constats(&a, code), "{quoi} : le constat « {code} » manque : {a}");
        // …et la demande elle-même est refusée avec la raison.
        let (st, v) = s.post(&format!("/communautes/{comm}/bots/imports"), &alice, json!({"manifeste": m.to_string()})).await;
        assert_eq!(st, 400, "{quoi}: {v}");
    }

    // Texte qui n'est pas un manifeste, champ en trop, mauvais format, trop gros.
    for (quoi, brut) in [
        ("pas du JSON", "coucou".to_string()),
        ("champ inconnu", json!({"schema":"concord-bot/1","nom":"x1y","auteur":"a","version":"1","est_admin":true}).to_string()),
        ("mauvais schéma", json!({"schema":"autre/9","nom":"gentil","auteur":"a","version":"1"}).to_string()),
        ("énorme", format!("{{\"schema\":\"concord-bot/1\",\"nom\":\"gentil\",\"auteur\":\"a\",\"version\":\"1\",\"description\":\"{}\"}}", "x".repeat(20_000))),
    ] {
        let (st, a) = s.post(&format!("/communautes/{comm}/bots/analyse"), &alice, json!({"manifeste": brut})).await;
        assert_eq!(st, 200, "{quoi}: {a}");
        assert_eq!(a["refuse"], true, "{quoi}: {a}");
    }

    // Les mots d'hameçonnage et les droits de modération montent le risque.
    let mut arnaque = manifeste("cadeau-bot", &["ENVOYER_MESSAGES"], &[]);
    arnaque["description"] = json!("Vérifie ton compte avec ton mot de passe pour gagner un cadeau gratuit");
    let (_, a) = analyser(&s, &alice, &comm, &arnaque).await;
    assert_eq!(a["risque"], "eleve", "{a}");
    assert!(constats(&a, "mots_suspects"));
    let (_, a) = analyser(&s, &alice, &comm, &manifeste("moderateur-auto", &["GERER_MESSAGES", "METTRE_EN_SOURDINE"], &[])).await;
    assert_eq!(a["risque"], "eleve");
    assert!(constats(&a, "droit_eleve"));
    // Un site déclaré sans politique de confidentialité : remarque, risque au moins moyen.
    let (_, a) = analyser(&s, &alice, &comm, &manifeste("api-bot", &["LIRE_HISTORIQUE"], &["api.exemple.fr"])).await;
    assert!(constats(&a, "confidentialite_manquante"), "{a}");
    assert_eq!(a["risque"], "moyen");
    // Rien n'a été enregistré par une simple analyse.
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots_imports"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots"), 0);
}

#[tokio::test]
async fn approbation_plafond_de_droits_et_liens_limites() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    s.faire_rejoindre(&alice, &comm, &carol).await;
    // Bobby gère les bots mais n'est pas administrateur.
    let r = s.role(&alice, &comm, "Robotier", concord_protocole::perms::GERER_BOTS).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r}", bobby.id), &alice).await.0, 204);

    let m = manifeste("citoyen", &["ENVOYER_MESSAGES", "LIRE_HISTORIQUE"], &["exemple.fr"]);
    let (st, imp) = s.post(&format!("/communautes/{comm}/bots/imports"), &bobby, json!({"manifeste": m.to_string()})).await;
    assert_eq!(st, 201, "{imp}");
    assert_eq!(imp["statut"], "en_attente");
    let iid = imp["id"].as_str().unwrap().to_string();
    // Même manifeste deux fois : refusé, il attend déjà.
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/imports"), &bobby, json!({"manifeste": m.to_string()})).await.0, 409);
    // Personne d'autre ne voit la liste.
    assert_eq!(s.get(&format!("/communautes/{comm}/bots/imports"), &carol).await.0, 403);
    // Pas de bot tant que personne n'a approuvé.
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots"), 0);

    let url = format!("/communautes/{comm}/bots/imports/{iid}/approbation");
    // Sans confirmation : non.
    assert_eq!(s.post(&url, &bobby, json!({"droits": ["ENVOYER_MESSAGES"], "confirmation": false})).await.0, 400);
    // Plus de droits que demandé : non.
    assert_eq!(s.post(&url, &bobby, json!({"droits": ["ENVOYER_MESSAGES", "GERER_MESSAGES"], "confirmation": true})).await.0, 400);
    // On n'accorde que l'écriture (pas la lecture de l'historique) : c'est ce plafond qui compte.
    let (st, rep) = s.post(&url, &bobby, json!({"droits": ["ENVOYER_MESSAGES"], "confirmation": true})).await;
    assert_eq!(st, 201, "{rep}");
    assert_eq!(rep["bot"]["origine"], "importe");
    assert_eq!(rep["bot"]["utilisateur"]["bot"], true);
    let plafond = rep["bot"]["droits_max"].as_u64().unwrap();
    assert_eq!(plafond, concord_protocole::perms::VOIR_SALON | concord_protocole::perms::ENVOYER_MESSAGES);
    let robot = U { id: rep["bot"]["utilisateur"]["id"].as_str().unwrap().into(), pseudo: "citoyen".into(), jeton: rep["jeton"].as_str().unwrap().into(), secours: String::new() };
    // Une demande ne s'approuve qu'une fois.
    assert_eq!(s.post(&url, &bobby, json!({"droits": ["ENVOYER_MESSAGES"], "confirmation": true})).await.0, 409);

    // Il écrit…
    let msg = s.message(&alice, &salon, "salut tout le monde").await;
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot, json!({"texte": "Bonjour !"})).await.0, 201);
    // …mais n'a PAS les droits du rôle « tout le monde » en plus : il ne peut pas réagir.
    let mid = msg["id"].as_str().unwrap();
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/%F0%9F%91%8D"), &robot).await.0, 403);
    // Ni l'historique (il ne l'a pas reçu).
    assert_eq!(s.get(&format!("/salons/{salon}/messages"), &robot).await.0, 403);
    // Même si un administrateur lui donne un rôle puissant, le plafond tient.
    let puissant = s.role(&alice, &comm, "Modos", concord_protocole::perms::GERER_MESSAGES | concord_protocole::perms::REAGIR).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{puissant}", robot.id), &alice).await.0, 204);
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/%F0%9F%91%8D"), &robot).await.0, 403);
    assert_eq!(s.delete(&format!("/messages/{mid}"), &robot).await.0, 403);

    // Liens : seulement vers les sites déclarés (et leurs sous-domaines).
    let salon_post = format!("/salons/{salon}/messages");
    assert_eq!(s.post(&salon_post, &robot, json!({"texte": "Infos : https://exemple.fr/page"})).await.0, 201);
    assert_eq!(s.post(&salon_post, &robot, json!({"texte": "https://docs.exemple.fr/x"})).await.0, 201);
    for mauvais in ["https://pirate.example.org/connexion", "www.arnaque.com", "http://exemple.fr.pirate.net/x", "https://exemple.fr@pirate.net/"] {
        let (st, v) = s.post(&salon_post, &robot, json!({"texte": format!("clique {mauvais}")})).await;
        assert_eq!(st, 403, "{mauvais} aurait dû être refusé : {v}");
    }
    // Une personne ordinaire n'est pas concernée.
    assert_eq!(s.post(&salon_post, &carol, json!({"texte": "https://autre-site.org"})).await.0, 201);

    // Le bot figure dans la liste, avec son plafond, et le journal garde la trace des décisions.
    let (_, liste) = s.get(&format!("/communautes/{comm}/bots"), &alice).await;
    assert_eq!(liste.as_array().unwrap()[0]["hotes"], json!(["exemple.fr"]));
    let (_, j) = s.get(&format!("/communautes/{comm}/journal"), &alice).await;
    let actions: Vec<String> = j.as_array().unwrap().iter().filter_map(|x| x["action"].as_str().map(str::to_string)).collect();
    assert!(actions.contains(&"bot_import_demande".to_string()) && actions.contains(&"bot_importe".to_string()), "{actions:?}");

    // Un bot ne peut jamais devenir propriétaire.
    assert_eq!(s.post(&format!("/communautes/{comm}/transfert"), &alice, json!({"utilisateur_id": robot.id})).await.0, 400);
}

#[tokio::test]
async fn un_risque_eleve_demande_un_administrateur_et_on_peut_refuser() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let r = s.role(&alice, &comm, "Robotier", concord_protocole::perms::GERER_BOTS).await;
    s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r}", bobby.id), &alice).await;

    let m = manifeste("modo-auto", &["GERER_MESSAGES", "ENVOYER_MESSAGES"], &[]);
    let (_, imp) = s.post(&format!("/communautes/{comm}/bots/imports"), &bobby, json!({"manifeste": m.to_string()})).await;
    let iid = imp["id"].as_str().unwrap();
    assert_eq!(imp["analyse"]["risque"], "eleve");
    let url = format!("/communautes/{comm}/bots/imports/{iid}/approbation");
    // Bobby (gère les bots, pas administrateur) ne peut pas l'approuver.
    assert_eq!(s.post(&url, &bobby, json!({"droits": ["GERER_MESSAGES"], "confirmation": true})).await.0, 403);
    // Alice (propriétaire) peut, en choisissant de ne PAS lui donner la modération.
    let (st, rep) = s.post(&url, &alice, json!({"droits": ["ENVOYER_MESSAGES"], "confirmation": true})).await;
    assert_eq!(st, 201, "{rep}");

    // Refuser une demande : elle ne crée rien.
    let m2 = manifeste("autre-bot", &["REAGIR"], &[]);
    let (_, imp2) = s.post(&format!("/communautes/{comm}/bots/imports"), &bobby, json!({"manifeste": m2.to_string()})).await;
    let id2 = imp2["id"].as_str().unwrap();
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/imports/{id2}/refus"), &alice, json!({})).await.0, 204);
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/imports/{id2}/approbation"), &alice, json!({"droits": [], "confirmation": true})).await.0, 409);
    assert_eq!(s.compter("SELECT COUNT(*) FROM bots"), 1);
    // Les autres communautés n'y ont pas accès.
    let (autre, _) = s.communaute(&alice, "Autre").await;
    assert_eq!(s.post(&format!("/communautes/{autre}/bots/imports/{id2}/refus"), &alice, json!({})).await.0, 404);
}

#[tokio::test]
async fn suspension_listes_du_serveur_et_empreinte() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await; // propriétaire du serveur
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;

    let m = manifeste("suspect", &["ENVOYER_MESSAGES"], &[]);
    let emp = analyser(&s, &alice, &comm, &m).await.1["empreinte"].as_str().unwrap().to_string();
    // Seule la personne qui gère le serveur tient les listes.
    assert_eq!(s.put(&format!("/bots/verifies/{emp}"), &bobby, json!({"nom": "x"})).await.0, 403);
    assert_eq!(s.get("/bots/bloques", &bobby).await.0, 403);
    assert_eq!(s.put("/bots/verifies/pas-une-empreinte", &alice, json!({})).await.0, 400);
    // Vérifié : le rapport le dit, et un manifeste légèrement différent ne l'est plus.
    assert_eq!(s.put(&format!("/bots/verifies/{emp}"), &alice, json!({"nom": "suspect", "note": "relu"})).await.0, 204);
    let (_, a) = analyser(&s, &alice, &comm, &m).await;
    assert_eq!(a["verifie"], true);
    let mut modifie = m.clone();
    modifie["version"] = json!("1.0.1");
    assert_eq!(analyser(&s, &alice, &comm, &modifie).await.1["verifie"], false);
    // L'ordre des droits ne change pas l'empreinte.
    let m_ordre = manifeste("suspect", &["ENVOYER_MESSAGES"], &[]);
    assert_eq!(analyser(&s, &alice, &comm, &m_ordre).await.1["empreinte"], json!(emp));

    let (_, imp) = s.post(&format!("/communautes/{comm}/bots/imports"), &alice, json!({"manifeste": m.to_string()})).await;
    let iid = imp["id"].as_str().unwrap();
    let (_, rep) = s.post(&format!("/communautes/{comm}/bots/imports/{iid}/approbation"), &alice, json!({"droits": ["ENVOYER_MESSAGES"], "confirmation": true})).await;
    assert_eq!(rep["bot"]["verifie"], true);
    let bid = rep["bot"]["utilisateur"]["id"].as_str().unwrap().to_string();
    let robot = U { id: bid.clone(), pseudo: "suspect".into(), jeton: rep["jeton"].as_str().unwrap().into(), secours: String::new() };
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot, json!({"texte": "coucou"})).await.0, 201);

    // Suspension : le jeton cesse de marcher tout de suite, et ne revient pas par « nouveau jeton ».
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/{bid}/suspension"), &bobby, json!({})).await.0, 403);
    let (st, b) = s.post(&format!("/communautes/{comm}/bots/{bid}/suspension"), &alice, json!({})).await;
    assert_eq!(st, 200, "{b}");
    assert_eq!(b["suspendu"], true);
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot, json!({"texte": "encore"})).await.0, 401);
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/{bid}/jeton"), &alice, json!({})).await.0, 409);
    // Réactivation : un NOUVEAU jeton, l'ancien reste mort.
    let (st, r) = s.delete(&format!("/communautes/{comm}/bots/{bid}/suspension"), &alice).await;
    assert_eq!(st, 200, "{r}");
    let neuf = r["jeton"].as_str().unwrap().to_string();
    assert_ne!(neuf, robot.jeton);
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot, json!({"texte": "ancien"})).await.0, 401);
    let robot2 = U { jeton: neuf, ..robot.clone() };
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot2, json!({"texte": "neuf"})).await.0, 201);

    // Liste noire : le manifeste ne peut plus être demandé, et les bots déjà créés avec lui sont suspendus partout.
    let (st, n) = s.put(&format!("/bots/bloques/{emp}"), &alice, json!({"note": "arnaque connue"})).await;
    assert_eq!(st, 200, "{n}");
    assert_eq!(n, json!(1));
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &robot2, json!({"texte": "toujours là ?"})).await.0, 401);
    let (_, a) = analyser(&s, &alice, &comm, &m).await;
    assert_eq!(a["refuse"], true);
    assert!(constats(&a, "liste_noire"));
    assert_eq!(a["verifie"], false, "une liste noire annule la vérification");
    assert_eq!(s.post(&format!("/communautes/{comm}/bots/imports"), &alice, json!({"manifeste": m.to_string()})).await.0, 400);
    let (_, bots) = s.get(&format!("/communautes/{comm}/bots"), &alice).await;
    assert_eq!(bots.as_array().unwrap()[0]["suspendu"], true);
    // On peut lever l'interdiction.
    assert_eq!(s.delete(&format!("/bots/bloques/{emp}"), &alice).await.0, 204);
    // (Le nom reste pris par le bot déjà créé : seul le constat « liste noire » disparaît.)
    let (_, a) = analyser(&s, &alice, &comm, &m).await;
    assert!(!constats(&a, "liste_noire"));
}

#[tokio::test]
async fn bots_integres_bienvenue_et_rappels() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;

    // Bienvenue : demande un salon, un seul par communauté.
    let url = format!("/communautes/{comm}/bots/integres");
    assert_eq!(s.post(&url, &alice, json!({"genre": "bienvenue"})).await.0, 400);
    assert_eq!(s.post(&url, &alice, json!({"genre": "inconnu", "salon_id": salon})).await.0, 400);
    assert_eq!(s.post(&url, &bobby, json!({"genre": "bienvenue", "salon_id": salon})).await.0, 404);
    let (st, b) = s.post(&url, &alice, json!({"genre": "bienvenue", "salon_id": salon, "message": "Salut {pseudo}, installe-toi !"})).await;
    assert_eq!(st, 201, "{b}");
    assert_eq!(b["origine"], "integre");
    assert_eq!(b["verifie"], true);
    assert_eq!(b["type_integre"], "bienvenue");
    assert_eq!(s.post(&url, &alice, json!({"genre": "bienvenue", "salon_id": salon})).await.0, 409);
    // Un salon d'une autre communauté est refusé.
    let (autre, salon_autre) = s.communaute(&alice, "Autre").await;
    assert_eq!(s.post(&format!("/communautes/{autre}/bots/integres"), &alice, json!({"genre": "bienvenue", "salon_id": salon})).await.0, 400);
    let _ = salon_autre;

    // Quelqu'un rejoint : le bot l'accueille.
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    let textes: Vec<String> = h["messages"].as_array().or(h.as_array()).unwrap().iter().map(|m| m["texte"].as_str().unwrap().to_string()).collect();
    assert!(textes.contains(&"Salut bobby, installe-toi !".to_string()), "{textes:?}");

    // Rappels : sans le bot, /rappel n'est qu'un message ordinaire.
    let (st, _) = s.post(&format!("/communautes/{autre}/bots/integres"), &alice, json!({"genre": "rappels"})).await;
    assert_eq!(st, 201);
    let (st, r) = s.post(&url, &alice, json!({"genre": "rappels"})).await;
    assert_eq!(st, 201, "{r}");
    // Nom déjà pris dans l'autre communauté (même serveur) : le nom est décliné automatiquement.
    assert_ne!(r["utilisateur"]["pseudo"], json!("Rappels"));
    s.message(&bobby, &salon, "/rappel 10m boire de l'eau").await;
    assert_eq!(s.compter("SELECT COUNT(*) FROM rappels"), 1);
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    let liste = h["messages"].as_array().or(h.as_array()).unwrap().clone();
    assert!(liste.iter().any(|m| m["texte"].as_str().unwrap().contains("je te rappelle dans 10 min")), "{liste:?}");
    // Mauvaise syntaxe : le bot explique.
    s.message(&bobby, &salon, "/rappel bientôt").await;
    assert_eq!(s.compter("SELECT COUNT(*) FROM rappels"), 1);
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    assert!(h["messages"].as_array().or(h.as_array()).unwrap().iter().any(|m| m["texte"].as_str().unwrap().contains("écris par exemple")));
    // Échéance atteinte : le rappel part et disparaît.
    s.e.db.avec(|c| Ok(c.execute("UPDATE rappels SET echeance = 1", [])?)).unwrap();
    concord_serveur::taches::passage(&s.e);
    assert_eq!(s.compter("SELECT COUNT(*) FROM rappels"), 0);
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    assert!(h["messages"].as_array().or(h.as_array()).unwrap().iter().any(|m| m["texte"].as_str().unwrap().contains("⏰ bobby, rappel : boire de l'eau")));
}
