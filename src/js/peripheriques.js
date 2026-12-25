// Micro, caméra, haut-parleurs : choisir les appareils, tester le micro, et fabriquer les « contraintes »
// que le navigateur attend pour ouvrir le micro ou la caméra (utilisées aussi par les appels).

import { $, el } from "./outils.js";
import { prefs, enregistrerPrefs } from "./reglages.js";

const api = () => navigator.mediaDevices;
export const medias = () => Boolean(api()?.getUserMedia);

/** Contraintes micro : l'appareil choisi (si on l'a encore) + traitements de la voix. */
export function contraintesMicro() {
  const id = prefs.audio.micro;
  return {
    ...(id ? { deviceId: { ideal: id } } : {}),
    echoCancellation: true,
    noiseSuppression: prefs.audio.bruit,
    autoGainControl: true,
  };
}

export function contraintesCamera() {
  const id = prefs.audio.camera;
  return { ...(id ? { deviceId: { ideal: id } } : {}), width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } };
}

/** Explication en français d'une erreur getUserMedia / getDisplayMedia. */
export function erreurMedia(e, quoi = "le micro") {
  const nom = e?.name ?? "";
  if (nom === "NotAllowedError" || nom === "SecurityError") return `Concord n'a pas l'autorisation d'utiliser ${quoi}. Autorise-le dans les réglages de ton ordinateur (Confidentialité), puis réessaie.`;
  if (nom === "NotFoundError" || nom === "OverconstrainedError") return `Aucun appareil trouvé pour ${quoi}. Branche-en un, ou choisis-en un autre dans Réglages › Audio et vidéo.`;
  if (nom === "NotReadableError" || nom === "AbortError") return `${quoi[0].toUpperCase()}${quoi.slice(1)} est utilisé par une autre application.`;
  return `Impossible d'utiliser ${quoi} (${nom || "erreur inconnue"}).`;
}

async function lister() {
  try {
    return await api().enumerateDevices();
  } catch {
    return [];
  }
}

function remplir(select, appareils, choisi, vide) {
  select.replaceChildren(el("option", { value: "", texte: "Par défaut" }));
  appareils.forEach((a, i) => select.append(el("option", { value: a.deviceId, texte: a.label || `${vide} ${i + 1}` })));
  select.value = appareils.some((a) => a.deviceId === choisi) ? choisi : "";
}

let flux = null, contexte = null, minuteur = 0;

function arreterTest() {
  clearInterval(minuteur);
  flux?.getTracks().forEach((t) => t.stop());
  contexte?.close().catch(() => {});
  flux = contexte = null;
  const n = $("#niveau-micro");
  if (n) n.style.width = "0%";
  const b = $("#bouton-test-micro");
  if (b) b.textContent = "Tester mon micro";
}

/** Appelé à l'ouverture de la page « Audio et vidéo ». */
export async function remplirPeripheriques() {
  const a = $("#option-bruit"), m = $("#option-micro-coupe");
  a.checked = prefs.audio.bruit;
  m.checked = prefs.audio.microCoupe;
  if (!medias()) {
    $("#etat-test-micro").textContent = "Les appels ne sont pas disponibles ici.";
    $("#bouton-test-micro").disabled = true;
    return;
  }
  const tous = await lister();
  remplir($("#choix-micro"), tous.filter((d) => d.kind === "audioinput"), prefs.audio.micro, "Micro");
  remplir($("#choix-camera"), tous.filter((d) => d.kind === "videoinput"), prefs.audio.camera, "Caméra");
  remplir($("#choix-sortie"), tous.filter((d) => d.kind === "audiooutput"), prefs.audio.sortie, "Haut-parleurs");
  // Le navigateur ne donne le nom des appareils qu'après une première autorisation.
  const sansNom = tous.some((d) => d.kind !== "audiooutput" && !d.label);
  if (sansNom && !$("#etat-test-micro").textContent) $("#etat-test-micro").textContent = "Teste ton micro pour voir le nom de tes appareils.";
  $("#choix-sortie").disabled = !("setSinkId" in HTMLMediaElement.prototype);
}

export function quitterPagePeripheriques() {
  arreterTest();
}

export function initPeripheriques() {
  const lier = (id, cle) => $(id).addEventListener("change", (e) => { prefs.audio[cle] = e.target.value; enregistrerPrefs(); });
  lier("#choix-micro", "micro");
  lier("#choix-camera", "camera");
  lier("#choix-sortie", "sortie");
  $("#option-bruit").addEventListener("change", (e) => { prefs.audio.bruit = e.target.checked; enregistrerPrefs(); });
  $("#option-micro-coupe").addEventListener("change", (e) => { prefs.audio.microCoupe = e.target.checked; enregistrerPrefs(); });

  $("#bouton-test-micro").addEventListener("click", async () => {
    if (flux) { arreterTest(); $("#etat-test-micro").textContent = ""; return; }
    const etat = $("#etat-test-micro");
    try {
      flux = await api().getUserMedia({ audio: contraintesMicro() });
    } catch (e) {
      etat.textContent = erreurMedia(e);
      return;
    }
    etat.textContent = "Parle : la barre doit bouger.";
    $("#bouton-test-micro").textContent = "Arrêter le test";
    contexte = new AudioContext();
    const analyseur = contexte.createAnalyser();
    analyseur.fftSize = 512;
    contexte.createMediaStreamSource(flux).connect(analyseur);
    const donnees = new Uint8Array(analyseur.fftSize);
    minuteur = setInterval(() => {
      analyseur.getByteTimeDomainData(donnees);
      let max = 0;
      for (const v of donnees) max = Math.max(max, Math.abs(v - 128));
      $("#niveau-micro").style.width = `${Math.min(100, Math.round((max / 128) * 160))}%`;
    }, 60);
    await remplirPeripheriques(); // les noms sont maintenant connus
  });
}
