// La zone de messages d'un salon : affichage, envoi, réponses, réactions, modification, suppression.
// Les données viennent de donnees.js (mises à jour en direct) ; les actions de actions.js.

import { $, el, avatar, varsCouleur, heureDe, jourRelatif, memeJour, attendre, duree, animationsReduites, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { confirmer } from "./modale.js";
import * as F from "./fichiers.js";
import { elementSondage } from "./sondages.js";
import { avecEmojis } from "./emojis.js";
import { ouvrirSignalement } from "./signalements.js";
import { envoyerOuGarder, nouveauNonce } from "./sortie.js";

export { iconeEl };
export const etat = D.etat;
const { PERMS } = D;

// Les autres modules y branchent leurs fonctions : ainsi chat.js n'a pas besoin de les importer (pas de cycle).
export const crochets = {
  ouvrirFil: () => {}, fermerFil: () => {}, envoyerMp: async () => {}, envoyerVocalMp: async () => {}, allerAuMessageMp: async () => {}, ajoutCommunaute: () => {},
  ouvrirAdmin: () => {}, inviter: () => {}, parametresSalon: () => {}, rejoindreVocal: () => {}, quitterVocal: () => {},
  ouvrirMp: () => {}, carteMembre: () => {}, ouvrirRegles: () => {},
};

export const REACTIONS = [
  { id: "coeur", icone: "coeur", nom: "J'adore", emoji: A.EMOJI.coeur },
  { id: "pouce", icone: "pouce", nom: "D'accord", emoji: A.EMOJI.pouce },
  { id: "etoile", icone: "etoile", nom: "Génial", emoji: A.EMOJI.etoile },
  { id: "sourire", icone: "sourire", nom: "Drôle", emoji: A.EMOJI.sourire },
];

const ecart_groupe = 5 * 60 * 1000; // deux messages du même auteur à moins de 5 minutes se « collent »

export function abreger(texte, max) {
  const t = texte.replace(/\s+/g, " ").trim();
  return t.length > max ? t.slice(0, max - 1).trimEnd() + "…" : t;
}

export function boutonAction(icone, titre, onClick, extra = "") {
  const b = el("button", { type: "button", classe: `bouton-rond petit ${extra}`.trim(), title: titre, "aria-label": titre, onClick });
  b.append(iconeEl(icone));
  return b;
}

/** Le texte d'un message, avec les @mentions de gens qu'on connaît mises en évidence (jamais de HTML interprété). */
export function contenuTexte(texte) {
  const connus = new Set([...etat.pseudos.values()].map((p) => p.toLowerCase()));
  const re = /(^|[^\p{L}\p{N}_])@([\p{L}\p{N}_.-]{3,24})/gu;
  const noeuds = [];
  let fin = 0;
  for (const m of texte.matchAll(re)) {
    // le pseudo peut se terminer par un point de phrase : « @alice. » → on enlève les points/tirets finaux
    const nom = m[2].replace(/[.-]+$/, "");
    if (!connus.has(nom.toLowerCase())) continue;
    const debut = m.index + m[1].length;
    if (debut > fin) noeuds.push(texte.slice(fin, debut));
    noeuds.push(el("span", { classe: "mention", texte: `@${nom}` }));
    fin = debut + 1 + nom.length;
  }
  if (fin < texte.length) noeuds.push(texte.slice(fin));
  // Dans une communauté, « :nom: » devient l'émoji de cette communauté (s'il existe). Dans un message privé, il n'y en a pas.
  return avecEmojis(noeuds.length ? noeuds : [texte], etat.vue === "communaute" ? etat.commId : null);
}

/** Le pseudo, coloré (couleur du rôle s'il y en a une, sinon couleur calculée à partir du nom). */
export function elementPseudo(userId, pseudo, classe = "") {
  const nom = D.nomAffiche(userId, pseudo);
  const couleur = D.couleurRole(userId);
  return el("span", {
    classe: `pseudo-couleur ${classe}`.trim(),
    vars: varsCouleur(pseudo || nom),
    texte: nom,
    ...(couleur ? { style: `color: ${couleur}` } : {}),
  });
}

/* =========================================================
   Affichage
   ========================================================= */
let enEdition = null; // { id, texte }

export function afficherEntete() {
  if (etat.vue !== "communaute") return;
  const c = D.communauteActuelle();
  const salon = D.salonActuel();
  $("#entete-symbole").hidden = !salon;
  $("#entete-symbole").textContent = "#";
  $("#titre-salon").textContent = salon ? salon.nom : c ? c.nom : "Concord";
  $("#sous-titre-salon").textContent = salon
    ? salon.sujet || `${c.nb_membres} membre${c.nb_membres > 1 ? "s" : ""}`
    : "";
  for (const id of ["#bouton-securite", "#bouton-appel-mp", "#bouton-video-mp"]) $(id).hidden = true;
  $("#bouton-membres").hidden = !c;
  afficherSaisie();
}

/** Le bouton d'envoi est actif s'il y a du texte ou au moins un fichier prêt (et rien en cours d'envoi). */
export function majBoutonEnvoyer() {
  const champ = $("#texte-message");
  const rien = champ.value.trim() === "" && F.pretes().length === 0;
  $("#bouton-envoyer").disabled = champ.disabled || rien || F.enCours();
}

export function afficherSaisie() {
  if (etat.vue !== "communaute") return;
  const salon = D.salonActuel();
  const c = D.communauteActuelle();
  const champ = $("#texte-message");
  const droit = salon && D.peut(salon.mes_permissions, PERMS.ENVOYER_MESSAGES);
  const reglesAAccepter = Boolean(c?.regles) && !c.regles_acceptees;
  const peut = droit && !reglesAAccepter;
  champ.disabled = !peut;
  champ.placeholder = !salon
    ? "Choisis un salon pour écrire"
    : reglesAAccepter ? "Accepte les règles pour écrire"
    : !droit ? "Tu n'as pas le droit d'écrire dans ce salon" : `Écrire dans #${salon.nom}…`;
  $("#bandeau-regles").hidden = !(salon && reglesAAccepter);
  $("#bouton-joindre").hidden = false;
  $("#bouton-joindre").disabled = !peut;
  $("#bouton-vocal").disabled = !peut || !D.peut(salon?.mes_permissions, PERMS.JOINDRE_FICHIERS);
  majBoutonEnvoyer();
  $("#form-message").classList.toggle("inactif", !peut);
}

function ecranVide(titre, texte, boutons = []) {
  const logo = el("div", { classe: "logo", "data-logo": true });
  const boite = el("div", { classe: "vide" }, logo,
    el("strong", { texte: titre }),
    el("span", { classe: "doux", texte }),
    boutons.length ? el("div", { classe: "ligne vide-actions" }, ...boutons) : null
  );
  boite.querySelectorAll("[data-logo]").forEach((n) => {
    const m = $("#tpl-logo");
    n.replaceChildren(m.content.cloneNode(true));
  });
  return boite;
}

function elementCitation(m) {
  const a = m.apercu_reponse;
  const cible = a && D.listeDe(m.salon_id).some((x) => x.id === a.id);
  const contenu = a
    ? [iconeEl("repondre"), el("span", {}, "En réponse à ", el("strong", { texte: a.auteur_pseudo === etat.moi.pseudo ? "toi" : a.auteur_pseudo }), ` : « ${abreger(a.extrait, 80)} »`)]
    : [iconeEl("repondre"), el("span", { texte: "En réponse à un message supprimé" })];
  return el("button", {
    type: "button", classe: "msg-citation", disabled: !a,
    "aria-label": a ? "Aller au message cité" : false,
    onClick: () => a && allerAuMessage(m.salon_id, a.id),
  }, ...contenu);
}

function ligneReactions(m) {
  const pastilles = m.reactions.filter((r) => r.utilisateurs.length > 0).map((r) => {
    const moi = r.utilisateurs.includes(etat.moi.id);
    const cle = A.CLE_DE_EMOJI[r.emoji];
    const infos = REACTIONS.find((x) => x.id === cle);
    const noms = r.utilisateurs.map((u) => (D.estMoi(u) ? "toi" : D.nomAffiche(u))).join(", ");
    return el("button", {
      type: "button", classe: "reaction" + (moi ? " moi" : ""), "aria-pressed": String(moi),
      title: `${infos?.nom ?? r.emoji} : ${noms}`, "aria-label": `${infos?.nom ?? r.emoji}, ${r.utilisateurs.length}`,
      onClick: () => A.essayer(() => A.basculerReaction(m, r.emoji)),
    }, infos ? iconeEl(infos.icone) : el("span", { classe: "emoji-texte", texte: r.emoji }), el("span", { texte: String(r.utilisateurs.length) }));
  });
  if (pastilles.length === 0) return null;
  const ajout = el("button", {
    type: "button", classe: "reaction ajout", title: "Ajouter une réaction", "aria-label": "Ajouter une réaction",
    "data-picker-ouvre": true, onClick: (e) => ouvrirPicker(e.currentTarget, m),
  }, iconeEl("sourire"));
  return el("div", { classe: "reactions" }, ...pastilles, ajout);
}

function pastilleFil(m) {
  const n = m.nb_reponses_fil ?? 0;
  if (n === 0) return null;
  const fil = etat.fils.get(m.id);
  const vus = new Map();
  for (const r of fil ?? []) if (!vus.has(r.auteur_pseudo)) vus.set(r.auteur_pseudo, r.auteur_id);
  const auteurs = [...vus].slice(0, 3);
  return el("button", {
    type: "button", classe: "fil-pastille", "aria-label": `${n} réponse${n > 1 ? "s" : ""} dans le fil : ouvrir`,
    onClick: () => crochets.ouvrirFil(m.id),
  },
    auteurs.length ? el("span", { classe: "mini-avatars" }, ...auteurs.map(([nom, id]) => avatar(nom, 22, id))) : null,
    el("strong", { texte: `${n} réponse${n > 1 ? "s" : ""}` }),
    fil?.length ? el("span", { classe: "doux", texte: `Dernière à ${heureDe(fil[fil.length - 1].cree_le)}` }) : null
  );
}

function peutSupprimer(m) {
  const salon = D.salonActuel();
  return D.estMoi(m.auteur_id) || (salon && D.peut(salon.mes_permissions, PERMS.GERER_MESSAGES));
}

function zoneEdition(m) {
  const champ = el("input", { classe: "champ", type: "text", maxlength: "4000", value: enEdition.texte, "aria-label": "Modifier le message", spellcheck: "true" });
  champ.addEventListener("input", () => (enEdition.texte = champ.value));
  champ.addEventListener("keydown", async (e) => {
    if (e.key === "Escape") { e.stopPropagation(); enEdition = null; afficherMessages("aucun"); }
    else if (e.key === "Enter") {
      e.preventDefault();
      const t = champ.value.trim();
      if (!t) return;
      if (t === m.texte) { enEdition = null; afficherMessages("aucun"); return; }
      champ.disabled = true;
      const ok = await A.essayer(() => A.modifierMessage(m.id, t).then(() => true));
      if (ok) enEdition = null;
      afficherMessages("aucun");
    }
  });
  setTimeout(() => { champ.focus(); champ.setSelectionRange(champ.value.length, champ.value.length); }, 0);
  return el("div", { classe: "msg-edition" }, champ, el("span", { classe: "aide", texte: "Entrée pour enregistrer · Échap pour annuler" }));
}

function construireMessage(m, i, liste, premierAnime, mode) {
  const precedent = liste[i - 1];
  const moi = D.estMoi(m.auteur_id);
  const suite = Boolean(
    precedent && precedent.auteur_id === m.auteur_id && !m.reponse_a && memeJour(precedent.cree_le, m.cree_le) &&
    m.cree_le - precedent.cree_le < ecart_groupe && (precedent.auteur_id !== null)
  );
  const mentionne = !moi && etat.moi && D.mentionne(m.texte, etat.moi.pseudo);
  const anime = (mode === "salon" && i >= premierAnime) || (mode === "nouveau" && i === liste.length - 1);
  const classe = ["msg", moi ? "moi" : "autre", suite ? "suite" : "", anime ? "entree" : "", mentionne ? "mentionne" : "", etat.filId === m.id ? "dans-fil" : ""]
    .filter(Boolean).join(" ");

  const heure = heureDe(m.cree_le);
  const edition = enEdition?.id === m.id;
  const colonne = el("div", { classe: "msg-col" },
    !suite && !moi
      ? el("div", { classe: "msg-nom" }, elementPseudo(m.auteur_id, m.auteur_pseudo), el("span", { classe: "msg-heure", texte: heure }))
      : null,
    m.reponse_a ? elementCitation(m) : null,
    edition
      ? zoneEdition(m)
      : m.sondage ? elementSondage(m)
      : m.texte === "" && m.fichiers?.length
        ? null
        : el("div", { classe: "bulle" }, ...contenuTexte(m.texte), m.modifie_le ? el("span", { classe: "msg-modifie", texte: "(modifié)", title: `Modifié à ${heureDe(m.modifie_le)}` }) : null),
    edition ? null : F.elementPieces(m),
    ligneReactions(m),
    pastilleFil(m)
  );

  const peutReagir = D.peut(D.salonActuel()?.mes_permissions, PERMS.REAGIR);
  const boutonReagir = peutReagir ? boutonAction("sourire", "Réagir", (e) => ouvrirPicker(e.currentTarget, m)) : null;
  if (boutonReagir) boutonReagir.dataset.pickerOuvre = "";
  const actions = el("div", { classe: "msg-actions" },
    moi || suite ? el("span", { texte: heure }) : null,
    boutonReagir,
    boutonAction("repondre", "Répondre à ce message", () => definirCitation(m.id)),
    boutonAction("fil", "Répondre dans un fil", () => crochets.ouvrirFil(m.id)),
    moi && m.texte !== "" && !m.sondage ? boutonAction("crayon", "Modifier ce message", () => { enEdition = { id: m.id, texte: m.texte }; afficherMessages("aucun"); }) : null,
    m.texte !== "" && !m.sondage ? boutonAction("transferer", "Transférer ce message", () => crochets.transferer?.({ texte: m.texte, de: m.auteur_pseudo, id: m.id })) : null,
    !moi && m.auteur_id ? boutonAction("drapeau", "Signaler ce message", () => ouvrirSignalement(m)) : null,
    peutSupprimer(m) ? boutonAction("corbeille", "Supprimer ce message", (e) => supprimer(m, e.currentTarget.closest(".msg")), "supprimer") : null
  );

  const ligne = el("article", { classe, "data-id": m.id, vars: { "--i": Math.max(0, i - premierAnime) } });
  if (moi) ligne.append(actions, colonne);
  else ligne.append(el("div", { classe: "msg-avatar" }, !suite ? avatar(m.auteur_pseudo, 40, m.auteur_id) : null), colonne, actions);
  return ligne;
}

/**
 * mode : "salon"   → on vient d'ouvrir le salon : les derniers messages arrivent en cascade
 *        "nouveau" → un message vient d'arriver : seul le dernier est animé
 *        "aucun"   → simple mise à jour, sans animation (on garde la position de défilement)
 *        "anciens" → des messages plus anciens viennent d'être ajoutés en haut : on garde le même message à l'écran
 */
export function afficherMessages(mode = "aucun") {
  if (etat.vue !== "communaute") return;
  afficherEntete();
  const salon = D.salonActuel();
  const zone = $("#messages");
  const hautAvant = zone.scrollTop;
  const hauteurAvant = zone.scrollHeight;
  const procheDuBas = hauteurAvant - hautAvant - zone.clientHeight < 140;

  zone.replaceChildren();
  if (!salon) {
    const c = D.communauteActuelle();
    if (!c) {
      zone.append(ecranVide("Bienvenue sur Concord", "Crée ta première communauté, ou rejoins celle d'un ami avec un code d'invitation.", [
        el("button", { type: "button", classe: "bouton", texte: "Créer ou rejoindre", onClick: () => crochets.ajoutCommunaute() }),
      ]));
    } else {
      zone.append(ecranVide(c.nom, c.salons.some((s) => s.genre === "texte") ? "Choisis un salon à gauche." : "Cette communauté n'a pas encore de salon de discussion."));
    }
    return;
  }
  const e = etat.messages.get(salon.id);
  if (!e?.charge) {
    zone.append(el("div", { classe: "vide" }, el("span", { classe: "doux", texte: "Chargement des messages…" })));
    return;
  }
  const liste = e.liste;
  if (!D.peut(salon.mes_permissions, PERMS.LIRE_HISTORIQUE) && liste.length === 0) {
    zone.append(ecranVide("Historique masqué", "Tu vois les nouveaux messages, mais pas ceux d'avant ton arrivée."));
  } else if (liste.length === 0) {
    zone.append(ecranVide(`#${salon.nom} est vide`, "Écris le premier message pour lancer la conversation."));
    return;
  }

  if (e.ancien) {
    zone.append(el("button", {
      type: "button", classe: "bouton secondaire petit msg-charger", texte: "Voir les messages précédents",
      onClick: () => A.essayer(() => A.chargerPlusAnciens(salon.id)),
    }));
  }
  const premierAnime = Math.max(0, liste.length - 14);
  liste.forEach((m, i) => {
    if (i === 0 || !memeJour(liste[i - 1].cree_le, m.cree_le)) zone.append(el("div", { classe: "separateur-jour", texte: jourRelatif(m.cree_le) }));
    zone.append(construireMessage(m, i, liste, premierAnime, mode));
  });

  if (mode === "anciens") zone.scrollTop = hautAvant + (zone.scrollHeight - hauteurAvant);
  else if (mode === "nouveau") {
    const dernier = liste[liste.length - 1];
    if (D.estMoi(dernier?.auteur_id) || procheDuBas) zone.scrollTo({ top: zone.scrollHeight, behavior: animationsReduites() ? "auto" : "smooth" });
    else zone.scrollTop = hautAvant;
  } else if (mode === "salon") zone.scrollTop = zone.scrollHeight;
  else zone.scrollTop = hautAvant;
}

export function afficherFrappe() {
  const ligne = $("#ligne-frappe");
  if (etat.vue !== "communaute" || !etat.salonId) {
    ligne.replaceChildren();
    return;
  }
  const noms = D.ecrivains(etat.salonId);
  if (noms.length === 0) { ligne.replaceChildren(); return; }
  const texte = noms.length === 1 ? `${noms[0]} écrit` : noms.length === 2 ? `${noms[0]} et ${noms[1]} écrivent` : "Plusieurs personnes écrivent";
  ligne.replaceChildren(texte, " ", el("span", { classe: "pts" }, el("span", { texte: "•" }), el("span", { texte: "•" }), el("span", { texte: "•" })));
}

/* =========================================================
   Actions
   ========================================================= */
export async function envoyer(texte) {
  const propre = texte.trim();
  const pieces = F.pretes();
  if ((propre === "" && pieces.length === 0) || !D.salonActuel()) return false;
  const reponseA = etat.citationId;
  definirCitation(null);
  // Du texte seul peut attendre le retour du réseau (sortie.js) ; un fichier, non.
  const nonce = nouveauNonce();
  const salonId = D.salonActuel().id;
  const envoi = () => A.envoyerMessage(propre, { reponseA, fichiers: pieces.map((p) => p.id), nonce });
  const r = await A.essayer(() => (pieces.length === 0
    ? envoyerOuGarder({ genre: "salon", cible: salonId, texte: propre, reponse_a: reponseA, nonce }, envoi)
    : envoi()));
  if (!r) {
    if (reponseA) definirCitation(reponseA);
    return false;
  }
  F.vider();
  return true;
}

/** Envoie un message vocal dans le salon ouvert : le son part comme un fichier, porté par un message sans texte. */
export async function envoyerVocal(v) {
  if (!D.salonActuel()) return false;
  const r = await A.essayer(async () => {
    const p = await F.envoyerVocalSalon(v);
    return A.envoyerMessage("", { fichiers: [p.id] });
  });
  return Boolean(r);
}

async function supprimer(m, ligne) {
  const ok = await confirmer({
    titre: "Supprimer ce message ?", texte: D.estMoi(m.auteur_id) ? "Il disparaîtra pour tout le monde." : `Ce message de ${m.auteur_pseudo} disparaîtra pour tout le monde.`,
    ok: "Supprimer", danger: true,
  });
  if (!ok) return;
  ligne?.classList.add("sortie");
  await attendre(duree(220));
  await A.essayer(() => A.supprimerMessage(m.id));
  afficherMessages("aucun");
}

export function definirCitation(id) {
  const bandeau = $("#citation");
  const m = id ? D.listeDe(etat.salonId).find((x) => x.id === id) : null;
  etat.citationId = m ? id : null;
  if (!m) { bandeau.hidden = true; return; }
  $("#citation-texte").replaceChildren(
    "En réponse à ",
    el("strong", { texte: D.estMoi(m.auteur_id) ? "toi" : m.auteur_pseudo }),
    ` : « ${abreger(m.texte, 80)} »`
  );
  bandeau.hidden = false;
  $("#texte-message").focus();
}

/* ---------- Réactions ---------- */
let pickerPour = null;

function fermerPicker() {
  const p = $("#picker-reactions");
  if (!p) return;
  p.hidden = true;
  pickerPour = null;
}

function ouvrirPicker(ancre, m) {
  const p = $("#picker-reactions");
  if (!p.hidden && pickerPour === m.id) { fermerPicker(); return; }
  pickerPour = m.id;
  p.replaceChildren(
    ...REACTIONS.map((r) => {
      const actif = m.reactions.find((x) => x.emoji === r.emoji)?.utilisateurs.includes(etat.moi.id);
      const b = el("button", {
        type: "button", classe: "bouton-rond" + (actif ? " actif" : ""), role: "menuitemcheckbox",
        "aria-checked": String(Boolean(actif)), title: r.nom, "aria-label": r.nom,
        onClick: () => { A.essayer(() => A.basculerReaction(m, r.emoji)); fermerPicker(); },
      });
      b.append(iconeEl(r.icone));
      return b;
    })
  );
  p.hidden = false;
  const r = ancre.getBoundingClientRect();
  const x = Math.min(innerWidth - p.offsetWidth - 8, Math.max(8, r.left + r.width / 2 - p.offsetWidth / 2));
  let y = r.top - p.offsetHeight - 6;
  if (y < 8) y = r.bottom + 6;
  p.style.left = `${x}px`;
  p.style.top = `${y}px`;
  p.querySelector("button")?.focus({ preventScroll: true });
}

/* ---------- Aller à un message (depuis la recherche ou une citation) ---------- */
export function clignoter(noeud) {
  if (!noeud) return;
  noeud.classList.remove("flash");
  void noeud.offsetWidth;
  noeud.classList.add("flash");
  setTimeout(() => noeud.classList.remove("flash"), 2000);
}

export async function allerAuMessage(salonId, id) {
  const salon = D.trouverSalon(salonId);
  if (!salon) return false;
  const comm = D.communauteDuSalon(salonId);
  if (comm.id !== etat.commId) await A.choisirCommunaute(comm.id);
  if (etat.salonId !== salonId || etat.vue !== "communaute") await A.choisirSalon(salonId);
  // Si le message est plus ancien que ce qui est chargé, on remonte (jusqu'à 10 pages).
  for (let i = 0; i < 10 && !D.listeDe(salonId).some((m) => m.id === id) && etat.messages.get(salonId)?.ancien; i++) {
    await A.chargerPlusAnciens(salonId);
  }
  await attendre(30);
  const noeud = $(`#messages [data-id="${CSS.escape(id)}"]`);
  if (!noeud) {
    toast("Ce message est trop ancien pour être affiché ici.");
    return false;
  }
  noeud.scrollIntoView({ block: "center", behavior: animationsReduites() ? "auto" : "smooth" });
  clignoter(noeud);
  return true;
}

export function clignoterDansFil(id) {
  clignoter($(`#fil [data-id="${CSS.escape(id)}"]`));
}

/* =========================================================
   Branchements
   ========================================================= */
export function initChat() {
  document.addEventListener("click", (e) => {
    const p = $("#picker-reactions");
    if (!p.hidden && !p.contains(e.target) && !e.target.closest("[data-picker-ouvre]")) fermerPicker();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !$("#picker-reactions").hidden) { fermerPicker(); e.stopPropagation(); }
  }, true);
  $("#citation-annuler").addEventListener("click", () => { definirCitation(null); $("#texte-message").focus(); });
  $("#texte-message").addEventListener("keydown", (e) => {
    if (e.key === "Escape" && etat.citationId) { definirCitation(null); e.stopPropagation(); }
  });
  F.surChangement(majBoutonEnvoyer);
  $("#texte-message").addEventListener("input", () => {
    majBoutonEnvoyer();
    if (etat.vue === "communaute" && $("#texte-message").value.trim()) A.signalerFrappe();
  });
  // Défiler tout en haut : on charge la suite de l'historique.
  $("#messages").addEventListener("scroll", () => {
    const z = $("#messages");
    const e = etat.messages.get(etat.salonId);
    if (etat.vue === "communaute" && z.scrollTop < 40 && e?.ancien && !e.chargementAncien) {
      A.essayer(() => A.chargerPlusAnciens(etat.salonId), { silencieux: true });
    }
  }, { passive: true });

  D.abonner("messages", (salonId, genre) => {
    if (salonId !== etat.salonId) return;
    afficherMessages(genre === "salon" ? "salon" : genre === "nouveau" ? "nouveau" : genre === "anciens" ? "anciens" : "aucun");
  });
  D.abonner("salon", (genre) => { afficherMessages(genre === "ouverture" ? "aucun" : "salon"); afficherFrappe(); });
  D.abonner("communautes", () => { afficherEntete(); if (etat.vue === "communaute" && etat.messages.get(etat.salonId)?.charge) afficherMessages("aucun"); });
  D.abonner("membres", (commId) => { if (commId === etat.commId) afficherMessages("aucun"); });
  D.abonner("emojis", (commId) => { if (commId === etat.commId && etat.vue === "communaute" && etat.messages.get(etat.salonId)?.charge) afficherMessages("aucun"); });
  D.abonner("salon-supprime", (id) => { if (!etat.salonId && etat.vue === "communaute") {
    const premier = D.communauteActuelle()?.salons.find((s) => s.genre === "texte");
    if (premier) A.essayer(() => A.choisirSalon(premier.id)); else afficherMessages("aucun");
  } });
  D.abonner("frappe", (salonId) => { if (salonId === etat.salonId) afficherFrappe(); });
  setInterval(afficherFrappe, 1000); // la phrase « écrit… » disparaît toute seule
}
