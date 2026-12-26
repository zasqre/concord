// Messages vocaux : enregistrer avec le micro, puis écouter. Aucune bibliothèque : MediaRecorder (le micro) et <audio>.
// Rien n'est envoyé tant qu'on n'a pas appuyé sur « Envoyer » ; « Annuler » jette l'enregistrement.

import { $, el, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import { phrase } from "./reseau.js";
import { modeAudioSysteme } from "./sons.js";

const DUREE_MAX_MS = 5 * 60 * 1000;
const DUREE_MIN_MS = 600;
// Du format préféré au moins bon : iPhone et Mac enregistrent en MP4/AAC, Chrome et Windows en WebM/Opus.
const FORMATS = ["audio/mp4", "audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus"];

export const vocalPossible = () => Boolean(navigator.mediaDevices?.getUserMedia) && typeof window.MediaRecorder === "function";

const extensionDe = (genre) => (genre.includes("mp4") ? "m4a" : genre.includes("ogg") ? "ogg" : genre.includes("mpeg") ? "mp3" : genre.includes("wav") ? "wav" : "webm");
export const genreDeNom = (nom) => ({ m4a: "audio/mp4", mp4: "audio/mp4", aac: "audio/aac", mp3: "audio/mpeg", ogg: "audio/ogg", opus: "audio/ogg", oga: "audio/ogg", wav: "audio/wav", webm: "audio/webm" })[String(nom).split(".").pop().toLowerCase()] ?? null;

export function formatDuree(ms) {
  const s = Math.max(0, Math.round((ms ?? 0) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/* ---------- Enregistrer ---------- */
let session = null; // l'enregistrement en cours, s'il y en a un

export const enregistrementEnCours = () => session !== null;

/** Ouvre la barre d'enregistrement. `envoyer(resultat)` est appelé avec { blob, duree_ms, genre, nom } quand on valide. */
export async function demarrerVocal(envoyer) {
  if (session) return;
  if (!vocalPossible()) { toast("Ton appareil ne permet pas d'enregistrer un message vocal."); return; }
  let flux;
  try {
    modeAudioSysteme("play-and-record");
    flux = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
  } catch (e) {
    modeAudioSysteme("playback");
    toast(e?.name === "NotAllowedError" ? "Concord n'a pas le droit d'utiliser le micro : autorise-le dans les réglages de ton appareil." : phrase(e), 5000);
    return;
  }
  const format = FORMATS.find((f) => window.MediaRecorder.isTypeSupported?.(f)) ?? "";
  let enregistreur;
  try { enregistreur = new MediaRecorder(flux, format ? { mimeType: format } : undefined); }
  catch (e) { flux.getTracks().forEach((t) => t.stop()); modeAudioSysteme("playback"); toast(phrase(e)); return; }
  const morceaux = [];
  const debut = performance.now();
  const barre = $("#vocal-barre"), form = $("#form-message"), temps = $("#vocal-temps");
  const s = { annule: false, fini: false, minuteur: 0 };
  session = s;
  enregistreur.addEventListener("dataavailable", (e) => { if (e.data?.size) morceaux.push(e.data); });
  const nettoyer = () => {
    clearInterval(s.minuteur);
    flux.getTracks().forEach((t) => t.stop());
    modeAudioSysteme("playback");
    barre.hidden = true;
    form.classList.remove("enregistre");
    session = null;
  };
  enregistreur.addEventListener("stop", () => {
    const duree = Math.round(performance.now() - debut);
    const genre = (enregistreur.mimeType || format || "audio/webm").split(";")[0];
    nettoyer();
    if (s.annule) return;
    if (duree < DUREE_MIN_MS || morceaux.length === 0) { toast("Message vocal trop court : maintiens plus longtemps."); return; }
    const d = new Date();
    const nom = `Message vocal ${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")} ${String(d.getHours()).padStart(2, "0")}-${String(d.getMinutes()).padStart(2, "0")}.${extensionDe(genre)}`;
    envoyer({ blob: new Blob(morceaux, { type: genre }), duree_ms: Math.min(duree, DUREE_MAX_MS), genre, nom });
  });
  s.arreter = () => { if (enregistreur.state !== "inactive") enregistreur.stop(); };
  s.annuler = () => { s.annule = true; s.arreter(); };
  form.classList.add("enregistre");
  barre.hidden = false;
  temps.textContent = "0:00";
  s.minuteur = setInterval(() => {
    const ecoule = performance.now() - debut;
    temps.textContent = formatDuree(ecoule);
    if (ecoule >= DUREE_MAX_MS) { toast("Durée maximale atteinte : 5 minutes."); s.arreter(); }
  }, 250);
  enregistreur.start(250);
}

export const annulerVocal = () => session?.annuler();
export const terminerVocal = () => session?.arreter();

export function initVocal() {
  const bouton = $("#bouton-vocal");
  if (!vocalPossible()) { bouton.dataset.indisponible = ""; bouton.hidden = true; return; }
  bouton.addEventListener("click", () => crochetVocal?.());
  $("#vocal-annuler").addEventListener("click", annulerVocal);
  $("#vocal-envoyer").addEventListener("click", terminerVocal);
  // Quitter l'appli ou changer d'écran pendant l'enregistrement : on le jette plutôt que de laisser le micro ouvert.
  document.addEventListener("visibilitychange", () => { if (document.hidden) annulerVocal(); });
}

let crochetVocal = null;
/** Qui s'occupe d'envoyer un message vocal selon l'écran (salon ou message privé). */
export function brancherVocal(f) { crochetVocal = f; }

/* ---------- Écouter ---------- */
let lecteurActif = null; // un seul message à la fois
// Un silence très court : jouer ceci dans le geste du doigt « débloque » le lecteur sur iPhone, même si le vrai son arrive après.
const SILENCE = "data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEAESsAABErAAABAAgAZGF0YQAAAAA=";

/**
 * Un lecteur pour un message vocal ou un fichier audio.
 * `charger()` renvoie (une promesse de) l'adresse locale du son ; il n'est appelé qu'au premier clic,
 * sauf si `precharger` est vrai (messages vocaux : petits, et le clic peut alors lancer le son tout de suite).
 */
export function lecteurAudio({ charger, duree_ms, titre, vocal = false, precharger = false }) {
  const bouton = el("button", { type: "button", classe: "lecteur-bouton", "aria-label": `Écouter ${titre ?? "le message"}` }, iconeEl("lecture"));
  const barre = el("input", { type: "range", min: "0", max: "1000", value: "0", step: "1", classe: "lecteur-barre", "aria-label": "Position dans le son", disabled: true });
  const remplir = () => barre.style.setProperty("--p", `${Number(barre.value) / 10}%`); // la partie déjà écoutée est colorée
  remplir();
  const temps = el("span", { classe: "lecteur-temps", texte: formatDuree(duree_ms) });
  const boite = el("div", { classe: "lecteur" + (vocal ? " vocal" : ""), role: "group", "aria-label": titre ?? "Message audio" },
    bouton, barre, temps, vocal ? null : el("span", { classe: "lecteur-nom doux", texte: titre ?? "", title: titre ?? "" }));
  let audio = null, adresse = null, promesse = null, ignorerInput = false;
  const montrerLecture = (enLecture) => {
    bouton.replaceChildren(iconeEl(enLecture ? "pause" : "lecture"));
    bouton.setAttribute("aria-label", `${enLecture ? "Mettre en pause" : "Écouter"} ${titre ?? "le message"}`);
    boite.classList.toggle("joue", enLecture);
  };
  const obtenir = () => (promesse ??= Promise.resolve(charger()).then((u) => { adresse = u; barre.disabled = false; return u; }, (e) => { promesse = null; throw e; }));
  const preparer = () => {
    if (audio) return audio;
    audio = new Audio();
    audio.preload = "auto";
    audio.addEventListener("timeupdate", () => {
      const d = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (duree_ms ?? 0) / 1000;
      if (d > 0) { ignorerInput = true; barre.value = String(Math.min(1000, Math.round((audio.currentTime / d) * 1000))); ignorerInput = false; remplir(); }
      temps.textContent = formatDuree((audio.paused && audio.currentTime === 0 ? d : audio.currentTime) * 1000);
    });
    audio.addEventListener("ended", () => { montrerLecture(false); barre.value = "0"; remplir(); temps.textContent = formatDuree(duree_ms ?? audio.duration * 1000); if (lecteurActif === boite) lecteurActif = null; });
    audio.addEventListener("pause", () => montrerLecture(false));
    audio.addEventListener("play", () => montrerLecture(true));
    audio.addEventListener("error", () => { montrerLecture(false); toast("Ce son ne peut pas être lu sur cet appareil."); });
    return audio;
  };
  barre.addEventListener("input", () => {
    if (ignorerInput || !audio) return;
    const d = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (duree_ms ?? 0) / 1000;
    if (d > 0) audio.currentTime = (Number(barre.value) / 1000) * d;
    remplir();
  });
  bouton.addEventListener("click", async () => {
    const a = preparer();
    if (!a.paused) { a.pause(); return; }
    if (lecteurActif && lecteurActif !== boite) lecteurActif.pauseur?.();
    lecteurActif = boite;
    boite.pauseur = () => a.pause();
    if (!adresse) {
      // Le son n'est pas encore là : on « réserve » le droit de jouer pendant le geste, puis on charge.
      a.src = SILENCE;
      a.play().catch(() => {});
      bouton.disabled = true;
      try { await obtenir(); } catch (e) { toast(phrase(e)); bouton.disabled = false; a.pause(); return; }
      bouton.disabled = false;
    }
    if (a.src !== adresse) a.src = adresse;
    try { await a.play(); } catch (e) { montrerLecture(false); toast("Appuie encore une fois pour écouter."); }
  });
  if (precharger) obtenir().catch(() => {});
  return boite;
}
