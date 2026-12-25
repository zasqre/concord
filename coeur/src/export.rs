//! Export des données personnelles (droit d'accès et de portabilité, RGPD).
//!
//! Le dossier produit contient :
//! * `serveur.json` : tout ce que le serveur sait de la personne (profil, messages, sessions…) ;
//! * `messages-prives.json` : les messages privés gardés sur CET appareil (le serveur ne peut pas les lire) ;
//! * `fichiers/` : ses pièces jointes ;
//! * `LISEZMOI.txt` : ce que contient chaque fichier.

use crate::client::{maintenant_ms, Client};
use crate::erreur::{Erreur, Res};
use reqwest::Method;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Réponse maximale acceptée pour l'export (200 000 messages tiennent largement dedans).
const EXPORT_MAX: usize = 256 * 1024 * 1024;
const FICHIER_MAX: usize = 64 * 1024 * 1024;
/// On n'exporte pas plus de ce nombre de pièces jointes ni plus de cet espace (le reste est listé, pas téléchargé).
const FICHIERS_NB_MAX: usize = 300;
const FICHIERS_TOTAL_MAX: usize = 500 * 1024 * 1024;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ResumeExport {
    pub dossier: String,
    pub nb_messages: usize,
    pub nb_messages_prives: usize,
    pub nb_fichiers: usize,
    /// Pièces jointes qui n'ont pas pu être téléchargées (supprimées, trop grosses…).
    pub fichiers_manquants: usize,
}

/// « 2026-12-24_2230 » (heure UTC) à partir de millisecondes depuis 1970.
pub fn date_courte(ms: i64) -> String {
    let secondes = ms.div_euclid(1000);
    let jours = secondes.div_euclid(86_400);
    let reste = secondes.rem_euclid(86_400);
    // Jours depuis 1970 → date civile (algorithme de H. Hinnant).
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

/// Un nom de fichier sûr pour le disque de la personne : pas de chemin, pas de caractère de contrôle.
pub fn nom_sur(brut: &str) -> String {
    let dernier = brut.rsplit(['/', '\\']).next().unwrap_or("");
    let n: String = dernier
        .chars()
        .map(|c| if c.is_alphanumeric() || " ._-()[]'+,&@#!".contains(c) { c } else { '_' })
        .collect();
    let n = n.trim().trim_start_matches('.').to_string();
    let n: String = n.chars().take(100).collect();
    if n.is_empty() {
        "fichier".into()
    } else {
        n
    }
}

/// Crée `dossier/nom` sans jamais écraser un fichier existant (« nom (2).ext »…), et l'écrit.
pub fn ecrire_sans_ecraser(dossier: &Path, nom: &str, octets: &[u8]) -> Res<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dossier).map_err(|e| Erreur::Stockage(format!("dossier : {e}")))?;
    let nom = nom_sur(nom);
    let (base, ext) = match nom.rfind('.') {
        Some(i) if i > 0 => (nom[..i].to_string(), nom[i..].to_string()),
        _ => (nom.clone(), String::new()),
    };
    for n in 0..1000 {
        let candidat = if n == 0 { format!("{base}{ext}") } else { format!("{base} ({}){ext}", n + 1) };
        let chemin = dossier.join(&candidat);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&chemin) {
            Ok(mut f) => {
                f.write_all(octets).map_err(|e| Erreur::Stockage(format!("écriture : {e}")))?;
                return Ok(chemin);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Erreur::Stockage(format!("écriture : {e}"))),
        }
    }
    Err(Erreur::Stockage("trop de fichiers du même nom".into()))
}

