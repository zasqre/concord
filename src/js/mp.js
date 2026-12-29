// Messages privés, chiffrés de bout en bout. Le chiffrement se fait dans le cœur Rust ; ici on ne voit
// que du texte déjà déchiffré. Le serveur, lui, ne voit jamais que des octets illisibles.

import { $, el, avatar, heureDe, jourRelatif, memeJour, toast, animationsReduites, attendre } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { cmd, api, phrase } from "./reseau.js";
import { crochets, contenuTexte, boutonAction, clignoter } from "./chat.js";
import { ouvrirModale, confirmer } from "./modale.js";
import * as F from "./fichiers.js";
import { envoyerOuGarder } from "./sortie.js";
import { nbEnAttente } from "./personnes.js";
import { estTactile } from "./plateforme.js";
import { ordreConversations, convEpinglee, aUnBrouillon, epinglesMsg, msgEpingle, basculerMsgEpingle, ttlDe, libelleDuree, dureeProche } from "./perso.js";

const { etat } = D;
const messages = new Map(); // userId → [MessagePrive], du plus ancien au plus récent
const charges = new Set(); // conversations dont l'historique a été lu
const profils = new Map(); // userId → UtilisateurPublic (pour la pastille de présence)
const securite = new Map(); // userId → { verifie } (pour la pastille du bouton bouclier)

export const conversationOuverte = () => (etat.vue === "mp" ? etat.mp.actuelle : null);
const nbNonLus = () => [...etat.mp.nonLus.values()].reduce((t, n) => t + n, 0);

/* ---------- Qui est cette personne ? ---------- */
async function connaitre(uid) {
  if (profils.has(uid) && etat.pseudos.has(uid)) return profils.get(uid);
  try {
    const u = await api("GET", `/utilisateurs/${uid}`);
    profils.set(uid, u);
    D.noterProfil(u);
    D.retenirPseudo(uid, u.pseudo);
    return u;
  } catch {
    return null;
  }
}
const nomDe = (uid) => etat.pseudos.get(uid) ?? "quelqu'un";

/* ---------- Données ---------- */
export async function chargerConversations() {
  const ids = await cmd("mp_conversations");
  etat.mp.conversations = ids;
  await Promise.all(ids.map(connaitre));
  D.notifier("mp-liste");
}

async function chargerConversation(uid) {
  if (charges.has(uid)) return;
  const liste = await cmd("mp_conversation", { avec: uid, limite: 300 });
  // Le cœur renvoie du plus récent au plus ancien ou l'inverse selon la version : on range nous-mêmes.
  messages.set(uid, trier(liste));
  charges.add(uid);
}

const trier = (l) => [...l].sort((a, b) => a.cree_le - b.cree_le || a.id.localeCompare(b.id));

function ajouter(m) {
  const l = messages.get(m.conversation) ?? [];
  if (l.some((x) => x.id === m.id)) return false;
  l.push(m);
  messages.set(m.conversation, trier(l));
  return true;
}

function remonter(uid) {
  etat.mp.conversations = [uid, ...etat.mp.conversations.filter((x) => x !== uid)];
}

/* ---------- Avertissements du chiffrement ---------- */
function texteAvertissement(a) {
  switch (a.type) {
    case "nouvel_appareil": return { uid: a.utilisateur_id, texte: `${nomDe(a.utilisateur_id)} utilise un nouvel appareil. Si ce n'est pas attendu, compare le code de sécurité avec cette personne.` };
    case "cles_changees": return { uid: a.utilisateur_id, texte: `Les clés d'un appareil de ${nomDe(a.utilisateur_id)} ont changé : cet appareil est ignoré, il ne reçoit rien. Compare le code de sécurité avec cette personne par un autre moyen (en vrai, par téléphone).`, grave: true };
    case "appareil_rejete": return { uid: a.utilisateur_id, texte: `Un appareil de ${nomDe(a.utilisateur_id)} a une signature invalide : il est ignoré.`, grave: true };
    case "message_illisible": return { uid: a.de_utilisateur, texte: `Un message de ${nomDe(a.de_utilisateur)} n'a pas pu être lu : il a été écarté.`, grave: true };
    case "copie_non_envoyee": return { uid: null, texte: "Ce message n'a pas pu être copié sur tes autres appareils." };
    default: return null;
  }
}

