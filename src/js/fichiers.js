// Pièces jointes : choisir des fichiers, les envoyer au serveur (via le cœur Rust), les montrer dans les messages.
// Les photos sont ré-encodées avant l'envoi : cela retire les données cachées (lieu de la prise de vue, appareil, date).
// Rien n'est jamais ouvert ni exécuté automatiquement : une image s'affiche, tout le reste s'enregistre.

import { $, el, toast } from "./outils.js";
import { cmd, phrase } from "./reseau.js";
import * as D from "./donnees.js";
import { iconeEl } from "./icones.js";
import { ouvrirModale } from "./modale.js";
import { lecteurAudio, genreDeNom } from "./vocal.js";

const { etat } = D;
const MAX_PAR_MESSAGE = 4;
const IMAGES = ["image/png", "image/jpeg", "image/gif", "image/webp"];
const A_NETTOYER = ["image/png", "image/jpeg", "image/webp"];
const COTE_MAX = 2560; // une photo de téléphone est réduite à cette taille : plus légère, et sans détails inutiles
const TAILLE_MAX_PAR_DEFAUT = 8 * 1024 * 1024;

let enAttente = []; // { cle, nom, taille, genre, etat: "envoi" | "pret" | "erreur", id, message, blob }
let salonDesPieces = null; // à quel salon (ou quelle conversation privée) appartiennent les pièces en attente
const contexte = () => (etat.vue === "mp" ? `mp:${etat.mp.actuelle ?? ""}` : (etat.salonId ?? ""));
let maxOctets = null;
const ecouteurs = new Set();
const prevenir = () => ecouteurs.forEach((f) => f());
export const surChangement = (f) => ecouteurs.add(f);

export const pretes = () => enAttente.filter((f) => f.etat === "pret");
export const enCours = () => enAttente.some((f) => f.etat === "envoi");
export const aDesFichiers = () => enAttente.length > 0;

export function formatTaille(o) {
  if (o < 1024) return `${o} o`;
  if (o < 1024 * 1024) return `${Math.round(o / 1024)} Ko`;
  return `${(o / 1024 / 1024).toFixed(1).replace(".", ",")} Mo`;
}

async function plafond() {
  if (maxOctets) return maxOctets;
  try { maxOctets = (await cmd("info_serveur", { adresse: etat.adresse })).fichier_max_octets || TAILLE_MAX_PAR_DEFAUT; }
  catch { maxOctets = TAILLE_MAX_PAR_DEFAUT; }
  return maxOctets;
}

/** Écrit la limite d'envoi près du trombone (infobulle et lecteurs d'écran) : on ne découvre plus la limite par une erreur. */
async function afficherLimite() {
  const max = await plafond();
  const texte = `Joindre un fichier ou une photo (${formatTaille(max)} au maximum par fichier ; les photos sont réduites toutes seules)`;
  const b = $("#bouton-joindre");
  b.title = texte;
  b.setAttribute("aria-label", texte);
  if (enAttente.length) prevenir(); // le bandeau des pièces rappelle aussi la limite
}

/* ---------- Nettoyage des photos ---------- */
async function nettoyerImage(fichier) {
  const bitmap = await createImageBitmap(fichier, { imageOrientation: "from-image" });
  try {
    const echelle = Math.min(1, COTE_MAX / Math.max(bitmap.width, bitmap.height));
    const l = Math.max(1, Math.round(bitmap.width * echelle)), h = Math.max(1, Math.round(bitmap.height * echelle));
    const toile = document.createElement("canvas");
    toile.width = l; toile.height = h;
    toile.getContext("2d").drawImage(bitmap, 0, 0, l, h);
    const blob = await new Promise((ok) => toile.toBlob(ok, fichier.type, 0.9));
    if (!blob) throw new Error("image illisible");
    return blob;
  } finally {
    bitmap.close?.();
  }
}

const enBase64 = (blob) => new Promise((ok, ko) => {
  const r = new FileReader();
  r.onload = () => ok(String(r.result).split(",")[1] ?? "");
  r.onerror = () => ko(r.error);
  r.readAsDataURL(blob);
});

