//! Temps réel (WebSocket) : authentification, événements, présence, salons vocaux, appels directs.
mod commun;
use commun::*;
use concord_protocole::perms::*;
use concord_protocole::{CommandeWs, EtatAppel, Evenement};
use serde_json::json;

fn est_erreur(e: &Evenement, cmd: &str) -> bool {
    matches!(e, Evenement::Erreur { commande, .. } if commande == cmd)
}

#[tokio::test]
async fn le_websocket_exige_un_jeton_valide_dans_le_premier_message() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    // Un premier message qui n'est pas une authentification : coupé.
    let mut w = Ws::ouvrir_nu(&s).await;
    w.envoyer(CommandeWs::Ping).await;
    assert!(w.est_fermee().await);
    // Faux jeton : coupé, avec une raison.
    let mut w = Ws::ouvrir_nu(&s).await;
    w.envoyer(CommandeWs::Auth { jeton: "A".repeat(43), appareil_id: None }).await;
    assert!(matches!(w.recevoir().await, Some(Evenement::Fermeture { .. })));
    assert!(w.est_fermee().await);
    // Du charabia : coupé.
    let mut w = Ws::ouvrir_nu(&s).await;
    w.envoyer_brut("{\"t\":\"auth\",\"d\":12}").await;
    assert!(w.est_fermee().await);
    // Le bon jeton : « Pret ».
    let _ok = Ws::ouvrir(&s, &a).await;
}

#[tokio::test]
async fn trop_d_echecs_d_authentification_ws_bloquent_l_adresse() {
    let s = demarrer().await;
    for _ in 0..10 {
        let mut w = Ws::ouvrir_nu(&s).await;
        w.envoyer(CommandeWs::Auth { jeton: "B".repeat(43), appareil_id: None }).await;
        let _ = w.recevoir().await;
    }
    // La 11e tentative n'obtient même plus de connexion.
    let r = tokio_tungstenite::connect_async(s.ws_url.as_str()).await;
    assert!(r.is_err(), "l'adresse aurait dû être bloquée");
}

#[tokio::test]
async fn un_silence_apres_la_connexion_ferme_la_porte() {
    let s = demarrer().await;
    let mut w = Ws::ouvrir_nu(&s).await;
    // Rien envoyé : au bout de 10 s le serveur ferme.
    let debut = std::time::Instant::now();
    loop {
        match tokio::time::timeout(std::time::Duration::from_secs(14), w.recevoir()).await {
            Ok(Some(Evenement::Fermeture { .. })) => break,
            Ok(Some(_)) => continue,
            Ok(None) => break,
            Err(_) => panic!("jamais fermée"),
        }
    }
    assert!(debut.elapsed().as_secs() <= 13);
}

#[tokio::test]
async fn evenements_de_messages_uniquement_pour_ceux_qui_ont_le_droit() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let d = s.inscrire("denis").await; // membre, mais sans accès au salon privé
    let intrus = s.inscrire("intrus").await; // pas membre
    let (comm, general) = s.communaute(&o, "Cité").await;
    for u in [&b, &d] {
        s.faire_rejoindre(&o, &comm, u).await;
    }
    let (_, det) = s.get(&format!("/communautes/{comm}"), &o).await;
    let tous = det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let prive = s.salon(&o, &comm, "coulisses", "texte").await;
    assert_eq!(s.put(&format!("/salons/{prive}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": VOIR_SALON})).await.0, 204);
    assert_eq!(s.put(&format!("/salons/{prive}/droits/membre/{}", b.id), &o, json!({"autoriser": VOIR_SALON, "refuser": 0})).await.0, 204);

    let mut wb = Ws::ouvrir(&s, &b).await;
    let mut wd = Ws::ouvrir(&s, &d).await;
    let mut wi = Ws::ouvrir(&s, &intrus).await;

    // Message dans le salon général : Bobby et Denis le reçoivent, l'intrus non.
    let m = s.message(&o, &general, "bonjour à tous").await;
    let mid = m["id"].as_str().unwrap().to_string();
    let e = wb.attendre(|e| matches!(e, Evenement::MessageCree(_))).await;
    assert!(matches!(&e, Evenement::MessageCree(m) if m.texte == "bonjour à tous"));
    wd.attendre(|e| matches!(e, Evenement::MessageCree(_))).await;
    assert!(wi.rien_pendant(400, |e| !matches!(e, Evenement::Presence { .. })).await, "l'intrus reçoit des événements !");

    // Message dans le salon privé : Bobby oui ; Denis et l'intrus non.
    s.message(&o, &prive, "secret d'équipe").await;
    wb.attendre(|e| matches!(e, Evenement::MessageCree(m) if m.texte == "secret d'équipe")).await;
    assert!(wd.rien_pendant(500, |e| matches!(e, Evenement::MessageCree(m) if m.texte == "secret d'équipe")).await, "fuite d'un message privé");
    assert!(wi.rien_pendant(100, |e| matches!(e, Evenement::MessageCree(_))).await);

    // Édition, réaction, suppression.
    assert_eq!(s.patch(&format!("/messages/{mid}"), &o, json!({"texte": "bonjour (corrigé)"})).await.0, 200);
    wb.attendre(|e| matches!(e, Evenement::MessageModifie(m) if m.texte == "bonjour (corrigé)")).await;
    assert_eq!(s.put_vide(&format!("/messages/{mid}/reactions/%F0%9F%91%8D"), &b).await.0, 200);
    wb.attendre(|e| matches!(e, Evenement::ReactionMaj { message_id, .. } if *message_id == mid)).await;
    assert_eq!(s.delete(&format!("/messages/{mid}"), &o).await.0, 204);
    wb.attendre(|e| matches!(e, Evenement::MessageSupprime { id, .. } if *id == mid)).await;
    wd.attendre(|e| matches!(e, Evenement::MessageSupprime { id, .. } if *id == mid)).await;
}

