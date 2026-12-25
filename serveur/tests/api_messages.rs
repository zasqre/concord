//! Messages : chiffrement au repos, fils, réponses, réactions, droits de salon, mode lent, recherche.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use serde_json::{json, Value};

async fn defaut(s: &Srv, o: &U, comm: &str) -> String {
    let (_, det) = s.get(&format!("/communautes/{comm}"), o).await;
    det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string()
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn les_messages_sont_chiffres_dans_la_base() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&a, "Maison").await;
    let secret = "mot-secret-xyz-12345-éàù";
    let m1 = s.message(&a, &salon, secret).await;
    let m2 = s.message(&a, &salon, "un autre message").await;
    // Le texte en clair n'apparaît nulle part dans la table des messages.
    let trouve = s
        .e
        .db
        .avec(|c| {
            let mut st = c.prepare("SELECT nonce, chiffre FROM messages")?;
            let lignes: Vec<(Vec<u8>, Vec<u8>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            Ok(lignes.iter().any(|(n, ch)| ch.windows(6).any(|w| w == b"secret") || n.windows(6).any(|w| w == b"secret")))
        })
        .unwrap();
    assert!(!trouve, "le texte est lisible dans la base !");
    // Deux messages identiques donnent des textes chiffrés différents (nonce aléatoire).
    let m3 = s.message(&a, &salon, secret).await;
    let (c1, c3): (Vec<u8>, Vec<u8>) = s
        .e
        .db
        .avec(|c| {
            let a: Vec<u8> = c.query_row("SELECT chiffre FROM messages WHERE id = ?1", [m1["id"].as_str().unwrap()], |r| r.get(0))?;
            let b: Vec<u8> = c.query_row("SELECT chiffre FROM messages WHERE id = ?1", [m3["id"].as_str().unwrap()], |r| r.get(0))?;
            Ok((a, b))
        })
        .unwrap();
    assert_ne!(c1, c3);
    // Un attaquant qui a accès à la base copie le texte chiffré du message 1 dans le message 2 :
    // il ne peut pas faire dire au message 2 ce que disait le message 1.
    let (id1, id2) = (m1["id"].as_str().unwrap(), m2["id"].as_str().unwrap());
    s.e.db
        .avec(|c| {
            c.execute(
                "UPDATE messages SET nonce = (SELECT nonce FROM messages WHERE id = ?1), chiffre = (SELECT chiffre FROM messages WHERE id = ?1) WHERE id = ?2",
                [id1, id2],
            )?;
            Ok(())
        })
        .unwrap();
    let (st, v) = s.get(&format!("/salons/{salon}/messages"), &a).await;
    assert_eq!(st, 200);
    let t2 = v.as_array().unwrap().iter().find(|m| m["id"] == id2).unwrap()["texte"].as_str().unwrap().to_string();
    assert_eq!(t2, "[message illisible]", "le texte chiffré copié ne doit pas se déchiffrer ailleurs");
    // Le vrai message, lui, se lit toujours.
    let t1 = v.as_array().unwrap().iter().find(|m| m["id"] == id1).unwrap()["texte"].as_str().unwrap().to_string();
    assert_eq!(t1, secret);
}

