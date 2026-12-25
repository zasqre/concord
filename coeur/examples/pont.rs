//! Pont de TEST (jamais livré dans l'application) : relie une page ouverte dans un navigateur
//! ordinaire au vrai cœur Rust, pour pouvoir essayer l'interface contre un vrai serveur.
//!
//!   cargo run --example pont -- --port 5101 --donnees /tmp/alice --statique ../src
//!
//! Il n'écoute que sur 127.0.0.1. Dans l'application finale, c'est Tauri qui joue ce rôle.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use concord_coeur::commandes::{Appli, Emetteur};
use concord_coeur::stockage::CoffreFichier;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct Etat {
    appli: Arc<Appli>,
    evt: broadcast::Sender<(String, Value)>,
}

async fn commande(State(e): State<Etat>, Path(nom): Path<String>, Json(args): Json<Value>) -> impl IntoResponse {
    match e.appli.executer(&nom, args).await {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(err) => (StatusCode::BAD_REQUEST, Json(serde_json::to_value(err).unwrap_or(Value::Null))),
    }
}

async fn evenements(State(e): State<Etat>) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let rx = e.evt.subscribe();
    let flux = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok((nom, valeur)) => {
                    let ev = Event::default().data(json!({"nom": nom, "valeur": valeur}).to_string());
                    return Some((Ok(ev), rx));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(flux).keep_alive(KeepAlive::default())
}

#[tokio::main]
async fn main() {
    let mut port = 5100u16;
    let mut donnees = String::from("/tmp/concord-pont");
    let mut statique = String::from("../src");
    let mut a = std::env::args().skip(1);
    while let Some(arg) = a.next() {
        match arg.as_str() {
            "--port" => port = a.next().and_then(|p| p.parse().ok()).expect("--port N"),
            "--donnees" => donnees = a.next().expect("--donnees DIR"),
            "--statique" => statique = a.next().expect("--statique DIR"),
            autre => panic!("option inconnue : {autre}"),
        }
    }
    let dossier = std::path::PathBuf::from(&donnees);
    std::fs::create_dir_all(&dossier).unwrap();
    let (tx, _) = broadcast::channel(1024);
    let tx2 = tx.clone();
    let emetteur: Emetteur = Arc::new(move |nom, v| {
        let _ = tx2.send((nom.to_string(), v));
    });
    let coffre = Arc::new(CoffreFichier::nouveau(dossier.join("cles")));
    // Dans les tests, « Téléchargements » est un dossier jetable à côté des données.
    let telechargements = dossier.join("telechargements");
    std::fs::create_dir_all(&telechargements).unwrap();
    let appli = Arc::new(Appli::nouvelle(dossier.join("reseau"), coffre, emetteur).avec_telechargements(telechargements));
    let app = Router::new()
        .route("/cmd/{nom}", post(commande))
        .route("/evt", get(evenements))
        .fallback_service(ServeDir::new(statique))
        // Les fichiers passent en base64 dans la commande : on accepte de gros corps, comme le fait l'IPC de Tauri.
        .layer(axum::extract::DefaultBodyLimit::max(96 * 1024 * 1024))
        .with_state(Etat { appli, evt: tx });
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    println!("pont prêt sur http://127.0.0.1:{port}");
    axum::serve(l, app).await.unwrap();
}
