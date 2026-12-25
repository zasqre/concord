//! Trouver des personnes, contacts (demandes à accepter), invitations à une personne précise.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::{Evenement, Relation};
use reqwest::Method;
use serde_json::{json, Value};

fn pseudos(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|p| p["utilisateur"]["pseudo"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn on_trouve_ceux_qu_on_connait_et_les_autres_seulement_par_leur_pseudo_exact() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol_dupont").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;

    // Bobby partage une communauté avec Alice : il apparaît, même avec un bout de pseudo.
    let (st, v) = s.get("/personnes?q=bo", &alice).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(pseudos(&v), vec!["bobby"]);
    assert_eq!(v[0]["relation"], "communaute");
    // Sans texte : la liste de ceux qu'on connaît.
    assert_eq!(pseudos(&s.get("/personnes", &alice).await.1), vec!["bobby"]);
    // Carol ne partage rien avec Alice : introuvable avec un bout de pseudo…
    assert!(pseudos(&s.get("/personnes?q=carol", &alice).await.1).is_empty());
    // …mais trouvable par son pseudo EXACT, et on ne voit alors que son pseudo.
    let (_, v) = s.get("/personnes?q=Carol_Dupont", &alice).await;
    assert_eq!(pseudos(&v), vec!["carol_dupont"]);
    assert_eq!(v[0]["relation"], "inconnu");
    assert_eq!(v[0]["utilisateur"]["presence"], "hors-ligne");
    assert_eq!(v[0]["utilisateur"]["apropos"], "");
    // On ne se trouve pas soi-même ; un texte absurde ne renvoie rien (et ne plante pas).
    assert!(pseudos(&s.get("/personnes?q=alice", &alice).await.1).is_empty());
    assert!(pseudos(&s.get("/personnes?q=%25", &alice).await.1).is_empty());
    assert!(pseudos(&s.get("/personnes?q=%5C_", &alice).await.1).is_empty());
    assert_eq!(s.req(Method::GET, "/personnes?q=bo", None, None).await.0, 401);
    let _ = carol;
}

#[tokio::test]
async fn un_blocage_rend_introuvable_dans_les_deux_sens() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    assert_eq!(s.put_vide(&format!("/bloques/{}", bobby.id), &alice).await.0, 204);
    assert!(pseudos(&s.get("/personnes?q=bobby", &alice).await.1).is_empty());
    assert!(pseudos(&s.get("/personnes?q=alice", &bobby).await.1).is_empty());
    // Une demande de contact vers quelqu'un de bloqué (ou qui nous bloque) : introuvable.
    assert_eq!(s.put_vide(&format!("/contacts/{}", bobby.id), &alice).await.0, 404);
    assert_eq!(s.put_vide(&format!("/contacts/{}", alice.id), &bobby).await.0, 404);
}

#[tokio::test]
async fn la_recherche_est_limitee() {
    let s = demarrer_avec(|c| c.limites.recherche = (3, 60)).await;
    let alice = s.inscrire("alice").await;
    for _ in 0..3 {
        assert_eq!(s.get("/personnes?q=zzz", &alice).await.0, 200);
    }
    assert_eq!(s.get("/personnes?q=zzz", &alice).await.0, 429);
}