#[tokio::test]
async fn la_deconnexion_coupe_aussitot_le_temps_reel() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let mut w = Ws::ouvrir(&s, &a).await;
    assert_eq!(s.post("/deconnexion", &a, json!({})).await.0, 204);
    assert!(matches!(w.recevoir().await, Some(Evenement::Fermeture { .. })));
    assert!(w.est_fermee().await);
    // Idem après un changement de mot de passe, pour les AUTRES sessions.
    let a1 = s.connecter("alice").await;
    let a2 = s.connecter("alice").await;
    let mut w1 = Ws::ouvrir(&s, &a1).await;
    let mut w2 = Ws::ouvrir(&s, &a2).await;
    assert_eq!(s.put("/mot-de-passe", &a1, json!({"ancien": MDP, "nouveau": "un-autre-mot-de-passe-9"})).await.0, 204);
    assert!(matches!(w2.recevoir().await, Some(Evenement::Fermeture { .. })));
    assert!(w1.rien_pendant(300, |e| matches!(e, Evenement::Fermeture { .. })).await, "la session qui a changé le mot de passe reste ouverte");
}

#[tokio::test]
async fn limite_de_connexions_par_personne() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let mut ouvertes = vec![];
    for _ in 0..5 {
        ouvertes.push(Ws::ouvrir(&s, &a).await);
    }
    let mut de_trop = Ws::ouvrir_nu(&s).await;
    de_trop.envoyer(CommandeWs::Auth { jeton: a.jeton.clone(), appareil_id: None }).await;
    assert!(matches!(de_trop.recevoir().await, Some(Evenement::Fermeture { raison }) if raison == "trop_de_connexions"));
}

#[tokio::test]
async fn presence_frappe_et_commandes_invalides() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let intrus = s.inscrire("intrus").await;
    let (comm, salon) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let mut wa = Ws::ouvrir(&s, &a).await;
    // Bobby se connecte : Alice voit « en ligne » ; il se déconnecte : « hors-ligne ».
    let wb = Ws::ouvrir(&s, &b).await;
    wa.attendre(|e| matches!(e, Evenement::Presence { utilisateur_id, presence, .. } if *utilisateur_id == b.id && presence != "hors-ligne")).await;
    drop(wb);
    wa.attendre(|e| matches!(e, Evenement::Presence { utilisateur_id, presence, .. } if *utilisateur_id == b.id && presence == "hors-ligne")).await;
    // Mode invisible : il se connecte mais apparaît hors-ligne.
    assert_eq!(s.patch("/moi", &b, json!({"statut": "invisible"})).await.0, 200);
    let mut wb = Ws::ouvrir(&s, &b).await;
    assert!(wa.rien_pendant(400, |e| matches!(e, Evenement::Presence { utilisateur_id, presence, .. } if *utilisateur_id == b.id && presence != "hors-ligne")).await, "un invisible est apparu en ligne");
    // Frappe : reçue par les autres, pas par soi-même.
    wb.envoyer(CommandeWs::Frappe { salon_id: salon.clone() }).await;
    wa.attendre(|e| matches!(e, Evenement::Frappe { utilisateur_id, .. } if *utilisateur_id == b.id)).await;
    assert!(wb.rien_pendant(300, |e| matches!(e, Evenement::Frappe { .. })).await);
    // Un étranger ne peut pas « taper » dans un salon qu'il ne voit pas.
    let mut wi = Ws::ouvrir(&s, &intrus).await;
    wi.envoyer(CommandeWs::Frappe { salon_id: salon.clone() }).await;
    wi.attendre(|e| est_erreur(e, "frappe")).await;
    assert!(wa.rien_pendant(300, |e| matches!(e, Evenement::Frappe { utilisateur_id, .. } if *utilisateur_id == intrus.id)).await);
    // Ping / pong.
    wb.envoyer(CommandeWs::Ping).await;
    wb.attendre(|e| matches!(e, Evenement::Pong)).await;
    // Beaucoup de charabia : la connexion est coupée.
    for _ in 0..25 {
        wi.envoyer_brut("n'importe quoi").await;
    }
    assert!(wi.est_fermee().await);
}

