//! Concord 0.5.0 : sondages, messages programmés, événements, rôles automatiques, accueil guidé,
//! tableau de bord, émojis de communauté, main levée en salon vocal, données personnelles (RGPD).

mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::{CommandeWs, Evenement};
use reqwest::Method;
use serde_json::json;

fn maintenant() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&32u32.to_be_bytes());
    v.extend_from_slice(&32u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend(std::iter::repeat_n(0x5Au8, 64));
    v
}

#[tokio::test]
async fn sondages_vote_changement_cloture_et_limites() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/salons/{salon}/sondages");

    // Forme du sondage.
    for (quoi, c) in [
        ("sans question", json!({"question": " ", "options": ["a", "b"]})),
        ("un seul choix", json!({"question": "Quoi ?", "options": ["a"]})),
        ("onze choix", json!({"question": "Quoi ?", "options": (0..11).map(|i| format!("c{i}")).collect::<Vec<_>>()})),
        ("choix vide", json!({"question": "Quoi ?", "options": ["a", " "]})),
        ("doublon", json!({"question": "Quoi ?", "options": ["Pizza", "pizza"]})),
        ("durée absurde", json!({"question": "Quoi ?", "options": ["a", "b"], "duree_min": 999999})),
        ("caractère caché", json!({"question": "Quoi\u{202E} ?", "options": ["a", "b"]})),
        ("champ en trop", json!({"question": "Quoi ?", "options": ["a", "b"], "admin": true})),
    ] {
        assert_eq!(s.post(&url, &bobby, c).await.0, 400, "{quoi}");
    }
    // Personne d'étranger à la communauté.
    assert_eq!(s.post(&url, &carol, json!({"question": "Quoi ?", "options": ["a", "b"]})).await.0, 404);

    let mut ws = Ws::ouvrir(&s, &alice).await;
    let (st, m) = s.post(&url, &bobby, json!({"question": "On mange quoi ?", "options": ["Pizza", "Sushi", "Salade"]})).await;
    assert_eq!(st, 201, "{m}");
    assert_eq!(m["texte"], "📊 On mange quoi ?");
    let sond = &m["sondage"];
    assert_eq!(sond["options"].as_array().unwrap().len(), 3);
    assert_eq!(sond["multiple"], false);
    let sid = sond["id"].as_str().unwrap().to_string();
    let (o0, o1) = (sond["options"][0]["id"].as_str().unwrap().to_string(), sond["options"][1]["id"].as_str().unwrap().to_string());
    // Alice reçoit le sondage en direct, comme n'importe quel message.
    ws.attendre(|e| matches!(e, Evenement::MessageCree(x) if x.sondage.is_some())).await;

    // Vote, changement, double choix refusé, choix d'un autre sondage refusé.
    let vote = format!("/sondages/{sid}/vote");
    let (st, v) = s.put(&vote, &alice, json!({"options": [o0]})).await;
    assert_eq!(st, 200, "{v}");
    ws.attendre(|e| matches!(e, Evenement::SondageMaj { sondage, .. } if sondage.options[0].votants.len() == 1)).await;
    assert_eq!(s.put(&vote, &alice, json!({"options": [o0, o1]})).await.0, 400);
    let (_, v) = s.put(&vote, &alice, json!({"options": [o1]})).await;
    assert_eq!(v["options"][0]["votants"].as_array().unwrap().len(), 0, "le vote a changé de choix");
    assert_eq!(v["options"][1]["votants"], json!([alice.id]));
    assert_eq!(s.put(&vote, &alice, json!({"options": ["inconnu"]})).await.0, 404, "identifiant mal formé");
    assert_eq!(s.put(&vote, &alice, json!({"options": [sid]})).await.0, 400, "un identifiant qui existe, mais pas dans ce sondage");
    assert_eq!(s.put(&vote, &carol, json!({"options": [o0]})).await.0, 404);
    // Retirer son vote.
    let (_, v) = s.put(&vote, &alice, json!({"options": []})).await;
    assert_eq!(v["options"][1]["votants"].as_array().unwrap().len(), 0);
    s.put(&vote, &alice, json!({"options": [o1]})).await;
    s.put(&vote, &bobby, json!({"options": [o1]})).await;

    // L'historique contient le sondage et ses votes ; on ne le modifie pas.
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    let liste = h["messages"].as_array().or(h.as_array()).unwrap().clone();
    let trouve = liste.iter().find(|x| x["sondage"]["id"] == json!(sid)).expect("sondage dans l'historique");
    assert_eq!(trouve["sondage"]["options"][1]["votants"].as_array().unwrap().len(), 2);
    let mid = m["id"].as_str().unwrap();
    assert_eq!(s.patch(&format!("/messages/{mid}"), &bobby, json!({"texte": "changé"})).await.0, 400);

    // Clôture : seulement l'auteur ou un modérateur ; plus de vote ensuite.
    assert_eq!(s.post(&format!("/sondages/{sid}/cloture"), &carol, json!({})).await.0, 404);
    let (st, c) = s.post(&format!("/sondages/{sid}/cloture"), &alice, json!({})).await; // propriétaire = modère
    assert_eq!(st, 200);
    assert_eq!(c["clos"], true);
    assert_eq!(s.put(&vote, &bobby, json!({"options": [o0]})).await.0, 409);

    // Clôture automatique à l'heure dite.
    let (_, m2) = s.post(&url, &alice, json!({"question": "Vite ?", "options": ["oui", "non"], "duree_min": 5, "multiple": true})).await;
    let sid2 = m2["sondage"]["id"].as_str().unwrap().to_string();
    let (a, b) = (m2["sondage"]["options"][0]["id"].as_str().unwrap(), m2["sondage"]["options"][1]["id"].as_str().unwrap());
    assert_eq!(s.put(&format!("/sondages/{sid2}/vote"), &bobby, json!({"options": [a, b]})).await.0, 200, "choix multiples permis");
    s.e.db.avec(|c| Ok(c.execute("UPDATE sondages SET ferme_le = 1 WHERE id = ?1", [&sid2])?)).unwrap();
    concord_serveur::taches::passage(&s.e);
    assert_eq!(s.put(&format!("/sondages/{sid2}/vote"), &bobby, json!({"options": [a]})).await.0, 409);
    assert_eq!(s.compter("SELECT COUNT(*) FROM sondages WHERE clos = 1"), 2);

    // Supprimer le message supprime le sondage et ses votes.
    assert_eq!(s.delete(&format!("/messages/{mid}"), &bobby).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM sondages"), 1);
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM sondage_votes WHERE sondage_id = '{sid}'")), 0);

    // Les votes figurent dans l'export des données personnelles, et partent avec le compte.
    let (_, ex) = s.get("/moi/export", &bobby).await;
    assert_eq!(ex["votes_de_sondage"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn messages_programmes_envoi_annulation_et_droits_reverifies() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/salons/{salon}/programmes");
    let dans = |ms: i64| maintenant() + ms;

    assert_eq!(s.post(&url, &bobby, json!({"texte": "x", "envoi_le": dans(1000)})).await.0, 400, "trop proche");
    assert_eq!(s.post(&url, &bobby, json!({"texte": "x", "envoi_le": dans(40 * 86_400_000)})).await.0, 400, "trop loin");
    assert_eq!(s.post(&url, &bobby, json!({"texte": " ", "envoi_le": dans(120_000)})).await.0, 400, "vide");
    let carol = s.inscrire("carol").await;
    assert_eq!(s.post(&url, &carol, json!({"texte": "x", "envoi_le": dans(120_000)})).await.0, 404, "pas membre");

    let (st, p) = s.post(&url, &bobby, json!({"texte": "Bonne nuit !", "envoi_le": dans(120_000)})).await;
    assert_eq!(st, 201, "{p}");
    assert_eq!(p["salon_nom"], json!(p["salon_nom"].as_str().unwrap()));
    let (_, liste) = s.get("/moi/programmes", &bobby).await;
    assert_eq!(liste.as_array().unwrap().len(), 1);
    assert_eq!(s.get("/moi/programmes", &alice).await.1.as_array().unwrap().len(), 0, "chacun ses messages");
    // Pas encore envoyé.
    concord_serveur::taches::passage(&s.e);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 0);

    // On annule le sien, pas celui d'un autre.
    let id = p["id"].as_str().unwrap();
    assert_eq!(s.delete(&format!("/programmes/{id}"), &alice).await.0, 404);
    assert_eq!(s.delete(&format!("/programmes/{id}"), &bobby).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages_programmes"), 0);

    // L'heure arrive : le message part, au nom de bobby.
    s.post(&url, &bobby, json!({"texte": "Il est l'heure", "envoi_le": dans(120_000)})).await;
    s.e.db.avec(|c| Ok(c.execute("UPDATE messages_programmes SET envoi_le = 1", [])?)).unwrap();
    concord_serveur::taches::passage(&s.e);
    let (_, h) = s.get(&format!("/salons/{salon}/messages"), &alice).await;
    let liste = h["messages"].as_array().or(h.as_array()).unwrap().clone();
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0]["texte"], "Il est l'heure");
    assert_eq!(liste[0]["auteur_id"], json!(bobby.id));
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages_programmes"), 0);

    // Les droits sont revérifiés à l'envoi : exclu entre-temps, le message ne part pas.
    s.post(&url, &bobby, json!({"texte": "Je serai exclu", "envoi_le": dans(120_000)})).await;
    assert_eq!(s.post(&format!("/communautes/{comm}/membres/{}/exclusion", bobby.id), &alice, json!({})).await.0, 204);
    s.e.db.avec(|c| Ok(c.execute("UPDATE messages_programmes SET envoi_le = 1", [])?)).unwrap();
    concord_serveur::taches::passage(&s.e);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages_programmes"), 0);

    // 25 au plus.
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    for i in 0..25 {
        assert_eq!(s.post(&url, &bobby, json!({"texte": format!("m{i}"), "envoi_le": dans(120_000 + i)})).await.0, 201, "{i}");
    }
    assert_eq!(s.post(&url, &bobby, json!({"texte": "de trop", "envoi_le": dans(130_000)})).await.0, 409);
}