#[tokio::test]
async fn contacts_demande_acceptation_refus_et_retrait() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let mut wb = Ws::ouvrir(&s, &bobby).await;

    // Pas de contact, pas de communauté : on ne peut pas s'écrire.
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 404);
    // Alice envoie une demande ; Bobby en est prévenu en direct.
    let (st, rel) = s.put_vide(&format!("/contacts/{}", bobby.id), &alice).await;
    assert_eq!((st, rel.as_str()), (200, Some("demande_envoyee")), "{rel}");
    wb.attendre(|e| matches!(e, Evenement::ContactsMaj)).await;
    // Renvoyer la demande ne change rien (pas de doublon).
    assert_eq!(s.put_vide(&format!("/contacts/{}", bobby.id), &alice).await.1, "demande_envoyee");
    // Chacun voit la demande à sa façon ; on voit le profil de celui qui nous écrit.
    let (_, cb) = s.get("/contacts", &bobby).await;
    assert_eq!(cb["recues"][0]["pseudo"], "alice");
    assert_eq!(s.get(&format!("/utilisateurs/{}", alice.id), &bobby).await.0, 200);
    let (_, ca) = s.get("/contacts", &alice).await;
    assert_eq!(ca["envoyees"][0]["pseudo"], "bobby");
    // Toujours pas de message privé tant que ce n'est pas accepté.
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 404);
    // Bobby accepte (en envoyant la demande en retour) : contacts.
    assert_eq!(s.put_vide(&format!("/contacts/{}", alice.id), &bobby).await.1, "contact");
    let (_, ca) = s.get("/contacts", &alice).await;
    assert_eq!(ca["contacts"][0]["pseudo"], "bobby");
    assert!(ca["envoyees"].as_array().unwrap().is_empty() && ca["recues"].as_array().unwrap().is_empty());
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 200);
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", alice.id), &bobby).await.0, 200);
    assert_eq!(s.get("/personnes?q=bob", &alice).await.1[0]["relation"], "contact");
    // Retirer le contact referme la porte.
    assert_eq!(s.delete(&format!("/contacts/{}", bobby.id), &alice).await.0, 204);
    assert_eq!(s.get(&format!("/utilisateurs/{}/appareils", bobby.id), &alice).await.0, 404);
    assert_eq!(s.get(&format!("/utilisateurs/{}", bobby.id), &alice).await.0, 404);

    // Refus : Carol demande, Bobby refuse ; plus aucune trace.
    s.put_vide(&format!("/contacts/{}", bobby.id), &carol).await;
    assert_eq!(s.delete(&format!("/contacts/{}", carol.id), &bobby).await.0, 204);
    assert!(s.get("/contacts", &bobby).await.1["recues"].as_array().unwrap().is_empty());
    assert_eq!(s.compter("SELECT COUNT(*) FROM demandes_contact"), 0);
    // Soi-même, id inexistant, id mal formé.
    assert_eq!(s.put_vide(&format!("/contacts/{}", alice.id), &alice).await.0, 400);
    assert_eq!(s.put_vide(&format!("/contacts/{}", concord_serveur::util::nouvel_id()), &alice).await.0, 404);
    assert_eq!(s.put_vide("/contacts/pas-un-id", &alice).await.0, 404);
}

#[tokio::test]
async fn bloquer_coupe_contact_demandes_et_invitations() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.put_vide(&format!("/contacts/{}", bobby.id), &alice).await;
    s.put_vide(&format!("/contacts/{}", alice.id), &bobby).await;
    assert_eq!(s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": bobby.id})).await.0, 201);
    assert_eq!(s.compter("SELECT COUNT(*) FROM contacts"), 1);
    assert_eq!(s.put_vide(&format!("/bloques/{}", bobby.id), &alice).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM contacts"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 0);
}

#[tokio::test]
async fn les_limites_des_contacts() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    for i in 0..concord_protocole::limites::DEMANDES_ENVOYEES_MAX {
        let u = s.inscrire(&format!("perso{i:03}")).await;
        assert_eq!(s.put_vide(&format!("/contacts/{}", u.id), &alice).await.0, 200);
    }
    let de_trop = s.inscrire("de_trop").await;
    assert_eq!(s.put_vide(&format!("/contacts/{}", de_trop.id), &alice).await.0, 409);
}

