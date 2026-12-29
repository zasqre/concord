// Ce qui est « à moi seul », sur cet appareil : brouillons, conversations épinglées, messages épinglés (conversations privées).
// Les données sont rangées par local.js (scellées par le cœur). Ce fichier ne dépend ni de l'écran ni du réseau.

import * as D from "./donnees.js";
import { lireLocal, ecrireLocal } from "./local.js";

export const NOMS_LOCAUX = ["ui_brouillons", "ui_programmes_mp", "ui_epingles_conv", "ui_epingles_msg", "ui_ephemeres", "ui_verrou", "ui_prefs", "ui_file_envoi"];
const BROUILLONS_MAX = 60;

/* ---------- Brouillons : un par salon ou par conversation ---------- */
export const brouillonDe = (ctx) => lireLocal("ui_brouillons", {})[ctx] ?? "";
export const aUnBrouillon = (ctx) => brouillonDe(ctx).trim() !== "";

export function enregistrerBrouillon(ctx, texte) {
  const b = { ...lireLocal("ui_brouillons", {}) };
  const avant = ctx in b;
  delete b[ctx]; // on le remet « en dernier » : les plus anciens partent en premier
  if (texte.trim()) b[ctx] = texte;
  const cles = Object.keys(b);
  for (const k of cles.slice(0, Math.max(0, cles.length - BROUILLONS_MAX))) delete b[k];
  ecrireLocal("ui_brouillons", b);
  if (avant !== (ctx in b)) D.notifier("brouillons", ctx);
}

/* ---------- Conversations privées épinglées ---------- */
export const convEpinglee = (uid) => lireLocal("ui_epingles_conv", []).includes(uid);
export function basculerConvEpinglee(uid) {
  const l = lireLocal("ui_epingles_conv", []);
  ecrireLocal("ui_epingles_conv", l.includes(uid) ? l.filter((x) => x !== uid) : [...l, uid].slice(-20));
  D.notifier("epingles");
}
/** Les conversations épinglées d'abord (dans l'ordre où on les a épinglées), les autres ensuite, sans changer leur ordre. */
export function ordreConversations(ids) {
  const pins = lireLocal("ui_epingles_conv", []);
  const haut = pins.filter((u) => ids.includes(u));
  return [...haut, ...ids.filter((u) => !haut.includes(u))];
}

/* ---------- Messages épinglés (pour soi) dans une conversation privée ---------- */
export const epinglesMsg = (uid) => lireLocal("ui_epingles_msg", {})[uid] ?? [];
export const msgEpingle = (uid, id) => epinglesMsg(uid).includes(id);
export function basculerMsgEpingle(uid, id) {
  const tout = { ...lireLocal("ui_epingles_msg", {}) };
  const l = tout[uid] ?? [];
  tout[uid] = l.includes(id) ? l.filter((x) => x !== id) : [...l, id].slice(-50);
  if (tout[uid].length === 0) delete tout[uid];
  ecrireLocal("ui_epingles_msg", tout);
  D.notifier("epingles");
}

/* ---------- Messages éphémères : la durée choisie pour chaque conversation (ce que JE envoie) ---------- */
export const DUREES_EPHEMERES = [
  [0, "Désactivés"],
  [3600, "1 heure"],
  [86400, "1 jour"],
  [604800, "1 semaine"],
];
export const ttlDe = (uid) => lireLocal("ui_ephemeres", {})[uid] ?? 0;
export function definirTtl(uid, secondes) {
  const t = { ...lireLocal("ui_ephemeres", {}) };
  if (secondes > 0) t[uid] = secondes; else delete t[uid];
  ecrireLocal("ui_ephemeres", t);
  D.notifier("ephemeres", uid);
}
export const libelleDuree = (s) => DUREES_EPHEMERES.find(([v]) => v === s)?.[1] ?? "";
/** La durée (en secondes) d'un message éphémère reçu, ramenée à un choix connu (0 si ça n'y ressemble pas). */
export function dureeProche(m) {
  if (!m.expire_le) return 0;
  const s = (m.expire_le - m.cree_le) / 1000;
  return DUREES_EPHEMERES.find(([v]) => v > 0 && Math.abs(s - v) <= v * 0.1)?.[0] ?? 0;
}
