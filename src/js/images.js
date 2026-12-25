// Photos de profil, bannières, icônes de communauté.
//
// • Le serveur garde une « version » par image (0 = aucune). On ne télécharge une image que si on ne la
//   connaît pas déjà (clé = genre + identifiant + version) : changer de photo change la version, donc le cache.
// • Avant l'envoi, l'image est redessinée à la bonne taille dans un canevas : cela retire d'un coup toutes
//   les métadonnées (position GPS, appareil photo…) et garde les envois petits.
// • La page ne reçoit jamais de chemin de fichier : le cœur Rust lui donne les octets, elle fabrique une URL locale.

import { el, crochetsAvatar } from "./outils.js";
import { cmd } from "./reseau.js";
import { crochetsDonnees, abonner, etat } from "./donnees.js";

/* ---------- Ce que l'on sait des profils (versions des images, couleur) ---------- */
const profils = new Map(); // uid → { avatar, banniere, couleur }

export function retenirProfil(u) {
  if (!u?.id) return false;
  const avant = profils.get(u.id) ?? { avatar: 0, banniere: 0, couleur: "" };
  const nouveau = { avatar: u.avatar ?? 0, banniere: u.banniere ?? 0, couleur: u.couleur ?? "" };
  profils.set(u.id, nouveau);
  return avant.avatar !== nouveau.avatar || avant.banniere !== nouveau.banniere || avant.couleur !== nouveau.couleur;
}
export const profilDe = (uid) => profils.get(uid) ?? { avatar: 0, banniere: 0, couleur: "" };
export const oublierProfils = () => profils.clear();

/* ---------- Téléchargement, avec un cache ---------- */
const cache = new Map(); // « genre|id|version » → Promise<string | null>
const file = [];
let actifs = 0;
const EN_PARALLELE = 4;

function pomper() {
  while (actifs < EN_PARALLELE && file.length) {
    const tache = file.shift();
    actifs++;
    tache().finally(() => { actifs--; pomper(); });
  }
}

function octets(base64) {
  const bin = atob(base64);
  const t = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) t[i] = bin.charCodeAt(i);
  return t;
}

/** L'adresse locale (blob:) d'une image, ou null si elle n'existe pas ou n'est pas pour nous. */
export function urlImage(genre, id, version) {
  if (!version || !id) return Promise.resolve(null);
  const cle = `${genre}|${id}|${version}`;
  if (cache.has(cle)) return cache.get(cle);
  const p = new Promise((ok) => {
    file.push(async () => {
      try {
        const r = await cmd("image_lire", { genre, id });
        const type = /^image\/(png|jpeg|gif|webp)$/.test(r.genre) ? r.genre : "image/png";
        ok(URL.createObjectURL(new Blob([octets(r.donnees)], { type })));
      } catch {
        ok(null);
        setTimeout(() => cache.delete(cle), 60000); // on réessaiera plus tard
      }
    });
    pomper();
  });
  cache.set(cle, p);
  return p;
}

export function viderImages() {
  for (const p of cache.values()) p.then((u) => u && URL.revokeObjectURL(u));
  cache.clear();
  profils.clear();
}

/* ---------- Avatars ---------- */
function photo(n, url) {
  if (!n.isConnected && !n.parentNode) { /* pas encore posé : on met quand même la photo */ }
  n.textContent = "";
  n.classList.add("avec-photo");
  n.append(el("img", { src: url, alt: "", draggable: "false" }));
}

function habiller(n, uid) {
  const v = profilDe(uid).avatar;
  n.dataset.version = String(v);
  if (!v) return;
  urlImage("avatar", uid, v).then((url) => {
    if (url && n.dataset.version === String(v)) photo(n, url);
  });
}
crochetsAvatar.habiller = habiller;

/** Une personne a changé de photo : on remet à jour tous les avatars déjà dessinés. */
export function rafraichirAvatars(uid) {
  document.querySelectorAll(`.avatar[data-uid="${CSS.escape(uid)}"]`).forEach((n) => {
    n.classList.remove("avec-photo");
    n.textContent = n.dataset.initiale ?? "?";
    habiller(n, uid);
  });
  document.querySelectorAll(`.banniere[data-uid="${CSS.escape(uid)}"]`).forEach((b) => habillerBanniere(b, uid));
}

/* ---------- Bannière ---------- */
const couleurDe = (pseudo) => {
  let n = 0;
  for (const c of new TextEncoder().encode(pseudo)) n = (Math.imul(n, 31) + c) >>> 0;
  return `hsl(${n % 360} 38% 52%)`;
};

