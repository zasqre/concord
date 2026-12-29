// Appels vocaux et vidéo : salons vocaux d'une communauté, et appels directs entre deux personnes.
//
// Comment ça marche, en bref :
//  • La voix et la vidéo passent DIRECTEMENT d'une application à l'autre (WebRTC, chiffré par DTLS-SRTP).
//    Le serveur ne fait que la mise en relation (« signalisation ») : il ne les voit jamais.
//  • Dans un salon vocal, chacun se connecte à chacun (« maillage »). C'est simple et privé, mais cela
//    limite à quelques personnes (8 par défaut) : chaque personne envoie sa vidéo à toutes les autres.
//  • Négociation « parfaite » (perfect negotiation) : si deux offres se croisent, la personne « polie »
//    (celle dont l'identifiant est le plus petit) recule. Aucune course, aucun blocage.
//  • Tout ce qui arrive des autres (messages de signalisation, état de leur micro…) est vérifié avant usage.

import { $, el, avatar, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import { cmd, api, phrase } from "./reseau.js";
import { crochets } from "./chat.js";
import { prefs, enregistrerPrefs } from "./reglages.js";
import { confirmer, ouvrirModale } from "./modale.js";
import { contexteAudio, sonnerie, arreterSonnerie, jouer, modeAudioSysteme } from "./sons.js";
import { montrer as montrerPanneau } from "./telephone.js";
import { contraintesMicro, contraintesCamera, erreurMedia, medias } from "./peripheriques.js";
import { estIos } from "./plateforme.js";
import { enregistrementPossible, demarrerEnregistrement, garderEnregistrement } from "./enregistrement.js";

const { etat, PERMS } = D;
const SIGNAL_MAX = 15000; // le serveur refuse plus de 16 Kio
const DELAI_RECONNEXION_MS = 10000;
const DELAI_CONNEXION_MS = 25000; // au-delà, une connexion encore « en cours » est considérée comme échouée

/** @type {null | object} L'appel en cours (le même objet est dans etat.appel, pour salons.js). */
let appel = null;
let minuteurParole = 0;
let minuteurReseau = 0;
let minuteurAttente = 0;
let minuteurSonnerie = 0;

export const enAppel = () => appel !== null;

/** Les appels directs encore ouverts qui me concernent (d'après le serveur), que j'y sois ou non.
 *  appel_id → { appel_id, avec, avec_pseudo, etat, presents, finPerf (quand il se fermera, en temps local), entrant } */
export const ouverts = new Map();
/** Quelqu'un avec qui j'ai raccroché avant même de savoir quel était l'identifiant de l'appel : si le serveur
 *  l'a quand même créé, on le quitte dès qu'il nous le dit (sinon il restait ouvert « dans le vide »). */
const annules = new Map();
const DELAI_SONNERIE_MS = 45000;
const DELAI_RETOUR_MAX_MS = 60000; // hors connexion plus longtemps que ça : on se retire de l'appel (on pourra le rejoindre)

/** L'appel ouvert avec cette personne, si j'y suis absent (c'est lui qu'on peut rejoindre). */
export function appelARejoindre(uid) {
  for (const e of ouverts.values()) if (e.avec === uid && !(appel && appel.appelId === e.appel_id)) return e;
  return null;
}

/* =========================================================
   Petits outils
   ========================================================= */
const nom = (uid) => (uid === etat.moi?.id ? "Toi" : D.nomAffiche(uid, D.pseudoDe(uid)));

async function serveursIce() {
  try {
    const r = await api("GET", "/appel/ice");
    return Array.isArray(r?.serveurs) ? r.serveurs : [];
  } catch {
    return []; // sans STUN/TURN, les appels marchent sur un même réseau local, pas toujours à travers Internet
  }
}

/** Journal de mise au point : muet, sauf si on pose `window.__CONCORD_DEBUG__ = true` dans la console. */
const deboguer = (...a) => { if (window.__CONCORD_DEBUG__) console.debug("[appel]", ...a); };

const envoyerSignal = (uid, donnees) => {
  deboguer("envoie", donnees.k, donnees.d?.type ?? "", uid.slice(-4));
  return cmd("ws", { t: "signal", d: { a: uid, donnees } }).catch((e) => { deboguer("envoi raté", donnees.k, e?.message ?? e); });
};

/** Ce qu'un autre participant peut nous envoyer. Tout le reste est jeté. */
function signalValide(m) {
  if (!m || typeof m !== "object" || Array.isArray(m)) return false;
  if (m.k === "desc") {
    const d = m.d;
    return d && typeof d === "object" && (d.type === "offer" || d.type === "answer") && typeof d.sdp === "string" && d.sdp.length > 0 && d.sdp.length < SIGNAL_MAX;
  }
  if (m.k === "ice") return m.c === null || (m.c && typeof m.c === "object" && typeof m.c.candidate === "string" && m.c.candidate.length < 1000);
  if (m.k === "etat") return ["muet", "sourd", "camera", "ecran"].every((c) => typeof m[c] === "boolean");
  if (m.k === "enreg") return ["demande", "accepte", "refuse", "stop"].includes(m.a);
  return false;
}

/* =========================================================
   Connexions entre participants (une par personne)
   ========================================================= */
/** Qui lance la toute première offre ? Toujours la même personne des deux côtés : celle dont l'identifiant
 *  est le plus grand. L'autre (« polie ») attend l'offre et s'y raccorde : pas de double offre au départ,
 *  donc pas de connexion à moitié négociée. */
function creerPair(uid) {
  const pc = new RTCPeerConnection({ iceServers: appel.ice });
  const p = {
    uid, pc, polite: etat.moi.id < uid, faitOffre: false, ignorerOffre: false, enAttente: [], file: Promise.resolve(),
    audio: null, video: null, // les « emplacements » son et vidéo de cette liaison, posés ci-dessous ou à la réception de l'offre
    fluxAudio: new MediaStream(), fluxVideo: new MediaStream(), elAudio: null,
    dist: { muet: false, sourd: false, camera: false, ecran: false },
    etatLien: "connexion", essais: 0, delai: 0,
  };
  appel.pairs.set(uid, p);
  // Si la connexion n'aboutit pas, on le dit au lieu d'afficher « connecté » ou d'attendre sans fin.
  p.delai = setTimeout(() => {
    if (appel?.pairs.get(uid) === p && p.etatLien === "connexion") { p.etatLien = "echec"; majTuile(uid); majBarre(); }
  }, DELAI_CONNEXION_MS);
  if (!p.polite) {
    p.audio = pc.addTransceiver("audio", { direction: "sendrecv" });
    p.video = pc.addTransceiver("video", { direction: "sendrecv" });
    brancherPistes(p);
  }

  pc.onicecandidate = ({ candidate }) => { if (candidate) envoyerSignal(uid, { k: "ice", c: candidate.toJSON() }); };
  pc.onnegotiationneeded = async () => {
    try {
      p.faitOffre = true;
      await pc.setLocalDescription();
      envoyerSignal(uid, { k: "desc", d: { type: pc.localDescription.type, sdp: pc.localDescription.sdp } });
    } catch (e) {
      console.warn("négociation :", e);
    } finally {
      p.faitOffre = false;
    }
  };
  pc.ontrack = ({ track }) => {
    if (track.kind === "audio") {
      p.fluxAudio.getTracks().forEach((t) => p.fluxAudio.removeTrack(t));
      p.fluxAudio.addTrack(track);
      brancherAudio(p);
      surveiller(uid, p.fluxAudio);
    } else {
      p.fluxVideo.getTracks().forEach((t) => p.fluxVideo.removeTrack(t));
      p.fluxVideo.addTrack(track);
    }
    majTuile(uid);
  };
  pc.onconnectionstatechange = () => {
    const s = pc.connectionState;
    if (s === "connected") { p.etatLien = "ok"; p.essais = 0; clearTimeout(p.delai); }
    else if (s === "disconnected") p.etatLien = "coupure";
    else if (s === "failed") {
      // Une seule tentative de rétablissement (nouveau tour d'ICE), puis on dit la vérité.
      if (p.essais < 1) { p.essais++; p.etatLien = "coupure"; try { pc.restartIce(); } catch { /* fermé */ } }
      else { p.etatLien = "echec"; }
    }
    majTuile(uid);
    majBarre();
  };
  return p;
}

/** Met dans les emplacements de cette liaison ce qu'on envoie en ce moment (micro, caméra ou écran). */
function brancherPistes(p) {
  p.audio?.sender.replaceTrack(appel.micro?.getAudioTracks()[0] ?? null).catch(() => {});
  p.video?.sender.replaceTrack(pisteVideo()).catch(() => {});
}

/** Côté « poli » : après avoir reçu l'offre, on reprend à notre compte les emplacements créés par l'autre. */
function adopterEmplacements(p) {
  for (const t of p.pc.getTransceivers()) {
    const genre = t.receiver.track.kind;
    if (genre === "audio" && !p.audio) p.audio = t;
    else if (genre === "video" && !p.video) p.video = t;
  }
  for (const t of [p.audio, p.video]) if (t && t.direction !== "sendrecv") t.direction = "sendrecv";
  brancherPistes(p);
}

function brancherAudio(p) {
  if (!p.elAudio) {
    p.elAudio = el("audio", { autoplay: true });
    p.elAudio.setAttribute("data-uid", p.uid);
    $("#medias").append(p.elAudio);
  }
  p.elAudio.srcObject = p.fluxAudio;
  p.elAudio.muted = appel.sourd;
  if (prefs.audio.sortie && typeof p.elAudio.setSinkId === "function") p.elAudio.setSinkId(prefs.audio.sortie).catch(() => {});
  p.elAudio.play?.().catch(() => {});
}

function fermerPair(uid) {
  const p = appel?.pairs.get(uid);
  if (!p) return;
  appel.pairs.delete(uid);
  clearTimeout(p.delai);
  p.pc.onicecandidate = p.pc.onnegotiationneeded = p.pc.ontrack = p.pc.onconnectionstatechange = null;
  try { p.pc.close(); } catch { /* déjà fermé */ }
  p.elAudio?.remove();
  appel.analyseurs.delete(uid);
  appel.tuiles.get(uid)?.racine.remove();
  appel.tuiles.delete(uid);
}

/** Les signaux d'une même personne sont traités UN PAR UN, dans l'ordre d'arrivée. Sinon une offre qui
 *  suit de près une réponse serait jugée « en collision » alors que la réponse n'est pas encore appliquée,
 *  et elle serait jetée : la connexion resterait à moitié négociée (son à sens unique). */
function recevoirSignal({ de, donnees }) {
  if (!appel || !signalValide(donnees)) { deboguer("signal jeté (pas d'appel ou invalide)", donnees?.k); return; }
  // On n'accepte des signaux que de personnes avec qui on est réellement en appel.
  let p = appel.pairs.get(de);
  if (!p) {
    if (!pairesAttendues().includes(de)) { deboguer("signal jeté : personne pas (encore) attendue", donnees.k, de.slice(-4)); return; }
    p = creerPair(de);
  }
  const pair = p;
  pair.file = pair.file.then(() => traiterSignal(pair, de, donnees)).catch((e) => console.warn("signal :", e));
}

async function traiterSignal(p, de, donnees) {
  if (!appel || appel.pairs.get(de) !== p) return; // la connexion a été fermée entre-temps
  const pc = p.pc;
  deboguer("traite", donnees.k, donnees.d?.type ?? "", de.slice(-4), "état", pc.signalingState);
  try {
    if (donnees.k === "desc") {
      const d = donnees.d;
      const collision = d.type === "offer" && (p.faitOffre || pc.signalingState !== "stable");
      p.ignorerOffre = !p.polite && collision;
      if (p.ignorerOffre) { deboguer("offre ignorée (collision, je suis l'impoli)"); return; }
      await pc.setRemoteDescription({ type: d.type, sdp: d.sdp });
      if (d.type === "offer" && (!p.audio || !p.video)) adopterEmplacements(p);
      for (const c of p.enAttente.splice(0)) await pc.addIceCandidate(c).catch(() => {});
      if (d.type === "offer") {
        await pc.setLocalDescription();
        envoyerSignal(de, { k: "desc", d: { type: pc.localDescription.type, sdp: pc.localDescription.sdp } });
      }
    } else if (donnees.k === "ice") {
      if (!donnees.c) return;
      if (!pc.remoteDescription) p.enAttente.push(donnees.c);
      else await pc.addIceCandidate(donnees.c).catch((e) => { if (!p.ignorerOffre) console.warn("candidat ICE :", e); });
    } else if (donnees.k === "etat" && appel.genre === "mp") {
      p.dist = { muet: donnees.muet, sourd: donnees.sourd, camera: donnees.camera, ecran: donnees.ecran };
      majTuile(de);
    } else if (donnees.k === "enreg" && appel.genre === "mp" && de === appel.avec) {
      surEnregistrement(donnees.a);
    }
  } catch (e) {
    console.warn("signal :", e);
  }
}

/** Qui est censé être connecté avec moi ? */
function pairesAttendues() {
  if (!appel) return [];
  if (appel.genre === "mp") return appel.avec && appel.enCours ? [appel.avec] : [];
  return (etat.voix.get(appel.salonId) ?? []).map((x) => x.utilisateur_id).filter((id) => id !== etat.moi.id);
}

/* =========================================================
   Micro, caméra, écran
   ========================================================= */
const pisteVideo = () => appel?.ecranFlux?.getVideoTracks()[0] ?? appel?.cameraFlux?.getVideoTracks()[0] ?? null;

function appliquerPisteVideo() {
  const t = pisteVideo();
  appel.pairs.forEach((p) => p.video?.sender.replaceTrack(t).catch(() => {}));
}

function miseAJourMicro() {
  const piste = appel.micro?.getAudioTracks()[0];
  if (piste) piste.enabled = !appel.muet && !appel.mueteForce && !appel.sourd;
}

async function diffuserEtat() {
  if (!appel) return;
  const e = { muet: appel.muet || appel.sourd, sourd: appel.sourd, camera: Boolean(appel.cameraFlux), ecran: Boolean(appel.ecranFlux) };
  if (appel.genre === "salon") cmd("ws", { t: "voix_etat", d: { ...e, main: Boolean(appel.main) } }).catch(() => {});
  else appel.pairs.forEach((p, uid) => envoyerSignal(uid, { k: "etat", ...e }));
}

async function basculerMicro() {
  if (!appel || appel.mueteForce) return;
  if (!appel.micro) { toast("Pas de micro : choisis-en un dans Réglages › Audio et vidéo."); return; }
  appel.muet = !appel.muet;
  if (!appel.muet && appel.sourd) appel.sourd = false; // reparler = réécouter
  appliquerSourd();
  miseAJourMicro();
  diffuserEtat();
  majControles();
  majTuile(etat.moi.id);
}

function appliquerSourd() {
  appel.pairs.forEach((p) => { if (p.elAudio) p.elAudio.muted = appel.sourd; });
}

async function basculerSourd() {
  if (!appel) return;
  appel.sourd = !appel.sourd;
  appliquerSourd();
  miseAJourMicro();
  diffuserEtat();
  majControles();
  majTuile(etat.moi.id);
}

async function basculerCamera() {
  if (!appel) return;
  if (appel.cameraFlux) {
    arreterFlux(appel.cameraFlux);
    appel.cameraFlux = null;
  } else {
    try {
      appel.cameraFlux = await navigator.mediaDevices.getUserMedia({ video: contraintesCamera() });
      appel.cameraFlux.getVideoTracks()[0].addEventListener("ended", () => { if (appel?.cameraFlux) basculerCamera(); });
    } catch (e) {
      toast(erreurMedia(e, "la caméra"));
      return;
    }
  }
  appliquerPisteVideo();
  diffuserEtat();
  majControles();
  majTuile(etat.moi.id);
}

async function basculerEcran() {
  if (!appel) return;
  if (appel.ecranFlux) {
    arreterFlux(appel.ecranFlux);
    appel.ecranFlux = null;
  } else {
    if (!navigator.mediaDevices?.getDisplayMedia) {
      toast(estIos
        ? "Partager l'écran de l'iPhone n'est pas possible pour le moment : iOS ne le permet pas à une appli comme celle-ci. Tu vois en revanche l'écran partagé par les autres."
        : "Le partage d'écran n'est pas disponible sur ce système.");
      return;
    }
    try {
      appel.ecranFlux = await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: { ideal: 30 } }, audio: false });
      // Le système peut arrêter le partage (bouton « Arrêter » du Mac) : on suit.
      appel.ecranFlux.getVideoTracks()[0].addEventListener("ended", () => { if (appel?.ecranFlux) basculerEcran(); });
    } catch (e) {
      if (e?.name !== "NotAllowedError" || !/dismiss|cancel/i.test(String(e.message))) toast(erreurMedia(e, "le partage d'écran"));
      return;
    }
  }
  appliquerPisteVideo();
  diffuserEtat();
  majControles();
  majTuile(etat.moi.id);
}

