//! La communauté officielle : création, accueil des nouveaux, rôle d'arrivée, protections.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use serde_json::{json, Value};

fn officielle(v: &Value) -> Option<&Value> {
    v.as_array().unwrap().iter().find(|c| c["officielle"] == true)
}

#[tokio::test]
async fn le_premier_compte_cree_la_communaute_et_les_suivants_y_entrent_avec_le_role_concordien() {
    let s = demarrer_avec(|c| c.officielle_active = true).await;
    let alice = s.inscrire("alice").await;
    let (st, l) = s.get("/communautes", &alice).await;
    assert_eq!(st, 200);
    let off = officielle(&l).expect("la communauté officielle existe").clone();
    assert_eq!(off["nom"], "Communauté Concord");
    assert_eq!(off["proprietaire_id"], alice.id.as_str());
    let id = off["id"].as_str().unwrap().to_string();
    let (_, d) = s.get(&format!("/communautes/{id}"), &alice).await;
    let noms: Vec<&str> = d["salons"].as_array().unwrap().iter().map(|x| x["nom"].as_str().unwrap()).collect();
    assert_eq!(noms, ["bienvenue", "annonces", "général", "aide-et-idées", "Salon vocal"]);
    // Règles par défaut, déjà acceptées par celle qui l'a créée.
    assert!(d["communaute"]["regles"].as_str().unwrap().contains("respectueux"));
    assert_eq!(d["communaute"]["regles_acceptees"], true);

    let bobby = s.inscrire("bobby").await;
    let (_, lb) = s.get("/communautes", &bobby).await;
    let ob = officielle(&lb).expect("Bobby est accueilli");
    assert_eq!(ob["id"], id.as_str());
    // Il porte le rôle « Concordien » (le rôle d'arrivée) ; les règles sont à accepter avant d'écrire.
    let (_, db) = s.get(&format!("/communautes/{id}"), &bobby).await;
    assert_eq!(ob["regles_acceptees"], false);
    let concordien = db["roles"].as_array().unwrap().iter().find(|r| r["nom"] == "Concordien").unwrap().clone();
    assert_eq!(db["communaute"]["role_arrivee_id"], concordien["id"]);
    let (_, membres) = s.get(&format!("/communautes/{id}/membres"), &bobby).await;
    let moi = membres.as_array().unwrap().iter().find(|m| m["utilisateur"]["pseudo"] == "bobby").unwrap();
    assert_eq!(moi["roles"][0], concordien["id"]);
    assert_eq!(s.post(&format!("/communautes/{id}/regles/acceptation"), &bobby, json!({})).await.0, 200);

    // Une seule communauté officielle, jamais deux.
    assert_eq!(s.compter("SELECT COUNT(*) FROM communautes WHERE officielle = 1"), 1);
}

#[tokio::test]
async fn salons_en_lecture_seule_et_equipe() {
    let s = demarrer_avec(|c| c.officielle_active = true).await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let id = officielle(&s.get("/communautes", &alice).await.1).unwrap()["id"].as_str().unwrap().to_string();
    s.post(&format!("/communautes/{id}/regles/acceptation"), &bobby, json!({})).await;
    let (_, d) = s.get(&format!("/communautes/{id}"), &bobby).await;
    let salon = |nom: &str| d["salons"].as_array().unwrap().iter().find(|x| x["nom"] == nom).unwrap()["id"].as_str().unwrap().to_string();
    // Bobby lit « annonces » et « bienvenue » mais n'y écrit pas ; il écrit dans « général ».
    assert_eq!(s.post(&format!("/salons/{}/messages", salon("annonces")), &bobby, json!({"texte": "coucou"})).await.0, 403);
    assert_eq!(s.post(&format!("/salons/{}/messages", salon("bienvenue")), &bobby, json!({"texte": "coucou"})).await.0, 403);
    assert_eq!(s.post(&format!("/salons/{}/messages", salon("général")), &bobby, json!({"texte": "coucou"})).await.0, 201);
    // La propriétaire écrit partout.
    assert_eq!(s.post(&format!("/salons/{}/messages", salon("annonces")), &alice, json!({"texte": "Bienvenue !"})).await.0, 201);
    // Le rôle « Équipe » peut écrire dans les salons en lecture seule.
    let equipe = d["roles"].as_array().unwrap().iter().find(|r| r["nom"] == "Équipe").unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(s.put_vide(&format!("/communautes/{id}/membres/{}/roles/{equipe}", bobby.id), &alice).await.0, 204);
    assert_eq!(s.post(&format!("/salons/{}/messages", salon("annonces")), &bobby, json!({"texte": "Nouveauté"})).await.0, 201);
}