function retenirAvertissements(liste) {
  for (const a of liste ?? []) {
    const t = texteAvertissement(a);
    if (!t) continue;
    if (!t.uid) { toast(t.texte); continue; }
    if (!etat.mp.avertissements.some((x) => x.texte === t.texte)) etat.mp.avertissements.push(t);
  }
}

/* ---------- Affichage : volet de gauche ---------- */
export function afficherVue() {
  const mp = etat.vue === "mp";
  $("#panneau-communaute").hidden = mp;
  $("#panneau-mp").hidden = !mp;
  $("#popover-membres").hidden = true;
  $("#bouton-joindre").hidden = false;
  if (mp) {
    $("#fil").hidden = true;
    $("#ecran-chat").classList.remove("avec-fil");
    $("#citation").hidden = true;
    $("#ligne-frappe").replaceChildren();
  }
}

export function afficherListe() {
  const liste = $("#liste-mp");
  if (!liste) return;
  const ids = ordreConversations(etat.mp.conversations);
  liste.replaceChildren(...(ids.length === 0
    ? [el("p", { classe: "doux liste-vide", texte: "Aucune conversation pour l'instant." })]
    : ids.map((uid) => {
        const n = etat.mp.nonLus.get(uid) ?? 0;
        const pres = profils.get(uid)?.presence ?? "hors-ligne";
        return el("button", { type: "button", classe: "salon mp-ligne" + (uid === etat.mp.actuelle ? " actif" : "") + (n ? " non-lu" : ""), "data-uid": uid,
          "aria-current": uid === etat.mp.actuelle ? "true" : null, onClick: () => ouvrirMp(uid) },
          el("span", { classe: "mp-avatar" }, avatar(nomDe(uid), 28, uid), el("span", { classe: "point-statut sur-avatar", "data-statut": pres === "hors-ligne" ? "invisible" : pres })),
          el("span", { classe: "salon-nom", texte: nomDe(uid) }),
          aUnBrouillon(`mp:${uid}`) && uid !== etat.mp.actuelle ? el("span", { classe: "mp-brouillon", title: "Brouillon en attente", "aria-label": "Brouillon en attente" }, iconeEl("crayon")) : null,
          convEpinglee(uid) ? el("span", { classe: "mp-epingle", title: "Conversation épinglée", "aria-label": "Conversation épinglée" }, iconeEl("epingle")) : null,
          crochets.appelARejoindre?.(uid) ? el("span", { classe: "mp-appel-ouvert", title: "Appel en cours : tu peux le rejoindre", "aria-label": "Appel en cours" }, iconeEl("telephone")) : null,
          n ? el("span", { classe: "pastille", texte: String(Math.min(n, 99)), "aria-label": `${n} message${n > 1 ? "s" : ""} non lu${n > 1 ? "s" : ""}` }) : null);
      })));
  const total = nbNonLus() + nbEnAttente();
  $("#rail-mp-pastille").hidden = total === 0;
  $("#rail-mp-pastille").textContent = String(Math.min(total, 99));
}

/* ---------- Affichage : en-tête, messages, saisie ---------- */
/** « Rejoindre l'appel » : visible dans la conversation tant qu'un appel est ouvert avec cette personne et que je n'y suis pas. */
let minuteurRejoindre = 0;
function majRejoindre() {
  const b = $("#bouton-rejoindre-appel");
  if (!b) return;
  const uid = etat.vue === "mp" ? etat.mp.actuelle : null;
  const e = uid ? crochets.appelARejoindre?.(uid) : null;
  b.hidden = !e;
  clearInterval(minuteurRejoindre);
  if (!e) return;
  const texte = () => {
    const reste = e.finPerf != null ? Math.max(0, Math.ceil((e.finPerf - performance.now()) / 1000)) : null;
    $("#rejoindre-texte").textContent = reste == null ? "Rejoindre l'appel" : `Rejoindre l'appel · ${Math.floor(reste / 60)}:${String(reste % 60).padStart(2, "0")}`;
  };
  texte();
  if (e.finPerf != null) minuteurRejoindre = setInterval(() => { if (b.hidden) clearInterval(minuteurRejoindre); else texte(); }, 1000);
}

