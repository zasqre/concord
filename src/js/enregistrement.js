// Enregistrer le son d'un appel direct (jamais la vidéo), avec l'accord de l'autre personne.
//
// Ce module ne s'occupe que du son : mélanger ma voix et celle de l'autre dans un seul fichier, puis le garder
// dans « Téléchargements » (par le cœur, qui ne remplace jamais un fichier). Qui a le droit d'enregistrer,
// et le bandeau rouge, sont gérés par appel.js. Le fichier reste sur l'appareil de la personne qui enregistre.

import { contexteAudio } from "./sons.js";
import { cmd } from "./reseau.js";
import { enBase64 } from "./images.js";

const TYPES = ["audio/webm;codecs=opus", "audio/webm", "audio/mp4", "audio/ogg;codecs=opus"];

export const enregistrementPossible = () => typeof window.MediaRecorder === "function" && typeof contexteAudio === "function";

const typeChoisi = () => TYPES.find((t) => window.MediaRecorder?.isTypeSupported?.(t)) ?? "";
const extension = (type) => (type.includes("mp4") ? "m4a" : type.includes("ogg") ? "ogg" : "webm");

/**
 * Démarre l'enregistrement. `flux` : les flux audio à mélanger (le mien, celui de l'autre personne).
 * Renvoie `{ arreter() }` ; `arreter()` rend le fichier prêt (Blob) ou null s'il n'y a rien.
 */
export function demarrerEnregistrement(flux) {
  const ctx = contexteAudio();
  const sortie = ctx.createMediaStreamDestination();
  const sources = flux.filter((f) => f?.getAudioTracks().length).map((f) => {
    const s = ctx.createMediaStreamSource(f);
    s.connect(sortie);
    return s;
  });
  const type = typeChoisi();
  const rec = new MediaRecorder(sortie.stream, type ? { mimeType: type, audioBitsPerSecond: 48000 } : undefined);
  const morceaux = [];
  rec.ondataavailable = (e) => { if (e.data?.size) morceaux.push(e.data); };
  rec.start(2000); // un morceau toutes les 2 s : si l'app se ferme, presque tout est déjà en mémoire
  let fini = null;
  return {
    type: rec.mimeType || type || "audio/webm",
    arreter() {
      fini ??= new Promise((ok) => {
        const clore = () => {
          sources.forEach((s) => { try { s.disconnect(); } catch { /* déjà détaché */ } });
          ok(morceaux.length ? new Blob(morceaux, { type: rec.mimeType || type || "audio/webm" }) : null);
        };
        if (rec.state === "inactive") return clore();
        rec.onstop = clore;
        try { rec.stop(); } catch { clore(); }
      });
      return fini;
    },
  };
}

/** Garde le fichier dans « Téléchargements ». Renvoie le chemin. */
export async function garderEnregistrement(blob, avecQui, type) {
  const d = new Date();
  const p = (n) => String(n).padStart(2, "0");
  const nom = `Appel Concord avec ${avecQui} ${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}h${p(d.getMinutes())}.${extension(type || blob.type)}`;
  const r = await cmd("enregistrer_local", { nom, donnees: await enBase64(blob) });
  return r.chemin;
}
