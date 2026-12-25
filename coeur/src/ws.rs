//! Connexion en direct (WebSocket) : messages, présence, appels.
//!
//! Une tâche de fond garde la connexion ouverte : si elle tombe (Wi-Fi, mise en veille, serveur
//! redémarré), elle se reconnecte toute seule avec une attente croissante (1 s → 30 s).
//! Si le serveur dit que la session est terminée (jeton refusé), elle s'arrête et le signale.

use crate::api::Api;
use crate::erreur::{Erreur, Res};
use concord_protocole::{CommandeWs, Evenement};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{interval, sleep, timeout, Instant};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

// Un événement est consommé aussitôt : inutile de l'allouer sur le tas pour gagner quelques octets.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum EvtFlux {
    /// Connexion établie et authentifiée.
    Connecte,
    /// Un événement du serveur.
    Serveur(Evenement),
    /// La connexion est tombée ; une reconnexion est en cours.
    Perdu,
    /// Le serveur refuse la session : il faut se reconnecter avec le mot de passe. Plus aucune reconnexion automatique.
    SessionTerminee,
}

pub struct Flux {
    rx: mpsc::Receiver<EvtFlux>,
    commandes: mpsc::Sender<CommandeWs>,
    tache: JoinHandle<()>,
}

impl Flux {
    pub async fn recevoir(&mut self) -> Option<EvtFlux> {
        self.rx.recv().await
    }

    pub async fn commande(&self, c: CommandeWs) -> Res<()> {
        self.commandes.send(c).await.map_err(|_| Erreur::Reseau("connexion en direct fermée".into()))
    }

    /// Un envoyeur de commandes utilisable depuis une autre tâche (appels, frappe…).
    pub fn envoyeur(&self) -> mpsc::Sender<CommandeWs> {
        self.commandes.clone()
    }

    pub fn arreter(&self) {
        self.tache.abort();
    }
}

impl Drop for Flux {
    fn drop(&mut self) {
        self.tache.abort();
    }
}

const SILENCE_MAX: Duration = Duration::from_secs(60);

pub fn demarrer(api: Arc<Api>, appareil_id: Option<String>) -> Flux {
    let (tx, rx) = mpsc::channel::<EvtFlux>(512);
    let (ctx, crx) = mpsc::channel::<CommandeWs>(64);
    let tache = tokio::spawn(boucle(api, appareil_id, tx, crx));
    Flux { rx, commandes: ctx, tache }
}

async fn boucle(api: Arc<Api>, appareil_id: Option<String>, tx: mpsc::Sender<EvtFlux>, mut crx: mpsc::Receiver<CommandeWs>) {
    let mut attente = Duration::from_secs(1);
    loop {
        let Some(jeton) = api.jeton() else {
            let _ = tx.send(EvtFlux::SessionTerminee).await;
            return;
        };
        let mut etabli = false;
        let fin = une_connexion(&api, &jeton, appareil_id.clone(), &tx, &mut crx, &mut etabli).await;
        if tx.is_closed() {
            return;
        }
        if matches!(fin, Fin::FluxAbandonne) {
            return;
        }
        if etabli {
            attente = Duration::from_secs(1);
        }
        if tx.send(EvtFlux::Perdu).await.is_err() {
            return;
        }
        // Le jeton est-il encore valable ? Sinon, inutile de réessayer en boucle.
        if let Err(e) = api.moi().await {
            if e.statut() == Some(401) {
                let _ = tx.send(EvtFlux::SessionTerminee).await;
                return;
            }
        }
        let gigue = Duration::from_millis(u64::from(jeton.len() as u32 % 7) * 90 + (attente.as_millis() as u64 % 400));
        sleep(attente + gigue).await;
        attente = (attente * 2).min(Duration::from_secs(30));
    }
}

enum Fin {
    Perdue,
    FluxAbandonne,
}

async fn une_connexion(
    api: &Api,
    jeton: &str,
    appareil_id: Option<String>,
    tx: &mpsc::Sender<EvtFlux>,
    crx: &mut mpsc::Receiver<CommandeWs>,
    etabli: &mut bool,
) -> Fin {
    let Ok(url) = api.adresse().ws() else { return Fin::Perdue };
    let cfg = WebSocketConfig::default().max_message_size(Some(1 << 20)).max_frame_size(Some(1 << 20));
    let Ok(Ok((mut ws, _))) =
        timeout(Duration::from_secs(10), tokio_tungstenite::connect_async_with_config(url.as_str(), Some(cfg), false)).await
    else {
        return Fin::Perdue;
    };
    // Le jeton part dans le PREMIER MESSAGE, jamais dans l'adresse (les adresses finissent dans des journaux).
    let auth = CommandeWs::Auth { jeton: jeton.to_string(), appareil_id };
    let Ok(txt) = serde_json::to_string(&auth) else { return Fin::Perdue };
    if ws.send(Message::Text(txt.into())).await.is_err() {
        return Fin::Perdue;
    }
    let mut battement = interval(Duration::from_secs(20));
    battement.tick().await;
    let mut dernier = Instant::now();
    loop {
        tokio::select! {
            m = ws.next() => {
                let Some(Ok(m)) = m else { return Fin::Perdue };
                dernier = Instant::now();
                match m {
                    Message::Text(t) => match serde_json::from_str::<Evenement>(&t) {
                        Ok(Evenement::Pret { .. }) if !*etabli => {
                            *etabli = true;
                            if tx.send(EvtFlux::Connecte).await.is_err() { return Fin::FluxAbandonne; }
                            if let Ok(e) = serde_json::from_str::<Evenement>(&t) {
                                if tx.send(EvtFlux::Serveur(e)).await.is_err() { return Fin::FluxAbandonne; }
                            }
                        }
                        Ok(Evenement::Pong) => {}
                        Ok(Evenement::Fermeture { raison }) => {
                            let _ = tx.send(EvtFlux::Serveur(Evenement::Fermeture { raison })).await;
                            return Fin::Perdue;
                        }
                        Ok(e) => {
                            if tx.send(EvtFlux::Serveur(e)).await.is_err() { return Fin::FluxAbandonne; }
                        }
                        // Événement inconnu (serveur plus récent que l'application) : on l'ignore.
                        Err(_) => {}
                    },
                    Message::Ping(p) => { let _ = ws.send(Message::Pong(p)).await; }
                    Message::Close(_) => return Fin::Perdue,
                    _ => {}
                }
            }
            c = crx.recv() => {
                let Some(c) = c else { return Fin::FluxAbandonne };
                let Ok(txt) = serde_json::to_string(&c) else { continue };
                if ws.send(Message::Text(txt.into())).await.is_err() { return Fin::Perdue; }
            }
            _ = battement.tick() => {
                if dernier.elapsed() > SILENCE_MAX { return Fin::Perdue; }
                let Ok(txt) = serde_json::to_string(&CommandeWs::Ping) else { continue };
                if ws.send(Message::Text(txt.into())).await.is_err() { return Fin::Perdue; }
            }
        }
    }
}
