// Les données de l'application : ce que le serveur nous a dit, et comment chaque événement en direct
// les met à jour. Ce fichier ne touche NI à l'écran NI au réseau : on peut donc le tester seul
// (voir tests/donnees.test.mjs). Les écrans s'abonnent avec abonner() et se redessinent quand ça change.

export const PERMS = {
  VOIR_SALON: 1 << 0, ENVOYER_MESSAGES: 1 << 1, LIRE_HISTORIQUE: 1 << 2, REAGIR: 1 << 3,
  GERER_MESSAGES: 1 << 4, CONNEXION_VOCALE: 1 << 5, PARLER: 1 << 6, VIDEO: 1 << 7,
  PARTAGE_ECRAN: 1 << 8, COUPER_AUTRES: 1 << 9, CREER_INVITATION: 1 << 10, EXCLURE: 1 << 11,
  BANNIR: 1 << 12, METTRE_EN_SOURDINE: 1 << 13, GERER_SALONS: 1 << 14, GERER_ROLES: 1 << 15,
  GERER_COMMUNAUTE: 1 << 16, VOIR_JOURNAL: 1 << 17, ADMINISTRATEUR: 1 << 18,
  JOINDRE_FICHIERS: 1 << 19, CHANGER_SURNOM: 1 << 20, GERER_BOTS: 1 << 21,
};
export const PERMS_TOUTES = (1 << 22) - 1;

export const peut = (droits, bit) => ((droits | 0) & (bit | PERMS.ADMINISTRATEUR)) !== 0;

export const etat = creerEtat();

/** Rempli par images.js : appelé chaque fois qu'on apprend le profil de quelqu'un (versions de sa photo et de sa bannière). */
export const crochetsDonnees = { profil: null };
export const noterProfil = (u) => { if (u?.id) crochetsDonnees.profil?.(u); };

function creerEtat() {
  return {
    moi: null,
    adresse: "",
    appareilId: "",
    enLigne: true, // la connexion en direct fonctionne-t-elle ?
    vue: "communaute", // "communaute" | "mp"
    communautes: [], // chacune : { id, nom, proprietaire_id, cree_le, mes_permissions, salons, roles, nb_membres, membres }
    commId: null,
    salonId: null,
    messages: new Map(), // salonId → { liste, ancien, charge }
    signalements: new Map(), // communauté → nombre de signalements à traiter (pour ceux qui peuvent les traiter)
    fils: new Map(), // messageId → [réponses]
    frappes: new Map(), // salonId → Map(userId → fin en ms)
    nonLus: new Map(), // salonId → { n, mention }
    voix: new Map(), // salonId → participants
    presences: new Map(), // userId → { presence, statut_texte }
    pseudos: new Map(), // userId → pseudo
    vus: new Set(), // ids de messages déjà comptés (évite de compter deux fois un message qui arrive par deux chemins)
    citationId: null,
    filId: null,
    statut: "en-ligne",
    // Messages privés chiffrés
    mp: { conversations: [], actuelle: null, nonLus: new Map(), avertissements: [] },
    // Contacts, demandes et invitations reçues (voir actions.js : chargerSocial)
    social: { contacts: [], recues: [], envoyees: [], invitations: [], charge: false },
  };
}

export function reinitialiser() {
  Object.assign(etat, creerEtat());
  notifier("tout");
}

/* ---------- Abonnements ---------- */
const abonnes = new Map();
export function abonner(sujet, fn) {
  if (!abonnes.has(sujet)) abonnes.set(sujet, new Set());
  abonnes.get(sujet).add(fn);
  return () => abonnes.get(sujet)?.delete(fn);
}
export function notifier(sujet, ...args) {
  for (const f of abonnes.get(sujet) ?? []) {
    try { f(...args); } catch (e) { console.error(`abonné « ${sujet} » :`, e); }
  }
}

/* ---------- Accès rapides ---------- */
export const trouverCommunaute = (id) => etat.communautes.find((c) => c.id === id) ?? null;
export const communauteActuelle = () => trouverCommunaute(etat.commId);
export const salonsDe = (c) => c?.salons ?? [];
export const salonActuel = () => salonsDe(communauteActuelle()).find((s) => s.id === etat.salonId) ?? null;
export function communauteDuSalon(salonId) {
  return etat.communautes.find((c) => c.salons.some((s) => s.id === salonId)) ?? null;
}
export function trouverSalon(salonId) {
  for (const c of etat.communautes) {
    const s = c.salons.find((x) => x.id === salonId);
    if (s) return s;
  }
  return null;
}
export const estMoi = (id) => Boolean(etat.moi) && id === etat.moi.id;
export const pseudoDe = (id) => etat.pseudos.get(id) ?? "quelqu'un";
export function retenirPseudo(id, pseudo) {
  if (id && pseudo) etat.pseudos.set(id, pseudo);
}
export const droitsDansCommunaute = () => communauteActuelle()?.mes_permissions ?? 0;
export const droitsDansSalon = () => salonActuel()?.mes_permissions ?? 0;

