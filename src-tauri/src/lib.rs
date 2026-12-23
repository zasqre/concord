//! Concord — le moteur Rust de l'application.
//!
//! L'interface (HTML/CSS/JS, dossier `../src`) demande au Rust trois choses :
//!   - `charger`          : lire un fichier de données ;
//!   - `sauvegarder`      : écrire un fichier de données ;
//!   - `dossier_donnees`  : dire où sont rangés ces fichiers.
//! Les mises à jour sont gérées par le plugin officiel `tauri-plugin-updater`.

mod stockage;

use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// Dossier où Concord range ses fichiers.
/// macOS : ~/Library/Application Support/com.concord.messagerie
fn dossier_app(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// Le fichier de salons de la première version (l'appli Rust/egui du cours) :
/// ~/Library/Application Support/Concord/salons.json
fn ancien_fichier_salons(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .data_dir()
        .ok()
        .map(|d| d.join("Concord").join("salons.json"))
}

#[tauri::command]
fn charger(app: AppHandle, nom: String) -> Result<Option<String>, String> {
    let dossier = dossier_app(&app)?;
    // Seuls les salons peuvent être repris de l'ancienne appli.
    let ancien = if nom == "salons" { ancien_fichier_salons(&app) } else { None };
    stockage::lire(&dossier, &nom, ancien.as_deref())
}

#[tauri::command]
fn sauvegarder(app: AppHandle, nom: String, contenu: String) -> Result<(), String> {
    stockage::ecrire(&dossier_app(&app)?, &nom, &contenu)
}

#[tauri::command]
fn dossier_donnees(app: AppHandle) -> Result<String, String> {
    Ok(dossier_app(&app)?.display().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        // Permet à l'interface de relancer l'app après une mise à jour.
        .plugin(tauri_plugin_process::init());

    // Le système de mise à jour n'existe que sur ordinateur (pas sur téléphone).
    #[cfg(desktop)]
    {
        builder = builder.setup(|app| {
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            Ok(())
        });
    }

    builder
        .invoke_handler(tauri::generate_handler![charger, sauvegarder, dossier_donnees])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Concord");
}