#[tokio::test]
async fn reponses_fils_edition_suppression() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let racine = s.message(&a, &salon, "Qui a une idée ?").await;
    let rid = racine["id"].as_str().unwrap().to_string();
    // Réponse citée.
    let (st, rep) = s.post(&format!("/salons/{salon}/messages"), &b, json!({"texte": "Moi !", "reponse_a": rid})).await;
    assert_eq!(st, 201, "{rep}");
    assert_eq!(rep["apercu_reponse"]["auteur_pseudo"], "alice");
    assert_eq!(rep["apercu_reponse"]["extrait"], "Qui a une idée ?");
    // Fil : deux réponses, dont une aussi visible dans le salon.
    let (st, f1) = s.post(&format!("/salons/{salon}/messages"), &b, json!({"texte": "dans le fil 1", "fil_de": rid})).await;
    assert_eq!(st, 201, "{f1}");
    let (st, f2) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "dans le fil 2", "fil_de": rid, "aussi_dans_salon": true})).await;
    assert_eq!(st, 201, "{f2}");
    let (_, hist) = s.get(&format!("/salons/{salon}/messages"), &a).await;
    let textes: Vec<&str> = hist.as_array().unwrap().iter().map(|m| m["texte"].as_str().unwrap()).collect();
    assert!(textes.contains(&"dans le fil 2"), "{textes:?}");
    assert!(!textes.contains(&"dans le fil 1"), "une réponse de fil ne s'affiche pas dans le salon : {textes:?}");
    let racine_lue = hist.as_array().unwrap().iter().find(|m| m["id"] == rid.as_str()).unwrap();
    assert_eq!(racine_lue["nb_reponses_fil"], 2);
    let (st, fil) = s.get(&format!("/messages/{rid}/fil"), &b).await;
    assert_eq!(st, 200);
    assert_eq!(fil.as_array().unwrap().len(), 2);
    // Erreurs de forme.
    let (st, _) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "x", "fil_de": f1["id"]})).await;
    assert_eq!(st, 400, "on ne répond pas dans un fil de fil");
    let (st, _) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "x", "aussi_dans_salon": true})).await;
    assert_eq!(st, 400);
    let (st, _) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "x", "reponse_a": concord_serveur::util::nouvel_id()})).await;
    assert_eq!(st, 400);
    // Une réponse ne peut pas viser un message d'un AUTRE salon.
    let autre = s.salon(&a, &comm, "autre", "texte").await;
    let (st, _) = s.post(&format!("/salons/{autre}/messages"), &a, json!({"texte": "x", "reponse_a": rid})).await;
    assert_eq!(st, 400);
    let (st, _) = s.post(&format!("/salons/{autre}/messages"), &a, json!({"texte": "x", "fil_de": rid})).await;
    assert_eq!(st, 400);
    // Édition : seul l'auteur.
    let (st, v) = s.patch(&format!("/messages/{rid}"), &a, json!({"texte": "Qui a une bonne idée ?"})).await;
    assert_eq!(st, 200, "{v}");
    assert!(v["modifie_le"].is_number());
    assert_eq!(s.patch(&format!("/messages/{rid}"), &b, json!({"texte": "piraté"})).await.0, 403);
    // Réactions.
    let thumb = "%F0%9F%91%8D";
    let (st, r) = s.put_vide(&format!("/messages/{rid}/reactions/{thumb}"), &b).await;
    assert_eq!(st, 200);
    assert_eq!(r.as_array().unwrap().len(), 1);
    let (_, r) = s.put_vide(&format!("/messages/{rid}/reactions/{thumb}"), &b).await;
    assert_eq!(r[0]["utilisateurs"].as_array().unwrap().len(), 1, "réagir deux fois ne compte qu'une fois");
    let (_, r) = s.put_vide(&format!("/messages/{rid}/reactions/{thumb}"), &a).await;
    assert_eq!(r[0]["utilisateurs"].as_array().unwrap().len(), 2);
    let (_, r) = s.delete(&format!("/messages/{rid}/reactions/{thumb}"), &b).await;
    assert_eq!(r[0]["utilisateurs"].as_array().unwrap().len(), 1);
    // Trop de réactions différentes sur un même message.
    let emojis = ["😀","😁","😂","🤣","😃","😄","😅","😆","😉","😊","😋","😎","😍","😘","🥰","😗","😙","😚","🙂","🤗","🤩"];
    let mut dernier = 0;
    for e in emojis {
        let enc: String = e.bytes().map(|x| format!("%{x:02X}")).collect();
        dernier = s.put_vide(&format!("/messages/{rid}/reactions/{enc}"), &a).await.0;
    }
    assert_eq!(dernier, 409, "plus de 20 emojis différents acceptés");
    // Suppression : par l'auteur seulement (ou un modérateur). La racine emporte son fil.
    assert_eq!(s.delete(&format!("/messages/{rid}"), &b).await.0, 403);
    assert_eq!(s.delete(&format!("/messages/{rid}"), &a).await.0, 204);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages WHERE fil_de IS NOT NULL"), 0);
    assert_eq!(s.compter("SELECT COUNT(*) FROM reactions"), 0, "les réactions disparaissent avec le message");
    assert_eq!(s.get(&format!("/messages/{rid}/fil"), &a).await.0, 404);
}

