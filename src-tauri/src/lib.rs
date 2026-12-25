//! Concord — le moteur Rust de l'application.
//!
//! L'interface (HTML/CSS/JS, dossier `../src`) demande au Rust trois choses :
//!
//! - `charger` : lire un fichier de données ;
//! - `sauvegarder` : écrire un fichier de données ;
//! - `dossier_donnees` : dire où sont rangés ces fichiers.
//!
//! Les mises à jour sont gérées par le plugin officiel `tauri-plugin-updater`.

mod stockage;

use concord_coeur::commandes::{Appli, Emetteur, ErreurCommande};
use concord_coeur::stockage::Coffre;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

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

/// L'unique porte entre l'interface et le cœur réseau/chiffrement : `invoke("concord", { commande, args })`.
/// Le jeton de session et les clés restent dans le Rust ; l'interface ne reçoit que des résultats.
#[tauri::command]
async fn concord(appli: State<'_, Arc<Appli>>, commande: String, args: Option<Value>) -> Result<Value, ErreurCommande> {
    appli.executer(&commande, args.unwrap_or(Value::Null)).await
}

/// Où garder la clé qui chiffre les données locales : le trousseau du système sur Mac, iPhone et Windows,
/// un fichier privé ailleurs.
fn creer_coffre(dossier: &std::path::Path) -> Arc<dyn Coffre> {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
    {
        let _ = dossier;
        Arc::new(concord_coeur::stockage::CoffreTrousseau::nouveau("com.concord.messagerie"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
    {
        Arc::new(concord_coeur::stockage::CoffreFichier::nouveau(dossier.join("cles")))
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dossier = dossier_app(app.handle())?.join("reseau");
            let coffre = creer_coffre(&dossier);
            let handle = app.handle().clone();
            let emetteur: Emetteur = Arc::new(move |nom: &str, valeur: Value| {
                let _ = handle.emit(nom, valeur);
            });
            // Fichiers reçus et export des données : toujours dans « Téléchargements », choisi ici et jamais par la page web.
            let mut appli = Appli::nouvelle(dossier, coffre, emetteur);
            // iPhone : pas de dossier « Téléchargements » ; on range les fichiers dans « Documents »,
            // visible dans l'app Fichiers (voir Info.ios.plist).
            if let Ok(d) = app.path().download_dir().or_else(|_| app.path().document_dir()) {
                appli = appli.avec_telechargements(d);
            }
            app.manage(Arc::new(appli));
            Ok(())
        });

    // Le système de mise à jour (et « relancer l'app » après une mise à jour) n'existe que sur ordinateur,
    // pas sur téléphone : sur iPhone, la nouvelle version vient de Xcode ou de TestFlight.
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder
        .invoke_handler(tauri::generate_handler![charger, sauvegarder, dossier_donnees, concord])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Concord");
}
