// Le fil de discussion : un panneau à droite où l'on répond à UN message sans encombrer le salon.
// Les réponses sont de vrais messages du serveur (« fil_de » = le message d'origine).

import { $, el, avatar, heureDe } from "./outils.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { etat, crochets, afficherMessages, iconeEl, contenuTexte, elementPseudo } from "./chat.js";
import { confirmer } from "./modale.js";

const panneau = () => $("#fil");
const ouvert = () => etat.filId !== null;

function boutonRond(icone, titre, onClick, extra = "") {
  const b = el("button", { type: "button", classe: `bouton-rond petit ${extra}`.trim(), title: titre, "aria-label": titre, onClick });
  b.append(iconeEl(icone));
  return b;
}

const parentDuFil = () => D.listeDe(etat.salonId).find((m) => m.id === etat.filId) ?? null;

function blocMessage(m, parent) {
  return el("article", { classe: "fil-msg" + (parent ? " parent" : ""), "data-id": m.id },
    avatar(m.auteur_pseudo, parent ? 40 : 32, m.auteur_id),
    el("div", { classe: "fil-msg-col" },
      el("div", { classe: "msg-nom" }, elementPseudo(m.auteur_id, m.auteur_pseudo), el("span", { classe: "msg-heure", texte: heureDe(m.cree_le) })),
      el("div", { classe: "bulle" }, ...contenuTexte(m.texte))),
    !parent && (D.estMoi(m.auteur_id) || D.peut(D.salonActuel()?.mes_permissions, D.PERMS.GERER_MESSAGES))
      ? boutonRond("corbeille", "Supprimer cette réponse", async () => {
          if (await confirmer({ titre: "Supprimer cette réponse ?", texte: "Elle disparaîtra pour tout le monde.", ok: "Supprimer", danger: true })) A.essayer(() => A.supprimerMessage(m.id));
        }, "supprimer")
      : null
  );
}

export function rafraichirFil() {
  if (!ouvert()) return;
  const parent = parentDuFil();
  if (!parent) { fermerFil(); return; }
  const reponses = etat.fils.get(parent.id) ?? [];
  const n = reponses.length;
  const liste = $("#fil-liste");
  if (!liste) return;
  const basAvant = liste.scrollHeight - liste.scrollTop - liste.clientHeight < 60;
  const salon = D.salonActuel();
  $("#fil-salon").textContent = `#${salon.nom}`;
  $("#fil-aussi-texte").textContent = `Envoyer aussi dans #${salon.nom}`;
  liste.replaceChildren(
    blocMessage(parent, true),
    el("div", { classe: "fil-separateur" }, el("span", { texte: !etat.fils.has(parent.id) ? "Chargement…" : n === 0 ? "Pas encore de réponse" : `${n} réponse${n > 1 ? "s" : ""}` })),
    ...reponses.map((r) => blocMessage(r, false))
  );
  if (basAvant) liste.scrollTop = liste.scrollHeight;
}

function construire() {
  const aussi = el("input", { type: "checkbox", id: "fil-aussi" });
  const champ = el("input", { id: "fil-texte", type: "text", placeholder: "Répondre dans le fil", spellcheck: "true", maxlength: "4000", "aria-label": "Répondre dans le fil" });
  const envoyer = el("button", { type: "submit", classe: "envoyer", id: "fil-envoyer", "aria-label": "Envoyer la réponse", disabled: true });
  envoyer.append(iconeEl("envoyer"));
  champ.addEventListener("input", () => (envoyer.disabled = champ.value.trim() === ""));
  const formulaire = el("form", { classe: "fil-saisie", id: "fil-form", autocomplete: "off" },
    el("label", { classe: "case" }, aussi, el("span", { classe: "case-boite", "aria-hidden": "true" }), el("span", { id: "fil-aussi-texte" })),
    el("div", { classe: "saisie" }, champ, envoyer));
  formulaire.addEventListener("submit", async (e) => {
    e.preventDefault();
    const texte = champ.value.trim();
    if (!texte || !etat.filId) return;
    champ.value = "";
    envoyer.disabled = true;
    const ok = await A.essayer(() => A.envoyerDansFil(etat.filId, texte, aussi.checked));
    if (!ok) { champ.value = texte; envoyer.disabled = false; }
    else { aussi.checked = false; rafraichirFil(); const l = $("#fil-liste"); l.scrollTop = l.scrollHeight; }
    champ.focus();
  });
  panneau().replaceChildren(
    el("header", { classe: "fil-tete" },
      el("div", { classe: "fil-titre" }, el("h2", { texte: "Fil de discussion" }), el("span", { classe: "doux", id: "fil-salon" })),
      boutonRond("croix", "Fermer le fil", fermerFil)),
    el("div", { classe: "fil-liste", id: "fil-liste" }),
    formulaire
  );
}

export async function ouvrirFil(id) {
  if (etat.vue !== "communaute" || !D.listeDe(etat.salonId).some((m) => m.id === id)) return;
  const dejaOuvert = etat.filId === id;
  etat.filId = id;
  if (!dejaOuvert || panneau().hidden) construire();
  panneau().hidden = false;
  $("#ecran-chat").classList.add("avec-fil");
  rafraichirFil();
  afficherMessages("aucun");
  setTimeout(() => $("#fil-texte")?.focus({ preventScroll: true }), 60);
  if (!etat.fils.has(id)) await A.essayer(() => A.chargerFil(id));
  rafraichirFil();
  const l = $("#fil-liste");
  if (l) l.scrollTop = l.scrollHeight;
}

export function fermerFil() {
  if (!ouvert() && panneau().hidden) return;
  etat.filId = null;
  panneau().hidden = true;
  panneau().replaceChildren();
  $("#ecran-chat").classList.remove("avec-fil");
  afficherMessages("aucun");
}

export function initFil() {
  crochets.ouvrirFil = ouvrirFil;
  crochets.fermerFil = fermerFil;
  D.abonner("fil", (id) => { if (id === etat.filId) rafraichirFil(); });
  D.abonner("messages", (salonId) => { if (ouvert() && salonId === etat.salonId) rafraichirFil(); });
  D.abonner("salon", (g) => {
    if (g !== "ouverture") return;
    // On change de salon : le panneau du fil se range (etat.filId a déjà été remis à zéro).
    panneau().hidden = true;
    panneau().replaceChildren();
    $("#ecran-chat").classList.remove("avec-fil");
  });
}
