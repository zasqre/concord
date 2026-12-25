// Empêche l'ouverture d'une fenêtre de console noire sur Windows en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(all(debug_assertions, target_os = "macos"))]
embed_plist::embed_info_plist!("../Info.plist");

fn main() {
    concord_lib::run()
}
