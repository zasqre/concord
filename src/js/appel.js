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
import { prefs } from "./reglages.js";
import { confirmer } from "./modale.js";
import { contraintesMicro, contraintesCamera, erreurMedia, medias } from "./peripheriques.js";

const { etat, PERMS } = D;
const SIGNAL_MAX = 15000; // le serveur refuse plus de 16 Kio
const DELAI_RECONNEXION_MS = 10000;
const DELAI_CONNEXION_MS = 25000; // au-delà, une connexion encore « en cours » est considérée comme échouée

/** @type {null | object} L'appel en cours (le même objet est dans etat.appel, pour salons.js). */
let appel = null;
let ctxAudio = null;
let sonnerieArret = null;
let minuteurParole = 0;
let minuteurReseau = 0;

export const enAppel = () => appel !== null;

/* =========================================================
   Petits outils
   ========================================================= */
const nom = (uid) => (uid === etat.moi?.id ? "Toi" : D.nomAffiche(uid, D.pseudoDe(uid)));

function contexteAudio() {
  ctxAudio ??= new (window.AudioContext || window.webkitAudioContext)();
  if (ctxAudio.state === "suspended") ctxAudio.resume().catch(() => {});
  return ctxAudio;
}

/** Une petite sonnerie (deux notes qui se répètent), tant qu'on ne l'arrête pas. */
function sonner() {
  arreterSonnerie();
  if (!prefs.notifs.sons || etat.moi?.statut === "ne-pas-deranger") return;
  let ctx;
  try { ctx = contexteAudio(); } catch { return; }
  const jouer = () => {
    const t = ctx.currentTime;
    [[0, 659], [0.22, 880]].forEach(([dec, f]) => {
      const o = ctx.createOscillator(), g = ctx.createGain();
      o.type = "sine"; o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, t + dec);
      g.gain.exponentialRampToValueAtTime(0.12, t + dec + 0.03);
      g.gain.exponentialRampToValueAtTime(0.0001, t + dec + 0.3);
      o.connect(g).connect(ctx.destination);
      o.start(t + dec); o.stop(t + dec + 0.32);
    });
  };
  jouer();
  const id = setInterval(jouer, 2200);
  sonnerieArret = () => clearInterval(id);
}
function arreterSonnerie() { sonnerieArret?.(); sonnerieArret = null; }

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
  if (appel.genre === "salon") cmd("ws", { t: "voix_etat", d: e }).catch(() => {});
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
      toast("Le partage d'écran n'est pas disponible sur ce système dans cette version de Concord.");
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
    return { muet: appel.muet || appel.sourd || !appel.micro, sourd: appel.sourd, camera: Boolean(appel.cameraFlux), ecran: Boolean(appel.ecranFlux), muet_force: appel.mueteForce };
  }
  if (appel.genre === "salon") {
    const x = (etat.voix.get(appel.salonId) ?? []).find((p) => p.utilisateur_id === uid);
    return { muet: Boolean(x?.muet), sourd: Boolean(x?.sourd), camera: Boolean(x?.camera), ecran: Boolean(x?.ecran), muet_force: Boolean(x?.muet_force) };
  }
  const d = appel.pairs.get(uid)?.dist ?? {};
  return { muet: Boolean(d.muet), sourd: Boolean(d.sourd), camera: Boolean(d.camera), ecran: Boolean(d.ecran), muet_force: false };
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
    t.avatar = avatar(pseudo, 0);
    t.racine.prepend(t.avatar);
    t.pseudo = pseudo;
  }
  t.avatar.hidden = video && !t.video.hidden;
  t.nom.textContent = `${nom(uid)}${x.ecran ? " · écran" : ""}`;
  t.icones.replaceChildren(
    ...(x.sourd ? [iconeEl("casque_barre")] : x.muet || x.muet_force ? [iconeEl("micro_barre")] : []));
  const texte = x.muet_force ? "Micro coupé par la modération" : p?.etatLien === "echec" ? "Connexion impossible" : p?.etatLien === "coupure" ? "Reconnexion…" : "";
  t.etat.textContent = texte;
  t.etat.hidden = !texte;
  t.racine.setAttribute("aria-label", `${nom(uid)}${x.muet ? ", micro coupé" : ""}${x.camera ? ", caméra active" : ""}${x.ecran ? ", partage son écran" : ""}`);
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
  regler("#appel-ecran", x.ecran, x.ecran ? "Arrêter le partage d'écran" : "Partager mon écran", droitsSalon !== null && !D.peut(droitsSalon, PERMS.PARTAGE_ECRAN));
}

