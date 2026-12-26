// La recherche (⌘K ou Ctrl+K) : on tape quelques mots, le serveur cherche dans les salons de la communauté
// (réponses de fils comprises). On peut restreindre à un auteur, à un salon ou aux 7 derniers jours.

import { $, el, avatar, varsCouleur, heureDe } from "./outils.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { phrase, cmd } from "./reseau.js";
import { etat, allerAuMessage, crochets, clignoterDansFil } from "./chat.js";
import { estMac } from "./plateforme.js";

const filtres = { texte: "", auteur: "", salon: "", semaine: false, avec: "" };
const enMp = () => etat.vue === "mp";
let resultats = [];
let actif = 0;
let dernierFocus = null;
let essai = 0;
let minuteur = 0;
let enCours = false;
let erreur = "";

// Texte sans accents ni majuscules ; on garde la position de chaque lettre pour surligner « elephant » dans « Éléphant ».
function simplifier(texte) {
  let s = "";
  const positions = [];
  [...texte].forEach((c, i) => {
    const base = c.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    for (const lettre of base) { s += lettre; positions.push(i); }
  });
  return { s, positions };
}
const motsDe = (texte) => simplifier(texte).s.split(/\s+/).filter(Boolean);
const aucunFiltre = () => motsDe(filtres.texte).length === 0;
const nomPersonne = (uid) => D.nomAffiche(uid) || etat.pseudos.get(uid) || "quelqu'un";

function dateCourte(ts) {
  const d = new Date(ts);
  if (d.toDateString() === new Date().toDateString()) return "aujourd'hui";
  return d.toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
}

function texteSurligne(texte, mots) {
  if (mots.length === 0) return [texte];
  const { s, positions } = simplifier(texte);
  const lettres = [...texte];
  const marques = new Set();
  for (const mot of mots) {
    let depuis = 0;
    for (;;) {
      const i = s.indexOf(mot, depuis);
      if (i < 0) break;
      for (let k = i; k < i + mot.length; k++) marques.add(positions[k]);
      depuis = i + mot.length;
    }
  }
  const morceaux = [];
  let courant = "", enMarque = false;
  const vider = () => { if (courant) morceaux.push(enMarque ? el("mark", { texte: courant }) : courant); courant = ""; };
  lettres.forEach((c, i) => { const m = marques.has(i); if (m !== enMarque) vider(); enMarque = m; courant += c; });
  vider();
  return morceaux;
}

async function lancer() {
  const moi = ++essai;
  if (aucunFiltre()) { resultats = []; erreur = ""; enCours = false; afficherResultats(); return; }
  const c = D.communauteActuelle();
  if (!c && !enMp()) return;
  enCours = true;
  erreur = "";
  afficherResultats();
  try {
    const depuis = filtres.semaine ? Date.now() - 7 * 86400000 : 0;
    let r;
    if (enMp()) {
      // Les messages privés sont lus sur cet appareil (le serveur ne peut pas les lire) : la recherche se fait dans le cœur.
      const trouves = await cmd("mp_chercher", { requete: filtres.texte.trim(), avec: filtres.avec || null, depuis, limite: 100 });
      r = trouves.map((m) => ({
        id: m.id, conversation: m.conversation, mp: true, salon_id: null, cree_le: m.cree_le,
        auteur_id: m.de_moi ? etat.moi.id : m.conversation, auteur_pseudo: m.de_moi ? etat.moi.pseudo : nomPersonne(m.conversation),
        texte: m.texte || (m.piece ? `${m.piece.duree_ms != null ? "Message vocal" : "Fichier"} : ${m.piece.nom}` : ""),
      }));
    } else {
      r = await A.chercher(c.id, filtres.texte.trim(), { salon: filtres.salon, auteur: filtres.auteur, depuis });
    }
    if (moi !== essai) return;
    resultats = r;
  } catch (e) {
    if (moi !== essai) return;
    resultats = [];
    erreur = phrase(e);
  }
  enCours = false;
  actif = 0;
  afficherResultats();
}