const trierSalons = (liste) => liste.sort((a, b) => a.position - b.position || a.nom.localeCompare(b.nom, "fr"));

/* ---------- Communautés ---------- */
function enrichir(c, ancienne) {
  return {
    ...c,
    salons: ancienne?.salons ?? [],
    roles: ancienne?.roles ?? [],
    nb_membres: ancienne?.nb_membres ?? 0,
    membres: ancienne?.membres ?? null,
    detaillee: ancienne?.detaillee ?? false,
  };
}

export function definirCommunautes(liste) {
  etat.communautes = liste.map((c) => enrichir(c, trouverCommunaute(c.id)));
  if (etat.commId && !trouverCommunaute(etat.commId)) {
    etat.commId = null;
    etat.salonId = null;
  }
  notifier("communautes");
}

/** Reçoit le « détail » d'une communauté (salons, rôles, nombre de membres). */
export function definirDetail(d) {
  let c = trouverCommunaute(d.communaute.id);
  if (!c) {
    c = enrichir(d.communaute);
    etat.communautes.push(c);
  } else {
    Object.assign(c, d.communaute);
  }
  c.salons = trierSalons([...d.salons]);
  c.roles = [...d.roles].sort((a, b) => b.position - a.position);
  c.nb_membres = d.nb_membres;
  c.detaillee = true;
  notifier("communautes");
  return c;
}

export function definirMembres(commId, liste) {
  const c = trouverCommunaute(commId);
  if (!c) return;
  c.membres = new Map(liste.map((m) => [m.utilisateur.id, m]));
  for (const m of liste) {
    retenirPseudo(m.utilisateur.id, m.utilisateur.pseudo);
    noterProfil(m.utilisateur);
    etat.presences.set(m.utilisateur.id, { presence: m.utilisateur.presence, statut_texte: m.utilisateur.statut_texte });
  }
  notifier("membres", commId);
}

export function retirerCommunaute(id) {
  etat.communautes = etat.communautes.filter((c) => c.id !== id);
  if (etat.commId === id) {
    etat.commId = null;
    etat.salonId = null;
  }
  notifier("communautes");
}

/* ---------- Contacts, demandes et invitations ---------- */
export function definirContacts(c) {
  etat.social.contacts = c.contacts ?? [];
  etat.social.recues = c.recues ?? [];
  etat.social.envoyees = c.envoyees ?? [];
  etat.social.charge = true;
  for (const u of [...etat.social.contacts, ...etat.social.recues, ...etat.social.envoyees]) { retenirPseudo(u.id, u.pseudo); noterProfil(u); }
  notifier("social");
}

export function definirInvitationsRecues(liste) {
  etat.social.invitations = liste ?? [];
  notifier("social");
}

/** Les champs d'un profil qui changent en direct (la présence a son propre événement). */
const CHAMPS_PROFIL = ["pseudo", "apropos", "avatar", "banniere", "couleur", "bot"];

/** Quelqu'un a changé sa photo, sa bannière, sa couleur… : on met à jour chaque endroit où il apparaît. */
export function appliquerProfil(u) {
  if (!u?.id) return;
  const copier = (cible) => {
    if (cible) for (const k of CHAMPS_PROFIL) if (k in u) cible[k] = u[k];
  };
  retenirPseudo(u.id, u.pseudo);
  noterProfil(u);
  if (etat.moi?.id === u.id) copier(etat.moi);
  for (const c of etat.communautes) copier(c.membres?.get(u.id)?.utilisateur);
  for (const l of [etat.social.contacts, etat.social.recues, etat.social.envoyees]) copier(l.find((x) => x.id === u.id));
  notifier("profil", u);
}

/* ---------- Qui est qui (surnom, rôle, couleur) dans la communauté ouverte ---------- */
export const membreDe = (userId, c = communauteActuelle()) => c?.membres?.get(userId) ?? null;

/** Le nom à montrer : le surnom choisi dans cette communauté, sinon le pseudo. */
export function nomAffiche(userId, secours = "") {
  const m = membreDe(userId);
  return m?.surnom || m?.utilisateur.pseudo || pseudoDe(userId) || secours;
}