/** « 59 min », « 3 h », « 2 j » : le temps qu'il reste avant qu'un message éphémère s'efface. */
function resteTexte(expire) {
  const min = Math.max(0, Math.ceil((expire - Date.now()) / 60000));
  if (min < 1) return "< 1 min";
  if (min < 60) return `${min} min`;
  if (min < 48 * 60) return `${Math.ceil(min / 60)} h`;
  return `${Math.ceil(min / 1440)} j`;
}

/** Chaque seconde : on retire de l'écran les messages éphémères échus (le cœur les a déjà effacés du disque, ou va le faire). */
function balayerEchus() {
  const maintenant = Date.now();
  let touche = false;
  for (const [uid, l] of messages) {
    const garde = l.filter((m) => !m.expire_le || m.expire_le > maintenant);
    if (garde.length !== l.length) { messages.set(uid, garde); touche = true; }
  }
  if (touche && etat.vue === "mp") afficherMessages("aucun");
  else if (etat.vue === "mp") for (const n of document.querySelectorAll("#messages [data-expire]")) n.lastChild.textContent = resteTexte(Number(n.dataset.expire));
}

function afficherEntete() {
  const uid = etat.mp.actuelle;
  majRejoindre();
  $("#entete-symbole").hidden = true;
  $("#titre-salon").textContent = uid ? nomDe(uid) : "Messages privés";
  const ttl = uid ? ttlDe(uid) : 0;
  $("#sous-titre-salon").textContent = uid ? `Chiffré de bout en bout : seuls vous deux pouvez le lire${ttl ? ` · Éphémères : ${libelleDuree(ttl).toLowerCase()}` : ""}` : "";
  $("#bouton-membres").hidden = true;
  const ok = Boolean(uid);
  for (const id of ["#bouton-securite", "#bouton-appel-mp", "#bouton-video-mp"]) $(id).hidden = !ok;
  $("#bouton-securite").classList.toggle("verifie", Boolean(uid && securite.get(uid)?.verifie));
  $("#bouton-securite").title = securite.get(uid)?.verifie ? "Identité vérifiée" : "Vérifier le code de sécurité";
  const champ = $("#texte-message");
  champ.disabled = !ok;
  champ.placeholder = ok ? `Écrire à ${nomDe(uid)}…` : "Choisis une conversation";
  $("#bouton-joindre").disabled = !ok;
  $("#bouton-vocal").disabled = !ok;
  $("#bouton-envoyer").disabled = !ok || (champ.value.trim() === "" && F.pretes().length === 0) || F.enCours();
  $("#form-message").classList.toggle("inactif", !ok);
}

/** Bandeaux propres à la conversation : « l'autre envoie des messages éphémères » et le dernier message épinglé. */
function bandeauxPlus(uid) {
  const sortie = [];
  const derniere = [...(messages.get(uid) ?? [])].reverse().find((m) => !m.de_moi && m.expire_le);
  const duree = derniere ? dureeProche(derniere) : 0;
  if (duree && duree !== ttlDe(uid)) {
    sortie.push(el("div", { classe: "avert info", role: "status" },
      iconeEl("sablier"), el("span", { texte: `${nomDe(uid)} envoie des messages éphémères (${libelleDuree(duree).toLowerCase()}). Les tiens ne le sont pas.` }),
      el("button", { type: "button", classe: "bouton petit secondaire", texte: "Faire pareil", onClick: () => crochets.reglerEphemeres?.(uid, duree) })));
  }
  const epingles = epinglesMsg(uid).map((id) => (messages.get(uid) ?? []).find((m) => m.id === id)).filter(Boolean);
  if (epingles.length) {
    const dernier = epingles.at(-1);
    sortie.push(el("button", { type: "button", classe: "bandeau-epingle", title: "Voir les messages épinglés", onClick: () => crochets.voirEpingles?.(uid) },
      iconeEl("epingle"),
      el("span", { classe: "bandeau-epingle-texte" }, el("strong", { texte: epingles.length > 1 ? `${epingles.length} messages épinglés` : "Message épinglé" }), " ", dernier.texte !== "" ? dernier.texte.replace(/\s+/g, " ").slice(0, 90) : (dernier.piece?.nom ?? "Fichier"))));
  }
  return sortie;
}