#[tokio::test]
async fn salons_vocaux() {
    let s = demarrer().await; // max_voix = 4 dans les tests
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let c = s.inscrire("carol").await;
    let intrus = s.inscrire("intrus").await;
    let (comm, _) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &b).await;
    s.faire_rejoindre(&o, &comm, &c).await;
    let vocal = s.salon(&o, &comm, "vocal", "vocal").await;
    let texte = s.salon(&o, &comm, "texte2", "texte").await;
    let mut wo = Ws::ouvrir(&s, &o).await;
    let mut wb = Ws::ouvrir(&s, &b).await;
    let mut wc = Ws::ouvrir(&s, &c).await;
    let mut wi = Ws::ouvrir(&s, &intrus).await;

    // On ne rejoint pas un salon texte, ni un salon qu'on ne voit pas.
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: texte.clone() }).await;
    wb.attendre(|e| est_erreur(e, "voix_rejoindre")).await;
    wi.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wi.attendre(|e| est_erreur(e, "voix_rejoindre")).await;

    // Le propriétaire et Bobby rejoignent : chacun voit l'autre.
    wo.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 2)).await;
    wc.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 2)).await; // Carol, dans la communauté, le voit aussi
    assert!(wi.rien_pendant(300, |e| matches!(e, Evenement::VoixEtat { .. })).await, "un étranger voit qui est en vocal");

    // Signalisation : seulement entre personnes du MÊME salon vocal.
    wo.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "offre"}) }).await;
    let sig = wb.attendre(|e| matches!(e, Evenement::Signal { .. })).await;
    assert!(matches!(sig, Evenement::Signal { de, donnees } if de == o.id && donnees["sdp"] == "offre"));
    wo.envoyer(CommandeWs::Signal { a: c.id.clone(), donnees: json!({"sdp": "x"}) }).await; // Carol n'est pas dans le salon
    wo.attendre(|e| est_erreur(e, "signal")).await;
    assert!(wc.rien_pendant(300, |e| matches!(e, Evenement::Signal { .. })).await);
    wi.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "pirate"}) }).await;
    wi.attendre(|e| est_erreur(e, "signal")).await;
    assert!(wb.rien_pendant(300, |e| matches!(e, Evenement::Signal { de, .. } if *de == intrus.id)).await);
    // Signal trop gros.
    wo.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "x".repeat(20_000)}) }).await;
    wo.attendre(|e| est_erreur(e, "signal")).await;

    // Salon plein (4 max) : une cinquième personne est refusée.
    wc.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wc.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 3)).await;
    let d = s.inscrire("denis").await;
    let e = s.inscrire("elise").await;
    for u in [&d, &e] {
        s.faire_rejoindre(&o, &comm, u).await;
    }
    let mut wd = Ws::ouvrir(&s, &d).await;
    let mut we = Ws::ouvrir(&s, &e).await;
    wd.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    wd.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 4)).await;
    we.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
    we.attendre(|e| est_erreur(e, "voix_rejoindre")).await;

    // Quitter, ou perdre la connexion : la place est libérée et tout le monde le voit.
    wd.envoyer(CommandeWs::VoixQuitter).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 3)).await;
    drop(wc);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 2)).await;
    // Micro et caméra.
    wb.envoyer(CommandeWs::VoixEtat { muet: true, sourd: false, camera: true, ecran: false, main: false }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && p.muet && p.camera))).await;
}