#[tokio::test]
async fn evenements_reponses_rappel_et_droits() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/communautes/{comm}/evenements");
    let dans = |ms: i64| maintenant() + ms;

    // Il faut pouvoir gérer les salons pour en créer.
    assert_eq!(s.post(&url, &bobby, json!({"titre": "Soirée", "debut": dans(3_600_000)})).await.0, 403);
    for (quoi, c) in [
        ("sans titre", json!({"titre": " ", "debut": dans(3_600_000)})),
        ("dans le passé", json!({"titre": "Hier", "debut": dans(-86_400_000)})),
        ("fin avant début", json!({"titre": "X", "debut": dans(3_600_000), "fin": dans(1_000_000)})),
        ] {
        assert_eq!(s.post(&url, &alice, c).await.0, 400, "{quoi}");
    }
    assert_eq!(s.post(&url, &alice, json!({"titre": "X", "debut": dans(3_600_000), "salon_id": "pas-un-salon"})).await.0, 404, "identifiant mal formé");
    let (_, autre_salon) = s.communaute(&alice, "Ailleurs").await;
    assert_eq!(s.post(&url, &alice, json!({"titre": "X", "debut": dans(3_600_000), "salon_id": autre_salon})).await.0, 400, "salon d'une autre communauté");
    let (st, ev) = s.post(&url, &alice, json!({"titre": "Soirée jeux", "description": "Apportez vos manettes", "debut": dans(3_600_000), "salon_id": salon})).await;
    assert_eq!(st, 201, "{ev}");
    assert_eq!(ev["reponses"][0]["reponse"], "oui", "le créateur y va");
    let eid = ev["id"].as_str().unwrap().to_string();

    let mut ws = Ws::ouvrir(&s, &bobby).await;
    assert_eq!(s.put(&format!("/evenements/{eid}/reponse"), &bobby, json!({"reponse": "bof"})).await.0, 400);
    let (st, ev) = s.put(&format!("/evenements/{eid}/reponse"), &bobby, json!({"reponse": "peut-etre"})).await;
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["reponses"].as_array().unwrap().len(), 2);
    ws.attendre(|e| matches!(e, Evenement::EvenementsMaj { .. })).await;
    // Changer d'avis.
    let (_, ev) = s.put(&format!("/evenements/{eid}/reponse"), &bobby, json!({"reponse": "non"})).await;
    assert!(ev["reponses"].as_array().unwrap().iter().any(|r| r["pseudo"] == "bobby" && r["reponse"] == "non"));
    s.put(&format!("/evenements/{eid}/reponse"), &bobby, json!({"reponse": "oui"})).await;
    let (_, liste) = s.get(&url, &bobby).await;
    assert_eq!(liste.as_array().unwrap().len(), 1);
    // Un inconnu n'y a pas accès.
    let carol = s.inscrire("carol").await;
    assert_eq!(s.get(&url, &carol).await.0, 404);
    assert_eq!(s.put(&format!("/evenements/{eid}/reponse"), &carol, json!({"reponse": "oui"})).await.0, 404);

    // Rappel : l'événement commence dans moins d'un quart d'heure → ceux qui viennent sont prévenus (une seule fois).
    let (_, proche) = s.post(&url, &alice, json!({"titre": "Bientôt", "debut": dans(600_000)})).await;
    let pid = proche["id"].as_str().unwrap().to_string();
    s.put(&format!("/evenements/{pid}/reponse"), &bobby, json!({"reponse": "oui"})).await;
    concord_serveur::taches::passage(&s.e);
    ws.attendre(|e| matches!(e, Evenement::EvenementRappel { id, .. } if *id == pid)).await;
    concord_serveur::taches::passage(&s.e);
    assert!(ws.rien_pendant(400, |e| matches!(e, Evenement::EvenementRappel { .. })).await, "un seul rappel");

    // Suppression : le créateur ou un gestionnaire.
    assert_eq!(s.delete(&format!("/evenements/{eid}"), &bobby).await.0, 403);
    assert_eq!(s.delete(&format!("/evenements/{eid}"), &alice).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM evenements"), 1);
    // Un événement terminé depuis longtemps n'est plus conservé.
    s.e.db.avec(|c| Ok(c.execute("UPDATE evenements SET debut = 1, fin = 2", [])?)).unwrap();
    concord_serveur::rgpd::purger(&s.e).unwrap();
    assert_eq!(s.compter("SELECT COUNT(*) FROM evenements"), 0);
}