const arreterFlux = (f) => f?.getTracks().forEach((t) => t.stop());

/* =========================================================
   Main levée (salon vocal), réduction du bruit
   ========================================================= */
function basculerMain() {
  if (!appel || appel.genre !== "salon") return;
  appel.main = !appel.main;
  diffuserEtat();
  majControles();
  majTuile(etat.moi.id);
  toast(appel.main ? "Main levée : les autres le voient." : "Main baissée.");
}

/** Allume ou coupe la réduction du bruit, tout de suite (sans quitter l'appel) et pour les prochains appels. */
async function basculerBruit() {
  prefs.audio.bruit = !prefs.audio.bruit;
  enregistrerPrefs();
  const piste = appel?.micro?.getAudioTracks()[0];
  if (piste?.applyConstraints) {
    try { await piste.applyConstraints({ noiseSuppression: prefs.audio.bruit, echoCancellation: true, autoGainControl: true }); }
    catch { /* ce micro ne sait pas le changer en direct : ce sera pris en compte à l'appel suivant */ }
  }
  majControles();
  toast(prefs.audio.bruit ? "Réduction du bruit activée." : "Réduction du bruit coupée.");
}

/* =========================================================
   Enregistrer un appel direct (avec l'accord de l'autre personne)
   =========================================================
   La demande, l'accord, le refus et l'arrêt passent par le canal de coordination de l'appel (jamais par le serveur).
   Seul le son est enregistré, sur l'appareil de la personne qui a demandé. Tant que ça enregistre, un bandeau rouge reste
   affiché chez les DEUX personnes, et chacune peut l'arrêter quand elle veut (retirer son accord). */
