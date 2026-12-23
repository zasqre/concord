//! Lecture et écriture des fichiers de données de Concord (salons, réglages).
//!
//! Ce module ne dépend pas de Tauri : il travaille avec de simples chemins,
//! ce qui permet de le tester avec `cargo test`, sans ouvrir de fenêtre.
//!
//! Règles de sécurité :
//!  - l'interface ne peut demander que les fichiers de la liste `NOMS_AUTORISES`
//!    (jamais un chemin libre : "../../.ssh/id_rsa" est refusé) ;
//!  - on n'écrit que du JSON valide ;
//!  - l'écriture est "atomique" : on écrit dans un fichier temporaire puis on le
//!    renomme, donc une coupure de courant ne peut pas laisser un fichier à moitié écrit.

use std::fs;
use std::path::{Path, PathBuf};

/// Les seuls fichiers que l'interface a le droit de lire et d'écrire.
pub const NOMS_AUTORISES: [&str; 2] = ["salons", "reglages"];

/// Taille maximale d'un fichier (20 Mo) : un garde-fou, pas une limite d'usage.
const TAILLE_MAX: usize = 20 * 1024 * 1024;

/// Transforme un nom ("salons") en chemin (".../salons.json") après vérification.
pub fn chemin_fichier(dossier: &Path, nom: &str) -> Result<PathBuf, String> {
    if !NOMS_AUTORISES.contains(&nom) {
        return Err(format!("nom de fichier non autorisé : « {nom} »"));
    }
    Ok(dossier.join(format!("{nom}.json")))
}

/// Lit un fichier. Renvoie `Ok(None)` s'il n'existe pas encore (premier lancement).
///
/// `ancien` : un fichier d'une ancienne version à reprendre si le nôtre n'existe pas
/// (utilisé pour retrouver les salons de l'appli Rust/egui du cours).
pub fn lire(dossier: &Path, nom: &str, ancien: Option<&Path>) -> Result<Option<String>, String> {
    let chemin = chemin_fichier(dossier, nom)?;

    if chemin.exists() {
        return fs::read_to_string(&chemin)
            .map(Some)
            .map_err(|e| format!("lecture de {nom}.json impossible : {e}"));
    }

    // Pas encore de fichier : on essaie de reprendre l'ancien, mais seulement
    // s'il contient du JSON valide (sinon on repart de zéro, sans bruit).
    if let Some(ancien) = ancien {
        if let Ok(texte) = fs::read_to_string(ancien) {
            if serde_json::from_str::<serde_json::Value>(&texte).is_ok() {
                return Ok(Some(texte));
            }
        }
    }
    Ok(None)
}