#[tokio::test]
async fn roles_automatiques_sans_jamais_de_moderation() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    s.faire_rejoindre(&alice, &comm, &carol).await;
    let url = format!("/communautes/{comm}/regles-roles");

    let ancien = s.role(&alice, &comm, "Ancien", REAGIR).await;
    let actif = s.role(&alice, &comm, "Actif", ENVOYER_MESSAGES).await;
    let nouveau = s.role(&alice, &comm, "Nouveau", 0).await;
    let modo = s.role(&alice, &comm, "Modo", EXCLURE | GERER_MESSAGES).await;
    let defaut = s.role_defaut(&alice, &comm).await;

    // Garde-fous : droits de modération, « tout le monde », rôle d'ailleurs, genre ou seuil absurdes, pas de droit.
    assert_eq!(s.post(&url, &alice, json!({"role_id": modo, "genre": "messages", "seuil": 5})).await.0, 400, "rôle de modération");
    assert_eq!(s.post(&url, &alice, json!({"role_id": defaut, "genre": "messages", "seuil": 5})).await.0, 400, "tout le monde");
    assert_eq!(s.post(&url, &alice, json!({"role_id": "inconnu", "genre": "messages", "seuil": 5})).await.0, 404);
    let (autre, _) = s.communaute(&alice, "Ailleurs").await;
    let role_ailleurs = s.role(&alice, &autre, "Étranger", REAGIR).await;
    assert_eq!(s.post(&url, &alice, json!({"role_id": role_ailleurs, "genre": "messages", "seuil": 5})).await.0, 400, "rôle d'une autre communauté");
    assert_eq!(s.post(&url, &alice, json!({"role_id": actif, "genre": "magie", "seuil": 5})).await.0, 400);
    assert_eq!(s.post(&url, &alice, json!({"role_id": actif, "genre": "messages", "seuil": 0})).await.0, 400);
    assert_eq!(s.post(&url, &bobby, json!({"role_id": actif, "genre": "messages", "seuil": 5})).await.0, 403);
    assert_eq!(s.get(&url, &bobby).await.0, 403);

    assert_eq!(s.post(&url, &alice, json!({"role_id": ancien, "genre": "anciennete_jours", "seuil": 30})).await.0, 201);
    assert_eq!(s.post(&url, &alice, json!({"role_id": actif, "genre": "messages", "seuil": 3})).await.0, 201);
    assert_eq!(s.post(&url, &alice, json!({"role_id": nouveau, "genre": "nouveau_jours", "seuil": 7})).await.0, 201);
    let (_, regles) = s.get(&url, &alice).await;
    assert_eq!(regles.as_array().unwrap().len(), 3);

    let roles_de = |uid: &str| -> Vec<String> {
        let mut st_roles: Vec<String> = vec![];
        s.e.db
            .avec(|c| {
                let mut st = c.prepare("SELECT role_id FROM membre_roles WHERE utilisateur_id = ?1")?;
                st_roles = st.query_map([uid], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
                Ok(())
            })
            .unwrap();
        st_roles
    };
    // Premier passage : les nouveaux ont « Nouveau », personne n'est « Actif » ni « Ancien ».
    let (st, n) = s.post(&format!("{url}/application"), &alice, json!({})).await;
    assert_eq!(st, 200, "{n}");
    assert!(roles_de(&bobby.id).contains(&nouveau));
    assert!(!roles_de(&bobby.id).contains(&actif) && !roles_de(&bobby.id).contains(&ancien));

    // Bobby écrit 3 messages → « Actif ». Carol est là depuis 40 jours → « Ancien » et plus « Nouveau ».
    for i in 0..3 {
        s.message(&bobby, &salon, &format!("message {i}")).await;
    }
    s.e.db.avec(|c| Ok(c.execute("UPDATE membres SET rejoint_le = ?1 WHERE utilisateur_id = ?2", rusqlite::params![maintenant() - 40 * 86_400_000, carol.id])?)).unwrap();
    s.post(&format!("{url}/application"), &alice, json!({})).await;
    let rb = roles_de(&bobby.id);
    assert!(rb.contains(&actif) && rb.contains(&nouveau), "{rb:?}");
    let rc = roles_de(&carol.id);
    assert!(rc.contains(&ancien) && !rc.contains(&nouveau), "{rc:?}");
    // Ses droits changent en conséquence : bobby, devenu « Actif », garde ses droits d'écriture.
    assert_eq!(s.post(&format!("/salons/{salon}/messages"), &bobby, json!({"texte": "ok"})).await.0, 201);

    // Une règle ne s'applique plus si le rôle est devenu dangereux entre-temps.
    s.patch(&format!("/communautes/{comm}/roles/{actif}"), &alice, json!({"permissions": EXCLURE})).await;
    s.e.db.avec(|c| Ok(c.execute("DELETE FROM membre_roles WHERE role_id = ?1", [&actif])?)).unwrap();
    s.post(&format!("{url}/application"), &alice, json!({})).await;
    assert!(!roles_de(&bobby.id).contains(&actif), "un rôle devenu sensible n'est plus distribué");

    // Supprimer une règle.
    let id = regles[0]["id"].as_str().unwrap();
    assert_eq!(s.delete(&format!("{url}/{id}"), &alice).await.0, 204);
    assert_eq!(s.delete(&format!("{url}/{id}"), &alice).await.0, 404);
}