function bandeaux(uid) {
  return etat.mp.avertissements.filter((a) => a.uid === uid).map((a) => el("div", { classe: "avert" + (a.grave ? " grave" : ""), role: "alert" },
    iconeEl("avertissement"), el("span", { texte: a.texte }),
    el("button", { type: "button", classe: "bouton petit secondaire", texte: "Vérifier", onClick: () => ouvrirSecurite(uid) }),
    el("button", { type: "button", classe: "bouton-rond petit", "aria-label": "Fermer cet avertissement", onClick: () => { etat.mp.avertissements = etat.mp.avertissements.filter((x) => x !== a); afficherMessages("aucun"); } }, iconeEl("croix"))));
}

export function afficherMessages(mode = "aucun") {
  if (etat.vue !== "mp") return;
  afficherEntete();
  const zone = $("#messages");
  const haut = zone.scrollTop, hauteur = zone.scrollHeight;
  const procheDuBas = hauteur - haut - zone.clientHeight < 140;
  zone.replaceChildren();
  const uid = etat.mp.actuelle;
  if (!uid) {
    zone.append(el("div", { classe: "vide" }, el("strong", { texte: "Messages privés" }),
      el("span", { classe: "doux", texte: "Cherche quelqu'un par son pseudo pour lui écrire : vos messages restent lisibles par vous deux seulement." }),
      el("button", { type: "button", classe: "bouton", texte: "Nouvelle conversation", onClick: () => crochets.nouvelleConversation?.() })));
    return;
  }
  zone.append(...bandeaux(uid), ...bandeauxPlus(uid));
  if (!charges.has(uid)) {
    zone.append(el("div", { classe: "vide" }, el("span", { classe: "doux", texte: "Chargement…" })));
    return;
  }
  const liste = messages.get(uid) ?? [];
  if (liste.length === 0) {
    zone.append(el("div", { classe: "vide" }, el("strong", { texte: `Conversation avec ${nomDe(uid)}` }),
      el("span", { classe: "doux", texte: "Personne d'autre ne peut lire ces messages, pas même le serveur. Écris le premier !" })));
    return;
  }
  const premierAnime = Math.max(0, liste.length - 14);
  liste.forEach((m, i) => {
    if (i === 0 || !memeJour(liste[i - 1].cree_le, m.cree_le)) zone.append(el("div", { classe: "separateur-jour", texte: jourRelatif(m.cree_le) }));
    const prec = liste[i - 1];
    const suite = prec && prec.de_moi === m.de_moi && memeJour(prec.cree_le, m.cree_le) && m.cree_le - prec.cree_le < 5 * 60000;
    const moi = m.de_moi;
    const pseudo = moi ? etat.moi.pseudo : nomDe(uid);
    const anime = (mode === "salon" && i >= premierAnime) || (mode === "nouveau" && i === liste.length - 1);
    const colonne = el("div", { classe: "msg-col" },
      !suite && !moi ? el("div", { classe: "msg-nom" }, el("strong", { classe: "pseudo-couleur", texte: pseudo }), el("span", { classe: "msg-heure", texte: heureDe(m.cree_le) })) : null,
      m.texte !== "" || !m.piece ? el("div", { classe: "bulle" }, ...contenuTexte(m.texte)) : null,
      F.elementPieceMp(m),
      m.expire_le || msgEpingle(uid, m.id)
        ? el("div", { classe: "msg-etiquettes" },
            msgEpingle(uid, m.id) ? el("span", { classe: "msg-etiquette", title: "Épinglé (pour toi seulement)" }, iconeEl("epingle"), "Épinglé") : null,
            m.expire_le ? el("span", { classe: "msg-etiquette", title: `S'efface le ${new Date(m.expire_le).toLocaleString("fr-FR")}`, "data-expire": m.expire_le }, iconeEl("sablier"), resteTexte(m.expire_le)) : null)
        : null);
    const actions = el("div", { classe: "msg-actions" }, el("span", { texte: heureDe(m.cree_le) }),
      boutonAction("epingle", msgEpingle(uid, m.id) ? "Retirer l'épingle" : "Épingler (pour toi seulement)", () => basculerMsgEpingle(uid, m.id)),
      m.texte !== "" ? boutonAction("transferer", "Transférer ce message", () => crochets.transferer?.({ texte: m.texte, de: pseudo, id: m.id, depuisMp: true })) : null,
      moi ? boutonAction("corbeille", "Supprimer ce message", () => supprimerMp(m), "supprimer") : null);
    const ligne = el("article", { classe: ["msg", moi ? "moi" : "autre", suite ? "suite" : "", anime ? "entree" : ""].filter(Boolean).join(" "), "data-id": m.id, vars: { "--i": Math.max(0, i - premierAnime) } });
    if (moi) ligne.append(actions, colonne);
    else ligne.append(el("div", { classe: "msg-avatar" }, !suite ? avatar(pseudo, 40, uid) : null), colonne, actions);
    zone.append(ligne);
  });
  if (mode === "nouveau") {
    const dernier = liste[liste.length - 1];
    if (dernier.de_moi || procheDuBas) zone.scrollTo({ top: zone.scrollHeight, behavior: animationsReduites() ? "auto" : "smooth" });
    else zone.scrollTop = haut;
  } else if (mode === "salon") zone.scrollTop = zone.scrollHeight;
  else zone.scrollTop = haut;
}

