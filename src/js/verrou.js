// Verrou de l'appli par code (4 à 8 chiffres).
//
// CE QUE ÇA PROTÈGE : quelqu'un qui prend ton appareil pendant que Concord est ouvert (ou qui regarde l'écran
// de l'iPhone quand tu changes d'appli) ne voit rien tant qu'il n'a pas le code.
// CE QUE ÇA NE FAIT PAS : ce n'est pas du chiffrement. Les messages sont déjà chiffrés sur le disque ; la clé reste dans
// le trousseau de l'appareil, protégé par le code de ton appareil. Quelqu'un qui a accès à tes fichiers ET à ta session
// d'ordinateur peut contourner ce verrou. Il est dit tel quel dans les réglages.
//
// Le code n'est jamais gardé : seulement son empreinte (PBKDF2-SHA256, sel aléatoire), dans les données locales scellées
// (`ui_verrou`). Un drapeau sans secret dans le stockage du navigateur permet de cacher l'appli dès l'ouverture,
// avant même d'être reconnecté.

import { $, el, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import { ouvrirModale } from "./modale.js";
import { chargerLocal, lireLocal, ecrireLocal, viderMaintenant } from "./local.js";
import { NOMS_LOCAUX } from "./perso.js";
import { crochets } from "./chat.js";

const { etat } = D;
const DRAPEAU = "concord-verrou";
const ITERATIONS = 150_000;
const DELAIS = [[0, "Dès que je quitte l'appli"], [1, "Après 1 minute"], [5, "Après 5 minutes"], [15, "Après 15 minutes"]];
const ESSAIS_LIBRES = 5;                    // après 5 codes faux, on fait attendre (30 s, puis 1 min, 2 min… jusqu'à 15 min)
const ATTENTE_MAX_MS = 15 * 60 * 1000;

let verrou = null;        // le voile (élément) quand il est affiché
let mode = null;          // "attente" (données pas encore lues), "code" (on demande le code), "couverture" (appli cachée, rien à saisir)
let cacheLe = 0;
let derniereActivite = Date.now();
let horloge = 0;

export const estVerrouille = () => verrou !== null && mode !== "couverture";

const lireDrapeau = () => { try { return localStorage.getItem(DRAPEAU); } catch { return null; } };
const ecrireDrapeau = (id) => { try { if (id) localStorage.setItem(DRAPEAU, id); else localStorage.removeItem(DRAPEAU); } catch { /* pas de stockage : pas de voile avant la connexion */ } };

/* ---------- Le code : empreinte et comparaison ---------- */
const bin = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
const b64 = (t) => btoa(String.fromCharCode(...t));

async function empreinte(code, sel, it = ITERATIONS) {
  const cle = await crypto.subtle.importKey("raw", new TextEncoder().encode(code), "PBKDF2", false, ["deriveBits"]);
  return new Uint8Array(await crypto.subtle.deriveBits({ name: "PBKDF2", salt: sel, iterations: it, hash: "SHA-256" }, cle, 256));
}

const memes = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Un code trop simple (0000, 1234, 987654…) ne protège de rien. */
export function problemeDeCode(c) {
  if (!/^\d{4,8}$/.test(c)) return "Le code doit faire de 4 à 8 chiffres.";
  if (/^(\d)\1+$/.test(c)) return "Ce code est trop simple (le même chiffre partout).";
  const d = [...c].map(Number);
  if (d.every((x, i) => i === 0 || x === d[i - 1] + 1) || d.every((x, i) => i === 0 || x === d[i - 1] - 1)) return "Ce code est trop simple (une suite de chiffres).";
  return "";
}

const config = () => lireLocal("ui_verrou", null);
export const verrouActif = () => Boolean(config()?.hash);

async function codeJuste(code) {
  const c = config();
  if (!c) return false;
  return memes(await empreinte(code, bin(c.sel), c.it), bin(c.hash));
}

async function fabriquer(code, delai) {
  const sel = crypto.getRandomValues(new Uint8Array(16));
  return { v: 1, sel: b64(sel), it: ITERATIONS, hash: b64(await empreinte(code, sel)), delai, echecs: 0, bloque_jusqua: 0 };
}

/* ---------- Le voile ---------- */
function construire() {
  const code = el("input", { classe: "champ verrou-code", id: "verrou-code", type: "password", inputmode: "numeric", pattern: "[0-9]*", maxlength: "8", autocomplete: "off", "aria-label": "Code de verrouillage", placeholder: "Code" });
  const erreur = el("p", { classe: "erreur", id: "verrou-erreur", role: "alert", hidden: true });
  const form = el("form", { classe: "verrou-form", id: "verrou-form", autocomplete: "off" }, code, erreur,
    el("button", { type: "submit", classe: "bouton", id: "verrou-ok", texte: "Déverrouiller" }));
  form.addEventListener("submit", (e) => { e.preventDefault(); tenter(code, erreur); });
  const oublie = el("button", { type: "button", classe: "bouton secondaire petit", id: "verrou-oublie", texte: "Code oublié : me déconnecter", onClick: codeOublie });
  const racine = el("div", { classe: "verrou", id: "verrou", role: "dialog", "aria-modal": "true", "aria-labelledby": "verrou-titre" },
    el("div", { classe: "verrou-boite" },
      el("span", { classe: "verrou-icone", "aria-hidden": "true" }, iconeEl("cadenas")),
      el("h2", { id: "verrou-titre", texte: "Concord est verrouillé" }),
      el("p", { classe: "doux", id: "verrou-sous", texte: "Entre ton code pour continuer." }),
      form, oublie));
  return racine;
}

function afficher(m) {
  mode = m;
  if (!verrou) {
    verrou = construire();
    document.body.append(verrou);
    document.getElementById("app")?.setAttribute("inert", "");
    $("#modales")?.setAttribute("inert", "");
  }
  verrou.dataset.mode = m;
  verrou.classList.toggle("couverture", m === "couverture");
  etat.verrouille = m !== "couverture";
  const form = $("#verrou-form", verrou);
  form.hidden = m === "couverture";
  $("#verrou-oublie", verrou).hidden = m === "couverture";
  $("#verrou-code", verrou).disabled = m === "attente";
  $("#verrou-ok", verrou).disabled = m === "attente";
  $("#verrou-sous", verrou).textContent = m === "attente" ? "Chargement…" : "Entre ton code pour continuer.";
  if (m === "code") { document.activeElement?.blur?.(); setTimeout(() => $("#verrou-code", verrou)?.focus(), 30); majAttente(); }
}

function lever() {
  if (!verrou) return;
  verrou.remove();
  verrou = null; mode = null;
  etat.verrouille = false;
  document.getElementById("app")?.removeAttribute("inert");
  $("#modales")?.removeAttribute("inert");
  derniereActivite = Date.now();
}

/** « Réessaie dans 30 s » : compte à rebours tant que l'attente dure. */
function majAttente() {
  clearInterval(horloge);
  const c = config();
  const erreur = $("#verrou-erreur");
  if (!verrou || !erreur) return;
  const reste = (c?.bloque_jusqua ?? 0) - Date.now();
  const bloque = reste > 0;
  $("#verrou-code", verrou).disabled = bloque;
  $("#verrou-ok", verrou).disabled = bloque;
  if (!bloque) { if (erreur.dataset.bloque) { erreur.hidden = true; delete erreur.dataset.bloque; $("#verrou-code", verrou).focus(); } return; }
  erreur.dataset.bloque = "1";
  erreur.hidden = false;
  erreur.textContent = `Trop d'essais. Réessaie dans ${reste > 60000 ? `${Math.ceil(reste / 60000)} min` : `${Math.ceil(reste / 1000)} s`}.`;
  horloge = setInterval(majAttente, 1000);
}

async function tenter(champ, erreur) {
  const c = config();
  const code = champ.value.trim();
  if (!c || (c.bloque_jusqua ?? 0) > Date.now() || !code) return;
  let ok = false;
  try { ok = await codeJuste(code); } catch { ok = false; }
  champ.value = "";
  if (ok) {
    ecrireLocal("ui_verrou", { ...c, echecs: 0, bloque_jusqua: 0 });
    lever();
    return;
  }
  const echecs = (c.echecs ?? 0) + 1;
  const attente = echecs >= ESSAIS_LIBRES ? Math.min(ATTENTE_MAX_MS, 30_000 * 2 ** (echecs - ESSAIS_LIBRES)) : 0;
  ecrireLocal("ui_verrou", { ...c, echecs, bloque_jusqua: attente ? Date.now() + attente : 0 });
  viderMaintenant();
  erreur.hidden = false;
  erreur.textContent = attente ? "" : `Code incorrect${echecs >= ESSAIS_LIBRES - 2 ? ` (encore ${ESSAIS_LIBRES - echecs} essai${ESSAIS_LIBRES - echecs > 1 ? "s" : ""} avant une pause)` : ""}.`;
  if (attente) majAttente(); else champ.focus();
}

/** Code oublié : on se déconnecte (il faudra le mot de passe du compte) et le verrou est retiré. Rien d'autre n'est effacé. */
async function codeOublie() {
  const ok = await confirmerSimple("Se déconnecter ?", "Le verrou sera retiré et tu devras te reconnecter avec ton mot de passe. Tes messages et brouillons restent sur cet appareil.");
  if (!ok) return;
  ecrireLocal("ui_verrou", null);
  await viderMaintenant();
  ecrireDrapeau(null);
  lever();
  await crochets.deconnecter?.();
}

function confirmerSimple(titre, texte) {
  return new Promise((ok) => {
    let rep = false;
    const fin = (v, m) => { rep = true; ok(v); m.fermer({ force: true }); };
    // Le voile est au-dessus de tout : on met cette fenêtre-ci dans le voile, pas dans #modales (qui est inerte).
    const racine = el("div", { classe: "verrou-confirmation", role: "alertdialog", "aria-modal": "true", "aria-label": titre });
    const m = { fermer: () => racine.remove() };
    racine.append(el("div", { classe: "verrou-boite" }, el("h3", { texte: titre }), el("p", { classe: "doux", texte }),
      el("div", { classe: "modale-actions" },
        el("button", { type: "button", classe: "bouton secondaire", id: "verrou-annuler", texte: "Annuler", onClick: () => fin(false, m) }),
        el("button", { type: "button", classe: "bouton danger-plein", id: "verrou-confirmer", texte: "Me déconnecter", onClick: () => fin(true, m) }))));
    verrou.append(racine);
    racine.addEventListener("keydown", (e) => { if (e.key === "Escape" && !rep) fin(false, m); });
    $("#verrou-annuler", racine).focus();
  });
}

/* ---------- Quand verrouiller ---------- */
export function verrouillerMaintenant() {
  if (!verrouActif()) return;
  afficher("code");
}

function surVisibilite() {
  if (!verrouActif()) return;
  if (document.visibilityState === "hidden") {
    cacheLe = Date.now();
    if (!verrou) afficher("couverture"); // rien d'écrit à l'écran quand l'appli est vue dans le sélecteur d'applis
    return;
  }
  const delai = config()?.delai ?? 0;
  if (mode === "couverture") {
    if (Date.now() - cacheLe >= delai * 60_000) afficher("code");
    else lever();
  }
}

function surVeille() {
  if (!verrouActif() || verrou || document.visibilityState === "hidden") return;
  const delai = config().delai ?? 0;
  if (!delai) return;
  if (etat.appel) { derniereActivite = Date.now(); return; } // pendant un appel, on ne verrouille pas sous les doigts de la personne
  if (Date.now() - derniereActivite >= delai * 60_000) afficher("code");
}

/* ---------- Les réglages ---------- */
function demanderCode({ titre, texte, ok = "Continuer", nouveau = false }) {
  return new Promise((resolve) => {
    let fini = false;
    ouvrirModale({
      titre, classe: "modale-accueil",
      contenu(corps, m) {
        const ancien = el("input", { classe: "champ", id: "verrou-actuel", type: "password", inputmode: "numeric", maxlength: "8", autocomplete: "off", placeholder: "Code actuel", "aria-label": "Code actuel" });
        const n1 = el("input", { classe: "champ", id: "verrou-nouveau", type: "password", inputmode: "numeric", maxlength: "8", autocomplete: "off", placeholder: "Nouveau code (4 à 8 chiffres)", "aria-label": "Nouveau code" });
        const n2 = el("input", { classe: "champ", id: "verrou-confirmation", type: "password", inputmode: "numeric", maxlength: "8", autocomplete: "off", placeholder: "Même code, encore une fois", "aria-label": "Confirmer le nouveau code" });
        const erreur = el("p", { classe: "erreur", id: "verrou-modale-erreur", role: "alert", hidden: true });
        const form = el("form", { classe: "modale-form", autocomplete: "off" },
          texte ? el("p", { classe: "modale-texte", texte }) : null,
          verrouActif() ? ancien : null, nouveau ? n1 : null, nouveau ? n2 : null, erreur,
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }),
            el("button", { type: "submit", classe: "bouton", id: "verrou-valider", texte: ok })));
        form.addEventListener("submit", async (e) => {
          e.preventDefault();
          const echec = (t) => { erreur.textContent = t; erreur.hidden = false; };
          erreur.hidden = true;
          if (verrouActif()) {
            const c = config();
            if ((c.bloque_jusqua ?? 0) > Date.now()) return echec("Trop d'essais : réessaie un peu plus tard.");
            if (!(await codeJuste(ancien.value.trim()))) {
              const echecs = (c.echecs ?? 0) + 1;
              ecrireLocal("ui_verrou", { ...c, echecs, bloque_jusqua: echecs >= ESSAIS_LIBRES ? Date.now() + Math.min(ATTENTE_MAX_MS, 30_000 * 2 ** (echecs - ESSAIS_LIBRES)) : 0 });
              return echec("Le code actuel est incorrect.");
            }
          }
          if (nouveau) {
            const p = problemeDeCode(n1.value.trim());
            if (p) return echec(p);
            if (n1.value.trim() !== n2.value.trim()) return echec("Les deux codes ne sont pas les mêmes.");
          }
          fini = true;
          resolve(nouveau ? n1.value.trim() : ancien.value.trim());
          m.fermer();
        });
        corps.append(form);
        setTimeout(() => (verrouActif() ? ancien : n1).focus(), 30);
      },
      surFermeture: () => { if (!fini) resolve(null); },
    });
  });
}