#[tokio::test]
async fn moderation_vocale_et_droits_de_parole() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let modo = s.inscrire("modo").await;
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &modo).await;
    s.faire_rejoindre(&o, &comm, &b).await;
    let r_modo = s.role(&o, &comm, "Modo", COUPER_AUTRES).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{r_modo}", modo.id), &o).await.0, 204);
    let (_, det) = s.get(&format!("/communautes/{comm}"), &o).await;
    let tous = det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string();
    // Conférence : @everyone ne peut pas parler ni filmer.
    let conf = s.salon(&o, &comm, "conference", "vocal").await;
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": PARLER | VIDEO})).await.0, 204);
    let mut wo = Ws::ouvrir(&s, &o).await;
    let mut wm = Ws::ouvrir(&s, &modo).await;
    let mut wb = Ws::ouvrir(&s, &b).await;
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && p.muet_force))).await;
    // Il ne peut pas allumer sa caméra.
    wb.envoyer(CommandeWs::VoixEtat { muet: false, sourd: false, camera: true, ecran: false, main: false }).await;
    wb.attendre(|e| est_erreur(e, "voix_etat")).await;
    // Un membre ordinaire ne peut pas couper les autres.
    wb.envoyer(CommandeWs::VoixCouper { salon_id: conf.clone(), utilisateur_id: o.id.clone(), muet: true }).await;
    wb.attendre(|e| est_erreur(e, "voix_couper")).await;
    // Le modérateur peut libérer la parole de Bobby, mais pas toucher au propriétaire.
    wm.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wm.attendre(|e| matches!(e, Evenement::VoixEtat { .. })).await;
    wm.envoyer(CommandeWs::VoixCouper { salon_id: conf.clone(), utilisateur_id: b.id.clone(), muet: false }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && !p.muet_force))).await;
    wo.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.len() == 3)).await;
    wm.envoyer(CommandeWs::VoixCouper { salon_id: conf.clone(), utilisateur_id: o.id.clone(), muet: true }).await;
    wm.attendre(|e| est_erreur(e, "voix_couper")).await;
    // Exclusion : Bobby est expulsé de la communauté → il sort aussi du salon vocal.
    assert_eq!(s.post(&format!("/communautes/{comm}/membres/{}/exclusion", b.id), &o, json!({})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().all(|p| p.utilisateur_id != b.id))).await;
}

#[tokio::test]
async fn un_changement_de_droits_agit_tout_de_suite_sur_le_salon_vocal() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &b).await;
    let (_, det) = s.get(&format!("/communautes/{comm}"), &o).await;
    let tous = det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let conf = s.salon(&o, &comm, "conference", "vocal").await;
    let mut wo = Ws::ouvrir(&s, &o).await;
    let mut wb = Ws::ouvrir(&s, &b).await;
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && !p.muet_force))).await;
    // On retire le droit de parler : le micro de Bobby est forcé sans qu'il se reconnecte.
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": PARLER})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && p.muet_force))).await;
    // On le rend : le micro est libéré.
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": 0})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id && !p.muet_force))).await;
    // On retire le droit de se connecter : Bobby est sorti du salon, et la place est libre.
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": CONNEXION_VOCALE})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().all(|p| p.utilisateur_id != b.id))).await;
    // Il ne peut pas se reconnecter.
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wb.attendre(|e| est_erreur(e, "voix_rejoindre")).await;
    // Le salon devient invisible pour lui : s'il était dedans, il en sort aussi.
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": 0})).await.0, 204);
    wb.envoyer(CommandeWs::VoixRejoindre { salon_id: conf.clone() }).await;
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().any(|p| p.utilisateur_id == b.id))).await;
    assert_eq!(s.put(&format!("/salons/{conf}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": VOIR_SALON})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::VoixEtat { participants, .. } if participants.iter().all(|p| p.utilisateur_id != b.id))).await;
}

