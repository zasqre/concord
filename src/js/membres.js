// La liste des membres (bouton en haut à droite) et la petite carte d'une personne
// (message privé, appel, surnom, sanctions…).

import { $, el, avatar, varsCouleur, dateLongue, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg } from "./reseau.js";
import { crochets } from "./chat.js";
import { moderer, ouvrirRolesMembre } from "./admin.js";
import { confirmer } from "./modale.js";
import { banniere } from "./images.js";
import { relationAvec, peutEcrire } from "./personnes.js";

const { etat, PERMS } = D;
const donneeStatut = (presence) => (presence === "hors-ligne" ? "invisible" : presence);
const libellePresence = { "en-ligne": "En ligne", absent: "Absent", "ne-pas-deranger": "Ne pas déranger", "hors-ligne": "Hors ligne" };

export function afficherMembres() {
  const c = D.communauteActuelle();
  const pile = $("#bouton-membres");
  if (etat.vue !== "communaute" || !c) { pile.replaceChildren(); return; }
  const membres = [...(c.membres?.values() ?? [])];
  const enLigne = membres.filter((m) => m.utilisateur.presence !== "hors-ligne");
  const vedettes = (enLigne.length ? enLigne : membres).slice(0, 4);
  pile.replaceChildren(
    ...vedettes.map((m) => avatar(m.utilisateur.pseudo, 34, m.utilisateur.id)),
    ...(c.nb_membres > vedettes.length ? [el("span", { classe: "pile-plus", texte: `+${c.nb_membres - vedettes.length}` })] : [])
  );
  pile.setAttribute("aria-label", `${c.nb_membres} membre${c.nb_membres > 1 ? "s" : ""}`);
  $("#titre-membres").textContent = `Membres · ${c.nb_membres}`;

  const ligne = (m) => {
    const u = m.utilisateur;
    const chef = u.id === c.proprietaire_id;
    return el("li", { classe: "membre" + (u.presence === "hors-ligne" ? " hors-ligne" : ""), tabindex: "0", role: "button", "data-uid": u.id, "aria-label": `${D.nomAffiche(u.id)}, ${libellePresence[u.presence] ?? ""}`,
      onClick: (e) => carteMembre(u.id, e.currentTarget),
      onKeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); carteMembre(u.id, e.currentTarget); } } },
      avatar(u.pseudo, 32, u.id),
      el("span", { classe: "membre-nom" },
        el("strong", { classe: "pseudo-couleur", vars: varsCouleur(u.pseudo), ...(D.couleurRole(u.id) ? { style: `color:${D.couleurRole(u.id)}` } : {}) },
          D.nomAffiche(u.id), chef ? el("span", { classe: "couronne", title: "Propriétaire" }, iconeEl("couronne")) : null, D.estMoi(u.id) ? " (toi)" : ""),
        u.statut_texte ? el("span", { classe: "doux", texte: u.statut_texte }) : null),
      el("span", { classe: "point-statut", "data-statut": donneeStatut(u.presence), title: libellePresence[u.presence] }));
  };
  const tri = (a, b) => D.nomAffiche(a.utilisateur.id).localeCompare(D.nomAffiche(b.utilisateur.id), "fr");
  const hors = membres.filter((m) => m.utilisateur.presence === "hors-ligne").sort(tri);
  $("#liste-membres").replaceChildren(
    enLigne.length ? el("li", { classe: "titre-groupe", texte: `En ligne · ${enLigne.length}` }) : null,
    ...enLigne.sort(tri).map(ligne),
    hors.length ? el("li", { classe: "titre-groupe", texte: `Hors ligne · ${hors.length}` }) : null,
    ...hors.map(ligne),
    membres.length === 0 ? el("li", { classe: "etat-vide", texte: "Chargement…" }) : null
  );
}

/* ---------- La carte d'une personne ---------- */
let carte = null;
let ancreCarte = null; // l'élément sur lequel on a cliqué pour ouvrir la carte
export function fermerCarte() {
  carte?.remove();
  carte = null;
  ancreCarte = null;
}

