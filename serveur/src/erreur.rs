//! Les erreurs que l'API renvoie. Jamais de détail interne vers l'extérieur.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use concord_protocole::{CorpsErreur, DetailErreur};

#[derive(Debug)]
pub struct Erreur {
    pub statut: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub reessayer_dans: Option<u64>,
}

pub type Res<T> = Result<T, Erreur>;

impl Erreur {
    fn new(statut: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Erreur { statut, code, message: message.into(), reessayer_dans: None }
    }
    pub fn non_authentifie() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "non_authentifie", "Connexion requise.")
    }
    pub fn interdit(m: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "interdit", m)
    }
    /// Volontairement vague : ne dit pas si la chose existe mais qu'on n'y a pas droit.
    pub fn introuvable() -> Self {
        Self::new(StatusCode::NOT_FOUND, "introuvable", "Introuvable.")
    }
    pub fn invalide(m: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalide", m)
    }
    pub fn conflit(m: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflit", m)
    }
    /// Les règles de la communauté ont changé (ou ne sont pas encore acceptées) : on peut lire, pas écrire.
    pub fn regles_non_acceptees() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "regles_non_acceptees",
            "Accepte d'abord les règles de la communauté pour pouvoir participer.",
        )
    }
    pub fn trop_gros() -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "trop_gros", "Requête trop volumineuse.")
    }
    pub fn trop_de_requetes(secondes: u64) -> Self {
        let mut e = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "trop_de_requetes",
            "Trop de tentatives. Réessaie un peu plus tard.",
        );
        e.reessayer_dans = Some(secondes.max(1));
        e
    }
    pub fn interne() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "interne", "Erreur interne du serveur.")
    }
}

impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        let corps = CorpsErreur {
            erreur: DetailErreur {
                code: self.code.to_string(),
                message: self.message,
                reessayer_dans: self.reessayer_dans,
            },
        };
        let mut rep = (self.statut, Json(corps)).into_response();
        if let Some(s) = self.reessayer_dans {
            if let Ok(v) = HeaderValue::from_str(&s.to_string()) {
                rep.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        rep
    }
}

/// Une erreur de base de données n'est jamais montrée telle quelle : on la note
/// dans les journaux du serveur et on répond « erreur interne ».
impl From<rusqlite::Error> for Erreur {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("erreur base de données : {e}");
        Erreur::interne()
    }
}

/// Vrai si l'erreur vient d'une règle d'unicité (ex. pseudo déjà pris).
pub fn est_doublon(e: &rusqlite::Error) -> bool {
    matches!(
        e,
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation
    )
}
