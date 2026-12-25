// Inviter des gens dans une communauté : en choisissant une personne, ou en partageant un code.
//
// Pas d'options à régler : une invitation à une personne reste en attente 30 jours, et le code
// partageable vaut 30 jours aussi. Un nouveau code remplace l'ancien.

import { el, avatar, toast, dateLongue } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg, phrase } from "./reseau.js";
import { ouvrirModale } from "./modale.js";

const { PERMS } = D;
const DUREE_CODE_S = 30 * 24 * 3600;

async function copier(texte) {
  try {
    await navigator.clipboard.writeText(texte);
    toast("Copié !");
  } catch {
    toast("Sélectionne le code pour le copier.");
  }
}

export const peutInviter = (c) => Boolean(c) && !c.officielle && D.peut(c.mes_permissions, PERMS.CREER_INVITATION);

/** Le code qu'on montre : un code encore valable de la communauté, sinon on en crée un. */
async function codeActuel(c) {
  const liste = await api("GET", `/communautes/${seg(c.id)}/invitations`);
  const maintenant = Date.now();
  const bon = liste
    .filter((i) => (!i.expire_le || i.expire_le > maintenant + 3600_000) && (!i.utilisations_max || i.utilisations < i.utilisations_max))
    .sort((a, b) => b.cree_le - a.cree_le)[0];
  return bon ?? api("POST", `/communautes/${seg(c.id)}/invitations`, { duree_s: DUREE_CODE_S });
}