const DELAI_DEMANDE_ENREG_MS = 60_000;

function majBandeauEnreg() {
  const e = appel?.enreg;
  const actif = e?.etat === "en-cours";
  const b = $("#appel-enreg-bandeau");
  if (b) {
    b.hidden = !actif;
    if (actif) {
      $("#appel-enreg-texte").textContent = e.moi ? "Tu enregistres cet appel (le son seulement)." : `${nom(appel.avec)} enregistre cet appel (le son seulement).`;
      $("#appel-enreg-stop").textContent = e.moi ? "Arrêter" : "Retirer mon accord";
    }
  }
  $("#barre-vocale")?.classList.toggle("enregistre", actif);
  if (appel) majBarre();
}

function oublierDemandeEnreg(a) {
  clearTimeout(a.enreg?.delai);
  a.enreg?.modale?.fermer({ force: true });
}

async function basculerEnregistrement() {
  if (!appel || appel.genre !== "mp") return;
  const e = appel.enreg?.etat;
  if (e === "en-cours") return arreterEnregistrement(true);
  if (e === "demande-envoyee") {
    oublierDemandeEnreg(appel);
    appel.enreg = null;
    envoyerSignal(appel.avec, { k: "enreg", a: "stop" });
    majControles();
    return;
  }
  if (e) return;
  if (!appel.autrePresent) { toast("Attends que l'autre personne soit dans l'appel."); return; }
  const a = appel;
  const ok = await confirmer({
    titre: "Enregistrer cet appel ?",
    texte: `${nom(a.avec)} doit d'abord accepter. Seul le son est enregistré, et le fichier reste sur ton appareil (dossier Téléchargements). Un bandeau rouge reste affiché chez vous deux tant que ça enregistre, et chacun peut l'arrêter à tout moment. Préviens aussi les personnes présentes à côté de toi.`,
    ok: "Demander l'accord",
  });
  if (!ok || appel !== a || a.enreg || !a.autrePresent) return;
  a.enreg = { etat: "demande-envoyee", delai: setTimeout(() => {
    if (appel !== a || a.enreg?.etat !== "demande-envoyee") return;
    a.enreg = null;
    envoyerSignal(a.avec, { k: "enreg", a: "stop" });
    majControles();
    toast(`${nom(a.avec)} n'a pas répondu : pas d'enregistrement.`);
  }, DELAI_DEMANDE_ENREG_MS) };
  envoyerSignal(a.avec, { k: "enreg", a: "demande" });
  majControles();
  toast(`Demande envoyée à ${nom(a.avec)}.`);
}

/** Ce que l'autre personne nous dit au sujet de l'enregistrement. */
function surEnregistrement(a) {
  if (!appel || appel.genre !== "mp") return;
  const e = appel.enreg;
  const avec = appel.avec;
  if (a === "demande") {
    if (e) { envoyerSignal(avec, { k: "enreg", a: "refuse" }); return; } // déjà une demande ou un enregistrement en cours
    const courant = appel;
    courant.enreg = { etat: "demande-recue" };
    let repondu = false;
    const repondre = (accepte) => {
      if (repondu) return;
      repondu = true;
      if (appel !== courant || courant.enreg?.etat !== "demande-recue") return;
      if (accepte) {
        courant.enreg = { etat: "en-cours", moi: false };
        envoyerSignal(avec, { k: "enreg", a: "accepte" });
        toast("Tu as accepté : un bandeau rouge reste affiché pendant l'enregistrement.");
      } else {
        courant.enreg = null;
        envoyerSignal(avec, { k: "enreg", a: "refuse" });
      }
      majControles();
    };
    ouvrirModale({
      titre: `${nom(avec)} veut enregistrer l'appel`, classe: "modale-accueil", verrouillee: true,
      contenu(corps, m) {
        courant.enreg.modale = m;
        corps.append(
          el("p", { classe: "modale-texte", texte: "Seul le son serait enregistré, sur son appareil. Un bandeau rouge reste affiché chez vous deux, et tu peux retirer ton accord à tout moment." }),
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", id: "enreg-refuser", texte: "Refuser", onClick: () => { repondre(false); m.fermer({ force: true }); } }),
            el("button", { type: "button", classe: "bouton", id: "enreg-accepter", texte: "Accepter", onClick: () => { repondre(true); m.fermer({ force: true }); } })));
      },
      surFermeture: () => repondre(false),
    });
    majControles();
  } else if (a === "accepte" && e?.etat === "demande-envoyee") {
    clearTimeout(e.delai);
    const p = appel.pairs.get(avec);
    try {
      const rec = demarrerEnregistrement([appel.micro, p?.fluxAudio]);
      appel.enreg = { etat: "en-cours", moi: true, rec };
      toast("Enregistrement démarré.");
    } catch (err) {
      appel.enreg = null;
      envoyerSignal(avec, { k: "enreg", a: "stop" });
      toast("Impossible de démarrer l'enregistrement sur cet appareil.");
    }
    majControles();
  } else if (a === "refuse" && e?.etat === "demande-envoyee") {
    clearTimeout(e.delai);
    appel.enreg = null;
    toast(`${nom(avec)} a refusé l'enregistrement.`);
    majControles();
  } else if (a === "stop") {
    if (e?.etat === "demande-recue") { const m = e.modale; appel.enreg = null; m?.fermer({ force: true }); majControles(); }
    else if (e?.etat === "en-cours") {
      if (e.moi) { toast(`${nom(avec)} a retiré son accord : l'enregistrement s'arrête.`); finirEnregistrement(appel, false); }
      else { appel.enreg = null; toast("L'enregistrement est arrêté."); majControles(); }
    }
  }
}