fn dossier_prive(chemin: &Path) -> Res<()> {
    std::fs::create_dir_all(chemin).map_err(|e| Erreur::Stockage(format!("dossier d'export : {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn ecrire_json(chemin: &Path, v: &Value) -> Res<()> {
    let octets = serde_json::to_vec_pretty(v)?;
    std::fs::write(chemin, octets).map_err(|e| Erreur::Stockage(format!("écriture de {} : {e}", chemin.display())))
}

/// Écrit tout dans un NOUVEAU dossier à l'intérieur de `destination`.
pub async fn exporter(client: &Client, destination: &Path) -> Res<ResumeExport> {
    let maintenant = maintenant_ms();
    let dossier = destination.join(format!("Concord - mes donnees {}", date_courte(maintenant)));
    dossier_prive(&dossier)?;

    // 1. Ce que sait le serveur.
    let serveur = client.api().appeler_max(Method::GET, "/moi/export", None, EXPORT_MAX).await?;
    ecrire_json(&dossier.join("serveur.json"), &serveur)?;
    let nb_messages = serveur["messages"].as_array().map_or(0, Vec::len);

    // 2. Les messages privés gardés sur cet appareil.
    let mut prives = serde_json::Map::new();
    let mut nb_prives = 0;
    for avec in client.conversations()? {
        let msgs = client.conversation_complete(&avec)?;
        nb_prives += msgs.len();
        prives.insert(avec, serde_json::to_value(msgs)?);
    }
    ecrire_json(&dossier.join("messages-prives.json"), &json!({"conversations": prives}))?;

    // 3. Les pièces jointes, tant qu'elles restent raisonnables.
    let mut a_telecharger: Vec<(String, String)> = vec![];
    for m in serveur["messages"].as_array().into_iter().flatten() {
        for f in m["fichiers"].as_array().into_iter().flatten() {
            if let (Some(id), Some(nom)) = (f["id"].as_str(), f["nom"].as_str()) {
                a_telecharger.push((id.to_string(), nom.to_string()));
            }
        }
    }
    for f in serveur["fichiers_envoyes_non_attaches"].as_array().into_iter().flatten() {
        if let (Some(id), Some(nom)) = (f["id"].as_str(), f["nom"].as_str()) {
            a_telecharger.push((id.to_string(), nom.to_string()));
        }
    }
    let (mut nb_fichiers, mut manquants, mut total) = (0usize, 0usize, 0usize);
    let sous = dossier.join("fichiers");
    for (id, nom) in a_telecharger {
        if nb_fichiers >= FICHIERS_NB_MAX || total >= FICHIERS_TOTAL_MAX {
            manquants += 1;
            continue;
        }
        match client.api().telecharger_fichier(&id, FICHIER_MAX).await {
            Ok((_, octets)) => {
                total += octets.len();
                // L'identifiant en tête évite que deux fichiers du même nom s'écrasent.
                ecrire_sans_ecraser(&sous, &format!("{}-{}", &id[..id.len().min(8)], nom), &octets)?;
                nb_fichiers += 1;
            }
            Err(_) => manquants += 1,
        }
    }

    std::fs::write(
        dossier.join("LISEZMOI.txt"),
        format!(
            "Export de tes données Concord ({}, heure UTC)\n\n\
             serveur.json          Tout ce que le serveur garde sur toi : profil, communautés, messages des salons,\n\
             \u{20}                     réactions, sessions, signalements faits, personnes bloquées, journal de modération…\n\
             messages-prives.json  Tes messages privés. Ils sont chiffrés de bout en bout : le serveur ne peut pas les lire,\n\
             \u{20}                     ils n'existent en clair que sur tes appareils. Ce fichier contient ceux de CET appareil.\n\
             fichiers/             Les fichiers que tu as envoyés dans des salons{}.\n\n\
             Ce dossier n'est lisible que par toi. Il contient des données personnelles : range-le comme tel.\n",
            date_courte(maintenant),
            if manquants > 0 { format!(" ({manquants} n'ont pas pu être récupérés : supprimés, ou trop volumineux)") } else { String::new() }
        ),
    )
    .map_err(|e| Erreur::Stockage(format!("écriture : {e}")))?;

    Ok(ResumeExport {
        dossier: dossier.display().to_string(),
        nb_messages,
        nb_messages_prives: nb_prives,
        nb_fichiers,
        fichiers_manquants: manquants,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_dates_sont_justes() {
        assert_eq!(date_courte(0), "1970-01-01_0000");
        assert_eq!(date_courte(951_782_400_000), "2000-02-29_0000"); // année bissextile
        assert_eq!(date_courte(1_798_148_890_741), "2026-12-24_2148");
        assert_eq!(date_courte(1_709_251_199_000), "2024-02-29_2359");
        assert_eq!(date_courte(-1000), "1969-12-31_2359");
    }

    #[test]
    fn les_noms_sont_surs() {
        assert_eq!(nom_sur("../../.ssh/id_rsa"), "id_rsa");
        assert_eq!(nom_sur("C:\\Users\\x\\a.txt"), "a.txt");
        assert_eq!(nom_sur(""), "fichier");
        assert_eq!(nom_sur("..."), "fichier");
        assert_eq!(nom_sur("a\u{202E}b"), "a_b");
        assert_eq!(nom_sur(&"x".repeat(300)).chars().count(), 100);
    }

    #[test]
    fn on_n_ecrase_jamais_un_fichier() {
        let d = std::env::temp_dir().join(format!("concord-export-{}", maintenant_ms()));
        let a = ecrire_sans_ecraser(&d, "photo.png", b"1").unwrap();
        let b = ecrire_sans_ecraser(&d, "photo.png", b"2").unwrap();
        let c = ecrire_sans_ecraser(&d, "../photo.png", b"3").unwrap();
        assert_eq!(a.file_name().unwrap(), "photo.png");
        assert_eq!(b.file_name().unwrap(), "photo (2).png");
        assert_eq!(c.file_name().unwrap(), "photo (3).png");
        assert_eq!(std::fs::read(&a).unwrap(), b"1");
        assert_eq!(std::fs::read(&b).unwrap(), b"2");
        assert!(c.starts_with(&d), "le fichier doit rester dans le dossier");
        std::fs::remove_dir_all(&d).ok();
    }
}
