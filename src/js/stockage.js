// Sauvegarde des données.
//  - Dans l'application Tauri : les fichiers sont écrits par le Rust (dossier de l'app).
//  - Dans un simple navigateur (pour tester) : on utilise localStorage.
// Le reste du code ne voit pas la différence.

const tauri = window.__TAURI__;
export const dansTauri = Boolean(tauri?.core?.invoke);

let file = Promise.resolve(); // les sauvegardes se font l'une après l'autre

export async function charger(nom) {
  try {
    const texte = dansTauri
      ? await tauri.core.invoke("charger", { nom })
      : localStorage.getItem(`concord.${nom}`);
    return texte ? JSON.parse(texte) : null;
  } catch (e) {
    console.warn(`Lecture de "${nom}" impossible :`, e);
    return null;
  }
}

export function sauvegarder(nom, valeur) {
  const contenu = JSON.stringify(valeur);
  file = file.then(async () => {
    try {
      if (dansTauri) await tauri.core.invoke("sauvegarder", { nom, contenu });
      else localStorage.setItem(`concord.${nom}`, contenu);
    } catch (e) {
      console.warn(`Sauvegarde de "${nom}" impossible :`, e);
    }
  });
  return file;
}

export async function dossierDonnees() {
  if (!dansTauri) return "Stockage du navigateur (mode test, hors application)";
  try {
    return await tauri.core.invoke("dossier_donnees");
  } catch {
    return "—";
  }
}