#[tokio::test]
async fn accueil_guide_choix_roles_et_garde_fous() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    let url = format!("/communautes/{comm}/accueil");
    let joueur = s.role(&alice, &comm, "Joueur", REAGIR).await;
    let curieux = s.role(&alice, &comm, "Curieux", 0).await;
    let modo = s.role(&alice, &comm, "Modo", BANNIR).await;

    // Pas d'accueil réglé : « fait » pour tout le monde.
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    assert_eq!(s.get(&url, &bobby).await.1["fait"], true);

    // Réglage : réservé à ceux qui gèrent la communauté, rôles sans danger, bornes.
    let regle = json!({"question": "Que viens-tu faire ici ?", "choix": [{"libelle": "Jouer", "role_id": joueur}, {"libelle": "Juste regarder", "role_id": curieux}, {"libelle": "Passer"}]});
    assert_eq!(s.put(&url, &bobby, regle.clone()).await.0, 403);
    assert_eq!(s.put(&url, &alice, json!({"question": "Quoi ?", "choix": [{"libelle": "Admin", "role_id": modo}]})).await.0, 400, "rôle de modération refusé");
    assert_eq!(s.put(&url, &alice, json!({"question": "Quoi ?", "choix": []})).await.0, 400);
    assert_eq!(s.put(&url, &alice, json!({"question": "", "choix": [{"libelle": "x"}]})).await.0, 400);
    assert_eq!(s.put(&url, &alice, json!({"question": "Quoi ?", "choix": (0..7).map(|i| json!({"libelle": format!("c{i}")})).collect::<Vec<_>>()})).await.0, 400);
    let (st, a) = s.put(&url, &alice, regle).await;
    assert_eq!(st, 200, "{a}");
    assert_eq!(a["choix"].as_array().unwrap().len(), 3);
    assert_eq!(a["fait"], true, "celui qui règle n'a pas à répondre");

    // Les anciens membres ne sont pas dérangés ; la nouvelle personne l'est.
    assert_eq!(s.get(&url, &bobby).await.1["fait"], true);
    s.faire_rejoindre(&alice, &comm, &carol).await;
    let (_, v) = s.get(&url, &carol).await;
    assert_eq!(v["fait"], false);
    let choix_joueur = v["choix"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&format!("{url}/reponse"), &carol, json!({"choix_id": joueur})).await.0, 400, "identifiant bien formé mais pas un choix");
    assert_eq!(s.post(&format!("{url}/reponse"), &carol, json!({"choix_id": choix_joueur})).await.0, 204);
    assert_eq!(s.get(&url, &carol).await.1["fait"], true);
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM membre_roles WHERE utilisateur_id = '{}' AND role_id = '{joueur}'", carol.id)), 1);

    // Un rôle devenu dangereux après coup n'est plus distribué.
    s.patch(&format!("/communautes/{comm}/roles/{joueur}"), &alice, json!({"permissions": EXCLURE})).await;
    let dan = s.inscrire("dan").await;
    s.faire_rejoindre(&alice, &comm, &dan).await;
    let (_, v) = s.get(&url, &dan).await;
    assert_eq!(s.post(&format!("{url}/reponse"), &dan, json!({"choix_id": v["choix"][0]["id"]})).await.0, 204);
    assert_eq!(s.compter(&format!("SELECT COUNT(*) FROM membre_roles WHERE utilisateur_id = '{}'", dan.id)), 0);

    // Passer : on n'est plus interrogé.
    let eve = s.inscrire("eve").await;
    s.faire_rejoindre(&alice, &comm, &eve).await;
    assert_eq!(s.post(&format!("{url}/reponse"), &eve, json!({"choix_id": null})).await.0, 204);
    assert_eq!(s.get(&url, &eve).await.1["fait"], true);
    // Désactiver.
    assert_eq!(s.put(&url, &alice, json!({"question": "", "choix": []})).await.0, 200);
}

