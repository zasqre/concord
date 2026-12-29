//! Temps réel : une connexion WebSocket par fenêtre ouverte.
//!
//! Sécurité :
//! - le jeton n'est JAMAIS dans l'adresse (elle finirait dans des journaux) : le client l'envoie
//!   dans son tout premier message, et dispose de 10 secondes pour le faire ;
//! - taille maximale des messages, nombre maximal de connexions par personne et par adresse ;
//! - débit maximal de commandes, et coupure d'un client qui lit trop lentement ;
//! - la session est revérifiée régulièrement (déconnexion = coupure immédiate du temps réel).

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use concord_protocole::perms::*;
use concord_protocole::*;
use futures_util::{SinkExt, StreamExt};
use rusqlite::OptionalExtension;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{interval, timeout, Instant, MissedTickBehavior};

use crate::auth::limite;
use crate::erreur::{Erreur, Res};
use crate::etat::{Connexion, E};
use crate::extracteurs::{verifier_session, Auth, Ip};
use crate::permissions;
use crate::util::maintenant_ms;
use crate::valid;
use crate::voix;

pub const BATTEMENT_S: u32 = 25;
const SILENCE_MAX: Duration = Duration::from_secs(75);
const DELAI_AUTH: Duration = Duration::from_secs(10);
const TAILLE_MAX: usize = 64 * 1024;
const FILE_SORTANTE: usize = 256;

pub async fn ws_handler(State(e): State<E>, Ip(ip): Ip, ws: WebSocketUpgrade) -> Response {
    // Frein contre l'ouverture en rafale de connexions par une même adresse.
    if let Err(err) = limite(&e, &format!("ws:{ip}"), (40, 60)) {
        return err.into_response();
    }
    if let Err(secondes) = e.lim.verifier(&format!("ws-echec:{ip}"), 10, 600) {
        return Erreur::trop_de_requetes(secondes).into_response();
    }
    ws.max_message_size(TAILLE_MAX)
        .max_frame_size(TAILLE_MAX)
        .on_upgrade(move |socket| session(e, socket, ip))
}

async fn fermer(socket: &mut WebSocket, raison: &str) {
    let txt = serde_json::to_string(&Evenement::Fermeture { raison: raison.to_string() }).unwrap_or_default();
    let _ = socket.send(Message::Text(txt.into())).await;
    let _ = socket.send(Message::Close(Some(CloseFrame { code: 1000, reason: "".into() }))).await;
}