/** Arrête l'enregistrement en cours (que je fasse l'enregistrement ou non) et le dit à l'autre. */
function arreterEnregistrement(prevenir) {
  if (appel?.enreg?.etat === "en-cours") finirEnregistrement(appel, prevenir);
}

/** Termine l'enregistrement de l'appel `a` ; si c'est moi qui enregistrais, le fichier est gardé dans « Téléchargements ». */
async function finirEnregistrement(a, prevenir) {
  const e = a.enreg;
  if (!e) return;
  oublierDemandeEnreg(a);
  a.enreg = null;
  if (appel === a) { majControles(); }
  if (prevenir && e.etat === "en-cours") envoyerSignal(a.avec, { k: "enreg", a: "stop" });
  if (e.etat !== "en-cours" || !e.moi || !e.rec) return;
  const blob = await e.rec.arreter();
  if (!blob) { toast("L'enregistrement était vide : rien n'a été gardé."); return; }
  try {
    const chemin = await garderEnregistrement(blob, nom(a.avec), e.rec.type);
    toast(`Enregistrement gardé : ${chemin}`, 9000);
  } catch (err) {
    toast(`L'enregistrement n'a pas pu être gardé : ${phrase(err)}`, 9000);
  }
}

async function ouvrirMicro() {
  if (!medias()) throw Object.assign(new Error("indisponible"), { name: "NotFoundError" });
  return navigator.mediaDevices.getUserMedia({ audio: contraintesMicro() });
}

/* =========================================================
   Qui parle ?
   ========================================================= */
function surveiller(uid, flux) {
  try {
    const ctx = contexteAudio();
    const an = ctx.createAnalyser();
    an.fftSize = 512;
    const src = ctx.createMediaStreamSource(flux);
    src.connect(an);
    appel.analyseurs.set(uid, { an, src, donnees: new Uint8Array(an.fftSize), parle: false, depuis: 0 });
  } catch { /* pas d'indicateur, tant pis */ }
}

function boucleParole() {
  clearInterval(minuteurParole);
  minuteurParole = setInterval(() => {
    if (!appel) return;
    const maintenant = performance.now();
    appel.analyseurs.forEach((a, uid) => {
      a.an.getByteTimeDomainData(a.donnees);
      let max = 0;
      for (const v of a.donnees) max = Math.max(max, Math.abs(v - 128));
      const actif = max > 9 && !tuileMuette(uid);
      if (actif) a.depuis = maintenant;
      const parle = actif || maintenant - a.depuis < 350; // un petit maintien évite le clignotement
      if (parle !== a.parle) { a.parle = parle; appel.tuiles.get(uid)?.racine.classList.toggle("parle", parle); }
    });
  }, 120);
}

function tuileMuette(uid) {
  if (uid === etat.moi.id) return appel.muet || appel.sourd || appel.mueteForce || !appel.micro;
  const x = infoParticipant(uid);
  return x.muet || x.sourd || x.muet_force;
}

/* =========================================================
   Affichage : la grille de l'appel
   ========================================================= */
/** Ce que l'on sait de quelqu'un : par le serveur (salon) ou par ses signaux (appel direct). */
function infoParticipant(uid) {
  if (uid === etat.moi.id) {
    return { muet: appel.muet || appel.sourd || !appel.micro, sourd: appel.sourd, camera: Boolean(appel.cameraFlux), ecran: Boolean(appel.ecranFlux), muet_force: appel.mueteForce, main: Boolean(appel.main) };
  }
  if (appel.genre === "salon") {
    const x = (etat.voix.get(appel.salonId) ?? []).find((p) => p.utilisateur_id === uid);
    return { muet: Boolean(x?.muet), sourd: Boolean(x?.sourd), camera: Boolean(x?.camera), ecran: Boolean(x?.ecran), muet_force: Boolean(x?.muet_force), main: Boolean(x?.main_levee) };
  }
  const d = appel.pairs.get(uid)?.dist ?? {};
  return { muet: Boolean(d.muet), sourd: Boolean(d.sourd), camera: Boolean(d.camera), ecran: Boolean(d.ecran), muet_force: false, main: false };
}

function creerTuile(uid) {
  const video = el("video", { classe: "camera" });
  video.autoplay = true; video.playsInline = true; video.muted = true;
  const racine = el("div", { classe: "tuile" + (uid === etat.moi.id ? " moi" : ""), "data-uid": uid, role: "group" });
  const t = { racine, video, avatar: null, nom: el("span"), icones: el("span", { classe: "tuile-icones" }), etat: el("span", { classe: "tuile-etat", hidden: true }), pseudo: "" };
  racine.append(video, el("div", { classe: "tuile-nom" }, t.nom, t.icones), t.etat);
  appel.tuiles.set(uid, t);
  $("#appel .appel-grille")?.append(racine);
  return t;
}

function majTuile(uid) {
  if (!appel || !appel.tuiles) return;
  const moi = uid === etat.moi.id;
  if (!moi && !appel.pairs.has(uid) && !pairesAttendues().includes(uid)) return;
  const t = appel.tuiles.get(uid) ?? creerTuile(uid);
  const x = infoParticipant(uid);
  const p = appel.pairs.get(uid);
  const pseudo = moi ? etat.moi.pseudo : D.pseudoDe(uid);
  const video = x.ecran || x.camera;
  // La vidéo : la nôtre vient de nos pistes, celle des autres de la connexion.
  const flux = moi ? new MediaStream(pisteVideo() ? [pisteVideo()] : []) : p?.fluxVideo;
  if (t.video.srcObject !== (moi ? t.fluxMoi : flux) || (moi && t.pisteMoi !== pisteVideo())) {
    t.video.srcObject = flux ?? null;
    if (moi) { t.fluxMoi = flux; t.pisteMoi = pisteVideo(); }
  }
  t.video.hidden = !video || !t.video.srcObject;
  t.video.className = x.ecran ? "ecran" : "camera";
  t.video.play?.().catch(() => {});
  if (!t.avatar || t.pseudo !== pseudo) {
    t.avatar?.remove();
    t.avatar = avatar(pseudo, 0, uid);
    t.racine.prepend(t.avatar);
    t.pseudo = pseudo;
  }
  t.avatar.hidden = video && !t.video.hidden;
  t.nom.textContent = `${nom(uid)}${x.ecran ? " · écran" : ""}`;
  t.icones.replaceChildren(
    ...(x.main ? [Object.assign(iconeEl("main"), { title: "Main levée" })] : []),
    ...(x.sourd ? [iconeEl("casque_barre")] : x.muet || x.muet_force ? [iconeEl("micro_barre")] : []));
  t.racine.classList.toggle("main-levee", x.main);
  const texte = x.muet_force ? "Micro coupé par la modération" : p?.etatLien === "echec" ? "Connexion impossible" : p?.etatLien === "coupure" ? "Reconnexion…" : "";
  t.etat.textContent = texte;
  t.etat.hidden = !texte;
  t.racine.setAttribute("aria-label", `${nom(uid)}${x.main ? ", main levée" : ""}${x.muet ? ", micro coupé" : ""}${x.camera ? ", caméra active" : ""}${x.ecran ? ", partage son écran" : ""}`);
  if (appel.analyseurs.get(uid) && tuileMuette(uid)) t.racine.classList.remove("parle");
}

function majGrille() {
  if (!appel) return;
  const voulus = new Set([etat.moi.id, ...pairesAttendues()]);
  for (const uid of [...appel.tuiles.keys()]) if (!voulus.has(uid)) { appel.tuiles.get(uid).racine.remove(); appel.tuiles.delete(uid); }
  voulus.forEach(majTuile);
  const grille = $("#appel .appel-grille");
  if (grille) grille.dataset.n = String(Math.min(voulus.size, 9));
}

