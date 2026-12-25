// Système de mise à jour : vérifie s'il existe une version plus récente,
// la télécharge, l'installe, puis redémarre Concord.
// Tout le travail "dangereux" (signature, remplacement de l'app) est fait par
// le plugin Tauri écrit en Rust ; ici on s'occupe seulement de l'affichage.

import { $, attendre, duree } from "./outils.js";

const api = () => window.__TAURI__ ?? null;
const CIRCONFERENCE = 326.7; // 2 × π × 52 (rayon de l'anneau autour du logo)

let miseAJour = null; // l'objet "Update" renvoyé par le plugin
let occupe = false;
let versionAnnoncee = null; // dernière version pour laquelle la carte est apparue d'elle-même
let derniere = null; // l'heure de la dernière vérification (pour la page « Mises à jour » des réglages)

/** La version proposée, ou null s'il n'y a rien à installer. */
export const versionDisponible = () => miseAJour?.version ?? null;
export const derniereVerification = () => derniere;

export const disponibleDansCetteAppli = () => Boolean(api()?.updater?.check);

export async function versionApp() {
  try {
    return await api().app.getVersion();
  } catch {
    return null;
  }
}

/* ---------- Carte avec le logo ---------- */
function etatCarte(nom, { titre, texte } = {}) {
  const carte = $("#maj");
  carte.dataset.etat = nom;
  if (titre !== undefined) $("#maj-titre").textContent = titre;
  if (texte !== undefined) $("#maj-texte").textContent = texte;
  if (nom !== "telechargement") $("#maj-progres").style.strokeDashoffset = "";
}

function progres(part) {
  const p = Math.max(0, Math.min(1, part));
  $("#maj-progres").style.strokeDashoffset = String(CIRCONFERENCE * (1 - p));
}

function montrerCarte() {
  const carte = $("#maj");
  carte.hidden = false;
  carte.classList.remove("sortie");
  carte.classList.add("entree");
}

export async function cacherCarte() {
  const carte = $("#maj");
  if (carte.hidden) return;
  carte.classList.remove("entree");
  carte.classList.add("sortie");
  await attendre(duree(330));
  carte.hidden = true;
  carte.classList.remove("sortie");
}

/* ---------- Petit bouton dans l'en-tête ---------- */
// Il apparaît dès qu'une version plus récente existe et reste là tant qu'on ne l'a pas installée,
// même si on a fermé la carte avec « Plus tard ».
function montrerBouton(version) {
  const b = $("#bouton-maj");
  const nouveau = b.hidden;
  b.hidden = false;
  b.title = `Concord ${version} est disponible`;
  b.setAttribute("aria-label", `Mise à jour : Concord ${version} est disponible`);
  texteBouton("Mise à jour");
  if (nouveau) {
    b.classList.remove("entree");
    void b.offsetWidth; // relance l'animation d'apparition
    b.classList.add("entree");
  }
}

function cacherBouton() {
  const b = $("#bouton-maj");
  b.hidden = true;
  b.classList.remove("entree");
}

function texteBouton(texte) {
  $("#bouton-maj-texte").textContent = texte;
}

// Un clic sur le bouton ouvre la carte (notes de version + « Installer maintenant »).
export function ouvrirCarte() {
  if ($("#maj").hidden) montrerCarte();
  if (!occupe) $("#maj-installer").focus({ preventScroll: true });
}

function messageErreur(e) {
  const texte = typeof e === "string" ? e : e?.message ?? String(e);
  return texte.length > 140 ? texte.slice(0, 137) + "…" : texte;
}

/* ---------- Vérifier ---------- */
/**
 * Renvoie { etat: "indisponible" | "a-jour" | "disponible" | "erreur", ... }
 */
export async function verifier({ discret = false } = {}) {
  if (!disponibleDansCetteAppli()) return { etat: "indisponible" };
  if (occupe) return { etat: "disponible", version: miseAJour?.version };
  try {
    const trouvee = await api().updater.check();
    derniere = Date.now();
    if (!trouvee) {
      miseAJour = null;
      cacherBouton();
      return { etat: "a-jour" };
    }

    miseAJour = trouvee;
    $("#maj-installer").textContent = "Installer maintenant";
    etatCarte("dispo", {
      titre: "Mise à jour disponible",
      texte: `Concord ${trouvee.version} est prête (tu as la ${trouvee.currentVersion}).`,
    });
    $("#maj-notes").textContent = (trouvee.body ?? "").trim();
    montrerBouton(trouvee.version);
    // Vérification automatique : la carte ne ressort pas d'elle-même pour une version déjà annoncée
    // (le bouton est là pour ça). Quand on clique sur « Rechercher », elle s'ouvre toujours.
    if (!discret || versionAnnoncee !== trouvee.version) montrerCarte();
    versionAnnoncee = trouvee.version;
    return { etat: "disponible", version: trouvee.version };
  } catch (e) {
    return { etat: "erreur", message: messageErreur(e) };
  }
}

/* ---------- Installer ---------- */
async function installer() {
  if (!miseAJour || occupe) return;
  occupe = true;
  try {
    etatCarte("telechargement", { titre: "Téléchargement…", texte: "0 %" });
    progres(0);
    texteBouton("Téléchargement…");

    let total = 0;
    let recu = 0;
    await miseAJour.downloadAndInstall((evenement) => {
      if (evenement.event === "Started") {
        total = evenement.data?.contentLength ?? 0;
      } else if (evenement.event === "Progress") {
        recu += evenement.data?.chunkLength ?? 0;
        if (total) {
          progres(recu / total);
          const pourcent = Math.round((recu / total) * 100);
          $("#maj-texte").textContent = `${pourcent} %`;
          texteBouton(`${pourcent} %`);
        } else {
          $("#maj-texte").textContent = `${(recu / 1048576).toFixed(1)} Mo reçus`;
        }
      } else if (evenement.event === "Finished") {
        etatCarte("installation", { titre: "Installation…", texte: "Encore un instant." });
        texteBouton("Installation…");
      }
    });

    etatCarte("redemarrage", { titre: "C'est prêt !", texte: "Concord redémarre…" });
    texteBouton("Redémarrage…");
    await attendre(duree(1200));
    await api().process.relaunch();
  } catch (e) {
    etatCarte("erreur", { titre: "La mise à jour a échoué", texte: messageErreur(e) });
    $("#maj-installer").textContent = "Réessayer";
    texteBouton("Mise à jour");
    occupe = false;
  }
}

/* ---------- Mise en route ---------- */
// « auto » dit si la vérification automatique est permise (réglage « Chercher au démarrage »).
export function initMiseAJour(auto = () => true) {
  $("#maj-installer").addEventListener("click", installer);
  $("#maj-plus-tard").addEventListener("click", cacherCarte);
  $("#bouton-maj").addEventListener("click", ouvrirCarte);

  // Vérification 6 secondes après le lancement, puis toutes les 6 heures.
  if (disponibleDansCetteAppli()) {
    setTimeout(() => auto() && verifier({ discret: true }), 6000);
    setInterval(() => auto() && verifier({ discret: true }), 6 * 60 * 60 * 1000);
  }
}
