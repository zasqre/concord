//! Serveur Concord : comptes, communautés, salons, rôles, messages, messages privés
//! chiffrés de bout en bout, appels.

pub mod auth;
pub mod bots;
pub mod bots_import;
pub mod bots_integres;
pub mod communautes;
pub mod config;
pub mod db;
pub mod emojis;
pub mod erreur;
pub mod etat;
pub mod evenements;
pub mod extracteurs;
pub mod fichiers;
pub mod images;
pub mod lecteurs;
pub mod limiteur;
pub mod messages;
pub mod mp;
pub mod mp_fichiers;
pub mod officielle;
pub mod permissions;
pub mod programmes;
pub mod regles_roles;
pub mod rgpd;
pub mod sauvegardes;
pub mod secours;
pub mod securite;
pub mod signalements;
pub mod social;
pub mod sondages;
pub mod stats;
pub mod taches;
pub mod util;
pub mod valid;
pub mod voix;
pub mod ws;

use axum::extract::DefaultBodyLimit;
use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use std::time::Duration;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;

use crate::erreur::Erreur;
use crate::etat::E;

/// Taille maximale d'un corps de requête ordinaire.
pub const CORPS_MAX: usize = 64 * 1024;
/// Les messages privés chiffrés peuvent contenir plusieurs copies (une par appareil).
pub const CORPS_MP_MAX: usize = 512 * 1024;

async fn introuvable() -> impl IntoResponse {
    Erreur::introuvable()
}