function titreAppel() {
  if (appel.genre === "mp") return { titre: `Appel avec ${nom(appel.avec)}`, sous: { "sonne-sortant": "Ça sonne…", "sonne-entrant": "", "en-cours": "", "connexion": "Connexion…" }[appel.etat] ?? "" };
  const s = D.trouverSalon(appel.salonId), c = D.communauteDuSalon(appel.salonId);
  return { titre: s ? s.nom : "Salon vocal", sous: c?.nom ?? "" };
}

function majBarre() {
  const b = $("#barre-vocale");
  b.hidden = !appel;
  if (!appel) return;
  const { titre } = titreAppel();
  const lien = [...appel.pairs.values()];
  const probleme = lien.some((p) => p.etatLien === "echec") ? "Connexion impossible" : lien.some((p) => p.etatLien === "coupure") ? "Reconnexion…" : lien.some((p) => p.etatLien === "connexion") ? "Connexion…" : appel.etat === "en-cours" ? "Connecté" : appel.etat === "sonne-sortant" ? "Ça sonne…" : "Connexion…";
  $("#barre-vocale-titre").textContent = appel.genre === "mp" ? `Appel : ${nom(appel.avec)}` : probleme === "Connecté" ? "Vocal connecté" : probleme;
  $("#barre-vocale-sous").textContent = appel.genre === "mp" ? probleme : `${titre} · ${D.communauteDuSalon(appel.salonId)?.nom ?? ""}`;
  $("#barre-vocale").dataset.etat = probleme === "Connecté" ? "ok" : probleme === "Connexion impossible" ? "echec" : "attente";
}

function dessinerAppel() {
  const zone = $("#appel");
  if (!appel) { zone.hidden = true; zone.replaceChildren(); return; }
  const { titre, sous } = titreAppel();
  const bouton = (id, icone, onClick, classe = "") => el("button", { type: "button", id, classe: `bouton-rond ${classe}`.trim(), onClick }, iconeEl(icone));
  const attente = appel.genre === "mp" && appel.etat !== "en-cours";
  zone.replaceChildren(
    el("header", { classe: "appel-tete" },
      el("div", {}, el("h2", { texte: titre }), el("p", { classe: "doux", texte: sous })),
      el("button", { type: "button", classe: "bouton-rond", id: "appel-reduire", title: "Revenir aux messages", "aria-label": "Revenir aux messages", onClick: masquerAppel }, iconeEl("reduire"))),
    el("div", { classe: "appel-grille" },
      attente ? el("div", { classe: "appel-attente" }, avatar(nom(appel.avec) === "Toi" ? "?" : D.pseudoDe(appel.avec), 0), el("strong", { texte: D.nomAffiche(appel.avec, D.pseudoDe(appel.avec)) }), el("span", { classe: "doux", texte: "Ça sonne…" })) : null),
    el("div", { classe: "appel-controles" },
      bouton("appel-micro", "micro", basculerMicro),
      bouton("appel-casque", "casque", basculerSourd),
      bouton("appel-camera", "camera_barre", basculerCamera),
      bouton("appel-ecran", "ecran", basculerEcran),
      bouton("appel-raccrocher", "raccrocher", () => terminer(), "raccrocher")));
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
    dansListe: false, enCours: false, ...extra,
  };
  etat.appel = appel;
  boucleParole();
  D.notifier("appel");
}