#[tokio::test]
async fn inviter_une_personne_precise_la_recevoir_et_repondre() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    let arrivee = s.role(&alice, &comm, "Nouveaux", 0).await;
    assert_eq!(s.patch(&format!("/communautes/{comm}"), &alice, json!({"role_arrivee": arrivee})).await.0, 200);
    let mut wb = Ws::ouvrir(&s, &bobby).await;

    // Alice invite Bobby (qu'elle ne connaît pas encore : par son pseudo exact, elle a son identifiant).
    let (st, inv) = s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": bobby.id})).await;
    assert_eq!(st, 201, "{inv}");
    wb.attendre(|e| matches!(e, Evenement::InvitationsMaj)).await;
    // Inviter deux fois la même personne ne crée pas de doublon.
    let (st, inv2) = s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": bobby.id})).await;
    assert_eq!((st, &inv2["id"]), (201, &inv["id"]));
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 1);

    let (_, recues) = s.get("/invitations-recues", &bobby).await;
    assert_eq!(recues[0]["communaute_nom"], "Maison");
    assert_eq!(recues[0]["de"]["pseudo"], "alice");
    assert_eq!(recues[0]["nb_membres"], 1);
    // Bobby est prévenu, mais n'est PAS encore dans la communauté.
    assert_eq!(s.get(&format!("/communautes/{comm}"), &bobby).await.0, 404);
    // Personne d'autre ne peut accepter à sa place.
    let id = recues[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&format!("/invitations-recues/{id}/acceptation"), &carol, json!({})).await.0, 404);
    assert!(s.get("/invitations-recues", &carol).await.1.as_array().unwrap().is_empty());

    let (st, d) = s.post(&format!("/invitations-recues/{id}/acceptation"), &bobby, json!({})).await;
    assert_eq!(st, 200, "{d}");
    assert_eq!(d["communaute"]["nom"], "Maison");
    // Il a reçu le rôle d'arrivée, et l'invitation a disparu.
    let (_, membres) = s.get(&format!("/communautes/{comm}/membres"), &alice).await;
    let b = membres.as_array().unwrap().iter().find(|m| m["utilisateur"]["pseudo"] == "bobby").unwrap();
    assert_eq!(b["roles"][0], arrivee.as_str());
    assert!(s.get("/invitations-recues", &bobby).await.1.as_array().unwrap().is_empty());
    // Déjà membre : on ne peut plus l'inviter.
    assert_eq!(s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": bobby.id})).await.0, 409);

    // Refus : Carol dit non, aucune trace, et Alice n'est pas prévenue du refus.
    let mut wa = Ws::ouvrir(&s, &alice).await;
    s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": carol.id})).await;
    let id2 = s.get("/invitations-recues", &carol).await.1[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.delete(&format!("/invitations-recues/{id2}"), &carol).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 0);
    assert!(wa.rien_pendant(300, |e| matches!(e, Evenement::InvitationsMaj)).await);
}

#[tokio::test]
async fn les_regles_de_l_invitation_ciblee() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let url = format!("/communautes/{comm}/inviter");
    // Il faut le droit de créer des invitations ; un non-membre ne peut pas du tout.
    let sans_droit = s.role(&alice, &comm, "Muets", 0).await;
    let _ = sans_droit;
    assert_eq!(s.post(&url, &carol, json!({"utilisateur_id": bobby.id})).await.0, 404);
    let defaut = s.role_defaut(&alice, &comm).await;
    assert_eq!(s.patch(&format!("/communautes/{comm}/roles/{defaut}"), &alice, json!({"permissions": VOIR_SALON | ENVOYER_MESSAGES})).await.0, 200);
    assert_eq!(s.post(&url, &bobby, json!({"utilisateur_id": carol.id})).await.0, 403);
    // Soi-même, inconnu, mal formé, pas d'identifiant.
    assert_eq!(s.post(&url, &alice, json!({"utilisateur_id": alice.id})).await.0, 400);
    assert_eq!(s.post(&url, &alice, json!({"utilisateur_id": concord_serveur::util::nouvel_id()})).await.0, 404);
    assert_eq!(s.post(&url, &alice, json!({"utilisateur_id": "x"})).await.0, 404);
    assert_eq!(s.post(&url, &alice, json!({})).await.0, 400);
    assert_eq!(s.post(&url, &alice, json!({"utilisateur_id": carol.id, "autre": 1})).await.0, 400);
    // Un banni ne peut pas être invité.
    assert_eq!(s.put(&format!("/communautes/{comm}/bannis/{}", carol.id), &alice, json!({})).await.0, 204);
    assert_eq!(s.post(&url, &alice, json!({"utilisateur_id": carol.id})).await.0, 409);
    // Et dans la recherche d'invitation, ceux qui sont déjà dedans ou bannis n'apparaissent pas.
    let (_, v) = s.get(&format!("/personnes?q=&pas_dans={comm}"), &alice).await;
    assert!(pseudos(&v).is_empty(), "{v}");
    // Sans le droit d'inviter, on ne peut pas non plus demander la liste des invitables.
    assert_eq!(s.get(&format!("/personnes?q=&pas_dans={comm}"), &bobby).await.0, 403);
}