#[tokio::test]
async fn appels_directs() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let c = s.inscrire("carol").await; // inconnue
    let d = s.inscrire("denis").await; // connu de tous
    let (comm, _) = s.communaute(&a, "Maison").await;
    for u in [&b, &d] {
        s.faire_rejoindre(&a, &comm, u).await;
    }
    s.faire_rejoindre(&d, &s.communaute(&d, "Chez Denis").await.0, &c).await; // Carol ne connaît que Denis

    let mut wa = Ws::ouvrir(&s, &a).await;
    let mut wb = Ws::ouvrir(&s, &b).await;
    let mut wc = Ws::ouvrir(&s, &c).await;
    let mut wd = Ws::ouvrir(&s, &d).await;

    // Carol ne peut pas appeler Alice (aucune communauté en commun) : même réponse que « introuvable ».
    wc.envoyer(CommandeWs::AppelInviter { a: a.id.clone() }).await;
    wc.attendre(|e| est_erreur(e, "appel_inviter")).await;
    assert!(wa.rien_pendant(300, |e| matches!(e, Evenement::AppelEntrant { .. })).await, "Alice a été dérangée par une inconnue");
    // On ne s'appelle pas soi-même.
    wa.envoyer(CommandeWs::AppelInviter { a: a.id.clone() }).await;
    wa.attendre(|e| est_erreur(e, "appel_inviter")).await;
    // Alice appelle Bobby : il sonne.
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    let entrant = wb.attendre(|e| matches!(e, Evenement::AppelEntrant { .. })).await;
    let Evenement::AppelEntrant { appel_id, de, de_pseudo } = entrant else { unreachable!() };
    assert_eq!((de.as_str(), de_pseudo.as_str()), (a.id.as_str(), "alice"));
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Sonne, .. })).await;
    // Pendant qu'il sonne, Denis ne peut pas appeler Bobby (occupé) ni Alice.
    wd.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    wd.attendre(|e| est_erreur(e, "appel_inviter")).await;
    // Pas de signalisation avant que l'appel soit décroché.
    wa.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "trop tôt"}) }).await;
    wa.attendre(|e| est_erreur(e, "signal")).await;
    // Seul le destinataire peut répondre (Denis, qui ne participe pas, n'a aucun effet).
    wd.envoyer(CommandeWs::AppelRepondre { appel_id: appel_id.clone(), accepter: true }).await;
    wd.attendre(|e| est_erreur(e, "appel_repondre")).await;
    wa.envoyer(CommandeWs::AppelRepondre { appel_id: appel_id.clone(), accepter: true }).await; // l'appelant ne peut pas « se répondre »
    wa.attendre(|e| est_erreur(e, "appel_repondre")).await;
    // Bobby décroche.
    wb.envoyer(CommandeWs::AppelRepondre { appel_id: appel_id.clone(), accepter: true }).await;
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::EnCours, .. })).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::EnCours, .. })).await;
    // La signalisation passe dans les deux sens, et seulement entre eux.
    wa.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "offre"}) }).await;
    wb.attendre(|e| matches!(e, Evenement::Signal { donnees, .. } if donnees["sdp"] == "offre")).await;
    wb.envoyer(CommandeWs::Signal { a: a.id.clone(), donnees: json!({"sdp": "reponse"}) }).await;
    wa.attendre(|e| matches!(e, Evenement::Signal { donnees, .. } if donnees["sdp"] == "reponse")).await;
    wd.envoyer(CommandeWs::Signal { a: a.id.clone(), donnees: json!({"sdp": "espion"}) }).await;
    wd.attendre(|e| est_erreur(e, "signal")).await;
    assert!(wa.rien_pendant(300, |e| matches!(e, Evenement::Signal { de, .. } if *de == d.id)).await);
    // Alice quitte l'appel : il CONTINUE pour Bobby, mais plus rien ne passe depuis Alice.
    wa.envoyer(CommandeWs::AppelTerminer { appel_id: appel_id.clone() }).await;
    let Evenement::AppelEtat { etat, presents, expire_le, .. } =
        wb.attendre(|e| matches!(e, Evenement::AppelEtat { presents, .. } if presents.len() == 1)).await else { unreachable!() };
    assert_eq!(etat, EtatAppel::EnCours);
    assert_eq!(presents, vec![b.id.clone()]);
    assert!(expire_le.is_some(), "Bobby seul : l'appel doit annoncer quand il se fermera");
    wa.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "apres"}) }).await;
    wa.attendre(|e| est_erreur(e, "signal")).await;
    // Bobby part aussi : plus personne, l'appel est fini pour tout le monde.
    wb.envoyer(CommandeWs::AppelTerminer { appel_id: appel_id.clone() }).await;
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Termine, .. })).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Termine, .. })).await;
    assert!(s.e.voix.verrou().appels.is_empty());

    // Refus.
    wd.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    let Evenement::AppelEntrant { appel_id: id2, .. } = wb.attendre(|e| matches!(e, Evenement::AppelEntrant { .. })).await else { unreachable!() };
    wb.envoyer(CommandeWs::AppelRepondre { appel_id: id2, accepter: false }).await;
    wd.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Refuse, .. })).await;

    // Appel sans réponse : « manqué » au bout de 5 minutes.
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEntrant { .. })).await;
    { let mut v = s.e.voix.verrou(); for ap in v.appels.values_mut() { ap.seul_depuis = Some(0); } }
    concord_serveur::voix::nettoyer_appels_expires(&s.e);
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Manque, .. })).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Manque, .. })).await;

    // Blocage : plus d'appel possible, et un appel en cours s'arrête.
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    let Evenement::AppelEntrant { appel_id: id3, .. } = wb.attendre(|e| matches!(e, Evenement::AppelEntrant { .. })).await else { unreachable!() };
    wb.envoyer(CommandeWs::AppelRepondre { appel_id: id3, accepter: true }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::EnCours, .. })).await;
    assert_eq!(s.put_vide(&format!("/bloques/{}", a.id), &b).await.0, 204);
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Termine, .. })).await;
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    wa.attendre(|e| est_erreur(e, "appel_inviter")).await;

    // Déconnexion en plein appel : l'autre est prévenu.
    wd.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    let Evenement::AppelEntrant { appel_id: id4, .. } = wb.attendre(|e| matches!(e, Evenement::AppelEntrant { .. })).await else { unreachable!() };
    wb.envoyer(CommandeWs::AppelRepondre { appel_id: id4, accepter: true }).await;
    wd.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::EnCours, .. })).await;
    drop(wb);
    // Bobby a disparu : l'appel reste ouvert pour Denis (qui peut attendre qu'il revienne)…
    let Evenement::AppelEtat { presents, .. } =
        wd.attendre(|e| matches!(e, Evenement::AppelEtat { presents, .. } if presents.len() == 1)).await else { unreachable!() };
    assert_eq!(presents, vec![d.id.clone()]);
    // …mais seulement 5 minutes.
    { let mut v = s.e.voix.verrou(); for ap in v.appels.values_mut() { ap.seul_depuis = Some(0); } }
    concord_serveur::voix::nettoyer_appels_expires(&s.e);
    wd.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Termine, .. })).await;
    assert!(s.e.voix.verrou().appels.is_empty(), "un appel fantôme est resté en mémoire");
    assert!(s.e.voix.verrou().appel_de.is_empty());
}

