// Émojis personnalisés d'une communauté : on les écrit « :nom: » dans un message, ils s'affichent comme des images.
//
// Le serveur garde les images ; la page les demande au cœur (une seule fois chacune, mises en mémoire) et fabrique une
// adresse locale. Le nom ne peut contenir que des minuscules, des chiffres et « _ » : aucun risque d'injecter autre chose
// que cette image dans la page (on ne fabrique jamais de HTML à partir du texte).

import { el } from "./outils.js";
import { cmd, api } from "./reseau.js";
import { enBase64 } from "./images.js";
import * as D from "./donnees.js";

const catalogue = new Map(); // communauté → Map(nom → { id, nom })
const encours = new Map();   // communauté → Promise
const urls = new Map();      // « communauté|id » → Promise<string | null>
const releves = new Map();   // communauté → dernier chargement (ms) : pour ne pas relire sans arrêt
const RELECTURE_MIN_MS = 5_000;
const attentes = new Map();  // communauté → minuteur d'une relecture différée

export const EMOJI_MAX_OCTETS = 128 * 1024;
export const NOM_EMOJI = /^[a-z0-9_]{2,24}$/;
const MOTIF = /:([a-z0-9_]{2,24}):/g;
const MAX_PAR_MESSAGE = 24;

export const emojisDe = (commId) => catalogue.get(commId) ?? new Map();
export const listeEmojis = (commId) => [...emojisDe(commId).values()].sort((a, b) => a.nom.localeCompare(b.nom));

function retenir(commId, liste) {
  catalogue.set(commId, new Map(liste.map((e) => [e.nom, e])));
  D.notifier("emojis", commId);
}

/** Lit (ou relit) les émojis d'une communauté. Une seule demande à la fois par communauté. */
export function chargerEmojis(commId, { force = false } = {}) {
  if (!commId) return Promise.resolve([]);
  if (!force && catalogue.has(commId)) return Promise.resolve(listeEmojis(commId));
  if (encours.has(commId)) return encours.get(commId);
  releves.set(commId, Date.now());
  const p = api("GET", `/communautes/${commId}/emojis`)
    .then((l) => { retenir(commId, l); return listeEmojis(commId); })
    .catch(() => { if (!catalogue.has(commId)) catalogue.set(commId, new Map()); return []; })
    .finally(() => encours.delete(commId));
  encours.set(commId, p);
  return p;
}

export function oublierEmojis() {
  for (const p of urls.values()) p.then((u) => u && URL.revokeObjectURL(u));
  urls.clear();
  catalogue.clear();
  encours.clear();
  releves.clear();
  for (const t of attentes.values()) clearTimeout(t);
  attentes.clear();
}

/** Aucun événement du serveur ne prévient d'un nouvel émoji : un « :nom: » inconnu fait relire la liste.
 *  Au plus une relecture toutes les 5 s ; si on est trop tôt, une seule relecture est remise à la fin du délai. */
function peutEtreNouveau(commId) {
  if (encours.has(commId) || attentes.has(commId)) return;
  const reste = RELECTURE_MIN_MS - (Date.now() - (releves.get(commId) ?? 0));
  if (reste <= 0) { chargerEmojis(commId, { force: true }); return; }
  attentes.set(commId, setTimeout(() => { attentes.delete(commId); chargerEmojis(commId, { force: true }); }, reste + 50));
}

function octets(base64) {
  const bin = atob(base64);
  const t = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) t[i] = bin.charCodeAt(i);
  return t;
}

export function urlEmoji(commId, e) {
  const cle = `${commId}|${e.id}`;
  if (urls.has(cle)) return urls.get(cle);
  const p = cmd("emoji_lire", { communaute: commId, id: e.id })
    .then((r) => URL.createObjectURL(new Blob([octets(r.donnees)], { type: /^image\/(png|jpeg|gif|webp)$/.test(r.genre) ? r.genre : "image/png" })))
    .catch(() => { setTimeout(() => urls.delete(cle), 60000); return null; });
  urls.set(cle, p);
  return p;
}

/** L'image d'un émoji (se remplit dès que le cœur l'a donnée ; en attendant, le texte « :nom: » reste lisible). */
export function imageEmoji(commId, e) {
  const img = el("img", { classe: "emoji-perso", alt: `:${e.nom}:`, title: `:${e.nom}:`, draggable: "false", width: "22", height: "22" });
  urlEmoji(commId, e).then((u) => { if (u) img.src = u; else img.replaceWith(`:${e.nom}:`); });
  return img;
}

/** Remplace les « :nom: » connus par leur image dans une liste de morceaux (textes et éléments). */
export function avecEmojis(noeuds, commId) {
  if (!commId) return noeuds;
  const connus = emojisDe(commId);
  if (noeuds.some((n) => typeof n === "string" && [...n.matchAll(MOTIF)].some((m) => !connus.has(m[1])))) peutEtreNouveau(commId);
  if (connus.size === 0) return noeuds;
  let restant = MAX_PAR_MESSAGE;
  const sortie = [];
  for (const n of noeuds) {
    if (typeof n !== "string" || restant <= 0) { sortie.push(n); continue; }
    let fin = 0;
    for (const m of n.matchAll(MOTIF)) {
      const e = connus.get(m[1]);
      if (!e || restant <= 0) continue;
      if (m.index > fin) sortie.push(n.slice(fin, m.index));
      sortie.push(imageEmoji(commId, e));
      restant--;
      fin = m.index + m[0].length;
    }
    if (fin < n.length) sortie.push(n.slice(fin));
  }
  return sortie;
}

/** Prépare l'image choisie : 128×128 au plus, sans métadonnées, sous 128 Ko. */
export async function preparerEmoji(fichier) {
  if (!/^image\/(png|jpe?g|gif|webp)$/i.test(fichier.type)) throw new Error("Choisis une image PNG, JPEG, GIF ou WebP.");
  if (fichier.size > 25 * 1024 * 1024) throw new Error("Cette image est vraiment trop grosse.");
  let source;
  try { source = await createImageBitmap(fichier, { imageOrientation: "from-image" }); }
  catch { throw new Error("Cette image n'a pas pu être lue."); }
  const cote = Math.min(128, Math.max(source.width, source.height));
  const echelle = cote / Math.max(source.width, source.height);
  const L = Math.max(1, Math.round(source.width * echelle)), H = Math.max(1, Math.round(source.height * echelle));
  const canevas = document.createElement("canvas");
  canevas.width = L; canevas.height = H;
  const c = canevas.getContext("2d");
  c.imageSmoothingQuality = "high";
  c.drawImage(source, 0, 0, L, H);
  source.close?.();
  for (const [type, q] of [["image/png", undefined], ["image/webp", 0.9], ["image/webp", 0.7]]) {
    const blob = await new Promise((ok) => canevas.toBlob(ok, type, q));
    if (blob && blob.type === type && blob.size <= EMOJI_MAX_OCTETS) return blob;
  }
  throw new Error("Cet émoji reste trop lourd (128 Ko au plus).");
}

export async function envoyerEmoji(commId, nom, blob) {
  const r = await cmd("emoji_envoyer", { communaute: commId, nom, donnees: await enBase64(blob) });
  await chargerEmojis(commId, { force: true });
  return r;
}