function afficherResultats() {
  const mots = motsDe(filtres.texte);
  const liste = $("#recherche-resultats");
  const compte = $("#recherche-compte");
  liste.replaceChildren();
  if (aucunFiltre()) {
    compte.textContent = "";
    liste.append(el("li", { classe: "recherche-vide" },
      el("strong", { texte: enMp() ? "Cherche dans tes messages privés" : D.communauteActuelle() ? `Cherche dans « ${D.communauteActuelle().nom} »` : "Rejoins d'abord une communauté" }),
      el("span", { classe: "doux", texte: enMp() ? "Tape un mot : la recherche se fait sur cet appareil, dans les messages et les noms de fichiers. Personne d'autre ne voit ce que tu cherches." : "Tape un mot ; tu peux ensuite filtrer par auteur, par salon ou par date." })));
    return;
  }
  if (enCours) { compte.textContent = "Recherche…"; return; }
  if (erreur) {
    compte.textContent = "";
    liste.append(el("li", { classe: "recherche-vide" }, el("strong", { texte: "La recherche a échoué" }), el("span", { classe: "doux", texte: erreur })));
    return;
  }
  if (resultats.length === 0) {
    compte.textContent = "Aucun message";
    liste.append(el("li", { classe: "recherche-vide" }, el("strong", { texte: "Rien ne correspond" }), el("span", { classe: "doux", texte: "Essaie un autre mot, ou enlève un filtre." })));
    return;
  }
  compte.textContent = `${resultats.length} message${resultats.length > 1 ? "s" : ""}`;
  resultats.forEach((r, i) => {
    const salon = r.mp ? null : D.trouverSalon(r.salon_id);
    const lieu = r.mp ? `avec ${nomPersonne(r.conversation)}` : `#${salon?.nom ?? "?"}${r.fil_de ? " · dans un fil" : ""}`;
    liste.append(el("li", { role: "none" },
      el("button", {
        type: "button", role: "option", id: `resultat-${i}`, classe: "resultat" + (i === actif ? " actif" : ""),
        "aria-selected": String(i === actif), onClick: () => ouvrirResultat(i),
      },
        avatar(r.auteur_pseudo, 34, r.auteur_id),
        el("span", { classe: "resultat-corps" },
          el("span", { classe: "resultat-tete" },
            el("strong", { classe: "pseudo-couleur", vars: varsCouleur(r.auteur_pseudo), texte: D.nomAffiche(r.auteur_id, r.auteur_pseudo) }),
            el("span", { classe: "doux", texte: `${lieu}, ${dateCourte(r.cree_le)} à ${heureDe(r.cree_le)}` })),
          el("span", { classe: "resultat-texte" }, ...texteSurligne(r.texte, mots))))));
  });
  $("#recherche-texte").setAttribute("aria-activedescendant", `resultat-${actif}`);
}

function marquerActif(i) {
  const boutons = [...document.querySelectorAll("#recherche-resultats .resultat")];
  if (boutons.length === 0) return;
  actif = (i + boutons.length) % boutons.length;
  boutons.forEach((b, k) => { b.classList.toggle("actif", k === actif); b.setAttribute("aria-selected", String(k === actif)); });
  boutons[actif].scrollIntoView({ block: "nearest" });
  $("#recherche-texte").setAttribute("aria-activedescendant", boutons[actif].id);
}

function remplirSelects() {
  const mp = enMp();
  $("#recherche-texte").placeholder = mp ? "Rechercher dans tes messages privés…" : "Rechercher dans tous les salons…";
  $("#filtre-salon").closest(".filtre").hidden = mp;
  $("#filtre-auteur").closest(".filtre").querySelector("span").textContent = mp ? "Avec" : "De";
  if (mp) {
    const choix = $("#filtre-auteur");
    choix.replaceChildren(el("option", { value: "", texte: "Tout le monde" }), ...etat.mp.conversations.map((uid) => el("option", { value: uid, texte: nomPersonne(uid) })));
    choix.value = etat.mp.conversations.includes(filtres.avec) ? filtres.avec : "";
    filtres.avec = choix.value;
    marquerFiltres();
    return;
  }
  const c = D.communauteActuelle();
  const choixAuteur = $("#filtre-auteur");
  const membres = [...(c?.membres?.values() ?? [])].sort((a, b) => a.utilisateur.pseudo.localeCompare(b.utilisateur.pseudo, "fr"));
  choixAuteur.replaceChildren(el("option", { value: "", texte: "Tous" }),
    ...membres.map((m) => el("option", { value: m.utilisateur.id, texte: m.utilisateur.id === etat.moi.id ? `${m.utilisateur.pseudo} (toi)` : m.utilisateur.pseudo })));
  choixAuteur.value = membres.some((m) => m.utilisateur.id === filtres.auteur) ? filtres.auteur : "";
  filtres.auteur = choixAuteur.value;
  const choixSalon = $("#filtre-salon");
  const salons = (c?.salons ?? []).filter((s) => s.genre === "texte");
  choixSalon.replaceChildren(el("option", { value: "", texte: "Tous" }), ...salons.map((s) => el("option", { value: s.id, texte: `#${s.nom}` })));
  choixSalon.value = salons.some((s) => s.id === filtres.salon) ? filtres.salon : "";
  filtres.salon = choixSalon.value;
  marquerFiltres();
}