#[tokio::test]
async fn appels_hors_ligne_quitter_rejoindre() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let mut wa = Ws::ouvrir(&s, &a).await;

    // Bobby n'est pas connecté : on peut quand même l'appeler, l'appel reste ouvert.
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Sonne, .. })).await;
    // Il ouvre l'application : on lui donne la liste de ses appels, et celui-ci sonne.
    let mut wb = Ws::ouvrir(&s, &b).await;
    let Some(Evenement::AppelsActifs { appels }) = wb.actifs.clone() else { unreachable!() };
    assert_eq!(appels.len(), 1);
    assert!(appels[0].entrant);
    assert_eq!(appels[0].avec, a.id);
    assert_eq!(appels[0].avec_pseudo.as_deref(), Some("alice"));
    let appel_id = appels[0].appel_id.clone();
    wb.envoyer(CommandeWs::AppelRepondre { appel_id: appel_id.clone(), accepter: true }).await;
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::EnCours, presents, expire_le: None, .. } if presents.len() == 2)).await;

    // La liste à la demande dit à chaque connexion si elle est, elle, dans l'appel.
    wb.envoyer(CommandeWs::AppelsSync).await;
    let Evenement::AppelsActifs { appels } = wb.attendre(|e| matches!(e, Evenement::AppelsActifs { .. })).await else { unreachable!() };
    assert!(appels[0].ici && !appels[0].entrant);
    assert_eq!(appels[0].presents.len(), 2);

    // Alice part et revient : l'appel n'a jamais été coupé.
    wa.envoyer(CommandeWs::AppelTerminer { appel_id: appel_id.clone() }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { presents, expire_le: Some(_), .. } if presents.len() == 1)).await;
    wa.envoyer(CommandeWs::AppelRejoindre { appel_id: appel_id.clone() }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { presents, expire_le: None, .. } if presents.len() == 2)).await;
    // La signalisation repasse.
    wa.envoyer(CommandeWs::Signal { a: b.id.clone(), donnees: json!({"sdp": "retour"}) }).await;
    wb.attendre(|e| matches!(e, Evenement::Signal { donnees, .. } if donnees["sdp"] == "retour")).await;

    // Une fenêtre qui se reconnecte reçoit la liste de ses appels : Alice y est encore (elle n'y est plus « présente »
    // sur l'ancienne connexion, mais l'appel existe).
    drop(wa);
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { presents, .. } if presents.len() == 1)).await;
    let mut wa2 = Ws::ouvrir(&s, &a).await;
    let Some(Evenement::AppelsActifs { appels }) = wa2.actifs.clone() else { unreachable!() };
    assert_eq!(appels.len(), 1);
    assert!(!appels[0].entrant, "Alice appelait : elle n'a pas à faire sonner son propre appel");
    wa2.envoyer(CommandeWs::AppelRejoindre { appel_id: appel_id.clone() }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { presents, .. } if presents.len() == 2)).await;
    // Un inconnu ne peut pas entrer dans cet appel.
    let c = s.inscrire("carol").await;
    let mut wc = Ws::ouvrir(&s, &c).await;
    wc.envoyer(CommandeWs::AppelRejoindre { appel_id: appel_id.clone() }).await;
    wc.attendre(|e| est_erreur(e, "appel_rejoindre")).await;

    // Les deux partent : fini, et plus rien d'ouvert.
    wa2.envoyer(CommandeWs::AppelTerminer { appel_id: appel_id.clone() }).await;
    wb.envoyer(CommandeWs::AppelTerminer { appel_id: appel_id.clone() }).await;
    wb.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Termine, .. })).await;
    assert!(s.e.voix.verrou().appels.is_empty());
    assert!(s.e.voix.verrou().appel_de.is_empty());
}