/* ---------- Choisir et envoyer ---------- */
export async function ajouter(liste) {
  if (etat.vue === "mp") { await ajouterMp(liste); return; }
  const salon = D.salonActuel();
  if (!salon || etat.vue !== "communaute") return;
  if (salonDesPieces !== salon.id) { enAttente = []; salonDesPieces = salon.id; }
  const max = await plafond();
  for (const f of [...liste]) {
    if (enAttente.length >= MAX_PAR_MESSAGE) { toast(`${MAX_PAR_MESSAGE} fichiers au maximum par message.`); break; }
    // Une photo est réduite avant l'envoi ; tout le reste part tel quel et doit donc tenir dans la limite du serveur.
    const limite = A_NETTOYER.includes(f.type) ? 50 * 1024 * 1024 : max;
    if (f.size > limite) { toast(`« ${f.name} » est trop gros (${formatTaille(limite)} au maximum).`, 4200); continue; }
    const piece = { cle: crypto.randomUUID(), nom: f.name || "fichier", taille: f.size, genre: f.type, etat: "envoi", id: null, message: "" };
    enAttente.push(piece);
    prevenir();
    envoyerPiece(piece, f, salon.id, max);
  }
}

async function envoyerPiece(piece, fichier, salonId, max) {
  try {
    let contenu = fichier;
    if (A_NETTOYER.includes(fichier.type)) contenu = await nettoyerImage(fichier);
    if (contenu.size > max) throw new Error(`Ce fichier est trop gros (${formatTaille(max)} au maximum).`);
    piece.taille = contenu.size;
    const r = await cmd("fichier_envoyer", { salon: salonId, nom: piece.nom, donnees: await enBase64(contenu) });
    if (!enAttente.includes(piece)) return; // retiré entre-temps
    Object.assign(piece, { etat: "pret", id: r.id, nom: r.nom, genre: r.genre, taille: r.taille });
  } catch (e) {
    Object.assign(piece, { etat: "erreur", message: phrase(e) });
  }
  prevenir();
}

/* ---------- Messages privés : les fichiers ne partent qu'au moment d'envoyer (le cœur les chiffre alors) ---------- */
async function ajouterMp(liste) {
  const uid = etat.mp.actuelle;
  if (!uid) return;
  const cle = contexte();
  if (salonDesPieces !== cle) { enAttente = []; salonDesPieces = cle; }
  const max = await plafond();
  for (const f of [...liste]) {
    if (enAttente.length >= MAX_PAR_MESSAGE) { toast(`${MAX_PAR_MESSAGE} fichiers au maximum par message.`); break; }
    const limite = A_NETTOYER.includes(f.type) ? 50 * 1024 * 1024 : max;
    if (f.size > limite) { toast(`« ${f.name} » est trop gros (${formatTaille(limite)} au maximum).`, 4200); continue; }
    const piece = { cle: crypto.randomUUID(), nom: f.name || "fichier", taille: f.size, genre: f.type || genreDeNom(f.name) || "application/octet-stream", etat: "envoi", id: null, message: "", blob: null };
    enAttente.push(piece);
    prevenir();
    preparerPieceMp(piece, f, max);
  }
}

async function preparerPieceMp(piece, fichier, max) {
  try {
    let contenu = fichier;
    if (A_NETTOYER.includes(fichier.type)) contenu = await nettoyerImage(fichier);
    if (contenu.size > max) throw new Error(`Ce fichier est trop gros (${formatTaille(max)} au maximum).`);
    Object.assign(piece, { taille: contenu.size, blob: contenu, etat: "pret" });
  } catch (e) {
    Object.assign(piece, { etat: "erreur", message: phrase(e) });
  }
  prevenir();
}

/** Les fichiers prêts à partir dans la conversation privée ouverte. */
export const piecesMp = () => (etat.vue === "mp" && salonDesPieces === contexte() ? enAttente.filter((p) => p.etat === "pret" && p.blob) : []);

/** Envoie un fichier (ou un message vocal) dans une conversation privée. Renvoie la réponse du cœur (le message et ses avertissements). */
export async function envoyerFichierMp(uid, texte, { nom, genre, blob, duree_ms = null, ttl = 0 }) {
  return cmd("mp_envoyer_fichier", { a: uid, texte, nom, genre, donnees: await enBase64(blob), duree_ms, ...(ttl > 0 ? { ttl } : {}) });
}

/** Envoie un message vocal dans le salon ouvert (le fichier part d'abord, puis le message qui le porte). */
export async function envoyerVocalSalon({ nom, blob }) {
  const salon = D.salonActuel();
  if (!salon) throw new Error("Choisis d'abord un salon.");
  const r = await cmd("fichier_envoyer", { salon: salon.id, nom, donnees: await enBase64(blob) });
  return { salonId: salon.id, id: r.id };
}

export function retirer(cle) {
  enAttente = enAttente.filter((f) => f.cle !== cle);
  prevenir();
}

