// Trouver des personnes : « Nouvelle conversation », demandes de contact, invitations reçues.
//
// Règle du serveur : on peut s'écrire et s'appeler quand on est CONTACTS, ou quand on partage une
// communauté privée. La communauté officielle ne compte pas (tout le monde y est). Pour parler à quelqu'un
// qu'on a juste croisé là-bas, on lui envoie une demande de contact ; il accepte, et c'est ouvert.

import { $, el, avatar, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { phrase } from "./reseau.js";
import { ouvrirModale } from "./modale.js";
import { crochets } from "./chat.js";
import { jouer } from "./sons.js";

const { etat } = D;

/* ---------- Où en est-on avec cette personne ? ---------- */
export function relationAvec(uid) {
  const s = etat.social;
  if (D.estMoi(uid)) return "moi";
  if (s.contacts.some((u) => u.id === uid)) return "contact";
  if (s.envoyees.some((u) => u.id === uid)) return "demande_envoyee";
  if (s.recues.some((u) => u.id === uid)) return "demande_recue";
  if (etat.communautes.some((c) => !c.officielle && c.membres?.has(uid))) return "communaute";
  return "inconnu";
}

export const peutEcrire = (relation) => relation === "contact" || relation === "communaute";

const LIBELLE = {
  contact: "Contact",
  communaute: "Dans une de tes communautés",
  demande_envoyee: "Demande envoyée",
  demande_recue: "Veut t'ajouter en contact",
  inconnu: "",
};

export const nbEnAttente = () => etat.social.recues.length + etat.social.invitations.length;

/** Les boutons qui conviennent à cette relation. `apres` est rappelé quand quelque chose a changé. */
export function boutonsPour(u, relation, { apres = () => {}, fermer = () => {} } = {}) {
  const faire = (fn, succes) => async (e) => {
    const b = e.currentTarget;
    b.disabled = true;
    const ok = await A.essayer(() => Promise.resolve(fn()).then(() => true));
    if (!ok) { b.disabled = false; return; }
    if (succes) toast(succes);
    apres();
  };
  const ecrire = el("button", { type: "button", classe: "bouton petit", texte: "Écrire", onClick: () => { fermer(); crochets.ouvrirMp?.(u.id); } });
  const ajouter = el("button", { type: "button", classe: "bouton petit" + (relation === "communaute" ? " secondaire" : ""), onClick: faire(() => A.demanderContact(u.id), `Demande envoyée à ${u.pseudo}`) },
    iconeEl("utilisateur_plus"), el("span", { texte: "Ajouter en contact" }));
  switch (relation) {
    case "contact": return [ecrire];
    case "communaute": return [ecrire, ajouter];
    case "demande_envoyee":
      return [el("button", { type: "button", classe: "bouton petit secondaire", texte: "Annuler la demande", onClick: faire(() => A.retirerContact(u.id)) })];
    case "demande_recue":
      return [
        el("button", { type: "button", classe: "bouton petit", texte: "Accepter", onClick: faire(() => A.demanderContact(u.id), `${u.pseudo} est maintenant dans tes contacts`) }),
        el("button", { type: "button", classe: "bouton petit secondaire", texte: "Refuser", onClick: faire(() => A.retirerContact(u.id)) }),
      ];
    case "inconnu": return [ajouter];
    default: return [];
  }
}

/* ---------- La fenêtre « Nouvelle conversation » ---------- */
let ouverte = null; // { redessiner }

export function ouvrirNouvelleConversation() {
  if (ouverte) return;
  ouvrirModale({
    titre: "Nouvelle conversation",
    classe: "modale-personnes",
    surFermeture: () => { ouverte = null; },
    contenu(corps, m) {
      const champ = el("input", { type: "search", classe: "champ", id: "recherche-personnes", placeholder: "Cherche un pseudo", autocomplete: "off", spellcheck: "false", maxlength: "32", "aria-label": "Chercher une personne par son pseudo" });
      const attente = el("div", { classe: "personnes-attente", id: "personnes-attente" });
      const resultats = el("div", { classe: "personnes-liste", id: "personnes-resultats", "aria-live": "polite" });
      const aide = el("p", { classe: "doux petit-texte", texte: "Pour trouver quelqu'un que tu ne connais pas encore, écris son pseudo exact (3 lettres au moins). Il faudra qu'il accepte ta demande avant que vous puissiez vous écrire." });
      corps.append(el("div", { classe: "modale-form" }, champ, attente, resultats, aide));

      let numero = 0;
      let minuterie = 0;
      let derniere = [];

      const ligne = (u, relation) => el("div", { classe: "personne", "data-uid": u.id },
        avatar(u.pseudo, 38, u.id),
        el("div", { classe: "personne-nom" }, el("strong", { texte: u.pseudo }), el("span", { classe: "doux petit-texte", texte: LIBELLE[relation] ?? "" })),
        el("div", { classe: "personne-actions" }, ...boutonsPour(u, relation, { apres: () => lancer(champ.value), fermer: () => m.fermer() })));

      const dessinerAttente = () => {
        const { recues, invitations } = etat.social;
        if (!recues.length && !invitations.length) { attente.replaceChildren(); return; }
        attente.replaceChildren(
          el("h3", { classe: "personnes-titre", texte: "En attente de ta réponse" }),
          ...recues.map((u) => el("div", { classe: "personne", "data-uid": u.id },
            avatar(u.pseudo, 38, u.id),
            el("div", { classe: "personne-nom" }, el("strong", { texte: u.pseudo }), el("span", { classe: "doux petit-texte", texte: "Veut t'ajouter en contact" })),
            el("div", { classe: "personne-actions" }, ...boutonsPour(u, "demande_recue", { apres: () => lancer(champ.value) })))),
          ...invitations.map((inv) => el("div", { classe: "personne", "data-invitation": inv.id },
            avatar(inv.communaute_nom, 38),
            el("div", { classe: "personne-nom" }, el("strong", { texte: inv.communaute_nom }),
              el("span", { classe: "doux petit-texte", texte: `${inv.de ? `${inv.de.pseudo} t'invite` : "Invitation"} · ${inv.nb_membres} membre${inv.nb_membres > 1 ? "s" : ""}` })),
            el("div", { classe: "personne-actions" },
              el("button", { type: "button", classe: "bouton petit", texte: "Rejoindre", onClick: async (e) => {
                e.currentTarget.disabled = true;
                const d = await A.essayer(() => A.accepterInvitation(inv.id));
                if (d) { toast(`Tu as rejoint ${d.communaute.nom}`); m.fermer(); } else e.currentTarget.disabled = false;
              } }),
              el("button", { type: "button", classe: "bouton petit secondaire", texte: "Refuser", onClick: (e) => { e.currentTarget.disabled = true; A.essayer(() => A.refuserInvitation(inv.id)); } })))));
    };

    const dessiner = (liste, q) => {
      derniere = liste;
      if (liste.length === 0) {
        resultats.replaceChildren(el("p", { classe: "etat-vide", texte: q
          ? (q.length < 3 ? "Écris au moins 3 lettres pour chercher quelqu'un que tu ne connais pas encore." : "Personne ne s'appelle exactement comme ça. Vérifie l'orthographe du pseudo.")
          : "Tu n'as encore personne à qui écrire. Écris un pseudo ci-dessus pour envoyer une demande de contact." }));
        return;
      }
      resultats.replaceChildren(
        el("h3", { classe: "personnes-titre", texte: q ? "Résultats" : "Tes contacts et les gens de tes communautés" }),
        ...liste.map((p) => ligne(p.utilisateur, p.relation)));
    };

    async function lancer(q) {
      const mien = ++numero;
      const propre = q.trim();
      try {
        const liste = (await A.chercherPersonnes(propre)).filter((p) => p.relation !== "moi");
        if (mien === numero) dessiner(liste, propre);
      } catch (e) {
        if (mien === numero) resultats.replaceChildren(el("p", { classe: "etat-vide", texte: phrase(e) }));
      }
    }

    champ.addEventListener("input", () => { clearTimeout(minuterie); minuterie = setTimeout(() => lancer(champ.value), 220); });
    dessinerAttente();
    lancer("");
    ouverte = { redessiner: () => { dessinerAttente(); lancer(champ.value); } };
    setTimeout(() => champ.focus(), 40);
  },
  });
}

/* ---------- Pastilles et avertissements ---------- */
function rafraichirPastille() {
  const n = nbEnAttente();
  const p = $("#pastille-demandes");
  if (p) { p.hidden = n === 0; p.textContent = String(Math.min(n, 99)); p.setAttribute("aria-label", `${n} en attente`); }
  D.notifier("nonlus");
}

const ids = (l) => new Set(l.map((x) => x.id));

async function surContactsMaj() {
  const avant = ids(etat.social.recues);
  await A.chargerContacts().catch(() => {});
  for (const u of etat.social.recues) {
    if (!avant.has(u.id) && etat.social.charge) { toast(`${u.pseudo} veut t'ajouter en contact`, 4500); jouer("message"); }
  }
}

async function surInvitationsMaj() {
  const avant = ids(etat.social.invitations);
  await A.chargerInvitationsRecues().catch(() => {});
  for (const inv of etat.social.invitations) {
    if (!avant.has(inv.id)) { toast(`${inv.de?.pseudo ?? "Quelqu'un"} t'invite à rejoindre ${inv.communaute_nom}`, 4500); jouer("message"); }
  }
}

export function initPersonnes() {
  crochets.nouvelleConversation = ouvrirNouvelleConversation;
  $("#bouton-nouvelle-conversation")?.addEventListener("click", ouvrirNouvelleConversation);
  D.abonner("contacts-a-recharger", surContactsMaj);
  D.abonner("invitations-a-recharger", surInvitationsMaj);
  D.abonner("social", () => { rafraichirPastille(); ouverte?.redessiner(); });
  D.abonner("tout", () => { ouverte = null; rafraichirPastille(); });
}
