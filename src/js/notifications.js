// Les notifications de bureau : une petite bulle quand un message arrive et que Concord n'est pas devant toi.
// Elles passent par le système (Centre de notifications du Mac, de Windows) grâce au plugin officiel de Tauri.
// Rien n'est envoyé à quelqu'un d'autre : la bulle est fabriquée ici, sur ton appareil, à partir de
// messages que ton appareil a déjà reçus (et déchiffrés, pour les messages privés).

import { etat, abonner, nomAffiche, trouverSalon, communauteDuSalon } from "./donnees.js";
import { prefs } from "./reglages.js";
import { fautIlPrevenir, texteBulle } from "./regles-notif.js";
import { jouer } from "./sons.js";

const plugin = () => window.__TAURI__?.notification ?? null;
const DELAI_REGROUPER_MS = 700;

let permission = null; // true / false / null (pas encore demandé)

const fenetreActive = () => !document.hidden && document.hasFocus();

/** La permission du système. À demander quand la personne active les notifications, ou à la première bulle. */
export async function demanderPermission() {
  if (permission !== null) return permission;
  try {
    const p = plugin();
    if (p) {
      permission = (await p.isPermissionGranted()) || (await p.requestPermission()) === "granted";
    } else if ("Notification" in window) {
      permission = Notification.permission === "granted" || (await Notification.requestPermission()) === "granted";
    } else permission = false;
  } catch { permission = false; }
  return permission;
}

async function montrer(titre, corps) {
  if (!(await demanderPermission())) return;
  try {
    const p = plugin();
    if (p) await p.sendNotification({ title: titre, body: corps });
    else new Notification(titre, { body: corps });
  } catch { /* une bulle ratée n'est pas une raison de gêner la personne */ }
}

// Plusieurs messages d'un coup dans la même conversation → une seule bulle (« 3 nouveaux messages »).
const enAttente = new Map(); // clé → { info, nombre, minuteur }
function programmer(cle, info) {
  const cur = enAttente.get(cle);
  if (cur) { cur.nombre++; cur.info = info; return; }
  const minuteur = setTimeout(() => {
    const { info: i, nombre } = enAttente.get(cle);
    enAttente.delete(cle);
    const { titre, corps } = texteBulle({ ...i, nombre, apercu: prefs.notifs.apercu && !etat.verrouille });
    montrer(titre, corps);
  }, DELAI_REGROUPER_MS);
  enAttente.set(cle, { info, nombre: 1, minuteur });
}

function prevenir(type, mention, cle, info) {
  const ok = fautIlPrevenir({ type, mention, fenetreActive: fenetreActive(), statut: etat.moi?.statut, notifs: prefs.notifs });
  if (!ok) return;
  programmer(cle, { type, mention, ...info });
  if (type !== "appel") jouer("message"); // l'appel a sa propre sonnerie

}

export function viderNotifications() {
  for (const { minuteur } of enAttente.values()) clearTimeout(minuteur);
  enAttente.clear();
}

export function initNotifications() {
  // Un message de salon d'une autre personne (donnees.js le signale, avec « mention » si on me cite).
  abonner("arrivee", ({ message: m, mention }) => {
    const salon = trouverSalon(m.salon_id);
    const comm = communauteDuSalon(m.salon_id);
    const lieu = salon && comm ? `${comm.nom} #${salon.nom}` : salon ? `#${salon.nom}` : "";
    prevenir("message", mention, `salon:${m.salon_id}`, {
      de: nomAffiche(m.auteur_id, m.auteur_pseudo ?? "Quelqu'un"), lieu, texte: m.texte, fichiers: m.fichiers?.length ?? 0,
    });
  });
  // Un message privé (déjà déchiffré par le cœur).
  abonner("arrivee-mp", ({ uid, de, texte }) => prevenir("mp", false, `mp:${uid}`, { de, texte }));
  // Quelqu'un m'appelle.
  abonner("appel-entrant", (d) => prevenir("appel", false, `appel:${d.appel_id}`, { de: d.de_pseudo }));
  abonner("tout", viderNotifications);
}