/** Couleur du rôle le plus haut qui en a une (ou null). */
export function couleurRole(userId, c = communauteActuelle()) {
  const m = membreDe(userId, c);
  if (!m || !c) return null;
  const rangs = c.roles.filter((r) => !r.defaut && r.couleur && m.roles.includes(r.id));
  rangs.sort((a, b) => b.position - a.position);
  return rangs[0]?.couleur ?? null;
}

/* ---------- Messages ---------- */
export const listeDe = (salonId) => etat.messages.get(salonId)?.liste ?? [];

// Les identifiants du serveur sont triés dans l'ordre d'écriture : on range les messages par identifiant.
function inserer(liste, m) {
  const i = liste.findIndex((x) => x.id === m.id);
  if (i >= 0) {
    liste[i] = m;
    return false;
  }
  let pos = liste.length;
  while (pos > 0 && liste[pos - 1].id > m.id) pos--;
  liste.splice(pos, 0, m);
  return true;
}

function retenirAuteur(m) {
  retenirPseudo(m.auteur_id, m.auteur_pseudo);
}

/** Remplace les messages d'un salon (première ouverture). */
export function definirMessages(salonId, liste, { ancien }) {
  liste.forEach(retenirAuteur);
  etat.messages.set(salonId, { liste: [...liste], ancien, charge: true });
  notifier("messages", salonId, "salon");
}

/** Ajoute des messages plus anciens en haut (« charger plus »). */
export function ajouterAnciens(salonId, liste, { ancien }) {
  const e = etat.messages.get(salonId);
  if (!e) return;
  liste.forEach(retenirAuteur);
  for (const m of liste) inserer(e.liste, m);
  e.ancien = ancien;
  notifier("messages", salonId, "anciens");
}

/** Ajoute des messages plus récents (rattrapage après une coupure). */
export function fusionnerRecents(salonId, liste) {
  const e = etat.messages.get(salonId);
  if (!e) return 0;
  let n = 0;
  for (const m of liste) {
    retenirAuteur(m);
    if (inserer(e.liste, m)) n++;
  }
  if (n) notifier("messages", salonId, "recents");
  return n;
}

export function definirFil(parentId, liste) {
  liste.forEach(retenirAuteur);
  etat.fils.set(parentId, [...liste]);
  notifier("fil", parentId);
}

const compterVu = (id) => {
  if (etat.vus.has(id)) return false;
  etat.vus.add(id);
  if (etat.vus.size > 5000) etat.vus.delete(etat.vus.values().next().value); // on oublie les plus anciens
  return true;
};

/**
 * Un message vient d'être créé (par moi ou par quelqu'un d'autre, par la réponse du serveur ou par l'événement en direct).
 * Renvoie { nouveau, dansSalon } pour que l'écran sache s'il doit animer ou prévenir.
 */
export function ajouterMessage(m) {
  retenirAuteur(m);
  const nouveau = compterVu(m.id);
  let dansSalon = false;

  if (m.fil_de) {
    const fil = etat.fils.get(m.fil_de);
    if (fil) {
      inserer(fil, m);
      notifier("fil", m.fil_de);
    }
    if (nouveau) {
      const parent = listeDe(m.salon_id).find((x) => x.id === m.fil_de);
      if (parent) {
        parent.nb_reponses_fil = (parent.nb_reponses_fil ?? 0) + 1;
        notifier("messages", m.salon_id, "maj");
      }
    }
  }
  if (!m.fil_de || m.aussi_dans_salon) {
    const e = etat.messages.get(m.salon_id);
    if (e) {
      dansSalon = inserer(e.liste, m);
      if (dansSalon) notifier("messages", m.salon_id, "nouveau");
    }
  }
  if (nouveau && !estMoi(m.auteur_id)) {
    // Pour les notifications de bureau (qui décident elles-mêmes si la fenêtre est devant ou non).
    if (!m.fil_de || m.aussi_dans_salon) notifier("arrivee", { message: m, mention: Boolean(etat.moi && mentionne(m.texte ?? "", etat.moi.pseudo)) });
    if (!salonSousLesYeux(m.salon_id)) {
      const u = etat.nonLus.get(m.salon_id) ?? { n: 0, mention: false };
      u.n++;
      if (etat.moi && mentionne(m.texte, etat.moi.pseudo)) u.mention = true;
      etat.nonLus.set(m.salon_id, u);
      notifier("nonlus", m.salon_id);
    }
  }
  const frappes = etat.frappes.get(m.salon_id);
  if (frappes?.delete(m.auteur_id)) notifier("frappe", m.salon_id);
  return { nouveau, dansSalon };
}