/* ---------- Actions ---------- */
export async function ouvrirMp(userId = null) {
  if (userId === etat.moi.id) { toast("Tu ne peux pas t'écrire à toi-même."); return; }
  etat.vue = "mp";
  etat.filId = null;
  etat.citationId = null;
  if (userId) {
    etat.mp.actuelle = userId;
    if (!etat.mp.conversations.includes(userId)) etat.mp.conversations = [userId, ...etat.mp.conversations];
  } else if (!etat.mp.actuelle || !etat.mp.conversations.includes(etat.mp.actuelle)) {
    etat.mp.actuelle = etat.mp.conversations[0] ?? null;
  }
  const uid = etat.mp.actuelle;
  D.notifier("salon", "ouverture-mp");
  afficherVue();
  afficherListe();
  afficherMessages("aucun");
  if (!uid) return;
  await connaitre(uid);
  etat.mp.nonLus.delete(uid);
  afficherListe();
  try {
    await chargerConversation(uid);
  } catch (e) {
    toast(phrase(e));
    charges.add(uid);
  }
  if (etat.vue === "mp" && etat.mp.actuelle === uid) {
    afficherEntete();
    afficherMessages("salon");
    cmd("mp_code", { avec: uid }).then((c) => { securite.set(uid, { verifie: c.verifie }); if (etat.mp.actuelle === uid) afficherEntete(); }).catch(() => {});
    if (!estTactile()) setTimeout(() => $("#texte-message").focus(), 60); // écran tactile : pas de clavier surprise
  }
}

/** Range un message qu'on vient d'envoyer et met l'écran à jour. */
function apresEnvoi(uid, r) {
  ajouter(r.message);
  retenirAvertissements(r.avertissements);
  remonter(uid);
  afficherListe();
  if (etat.vue === "mp" && etat.mp.actuelle === uid) afficherMessages("nouveau");
}

export async function envoyerMp(texte) {
  const propre = texte.trim();
  const uid = etat.mp.actuelle;
  const pieces = F.piecesMp();
  if ((!propre && pieces.length === 0) || !uid) return false;
  if (pieces.length === 0) {
    const ttl = ttlDe(uid);
    const envoi = () => cmd("mp_envoyer", { a: uid, texte: propre, ...(ttl > 0 ? { ttl } : {}) });
    // Connexion coupée : le message attend sur cet appareil et partira au retour du réseau (sortie.js).
    const r = await A.essayer(() => envoyerOuGarder({ genre: "mp", cible: uid, texte: propre }, envoi));
    if (!r) return false;
    if (!r.garde) apresEnvoi(uid, r);
    return true;
  }
  // Des fichiers : un message par fichier, le texte accompagne le premier.
  let legende = propre;
  for (const p of pieces) {
    const r = await A.essayer(() => F.envoyerFichierMp(uid, legende, { nom: p.nom, genre: p.genre, blob: p.blob, ttl: ttlDe(uid) }));
    if (!r) return legende === ""; // le premier a échoué : on rend le texte à la personne ; sinon il est déjà parti
    legende = "";
    F.retirer(p.cle);
    apresEnvoi(uid, r);
  }
  return true;
}

/** Envoie un texte à quelqu'un précis (transfert, message programmé), sans passer par la barre d'écriture. Lance une erreur si ça échoue. */
export async function envoyerTexteA(uid, texte) {
  const ttl = ttlDe(uid);
  const r = await cmd("mp_envoyer", { a: uid, texte: texte.trim(), ...(ttl > 0 ? { ttl } : {}) });
  apresEnvoi(uid, r);
  return r;
}