/** Termine tout, localement. `prevenir` : dire au serveur qu'on part. */
function nettoyer({ prevenir = true, message = "" } = {}) {
  if (!appel) return;
  const a = appel;
  arreterSonnerie();
  clearInterval(minuteurParole);
  clearTimeout(minuteurReseau);
  if (prevenir) {
    if (a.genre === "salon") cmd("ws", { t: "voix_quitter" }).catch(() => {});
    else if (a.appelId) cmd("ws", { t: "appel_terminer", d: { appel_id: a.appelId } }).catch(() => {});
  }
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

export function terminer(message = "") { nettoyer({ prevenir: true, message }); }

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
export async function appeler(uid, avecVideo = false) {
  if (!uid || uid === etat.moi.id) return;
  if (appel) { toast("Tu es déjà en appel."); afficherAppel(); return; }
  if (!navigator.mediaDevices?.getUserMedia) { toast("Les appels ne sont pas disponibles ici."); return; }
  nouvelAppel("mp", { avec: uid, etat: "sonne-sortant", appelId: null });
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
  sonner();
}

let entrant = null; // { appel_id, de, de_pseudo }
function montrerEntrant(d) {
  const zone = $("#appel-entrant");
  entrant = d;
  zone.hidden = false;
  zone.replaceChildren(
    el("div", { classe: "haut" }, avatar(d.de_pseudo, 0), el("div", { classe: "qui" }, el("strong", { texte: d.de_pseudo }), el("span", { classe: "doux", texte: "t'appelle…" }))),
    el("div", { classe: "boutons" },
      el("button", { type: "button", classe: "bouton secondaire danger", id: "refuser-appel", texte: "Refuser", onClick: () => repondre(false) }),
      el("button", { type: "button", classe: "bouton", id: "accepter-appel", texte: "Répondre", onClick: () => repondre(true) })));
  sonner();
  setTimeout(() => $("#accepter-appel")?.focus({ preventScroll: true }), 50);
}

function cacherEntrant() {
  entrant = null;
  $("#appel-entrant").hidden = true;
  $("#appel-entrant").replaceChildren();
  if (!appel || appel.etat === "en-cours") arreterSonnerie();
}

async function repondre(accepter) {
  const d = entrant;
  if (!d) return;
  cacherEntrant();
  arreterSonnerie();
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
  if (!appel.dansListe) { appel.dansListe = true; appel.etat = "en-cours"; appel.enCours = true; }
  appel.mueteForce = Boolean(moi.muet_force);
  miseAJourMicro();
  const presents = new Set(liste.map((p) => p.utilisateur_id));
  for (const uid of [...appel.pairs.keys()]) if (!presents.has(uid)) fermerPair(uid);
  for (const p of liste) if (p.utilisateur_id !== etat.moi.id && !appel.pairs.has(p.utilisateur_id)) creerPair(p.utilisateur_id);
  majGrille();
  majControles();
  majBarre();
}

function surEtatAppel({ appel_id, etat: s, avec }) {
  if (appel?.genre === "mp" && (appel.appelId === appel_id || (!appel.appelId && appel.avec === avec))) {
    const a = appel;
    if (s === "sonne") { a.appelId = appel_id; return; }
    if (s === "en_cours") {
      a.appelId = appel_id; a.etat = "en-cours"; a.enCours = true;
      arreterSonnerie();
      if (!a.pairs.has(avec)) creerPair(avec);
      dessinerAppel();
      diffuserEtat();
      return;
    }
    const raison = { refuse: `${nom(avec)} n'a pas répondu à l'appel.`, manque: `${nom(avec)} n'a pas répondu.`, termine: "L'appel est terminé." }[s] ?? "L'appel est terminé.";
    nettoyer({ prevenir: false, message: raison });
  } else if (entrant && entrant.appel_id === appel_id && s !== "sonne" && s !== "en_cours") {
    cacherEntrant();
    if (s === "manque") toast(`Appel manqué de ${D.pseudoDe(avec)}`);
  }
}

function surEntrant(d) {
  if (appel || entrant) {
    // Déjà occupé : on refuse poliment, sans déranger.
    cmd("ws", { t: "appel_repondre", d: { appel_id: d.appel_id, accepter: false } }).catch(() => {});
    return;
  }
  montrerEntrant(d);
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
}

function surConnexion() {
  clearTimeout(minuteurReseau);
  if (!etat.enLigne && appel) {
    // Le serveur nous retire de l'appel dès que la connexion tombe : on n'essaie pas de faire semblant.
    minuteurReseau = setTimeout(() => { if (appel && !etat.enLigne) nettoyer({ prevenir: false, message: "Connexion au serveur perdue : l'appel est terminé." }); }, DELAI_RECONNEXION_MS);
  } else if (etat.enLigne && appel) {
    nettoyer({ prevenir: false, message: "La connexion a été rétablie, mais l'appel s'était interrompu." });
  }
}

export function initAppel() {
  crochets.rejoindreVocal = rejoindreVocal;
  crochets.quitterVocal = () => terminer();
  crochets.appeler = appeler;
  $("#barre-vocale-info").addEventListener("click", afficherAppel);
  $("#barre-vocale-quitter").addEventListener("click", () => terminer());
  D.abonner("voix", surVoix);
  D.abonner("signal", recevoirSignal);
  D.abonner("appel-etat", surEtatAppel);
  D.abonner("appel-entrant", surEntrant);
  D.abonner("erreur-serveur", surErreurServeur);
  D.abonner("connexion", surConnexion);
  D.abonner("session-terminee", () => { nettoyer({ prevenir: false }); cacherEntrant(); });
  D.abonner("exclu", () => nettoyer({ prevenir: false }));
  D.abonner("tout", () => { nettoyer({ prevenir: false }); cacherEntrant(); });
  // Quand on change de salon ou de vue, l'appel reste connecté mais on ne le cache plus aux messages.
  D.abonner("salon", () => masquerAppel());
  D.abonner("membres", () => { if (appel) majGrille(); });
  D.abonner("communautes", () => { if (appel?.genre === "salon" && !D.trouverSalon(appel.salonId)) nettoyer({ prevenir: false, message: "Ce salon vocal n'existe plus." }); else if (appel) { majBarre(); majControles(); } });
  window.addEventListener("beforeunload", () => { if (appel) nettoyer({ prevenir: true }); });
}