/** La partie « partage ce code » : s'écrit dans `zone`. */
function sectionCode(zone, c) {
  const dessiner = (inv) => zone.replaceChildren(
    el("div", { classe: "jeton-copie" },
      el("code", { classe: "code code-invit", id: "code-genere", texte: inv.code }),
      el("button", { type: "button", classe: "bouton petit", id: "copier-code", onClick: () => copier(inv.code) }, iconeEl("copier"), el("span", { texte: "Copier" }))),
    el("p", { classe: "doux petit-texte", texte: `${inv.expire_le ? `Valable jusqu'au ${dateLongue(inv.expire_le)}.` : "Sans date de fin."} Qui le colle dans « Rejoindre avec un code » entre dans la communauté.` }),
    el("button", { type: "button", classe: "bouton petit secondaire", id: "nouveau-code", texte: "Nouveau code (l'ancien ne marchera plus)", onClick: async (e) => {
      e.currentTarget.disabled = true;
      const neuf = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/invitations`, { duree_s: DUREE_CODE_S }));
      if (!neuf) { e.currentTarget.disabled = false; return; }
      await api("DELETE", `/invitations/${seg(inv.code)}`).catch(() => {});
      dessiner(neuf);
    } }));
  zone.replaceChildren(el("p", { classe: "doux", texte: "Création du code…" }));
  codeActuel(c).then(dessiner).catch((e) => zone.replaceChildren(el("p", { classe: "etat-vide", texte: phrase(e) })));
}

/** La partie « choisir une personne ». */
function sectionPersonnes(zone, c) {
  const champ = el("input", { type: "search", classe: "champ", id: "inviter-recherche", placeholder: "Cherche un pseudo", autocomplete: "off", spellcheck: "false", maxlength: "32", "aria-label": "Chercher une personne à inviter" });
  const liste = el("div", { classe: "personnes-liste", id: "inviter-resultats", "aria-live": "polite" });
  zone.append(champ, liste);
  const invites = new Set(); // pseudos invités pendant cette fenêtre
  let numero = 0, minuterie = 0;

  const ligne = (p) => {
    const u = p.utilisateur;
    const bouton = el("button", { type: "button", classe: "bouton petit", texte: invites.has(u.id) ? "Invitation envoyée ✓" : "Inviter", disabled: invites.has(u.id), onClick: async () => {
      bouton.disabled = true;
      const ok = await A.essayer(() => A.inviterPersonne(c.id, u.id).then(() => true));
      if (ok) { invites.add(u.id); bouton.textContent = "Invitation envoyée ✓"; toast(`${u.pseudo} reçoit ton invitation`); }
      else bouton.disabled = false;
    } });
    return el("div", { classe: "personne", "data-uid": u.id },
      avatar(u.pseudo, 38, u.id),
      el("div", { classe: "personne-nom" }, el("strong", { texte: u.pseudo }),
        p.relation === "contact" ? el("span", { classe: "doux petit-texte", texte: "Contact" }) : null),
      el("div", { classe: "personne-actions" }, bouton));
  };

  async function lancer(q) {
    const mien = ++numero;
    const propre = q.trim();
    try {
      const l = (await A.chercherPersonnes(propre, c.id)).filter((p) => p.relation !== "moi");
      if (mien !== numero) return;
      liste.replaceChildren(...(l.length
        ? l.map(ligne)
        : [el("p", { classe: "etat-vide", texte: propre
          ? (propre.length < 3 ? "Écris au moins 3 lettres." : "Personne ne s'appelle exactement comme ça, ou cette personne est déjà dans la communauté.")
          : "Écris le pseudo de la personne à inviter. Tes contacts et les membres de tes autres communautés apparaissent ici." })]));
    } catch (e) {
      if (mien === numero) liste.replaceChildren(el("p", { classe: "etat-vide", texte: phrase(e) }));
    }
  }
  champ.addEventListener("input", () => { clearTimeout(minuterie); minuterie = setTimeout(() => lancer(champ.value), 220); });
  lancer("");
  return champ;
}

export function ouvrirInviter(c = D.communauteActuelle()) {
  if (!peutInviter(c)) return;
  ouvrirModale({
    titre: `Inviter dans « ${c.nom} »`, classe: "modale-inviter",
    contenu(corps, m) {
      const zonePersonnes = el("div", { classe: "inviter-personnes" });
      const zoneCode = el("div", { classe: "inviter-code" });
      corps.append(el("div", { classe: "modale-form" },
        el("h3", { classe: "personnes-titre", texte: "Inviter quelqu'un" }),
        zonePersonnes,
        el("p", { classe: "doux petit-texte", texte: "La personne reçoit l'invitation dans « Nouvelle conversation » et peut l'accepter ou la refuser. Elle reste en attente 30 jours." }),
        el("h3", { classe: "personnes-titre", texte: "Ou partage un code" }),
        zoneCode,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton", texte: "Terminé", onClick: () => m.fermer() }))));
      const champ = sectionPersonnes(zonePersonnes, c);
      sectionCode(zoneCode, c);
      setTimeout(() => champ.focus(), 40);
    },
  });
}

/** La page « Invitations » de l'administration. */
export async function pageInvitations(zone, c) {
  const envoyees = el("div", { classe: "admin-bloc-invit" });
  const codes = el("div", { classe: "admin-bloc-invit" });
  zone.replaceChildren(
    el("h3", { texte: "Invitations" }),
    el("section", { classe: "bloc" },
      el("h4", { texte: "Invitations à des personnes" }),
      el("p", { classe: "doux", texte: "Chaque personne invitée reçoit l'invitation et choisit de l'accepter." }),
      el("button", { type: "button", classe: "bouton petit", id: "admin-inviter", onClick: () => ouvrirInviter(c) }, iconeEl("utilisateur_plus"), el("span", { texte: "Inviter quelqu'un" })),
      envoyees),
    el("section", { classe: "bloc" },
      el("h4", { texte: "Codes d'invitation" }),
      el("p", { classe: "doux", texte: "N'importe qui qui connaît un code peut entrer. Supprime un code pour qu'il ne marche plus." }),
      codes));

  const dessinerEnvoyees = (l) => envoyees.replaceChildren(
    l.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucune invitation en attente." })
      : el("ul", { classe: "admin-liste" }, ...l.map((i) => el("li", { classe: "admin-ligne", "data-id": i.id },
        avatar(i.a.pseudo, 34, i.a.id),
        el("span", { classe: "corps" }, el("strong", { texte: i.a.pseudo }), el("span", { classe: "doux", texte: `Invité${i.de_id ? ` par ${D.nomAffiche(i.de_id, "un membre")}` : ""} le ${dateLongue(i.cree_le)}` })),
        el("span", { classe: "actions" }, el("button", { type: "button", classe: "bouton petit secondaire", texte: "Annuler", onClick: async () => {
          if (await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/invitations-envoyees/${seg(i.id)}`).then(() => true))) dessinerEnvoyees(l.filter((x) => x !== i));
        } }))))));

  const dessinerCodes = (l) => codes.replaceChildren(
    el("button", { type: "button", classe: "bouton petit secondaire", id: "admin-nouveau-code", onClick: async () => {
      const neuf = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/invitations`, { duree_s: DUREE_CODE_S }));
      if (neuf) { toast("Code créé"); dessinerCodes([neuf, ...l]); }
    } }, iconeEl("lien"), el("span", { texte: "Créer un code" })),
    l.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucun code actif." })
      : el("ul", { classe: "admin-liste" }, ...l.map((i) => el("li", { classe: "admin-ligne" },
        el("span", { classe: "corps" }, el("strong", { classe: "code-invit", texte: i.code }),
          el("span", { classe: "doux", texte: `Utilisé ${i.utilisations} fois · ${i.expire_le ? `expire le ${dateLongue(i.expire_le)}` : "sans date de fin"}` })),
        el("span", { classe: "actions" },
          el("button", { type: "button", classe: "bouton-rond petit", title: "Copier", "aria-label": "Copier le code", onClick: () => copier(i.code) }, iconeEl("copier")),
          el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer", "aria-label": "Supprimer ce code", onClick: async () => {
            if (await A.essayer(() => api("DELETE", `/invitations/${seg(i.code)}`).then(() => true))) dessinerCodes(l.filter((x) => x !== i));
          } }, iconeEl("corbeille")))))));

  const [a, b] = await Promise.all([
    api("GET", `/communautes/${seg(c.id)}/invitations-envoyees`).catch(() => []),
    api("GET", `/communautes/${seg(c.id)}/invitations`).catch(() => []),
  ]);
  dessinerEnvoyees(a);
  dessinerCodes(b);
}