export async function dessinerReglagesVerrou(zone) {
  if (!etat.moi) return;
  await chargerLocal(etat.moi.id, NOMS_LOCAUX).catch(() => false);
  const c = config();
  const actif = Boolean(c?.hash);
  const note = el("p", { classe: "doux note", texte: "Ce verrou cache Concord à quelqu'un qui prend ton appareil pendant que l'appli est ouverte, ou qui regarde l'écran quand tu changes d'appli. Ce n'est pas du chiffrement : le vrai rempart reste le code de ton appareil (ordinateur ou iPhone), qui protège aussi tes fichiers. Le code n'est jamais gardé, seulement son empreinte, sur cet appareil." });
  const delai = el("select", { id: "verrou-delai", "aria-label": "Quand verrouiller" }, ...DELAIS.map(([v, t]) => el("option", { value: String(v), texte: t })));
  delai.value = String(c?.delai ?? 0);
  const blocVerrou = el("section", { classe: "bloc" }, el("h4", { texte: "Verrouiller Concord avec un code" }));
  if (!actif) {
    blocVerrou.append(
      el("p", { classe: "doux", texte: "Pas de verrou pour l'instant." }), note,
      el("label", { classe: "champ-etiquette", for: "verrou-delai", texte: "Quand verrouiller" }), delai,
      el("button", { type: "button", classe: "bouton", id: "verrou-activer", texte: "Choisir un code…", onClick: async () => {
        const code = await demanderCode({ titre: "Choisir un code", texte: "Tu le saisiras pour rouvrir Concord. Si tu l'oublies, tu pourras te déconnecter et te reconnecter avec ton mot de passe.", ok: "Activer le verrou", nouveau: true });
        if (!code) return;
        ecrireLocal("ui_verrou", await fabriquer(code, Number(delai.value)));
        await viderMaintenant();
        ecrireDrapeau(etat.moi.id);
        toast("Verrou activé");
        dessinerReglagesVerrou(zone);
      } }));
  } else {
    delai.addEventListener("change", () => { ecrireLocal("ui_verrou", { ...config(), delai: Number(delai.value) }); toast("C'est enregistré"); });
    blocVerrou.append(
      el("p", { classe: "verifie-oui", texte: "✓ Le verrou est activé." }), note,
      el("label", { classe: "champ-etiquette", for: "verrou-delai", texte: "Quand verrouiller" }), delai,
      el("div", { classe: "ligne", style: "gap:8px;flex-wrap:wrap;margin-top:12px" },
        el("button", { type: "button", classe: "bouton", id: "verrou-maintenant", texte: "Verrouiller maintenant", onClick: () => { $("#fermer-reglages")?.click(); setTimeout(verrouillerMaintenant, 250); } }),
        el("button", { type: "button", classe: "bouton secondaire", id: "verrou-changer", texte: "Changer le code…", onClick: async () => {
          const nouveau = await demanderCode({ titre: "Changer le code", ok: "Changer le code", nouveau: true });
          if (!nouveau) return;
          ecrireLocal("ui_verrou", { ...(await fabriquer(nouveau, config().delai ?? 0)) });
          await viderMaintenant();
          toast("Code changé");
        } }),
        el("button", { type: "button", classe: "bouton secondaire danger", id: "verrou-retirer", texte: "Retirer le verrou…", onClick: async () => {
          const code = await demanderCode({ titre: "Retirer le verrou", texte: "Entre ton code pour confirmer.", ok: "Retirer le verrou" });
          if (code === null) return;
          ecrireLocal("ui_verrou", null);
          await viderMaintenant();
          ecrireDrapeau(null);
          toast("Verrou retiré");
          dessinerReglagesVerrou(zone);
        } })));
  }
  const blocCode = el("section", { classe: "bloc" },
    el("h4", { texte: "Code de sécurité des conversations" }),
    el("p", { classe: "doux", texte: "Dans une conversation privée, le bouton en forme de cadenas montre un code à comparer avec ton interlocuteur (de vive voix, ou par un autre moyen que Concord). S'il est identique des deux côtés, personne ne s'est glissé entre vous. Concord te prévient aussi si la clé de l'autre personne change." }));
  zone.replaceChildren(blocVerrou, blocCode);
}