#[tokio::test]
async fn appel_manque_hors_ligne_est_annonce_a_la_connexion() {
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bobby").await;
    let (comm, _) = s.communaute(&a, "Maison").await;
    s.faire_rejoindre(&a, &comm, &b).await;
    let mut wa = Ws::ouvrir(&s, &a).await;
    // Alice appelle Bobby (hors ligne) puis raccroche avant qu'il revienne : l'appel est annulé.
    wa.envoyer(CommandeWs::AppelInviter { a: b.id.clone() }).await;
    let Evenement::AppelEtat { appel_id, .. } = wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Sonne, .. })).await else { unreachable!() };
    wa.envoyer(CommandeWs::AppelTerminer { appel_id }).await;
    wa.attendre(|e| matches!(e, Evenement::AppelEtat { etat: EtatAppel::Manque, .. })).await;
    assert!(s.e.voix.verrou().appels.is_empty());
    // Bobby revient : plus aucun appel ouvert (rien ne sonne dans le vide), mais il apprend qu'Alice a essayé.
    let mut wb = Ws::ouvrir(&s, &b).await;
    let Some(Evenement::AppelsActifs { appels }) = wb.actifs.clone() else { unreachable!() };
    assert!(appels.is_empty());
    let Evenement::AppelManque { de, de_pseudo, .. } = wb.attendre(|e| matches!(e, Evenement::AppelManque { .. })).await else { unreachable!() };
    assert_eq!((de.as_str(), de_pseudo.as_str()), (a.id.as_str(), "alice"));
    // Une seule fois.
    drop(wb);
    let mut wb = Ws::ouvrir(&s, &b).await;
    assert!(wb.rien_pendant(300, |e| matches!(e, Evenement::AppelManque { .. })).await);
}

// ───────────── Serveurs STUN / TURN pour les appels ─────────────

#[tokio::test]
async fn les_serveurs_ice_demandent_un_compte_et_ne_donnent_que_ce_que_l_admin_a_regle() {
    // Rien de réglé : aucun serveur (le choix de qui voit les adresses IP appartient à l'administrateur).
    let s = demarrer().await;
    let a = s.inscrire("alice").await;
    let (st, _) = s.req(reqwest::Method::GET, "/appel/ice", None, None).await;
    assert_eq!(st, 401, "sans compte, pas de serveurs");
    let (st, v) = s.get("/appel/ice", &a).await;
    assert_eq!(st, 200);
    assert_eq!(v["serveurs"], json!([]));

    // STUN + TURN réglés : le TURN reçoit des identifiants temporaires propres à chaque compte.
    let s = demarrer_avec(|c| {
        c.stun = vec!["stun:stun.exemple.org:3478".into()];
        c.turn = vec!["turn:relais.exemple.org:3478".into(), "turns:relais.exemple.org:5349".into()];
        c.turn_secret = Some("un-secret-bien-long-pour-coturn".into());
    })
    .await;
    let a = s.inscrire("alice").await;
    let b = s.inscrire("bob").await;
    let (st, va) = s.get("/appel/ice", &a).await;
    assert_eq!(st, 200);
    let serveurs = va["serveurs"].as_array().unwrap();
    assert_eq!(serveurs.len(), 2);
    assert_eq!(serveurs[0]["urls"], json!(["stun:stun.exemple.org:3478"]));
    assert!(serveurs[0].get("username").is_none(), "le STUN n'a pas d'identifiants");
    let nom = serveurs[1]["username"].as_str().unwrap();
    let (expire, qui) = nom.split_once(':').unwrap();
    let expire: i64 = expire.parse().unwrap();
    let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert!((expire - maintenant - 3600).abs() < 30, "valable une heure");
    assert_eq!(qui, a.id);
    assert_eq!(serveurs[1]["credential"].as_str().unwrap().len(), 28);
    assert_eq!(va["duree_s"], 3600);
    // Le secret lui-même ne sort jamais, et chaque compte a ses propres identifiants.
    assert!(!va.to_string().contains("un-secret-bien-long"));
    let (_, vb) = s.get("/appel/ice", &b).await;
    assert_ne!(vb["serveurs"][1]["credential"], va["serveurs"][1]["credential"]);
}

