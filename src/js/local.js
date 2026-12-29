// Petites données qui restent sur cet appareil (brouillons, messages programmés des conversations privées, épingles…).
// Elles sont rangées par le cœur Rust, scellées avec la même clé que les messages privés (gardée dans le trousseau
// de l'ordinateur ou de l'iPhone) : rien n'est écrit en clair sur le disque. Chaque compte a les siennes.
//
// On garde tout en mémoire ici et on écrit un peu plus tard (une rafale de frappes = une seule écriture).

import { cmd } from "./reseau.js";

const cache = new Map();      // nom → valeur (objet JSON)
const minuteurs = new Map();  // nom → minuteur d'écriture
const salles = new Set();     // noms modifiés mais pas encore écrits
let chargeePour = null;
let lecture = null;           // la lecture en cours (ou terminée) : plusieurs modules peuvent l'attendre

async function ecrireMaintenant(nom) {
  clearTimeout(minuteurs.get(nom));
  minuteurs.delete(nom);
  if (!salles.delete(nom)) return;
  try { await cmd("ui_ecrire", { nom, valeur: JSON.stringify(cache.get(nom) ?? null) }); } catch (e) { console.warn(`Données locales « ${nom} » non écrites :`, e); }
}

/** Écrit tout ce qui attend (on quitte la page, l'appli passe en arrière-plan, on se déconnecte). */
export function viderMaintenant() {
  return Promise.all([...salles].map(ecrireMaintenant));
}

/** Lit les données de ce compte. À appeler une fois connecté ; sans effet si c'est déjà fait pour ce compte. */
export async function chargerLocal(moiId, noms) {
  if (chargeePour === moiId) { await lecture; return false; } // déjà demandé : on attend simplement la fin de la lecture
  await viderMaintenant();
  cache.clear();
  chargeePour = moiId;
  lecture = Promise.all(noms.map(async (nom) => {
    try {
      const t = await cmd("ui_lire", { nom });
      cache.set(nom, t ? JSON.parse(t) : null);
    } catch { cache.set(nom, null); }
  }));
  await lecture;
  return true;
}

export const lireLocal = (nom, defaut) => cache.get(nom) ?? defaut;

export function ecrireLocal(nom, valeur) {
  cache.set(nom, valeur);
  salles.add(nom);
  clearTimeout(minuteurs.get(nom));
  minuteurs.set(nom, setTimeout(() => ecrireMaintenant(nom), 600));
}

/** Déconnexion ou changement de compte : on écrit ce qui reste, puis on oublie. */
export async function oublierLocal() {
  await viderMaintenant();
  cache.clear();
  chargeePour = null;
  lecture = null;
}

addEventListener("pagehide", () => { viderMaintenant(); });
document.addEventListener("visibilitychange", () => { if (document.visibilityState === "hidden") viderMaintenant(); });