/// Toutes les routes de l'API (version 1).
pub fn build_router(e: E) -> Router {
    let api = Router::new()
        // ── Compte ──
        .route("/info", get(auth::info))
        .route("/inscription", post(auth::inscription))
        .route("/connexion", post(auth::connexion))
        .route("/deconnexion", post(auth::deconnexion))
        .route("/deconnexion-partout", post(auth::deconnexion_tout))
        .route("/mot-de-passe", put(auth::changer_mot_de_passe))
        .route("/moi", get(auth::moi).patch(auth::modifier_profil))
        .route("/moi/suppression", post(auth::supprimer_compte))
        .route("/moi/export", get(rgpd::exporter))
        .route("/moi/politique", post(rgpd::accepter_politique))
        .route("/moi/code-secours", post(secours::regenerer))
        .route("/confidentialite", get(rgpd::politique))
        .route("/compte/recuperation", post(secours::recuperer))
        .route("/utilisateurs/{id}", get(auth::utilisateur))
        // ── Photos, bannières, icônes ──
        .route(
            "/moi/avatar",
            put(images::avatar_envoyer).delete(images::avatar_retirer).layer(DefaultBodyLimit::max(concord_protocole::limites::AVATAR_MAX_OCTETS + 4096)),
        )
        .route(
            "/moi/banniere",
            put(images::banniere_envoyer).delete(images::banniere_retirer).layer(DefaultBodyLimit::max(concord_protocole::limites::BANNIERE_MAX_OCTETS + 4096)),
        )
        .route("/utilisateurs/{id}/avatar", get(images::avatar_lire))
        .route("/utilisateurs/{id}/banniere", get(images::banniere_lire))
        .route(
            "/communautes/{id}/icone",
            put(images::icone_envoyer).delete(images::icone_retirer).get(images::icone_lire).layer(DefaultBodyLimit::max(concord_protocole::limites::AVATAR_MAX_OCTETS + 4096)),
        )
        // ── Personnes et contacts ──
        .route("/personnes", get(social::personnes))
        .route("/contacts", get(social::contacts))
        .route("/contacts/{uid}", put(social::demander_contact).delete(social::retirer_contact))
        // ── Invitations à une personne ──
        .route("/communautes/{comm}/inviter", post(social::inviter))
        .route("/communautes/{comm}/invitations-envoyees", get(social::invitations_envoyees))
        .route("/communautes/{comm}/invitations-envoyees/{id}", delete(social::annuler_invitation_envoyee))
        .route("/invitations-recues", get(social::invitations_recues))
        .route("/invitations-recues/{id}", delete(social::refuser_invitation_recue))
        .route("/invitations-recues/{id}/acceptation", post(social::accepter_invitation_recue))
        // ── Bots ──
        .route("/communautes/{comm}/bots", get(bots::lister).post(bots::creer))
        .route("/communautes/{comm}/bots/{bid}", delete(bots::supprimer))
        .route("/communautes/{comm}/bots/{bid}/jeton", post(bots::reinitialiser))
        .route("/communautes/{comm}/bots/analyse", post(bots_import::analyse))
        .route("/communautes/{comm}/bots/imports", get(bots_import::lister).post(bots_import::demander))
        .route("/communautes/{comm}/bots/imports/{iid}/approbation", post(bots_import::approuver))
        .route("/communautes/{comm}/bots/imports/{iid}/refus", post(bots_import::refuser))
        .route("/communautes/{comm}/bots/integres", post(bots_integres::creer))
        .route("/communautes/{comm}/bots/{bid}/suspension", post(bots_import::suspendre).delete(bots_import::reactiver))
        .route("/bots/verifies", get(bots_import::verifies))
        .route("/bots/verifies/{emp}", put(bots_import::verifier).delete(bots_import::ne_plus_verifier))
        .route("/bots/bloques", get(bots_import::bloques))
        .route("/bots/bloques/{emp}", put(bots_import::bloquer).delete(bots_import::debloquer))
        // ── Sondages, messages programmés ──
        .route("/salons/{salon}/sondages", post(sondages::creer))
        .route("/sondages/{id}/vote", put(sondages::voter))
        .route("/sondages/{id}/cloture", post(sondages::clore))
        .route("/salons/{salon}/programmes", post(programmes::programmer))
        .route("/moi/programmes", get(programmes::lister))
        .route("/programmes/{id}", delete(programmes::annuler))
        // ── Événements, rôles automatiques, accueil, tableau de bord, émojis ──
        .route("/communautes/{comm}/evenements", get(evenements::lister).post(evenements::creer))
        .route("/evenements/{id}/reponse", put(evenements::repondre))
        .route("/evenements/{id}", delete(evenements::supprimer))
        .route("/communautes/{comm}/regles-roles", get(regles_roles::lister).post(regles_roles::creer))
        .route("/communautes/{comm}/regles-roles/application", post(regles_roles::appliquer_maintenant))
        .route("/communautes/{comm}/regles-roles/{id}", delete(regles_roles::supprimer))
        .route("/communautes/{comm}/accueil", get(regles_roles::lire).put(regles_roles::definir))
        .route("/communautes/{comm}/accueil/reponse", post(regles_roles::repondre))
        .route("/communautes/{comm}/stats", get(stats::stats))
        .route("/communautes/{comm}/emojis", get(emojis::lister))
        .route(
            "/communautes/{comm}/emojis/{x}",
            put(emojis::ajouter).layer(DefaultBodyLimit::max(concord_protocole::EMOJI_PERSO_MAX_OCTETS + 4096)).get(emojis::lire).delete(emojis::supprimer),
        )
        .route("/invitations-serveur", post(auth::creer_invitation_serveur))
        // ── Communautés ──
        .route("/communautes", post(communautes::creer).get(communautes::lister))
        .route("/communautes/{id}", get(communautes::detail).patch(communautes::modifier))
        .route("/communautes/{id}/suppression", post(communautes::supprimer))
        .route("/communautes/{id}/regles/acceptation", post(communautes::accepter_regles))
        .route("/communautes/{id}/signalements", get(signalements::lister))
        .route("/signalements/{id}/traitement", post(signalements::traiter))
        .route("/communautes/{id}/transfert", post(communautes::transferer))
        .route("/communautes/{id}/quitter", post(communautes::quitter))
        .route("/communautes/{id}/membres", get(communautes::membres))
        .route("/communautes/{comm}/membres/{uid}", patch(communautes::modifier_membre))
        .route("/communautes/{comm}/membres/{uid}/exclusion", post(communautes::exclure))
        .route(
            "/communautes/{comm}/membres/{uid}/sourdine",
            put(communautes::sourdine).delete(communautes::fin_sourdine),
        )
        .route(
            "/communautes/{comm}/membres/{uid}/roles/{rid}",
            put(communautes::donner_role).delete(communautes::retirer_role),
        )
        .route("/communautes/{comm}/salons", post(communautes::creer_salon))
        .route("/communautes/{comm}/roles", post(communautes::creer_role))
        .route(
            "/communautes/{comm}/roles/{rid}",
            patch(communautes::modifier_role).delete(communautes::supprimer_role),
        )
        .route("/communautes/{comm}/bannis", get(communautes::bannis))
        .route(
            "/communautes/{comm}/bannis/{uid}",
            put(communautes::bannir).delete(communautes::debannir),
        )
        .route(
            "/communautes/{comm}/invitations",
            post(communautes::creer_invitation).get(communautes::lister_invitations),
        )
        .route("/communautes/{comm}/journal", get(communautes::journal))
        .route("/communautes/{comm}/recherche", get(messages::recherche))
        .route("/invitations/{code}", get(communautes::apercu_invitation).delete(communautes::supprimer_invitation))
        .route("/invitations/{code}/rejoindre", post(communautes::rejoindre))
        // ── Salons ──
        .route("/salons/{id}", patch(communautes::modifier_salon).delete(communautes::supprimer_salon))
        .route("/salons/{id}/droits", get(communautes::droits_salon))
        .route(
            "/salons/{id}/droits/{cible}/{cible_id}",
            put(communautes::definir_droits_salon).delete(communautes::retirer_droits_salon),
        )
        // ── Messages ──
        .route("/salons/{salon}/messages", get(messages::historique).post(messages::envoyer))
        .route("/messages/{id}", patch(messages::modifier).delete(messages::supprimer))
        .route("/messages/{id}/fil", get(messages::fil))
        .route("/messages/{id}/signalement", post(signalements::signaler))
        .route("/fichiers/{id}", get(fichiers::telecharger))
        .route(
            "/messages/{id}/reactions/{emoji}",
            put(messages::reagir).delete(messages::retirer_reaction),
        )
        // ── Messages privés chiffrés ──
        .route("/mp/appareil", put(mp::enregistrer_appareil))
        .route("/mp/appareils/{appareil_id}", delete(mp::supprimer_appareil))
        .route("/utilisateurs/{id}/appareils", get(mp::appareils_de))
        .route("/mp/cles/reclamer", post(mp::reclamer_cle))
        .route("/mp/envoyer", post(mp::envoyer).layer(DefaultBodyLimit::max(CORPS_MP_MAX)))
        .route("/mp/boite", get(mp::boite))
        .route("/mp/accuser", post(mp::accuser))
        .route("/bloques", get(mp::bloques))
        .route("/bloques/{uid}", put(mp::bloquer).delete(mp::debloquer))
        // ── Appels : serveurs STUN / TURN ──
        .route("/appel/ice", get(voix::serveurs_ice))
        .route("/appels", get(voix::lister_appels))
        .route("/mp/fichiers/{id}", get(mp_fichiers::telecharger).delete(mp_fichiers::supprimer))
        // ── Temps réel ──
        .route("/ws", get(ws::ws_handler))
        .fallback(introuvable);

    // L'envoi d'un fichier est plus gros et plus long qu'une requête ordinaire : il a sa propre limite de
    // taille et son propre délai, mais passe par les mêmes en-têtes de sécurité et la même authentification.
    let lourd = Router::new()
        .route(
            "/api/v1/salons/{salon}/fichiers",
            post(fichiers::envoyer).layer(DefaultBodyLimit::max(e.cfg.fichier_max_octets as usize + 4096)),
        )
        .route(
            "/api/v1/mp/fichiers",
            post(mp_fichiers::envoyer).layer(DefaultBodyLimit::max(e.cfg.fichier_max_octets as usize + 4096)),
        )
        .layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(180)));

    Router::new()
        .nest("/api/v1", api)
        .fallback(introuvable)
        .layer(DefaultBodyLimit::max(CORPS_MAX))
        .layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(15)))
        .merge(lourd)
        // En-têtes de sécurité : ce serveur ne renvoie que du JSON (ou des fichiers servis sans exécution), jamais de page.
        .layer(SetResponseHeaderLayer::overriding(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        ))
        .layer(SetResponseHeaderLayer::overriding(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer")))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .with_state(e)
}