#[tokio::test]
async fn pagination_et_rattrapage_apres_coupure() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&a, "Maison").await;
    let mut tous = vec![];
    for i in 0..30 {
        tous.push(s.message(&a, &salon, &format!("m{i:02}")).await["id"].as_str().unwrap().to_string());
    }
    // Les 10 derniers, dans l'ordre chronologique.
    let (_, v) = s.get(&format!("/salons/{salon}/messages?limite=10"), &a).await;
    assert_eq!(ids(&v), tous[20..].to_vec());
    // Les 10 d'avant.
    let (_, v) = s.get(&format!("/salons/{salon}/messages?limite=10&avant={}", tous[20]), &a).await;
    assert_eq!(ids(&v), tous[10..20].to_vec());
    // Rattrapage : tout ce qui est plus récent que le message 25, du plus ancien au plus récent.
    let (_, v) = s.get(&format!("/salons/{salon}/messages?limite=100&apres={}", tous[25]), &a).await;
    assert_eq!(ids(&v), tous[26..].to_vec());
    // Début de l'historique : plus rien avant.
    let (_, v) = s.get(&format!("/salons/{salon}/messages?avant={}", tous[0]), &a).await;
    assert!(ids(&v).is_empty());
}

#[tokio::test]
async fn un_envoi_repete_ne_cree_pas_de_doublon() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (_, salon) = s.communaute(&a, "Maison").await;
    let (st1, v1) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "une seule fois", "nonce": "abc-123"})).await;
    let (st2, v2) = s.post(&format!("/salons/{salon}/messages"), &a, json!({"texte": "une seule fois", "nonce": "abc-123"})).await;
    assert_eq!((st1, st2), (201, 200));
    assert_eq!(v1["id"], v2["id"]);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 1);
    // Le nonce d'un autre utilisateur n'interfère pas.
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&a, "Autre").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let (_, d) = s.get(&format!("/communautes/{comm}"), &b).await;
    let salon2 = d["salons"][0]["id"].as_str().unwrap().to_string();
    let (st, _) = s.post(&format!("/salons/{salon2}/messages"), &b, json!({"texte": "à moi", "nonce": "abc-123"})).await;
    assert_eq!(st, 201);
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 2);
}