export const mentionne = (texte, pseudo) =>
  new RegExp(`(^|[^\\p{L}\\p{N}_])@${pseudo.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?![\\p{L}\\p{N}_])`, "iu").test(texte);

export function remplacerMessage(m) {
  retenirAuteur(m);
  const e = etat.messages.get(m.salon_id);
  if (e) {
    const i = e.liste.findIndex((x) => x.id === m.id);
    if (i >= 0) e.liste[i] = m;
  }
  if (m.fil_de) {
    const fil = etat.fils.get(m.fil_de);
    const i = fil?.findIndex((x) => x.id === m.id) ?? -1;
    if (i >= 0) fil[i] = m;
    notifier("fil", m.fil_de);
  }
  notifier("messages", m.salon_id, "maj");
}

export function retirerMessage(salonId, id, filDe) {
  const e = etat.messages.get(salonId);
  if (e) {
    const i = e.liste.findIndex((x) => x.id === id);
    if (i >= 0) e.liste.splice(i, 1);
    // Si le message supprimé était le parent d'un fil, son fil disparaît avec lui.
    etat.fils.delete(id);
  }
  if (filDe) {
    const fil = etat.fils.get(filDe);
    const i = fil?.findIndex((x) => x.id === id) ?? -1;
    if (i >= 0) {
      fil.splice(i, 1);
      notifier("fil", filDe);
    }
    const parent = e?.liste.find((x) => x.id === filDe);
    if (parent && parent.nb_reponses_fil > 0) parent.nb_reponses_fil--;
  }
  etat.vus.delete(id);
  if (etat.citationId === id) etat.citationId = null;
  if (etat.filId === id) etat.filId = null;
  notifier("messages", salonId, "suppression", id);
}

export function majReactions(salonId, messageId, reactions) {
  const m = listeDe(salonId).find((x) => x.id === messageId);
  if (m) m.reactions = reactions;
  for (const fil of etat.fils.values()) {
    const r = fil.find((x) => x.id === messageId);
    if (r) r.reactions = reactions;
  }
  notifier("messages", salonId, "maj");
}

/* ---------- Non lus, frappes ---------- */
export function marquerLu(salonId) {
  if (etat.nonLus.delete(salonId)) notifier("nonlus", salonId);
}

/** Le salon est-il vraiment sous les yeux ? Fenêtre au premier plan et, sur téléphone, panneau « conversation » affiché
 *  (sur la liste, ou écran verrouillé, un message qui arrive n'est pas lu). */
export function salonSousLesYeux(salonId) {
  if (etat.vue !== "communaute" || !salonId || etat.salonId !== salonId) return false;
  if (typeof document === "undefined") return true;
  if (document.hidden) return false;
  const tel = typeof matchMedia === "function" && matchMedia("(max-width: 700px)").matches;
  const panneau = document.getElementById("ecran-chat")?.dataset.panneau ?? "liste";
  return !(tel && panneau !== "conversation");
}

/** À appeler quand on revient sur l'appli ou sur la conversation : ce qui est arrivé pendant l'absence est maintenant vu. */
export function lireSalonAffiche() {
  if (etat.salonId && salonSousLesYeux(etat.salonId)) marquerLu(etat.salonId);
}

export function quelquunEcrit(salonId, userId, maintenant = Date.now()) {
  if (estMoi(userId)) return;
  if (!etat.frappes.has(salonId)) etat.frappes.set(salonId, new Map());
  etat.frappes.get(salonId).set(userId, maintenant + 5000);
  notifier("frappe", salonId);
}

/** Les pseudos de ceux qui écrivent en ce moment dans ce salon. */
export function ecrivains(salonId, maintenant = Date.now()) {
  const m = etat.frappes.get(salonId);
  if (!m) return [];
  for (const [id, fin] of m) if (fin <= maintenant) m.delete(id);
  return [...m.keys()].map(pseudoDe);
}

