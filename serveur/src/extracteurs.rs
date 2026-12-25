//! Les « extracteurs » : ce qui lit une requête avant qu'elle n'atteigne un handler.
//! `Auth` refuse toute requête sans session valide : un handler qui le demande ne peut
//! tout simplement pas être appelé par un inconnu.

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request};
use axum::http::{header, request::Parts, StatusCode};
use axum::Json;
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use std::net::{IpAddr, SocketAddr};

use crate::erreur::{Erreur, Res};
use crate::etat::E;
use crate::securite::empreinte_jeton;
use crate::util::maintenant_ms;

// ───────────────────────────── Adresse du client ─────────────────────────────

pub struct Ip(pub IpAddr);

impl FromRequestParts<E> for Ip {
    type Rejection = Erreur;
    async fn from_request_parts(parts: &mut Parts, etat: &E) -> Result<Self, Erreur> {
        let pair = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0)
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
        let xff = parts.headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        Ok(Ip(etat.ip_client(pair, xff)))
    }
}

// ───────────────────────────── Corps JSON ─────────────────────────────

/// Comme `Json`, mais les refus sont des erreurs Concord (JSON propre, sans détail interne).
pub struct Corps<T>(pub T);

impl<T, S> FromRequest<S> for Corps<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = Erreur;
    async fn from_request(req: Request, state: &S) -> Result<Self, Erreur> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Corps(v)),
            Err(rej) => Err(if rej.status() == StatusCode::PAYLOAD_TOO_LARGE {
                Erreur::trop_gros()
            } else {
                Erreur::invalide("Requête mal formée.")
            }),
        }
    }
}

// ───────────────────────────── Session ─────────────────────────────

#[derive(Clone, Debug)]
pub struct Auth {
    pub id: String,
    pub pseudo: String,
    pub jeton_hash: String,
    /// `true` pour un bot : il ne peut agir que dans sa communauté (voir `humain`).
    pub bot: bool,
}

impl Auth {
    /// Refuse les bots : certaines actions (créer une communauté, écrire en privé, rejoindre…) sont réservées aux personnes.
    pub fn humain(&self) -> Res<()> {
        if self.bot {
            Err(Erreur::interdit("Un bot ne peut pas faire ça."))
        } else {
            Ok(())
        }
    }
}

/// Format attendu d'un jeton : 43 caractères base64 « URL-safe ».
pub fn jeton_bien_forme(j: &str) -> bool {
    j.len() == 43 && j.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Vérifie un jeton. Renvoie `None` s'il est inconnu, expiré, ou si le compte est désactivé.
pub fn verifier_session(c: &Connection, jeton: &str, session_jours: i64, session_max_jours: i64) -> Res<Option<Auth>> {
    if !jeton_bien_forme(jeton) {
        return Ok(None);
    }
    let hash = empreinte_jeton(jeton);
    let ligne = c
        .query_row(
            "SELECT s.utilisateur_id, u.pseudo, s.cree_le, s.derniere_activite, s.expire_le, u.desactive, u.est_bot
             FROM sessions s JOIN utilisateurs u ON u.id = s.utilisateur_id
             WHERE s.jeton_hash = ?1",
            [&hash],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((uid, pseudo, cree_le, activite, expire_le, desactive, est_bot)) = ligne else { return Ok(None) };
    let maintenant = maintenant_ms();
    let jour = 24 * 3600 * 1000;
    let bot = est_bot != 0;
    // Le jeton d'un bot ne s'use pas avec le temps (il tourne sur un serveur sans personne devant) :
    // on l'arrête en réinitialisant le bot ou en le supprimant.
    let perime = !bot && (maintenant >= expire_le || maintenant >= cree_le + session_max_jours * jour);
    if desactive != 0 || perime {
        c.execute("DELETE FROM sessions WHERE jeton_hash = ?1", [&hash])?;
        return Ok(None);
    }
    // Session glissante : on repousse l'expiration, au plus une fois par heure.
    if !bot && maintenant - activite > 3600 * 1000 {
        let nouvelle = (maintenant + session_jours * jour).min(cree_le + session_max_jours * jour);
        c.execute(
            "UPDATE sessions SET derniere_activite = ?1, expire_le = ?2 WHERE jeton_hash = ?3",
            rusqlite::params![maintenant, nouvelle, &hash],
        )?;
    }
    Ok(Some(Auth { id: uid, pseudo, jeton_hash: hash, bot }))
}

impl FromRequestParts<E> for Auth {
    type Rejection = Erreur;
    async fn from_request_parts(parts: &mut Parts, etat: &E) -> Result<Self, Erreur> {
        let valeur = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(Erreur::non_authentifie)?;
        let jeton = valeur.strip_prefix("Bearer ").ok_or_else(Erreur::non_authentifie)?;
        let (j, m) = (etat.cfg.session_jours, etat.cfg.session_max_jours);
        etat.db
            .avec(|c| verifier_session(c, jeton, j, m))?
            .ok_or_else(Erreur::non_authentifie)
    }
}