/// Écrit un fichier (JSON valide uniquement), de façon atomique.
pub fn ecrire(dossier: &Path, nom: &str, contenu: &str) -> Result<(), String> {
    let chemin = chemin_fichier(dossier, nom)?;

    if contenu.len() > TAILLE_MAX {
        return Err(format!("{nom}.json est trop gros ({} octets)", contenu.len()));
    }
    serde_json::from_str::<serde_json::Value>(contenu)
        .map_err(|e| format!("contenu refusé (JSON invalide) : {e}"))?;

    fs::create_dir_all(dossier).map_err(|e| format!("création du dossier impossible : {e}"))?;

    let temporaire = dossier.join(format!("{nom}.json.tmp"));
    fs::write(&temporaire, contenu).map_err(|e| format!("écriture impossible : {e}"))?;
    fs::rename(&temporaire, &chemin).map_err(|e| {
        let _ = fs::remove_file(&temporaire);
        format!("remplacement du fichier impossible : {e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Crée un dossier de test unique (supprimé à la fin grâce à `Drop`).
    struct DossierTest(PathBuf);

    impl DossierTest {
        fn nouveau() -> Self {
            static COMPTEUR: AtomicUsize = AtomicUsize::new(0);
            let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
            let chemin = std::env::temp_dir().join(format!("concord-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&chemin);
            DossierTest(chemin)
        }
    }
    impl Drop for DossierTest {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn noms_inconnus_refuses() {
        let d = DossierTest::nouveau();
        for mauvais in ["", "autre", "../salons", "salons.json", "/etc/passwd", "salons/../x"] {
            assert!(chemin_fichier(&d.0, mauvais).is_err(), "{mauvais:?} aurait dû être refusé");
            assert!(lire(&d.0, mauvais, None).is_err());
            assert!(ecrire(&d.0, mauvais, "{}").is_err());
        }
    }

    #[test]
    fn fichier_absent_donne_none() {
        let d = DossierTest::nouveau();
        assert_eq!(lire(&d.0, "salons", None).unwrap(), None);
    }

    #[test]
    fn ecrire_puis_lire() {
        let d = DossierTest::nouveau();
        let json = r#"[{"nom":"général","messages":[{"auteur":"Alex","texte":"Salut é 👋","heure":"09:12"}]}]"#;
        ecrire(&d.0, "salons", json).unwrap();
        assert_eq!(lire(&d.0, "salons", None).unwrap().as_deref(), Some(json));
        // Aucun fichier temporaire ne doit rester.
        assert!(!d.0.join("salons.json.tmp").exists());
    }

    #[test]
    fn ecrire_remplace_l_ancien_contenu() {
        let d = DossierTest::nouveau();
        ecrire(&d.0, "reglages", r#"{"theme":"aurore"}"#).unwrap();
        ecrire(&d.0, "reglages", r#"{"theme":"braise"}"#).unwrap();
        assert_eq!(lire(&d.0, "reglages", None).unwrap().as_deref(), Some(r#"{"theme":"braise"}"#));
    }

    #[test]
    fn json_invalide_refuse_et_ancien_fichier_intact() {
        let d = DossierTest::nouveau();
        ecrire(&d.0, "salons", "[]").unwrap();
        assert!(ecrire(&d.0, "salons", "ceci n'est pas du json").is_err());
        assert_eq!(lire(&d.0, "salons", None).unwrap().as_deref(), Some("[]"));
    }

    #[test]
    fn fichier_trop_gros_refuse() {
        let d = DossierTest::nouveau();
        let enorme = format!("\"{}\"", "a".repeat(TAILLE_MAX));
        assert!(ecrire(&d.0, "salons", &enorme).is_err());
    }

    #[test]
    fn reprise_de_l_ancienne_appli_si_pas_de_fichier() {
        let d = DossierTest::nouveau();
        fs::create_dir_all(&d.0).unwrap();
        let ancien = d.0.join("ancien.json");
        fs::write(&ancien, r#"[{"nom":"vieux","messages":[]}]"#).unwrap();

        let lu = lire(&d.0.join("nouveau"), "salons", Some(&ancien)).unwrap();
        assert_eq!(lu.as_deref(), Some(r#"[{"nom":"vieux","messages":[]}]"#));
    }

    #[test]
    fn ancien_fichier_ignore_s_il_n_est_pas_du_json() {
        let d = DossierTest::nouveau();
        fs::create_dir_all(&d.0).unwrap();
        let ancien = d.0.join("ancien.json");
        fs::write(&ancien, "pas du json").unwrap();
        assert_eq!(lire(&d.0.join("nouveau"), "salons", Some(&ancien)).unwrap(), None);
    }

    #[test]
    fn notre_fichier_passe_avant_l_ancien() {
        let d = DossierTest::nouveau();
        let ancien = d.0.join("ancien.json");
        fs::create_dir_all(&d.0).unwrap();
        fs::write(&ancien, r#"[{"nom":"vieux","messages":[]}]"#).unwrap();
        ecrire(&d.0, "salons", r#"[{"nom":"neuf","messages":[]}]"#).unwrap();
        let lu = lire(&d.0, "salons", Some(&ancien)).unwrap();
        assert_eq!(lu.as_deref(), Some(r#"[{"nom":"neuf","messages":[]}]"#));
    }
}