async fn session(e: E, mut socket: WebSocket, ip: IpAddr) {
    // ── 1. Authentification par le premier message ──
    let auth = match timeout(DELAI_AUTH, authentifier(&e, &mut socket)).await {
        Ok(Ok(a)) => a,
        Ok(Err(raison)) => {
            e.lim.noter(&format!("ws-echec:{ip}"), 600);
            fermer(&mut socket, raison).await;
            return;
        }
        Err(_) => {
            e.lim.noter(&format!("ws-echec:{ip}"), 600);
            fermer(&mut socket, "delai_authentification").await;
            return;
        }
    };
    let uid = auth.id.clone();
    let pseudo = auth.pseudo.clone();

    // ── 2. Enregistrement dans le hub ──
    let (tx, mut rx) = mpsc::channel::<Arc<String>>(FILE_SORTANTE);
    let conn = e.hub.nouvel_id();
    if e.hub.nb_connexions(&uid) >= e.cfg.limites.connexions_ws_par_utilisateur {
        fermer(&mut socket, "trop_de_connexions").await;
        return;
    }
    let premiere = e.hub.ajouter(Connexion { id: conn, utilisateur_id: uid.clone(), jeton_hash: auth.jeton_hash.clone(), tx }) == 1;
    let pret = serde_json::to_string(&Evenement::Pret { utilisateur_id: uid.clone(), battement_s: BATTEMENT_S }).unwrap_or_default();
    if socket.send(Message::Text(pret.into())).await.is_err() {
        nettoyer(&e, &uid, conn);
        return;
    }
    // Cette fenêtre reçoit tout de suite la liste exacte de ses appels ouverts (et ceux qu'elle a manqués) : plus d'appel « fantôme ».
    voix::synchroniser(&e, &uid, conn);
    if premiere {
        e.annoncer_presence(&uid);
    }

    // ── 3. Boucle principale ──
    let (mut sortie, mut entree) = socket.split();
    let mut dernier_signe = Instant::now();
    let mut controle = interval(Duration::from_secs(60));
    controle.set_missed_tick_behavior(MissedTickBehavior::Delay);
    controle.tick().await;
    let mut mauvais = 0u32;

    loop {
        tokio::select! {
            sortant = rx.recv() => {
                match sortant {
                    Some(msg) => {
                        if sortie.send(Message::Text(msg.as_str().into())).await.is_err() { break; }
                    }
                    // Le hub a retiré cette connexion (session révoquée, file pleine…).
                    None => {
                        let _ = sortie.send(Message::Close(Some(CloseFrame { code: 1000, reason: "".into() }))).await;
                        break;
                    }
                }
            }
            recu = entree.next() => {
                let Some(Ok(m)) = recu else { break };
                dernier_signe = Instant::now();
                match m {
                    Message::Text(t) => {
                        match serde_json::from_str::<CommandeWs>(&t) {
                            Ok(CommandeWs::Auth { .. }) => {
                                mauvais += 1;
                            }
                            Ok(cmd) => {
                                let nom = nom_commande(&cmd);
                                if let Err(err) = limite(&e, &format!("ws-cmd:{uid}"), (300, 10)) {
                                    let _ = sortie.send(Message::Text(erreur_evt(nom, &err).into())).await;
                                    mauvais += 1;
                                } else {
                                    match traiter(&e, &uid, &pseudo, conn, cmd) {
                                        Ok(Some(rep)) => {
                                            if sortie.send(Message::Text(rep.into())).await.is_err() { break; }
                                        }
                                        Ok(None) => {}
                                        Err(err) => {
                                            if sortie.send(Message::Text(erreur_evt(nom, &err).into())).await.is_err() { break; }
                                        }
                                    }
                                }
                            }
                            Err(_) => mauvais += 1,
                        }
                    }
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => {}
                    // Pas de binaire dans ce protocole.
                    Message::Binary(_) => mauvais += 1,
                }
                if mauvais > 20 { break; }
            }
            _ = controle.tick() => {
                if dernier_signe.elapsed() > SILENCE_MAX { break; }
                if !session_valide(&e, &auth.jeton_hash) {
                    let _ = sortie.send(Message::Text(serde_json::to_string(&Evenement::Fermeture { raison: "session_expiree".into() }).unwrap_or_default().into())).await;
                    break;
                }
            }
        }
    }
    nettoyer(&e, &uid, conn);
}

fn nettoyer(e: &E, uid: &str, conn: u64) {
    voix::connexion_fermee(e, uid, conn);
    let derniere = e.hub.retirer(uid, conn);
    if derniere {
        e.annoncer_presence(uid);
    }
}

fn session_valide(e: &E, jeton_hash: &str) -> bool {
    e.db
        .avec(|c| {
            let r: Option<i64> = c
                .query_row(
                    "SELECT s.expire_le FROM sessions s JOIN utilisateurs u ON u.id = s.utilisateur_id
                     WHERE s.jeton_hash = ?1 AND u.desactive = 0",
                    [jeton_hash],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(r.is_some_and(|exp| exp > maintenant_ms()))
        })
        .unwrap_or(true) // une panne passagère de la base ne doit pas déconnecter tout le monde
}

async fn authentifier(e: &E, socket: &mut WebSocket) -> Result<Auth, &'static str> {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Text(t))) => {
                let Ok(CommandeWs::Auth { jeton, .. }) = serde_json::from_str::<CommandeWs>(&t) else {
                    return Err("authentification_requise");
                };
                let (j, m) = (e.cfg.session_jours, e.cfg.session_max_jours);
                return match e.db.avec(|c| verifier_session(c, &jeton, j, m)) {
                    Ok(Some(a)) => Ok(a),
                    Ok(None) => Err("non_authentifie"),
                    Err(_) => Err("erreur_interne"),
                };
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            _ => return Err("authentification_requise"),
        }
    }
}

fn nom_commande(c: &CommandeWs) -> &'static str {
    match c {
        CommandeWs::Auth { .. } => "auth",
        CommandeWs::Ping => "ping",
        CommandeWs::Frappe { .. } => "frappe",
        CommandeWs::VoixRejoindre { .. } => "voix_rejoindre",
        CommandeWs::VoixQuitter => "voix_quitter",
        CommandeWs::VoixEtat { .. } => "voix_etat",
        CommandeWs::VoixCouper { .. } => "voix_couper",
        CommandeWs::Signal { .. } => "signal",
        CommandeWs::AppelInviter { .. } => "appel_inviter",
        CommandeWs::AppelRepondre { .. } => "appel_repondre",
        CommandeWs::AppelTerminer { .. } => "appel_terminer",
        CommandeWs::AppelRejoindre { .. } => "appel_rejoindre",
        CommandeWs::AppelsSync => "appels_sync",
    }
}