function majControles() {
  const c = $("#appel .appel-controles");
  if (!c || !appel) return;
  const x = infoParticipant(etat.moi.id);
  const regler = (id, actif, titre, desactive = false) => {
    const b = $(id, c);
    if (!b) return;
    b.setAttribute("aria-pressed", String(actif));
    b.setAttribute("aria-label", titre);
    b.title = titre;
    b.disabled = desactive;
  };
  regler("#appel-micro", appel.muet || appel.mueteForce || !appel.micro, appel.mueteForce ? "Micro coupé par la modération" : appel.muet || !appel.micro ? "Réactiver le micro" : "Couper le micro", appel.mueteForce);
  const icoMicro = $("#appel-micro .ico", c);
  if (icoMicro) icoMicro.replaceWith(iconeEl(appel.muet || appel.mueteForce || !appel.micro ? "micro_barre" : "micro"));
  regler("#appel-casque", appel.sourd, appel.sourd ? "Réactiver le son" : "Rendre sourd (couper le son)");
  const icoCasque = $("#appel-casque .ico", c);
  if (icoCasque) icoCasque.replaceWith(iconeEl(appel.sourd ? "casque_barre" : "casque"));
  const droitsSalon = appel.genre === "salon" ? D.trouverSalon(appel.salonId)?.mes_permissions ?? 0 : null;
  regler("#appel-camera", x.camera, x.camera ? "Éteindre la caméra" : "Activer la caméra", droitsSalon !== null && !D.peut(droitsSalon, PERMS.VIDEO));
  const icoCam = $("#appel-camera .ico", c);
  if (icoCam) icoCam.replaceWith(iconeEl(x.camera ? "camera" : "camera_barre"));
  const ecranPossible = Boolean(navigator.mediaDevices?.getDisplayMedia);
  regler("#appel-ecran", x.ecran, x.ecran ? "Arrêter le partage d'écran" : ecranPossible ? "Partager mon écran" : "Partager mon écran (indisponible sur ce téléphone)", droitsSalon !== null && !D.peut(droitsSalon, PERMS.PARTAGE_ECRAN));
  $("#appel-ecran", c)?.classList.toggle("indisponible", !ecranPossible);
  regler("#appel-main", x.main, x.main ? "Baisser la main" : "Lever la main pour demander la parole");
  regler("#appel-bruit", prefs.audio.bruit, prefs.audio.bruit ? "Réduction du bruit : activée (cliquer pour la couper)" : "Réduction du bruit : coupée (cliquer pour l'activer)");
  const e = appel.enreg?.etat;
  regler("#appel-enreg", e === "en-cours" || e === "demande-envoyee", e === "en-cours" ? "Arrêter l'enregistrement" : e === "demande-envoyee" ? "Annuler la demande d'enregistrement" : "Enregistrer l'appel (avec l'accord de l'autre personne)", e === "demande-recue");
  majBandeauEnreg();
}

/** Ce qu'on dit pendant qu'on est seul dans un appel direct. */
function libelleAttente() {
  const a = appel;
  if (a.dejaEuQuelquun) return `${nom(a.avec)} a quitté l'appel.`;
  if (a.horsLigne) return "Cette personne n'est pas connectée : l'appel reste ouvert, elle le verra dès qu'elle ouvrira Concord.";
  if (performance.now() - a.debut > DELAI_SONNERIE_MS) return "Pas de réponse pour l'instant. L'appel reste ouvert.";
  return a.etat === "connexion" ? "Connexion…" : "Ça sonne…";
}

const mmss = (ms) => { const t = Math.max(0, Math.ceil(ms / 1000)); return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`; };

/** « L'appel se ferme dans 4:32 » tant qu'on est seul. */
function texteCompte() {
  return appel?.finPerf != null && !appel.autrePresent ? `L'appel se ferme dans ${mmss(appel.finPerf - performance.now())}` : "";
}

/** Une fois par seconde, pendant l'attente : le compte à rebours, et la fin de la sonnerie après 45 s. */
function majAttente() {
  if (!appel || appel.genre !== "mp") return;
  if (!appel.autrePresent && performance.now() - appel.debut > DELAI_SONNERIE_MS) arreterSonnerie();
  if (appel.enreg && !appel.autrePresent) finirEnregistrement(appel, true); // l'autre est parti : plus d'enregistrement
  const t = $("#appel-attente-texte"), c = $("#appel-compte");
  if (t) t.textContent = libelleAttente();
  if (c) c.textContent = texteCompte();
  const sous = $("#appel .appel-tete .doux");
  if (sous && !appel.autrePresent) sous.textContent = libelleAttente();
  majBarre();
}

function titreAppel() {
  if (appel.genre === "mp") return { titre: `Appel avec ${nom(appel.avec)}`, sous: appel.autrePresent ? "" : libelleAttente() };
  const s = D.trouverSalon(appel.salonId), c = D.communauteDuSalon(appel.salonId);
  return { titre: s ? s.nom : "Salon vocal", sous: c?.nom ?? "" };
}

function majBarre() {
  const b = $("#barre-vocale");
  b.hidden = !appel;
  if (!appel) return;
  const { titre } = titreAppel();
  const lien = [...appel.pairs.values()];
  const seul = appel.genre === "mp" && !appel.autrePresent;
  const compte = seul && appel.finPerf != null ? ` · ${mmss(appel.finPerf - performance.now())}` : "";
  const probleme = seul
    ? (appel.dejaEuQuelquun ? "En attente de retour" : appel.horsLigne ? "Pas connecté·e" : performance.now() - appel.debut > DELAI_SONNERIE_MS ? "Sans réponse" : "Ça sonne…") + compte
    : lien.some((p) => p.etatLien === "echec") ? "Connexion impossible" : lien.some((p) => p.etatLien === "coupure") ? "Reconnexion…" : lien.some((p) => p.etatLien === "connexion") ? "Connexion…" : appel.etat === "en-cours" ? "Connecté" : appel.etat === "sonne-sortant" ? "Ça sonne…" : "Connexion…";
  $("#barre-vocale-titre").textContent = appel.genre === "mp" ? `Appel : ${nom(appel.avec)}` : probleme === "Connecté" ? "Vocal connecté" : probleme;
  $("#barre-vocale-sous").textContent = (appel.genre === "mp" ? probleme : `${titre} · ${D.communauteDuSalon(appel.salonId)?.nom ?? ""}`) + (appel.enreg?.etat === "en-cours" ? " · ● Enregistrement" : "");
  $("#barre-vocale").dataset.etat = probleme === "Connecté" ? "ok" : probleme === "Connexion impossible" ? "echec" : "attente";
  $("#barre-vocale-quitter").title = $("#barre-vocale-quitter").ariaLabel = "Quitter l'appel";
}

function dessinerAppel() {
  const zone = $("#appel");
  if (!appel) { zone.hidden = true; zone.replaceChildren(); return; }
  const { titre, sous } = titreAppel();
  const bouton = (id, icone, onClick, classe = "") => el("button", { type: "button", id, classe: `bouton-rond ${classe}`.trim(), onClick }, iconeEl(icone));
  const attente = appel.genre === "mp" && !appel.autrePresent;
  zone.replaceChildren(
    el("header", { classe: "appel-tete" },
      el("div", {}, el("h2", { texte: titre }), el("p", { classe: "doux", texte: sous })),
      el("button", { type: "button", classe: "bouton-rond", id: "appel-reduire", title: "Revenir aux messages", "aria-label": "Revenir aux messages", onClick: masquerAppel }, iconeEl("reduire"))),
    el("div", { classe: "appel-enreg-bandeau", id: "appel-enreg-bandeau", role: "status", hidden: true },
      el("span", { classe: "appel-enreg-point", "aria-hidden": "true" }), el("span", { id: "appel-enreg-texte" }),
      el("button", { type: "button", classe: "bouton petit secondaire", id: "appel-enreg-stop", onClick: () => arreterEnregistrement(true), texte: "Arrêter" })),
    el("div", { classe: "appel-grille" },
      attente ? el("div", { classe: "appel-attente" }, avatar(nom(appel.avec) === "Toi" ? "?" : D.pseudoDe(appel.avec), 0, appel.avec), el("strong", { texte: D.nomAffiche(appel.avec, D.pseudoDe(appel.avec)) }), el("span", { classe: "doux", id: "appel-attente-texte", texte: libelleAttente() }), el("span", { classe: "appel-compte", id: "appel-compte", texte: texteCompte() })) : null),
    el("div", { classe: "appel-controles" },
      bouton("appel-micro", "micro", basculerMicro),
      bouton("appel-casque", "casque", basculerSourd),
      bouton("appel-camera", "camera_barre", basculerCamera),
      bouton("appel-ecran", "ecran", basculerEcran),
      appel.genre === "salon" ? bouton("appel-main", "main", basculerMain) : null,
      bouton("appel-bruit", "etincelle", basculerBruit),
      appel.genre === "mp" && enregistrementPossible() ? bouton("appel-enreg", "enregistrer", basculerEnregistrement) : null,
      bouton("appel-raccrocher", "raccrocher", () => terminer(), "raccrocher")));
  const rac = $("#appel-raccrocher");
  if (rac) rac.title = rac.ariaLabel = appel.genre === "mp" ? "Quitter l'appel" : "Quitter le salon vocal";
  appel.tuiles = new Map();
  zone.hidden = false;
  majGrille();
  majControles();
  majBarre();
}

