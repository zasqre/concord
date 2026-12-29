// Tout ce que l'on peut FAIRE : charger des données du serveur, envoyer un message, réagir…
// Chaque action parle au serveur (par reseau.js) puis met à jour les données (donnees.js) ;
// les écrans, abonnés aux données, se redessinent tout seuls.

import { api, cmd, seg, ecouter, phrase, ErreurConcord } from "./reseau.js";
import * as D from "./donnees.js";
import { toast } from "./outils.js";

const { etat } = D;

/* Les 4 réactions de l'interface correspondent à de vrais emojis côté serveur. */
export const EMOJI = { coeur: "❤️", pouce: "👍", etoile: "⭐", sourire: "😄" };
export const CLE_DE_EMOJI = Object.fromEntries(Object.entries(EMOJI).map(([k, v]) => [v, k]));

/** Lance une action en montrant l'erreur à la personne au lieu de la laisser planter en silence. */
export async function essayer(fonction, { silencieux = false } = {}) {
  try {
    return await fonction();
  } catch (e) {
    if (!silencieux) toast(phrase(e), 4200);
    if (!(e instanceof ErreurConcord)) console.error(e);
    return undefined;
  }
}

/* ---------- Session ---------- */
export async function ouvrirSession(r) {
  // Les données sont remises à zéro à la déconnexion (main.js). On ne le refait PAS ici : le cœur est
  // déjà connecté, et ce qu'il a poussé entre-temps (des messages privés reçus pendant l'absence,
  // par exemple) serait effacé. Seul cas à nettoyer : une autre personne qui se connecte.
  if (etat.moi && etat.moi.id !== r.moi.id) D.reinitialiser();
  etat.moi = r.moi;
  etat.adresse = r.adresse;
  etat.appareilId = r.appareil_id;
  etat.statut = r.moi.statut ?? "en-ligne";
  D.retenirPseudo(r.moi.id, r.moi.pseudo);
  D.noterProfil(r.moi);
  await chargerCommunautes();
  chargerSocial().catch(() => {}); // pas bloquant : les demandes arriveront dès qu'elles sont lues
  D.notifier("moi");
}

export async function chargerMoi() {
  etat.moi = await cmd("moi");
  D.noterProfil(etat.moi);
  etat.statut = etat.moi.statut;
  D.notifier("moi");
}

/* ---------- Communautés ---------- */
export async function chargerCommunautes() {
  const liste = await api("GET", "/communautes");
  D.definirCommunautes(liste);
  await Promise.all(liste.map((c) => chargerDetail(c.id).catch(() => {})));
  if (!etat.commId && liste.length > 0) await choisirCommunaute(liste[0].id);
}

export async function chargerDetail(id) {
  return D.definirDetail(await api("GET", `/communautes/${id}`));
}

export async function chargerMembres(id) {
  const tous = [];
  let apres = "";
  for (let i = 0; i < 10; i++) {
    const page = await api("GET", `/communautes/${id}/membres?limite=100${apres ? `&apres=${apres}` : ""}`);
    tous.push(...page);
    if (page.length < 100) break;
    apres = page[page.length - 1].utilisateur.id;
  }
  D.definirMembres(id, tous);
}

export async function choisirCommunaute(id) {
  const c = D.trouverCommunaute(id);
  if (!c) return;
  etat.vue = "communaute";
  etat.commId = id;
  if (!c.detaillee) await chargerDetail(id);
  const salons = D.communauteActuelle().salons;
  const garde = salons.find((s) => s.id === etat.salonId && s.genre === "texte");
  const premier = garde ?? salons.find((s) => s.genre === "texte");
  etat.salonId = null;
  D.notifier("communautes");
  chargerMembres(id).catch(() => {});
  if (premier) await choisirSalon(premier.id);
  else D.notifier("salon");
}

export async function creerCommunaute(nom) {
  const d = await api("POST", "/communautes", { nom });
  D.definirDetail(d);
  await choisirCommunaute(d.communaute.id);
  return d;
}

export async function rejoindreAvecCode(code) {
  const propre = code.trim();
  const d = await api("POST", `/invitations/${seg(propre)}/rejoindre`, {});
  D.definirDetail(d);
  await choisirCommunaute(d.communaute.id);
  return d;
}