/** Un message vocal enregistré : il part tout de suite, comme un fichier. */
export async function envoyerVocalMp(v) {
  const uid = etat.mp.actuelle;
  if (!uid) return false;
  const r = await A.essayer(() => F.envoyerFichierMp(uid, "", { nom: v.nom, genre: v.genre, blob: v.blob, duree_ms: v.duree_ms, ttl: ttlDe(uid) }));
  if (!r) return false;
  apresEnvoi(uid, r);
  return true;
}

/** Ouvre une conversation et montre un message précis (résultat de recherche). */
export async function allerAuMessageMp(uid, id) {
  await ouvrirMp(uid);
  if (!(messages.get(uid) ?? []).some((m) => m.id === id)) {
    // Plus ancien que ce qui est affiché : on charge toute l'histoire de cette conversation.
    try { messages.set(uid, trier(await cmd("mp_conversation", { avec: uid, limite: 5000 }))); } catch (e) { toast(phrase(e)); return false; }
    afficherMessages("aucun");
  }
  await attendre(40);
  const noeud = $(`#messages [data-id="${CSS.escape(id)}"]`);
  if (!noeud) { toast("Ce message n'existe plus."); return false; }
  noeud.scrollIntoView({ block: "center", behavior: animationsReduites() ? "auto" : "smooth" });
  clignoter(noeud);
  return true;
}

/** Résumé court d'un message (notifications, aperçus) : le texte, ou ce que le fichier est. */
const resume = (m) => m.texte || (m.piece ? (m.piece.duree_ms != null ? "Message vocal" : `Fichier : ${m.piece.nom}`) : "");

/* ---------- Suppression ---------- */
async function supprimerMp(m) {
  const ok = await confirmer({ titre: "Supprimer ce message ?", texte: `Il disparaîtra aussi chez ${nomDe(m.conversation)}. Cette action est définitive.`, ok: "Supprimer", danger: true });
  if (!ok) return;
  const r = await A.essayer(() => cmd("mp_supprimer", { avec: m.conversation, message: m.id }));
  if (r === undefined) return;
  retirerLocal(m.conversation, m.id);
}

function retirerLocal(uid, id) {
  const l = messages.get(uid);
  if (!l) return;
  const i = l.findIndex((x) => x.id === id);
  if (i < 0) return;
  const noeud = $(`#messages [data-id="${CSS.escape(id)}"]`);
  l.splice(i, 1);
  const finir = () => { if (etat.vue === "mp" && etat.mp.actuelle === uid) afficherMessages("aucun"); };
  if (noeud && !animationsReduites()) { noeud.classList.add("sortie"); setTimeout(finir, 200); } else finir();
}

/** Arrivée de messages (poussée par le cœur : `concord-mp`). */
function aLArrivee(p) {
  if (!p) return;
  if (p.erreur) { if (etat.vue === "mp") toast(`Messages privés : ${p.erreur}`); return; }
  retenirAvertissements(p.avertissements);
  for (const x of p.supprimes ?? []) retirerLocal(x.conversation, x.id);
  let nouveau = false;
  for (const m of p.nouveaux ?? []) {
    const uid = m.conversation;
    const inconnu = !etat.mp.conversations.includes(uid);
    const nouveauMessage = charges.has(uid) ? ajouter(m) : true; // pas chargé : il sera lu avec l'historique
    if (!nouveauMessage) continue;
    nouveau = true;
    remonter(uid);
    connaitre(uid).then(afficherListe);
    const ouverte = etat.vue === "mp" && etat.mp.actuelle === uid && document.hasFocus();
    if (!m.de_moi) D.notifier("arrivee-mp", { uid, de: nomDe(uid), texte: resume(m) });
    if (!m.de_moi && !ouverte) {
      etat.mp.nonLus.set(uid, (etat.mp.nonLus.get(uid) ?? 0) + 1);
      if (inconnu || etat.vue !== "mp") toast(`Message privé de ${nomDe(uid)}`);
    }
  }
  if (!nouveau) { if (etat.vue === "mp") afficherMessages("aucun"); return; }
  afficherListe();
  D.notifier("nonlus");
  if (etat.vue === "mp") {
    const uid = etat.mp.actuelle;
    if (uid && document.hasFocus()) etat.mp.nonLus.delete(uid);
    afficherListe();
    afficherMessages("nouveau");
  }
}