#[tokio::test]
async fn tableau_de_bord_et_emojis() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    for i in 0..4 {
        s.message(&alice, &salon, &format!("a{i}")).await;
    }
    s.message(&bobby, &salon, "b").await;

    // Tableau de bord : réservé à ceux qui gèrent ; que des totaux.
    assert_eq!(s.get(&format!("/communautes/{comm}/stats"), &bobby).await.0, 403);
    assert_eq!(s.get(&format!("/communautes/{comm}/stats"), &carol).await.0, 404);
    let (st, d) = s.get(&format!("/communautes/{comm}/stats"), &alice).await;
    assert_eq!(st, 200, "{d}");
    assert_eq!(d["membres"], 2);
    assert_eq!(d["actifs_7j"], 2);
    assert_eq!(d["messages_7j"], 5);
    assert_eq!(d["nouveaux_7j"], 2);
    assert_eq!(d["jours"].as_array().unwrap().len(), 7);
    assert_eq!(d["jours"][6]["messages"], 5);
    assert_eq!(d["salons"][0]["messages"], 5);
    assert!(!d.to_string().contains("a0"), "aucun texte de message dans les statistiques");

    // Émojis : nom et image contrôlés, réservés aux membres.
    let url = format!("/communautes/{comm}/emojis");
    assert_eq!(s.octets(Method::PUT, &format!("{url}/chat_content"), Some(&bobby.jeton), png()).await.0, 403);
    for (quoi, nom, octets) in [
        ("nom avec majuscule", "Chat", png()),
        ("nom trop court", "a", png()),
        ("nom avec tiret", "chat-content", png()),
        ("pas une image", "chat_ok", b"<svg onload='alert(1)'/>".to_vec()),
        ] {
        assert_eq!(s.octets(Method::PUT, &format!("{url}/{nom}"), Some(&alice.jeton), octets).await.0, 400, "{quoi}");
    }
    let enorme = [png(), vec![0u8; 200_000]].concat();
    let st = s.octets(Method::PUT, &format!("{url}/gros"), Some(&alice.jeton), enorme).await.0;
    assert!(st == 400 || st == 413, "trop gros : {st}");
    let (st, e) = s.octets(Method::PUT, &format!("{url}/chat_content"), Some(&alice.jeton), png()).await;
    assert_eq!(st, 200, "{e}");
    let eid = e["id"].as_str().unwrap().to_string();
    let (_, liste) = s.get(&url, &bobby).await;
    assert_eq!(liste[0]["nom"], "chat_content");
    let (st, h, o) = s.lire_octets(&format!("{url}/{eid}"), Some(&bobby.jeton)).await;
    assert_eq!(st, 200);
    assert_eq!(h.get("content-type").unwrap(), "image/png");
    assert_eq!(o, png());
    assert!(h.get("content-security-policy").unwrap().to_str().unwrap().contains("sandbox"));
    assert_eq!(s.lire_octets(&format!("{url}/{eid}"), Some(&carol.jeton)).await.0, 404, "réservé aux membres");
    assert_eq!(s.lire_octets(&format!("{url}/{eid}"), None).await.0, 401);
    // Remplacer garde le même emplacement ; supprimer l'efface.
    assert_eq!(s.octets(Method::PUT, &format!("{url}/chat_content"), Some(&alice.jeton), png()).await.0, 200);
    assert_eq!(s.compter("SELECT COUNT(*) FROM emojis_perso"), 1);
    assert_eq!(s.delete(&format!("{url}/{eid}"), &bobby).await.0, 403);
    assert_eq!(s.delete(&format!("{url}/{eid}"), &alice).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM emojis_perso"), 0);
}

