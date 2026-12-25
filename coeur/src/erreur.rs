//! Les erreurs du cœur client. Les messages sont écrits pour être montrés tels quels à la personne.

use concord_protocole::CorpsErreur;

#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    /// Le serveur est injoignable, ou la connexion a été coupée.
    #[error("Impossible de joindre le serveur : {0}")]
    Reseau(String),
    /// Le serveur a répondu par une erreur.
    #[error("{message}")]
    Serveur { statut: u16, code: String, message: String, reessayer_dans: Option<u64> },
    /// Une valeur donnée à l'application est refusée avant même d'être envoyée.
    #[error("{0}")]
    Invalide(String),
    /// Une opération de chiffrement a échoué (message illisible, clé inconnue…).
    #[error("Chiffrement : {0}")]
    Chiffrement(String),
    /// Les données locales sont illisibles ou le stockage a échoué.
    #[error("Stockage local : {0}")]
    Stockage(String),
    /// Quelque chose cloche côté sécurité : on arrête plutôt que de continuer.
    #[error("Alerte de sécurité : {0}")]
    Securite(String),
    /// Il faut d'abord se connecter.
    #[error("Connexion requise.")]
    NonConnecte,
}

pub type Res<T> = Result<T, Erreur>;

impl Erreur {
    pub fn statut(&self) -> Option<u16> {
        match self {
            Erreur::Serveur { statut, .. } => Some(*statut),
            _ => None,
        }
    }

    /// Construit l'erreur à partir de la réponse du serveur (JSON `{"erreur": {...}}` si possible).
    pub(crate) fn depuis_reponse(statut: u16, corps: &str) -> Erreur {
        match serde_json::from_str::<CorpsErreur>(corps) {
            Ok(c) => Erreur::Serveur {
                statut,
                code: c.erreur.code,
                message: c.erreur.message,
                reessayer_dans: c.erreur.reessayer_dans,
            },
            Err(_) => Erreur::Serveur {
                statut,
                code: "inconnu".into(),
                message: format!("Réponse inattendue du serveur (code {statut})."),
                reessayer_dans: None,
            },
        }
    }
}

impl From<reqwest::Error> for Erreur {
    fn from(e: reqwest::Error) -> Self {
        // Pas de URL dans le message : elle peut contenir des identifiants.
        Erreur::Reseau(e.without_url().to_string())
    }
}

impl From<rusqlite::Error> for Erreur {
    fn from(e: rusqlite::Error) -> Self {
        Erreur::Stockage(e.to_string())
    }
}

impl From<serde_json::Error> for Erreur {
    fn from(e: serde_json::Error) -> Self {
        Erreur::Stockage(format!("données illisibles ({e})"))
    }
}