#[test]
fn la_configuration_refuse_un_turn_sans_secret_et_les_adresses_louches() {
    use concord_serveur::config::Config;
    let essayer = |vars: &[(&str, &str)]| {
        for (k, v) in vars {
            std::env::set_var(k, v);
        }
        let r = Config::depuis_env();
        for (k, _) in vars {
            std::env::remove_var(k);
        }
        r
    };
    assert!(essayer(&[("CONCORD_TURN", "turn:relais.exemple.org:3478")]).is_err(), "TURN sans secret");
    assert!(essayer(&[("CONCORD_TURN", "turn:relais.exemple.org:3478"), ("CONCORD_TURN_SECRET", "court")]).is_err(), "secret trop court");
    assert!(essayer(&[("CONCORD_STUN", "http://evil.example")]).is_err(), "mauvais schéma");
    assert!(essayer(&[("CONCORD_STUN", "stun:a.example:3478, javascript:alert(1)")]).is_err());
    assert!(essayer(&[("CONCORD_TURN", "turn:relais.exemple.org:3478"), ("CONCORD_TURN_SECRET", "un-secret-bien-long-pour-coturn")]).is_ok());
    assert!(essayer(&[("CONCORD_STUN", "stun:stun.exemple.org:3478")]).is_ok());
}

/// Quand les droits de quelqu'un changent, son écran doit l'apprendre tout de suite, salon par
/// salon : un modérateur nommé à l'instant doit voir le bouton « Supprimer », un salon rendu
/// privé doit disparaître de la liste, un salon rouvert doit réapparaître.
#[tokio::test]
async fn les_changements_de_droits_arrivent_aussitot_salon_par_salon() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let (comm, general) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &b).await;
    let mut wb = Ws::ouvrir(&s, &b).await;

    // 1. Un rôle donné : les droits de Bobby sur #général sont renvoyés avec ce rôle.
    let modo = s.role(&o, &comm, "Modo", GERER_MESSAGES).await;
    assert_eq!(s.put_vide(&format!("/communautes/{comm}/membres/{}/roles/{modo}", b.id), &o).await.0, 204);
    let e = wb
        .attendre(|e| matches!(e, Evenement::SalonMaj(sa) if sa.id == general && sa.mes_permissions & GERER_MESSAGES != 0))
        .await;
    assert!(matches!(e, Evenement::SalonMaj(_)));

    // 2. Le rôle retiré : il perd ce droit sur le salon.
    assert_eq!(s.delete(&format!("/communautes/{comm}/membres/{}/roles/{modo}", b.id), &o).await.0, 204);
    wb.attendre(|e| matches!(e, Evenement::SalonMaj(sa) if sa.id == general && sa.mes_permissions & GERER_MESSAGES == 0)).await;

    // 3. Un salon rendu invisible à tout le monde : il disparaît chez Bobby.
    let (_, det) = s.get(&format!("/communautes/{comm}"), &o).await;
    let tous = det["roles"].as_array().unwrap().iter().find(|r| r["defaut"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let prive = s.salon(&o, &comm, "coulisses", "texte").await;
    assert_eq!(s.put(&format!("/salons/{prive}/droits/role/{tous}"), &o, json!({"autoriser": 0, "refuser": VOIR_SALON})).await.0, 204);
    wb.attendre(|e| matches!(e, Evenement::SalonSupprime { id, .. } if *id == prive)).await;

    // 4. Rouvert : il réapparaît, avec ses droits.
    assert_eq!(s.delete(&format!("/salons/{prive}/droits/role/{tous}"), &o).await.0, 204);
    wb.attendre(|e| matches!(e, Evenement::SalonMaj(sa) if sa.id == prive && sa.mes_permissions & VOIR_SALON != 0)).await;
}

/// Qui efface son compte avec ses messages : ils disparaissent aussi des écrans déjà ouverts.
#[tokio::test]
async fn la_suppression_d_un_compte_efface_ses_messages_en_direct() {
    let s = demarrer().await;
    let o = s.inscrire("proprio").await;
    let b = s.inscrire("bobby").await;
    let (comm, general) = s.communaute(&o, "Cité").await;
    s.faire_rejoindre(&o, &comm, &b).await;
    let m1 = s.message(&b, &general, "à effacer").await["id"].as_str().unwrap().to_string();
    let m2 = s.message(&o, &general, "à garder").await["id"].as_str().unwrap().to_string();
    let mut wo = Ws::ouvrir(&s, &o).await;

    assert_eq!(s.post("/moi/suppression", &b, json!({"mot_de_passe": MDP, "supprimer_messages": true})).await.0, 204);
    wo.attendre(|e| matches!(e, Evenement::MessageSupprime { id, .. } if *id == m1)).await;
    wo.attendre(|e| matches!(e, Evenement::MembreParti { .. })).await;
    // Le message de la propriétaire n'est pas touché.
    let (_, liste) = s.get(&format!("/salons/{general}/messages"), &o).await;
    let ids: Vec<&str> = liste.as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec![m2.as_str()]);
}
