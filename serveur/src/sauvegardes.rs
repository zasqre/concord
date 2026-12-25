//! Sauvegardes automatiques : une copie cohérente de la base, datée, et le ménage des plus anciennes.
//!
//! La clé du serveur (`cle-serveur.key`) n'est PAS copiée ici : si elle était rangée à côté de la base,
//! le chiffrement des messages ne servirait plus à rien en cas de vol de la sauvegarde. Garde-la ailleurs.

use crate::db::Db;
use std::path::{Path, PathBuf};

const PREFIXE: &str = "concord-";
const SUFFIXE: &str = ".db";

/// « 2026-12-24_2148 » à partir de millisecondes depuis 1970 (heure UTC).
pub fn date_courte(ms: i64) -> String {
    let secondes = ms.div_euclid(1000);
    let jours = secondes.div_euclid(86_400);
    let reste = secondes.rem_euclid(86_400);
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let jde = z.rem_euclid(146_097);
    let ane = (jde - jde / 1460 + jde / 36_524 - jde / 146_096) / 365;
    let a = ane + ere * 400;
    let jda = jde - (365 * ane + ane / 4 - ane / 100);
    let mp = (5 * jda + 2) / 153;
    let j = jda - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let a = if m <= 2 { a + 1 } else { a };
    format!("{a:04}-{m:02}-{j:02}_{:02}{:02}", reste / 3600, (reste % 3600) / 60)
}

/// Seuls les fichiers qui ont EXACTEMENT ce nom sont vus (et donc effacés) par le ménage : jamais autre chose.
fn est_une_sauvegarde(nom: &str) -> bool {
    let Some(milieu) = nom.strip_prefix(PREFIXE).and_then(|n| n.strip_suffix(SUFFIXE)) else { return false };
    let b = milieu.as_bytes();
    // AAAA-MM-JJ_HHMM, éventuellement suivi de -N si deux sauvegardes tombent dans la même minute
    let (date, suite) = milieu.split_at(milieu.len().min(15));
    if date.len() != 15 || !(suite.is_empty() || (suite.starts_with('-') && suite.len() > 1 && suite[1..].bytes().all(|c| c.is_ascii_digit()))) {
        return false;
    }
    let ok = |i: usize| b[i].is_ascii_digit();
    (0..4).all(ok) && b[4] == b'-' && (5..7).all(ok) && b[7] == b'-' && (8..10).all(ok) && b[10] == b'_' && (11..15).all(ok)
}

/// Clé de tri chronologique : la minute, puis le numéro quand il y en a eu plusieurs dans la même minute
/// (le tri alphabétique ne suffit pas : « -10 » passerait avant « -2 », et « .db » après « -3.db »).
fn ordre(nom: &str) -> (String, u64) {
    let milieu = nom.strip_prefix(PREFIXE).and_then(|n| n.strip_suffix(SUFFIXE)).unwrap_or("");
    let (date, suite) = milieu.split_at(milieu.len().min(15));
    (date.to_string(), suite.strip_prefix('-').and_then(|n| n.parse().ok()).unwrap_or(1))
}

#[derive(Debug)]
pub struct Resultat {
    pub fichier: PathBuf,
    pub effacees: Vec<PathBuf>,
}