export function afficherAppel() {
  if (!appel) return;
  dessinerAppel();
  $("#appel").hidden = false;
  montrerPanneau("conversation"); // téléphone : l'appel s'affiche dans le panneau de droite
}

function masquerAppel() {
  $("#appel").hidden = true;
}

/* =========================================================
   Démarrer et finir
   ========================================================= */
function nouvelAppel(genre, extra) {
  appel = {
    genre, etat: "connexion", ice: [], pairs: new Map(), tuiles: new Map(), analyseurs: new Map(),
    micro: null, cameraFlux: null, ecranFlux: null, muet: Boolean(prefs.audio.microCoupe), sourd: false, mueteForce: false,
    dansListe: false, enCours: false, autrePresent: false, dejaEuQuelquun: false, horsLigne: false, finPerf: null, debut: performance.now(), ...extra,
  };
  etat.appel = appel;
  modeAudioSysteme("play-and-record"); // iPhone : conversation (micro + haut-parleur), pas simple lecture
  boucleParole();
  clearInterval(minuteurAttente);
  if (genre === "mp") minuteurAttente = setInterval(majAttente, 1000);
  D.notifier("appel");
}

/** Termine tout, localement. `prevenir` : dire au serveur qu'on part. */
function nettoyer({ prevenir = true, message = "" } = {}) {
  if (!appel) return;
  const a = appel;
  arreterSonnerie();
  jouer(a.genre === "salon" ? "quitter" : "fin");
  clearInterval(minuteurParole);
  clearInterval(minuteurAttente);
  clearTimeout(minuteurReseau);
  modeAudioSysteme("playback");
  if (a.enreg) finirEnregistrement(a, prevenir); // garde le fichier (ou retire la demande) ; l'autre personne est prévenue
  if (prevenir) {
    if (a.genre === "salon") cmd("ws", { t: "voix_quitter" }).catch(() => {});
    else if (a.appelId) cmd("ws", { t: "appel_terminer", d: { appel_id: a.appelId } }).catch(() => {});
    // On a raccroché avant que le serveur nous donne l'identifiant de l'appel : on le quittera dès qu'il l'annonce.
    else annules.set(a.avec, Date.now());
  } else if (a.appelId) { ouverts.delete(a.appelId); D.notifier("appels-ouverts"); }
  for (const uid of [...a.pairs.keys()]) fermerPair(uid);
  arreterFlux(a.micro); arreterFlux(a.cameraFlux); arreterFlux(a.ecranFlux);
  appel = null;
  etat.appel = null;
  $("#medias").replaceChildren();
  dessinerAppel();
  majBarre();
  D.notifier("appel");
  if (message) toast(message);
}

/** Quitter l'appel. Pour un appel direct, il CONTINUE pour l'autre personne (5 minutes au plus) : on peut le rejoindre. */
export function terminer(message = "") {
  if (!message && appel?.genre === "mp" && appel.autrePresent) {
    message = `Tu as quitté l'appel. ${nom(appel.avec)} peut y rester 5 minutes : tu peux le rejoindre depuis la conversation.`;
  }
  nettoyer({ prevenir: true, message });
}

/* ---------- Salon vocal ---------- */
export async function rejoindreVocal(salon) {
  if (appel?.genre === "salon" && appel.salonId === salon.id) { afficherAppel(); return; }
  if (appel) {
    if (appel.genre === "mp" && !(await confirmer({ titre: "Quitter l'appel en cours ?", texte: "Tu es en appel avec quelqu'un. Rejoindre ce salon vocal y met fin.", ok: "Rejoindre le salon", danger: true }))) return;
    terminer();
  }
  if (!navigator.mediaDevices?.getUserMedia) { toast("Les appels ne sont pas disponibles ici."); return; }
  const c = D.communauteDuSalon(salon.id);
  nouvelAppel("salon", { salonId: salon.id, commId: c?.id ?? null });
  const mon = appel; // si on raccroche pendant les attentes, on s'arrête
  afficherAppel();
  try { mon.micro = await ouvrirMicro(); }
  catch (e) { toast(`${erreurMedia(e)} Tu rejoins en écoute seule.`); mon.muet = true; }
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  if (mon.micro) { surveiller(etat.moi.id, mon.micro); miseAJourMicro(); }
  mon.ice = await serveursIce();
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  try {
    await cmd("ws", { t: "voix_rejoindre", d: { salon_id: salon.id } });
  } catch (e) { terminer(phrase(e)); return; }
  majControles();
}

/* ---------- Appel direct ---------- */
const presenceDe = (uid) => crochets.presenceDe?.(uid) ?? etat.presences.get(uid)?.presence ?? null;

export async function appeler(uid, avecVideo = false) {
  if (!uid || uid === etat.moi.id) return;
  if (appel) { toast("Tu es déjà en appel."); afficherAppel(); return; }
  if (!navigator.mediaDevices?.getUserMedia) { toast("Les appels ne sont pas disponibles ici."); return; }
  contexteAudio(); // on est dans un geste (toucher) : c'est le bon moment pour réveiller le son sur iPhone
  // Un appel est déjà ouvert avec cette personne (je l'avais quitté, ou elle m'appelait) : on y retourne.
  const ouvert = appelARejoindre(uid);
  if (ouvert) { await rejoindreAppel(ouvert, avecVideo); return; }
  const horsLigne = presenceDe(uid) === "hors-ligne";
  nouvelAppel("mp", { avec: uid, etat: "sonne-sortant", appelId: null, horsLigne });
  const mon = appel;
  afficherAppel();
  try { mon.micro = await ouvrirMicro(); }
  catch (e) { terminer(erreurMedia(e)); return; }
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  surveiller(etat.moi.id, mon.micro);
  miseAJourMicro();
  mon.ice = await serveursIce();
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  try { await cmd("ws", { t: "appel_inviter", d: { a: uid } }); } catch (e) { terminer(phrase(e)); return; }
  if (avecVideo) basculerCamera();
  if (!horsLigne) sonnerie("sortant"); // le « tuut… tuut » de l'appel qui sonne chez l'autre
}

/** Revenir dans un appel ouvert (que j'avais quitté, ou qu'on m'avait lancé quand j'étais ailleurs). */
export async function rejoindreAppel(ouvert, avecVideo = false) {
  if (appel) { toast("Tu es déjà en appel."); afficherAppel(); return; }
  if (!navigator.mediaDevices?.getUserMedia) { toast("Les appels ne sont pas disponibles ici."); return; }
  contexteAudio();
  if (entrant?.appel_id === ouvert.appel_id) cacherEntrant();
  arreterSonnerie();
  nouvelAppel("mp", { avec: ouvert.avec, etat: "connexion", appelId: ouvert.appel_id, finPerf: ouvert.finPerf ?? null });
  const mon = appel;
  afficherAppel();
  try { mon.micro = await ouvrirMicro(); }
  catch (e) { nettoyer({ prevenir: false, message: erreurMedia(e) }); return; }
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  surveiller(etat.moi.id, mon.micro);
  miseAJourMicro();
  mon.ice = await serveursIce();
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  try { await cmd("ws", { t: "appel_rejoindre", d: { appel_id: ouvert.appel_id } }); } catch (e) { nettoyer({ prevenir: false, message: phrase(e) }); return; }
  if (avecVideo) basculerCamera();
}