function marquerFiltres() {
  $("#filtre-auteur").closest(".filtre").classList.toggle("actif", (enMp() ? filtres.avec : filtres.auteur) !== "");
  $("#filtre-salon").closest(".filtre").classList.toggle("actif", filtres.salon !== "");
  const semaine = $("#filtre-semaine");
  semaine.classList.toggle("actif", filtres.semaine);
  semaine.setAttribute("aria-pressed", String(filtres.semaine));
}

export const rechercheOuverte = () => !$("#voile-recherche").hidden;

export function ouvrirRecherche() {
  if ($("#ecran-chat").hidden || !$("#voile").hidden || rechercheOuverte()) return;
  if (!enMp() && (etat.vue !== "communaute" || !D.communauteActuelle())) return;
  dernierFocus = document.activeElement;
  // Dans les messages privés, on cherche d'abord dans la conversation ouverte (« Tout le monde » reste un choix).
  if (enMp() && !rechercheOuverte()) filtres.avec = etat.mp.actuelle ?? "";
  remplirSelects();
  const voile = $("#voile-recherche");
  voile.hidden = false;
  voile.classList.remove("entree");
  void voile.offsetWidth;
  voile.classList.add("entree");
  const champ = $("#recherche-texte");
  champ.value = filtres.texte;
  actif = 0;
  afficherResultats();
  champ.focus();
  champ.select();
  if (!aucunFiltre()) lancer();
}

export function fermerRecherche(rendreFocus = true) {
  if (!rechercheOuverte()) return;
  $("#voile-recherche").hidden = true;
  if (rendreFocus && dernierFocus?.isConnected) dernierFocus.focus();
}

async function ouvrirResultat(i) {
  const r = resultats[i];
  if (!r) return;
  fermerRecherche(false);
  if (r.mp) { await crochets.allerAuMessageMp(r.conversation, r.id); return; }
  if (r.fil_de) {
    await allerAuMessage(r.salon_id, r.fil_de);
    await crochets.ouvrirFil(r.fil_de);
    clignoterDansFil(r.id);
  } else {
    await allerAuMessage(r.salon_id, r.id);
  }
}

export function initRecherche() {
  $("#raccourci-recherche").textContent = estMac ? "⌘K" : "Ctrl K";
  $("#bouton-recherche").addEventListener("click", ouvrirRecherche);
  $("#recherche-fermer").addEventListener("click", () => fermerRecherche());
  $("#voile-recherche").addEventListener("mousedown", (e) => { if (e.target.id === "voile-recherche") fermerRecherche(); });
  const relancer = () => { actif = 0; marquerFiltres(); clearTimeout(minuteur); minuteur = setTimeout(lancer, 220); };
  $("#recherche-texte").addEventListener("input", (e) => { filtres.texte = e.target.value; relancer(); if (aucunFiltre()) lancer(); });
  $("#filtre-auteur").addEventListener("change", (e) => { if (enMp()) filtres.avec = e.target.value; else filtres.auteur = e.target.value; relancer(); });
  $("#filtre-salon").addEventListener("change", (e) => { filtres.salon = e.target.value; relancer(); });
  $("#filtre-semaine").addEventListener("click", () => { filtres.semaine = !filtres.semaine; relancer(); });
  $("#recherche-texte").addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); marquerActif(actif + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); marquerActif(actif - 1); }
    else if (e.key === "Enter") { e.preventDefault(); ouvrirResultat(actif); }
  });
  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (rechercheOuverte()) fermerRecherche(); else ouvrirRecherche();
    }
  });
}