/// Écrit `dossier/concord-AAAA-MM-JJ_HHMM.db` puis ne garde que les `garder` plus récentes.
pub fn faire(db: &Db, dossier: &Path, garder: usize, maintenant_ms: i64) -> Result<Resultat, String> {
    if garder == 0 {
        return Err("--garder doit valoir au moins 1".into());
    }
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier de sauvegarde : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dossier, std::fs::Permissions::from_mode(0o700));
    }
    let base = date_courte(maintenant_ms);
    // Déjà une sauvegarde dans cette minute ? Le numéro suivant est toujours PLUS GRAND que ceux qui restent,
    // sinon le ménage pourrait effacer la toute dernière au lieu de la plus ancienne.
    let derniere_numero = std::fs::read_dir(dossier)
        .map_err(|e| format!("lecture du dossier de sauvegarde : {e}"))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().filter(|n| est_une_sauvegarde(n)).map(ordre))
        .filter(|(date, _)| *date == base)
        .map(|(_, n)| n)
        .max();
    let fichier = match derniere_numero {
        None => dossier.join(format!("{PREFIXE}{base}{SUFFIXE}")),
        Some(n) => dossier.join(format!("{PREFIXE}{base}-{}{SUFFIXE}", n + 1)),
    };
    db.sauvegarder(&fichier)?;
    // Ménage : on garde les plus récentes.
    let mut toutes: Vec<PathBuf> = std::fs::read_dir(dossier)
        .map_err(|e| format!("lecture du dossier de sauvegarde : {e}"))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter(|e| e.file_name().to_str().is_some_and(est_une_sauvegarde))
        .map(|e| e.path())
        .collect();
    toutes.sort_by_key(|p| ordre(p.file_name().and_then(|n| n.to_str()).unwrap_or("")));
    let mut effacees = vec![];
    while toutes.len() > garder {
        let vieille = toutes.remove(0);
        std::fs::remove_file(&vieille).map_err(|e| format!("suppression de {} : {e}", vieille.display()))?;
        effacees.push(vieille);
    }
    Ok(Resultat { fichier, effacees })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_dates_sont_justes() {
        assert_eq!(date_courte(0), "1970-01-01_0000");
        assert_eq!(date_courte(951_782_400_000), "2000-02-29_0000");
        assert_eq!(date_courte(1_709_251_199_000), "2024-02-29_2359");
        assert_eq!(date_courte(1_798_148_890_741), "2026-12-24_2148");
    }

    #[test]
    fn seuls_nos_fichiers_sont_reconnus() {
        for ok in ["concord-2026-12-24_2148.db", "concord-2026-12-24_2148-2.db", "concord-2026-12-24_2148-12.db"] {
            assert!(est_une_sauvegarde(ok), "{ok}");
        }
        for ko in [
            "concord.db", "concord-2026-12-24_2148.db-wal", "concord-2026-12-24.db", "concord-2026-12-24_2148-.db",
            "concord-2026-12-24_2148-x.db", "concord-AAAA-12-24_2148.db", "mes-photos.db", "concord-2026-12-24_2148.db.bak",
            "concord-2026-12-24_214.db", "cle-serveur.key", "",
        ] {
            assert!(!est_une_sauvegarde(ko), "{ko}");
        }
    }

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("concord-sauv-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn rotation_garde_les_plus_recentes_et_ne_touche_a_rien_d_autre() {
        let d = dossier("rotation");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a-garder.txt"), "x").unwrap();
        std::fs::write(d.join("concord.db"), "pas une sauvegarde").unwrap();
        let db = Db::ouvrir(None).unwrap();
        let jour = 86_400_000i64;
        let t0 = 1_798_148_890_741i64;
        for i in 0..5 {
            faire(&db, &d, 3, t0 + i * jour).unwrap();
        }
        let mut noms: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        noms.sort();
        assert_eq!(noms, ["a-garder.txt", "concord-2026-12-26_2148.db", "concord-2026-12-27_2148.db", "concord-2026-12-28_2148.db", "concord.db"]);
        // Deux sauvegardes dans la même minute : la seconde ne remplace pas la première.
        let r = faire(&db, &d, 10, t0 + 4 * jour).unwrap();
        assert!(r.fichier.to_string_lossy().ends_with("2026-12-28_2148-2.db"), "{:?}", r.fichier);
        assert!(faire(&db, &d, 0, t0).is_err());
        // Plusieurs sauvegardes dans la même minute : la plus ancienne part la première, même avec « -10 » après « -2 ».
        let d2 = dossier("meme-minute");
        for _ in 0..12 {
            faire(&db, &d2, 3, t0).unwrap();
        }
        let mut restantes: Vec<String> = std::fs::read_dir(&d2).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        restantes.sort();
        assert_eq!(restantes, ["concord-2026-12-24_2148-10.db", "concord-2026-12-24_2148-11.db", "concord-2026-12-24_2148-12.db"]);
        std::fs::remove_dir_all(&d2).ok();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&r.fichier).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::remove_dir_all(&d).ok();
    }
}
