// Les règles qui décident si une bulle de notification s'affiche, et ce qu'elle dit.
// Aucune dépendance : ce fichier est testé tout seul (tests/notifications.test.mjs).

const enMinutes = (hhmm) => {
  const [h, m] = String(hhmm).split(":").map(Number);
  return h * 60 + m;
};

/** Vrai si `maintenant` tombe dans les heures de nuit (qui peuvent passer minuit : 22:00 → 08:00). */
export function dansLaNuit(notifs, maintenant = new Date()) {
  if (!notifs.nuit) return false;
  const de = enMinutes(notifs.de), a = enMinutes(notifs.a);
  if (Number.isNaN(de) || Number.isNaN(a) || de === a) return false;
  const t = maintenant.getHours() * 60 + maintenant.getMinutes();
  return de < a ? t >= de && t < a : t >= de || t < a;
}

/**
 * Faut-il montrer une bulle ?
 * - type : "message" (salon), "mp" (message privé) ou "appel"
 * - mention : le message me cite avec @pseudo
 * - fenetreActive : Concord est devant, sur un écran qu'on regarde (alors la pastille suffit)
 */
export function fautIlPrevenir({ type, mention = false, fenetreActive, statut, notifs, maintenant = new Date() }) {
  if (!notifs.bureau) return false;
  if (statut === "ne-pas-deranger") return false;
  if (fenetreActive) return false;
  if (dansLaNuit(notifs, maintenant)) return false;
  if (notifs.prevenir === "rien") return false;
  if (type === "message") return notifs.prevenir === "tous" || mention;
  return type === "mp" || type === "appel"; // quelqu'un s'adresse directement à moi
}

const couper = (s, n) => {
  const t = String(s ?? "").replace(/\s+/g, " ").trim();
  return t.length > n ? `${t.slice(0, n - 1).trimEnd()}…` : t;
};

/** Ce que dit la bulle. Sans aperçu, elle ne révèle rien du contenu (écran verrouillé, partage d'écran…). */
export function texteBulle({ type, de, lieu = "", texte = "", fichiers = 0, mention = false, nombre = 1, apercu = true }) {
  if (type === "appel") return { titre: de, corps: "t'appelle…" };
  const titre = type === "mp" || !lieu ? de : `${de} · ${lieu}`;
  if (nombre > 1) return { titre: type === "mp" || !lieu ? de : lieu, corps: `${nombre} nouveaux messages` };
  if (!apercu) return { titre, corps: type === "mp" ? "Nouveau message privé" : mention ? "T'a mentionné" : "Nouveau message" };
  const t = couper(texte, 140);
  return { titre, corps: t || (fichiers > 0 ? (fichiers > 1 ? `${fichiers} fichiers` : "A envoyé un fichier") : "Nouveau message") };
}