#[tokio::test]
async fn etre_tous_dans_la_communaute_officielle_ne_donne_pas_le_droit_de_s_ecrire() {
    let s = demarrer_avec(|c| c.officielle_active = true).await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    // Même communauté (officielle) : on se voit, mais pas de message privé ni d'appel sans demande de contact.
    assert_eq!(s.get(&format!("/utilisateurs/{}", bobby.id), &alice).await.0, 200);
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 404);
    assert_eq!(s.post("/mp/cles/reclamer", &alice, json!({"utilisateur_id": bobby.id, "appareil_id": "bobby-mac-01"})).await.0, 404);
    // Ni dans la liste de ceux qu'on « connaît » (mais on les trouve par leur pseudo exact).
    assert!(s.get("/personnes", &alice).await.1.as_array().unwrap().is_empty());
    assert_eq!(s.get("/personnes?q=bobby", &alice).await.1[0]["relation"], "inconnu");
    // Une demande de contact acceptée ouvre la porte.
    s.put_vide(&format!("/contacts/{}", bobby.id), &alice).await;
    s.put_vide(&format!("/contacts/{}", alice.id), &bobby).await;
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 200);
    // Une communauté privée en commun aussi.
    let carol = s.inscrire("carol").await;
    let (privee, _) = s.communaute(&alice, "Privée").await;
    s.faire_rejoindre(&alice, &privee, &carol).await;
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", carol.id), &alice).await.0, 200);
}

#[tokio::test]
async fn la_communaute_officielle_ne_se_supprime_pas_mais_se_quitte() {
    let s = demarrer_avec(|c| c.officielle_active = true).await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let off = officielle(&s.get("/communautes", &alice).await.1).unwrap().clone();
    let id = off["id"].as_str().unwrap();
    let nom = off["nom"].as_str().unwrap();
    let (st, v) = s.post(&format!("/communautes/{id}/suppression"), &alice, json!({"confirmation": nom})).await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(s.compter("SELECT COUNT(*) FROM communautes WHERE officielle = 1"), 1);
    // Bobby la quitte : il n'y est jamais remis de force, même s'il se reconnecte.
    assert_eq!(s.post(&format!("/communautes/{id}/quitter"), &bobby, json!({})).await.0, 204);
    let b = s.connecter("bobby").await;
    assert!(officielle(&s.get("/communautes", &b).await.1).is_none());
    // La propriétaire peut la renommer et la décrire.
    let (st, v) = s.patch(&format!("/communautes/{id}"), &alice, json!({"nom": "Chez nous", "description": "Bienvenue chez nous"})).await;
    assert_eq!((st, v["nom"].as_str()), (200, Some("Chez nous")));
    assert_eq!(v["officielle"], true);
}

#[tokio::test]
async fn un_serveur_deja_utilise_la_cree_au_demarrage_pour_tous_les_comptes_existants() {
    let s = demarrer().await; // officielle désactivée
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    assert!(officielle(&s.get("/communautes", &alice).await.1).is_none());
    // Le serveur redémarre avec la fonction active.
    let mut cfg = s.e.cfg.clone();
    cfg.officielle_active = true;
    let id = concord_serveur::officielle::assurer_db(&s.e.db, &cfg).unwrap().expect("créée");
    assert_eq!(concord_serveur::officielle::assurer_db(&s.e.db, &cfg).unwrap(), Some(id.clone()), "idempotent");
    for u in [&alice, &bobby] {
        let l = s.get("/communautes", u).await.1;
        assert_eq!(officielle(&l).unwrap()["id"], id.as_str());
    }
    assert_eq!(s.compter("SELECT COUNT(*) FROM communautes WHERE officielle = 1"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM membre_roles"), 2);
    let _ = (VOIR_SALON,);
}

#[tokio::test]
async fn les_bots_ne_sont_pas_ajoutes_a_la_communaute_officielle() {
    let s = demarrer_avec(|c| c.officielle_active = true).await;
    let alice = s.inscrire("alice").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.post(&format!("/communautes/{comm}/bots"), &alice, json!({"nom": "robot"})).await;
    let id = officielle(&s.get("/communautes", &alice).await.1).unwrap()["id"].as_str().unwrap().to_string();
    let (_, m) = s.get(&format!("/communautes/{id}/membres"), &alice).await;
    assert_eq!(m.as_array().unwrap().len(), 1);
}
