//! Règles de communauté à accepter, signalements de messages.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::Evenement;
use reqwest::Method;
use serde_json::json;

async fn code_erreur(s: &Srv, m: Method, chemin: &str, u: &U, corps: Option<serde_json::Value>) -> (u16, String) {
    let (st, v) = s.req(m, chemin, Some(&u.jeton), corps).await;
    (st, v["erreur"]["code"].as_str().unwrap_or("").to_string())
}

#[tokio::test]
async fn il_faut_accepter_les_regles_pour_participer_et_a_chaque_changement() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;

    // Sans règles : tout le monde participe.
    s.message(&bobby, &salon, "je peux écrire").await;

    // Seul un gestionnaire de la communauté écrit les règles ; trop longues = refusées.
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &bobby, json!({"regles": "je décide"})).await.0, 403);
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": "x".repeat(2001)})).await.0, 400);
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": "a\u{0007}b"})).await.0, 400);
    let (st, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": "1. Sois gentil.\n2. Pas de pub."})).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["regles_version"], 1);
    assert_eq!(v["regles_acceptees"], true, "celui qui écrit les règles les a lues");
    assert_eq!(s.compter("SELECT COUNT(*) FROM journal WHERE action = 'regles_modifiees'"), 1);

    // Bobby voit les règles mais ne les a pas acceptées : il lit, il n'écrit plus.
    let (_, v) = s.get(&format!("/communautes/{comm}"), &bobby).await;
    assert_eq!(v["communaute"]["regles"], "1. Sois gentil.\n2. Pas de pub.");
    assert_eq!(v["communaute"]["regles_acceptees"], false);
    assert_eq!(s.get(&format!("/salons/{salon}/messages"), &bobby).await.0, 200, "lire reste permis");
    let (st, code) = code_erreur(&s, Method::POST, &format!("/salons/{salon}/messages"), &bobby, Some(json!({"texte": "coucou"}))).await;
    assert_eq!((st, code.as_str()), (403, "regles_non_acceptees"));
    let m_alice = s.message(&alice, &salon, "message d'alice").await;
    let mid = m_alice["id"].as_str().unwrap();
    let (st, code) = code_erreur(&s, Method::PUT, &format!("/messages/{mid}/reactions/%F0%9F%91%8D"), &bobby, None).await;
    assert_eq!((st, code.as_str()), (403, "regles_non_acceptees"));
    let (st, v, _) = s.televerser_complet(&salon, Some(&bobby.jeton), "a.png", b"\x89PNG\r\n\x1a\n12345678".to_vec()).await;
    assert_eq!((st, v["erreur"]["code"].as_str()), (403, Some("regles_non_acceptees")));

    // Il accepte : il participe.
    let (st, v) = s.post(&format!("/communautes/{comm}/regles/acceptation"), &bobby, json!({})).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["regles_acceptees"], true);
    s.message(&bobby, &salon, "maintenant je peux").await;

    // Les règles changent : tout le monde (sauf l'auteur du changement) doit les relire.
    let (_, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": "Nouvelles règles."})).await;
    assert_eq!(v["regles_version"], 2);
    let (st, code) = code_erreur(&s, Method::POST, &format!("/salons/{salon}/messages"), &bobby, Some(json!({"texte": "encore"}))).await;
    assert_eq!((st, code.as_str()), (403, "regles_non_acceptees"));
    s.message(&alice, &salon, "alice n'est pas bloquée par ses propres règles").await;
    // Réécrire exactement le même texte ne change rien (pas de nouvelle version).
    let (_, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": "Nouvelles règles."})).await;
    assert_eq!(v["regles_version"], 2);
    // Accepter deux fois ne coûte rien.
    assert_eq!(s.post(&format!("/communautes/{comm}/regles/acceptation"), &bobby, json!({})).await.0, 200);
    assert_eq!(s.post(&format!("/communautes/{comm}/regles/acceptation"), &bobby, json!({})).await.0, 200);
    s.message(&bobby, &salon, "ça repart").await;

    // Quelqu'un qui rejoint après doit les accepter aussi.
    let carl = s.inscrire("carlito").await;
    s.faire_rejoindre(&alice, &comm, &carl).await;
    assert_eq!(code_erreur(&s, Method::POST, &format!("/salons/{salon}/messages"), &carl, Some(json!({"texte": "hello"}))).await.1, "regles_non_acceptees");
    // Un non-membre ne peut pas « accepter » des règles.
    let intrus = s.inscrire("intrus").await;
    assert_eq!(s.post(&format!("/communautes/{comm}/regles/acceptation"), &intrus, json!({})).await.0, 404);

    // Effacer les règles supprime l'obligation.
    let (_, v) = s.patch(&format!("/communautes/{comm}"), &alice, json!({"regles": ""})).await;
    assert_eq!(v["regles"], "");
    s.message(&carl, &salon, "plus de règles, plus d'obligation").await;
}

#[tokio::test]
async fn signaler_un_message_et_le_traiter() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await; // propriétaire
    let bobby = s.inscrire("bobby").await; // membre
    let carl = s.inscrire("carlito").await; // modérateur
    let intrus = s.inscrire("intrus").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    s.faire_rejoindre(&alice, &comm, &carl).await;
    let modo = s.role(&alice, &comm, "Modo", GERER_MESSAGES).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{modo}", carl.id), &alice).await.0, 204);
    let mauvais = s.message(&alice, &salon, "un message très discutable").await;
    let mid = mauvais["id"].as_str().unwrap().to_string();
    let url = format!("/messages/{mid}/signalement");

    // Les modérateurs connectés sont prévenus ; un simple membre, non.
    let mut ws_modo = Ws::ouvrir(&s, &carl).await;
    let mut ws_membre = Ws::ouvrir(&s, &bobby).await;

    // Refus : motif inconnu, champs en trop, son propre message, quelqu'un qui n'a pas accès, sans connexion.
    assert_eq!(s.post(&url, &bobby, json!({"motif": "inventé"})).await.0, 400);
    assert_eq!(s.post(&url, &bobby, json!({"motif": "spam", "extra": 1})).await.0, 400);
    assert_eq!(s.post(&url, &bobby, json!({"motif": "autre", "details": "x".repeat(301)})).await.0, 400);
    assert_eq!(s.post(&url, &alice, json!({"motif": "spam"})).await.0, 400, "pas son propre message");
    assert_eq!(s.post(&url, &intrus, json!({"motif": "spam"})).await.0, 404, "pas d'accès, pas même un indice");
    assert_eq!(s.req(Method::POST, &url, None, Some(json!({"motif": "spam"}))).await.0, 401);
    assert_eq!(s.compter("SELECT COUNT(*) FROM signalements"), 0);

    // Bobby signale ; une 2e fois = conflit ; un autre membre peut signaler aussi.
    assert_eq!(s.post(&url, &bobby, json!({"motif": "harcelement", "details": "il insiste"})).await.0, 204);
    assert_eq!(s.post(&url, &bobby, json!({"motif": "spam"})).await.0, 409);
    match ws_modo.attendre(|e| matches!(e, Evenement::SignalementsMaj { .. })).await {
        Evenement::SignalementsMaj { communaute_id, ouverts } => assert_eq!((communaute_id, ouverts), (comm.clone(), 1)),
        _ => unreachable!(),
    }
    assert!(ws_membre.rien_pendant(300, |e| matches!(e, Evenement::SignalementsMaj { .. })).await, "un simple membre ne doit pas être prévenu");

    // Seuls ceux qui gèrent les messages voient la liste.
    let liste = format!("/communautes/{comm}/signalements");
    assert_eq!(s.get(&liste, &bobby).await.0, 403);
    assert_eq!(s.get(&liste, &intrus).await.0, 404);
    let (st, v) = s.get(&liste, &carl).await;
    assert_eq!(st, 200, "{v}");
    let r = &v[0];
    assert_eq!(r["motif"], "harcelement");
    assert_eq!(r["details"], "il insiste");
    assert_eq!(r["message_texte"], "un message très discutable");
    assert_eq!(r["auteur_pseudo"], "alice");
    assert_eq!(r["signale_par_pseudo"], "bobby");
    assert!(r["traite_le"].is_null());
    let sid = r["id"].as_str().unwrap().to_string();

    // Traitement : réservé aux modérateurs, une seule fois, décision connue.
    let trait_url = format!("/signalements/{sid}/traitement");
    assert_eq!(s.post(&trait_url, &bobby, json!({"decision": "traite"})).await.0, 403);
    assert_eq!(s.post(&trait_url, &intrus, json!({"decision": "traite"})).await.0, 404);
    assert_eq!(s.post(&trait_url, &carl, json!({"decision": "n'importe quoi"})).await.0, 400);
    assert_eq!(s.post(&format!("/signalements/{}/traitement", concord_serveur::util::nouvel_id()), &carl, json!({"decision": "traite"})).await.0, 404);
    assert_eq!(s.post(&trait_url, &carl, json!({"decision": "traite"})).await.0, 204);
    assert_eq!(s.post(&trait_url, &carl, json!({"decision": "classe"})).await.0, 409);
    match ws_modo.attendre(|e| matches!(e, Evenement::SignalementsMaj { .. })).await {
        Evenement::SignalementsMaj { ouverts, .. } => assert_eq!(ouverts, 0),
        _ => unreachable!(),
    }
    assert_eq!(s.get(&liste, &carl).await.1.as_array().unwrap().len(), 0, "plus rien à traiter");
    let (_, faits) = s.get(&format!("{liste}?traites=true"), &carl).await;
    assert_eq!(faits[0]["decision"], "traite");
    assert_eq!(faits[0]["traite_par_pseudo"], "carlito");
    // L'action est dans le journal (sans nom de personne).
    assert_eq!(s.compter("SELECT COUNT(*) FROM journal WHERE action = 'signalement_traite'"), 1);

    // Supprimer le message fait disparaître son signalement : on ne garde pas de copie du texte.
    assert_eq!(s.post(&format!("/messages/{}/signalement", s.message(&alice, &salon, "un autre").await["id"].as_str().unwrap()), &bobby, json!({"motif": "spam"})).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM signalements"), 2);
    assert_eq!(s.delete(&format!("/messages/{mid}"), &alice).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM signalements"), 1);
    // Et on ne retrouve le texte d'un message signalé nulle part en clair dans la table.
    assert_eq!(s.compter("SELECT COUNT(*) FROM signalements WHERE details LIKE '%discutable%'"), 0);
}

#[tokio::test]
async fn les_signalements_sont_limites_pour_eviter_le_harcelement_par_signalement() {
    let s = demarrer_avec(|c| c.limites.signalements = (3, 3600)).await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let mut statuts = vec![];
    for i in 0..6 {
        let m = s.message(&alice, &salon, &format!("message {i}")).await;
        statuts.push(s.post(&format!("/messages/{}/signalement", m["id"].as_str().unwrap()), &bobby, json!({"motif": "spam"})).await.0);
    }
    assert_eq!(statuts.iter().filter(|x| **x == 204).count(), 3);
    assert_eq!(statuts.iter().filter(|x| **x == 429).count(), 3);
}
