// Empêche l'ouverture d'une fenêtre de console noire sur Windows en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    concord_lib::run()
}