let entrant = null; // { appel_id, de, de_pseudo }
/** `age` : depuis combien de temps l'appel a été lancé. Au-delà de 45 s ça ne sonne plus, mais on peut encore répondre. */
function montrerEntrant(d, { age = 0 } = {}) {
  const zone = $("#appel-entrant");
  entrant = d;
  clearTimeout(minuteurSonnerie);
  const sonne = age < DELAI_SONNERIE_MS;
  zone.hidden = false;
  zone.replaceChildren(
    el("div", { classe: "haut" }, avatar(d.de_pseudo, 0, d.de), el("div", { classe: "qui" }, el("strong", { texte: d.de_pseudo }), el("span", { classe: "doux", id: "entrant-texte", texte: sonne ? "t'appelle…" : "a essayé de t'appeler" }))),
    el("div", { classe: "boutons" },
      el("button", { type: "button", classe: "bouton secondaire danger", id: "refuser-appel", texte: "Refuser", onClick: () => repondre(false) }),
      el("button", { type: "button", classe: "bouton", id: "accepter-appel", texte: "Répondre", onClick: () => repondre(true) })));
  if (sonne) {
    sonnerie("entrant");
    minuteurSonnerie = setTimeout(() => {
      if (entrant !== d) return;
      arreterSonnerie();
      const t = $("#entrant-texte");
      if (t) t.textContent = "a essayé de t'appeler";
    }, DELAI_SONNERIE_MS - age);
  }
  setTimeout(() => $("#accepter-appel")?.focus({ preventScroll: true }), 50);
}

function cacherEntrant() {
  entrant = null;
  clearTimeout(minuteurSonnerie);
  $("#appel-entrant").hidden = true;
  $("#appel-entrant").replaceChildren();
  if (!appel || appel.autrePresent) arreterSonnerie();
}

async function repondre(accepter) {
  const d = entrant;
  if (!d) return;
  cacherEntrant();
  arreterSonnerie();
  contexteAudio();
  if (!accepter) { cmd("ws", { t: "appel_repondre", d: { appel_id: d.appel_id, accepter: false } }).catch(() => {}); return; }
  nouvelAppel("mp", { avec: d.de, etat: "connexion", appelId: d.appel_id });
  const mon = appel;
  afficherAppel();
  try { mon.micro = await ouvrirMicro(); }
  catch (e) {
    cmd("ws", { t: "appel_repondre", d: { appel_id: d.appel_id, accepter: false } }).catch(() => {});
    nettoyer({ prevenir: false, message: erreurMedia(e) });
    return;
  }
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  surveiller(etat.moi.id, mon.micro);
  miseAJourMicro();
  mon.ice = await serveursIce();
  if (appel !== mon) { arreterFlux(mon.micro); return; }
  try { await cmd("ws", { t: "appel_repondre", d: { appel_id: d.appel_id, accepter: true } }); } catch (e) { nettoyer({ prevenir: false, message: phrase(e) }); }
}

/* =========================================================
   Ce que dit le serveur
   ========================================================= */
function surVoix(salonId) {
  if (!appel || appel.genre !== "salon" || appel.salonId !== salonId) return;
  const liste = etat.voix.get(salonId) ?? [];
  const moi = liste.find((p) => p.utilisateur_id === etat.moi.id);
  if (!moi) {
    // Pas encore là (l'état arrive peu après la demande), ou bien on a été retiré.
    if (appel.dansListe) nettoyer({ prevenir: false, message: "Tu as été déconnecté du salon vocal." });
    return;
  }
  const presents = new Set(liste.map((p) => p.utilisateur_id));
  if (!appel.dansListe) {
    appel.dansListe = true; appel.etat = "en-cours"; appel.enCours = true;
    jouer("rejoindre");
  } else if (appel.presents) {
    // Quelqu'un arrive ou part pendant que j'y suis : un petit son discret.
    for (const uid of presents) if (!appel.presents.has(uid)) jouer("arrivee");
    for (const uid of appel.presents) if (!presents.has(uid)) jouer("depart");
  }
  appel.presents = presents;
  const mains = new Set(liste.filter((p) => p.main_levee && p.utilisateur_id !== etat.moi.id).map((p) => p.utilisateur_id));
  if (appel.mains) for (const uid of mains) if (!appel.mains.has(uid)) toast(`✋ ${D.pseudoDe(uid)} lève la main`);
  appel.mains = mains;
  appel.mueteForce = Boolean(moi.muet_force);
  miseAJourMicro();
  for (const uid of [...appel.pairs.keys()]) if (!presents.has(uid)) fermerPair(uid);
  for (const p of liste) if (p.utilisateur_id !== etat.moi.id && !appel.pairs.has(p.utilisateur_id)) creerPair(p.utilisateur_id);
  majGrille();
  majControles();
  majBarre();
}

/** Le serveur dit qui est dans l'appel : on crée ou on ferme les liaisons, et on met l'écran à jour. */
function appliquerPresence(a, presents, restantMs) {
  a.finPerf = restantMs != null ? performance.now() + restantMs : null;
  const autre = a.avec;
  const la = presents.includes(autre);
  if (la && !a.autrePresent) {
    a.autrePresent = true; a.enCours = true; a.etat = "en-cours";
    arreterSonnerie();
    jouer(a.dejaEuQuelquun ? "arrivee" : "connecte");
    a.dejaEuQuelquun = true;
    if (!a.pairs.has(autre)) creerPair(autre);
    dessinerAppel();
    diffuserEtat();
  } else if (!la && a.autrePresent) {
    // Elle a quitté l'appel (ou sa connexion est tombée) : on referme la liaison, l'appel reste ouvert pour elle.
    a.autrePresent = false; a.enCours = false;
    jouer("depart");
    fermerPair(autre);
    dessinerAppel();
  } else majAttente();
  majBarre();
}

const FINIS = new Set(["termine", "refuse", "manque"]);

function surEtatAppel({ appel_id, etat: s, avec, presents = [], restant_ms = null }) {
  const fini = FINIS.has(s);
  if (fini) ouverts.delete(appel_id);
  else {
    const avant = ouverts.get(appel_id);
    ouverts.set(appel_id, { ...avant, appel_id, avec, etat: s, presents, finPerf: restant_ms != null ? performance.now() + restant_ms : null, entrant: avant?.entrant ?? false });
  }
  D.notifier("appels-ouverts");
  const a = appel;
  if (a?.genre === "mp" && (a.appelId === appel_id || (!a.appelId && a.avec === avec))) {
    a.appelId = appel_id;
    if (fini) {
      const raison = { refuse: `${nom(avec)} a refusé l'appel.`, manque: `${nom(avec)} n'a pas répondu.`, termine: "L'appel est terminé." }[s] ?? "L'appel est terminé.";
      nettoyer({ prevenir: false, message: raison });
      return;
    }
    appliquerPresence(a, presents, restant_ms);
    // On avait raccroché avant de connaître l'appel : il ne doit pas rester ouvert pour rien.
    return;
  }
  if (!fini && !a && s === "sonne" && annules.has(avec) && Date.now() - annules.get(avec) < 30000) {
    annules.delete(avec);
    cmd("ws", { t: "appel_terminer", d: { appel_id } }).catch(() => {});
    return;
  }
  if (entrant && entrant.appel_id === appel_id) {
    if (fini) {
      cacherEntrant();
      if (s === "manque") toast(`Appel manqué de ${D.pseudoDe(avec)}`);
    } else if (presents.includes(etat.moi.id)) cacherEntrant(); // j'ai répondu depuis une autre fenêtre
  }
}

function surEntrant(d) {
  if (appel || entrant) {
    // Déjà occupé : on refuse poliment, sans déranger.
    cmd("ws", { t: "appel_repondre", d: { appel_id: d.appel_id, accepter: false } }).catch(() => {});
    return;
  }
  ouverts.set(d.appel_id, { appel_id: d.appel_id, avec: d.de, avec_pseudo: d.de_pseudo, etat: "sonne", presents: [d.de], finPerf: null, entrant: true });
  D.notifier("appels-ouverts");
  montrerEntrant(d);
}

