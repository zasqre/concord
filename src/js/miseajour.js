// Système de mise à jour : vérifie s'il existe une version plus récente,
// la télécharge, l'installe, puis redémarre Concord.
// Tout le travail "dangereux" (signature, remplacement de l'app) est fait par
// le plugin Tauri écrit en Rust ; ici on s'occupe seulement de l'affichage.

import { $, attendre, duree } from "./outils.js";

const api = () => window.__TAURI__ ?? null;
const CIRCONFERENCE = 326.7; // 2 × π × 52 (rayon de l'anneau autour du logo)

let miseAJour = null; // l'objet "Update" renvoyé par le plugin
let occupe = false;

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

function messageErreur(e) {
  const texte = typeof e === "string" ? e : e?.message ?? String(e);
  return texte.length > 140 ? texte.slice(0, 137) + "…" : texte;
}

/* ---------- Vérifier ---------- */
/**
 * Renvoie { etat: "indisponible" | "a-jour" | "disponible" | "erreur", ... }
 */
export async function verifier() {
  if (!disponibleDansCetteAppli()) return { etat: "indisponible" };
  if (occupe) return { etat: "disponible", version: miseAJour?.version };
  try {
    const trouvee = await api().updater.check();
    if (!trouvee) return { etat: "a-jour" };

    miseAJour = trouvee;
    $("#maj-installer").textContent = "Installer maintenant";
    etatCarte("dispo", {
      titre: "Mise à jour disponible",
      texte: `Concord ${trouvee.version} est prête (tu as la ${trouvee.currentVersion}).`,
    });
    $("#maj-notes").textContent = (trouvee.body ?? "").trim();
    montrerCarte();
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

    let total = 0;
    let recu = 0;
    await miseAJour.downloadAndInstall((evenement) => {
      if (evenement.event === "Started") {
        total = evenement.data?.contentLength ?? 0;
      } else if (evenement.event === "Progress") {
        recu += evenement.data?.chunkLength ?? 0;
        if (total) {
          progres(recu / total);
          $("#maj-texte").textContent = `${Math.round((recu / total) * 100)} %`;
        } else {
          $("#maj-texte").textContent = `${(recu / 1048576).toFixed(1)} Mo reçus`;
        }
      } else if (evenement.event === "Finished") {
        etatCarte("installation", { titre: "Installation…", texte: "Encore un instant." });
      }
    });

    etatCarte("redemarrage", { titre: "C'est prêt !", texte: "Concord redémarre…" });
    await attendre(duree(1200));
    await api().process.relaunch();
  } catch (e) {
    etatCarte("erreur", { titre: "La mise à jour a échoué", texte: messageErreur(e) });
    $("#maj-installer").textContent = "Réessayer";
    occupe = false;
  }
}

/* ---------- Mise en route ---------- */
export function initMiseAJour() {
  $("#maj-installer").addEventListener("click", installer);
  $("#maj-plus-tard").addEventListener("click", cacherCarte);

  // Vérification discrète 6 secondes après le lancement, puis toutes les 6 heures.
  if (disponibleDansCetteAppli()) {
    setTimeout(verifier, 6000);
    setInterval(verifier, 6 * 60 * 60 * 1000);
  }
}
