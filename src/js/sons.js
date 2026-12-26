// Tous les petits sons de Concord, fabriqués ici avec WebAudio (aucun fichier audio à télécharger).
//
//   entrant     la sonnerie quand quelqu'un t'appelle (deux notes qui se répètent)
//   sortant     le « tuut… tuut » que tu entends pendant que ça sonne chez l'autre
//   connecte    l'appel vient d'être décroché
//   fin         l'appel est terminé, ou refusé
//   rejoindre   tu entres dans un salon vocal (deux notes qui montent)
//   quitter     tu en sors (deux notes qui descendent)
//   arrivee     quelqu'un rejoint le salon vocal où tu es
//   depart      quelqu'un le quitte
//   message     un nouveau message qui mérite de te prévenir

import { prefs } from "./reglages.js";
import { etat } from "./donnees.js";

let ctx = null;

function contexte() {
  ctx ??= new (window.AudioContext || window.webkitAudioContext)();
  if (ctx.state !== "running") ctx.resume().catch(() => {});
  return ctx;
}

/** iPhone : par défaut le son « de page » se coupe avec l'interrupteur de sonnerie, et l'audio ne démarre qu'après un
 *  vrai geste (toucher). On demande donc au système de traiter Concord comme une lecture (« playback »), et un appel
 *  comme une conversation (« play-and-record »). Sans effet (et sans erreur) là où ce n'est pas géré. */
export function modeAudioSysteme(mode) {
  try { if (navigator.audioSession) navigator.audioSession.type = mode; } catch { /* non géré */ }
}

/** Réveille le son dès le premier toucher/clic : sans ça, sur iPhone, la sonnerie d'un appel qui arrive par le réseau
 *  reste muette (le navigateur refuse de jouer du son qu'aucun geste n'a autorisé). Les écouteurs restent tant que
 *  le contexte audio n'est pas vraiment « running », et reviennent si le système le coupe (appel téléphonique, veille). */
export function debloquerAudio() {
  modeAudioSysteme("playback");
  const gestes = ["pointerdown", "touchend", "click", "keydown"];
  const essayer = () => {
    try {
      const c = contexte();
      // Un silence d'un échantillon : c'est lui qui, joué pendant le geste, lève l'interdiction.
      const b = c.createBuffer(1, 1, 22050), src = c.createBufferSource();
      src.buffer = b; src.connect(c.destination); src.start(0);
      c.resume().catch(() => {});
      if (c.state === "running") gestes.forEach((g) => window.removeEventListener(g, essayer, true));
    } catch { /* pas d'audio ici */ }
  };
  const armer = () => gestes.forEach((g) => window.addEventListener(g, essayer, true));
  armer();
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "visible" || !ctx) return;
    if (ctx.state !== "running") { ctx.resume().catch(() => {}); armer(); }
  });
}

/** Le contexte audio partagé (l'appel s'en sert aussi pour mesurer le niveau du micro). */
export const contexteAudio = contexte;

const volume = () => Math.min(1, Math.max(0, (prefs.sons?.volume ?? 70) / 100));

/** Les sons sont-ils permis en ce moment ? Le réglage général, et jamais en « ne pas déranger ». */
export function sonsPermis(categorie) {
  if (!prefs.notifs.sons || etat.moi?.statut === "ne-pas-deranger") return false;
  if (categorie && prefs.sons?.[categorie] === false) return false;
  return volume() > 0;
}

/** Une note : fréquence, début (en s), durée, forme d'onde, force. */
function note(c, { f, debut = 0, duree = 0.25, type = "sine", force = 0.12, vers = null }) {
  const t = c.currentTime + debut;
  const o = c.createOscillator(), g = c.createGain();
  o.type = type;
  o.frequency.setValueAtTime(f, t);
  if (vers) o.frequency.exponentialRampToValueAtTime(vers, t + duree);
  const fort = Math.max(0.0002, force * volume());
  g.gain.setValueAtTime(0.0001, t);
  g.gain.exponentialRampToValueAtTime(fort, t + Math.min(0.03, duree / 3));
  g.gain.exponentialRampToValueAtTime(0.0001, t + duree);
  o.connect(g).connect(c.destination);
  o.start(t);
  o.stop(t + duree + 0.03);
}

const MOTIFS = {
  entrant: { duree: 0.55, notes: [{ f: 659, debut: 0, duree: 0.3 }, { f: 880, debut: 0.22, duree: 0.3 }], categorie: "appels" },
  // Le « tuut » d'un appel qui sonne : deux fréquences ensemble, douces, un peu plus graves que la sonnerie.
  sortant: { duree: 1.1, notes: [{ f: 440, debut: 0, duree: 1.0, force: 0.07 }, { f: 480, debut: 0, duree: 1.0, force: 0.07 }], categorie: "appels" },
  connecte: { duree: 0.5, notes: [{ f: 659, debut: 0, duree: 0.16 }, { f: 880, debut: 0.09, duree: 0.16 }, { f: 1318, debut: 0.18, duree: 0.28 }], categorie: "appels" },
  fin: { duree: 0.6, notes: [{ f: 494, debut: 0, duree: 0.18 }, { f: 392, debut: 0.14, duree: 0.18 }, { f: 294, debut: 0.28, duree: 0.3 }], categorie: "appels" },
  rejoindre: { duree: 0.45, notes: [{ f: 523, debut: 0, duree: 0.2, force: 0.14 }, { f: 784, debut: 0.11, duree: 0.3, force: 0.14 }], categorie: "vocal" },
  quitter: { duree: 0.45, notes: [{ f: 784, debut: 0, duree: 0.2, force: 0.12 }, { f: 523, debut: 0.11, duree: 0.3, force: 0.12 }], categorie: "vocal" },
  arrivee: { duree: 0.3, notes: [{ f: 698, debut: 0, duree: 0.22, force: 0.08 }], categorie: "vocal" },
  depart: { duree: 0.3, notes: [{ f: 466, debut: 0, duree: 0.22, force: 0.08 }], categorie: "vocal" },
  message: { duree: 0.25, notes: [{ f: 988, debut: 0, duree: 0.09, force: 0.09 }, { f: 1319, debut: 0.07, duree: 0.14, force: 0.09 }], categorie: "messages" },
};

/** Joue un son une fois. Renvoie sa durée (en secondes), ou 0 s'il n'a pas été joué. */
export function jouer(nom, { forcer = false } = {}) {
  const m = MOTIFS[nom];
  if (!m || (!forcer && !sonsPermis(m.categorie))) return 0;
  let c;
  try { c = contexte(); } catch { return 0; }
  for (const n of m.notes) note(c, n);
  return m.duree;
}

/** Joue un son en boucle (la sonnerie) ; renvoie la fonction qui l'arrête. */
export function boucle(nom, periodeMs) {
  if (!MOTIFS[nom] || !sonsPermis(MOTIFS[nom].categorie)) return () => {};
  jouer(nom);
  const id = setInterval(() => jouer(nom), periodeMs);
  return () => clearInterval(id);
}

let arretSonnerie = null;
export function arreterSonnerie() { arretSonnerie?.(); arretSonnerie = null; }

/** « entrant » : on t'appelle. « sortant » : tu appelles et ça sonne chez l'autre. */
export function sonnerie(sens) {
  arreterSonnerie();
  arretSonnerie = sens === "sortant" ? boucle("sortant", 3600) : boucle("entrant", 2200);
}