export async function creerSalon(commId, nom, genre, sujet = "") {
  const salon = await api("POST", `/communautes/${commId}/salons`, { nom, genre, ...(sujet ? { sujet } : {}) });
  D.appliquerEvenement({ t: "salon_maj", d: salon });
  if (genre === "texte") await choisirSalon(salon.id);
  return salon;
}

export async function quitterCommunaute(id) {
  await api("POST", `/communautes/${id}/quitter`, {});
  D.retirerCommunaute(id);
  const premiere = etat.communautes[0];
  if (premiere) await choisirCommunaute(premiere.id);
  else D.notifier("salon");
}

/* ---------- Salons et messages ---------- */
const TAILLE_PAGE = 50;

export async function choisirSalon(id) {
  const s = D.trouverSalon(id);
  if (!s || s.genre !== "texte") return;
  etat.vue = "communaute";
  etat.salonId = id;
  etat.citationId = null;
  etat.filId = null;
  D.marquerLu(id);
  D.notifier("salon", "ouverture");
  if (!etat.messages.get(id)?.charge) {
    try {
      const liste = await api("GET", `/salons/${id}/messages?limite=${TAILLE_PAGE}`);
      D.definirMessages(id, liste, { ancien: liste.length >= TAILLE_PAGE });
    } catch (e) {
      D.definirMessages(id, [], { ancien: false });
      throw e;
    }
  } else {
    D.notifier("messages", id, "salon");
  }
}

export async function chargerPlusAnciens(salonId) {
  const e = etat.messages.get(salonId);
  if (!e?.ancien || e.chargementAncien || e.liste.length === 0) return;
  e.chargementAncien = true;
  try {
    const liste = await api("GET", `/salons/${salonId}/messages?limite=${TAILLE_PAGE}&avant=${e.liste[0].id}`);
    D.ajouterAnciens(salonId, liste, { ancien: liste.length >= TAILLE_PAGE });
  } finally {
    e.chargementAncien = false;
  }
}

const nonce = () => crypto.randomUUID().replaceAll("-", "").slice(0, 24);

export async function envoyerMessage(texte, { reponseA = null, filDe = null, aussiDansSalon = false, fichiers = [], nonce: nonceFixe = null } = {}) {
  const salon = D.salonActuel();
  if (!salon) return null;
  const corps = { texte, nonce: nonceFixe ?? nonce() };
  if (fichiers.length) corps.fichiers = fichiers;
  if (reponseA) corps.reponse_a = reponseA;
  if (filDe) { corps.fil_de = filDe; corps.aussi_dans_salon = aussiDansSalon; }
  const m = await api("POST", `/salons/${salon.id}/messages`, corps);
  const r = D.ajouterMessage(m);
  return { message: m, ...r };
}

export async function envoyerDansFil(parentId, texte, aussiDansSalon) {
  const parent = D.listeDe(etat.salonId).find((m) => m.id === parentId);
  if (!parent) return null;
  const m = await api("POST", `/salons/${parent.salon_id}/messages`, {
    texte, nonce: nonce(), fil_de: parentId, aussi_dans_salon: aussiDansSalon,
  });
  D.ajouterMessage(m);
  return m;
}

export async function modifierMessage(id, texte) {
  D.remplacerMessage(await api("PATCH", `/messages/${id}`, { texte }));
}

export async function supprimerMessage(id) {
  await api("DELETE", `/messages/${id}`);
}

export async function basculerReaction(message, emoji) {
  const deja = message.reactions.find((r) => r.emoji === emoji)?.utilisateurs.includes(etat.moi.id);
  await api(deja ? "DELETE" : "PUT", `/messages/${message.id}/reactions/${seg(emoji)}`, deja ? null : {});
}

export async function chargerFil(parentId) {
  D.definirFil(parentId, await api("GET", `/messages/${parentId}/fil?limite=100`));
}

export async function chercher(commId, q, { salon = "", auteur = "", depuis = 0 } = {}) {
  const p = new URLSearchParams({ q, limite: "60" });
  if (salon) p.set("salon", salon);
  if (auteur) p.set("auteur", auteur);
  if (depuis) p.set("depuis", String(depuis));
  return api("GET", `/communautes/${commId}/recherche?${p}`);
}

