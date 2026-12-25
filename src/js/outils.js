// Petits outils partagés par tous les fichiers.

export const $ = (sel, racine = document) => racine.querySelector(sel);

/**
 * Crée un élément HTML sans jamais interpréter de HTML :
 * le texte des messages est donc toujours affiché tel quel (sécurité).
 *   el("div", { classe: "x", texte: "salut", onClick: ... }, enfant1, enfant2)
 */
export function el(balise, props = {}, ...enfants) {
  const n = document.createElement(balise);
  for (const [cle, val] of Object.entries(props)) {
    if (val === false || val == null) continue;
    if (cle === "classe") n.className = val;
    else if (cle === "texte") n.textContent = val;
    else if (cle === "vars") for (const [k, v] of Object.entries(val)) n.style.setProperty(k, v);
    else if (cle.startsWith("on")) n.addEventListener(cle.slice(2).toLowerCase(), val);
    else n.setAttribute(cle, val === true ? "" : val);
  }
  n.append(...enfants.filter(Boolean));
  return n;
}

/* Les méthodes natives append / prepend / replaceChildren écrivent le mot « null » à l'écran quand on leur
   passe null (par exemple dans `cond ? element : null`). On les rend sûres une fois pour toutes : null,
   undefined et false sont simplement ignorés, comme dans el() ci-dessus. */
for (const proto of [Element.prototype, DocumentFragment.prototype]) {
  for (const nom of ["append", "prepend", "replaceChildren"]) {
    const origine = proto[nom];
    proto[nom] = function (...enfants) { return origine.apply(this, enfants.filter((x) => x != null && x !== false)); };
  }
}

export const attendre = (ms) => new Promise((r) => setTimeout(r, ms));

/* ---------- Animations réduites ? ---------- */
export function animationsReduites() {
  return (
    document.documentElement.classList.contains("sans-anim") ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}
// Durée à utiliser : 0 si l'utilisateur a réduit les animations.
export const duree = (ms) => (animationsReduites() ? 0 : ms);

/* ---------- Couleur par pseudo ---------- */
// Même idée que le chapitre 12 : un calcul à partir du nom, avec un mélange en plus.
export function teinte(nom) {
  let n = 0;
  for (const octet of new TextEncoder().encode(nom)) n = (Math.imul(n, 31) + octet) >>> 0;
  n = Math.imul(n, 2654435761) >>> 0;
  return n % 360;
}

export function varsCouleur(nom) {
  const h = teinte(nom);
  return { "--h": h, "--h2": (h + 48) % 360 };
}

/** Rempli par images.js : met la photo de profil à la place de la lettre quand la personne en a une. */
export const crochetsAvatar = { habiller: null };

/** Le disque coloré avec l'initiale. Avec `uid`, la photo de profil de la personne le remplace si elle en a une. */
export function avatar(nom, taille, uid = null) {
  const vars = varsCouleur(nom);
  if (taille) vars["--t"] = `${taille}px`;
  const initiale = ([...nom.trim()][0] ?? "?").toUpperCase();
  const n = el("div", { classe: "avatar", vars, texte: initiale });
  if (uid) {
    n.dataset.uid = uid;
    n.dataset.initiale = initiale;
    crochetsAvatar.habiller?.(n, uid);
  }
  return n;
}

export function heureActuelle() {
  return new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
}

/* ---------- Logo ---------- */
export function injecterLogos(racine = document) {
  const modele = $("#tpl-logo");
  racine.querySelectorAll("[data-logo]").forEach((n) => {
    n.replaceChildren(modele.content.cloneNode(true));
  });
}

/* ---------- Message éphémère ---------- */
export function toast(texte, ms = 2800) {
  const t = el("div", { classe: "toast", texte });
  $("#toasts").append(t);
  setTimeout(() => {
    t.classList.add("sortie");
    setTimeout(() => t.remove(), 320);
  }, ms);
}

/** Réglages d'affichage partagés (changés par les Réglages). */
export const formats = { heure12: false };

export function heureDe(ts) {
  return new Date(ts).toLocaleTimeString(formats.heure12 ? "en-US" : "fr-FR", { hour: "2-digit", minute: "2-digit", hour12: formats.heure12 });
}

export function dateLongue(ts) {
  return new Date(ts).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });
}

/** « aujourd'hui », « hier » ou « 3 mars » : pour les séparateurs de jours. */
export function jourRelatif(ts) {
  const d = new Date(ts);
  const j = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const ecart = Math.round((j(new Date()) - j(d)) / 86400000);
  if (ecart === 0) return "Aujourd'hui";
  if (ecart === 1) return "Hier";
  return d.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long", ...(ecart > 300 ? { year: "numeric" } : {}) });
}

export const memeJour = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();