#[tokio::test]
async fn droits_de_salon_salon_prive_lecture_seule_mode_lent_sourdine() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let staff = s.inscrire("equipier").await;
    let simple = s.inscrire("simple").await;
    let (comm, general) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &staff).await;
    s.faire_rejoindre(&o, &comm, &simple).await;
    let r_staff = s.role(&o, &comm, "Staff", 0).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r_staff}", staff.id), &o).await.0, 204);
    let tous = defaut(&s, &o, &comm).await;

    // ── Salon privé : invisible pour @everyone, visible pour Staff ──
    let prive = s.salon(&o, &comm, "coulisses", "texte").await;
    assert_eq!(s.put(&format!("/salons/{prive}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": VOIR_SALON | ENVOYER_MESSAGES})).await.0, 204);
    assert_eq!(s.put(&format!("/salons/{prive}/droits/role/{r_staff}"), &o, json!({"autoriser": VOIR_SALON | ENVOYER_MESSAGES | LIRE_HISTORIQUE, "refuser": 0})).await.0, 204);
    s.message(&staff, &prive, "réservé à l'équipe").await;
    let (_, det) = s.get(&format!("/communautes/{comm}"), &simple).await;
    let noms: Vec<&str> = det["salons"].as_array().unwrap().iter().map(|x| x["nom"].as_str().unwrap()).collect();
    assert!(!noms.contains(&"coulisses"), "salon privé visible : {noms:?}");
    assert_eq!(s.get(&format!("/salons/{prive}/messages"), &simple).await.0, 404);
    assert_eq!(s.post(&format!("/salons/{prive}/messages"), &simple, json!({"texte": "coucou"})).await.0, 404);
    assert_eq!(s.get(&format!("/communautes/{comm}/recherche?q=equipe"), &simple).await.1.as_array().unwrap().len(), 0, "la recherche ne doit pas révéler un salon privé");
    assert_eq!(s.get(&format!("/communautes/{comm}/recherche?q=equipe"), &staff).await.1.as_array().unwrap().len(), 1);
    // Exception pour UN membre : « simple » est autorisé, malgré le refus pour @everyone.
    assert_eq!(s.put(&format!("/salons/{prive}/droits/membre/{}", simple.id), &o, json!({"autoriser": VOIR_SALON | LIRE_HISTORIQUE, "refuser": 0})).await.0, 204);
    assert_eq!(s.get(&format!("/salons/{prive}/messages"), &simple).await.0, 200);
    assert_eq!(s.post(&format!("/salons/{prive}/messages"), &simple, json!({"texte": "coucou"})).await.0, 403, "il peut lire, pas écrire");

    // ── Lecture seule (annonces) ──
    let annonces = s.salon(&o, &comm, "annonces", "texte").await;
    assert_eq!(s.put(&format!("/salons/{annonces}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": ENVOYER_MESSAGES | REAGIR})).await.0, 204);
    s.message(&o, &annonces, "Bienvenue").await; // le propriétaire passe toujours
    assert_eq!(s.post(&format!("/salons/{annonces}/messages"), &simple, json!({"texte": "hello"})).await.0, 403);
    assert_eq!(s.get(&format!("/salons/{annonces}/messages"), &simple).await.0, 200);
    let (_, hist) = s.get(&format!("/salons/{annonces}/messages"), &simple).await;
    let mid = hist[0]["id"].as_str().unwrap().to_string();
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/%F0%9F%91%8D"), &simple).await.0, 403);

    // ── Mode lent : 1 message / 60 s, sauf pour les modérateurs ──
    assert_eq!(s.patch(&format!("/salons/{general}"), &o, json!({"mode_lent_s": 60})).await.0, 200);
    assert_eq!(s.post(&format!("/salons/{general}/messages"), &simple, json!({"texte": "un"})).await.0, 201);
    let (st, v, h) = s
        .req_complet(reqwest::Method::POST, &format!("/salons/{general}/messages"), Some(&simple.jeton), Some(json!({"texte": "deux"})))
        .await;
    assert_eq!(st, 429, "{v}");
    assert!(h.get("retry-after").is_some());
    assert_eq!(s.post(&format!("/salons/{general}/messages"), &o, json!({"texte": "a"})).await.0, 201);
    assert_eq!(s.post(&format!("/salons/{general}/messages"), &o, json!({"texte": "b"})).await.0, 201, "le propriétaire n'est pas ralenti");
    assert_eq!(s.patch(&format!("/salons/{general}"), &o, json!({"mode_lent_s": 0})).await.0, 200);

    // ── Mise en sourdine ──
    assert_eq!(s.put(&format!("/communautes/{comm}/membres/{}/sourdine", simple.id), &o, json!({"duree_s": 3600, "raison": "calme-toi"})).await.0, 204);
    assert_eq!(s.post(&format!("/salons/{general}/messages"), &simple, json!({"texte": "je parle quand même"})).await.0, 403);
    assert_eq!(s.get(&format!("/salons/{general}/messages"), &simple).await.0, 200, "il peut toujours lire");
    assert_eq!(s.delete(&format!("/communautes/{comm}/membres/{}/sourdine", simple.id), &o).await.0, 204);
    assert_eq!(s.post(&format!("/salons/{general}/messages"), &simple, json!({"texte": "me revoilà"})).await.0, 201);
    // Salon vocal : pas de messages.
    let vocal = s.salon(&o, &comm, "vocal", "vocal").await;
    assert_eq!(s.post(&format!("/salons/{vocal}/messages"), &o, json!({"texte": "x"})).await.0, 400);
}

#[tokio::test]
async fn recherche_sans_accents_et_filtres() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    s.message(&a, &salon, "L'éléphant mange des cerises").await;
    s.message(&b, &salon, "Un autre éléphant, plus gros").await;
    s.message(&b, &salon, "rien à voir").await;
    let (st, v) = s.get(&format!("/communautes/{comm}/recherche?q=ELEPHANT"), &a).await;
    assert_eq!(st, 200);
    assert_eq!(v.as_array().unwrap().len(), 2);
    let (_, v) = s.get(&format!("/communautes/{comm}/recherche?q=elephant%20cerises"), &a).await;
    assert_eq!(v.as_array().unwrap().len(), 1, "tous les mots doivent être présents");
    let (_, v) = s.get(&format!("/communautes/{comm}/recherche?q=elephant&auteur={}", b.id), &a).await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["auteur_pseudo"], "bobby");
    assert_eq!(s.get(&format!("/communautes/{comm}/recherche?q="), &a).await.0, 400);
    assert_eq!(s.get(&format!("/communautes/{comm}/recherche?q={}", "a".repeat(200)), &a).await.0, 400);
}