/* ---------- Démarrage ---------- */
export function initVerrou() {
  // Avant même d'être reconnecté : si le verrou était actif à la dernière utilisation, on cache l'appli tout de suite.
  if (lireDrapeau()) afficher("attente");

  const surMoi = async () => {
    if (!etat.moi) return;
    await chargerLocal(etat.moi.id, NOMS_LOCAUX).catch(() => false);
    if (!etat.moi) return;
    if (verrouActif()) {
      ecrireDrapeau(etat.moi.id);
      if (mode === "attente") afficher("code"); // on rouvre l'appli : le code est demandé
    } else if (mode === "attente") { ecrireDrapeau(null); lever(); }
  };
  D.abonner("moi", surMoi);
  D.abonner("tout", () => { clearInterval(horloge); if (verrou) lever(); ecrireDrapeau(null); });
  document.addEventListener("visibilitychange", surVisibilite);
  for (const ev of ["pointerdown", "keydown", "touchstart", "wheel"]) addEventListener(ev, () => { if (!verrou) derniereActivite = Date.now(); }, { capture: true, passive: true });
  setInterval(surVeille, 5000);
  // Filet : pas de session à rouvrir (jeton expiré…) → l'écran de connexion est là, donc rien à cacher.
  setInterval(() => { if (mode === "attente" && !$("#ecran-connexion")?.hidden) { ecrireDrapeau(null); lever(); } }, 500);
}