/** À chaque (re)connexion, le serveur donne la liste exacte des appels ouverts. On s'y aligne : ce qui n'existe plus
 *  disparaît (plus d'appel « fantôme » ni de sonnerie dans le vide), ce qu'on a manqué hors ligne sonne. */
let appelsDifferes = false;
function surAppelsActifs({ appels = [] }) {
  // La liste arrive dès l'ouverture de la connexion, parfois avant que l'écran de chat soit prêt : on la redemandera.
  if (!etat.moi) { appelsDifferes = true; return; }
  const moi = etat.moi.id;
  ouverts.clear();
  for (const e of appels) {
    ouverts.set(e.appel_id, { appel_id: e.appel_id, avec: e.avec, avec_pseudo: e.avec_pseudo ?? null, etat: e.etat, presents: e.presents, entrant: e.entrant, age: e.age_ms,
      finPerf: e.restant_ms != null ? performance.now() + e.restant_ms : null });
    if (e.avec_pseudo) D.retenirPseudo?.(e.avec, e.avec_pseudo);
  }
  const a = appel;
  // Le serveur me croit dans un appel avec CET appareil, alors que l'écran n'en sait rien (il a été rechargé ou relancé) :
  // je le quitte pour que l'autre personne ne parle pas dans le vide. L'appel reste ouvert, je pourrai le rejoindre.
  if (!a) for (const e of appels) if (e.ici) cmd("ws", { t: "appel_terminer", d: { appel_id: e.appel_id } }).catch(() => {});
  if (a?.genre === "mp" && a.appelId) {
    const e = ouverts.get(a.appelId);
    if (!e) { nettoyer({ prevenir: false, message: "L'appel est terminé." }); }
    else if (!e.presents.includes(moi)) {
      // Le serveur ne me compte plus dans l'appel (ma connexion était tombée) : j'y retourne, en repartant de zéro avec l'autre.
      for (const uid of [...a.pairs.keys()]) fermerPair(uid);
      a.autrePresent = false; a.enCours = false;
      cmd("ws", { t: "appel_rejoindre", d: { appel_id: a.appelId } }).catch(() => {});
      dessinerAppel();
    } else appliquerPresence(a, e.presents, e.finPerf != null ? e.finPerf - performance.now() : null);
  }
  if (entrant && !ouverts.get(entrant.appel_id)?.entrant) cacherEntrant();
  if (!appel && !entrant) {
    const sonne = [...ouverts.values()].find((e) => e.entrant);
    if (sonne) montrerEntrant({ appel_id: sonne.appel_id, de: sonne.avec, de_pseudo: sonne.avec_pseudo ?? D.pseudoDe(sonne.avec) }, { age: sonne.age ?? 0 });
  }
  D.notifier("appels-ouverts");
}

function surErreurServeur(d) {
  if (!appel) return;
  if (d.commande === "voix_rejoindre" && appel.genre === "salon" && !appel.dansListe) nettoyer({ prevenir: false, message: d.message });
  else if (d.commande === "voix_etat") {
    // Droit refusé (caméra, écran) : on revient en arrière.
    if (appel.cameraFlux && /vid|cam/i.test(d.message)) { arreterFlux(appel.cameraFlux); appel.cameraFlux = null; }
    if (appel.ecranFlux && /écran|ecran/i.test(d.message)) { arreterFlux(appel.ecranFlux); appel.ecranFlux = null; }
    appliquerPisteVideo();
    toast(d.message);
    majControles();
    majTuile(etat.moi.id);
  } else if (d.commande === "appel_inviter" && appel.genre === "mp" && !appel.appelId) nettoyer({ prevenir: false, message: d.message });
  else if ((d.commande === "appel_rejoindre" || d.commande === "appel_repondre") && appel.genre === "mp" && !appel.autrePresent) {
    // L'appel n'existe plus (ou je ne peux pas y entrer) : on le dit au lieu de rester sur un écran d'attente.
    if (appel.appelId) ouverts.delete(appel.appelId);
    nettoyer({ prevenir: false, message: d.code === "introuvable" ? "Cet appel est terminé." : d.message });
    D.notifier("appels-ouverts");
  }
}

function surConnexion() {
  clearTimeout(minuteurReseau);
  if (!appel) return;
  if (!etat.enLigne) {
    // Appel direct : le serveur nous sort de l'appel quand la connexion tombe, mais l'appel reste ouvert pour l'autre
    // personne. On laisse 1 minute pour revenir ; au retour, le serveur envoie la liste des appels et on y rentre à nouveau.
    const delai = appel.genre === "mp" ? DELAI_RETOUR_MAX_MS : DELAI_RECONNEXION_MS;
    minuteurReseau = setTimeout(() => {
      if (!appel || etat.enLigne) return;
      nettoyer({ prevenir: false, message: appel.genre === "mp"
        ? "Connexion perdue : tu as quitté l'appel. Tu pourras le rejoindre dès que tu es de nouveau en ligne."
        : "Connexion au serveur perdue : l'appel est terminé." });
    }, delai);
  } else if (appel.genre !== "mp") {
    nettoyer({ prevenir: false, message: "La connexion a été rétablie, mais l'appel s'était interrompu." });
  }
}

/** Demande au serveur la liste exacte des appels ouverts, au cas où un événement se serait perdu (application restée en
 *  arrière-plan, réseau coupé…). Sans ça, une carte « X t'appelle » pouvait rester affichée alors que l'appel était fini. */
async function reconcilier(forcer = false) {
  if (!etat.moi || !etat.enLigne) return;
  if (!forcer && !appel && !entrant && ouverts.size === 0) return;
  cmd("ws", { t: "appels_sync" }).catch(() => {}); // la réponse arrive comme à la connexion : « appels_actifs »
}

export function initAppel() {
  document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") reconcilier(); });
  window.addEventListener("focus", () => reconcilier());
  window.addEventListener("online", () => reconcilier());
  setInterval(() => { if (entrant || appel?.genre === "mp") reconcilier(); }, 15000);
  D.abonner("connexion", () => { if (etat.enLigne) reconcilier(); });
  // L'écran de chat est prêt : si la liste d'appels est arrivée trop tôt, on la redemande maintenant.
  D.abonner("communautes", () => { if (appelsDifferes && etat.moi) { appelsDifferes = false; reconcilier(true); } });
  crochets.rejoindreVocal = rejoindreVocal;
  crochets.quitterVocal = () => terminer();
  crochets.appeler = appeler;
  crochets.rejoindreAppel = rejoindreAppel;
  crochets.appelARejoindre = appelARejoindre;
  $("#barre-vocale-info").addEventListener("click", afficherAppel);
  $("#barre-vocale-quitter").addEventListener("click", () => terminer());
  D.abonner("voix", surVoix);
  D.abonner("signal", recevoirSignal);
  D.abonner("appel-etat", surEtatAppel);
  D.abonner("appel-entrant", surEntrant);
  D.abonner("appels-actifs", surAppelsActifs);
  D.abonner("appel-manque", ({ de, de_pseudo }) => toast(`Appel manqué de ${de_pseudo || D.pseudoDe(de)}`));
  D.abonner("erreur-serveur", surErreurServeur);
  D.abonner("connexion", surConnexion);
  D.abonner("session-terminee", () => { nettoyer({ prevenir: false }); cacherEntrant(); ouverts.clear(); });
  D.abonner("exclu", () => nettoyer({ prevenir: false }));
  D.abonner("tout", () => { nettoyer({ prevenir: false }); cacherEntrant(); ouverts.clear(); });
  // Quand on change de salon ou de vue, l'appel reste connecté mais on ne le cache plus aux messages.
  D.abonner("salon", () => masquerAppel());
  D.abonner("membres", () => { if (appel) majGrille(); });
  D.abonner("communautes", () => { if (appel?.genre === "salon" && !D.trouverSalon(appel.salonId)) nettoyer({ prevenir: false, message: "Ce salon vocal n'existe plus." }); else if (appel) { majBarre(); majControles(); } });
  window.addEventListener("beforeunload", () => { if (appel) nettoyer({ prevenir: true }); });
}