fn erreur_evt(commande: &str, err: &Erreur) -> String {
    serde_json::to_string(&Evenement::Erreur {
        commande: commande.to_string(),
        code: err.code.to_string(),
        message: err.message.clone(),
    })
    .unwrap_or_default()
}

/// Exécute une commande. Renvoie éventuellement une réponse à envoyer à CETTE connexion seulement.
fn traiter(e: &E, uid: &str, pseudo: &str, conn: u64, cmd: CommandeWs) -> Res<Option<String>> {
    // Les bots écoutent et écrivent, mais ne parlent pas en vocal et n'appellent personne.
    if matches!(
        cmd,
        CommandeWs::VoixRejoindre { .. }
            | CommandeWs::VoixEtat { .. }
            | CommandeWs::Signal { .. }
            | CommandeWs::AppelInviter { .. }
            | CommandeWs::AppelRepondre { .. }
            | CommandeWs::AppelRejoindre { .. }
    ) {
        let bot: bool = e.db.avec(|c| Ok(c.query_row("SELECT est_bot FROM utilisateurs WHERE id = ?1", [uid], |r| r.get::<_, i64>(0))? != 0))?;
        if bot {
            return Err(Erreur::interdit("Un bot ne peut pas faire ça."));
        }
    }
    match cmd {
        CommandeWs::Auth { .. } => Ok(None),
        CommandeWs::Ping => Ok(Some(serde_json::to_string(&Evenement::Pong).unwrap_or_default())),
        CommandeWs::Frappe { salon_id } => {
            let salon = valid::id(&salon_id)?.to_string();
            limite(e, &format!("frappe:{uid}"), e.cfg.limites.frappe)?;
            e.db.avec(|c| {
                let a = permissions::acces_salon(c, &salon, uid)?;
                permissions::exiger_droit_salon(&a, ENVOYER_MESSAGES)
            })?;
            let dest: Vec<String> = e.en_ligne_voyant_salon(&salon)?.into_iter().filter(|u| u != uid).collect();
            e.diffuser(&dest, &Evenement::Frappe { salon_id: salon, utilisateur_id: uid.to_string() });
            Ok(None)
        }
        CommandeWs::VoixRejoindre { salon_id } => {
            voix::rejoindre(e, uid, pseudo, conn, valid::id(&salon_id)?)?;
            Ok(None)
        }
        CommandeWs::VoixQuitter => {
            voix::quitter(e, uid, conn);
            Ok(None)
        }
        CommandeWs::VoixEtat { muet, sourd, camera, ecran, main } => {
            voix::maj_etat(e, uid, conn, voix::EtatDemande { muet, sourd, camera, ecran, main })?;
            Ok(None)
        }
        CommandeWs::VoixCouper { salon_id, utilisateur_id, muet } => {
            voix::couper(e, uid, valid::id(&salon_id)?, valid::id(&utilisateur_id)?, muet)?;
            Ok(None)
        }
        CommandeWs::Signal { a, donnees } => {
            voix::signal(e, uid, conn, valid::id(&a)?, donnees)?;
            Ok(None)
        }
        CommandeWs::AppelInviter { a } => {
            voix::appel_inviter(e, uid, pseudo, conn, valid::id(&a)?)?;
            Ok(None)
        }
        CommandeWs::AppelRepondre { appel_id, accepter } => {
            voix::appel_repondre(e, uid, conn, valid::id(&appel_id)?, accepter)?;
            Ok(None)
        }
        CommandeWs::AppelRejoindre { appel_id } => {
            voix::appel_rejoindre(e, uid, conn, valid::id(&appel_id)?)?;
            Ok(None)
        }
        CommandeWs::AppelsSync => {
            limite(e, &format!("appels-sync:{uid}"), (60, 60))?;
            voix::synchroniser(e, uid, conn);
            Ok(None)
        }
        CommandeWs::AppelTerminer { appel_id } => {
            voix::appel_terminer(e, uid, valid::id(&appel_id)?)?;
            Ok(None)
        }
    }
}