/* ---------- Code de sécurité ---------- */
export async function ouvrirSecurite(uid = etat.mp.actuelle) {
  if (!uid) return;
  const nom = nomDe(uid);
  let c;
  try { c = await cmd("mp_code", { avec: uid }); } catch (e) { toast(phrase(e)); return; }
  securite.set(uid, { verifie: c.verifie });
  afficherEntete();
  ouvrirModale({
    titre: `Sécurité avec ${nom}`, classe: "",
    contenu(corps, m) {
      const grille = el("div", { classe: "code-securite", role: "group", "aria-label": "Code de sécurité", id: "code-securite" },
        ...c.code.split(" ").map((g) => el("span", { texte: g })));
      const etatTexte = el("p", { classe: c.verifie ? "verifie-oui" : "doux", id: "etat-securite", texte: c.verifie ? `✓ Tu as vérifié l'identité de ${nom}.` : `Tu n'as pas encore vérifié ${nom}.` });
      const bouton = el("button", { type: "button", classe: "bouton", id: "securite-ok", texte: "Les deux codes sont identiques", disabled: c.verifie, onClick: async () => {
        bouton.disabled = true;
        try {
          await cmd("mp_verifier", { avec: uid, code: c.code });
          securite.set(uid, { verifie: true });
          etat.mp.avertissements = etat.mp.avertissements.filter((a) => a.uid !== uid);
          toast(`${nom} est vérifié ✓`);
          m.fermer();
          afficherMessages("aucun");
        } catch (e) { bouton.disabled = false; etatTexte.textContent = phrase(e); }
      } });
      corps.append(el("div", { classe: "modale-form" },
        el("p", { classe: "modale-texte", texte: `Pour être sûr de parler à la vraie personne, compare ces chiffres avec ${nom} : en vrai, au téléphone, par un autre moyen que Concord. S'ils sont identiques, personne ne s'est glissé entre vous, pas même le serveur.` }),
        grille, etatTexte,
        el("p", { classe: "doux petit-texte", texte: `${c.nb_appareils_moi} appareil${c.nb_appareils_moi > 1 ? "s" : ""} chez toi, ${c.nb_appareils_lui} chez ${nom}. Le code change si l'un de vous ajoute ou change d'appareil.` }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() }), bouton)));
    },
  });
}

export function initMp() {
  crochets.ouvrirMp = ouvrirMp;
  crochets.presenceDe = (uid) => profils.get(uid)?.presence ?? etat.presences.get(uid)?.presence ?? null;
  $("#bouton-rejoindre-appel").addEventListener("click", () => {
    const e = crochets.appelARejoindre?.(etat.mp.actuelle);
    if (e) crochets.rejoindreAppel?.(e, false);
  });
  D.abonner("appels-ouverts", () => { majRejoindre(); afficherListe(); });
  crochets.envoyerMp = envoyerMp;
  crochets.envoyerVocalMp = envoyerVocalMp;
  crochets.allerAuMessageMp = allerAuMessageMp;
  $("#bouton-securite").addEventListener("click", () => ouvrirSecurite());
  $("#bouton-appel-mp").addEventListener("click", () => crochets.appeler?.(etat.mp.actuelle, false));
  $("#bouton-video-mp").addEventListener("click", () => crochets.appeler?.(etat.mp.actuelle, true));
  D.abonner("mp", aLArrivee);
  D.abonner("brouillons", () => afficherListe());
  D.abonner("epingles", () => { afficherListe(); if (etat.vue === "mp") afficherMessages("aucun"); });
  D.abonner("ephemeres", () => { if (etat.vue === "mp") { afficherEntete(); afficherMessages("aucun"); } });
  setInterval(balayerEchus, 1000);
  D.abonner("salon", (genre) => { if (genre !== "ouverture-mp") { afficherVue(); afficherListe(); } });
  D.abonner("presence", () => { for (const [id, p] of profils) { const v = etat.presences.get(id); if (v) profils.set(id, { ...p, ...v }); } afficherListe(); });
  D.abonner("tout", () => { messages.clear(); charges.clear(); profils.clear(); securite.clear(); afficherVue(); afficherListe(); });
  // Revenir sur la fenêtre : la conversation ouverte est lue.
  window.addEventListener("focus", () => {
    const uid = conversationOuverte();
    if (uid && etat.mp.nonLus.delete(uid)) { afficherListe(); D.notifier("nonlus"); }
  });
}
