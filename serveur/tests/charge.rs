//! Charge et concurrence : beaucoup d'utilisateurs en même temps, sans perte ni blocage.
mod commun;
use commun::*;
use concord_protocole::{CommandeWs, Evenement};
use concord_serveur::etat::Connexion;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cinq_cents_messages_en_parallele_aucun_perdu_aucun_double() {
    let s = Arc::new(demarrer().await);
    let proprio = s.inscrire("proprio").await;
    let (comm, salon) = s.communaute(&proprio, "Foule").await;
    let mut users = vec![];
    for i in 0..20 {
        let u = s.inscrire(&format!("membre{i:02}")).await;
        s.faire_rejoindre(&proprio, &comm, &u).await;
        users.push(u);
    }
    // 5 écouteurs en direct, qui comptent les messages créés.
    let compteurs: Vec<Arc<AtomicUsize>> = (0..5).map(|_| Arc::new(AtomicUsize::new(0))).collect();
    let mut lecteurs = vec![];
    for (i, c) in compteurs.iter().enumerate() {
        let mut w = Ws::ouvrir(&s, &users[i]).await;
        let c = c.clone();
        lecteurs.push(tokio::spawn(async move {
            while let Some(e) = w.recevoir().await {
                if matches!(e, Evenement::MessageCree(_)) {
                    c.fetch_add(1, Ordering::Relaxed);
                }
            }
        }));
    }
    let debut = std::time::Instant::now();
    let mut taches = vec![];
    for u in users.clone() {
        let (s, salon) = (s.clone(), salon.clone());
        taches.push(tokio::spawn(async move {
            for n in 0..25 {
                let (st, v) = s.post(&format!("/salons/{salon}/messages"), &u, json!({"texte": format!("{} #{n}", u.pseudo)})).await;
                assert_eq!(st, 201, "{v}");
            }
        }));
    }
    for t in taches {
        t.await.unwrap();
    }
    let duree = debut.elapsed();
    assert_eq!(s.compter("SELECT COUNT(*) FROM messages"), 500);
    assert_eq!(s.compter("SELECT COUNT(DISTINCT id) FROM messages"), 500);
    // Chaque écouteur a tout reçu (la file de 256 absorbe les rafales).
    tokio::time::sleep(Duration::from_millis(800)).await;
    for (i, c) in compteurs.iter().enumerate() {
        assert_eq!(c.load(Ordering::Relaxed), 500, "l'écouteur {i} a perdu des messages");
    }
    // L'historique est complet et dans l'ordre.
    let mut tous = vec![];
    let mut avant: Option<String> = None;
    loop {
        let url = match &avant {
            Some(a) => format!("/salons/{salon}/messages?limite=100&avant={a}"),
            None => format!("/salons/{salon}/messages?limite=100"),
        };
        let (_, page) = s.get(&url, &proprio).await;
        let page = page.as_array().unwrap().clone();
        if page.is_empty() {
            break;
        }
        avant = Some(page[0]["id"].as_str().unwrap().to_string());
        let mut ids: Vec<String> = page.iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
        ids.extend(tous);
        tous = ids;
    }
    assert_eq!(tous.len(), 500);
    assert!(tous.windows(2).all(|w| w[0] < w[1]), "ordre cassé");
    eprintln!("500 messages en {duree:?} avec 5 écouteurs en direct");
    assert!(duree < Duration::from_secs(20), "trop lent : {duree:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tempete_de_connexions_vocales_sans_blocage_ni_fuite() {
    let s = Arc::new(demarrer_avec(|c| c.max_voix = 25).await);
    let proprio = s.inscrire("proprio").await;
    let (comm, _) = s.communaute(&proprio, "Foule").await;
    let vocal = s.salon(&proprio, &comm, "vocal", "vocal").await;
    let mut taches = vec![];
    for i in 0..12 {
        let u = s.inscrire(&format!("membre{i:02}")).await;
        s.faire_rejoindre(&proprio, &comm, &u).await;
        let (s, vocal) = (s.clone(), vocal.clone());
        taches.push(tokio::spawn(async move {
            let mut w = Ws::ouvrir(&s, &u).await;
            for _ in 0..20 {
                w.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
                w.envoyer(CommandeWs::VoixEtat { muet: true, sourd: false, camera: false, ecran: false, main: false }).await;
                w.envoyer(CommandeWs::VoixQuitter).await;
            }
            w.envoyer(CommandeWs::VoixRejoindre { salon_id: vocal.clone() }).await;
            // On « plante » sans prévenir : la connexion est simplement abandonnée.
            drop(w);
        }));
    }
    for t in taches {
        tokio::time::timeout(Duration::from_secs(30), t).await.expect("blocage détecté").unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1200)).await;
    {
        let v = s.e.voix.verrou();
        assert!(v.salons.is_empty(), "salons vocaux fantômes : {:?}", v.salons.keys().collect::<Vec<_>>());
        assert!(v.place.is_empty(), "personnes fantômes");
    }
    assert!(s.e.hub.utilisateurs_en_ligne().is_empty(), "connexions fantômes dans le hub");
}

#[tokio::test]
async fn un_client_trop_lent_est_coupe_au_lieu_de_saturer_la_memoire() {
    let s = demarrer().await;
    let (tx, mut rx) = mpsc::channel(2);
    s.e.hub.ajouter(Connexion { id: s.e.hub.nouvel_id(), utilisateur_id: "lent".into(), jeton_hash: "h".into(), tx });
    let msg = Arc::new("x".to_string());
    for _ in 0..5 {
        s.e.hub.envoyer("lent", &msg);
    }
    assert!(!s.e.hub.en_ligne("lent"), "un client qui ne lit pas devrait être déconnecté");
    // Il a reçu ce qui tenait dans sa file, puis plus rien (fin du canal).
    assert!(rx.recv().await.is_some());
    assert!(rx.recv().await.is_some());
    assert!(rx.recv().await.is_none());
}