export function vider() {
  enAttente = [];
  prevenir();
}

function dessinerBandeau() {
  const zone = $("#pieces-jointes");
  zone.hidden = enAttente.length === 0;
  zone.replaceChildren(...enAttente.map((p) => el("div", { classe: `piece ${p.etat}`, "data-nom": p.nom },
    iconeEl("fichier"),
    el("span", { classe: "piece-nom", texte: p.nom, title: p.nom }),
    el("span", { classe: "piece-etat doux", texte: p.etat === "envoi" ? "Envoi…" : p.etat === "erreur" ? p.message : formatTaille(p.taille) }),
    el("button", { type: "button", classe: "bouton-rond petit", "aria-label": `Retirer ${p.nom}`, title: "Retirer", onClick: () => retirer(p.cle) }, iconeEl("croix"))),
    maxOctets ? el("p", { classe: "piece-limite doux petit-texte", texte: `${formatTaille(maxOctets)} au maximum par fichier, ${MAX_PAR_MESSAGE} fichiers par message. Les photos sont réduites avant l'envoi.` }) : null));
}

/* ---------- Montrer les pièces d'un message ---------- */
const cacheImages = new Map(); // id → Promise<url>  (les images sont rechargées à chaque affichage : on les garde un moment)
const MAX_CACHE = 60;

function urlImage(id) {
  if (!cacheImages.has(id)) {
    const p = cmd("fichier_telecharger", { id }).then((r) => {
      const octets = Uint8Array.from(atob(r.donnees), (c) => c.charCodeAt(0));
      return URL.createObjectURL(new Blob([octets], { type: r.genre }));
    });
    p.catch(() => cacheImages.delete(id));
    cacheImages.set(id, p);
    while (cacheImages.size > MAX_CACHE) {
      const [ancien] = cacheImages.keys();
      cacheImages.get(ancien).then((u) => URL.revokeObjectURL(u)).catch(() => {});
      cacheImages.delete(ancien);
    }
  }
  return cacheImages.get(id);
}

export function viderCache() {
  for (const p of cacheImages.values()) p.then((u) => URL.revokeObjectURL(u)).catch(() => {});
  cacheImages.clear();
  for (const p of cacheSons.values()) p.then((u) => URL.revokeObjectURL(u)).catch(() => {});
  cacheSons.clear();
  maxOctets = null; // le prochain serveur peut avoir une autre limite
}

function ouvrirImage(f, url) {
  ouvrirModale({
    titre: f.nom, large: true, classe: "visionneuse",
    contenu(corps) { corps.append(el("img", { src: url, alt: f.nom, classe: "visionneuse-image" })); },
  });
}

async function enregistrer(f, bouton) {
  bouton.disabled = true;
  try {
    const r = await cmd("fichier_enregistrer", { id: f.id, nom: f.nom });
    toast(`Enregistré dans Téléchargements : ${r.chemin.split(/[\\/]/).pop()}`, 4200);
  } catch (e) {
    toast(phrase(e), 4200);
  } finally {
    bouton.disabled = false;
  }
}

const estAudio = (f) => String(f.genre).startsWith("audio/") || (f.genre === "application/octet-stream" && genreDeNom(f.nom) !== null);

function lireBase64(r, type) {
  const octets = Uint8Array.from(atob(r.donnees), (c) => c.charCodeAt(0));
  return URL.createObjectURL(new Blob([octets], { type }));
}

const cacheSons = new Map(); // id → Promise<url>
function urlSon(id, chargeur) {
  if (!cacheSons.has(id)) {
    const p = chargeur();
    p.catch(() => cacheSons.delete(id));
    cacheSons.set(id, p);
  }
  return cacheSons.get(id);
}

function cadreImage(f, chargerUrl) {
  const img = el("img", { classe: "piece-image", alt: f.nom, loading: "lazy" });
  const cadre = el("button", { type: "button", classe: "piece-image-cadre chargement", "aria-label": `Agrandir l'image ${f.nom}` }, img);
  chargerUrl().then((url) => {
    img.addEventListener("load", () => {
      cadre.classList.remove("chargement");
      const z = $("#messages");
      if (z && z.scrollHeight - z.scrollTop - z.clientHeight < 500) z.scrollTop = z.scrollHeight;
    }, { once: true });
    img.src = url;
    cadre.addEventListener("click", () => ouvrirImage(f, url));
  }).catch(() => { cadre.classList.replace("chargement", "erreur"); cadre.replaceChildren(el("span", { classe: "doux", texte: "Image indisponible" })); });
  return cadre;
}