export async function carteMembre(userId, ancre) {
  fermerCarte();
  const c = D.communauteActuelle();
  const m = D.membreDe(userId, c);
  if (!m) return;
  const u = m.utilisateur;
  const moi = D.estMoi(userId);
  const roles = (c?.roles ?? []).filter((r) => !r.defaut && m.roles.includes(r.id));
  const droits = c?.mes_permissions ?? 0;
  const item = (icone, texte, fn, danger = false) =>
    el("button", { type: "button", classe: "menu-item" + (danger ? " danger" : ""), onClick: () => { fermerCarte(); fn(); } }, iconeEl(icone), el("span", { texte }));
  const relation = relationAvec(userId);
  const actions = el("div", { classe: "actions" },
    !moi && peutEcrire(relation) ? item("enveloppe", "Envoyer un message privé", () => crochets.ouvrirMp(userId)) : null,
    !moi && peutEcrire(relation) ? item("telephone", "Appeler", () => crochets.appeler?.(userId, false)) : null,
    !moi && peutEcrire(relation) ? item("camera", "Appel vidéo", () => crochets.appeler?.(userId, true)) : null,
    !moi && relation === "inconnu" ? item("utilisateur_plus", "Ajouter en contact", () => A.essayer(() => A.demanderContact(userId).then(() => toast(`Demande envoyée à ${u.pseudo}`)))) : null,
    !moi && relation === "communaute" ? item("utilisateur_plus", "Ajouter en contact", () => A.essayer(() => A.demanderContact(userId).then(() => toast(`Demande envoyée à ${u.pseudo}`)))) : null,
    !moi && relation === "demande_envoyee" ? item("utilisateur_plus", "Annuler la demande de contact", () => A.essayer(() => A.retirerContact(userId))) : null,
    !moi && relation === "demande_recue" ? item("coche", "Accepter la demande de contact", () => A.essayer(() => A.demanderContact(userId).then(() => toast(`${u.pseudo} est maintenant dans tes contacts`)))) : null,
    !moi && relation === "contact" ? item("utilisateur_plus", "Retirer des contacts", () => A.essayer(() => A.retirerContact(userId))) : null,
    D.peut(droits, PERMS.GERER_ROLES) || moi ? item("crayon", moi ? "Changer mon surnom ici" : "Changer le surnom", () => moderer("surnom", c, userId)) : null,
    D.peut(droits, PERMS.GERER_ROLES) && !moi && u.id !== c.proprietaire_id ? item("couronne", "Gérer les rôles", () => ouvrirRolesMembre(c, userId)) : null,
    D.peut(droits, PERMS.METTRE_EN_SOURDINE) && !moi && u.id !== c.proprietaire_id ? item("micro_barre", "Mettre en sourdine", () => moderer("sourdine", c, userId)) : null,
    D.peut(droits, PERMS.EXCLURE) && !moi && u.id !== c.proprietaire_id ? item("porte", "Exclure", () => moderer("exclure", c, userId), true) : null,
    D.peut(droits, PERMS.BANNIR) && !moi && u.id !== c.proprietaire_id ? item("interdit", "Bannir", () => moderer("bannir", c, userId), true) : null,
    !moi ? item("interdit", "Bloquer cette personne", async () => {
      const ok = await confirmer({ titre: `Bloquer ${u.pseudo} ?`, texte: "Elle ne pourra plus t'écrire en privé ni t'appeler. Tu peux la débloquer à tout moment.", ok: "Bloquer", danger: true });
      if (ok) await A.essayer(() => api("PUT", `/bloques/${userId}`, {}).then(() => toast(`${u.pseudo} est bloqué`)));
    }, true) : null
  );
  carte = el("div", { classe: "carte-membre panneau avec-banniere", role: "dialog", "aria-label": `Profil de ${u.pseudo}` },
    banniere(userId, u.pseudo),
    el("div", { classe: "cp-tete" }, avatar(u.pseudo, 52, u.id),
      el("div", { classe: "cp-nom" }, el("strong", { texte: D.nomAffiche(userId) }),
        el("span", { classe: "doux", texte: `@${u.pseudo} · ${libellePresence[u.presence] ?? ""}` }),
        u.statut_texte ? el("span", { classe: "doux", texte: u.statut_texte }) : null)),
    u.apropos ? el("p", { classe: "apropos", texte: u.apropos }) : null,
    roles.length ? el("div", { classe: "roles" }, ...roles.map((r) => el("span", { classe: "pastille-role", vars: { "--rc": r.couleur || "var(--texte-faible)" } }, el("i"), r.nom))) : null,
    el("p", { classe: "doux apropos", texte: `Membre depuis le ${dateLongue(m.rejoint_le)}` }),
    actions
  );
  document.body.append(carte);
  ancreCarte = ancre;
  const r = ancre.getBoundingClientRect();
  const x = Math.min(innerWidth - carte.offsetWidth - 8, Math.max(8, r.left - carte.offsetWidth - 8 > 8 ? r.left - carte.offsetWidth - 8 : r.right + 8));
  const y = Math.min(innerHeight - carte.offsetHeight - 8, Math.max(8, r.top));
  carte.style.left = `${x}px`;
  carte.style.top = `${y}px`;
  carte.querySelector("button")?.focus({ preventScroll: true });
}

export function initMembres() {
  crochets.carteMembre = carteMembre;
  const pile = $("#bouton-membres"), pop = $("#popover-membres");
  const basculer = (ouvrir) => {
    pop.hidden = !ouvrir;
    pile.setAttribute("aria-expanded", String(ouvrir));
    if (ouvrir && D.communauteActuelle() && !D.communauteActuelle().membres) A.chargerMembres(etat.commId).catch(() => {});
  };
  pile.addEventListener("click", (e) => { e.stopPropagation(); basculer(pop.hidden); });
  document.addEventListener("click", (e) => {
    // Le clic qui vient d'ouvrir la carte remonte jusqu'ici : il ne doit pas la refermer aussitôt.
    if (carte && !carte.contains(e.target) && !ancreCarte?.contains(e.target)) fermerCarte();
    if (!pop.hidden && !pop.contains(e.target) && !(carte?.contains(e.target))) basculer(false);
  });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (carte) { fermerCarte(); e.stopPropagation(); }
    else if (!pop.hidden) { basculer(false); e.stopPropagation(); }
  }, true);
  D.abonner("membres", afficherMembres);
  D.abonner("presence", afficherMembres);
  D.abonner("communautes", afficherMembres);
  D.abonner("salon", afficherMembres);
}
