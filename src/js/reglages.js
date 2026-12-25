// Les préférences de CET appareil : thème, animations, notifications, dernier serveur utilisé…
// Elles sont enregistrées dans « reglages.json » (voir stockage.js). Ton profil (statut, phrase, à propos)
// n'est PAS ici : il vit sur le serveur, pour que tes amis le voient.
// On ne garde jamais de mot de passe, ni ici ni ailleurs dans la page.

import { charger, sauvegarder } from "./stockage.js";
import { themeActuel } from "./themes.js";

export const prefs = {
  theme: "ivoire",
  animations: true,
  serveur: "", // dernière adresse utilisée (pour la préremplir)
  pseudo: "", // dernier pseudo utilisé (pour le préremplir)
  compact: false, // affichage des messages : confortable ou compact
  majDemarrage: true, // chercher une mise à jour à l'ouverture
  notifs: { bureau: true, sons: true, apercu: true, prevenir: "mentions", nuit: false, de: "22:00", a: "08:00" },
  audio: { micro: "", camera: "", sortie: "", bruit: true, microCoupe: false },
  // Les sons : le réglage général est « notifs.sons » ; ici le volume et les catégories.
  sons: { volume: 70, appels: true, vocal: true, messages: true },
  accent: "", // une couleur d'accent choisie (#rrggbb), ou "" pour celle du thème
  tailleMessages: 16, // taille du texte des messages, en pixels (14 à 20)
  heure12: false, // 3:07 PM au lieu de 15:07
  accueillie: [], // les communautés officielles dont on a déjà vu l'animation de bienvenue (« compte|communauté »)
};

const entier = (v, min, max, defaut) => (Number.isFinite(v) ? Math.min(max, Math.max(min, Math.round(v))) : defaut);

const estHeure = (s) => typeof s === "string" && /^([01]\d|2[0-3]):[0-5]\d$/.test(s);
const texte = (v, max) => (typeof v === "string" ? v.trim().slice(0, max) : "");

/** Lit reglages.json et remplit « prefs » (en vérifiant chaque valeur : un fichier abîmé ne casse rien). */
export async function chargerPrefs() {
  const s = (await charger("reglages")) ?? {};
  prefs.theme = typeof s.theme === "string" ? s.theme : "ivoire";
  prefs.animations = typeof s.animations === "boolean" ? s.animations : true;
  prefs.serveur = texte(s.serveur, 200);
  prefs.pseudo = texte(s.pseudo, 32);
  prefs.compact = s.compact === true;
  prefs.majDemarrage = s.majDemarrage !== false;

  const n = s.notifs && typeof s.notifs === "object" ? s.notifs : {};
  prefs.notifs = {
    bureau: n.bureau !== false,
    sons: n.sons !== false,
    apercu: n.apercu !== false,
    prevenir: ["tous", "mentions", "rien"].includes(n.prevenir) ? n.prevenir : "mentions",
    nuit: n.nuit === true,
    de: estHeure(n.de) ? n.de : "22:00",
    a: estHeure(n.a) ? n.a : "08:00",
  };

  const a = s.audio && typeof s.audio === "object" ? s.audio : {};
  prefs.audio = {
    micro: texte(a.micro, 300), camera: texte(a.camera, 300), sortie: texte(a.sortie, 300),
    bruit: a.bruit !== false, microCoupe: a.microCoupe === true,
  };
  const so = s.sons && typeof s.sons === "object" ? s.sons : {};
  prefs.sons = { volume: entier(so.volume, 0, 100, 70), appels: so.appels !== false, vocal: so.vocal !== false, messages: so.messages !== false };
  prefs.accent = /^#[0-9a-f]{6}$/i.test(s.accent) ? s.accent.toLowerCase() : "";
  prefs.tailleMessages = entier(s.tailleMessages, 14, 20, 16);
  prefs.heure12 = s.heure12 === true;
  prefs.accueillie = Array.isArray(s.accueillie) ? s.accueillie.filter((x) => typeof x === "string" && x.length <= 300).slice(-50) : [];
  return prefs;
}

export function enregistrerPrefs() {
  return sauvegarder("reglages", { ...prefs, theme: themeActuel() });
}