/** Les pièces jointes d'un message de salon (images affichées, sons à écouter, autres fichiers à enregistrer). */
export function elementPieces(m) {
  const liste = m.fichiers ?? [];
  if (liste.length === 0) return null;
  return el("div", { classe: "pieces-message" }, ...liste.map((f) => {
    if (IMAGES.includes(f.genre)) return cadreImage(f, () => urlImage(f.id));
    if (estAudio(f)) {
      const vocal = /^Message vocal /.test(f.nom);
      return lecteurAudio({
        titre: f.nom, vocal, precharger: vocal && f.taille < 3 * 1024 * 1024,
        charger: () => urlSon(`s:${f.id}`, () => cmd("fichier_telecharger", { id: f.id }).then((r) => lireBase64(r, genreDeNom(f.nom) ?? "audio/mp4"))),
      });
    }
    const bouton = el("button", { type: "button", classe: "bouton secondaire petit", texte: "Enregistrer" });
    bouton.addEventListener("click", () => enregistrer(f, bouton));
    return el("div", { classe: "piece-fichier" }, iconeEl("fichier"),
      el("span", { classe: "piece-nom", texte: f.nom, title: f.nom }), el("span", { classe: "doux", texte: formatTaille(f.taille) }), bouton);
  }));
}

/** Le fichier joint à un message privé : image, message vocal, son ou fichier à enregistrer. Le cœur le déchiffre. */
export function elementPieceMp(m) {
  const f = m.piece;
  if (!f) return null;
  const uid = m.conversation;
  const lire = () => cmd("mp_piece", { avec: uid, message: m.id });
  let contenu;
  if (IMAGES.includes(f.genre)) {
    contenu = cadreImage(f, () => urlSon(`i:${uid}:${m.id}`, () => lire().then((r) => lireBase64(r, r.genre))));
  } else if (String(f.genre).startsWith("audio/")) {
    const vocal = f.duree_ms != null;
    contenu = lecteurAudio({
      titre: f.nom, duree_ms: f.duree_ms ?? undefined, vocal, precharger: vocal && f.taille < 3 * 1024 * 1024,
      charger: () => urlSon(`a:${uid}:${m.id}`, () => lire().then((r) => lireBase64(r, f.genre))),
    });
  } else {
    const bouton = el("button", { type: "button", classe: "bouton secondaire petit", texte: "Enregistrer" });
    bouton.addEventListener("click", async () => {
      bouton.disabled = true;
      try {
        const r = await cmd("mp_piece_enregistrer", { avec: uid, message: m.id });
        toast(`Enregistré dans Téléchargements : ${r.chemin.split(/[\\/]/).pop()}`, 4200);
      } catch (e) { toast(phrase(e), 4200); } finally { bouton.disabled = false; }
    });
    contenu = el("div", { classe: "piece-fichier" }, iconeEl("fichier"),
      el("span", { classe: "piece-nom", texte: f.nom, title: f.nom }), el("span", { classe: "doux", texte: formatTaille(f.taille) }), bouton);
  }
  return el("div", { classe: "pieces-message" }, contenu);
}

/* ---------- Branchement ---------- */
export function initFichiers() {
  const entree = $("#fichier-a-joindre");
  $("#bouton-joindre").addEventListener("click", () => entree.click());
  entree.addEventListener("change", () => { ajouter([...entree.files]); entree.value = ""; }); // on copie la liste : vider le champ la vide aussi
  surChangement(dessinerBandeau);
  // Glisser-déposer sur la zone de messages ou la saisie.
  for (const zone of [$("#messages"), $("#form-message")]) {
    zone.addEventListener("dragover", (e) => { if (e.dataTransfer?.types?.includes("Files")) e.preventDefault(); });
    zone.addEventListener("drop", (e) => {
      if (!e.dataTransfer?.files?.length) return;
      e.preventDefault();
      ajouter([...e.dataTransfer.files]);
    });
  }
  // Coller une image depuis le presse-papiers.
  $("#texte-message").addEventListener("paste", (e) => {
    const fichiers = [...(e.clipboardData?.files ?? [])];
    if (fichiers.length) { e.preventDefault(); ajouter(fichiers); }
  });
  // Changer de salon abandonne les fichiers pas encore envoyés (ils sont effacés du serveur au bout d'une heure).
  D.abonner("salon", () => {
    afficherLimite();
    if (salonDesPieces !== contexte()) { enAttente = []; salonDesPieces = contexte(); prevenir(); }
  });
}
