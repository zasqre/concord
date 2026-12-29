//! Cœur du client Concord : tout ce qui n'est pas de l'affichage.
//! Aucune dépendance à Tauri : on peut donc le tester contre le vrai serveur.

pub mod adresse;
pub mod api;
pub mod client;
pub mod commandes;
pub mod e2e;
pub mod erreur;
pub mod export;
pub mod lien_bot;
pub mod stockage;
pub mod ws;

pub use erreur::{Erreur, Res};