/* ---------- Frappe (« … écrit ») ---------- */
let derniereFrappe = 0;
export function signalerFrappe() {
  const s = D.salonActuel();
  if (!s || Date.now() - derniereFrappe < 3000) return;
  derniereFrappe = Date.now();
  cmd("ws", { t: "frappe", d: { salon_id: s.id } }).catch(() => {});
}

/* ---------- Profil ---------- */
export async function modifierProfil(changements) {
  const moi = await api("PATCH", "/moi", changements);
  etat.moi = moi;
  D.noterProfil(moi);
  etat.statut = moi.statut;
  D.notifier("moi");
  return moi;
}

/* ---------- Contacts, demandes, invitations à une communauté ---------- */
export async function chargerContacts() {
  D.definirContacts(await api("GET", "/contacts"));
}
export async function chargerInvitationsRecues() {
  D.definirInvitationsRecues(await api("GET", "/invitations-recues"));
}
export async function chargerSocial() {
  await Promise.all([chargerContacts(), chargerInvitationsRecues()]);
}

/** Cherche des personnes par pseudo. Avec `pasDans`, écarte celles qui sont déjà dans cette communauté. */
export async function chercherPersonnes(q, pasDans = "") {
  const p = new URLSearchParams({ q });
  if (pasDans) p.set("pas_dans", pasDans);
  return api("GET", `/personnes?${p}`);
}
export const demanderContact = (uid) => api("PUT", `/contacts/${seg(uid)}`, {}).then(chargerContacts);
export const retirerContact = (uid) => api("DELETE", `/contacts/${seg(uid)}`).then(chargerContacts);

export async function inviterPersonne(commId, uid) {
  return api("POST", `/communautes/${seg(commId)}/inviter`, { utilisateur_id: uid });
}
export async function accepterInvitation(id) {
  const d = await api("POST", `/invitations-recues/${seg(id)}/acceptation`, {});
  D.definirDetail(d);
  await chargerInvitationsRecues();
  await choisirCommunaute(d.communaute.id);
  return d;
}
export const refuserInvitation = (id) => api("DELETE", `/invitations-recues/${seg(id)}`).then(chargerInvitationsRecues);

/* ---------- Flux en direct ---------- */
// Après une coupure, on rattrape ce qu'on a manqué : messages des salons ouverts, liste des communautés.
export async function rattraper() {
  await essayer(async () => {
    const liste = await api("GET", "/communautes");
    D.definirCommunautes(liste);
    await Promise.all(liste.map((c) => chargerDetail(c.id).catch(() => {})));
    for (const [salonId, e] of etat.messages) {
      if (!D.trouverSalon(salonId) || !e.charge) continue;
      const dernier = e.liste[e.liste.length - 1];
      const nouveaux = await api("GET", `/salons/${salonId}/messages?limite=100${dernier ? `&apres=${dernier.id}` : ""}`).catch(() => []);
      D.fusionnerRecents(salonId, nouveaux);
    }
    if (etat.commId) chargerMembres(etat.commId).catch(() => {});
    await chargerSocial().catch(() => {});
  }, { silencieux: true });
}

let ecoutes = [];
export async function brancherFlux() {
  ecoutes.forEach((f) => f());
  ecoutes = [];
  let dejaConnecte = false;
  ecoutes.push(await ecouter("concord-evt", ({ type, evenement }) => {
    if (type === "connecte") {
      etat.enLigne = true;
      D.notifier("connexion");
      if (dejaConnecte) rattraper();
      dejaConnecte = true;
    } else if (type === "perdu") {
      etat.enLigne = false;
      D.notifier("connexion");
    } else if (type === "session_terminee") {
      D.notifier("session-terminee");
    } else if (type === "serveur") {
      D.appliquerEvenement(evenement);
    }
  }));
  ecoutes.push(await ecouter("concord-mp", (p) => D.notifier("mp", p)));
}

export function arreterFlux() {
  ecoutes.forEach((f) => f());
  ecoutes = [];
}