#[tokio::test]
async fn gestion_des_invitations_en_attente_et_expiration() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.faire_rejoindre(&alice, &comm, &bobby).await;
    let (_, inv) = s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": carol.id})).await;
    let id = inv["id"].as_str().unwrap().to_string();
    // La liste des gestionnaires.
    let (st, l) = s.get(&format!("/communautes/{comm}/invitations-envoyees"), &alice).await;
    assert_eq!((st, l[0]["a"]["pseudo"].as_str()), (200, Some("carol")));
    assert_eq!(s.get(&format!("/communautes/{comm}/invitations-envoyees"), &bobby).await.0, 403);
    // Un membre ordinaire ne peut pas annuler l'invitation d'un autre ; l'auteur ou un gestionnaire, si.
    assert_eq!(s.delete(&format!("/communautes/{comm}/invitations-envoyees/{id}"), &bobby).await.0, 403);
    assert_eq!(s.delete(&format!("/communautes/{comm}/invitations-envoyees/{id}"), &alice).await.0, 204);
    assert_eq!(s.get("/invitations-recues", &carol).await.1.as_array().unwrap().len(), 0);
    // Expiration : une invitation vieille de plus de 30 jours n'est plus montrée, ni acceptable, puis elle est purgée.
    s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": carol.id})).await;
    let vieux = concord_serveur::util::maintenant_ms() - 31 * 24 * 3600 * 1000;
    s.e.db.avec(|c| Ok(c.execute("UPDATE invitations_directes SET cree_le = ?1", [vieux])?)).unwrap();
    assert!(s.get("/invitations-recues", &carol).await.1.as_array().unwrap().is_empty());
    let (_, l) = s.get(&format!("/communautes/{comm}/invitations-envoyees"), &alice).await;
    let id = l[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&format!("/invitations-recues/{id}/acceptation"), &carol, json!({})).await.0, 404);
    let p = concord_serveur::rgpd::purger(&s.e).unwrap();
    assert!(p.demandes_et_invitations >= 1);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 0);
}

#[tokio::test]
async fn supprimer_un_compte_efface_ses_contacts_et_invitations() {
    let s = demarrer().await;
    let alice = s.inscrire("alice").await;
    let bobby = s.inscrire("bobby").await;
    let carol = s.inscrire("carol").await;
    let (comm, _) = s.communaute(&alice, "Maison").await;
    s.put_vide(&format!("/contacts/{}", bobby.id), &carol).await;
    s.put_vide(&format!("/contacts/{}", carol.id), &bobby).await;
    s.post(&format!("/communautes/{comm}/inviter"), &alice, json!({"utilisateur_id": carol.id})).await;
    s.put_vide(&format!("/contacts/{}", alice.id), &carol).await;
    let (st, _) = s.post("/moi/suppression", &carol, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await;
    assert_eq!(st, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM contacts"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM demandes_contact"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM invitations_directes"), 0);
    let _ = Relation::Moi;
}