function habillerBanniere(b, uid) {
  const p = profilDe(uid);
  b.style.setProperty("--banniere", /^#[0-9a-f]{6}$/i.test(p.couleur) ? p.couleur : couleurDe(b.dataset.pseudo ?? uid));
  b.dataset.version = String(p.banniere);
  b.querySelector("img")?.remove();
  b.classList.remove("avec-photo");
  if (!p.banniere) return;
  urlImage("banniere", uid, p.banniere).then((url) => {
    if (!url || b.dataset.version !== String(p.banniere)) return;
    b.classList.add("avec-photo");
    b.append(el("img", { src: url, alt: "", draggable: "false" }));
  });
}

/** Le bandeau en haut d'une carte de profil : la bannière, ou à défaut la couleur choisie. */
export function banniere(uid, pseudo) {
  const b = el("div", { classe: "banniere", "data-uid": uid, "data-pseudo": pseudo, "aria-hidden": "true" });
  habillerBanniere(b, uid);
  return b;
}

/* ---------- Icône de communauté ---------- */
/** Dessine l'icône d'une communauté dans `n` si elle en a une (sinon on ne touche à rien). */
export function habillerIcone(n, communaute) {
  if (!communaute?.icone) return;
  const v = communaute.icone;
  n.dataset.iconeVersion = String(v);
  urlImage("icone", communaute.id, v).then((url) => {
    if (!url || n.dataset.iconeVersion !== String(v)) return;
    n.classList.add("avec-photo");
    n.replaceChildren(el("img", { src: url, alt: "", draggable: "false" }));
  });
}

/* ---------- Préparer une image avant l'envoi ---------- */
export const LIMITES_IMAGES = { avatar: 1024 * 1024, banniere: 2 * 1024 * 1024, icone: 1024 * 1024 };
export const FORMATS_IMAGES = { avatar: [256, 256], banniere: [1200, 400], icone: [256, 256] };

/** Redessine l'image choisie à la bonne taille (recadrée au centre) et la renvoie en JPEG, sans aucune métadonnée. */
export async function reduireImage(fichier, genre) {
  const [L, H] = FORMATS_IMAGES[genre];
  if (!/^image\/(png|jpe?g|gif|webp|bmp)$/i.test(fichier.type)) throw new Error("Choisis une image PNG, JPEG, GIF ou WebP.");
  if (fichier.size > 25 * 1024 * 1024) throw new Error("Cette image est vraiment trop grosse (25 Mo au maximum).");
  let source;
  try { source = await createImageBitmap(fichier, { imageOrientation: "from-image" }); }
  catch { throw new Error("Cette image n'a pas pu être lue."); }
  const canevas = document.createElement("canvas");
  canevas.width = L; canevas.height = H;
  const c = canevas.getContext("2d");
  c.fillStyle = "#ffffff";
  c.fillRect(0, 0, L, H);
  const echelle = Math.max(L / source.width, H / source.height);
  const w = source.width * echelle, h = source.height * echelle;
  c.imageSmoothingQuality = "high";
  c.drawImage(source, (L - w) / 2, (H - h) / 2, w, h);
  source.close?.();
  for (const qualite of [0.9, 0.8, 0.65, 0.5]) {
    const blob = await new Promise((ok) => canevas.toBlob(ok, "image/jpeg", qualite));
    if (blob && blob.size <= LIMITES_IMAGES[genre]) return { blob, apercu: URL.createObjectURL(blob) };
  }
  throw new Error("Cette image reste trop lourde, même réduite. Essaie-en une autre.");
}

export function enBase64(blob) {
  return new Promise((ok, ko) => {
    const r = new FileReader();
    r.onload = () => ok(String(r.result).split(",")[1] ?? "");
    r.onerror = () => ko(new Error("Lecture impossible."));
    r.readAsDataURL(blob);
  });
}

/** Ouvre le sélecteur de fichier du système et renvoie le fichier choisi (ou null). */
export function choisirImage() {
  return new Promise((ok) => {
    const champ = el("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp", hidden: true });
    champ.addEventListener("change", () => { ok(champ.files?.[0] ?? null); champ.remove(); });
    champ.addEventListener("cancel", () => { ok(null); champ.remove(); });
    document.body.append(champ);
    champ.click();
  });
}

/** Envoie une image au serveur (via le cœur). `id` : la communauté, pour une icône. */
export async function envoyerImage(genre, blob, id = null) {
  const donnees = await enBase64(blob);
  return cmd("image_envoyer", { genre, ...(id ? { id } : {}), donnees });
}
export const retirerImage = (genre, id = null) => cmd("image_retirer", { genre, ...(id ? { id } : {}) });

/* ---------- Branchement ---------- */
export function initImages() {
  crochetsDonnees.profil = (u) => { if (retenirProfil(u)) rafraichirAvatars(u.id); };
  abonner("tout", () => viderImages());
  abonner("moi", () => { if (etat.moi) crochetsDonnees.profil(etat.moi); });
}
