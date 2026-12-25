//! Le client face à un réseau hostile ou capricieux, et la connexion en direct.

mod commun;
use axum::http::{header, StatusCode};
use axum::routing::get;
use axum::Router;
use commun::*;
use concord_coeur::adresse::Adresse;
use concord_coeur::api::Api;
use concord_coeur::client::Client;
use concord_coeur::ws::{self, EvtFlux};
use concord_coeur::Erreur;
use concord_protocole::Evenement;
use reqwest::Method;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

async fn petit_serveur(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn les_redirections_ne_sont_jamais_suivies_et_le_jeton_ne_fuit_pas() {
    let vus = Arc::new(AtomicU32::new(0));
    let v2 = vus.clone();
    let cible = petit_serveur(Router::new().fallback(move || {
        let v = v2.clone();
        async move {
            v.fetch_add(1, Ordering::SeqCst);
            "ok"
        }
    }))
    .await;
    let c2 = cible.clone();
    let redirecteur = petit_serveur(Router::new().fallback(move || {
        let c = c2.clone();
        async move { (StatusCode::FOUND, [(header::LOCATION, format!("{c}/vole"))], "") }
    }))
    .await;
    let api = Api::nouveau(Adresse::analyser(&redirecteur).unwrap()).unwrap();
    api.definir_jeton(Some("JETON-SECRET".into()));
    let err = api.appeler(Method::GET, "/moi", None).await.unwrap_err();
    assert!(matches!(err, Erreur::Securite(_)), "{err}");
    assert_eq!(vus.load(Ordering::SeqCst), 0, "le client a suivi la redirection (et donc envoyé son jeton ailleurs)");
}

#[tokio::test]
async fn reponse_geante_refusee() {
    let url = petit_serveur(Router::new().route("/api/v1/info", get(|| async { "x".repeat(6 * 1024 * 1024) }))).await;
    let api = Api::nouveau(Adresse::analyser(&url).unwrap()).unwrap();
    let err = api.info().await.unwrap_err();
    assert!(matches!(err, Erreur::Reseau(_)), "{err}");
}

#[tokio::test]
async fn reponse_incomprehensible_ou_serveur_absent() {
    let url = petit_serveur(Router::new().route("/api/v1/info", get(|| async { (StatusCode::BAD_GATEWAY, "<html>proxy</html>") }))).await;
    let api = Api::nouveau(Adresse::analyser(&url).unwrap()).unwrap();
    match api.info().await.unwrap_err() {
        Erreur::Serveur { statut, message, .. } => {
            assert_eq!(statut, 502);
            assert!(!message.contains("<html>"), "le texte du serveur n'est pas affiché tel quel");
        }
        e => panic!("{e}"),
    }
    // Rien n'écoute sur ce port.
    let api = Api::nouveau(Adresse::analyser("http://127.0.0.1:1").unwrap()).unwrap();
    let err = api.info().await.unwrap_err();
    assert!(matches!(err, Erreur::Reseau(_)));
    assert!(!err.to_string().contains("127.0.0.1:1/"), "pas d'adresse complète dans les erreurs : {err}");
}

#[tokio::test]
async fn le_client_refuse_une_adresse_non_chiffree() {
    let p = Poste::nouveau();
    let r = Client::connecter("http://exemple.org", &p.dossier, &p.coffre, "alice", "x").await;
    assert!(matches!(r, Err(Erreur::Invalide(_))));
}

#[tokio::test]
async fn erreurs_du_serveur_lisibles() {
    let m = demarrer().await;
    let p = Poste::nouveau();
    let _alice = m.inscrire("alice", &p).await;
    let p2 = Poste::nouveau();
    let r = Client::connecter(&m.url, &p2.dossier, &p2.coffre, "alice", "mauvais-mot-de-passe").await;
    match r {
        Err(Erreur::Serveur { statut, code, message, .. }) => {
            assert_eq!(statut, 401);
            assert!(!code.is_empty() && !message.is_empty());
        }
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("connexion acceptée avec un mauvais mot de passe"),
    }
}

async fn attendre(f: &mut ws::Flux, voulu: impl Fn(&EvtFlux) -> bool) -> EvtFlux {
    timeout(Duration::from_secs(15), async {
        loop {
            let e = f.recevoir().await.expect("flux fermé");
            if voulu(&e) {
                return e;
            }
        }
    })
    .await
    .expect("événement attendu non reçu")
}

#[tokio::test]
async fn temps_reel_evenements_et_reconnexion() {
    let m = demarrer().await;
    let (pa, pb) = (Poste::nouveau(), Poste::nouveau());
    let alice = m.inscrire("alice", &pa).await;
    let bob = m.inscrire("bobby", &pb).await;
    m.rapprocher(&alice, &[&bob]).await;
    let idb = bob.moi().await.id;

    let mut flux = ws::demarrer(bob.api().clone(), Some(bob.appareil_id().await));
    attendre(&mut flux, |e| *e == EvtFlux::Connecte).await;

    // Un message privé déclenche une notification : Bob relève sa boîte.
    alice.envoyer_mp(&idb, "ping").await.unwrap();
    attendre(&mut flux, |e| matches!(e, EvtFlux::Serveur(Evenement::MpNouveau { .. }))).await;
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, "ping");

    // Coupure côté serveur : le client se reconnecte tout seul.
    m.e.hub.fermer_utilisateur(&idb, None, "test de coupure");
    attendre(&mut flux, |e| *e == EvtFlux::Perdu).await;
    attendre(&mut flux, |e| *e == EvtFlux::Connecte).await;
    alice.envoyer_mp(&idb, "après la coupure").await.unwrap();
    attendre(&mut flux, |e| matches!(e, EvtFlux::Serveur(Evenement::MpNouveau { .. }))).await;
    assert_eq!(bob.relever_mp().await.unwrap().nouveaux[0].texte, "après la coupure");

    // Une commande part bien (le serveur répond Pong, filtré ; une erreur de droit revient en événement).
    flux.commande(concord_protocole::CommandeWs::Frappe { salon_id: "0".repeat(32) }).await.unwrap();
    attendre(&mut flux, |e| matches!(e, EvtFlux::Serveur(Evenement::Erreur { .. }))).await;
}

#[tokio::test]
async fn session_revoquee_arrete_les_reconnexions() {
    let m = demarrer().await;
    let (pb, pb2) = (Poste::nouveau(), Poste::nouveau());
    let bob = m.inscrire("bobby", &pb).await;
    let mut flux = ws::demarrer(bob.api().clone(), None);
    attendre(&mut flux, |e| *e == EvtFlux::Connecte).await;
    // Bob se connecte ailleurs et coupe toutes les sessions.
    let bob2 = m.connecter("bobby", &pb2).await;
    bob2.api().appeler(Method::POST, "/deconnexion-partout", None).await.unwrap();
    attendre(&mut flux, |e| *e == EvtFlux::SessionTerminee).await;
    // Plus aucun événement ensuite : la tâche s'est arrêtée.
    let suite = timeout(Duration::from_secs(3), flux.recevoir()).await;
    assert!(matches!(suite, Ok(None) | Err(_)), "{suite:?}");
}

#[tokio::test]
async fn le_jeton_ne_voyage_pas_dans_l_adresse_du_websocket() {
    let a = Adresse::analyser("https://exemple.fr").unwrap();
    let u = a.ws().unwrap();
    assert!(u.query().is_none(), "{u}");
}