/* ---------- L'événement en direct, un par un ---------- */
export function appliquerEvenement(evt) {
  const { t, d } = evt ?? {};
  switch (t) {
    case "message_cree": ajouterMessage(d); break;
    case "message_modifie": remplacerMessage(d); break;
    case "message_supprime": retirerMessage(d.salon_id, d.id, d.fil_de); break;
    case "reaction_maj": majReactions(d.salon_id, d.message_id, d.reactions); break;

    case "salon_maj": {
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      const i = c.salons.findIndex((s) => s.id === d.id);
      if (i >= 0) c.salons[i] = d; else c.salons.push(d);
      trierSalons(c.salons);
      notifier("communautes");
      break;
    }
    case "salon_supprime": {
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      c.salons = c.salons.filter((s) => s.id !== d.id);
      etat.messages.delete(d.id);
      etat.voix.delete(d.id);
      etat.nonLus.delete(d.id);
      if (etat.salonId === d.id) etat.salonId = null;
      notifier("communautes");
      notifier("salon-supprime", d.id);
      break;
    }
    case "communaute_maj": {
      const c = trouverCommunaute(d.id);
      if (c) Object.assign(c, d);
      else etat.communautes.push(enrichir(d));
      notifier("communautes");
      break;
    }
    case "communaute_supprimee":
      retirerCommunaute(d.id);
      notifier("communaute-supprimee", d.id);
      break;
    case "membre_maj": {
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      retenirPseudo(d.membre.utilisateur.id, d.membre.utilisateur.pseudo);
      noterProfil(d.membre.utilisateur);
      if (c.membres) {
        if (!c.membres.has(d.membre.utilisateur.id)) c.nb_membres++;
        c.membres.set(d.membre.utilisateur.id, d.membre);
      } else {
        c.nb_membres++;
      }
      notifier("membres", d.communaute_id);
      break;
    }
    case "membre_parti": {
      if (estMoi(d.utilisateur_id)) {
        const c = trouverCommunaute(d.communaute_id);
        retirerCommunaute(d.communaute_id);
        notifier("exclu", c, d.raison);
        break;
      }
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      if (c.membres?.delete(d.utilisateur_id) || !c.membres) c.nb_membres = Math.max(0, c.nb_membres - 1);
      notifier("membres", d.communaute_id);
      break;
    }
    case "role_maj": {
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      const i = c.roles.findIndex((r) => r.id === d.id);
      if (i >= 0) c.roles[i] = d; else c.roles.push(d);
      c.roles.sort((a, b) => b.position - a.position);
      notifier("communautes");
      break;
    }
    case "role_supprime": {
      const c = trouverCommunaute(d.communaute_id);
      if (!c) break;
      c.roles = c.roles.filter((r) => r.id !== d.id);
      c.membres?.forEach((m) => (m.roles = m.roles.filter((r) => r !== d.id)));
      notifier("communautes");
      notifier("membres", d.communaute_id);
      break;
    }
    case "presence": {
      etat.presences.set(d.utilisateur_id, { presence: d.presence, statut_texte: d.statut_texte });
      for (const c of etat.communautes) {
        const m = c.membres?.get(d.utilisateur_id);
        if (m) {
          m.utilisateur.presence = d.presence;
          m.utilisateur.statut_texte = d.statut_texte;
        }
      }
      notifier("presence", d.utilisateur_id);
      break;
    }
    case "profil_maj": appliquerProfil(d); break;
    case "bots_maj": notifier("bots", d.communaute_id); break;
    case "evenements_maj": notifier("evenements", d.communaute_id); break;
    case "evenement_rappel": notifier("evenement-rappel", d); break;
    case "sondage_maj": {
      const m = listeDe(d.salon_id).find((x) => x.id === d.message_id);
      if (m) { m.sondage = d.sondage; notifier("messages", d.salon_id, "maj"); }
      break;
    }
    case "contacts_maj": notifier("contacts-a-recharger"); break;
    case "invitations_maj": notifier("invitations-a-recharger"); break;
    case "frappe": quelquunEcrit(d.salon_id, d.utilisateur_id); break;
    case "voix_etat":
      if (d.participants.length === 0) etat.voix.delete(d.salon_id);
      else etat.voix.set(d.salon_id, d.participants);
      d.participants.forEach((p) => retenirPseudo(p.utilisateur_id, p.pseudo));
      notifier("voix", d.salon_id);
      break;
    case "signal": notifier("signal", d); break;
    case "appel_entrant": retenirPseudo(d.de, d.de_pseudo); notifier("appel-entrant", d); break;
    case "appel_etat": notifier("appel-etat", d); break;
    case "appels_actifs": notifier("appels-actifs", d); break;
    case "appel_manque": retenirPseudo(d.de, d.de_pseudo); notifier("appel-manque", d); break;
    case "signalements_maj": {
      const avant = etat.signalements.get(d.communaute_id) ?? 0;
      etat.signalements.set(d.communaute_id, d.ouverts);
      notifier("signalements", d.communaute_id, d.ouverts, d.ouverts > avant);
      break;
    }
    case "erreur": notifier("erreur-serveur", d); break;
    case "fermeture": notifier("fermeture", d); break;
    case "pret": case "pong": case "mp_nouveau": break; // gérés ailleurs
    default: break;
  }
}