#[tokio::test]
async fn main_levee_en_salon_vocal() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let vocal = s.salon(&alice, &comm, "Discussion", "vocal").await;
    let mut wa = Ws::ouvrir(&s, &alice).await;
    let mut wb = Ws::ouvrir(&s, &bobby).await;
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wa.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 1 && !participants[0].main_levee)).await;
    wb.envoyer(CommandeWs::VoixEtat { muet: true, sourd: false, camera: false, ecran: false, main: true }).await;
    let ev = wa.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.main_levee))).await;
    if let Evenement::VoixEtat { participants, .. } = ev {
        assert_eq!(participants[0].pseudo, "bobby");
        assert!(participants[0].muet);
    }
    // La baisser.
    wb.envoyer(CommandeWs::VoixEtat { muet: true, sourd: false, camera: false, ecran: false, main: false }).await;
    wa.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().all(|p| !p.main_levee))).await;
    // Un ancien client qui n'envoie pas « main » ne casse rien (valeur par défaut).
    wb.envoyer_brut(r#"{"t":"voix_etat","d":{"muet":false,"sourd":false,"camera":false,"ecran":false}}"#).await;
    wa.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().all(|p| !p.muet))).await;
}

#[tokio::test]
async fn les_nouvelles_donnees_partent_avec_le_compte() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let (_, m) = s.post(&format!("/salons/{salon}/sondages"), &alice, json!({"question": "Q ?", "options": ["a", "b"]})).await;
    let o = m["sondage"]["options"][0]["id"].clone();
    s.put(&format!("/sondages/{}/vote", m["sondage"]["id"].as_str().unwrap()), &bobby, json!({"options": [o]})).await;
    s.post(&format!("/salons/{salon}/programmes"), &bobby, json!({"texte": "plus tard", "envoi_le": maintenant() + 120_000})).await;
    let (_, ev) = s.post(&format!("/communautes/{comm}/evenements"), &alice, json!({"titre": "Fête", "debut": maintenant() + 3_600_000})).await;
    s.put(&format!("/evenements/{}/reponse", ev["id"].as_str().unwrap()), &bobby, json!({"reponse": "oui"})).await;
    let (_, ex) = s.get("/moi/export", &bobby).await;
    assert_eq!(ex["votes_de_sondage"].as_array().unwrap().len(), 1);
    assert_eq!(ex["messages_programmes_en_attente"][0]["texte"], "plus tard");
    assert_eq!(ex["reponses_aux_evenements"][0]["titre"], "Fête");

    // Suppression du compte : plus aucune trace de ces données.
    let (st, v) = s.post("/moi/suppression", &bobby, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await;
    assert!(st == 204 || st == 200, "{st} {v}");
    assert_eq!(s.compter("SELECT COUNT(*) FROM sondage_votes"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages_programmes"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM evenement_reponses WHERE utilisateur_id NOT IN (SELECT id FROM utilisateurs)"), 0);
}
