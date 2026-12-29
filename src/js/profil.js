// Profil et statut : la petite fenêtre qui s'ouvre quand on clique sur son nom, en bas à gauche.
// On y choisit son statut (En ligne, Absent…), une phrase à afficher, et un petit « À propos de moi ».
// Tout est enregistré sur le serveur : tes amis voient ton statut et ta phrase.

import { $, el, avatar, toast, heureDe, dateLongue } from "./outils.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { iconeEl } from "./icones.js";
import { ouvrirEditionProfil } from "./profil-edition.js";

const { etat } = D;
export const STATUTS = ["en-ligne", "absent", "ne-pas-deranger", "invisible"];

/** Phrases toutes faites sous le nom. « Joue à » attend le nom du jeu, tapé juste après. */
export const PHRASES_RAPIDES = [
  { icone: "🎮", debut: "Joue à ", libelle: "Joue à…", ouvert: true },
  { icone: "💻", debut: "Au travail", libelle: "Au travail" },
  { icone: "📚", debut: "Révise", libelle: "Révise" },
  { icone: "🎧", debut: "Écoute de la musique", libelle: "Musique" },
  { icone: "🍽️", debut: "Mange", libelle: "Mange" },
];

export const INFOS_STATUT = {
  "en-ligne": { nom: "En ligne", desc: "Tu apparais disponible." },
  absent: { nom: "Absent", desc: "Tu n'es pas devant l'écran." },
  "ne-pas-deranger": { nom: "Ne pas déranger", desc: "Aucune notification ne vient te déranger." },
  invisible: { nom: "Invisible", desc: "Tu apparais hors ligne." },
};

const popover = () => $("#popover-profil");
export const profilOuvert = () => !popover().hidden;

/** Mon profil, tel que le serveur le connaît (la phrase expirée n'est plus montrée). */
function profil() {
  const m = etat.moi;
  const expire = m.statut_expire && m.statut_expire > 0 ? m.statut_expire : null;
  const perime = expire !== null && Date.now() >= expire;
  return { statut: m.statut, texte: perime ? "" : m.statut_texte ?? "", expire: perime ? null : expire, apropos: m.apropos ?? "", depuis: m.cree_le };
}

/** Le texte affiché sous mon nom : ma phrase, ou à défaut le nom du statut. */
export const libelleProfil = () => (etat.moi ? profil().texte.trim() || INFOS_STATUT[profil().statut].nom : "");

/** Met à jour tout ce qui montre mon statut : bas de la barre, pastille sur l'avatar. */
export function appliquerProfil() {
  if (!etat.moi) return;
  const p = profil();
  etat.statut = p.statut;
  const texte = libelleProfil();
  $("#profil-nom").textContent = etat.moi.pseudo;
  $("#profil-avatar").replaceChildren(avatar(etat.moi.pseudo, 40, etat.moi.id));
  $("#profil-statut-texte").textContent = texte;
  $("#profil-statut .point-statut").dataset.statut = p.statut;
  $("#profil-point").dataset.statut = p.statut;
  $("#bouton-profil").title = texte;
  if ($("#compte-statut")) {
    $("#compte-statut").textContent = texte;
    $("#compte-point").dataset.statut = p.statut;
  }
}

/* ---------- La fenêtre ---------- */
function construire() {
  const p = profil();

  const choix = STATUTS.map((id) => {
    const radio = el("input", { type: "radio", name: "statut", value: id });
    radio.checked = p.statut === id;
    return el("label", { classe: "choix-statut" },
      radio,
      el("span", { classe: "point-statut", "data-statut": id }),
      el("span", { classe: "choix-texte" },
        el("strong", { texte: INFOS_STATUT[id].nom }),
        el("span", { classe: "doux", texte: INFOS_STATUT[id].desc })
      )
    );
  });

  const texte = el("input", {
    id: "profil-texte", classe: "champ", type: "text", maxlength: "60", spellcheck: "true",
    placeholder: "ex : en train de coder", "aria-label": "Phrase affichée sous mon nom",
  });
  texte.value = p.texte;

  const rapides = el("div", { classe: "phrases-rapides", role: "group", "aria-label": "Phrases toutes faites" },
    ...PHRASES_RAPIDES.map((r) => el("button", {
      type: "button", classe: "puce-phrase", "data-rapide": r.ouvert ? "jeu" : r.libelle, texte: `${r.icone} ${r.libelle}`,
      onClick: () => {
        texte.value = `${r.icone} ${r.debut}`.slice(0, 60);
        if (expiration.value === "") expiration.value = "240"; // une phrase de ce genre ne doit pas rester des jours
        texte.focus();
        const fin = texte.value.length;
        texte.setSelectionRange(fin, fin);
      },
    })));

  const garde = p.texte && p.expire !== null;
  const expiration = el("select", { id: "profil-expire", classe: "champ", "aria-label": "Effacer ma phrase" },
    ...(garde ? [el("option", { value: "garder", texte: `Garder (jusqu'à ${heureDe(p.expire)})` })] : []),
    el("option", { value: "", texte: "Ne pas effacer" }),
    el("option", { value: "30", texte: "Effacer dans 30 minutes" }),
    el("option", { value: "60", texte: "Effacer dans 1 heure" }),
    el("option", { value: "240", texte: "Effacer dans 4 heures" }),
    el("option", { value: "jour", texte: "Effacer ce soir" })
  );
  expiration.value = garde ? "garder" : "";

  const apropos = el("textarea", {
    id: "profil-apropos", classe: "champ", maxlength: "140", rows: "2", spellcheck: "true",
    placeholder: "Quelques mots sur toi", "aria-label": "À propos de moi",
  });
  apropos.value = p.apropos;
  const compteur = el("span", { classe: "doux compteur", texte: `${apropos.value.length} / 140` });
  apropos.addEventListener("input", () => (compteur.textContent = `${apropos.value.length} / 140`));

  const depuis = dateLongue(p.depuis);

  const enregistrer = el("button", { type: "button", classe: "bouton petit", id: "profil-enregistrer", texte: "Enregistrer" });
  enregistrer.addEventListener("click", async () => {
    const phrase = texte.value.trim().slice(0, 60);
    let expire = 0;
    if (phrase) {
      const v = expiration.value;
      if (v === "garder") expire = p.expire ?? 0;
      else if (v === "jour") {
        const soir = new Date();
        soir.setHours(23, 59, 59, 999);
        expire = soir.getTime();
      } else if (v) expire = Date.now() + Number(v) * 60000;
    }
    const statut = popover().querySelector('input[name="statut"]:checked')?.value ?? p.statut;
    enregistrer.disabled = true;
    const ok = await A.essayer(() => A.modifierProfil({ statut, statut_texte: phrase, statut_expire: expire, apropos: apropos.value.trim().slice(0, 140) }).then(() => true));
    enregistrer.disabled = false;
    if (!ok) return;
    appliquerProfil();
    fermerProfil();
    toast("Profil enregistré");
  });
  const annuler = el("button", { type: "button", classe: "bouton petit secondaire", texte: "Annuler", onClick: () => fermerProfil() });

  popover().replaceChildren(
    el("div", { classe: "cp-tete" },
      avatar(etat.moi.pseudo, 52, etat.moi.id),
      el("div", { classe: "cp-nom" },
        el("strong", { texte: etat.moi.pseudo }),
        el("span", { classe: "doux", texte: `Membre depuis le ${depuis}` })
      )
    ),
    el("div", { classe: "cp-bloc" }, el("h4", { texte: "Statut" }), el("div", { classe: "choix-liste", role: "radiogroup", "aria-label": "Statut" }, ...choix)),
    el("div", { classe: "cp-bloc" },
      el("h4", { texte: "Phrase sous mon nom" }),
      rapides,
      texte,
      expiration
    ),
    el("div", { classe: "cp-bloc" },
      el("div", { classe: "cp-ligne" }, el("h4", { texte: "À propos de moi" }), compteur),
      apropos
    ),
    el("div", { classe: "cp-bloc" },
      el("button", { type: "button", classe: "bouton petit secondaire bouton-plein", id: "bouton-photo-banniere", onClick: () => { fermerProfil(false); ouvrirEditionProfil(); } },
        iconeEl("image"), el("span", { texte: "Ma photo, ma bannière et ma couleur…" }))),
    el("div", { classe: "cp-pied" }, annuler, enregistrer)
  );
}

function placer() {
  const pop = popover();
  const r = $("#bouton-profil").getBoundingClientRect();
  if (r.width === 0) {
    // Petit écran : le bas de la barre est caché, on pose la fenêtre dans le coin.
    pop.style.left = "16px";
    pop.style.bottom = "16px";
    pop.style.maxHeight = `${innerHeight - 32}px`;
    return;
  }
  pop.style.left = `${Math.max(8, r.left - 4)}px`;
  pop.style.bottom = `${innerHeight - r.top + 8}px`;
  pop.style.maxHeight = `${r.top - 20}px`;
}

export function ouvrirProfil() {
  if ($("#ecran-chat").hidden || !etat.moi) return;
  construire();
  popover().hidden = false;
  placer();
  $("#bouton-profil").setAttribute("aria-expanded", "true");
  (popover().querySelector('input[name="statut"]:checked') ?? popover().querySelector("input"))?.focus({ preventScroll: true });
}

export function fermerProfil(rendreFocus = true) {
  if (popover().hidden) return;
  popover().hidden = true;
  $("#bouton-profil").setAttribute("aria-expanded", "false");
  if (rendreFocus && $("#bouton-profil").offsetWidth > 0) $("#bouton-profil").focus();
}

export function initProfil() {
  $("#bouton-profil").addEventListener("click", (e) => {
    e.stopPropagation();
    if (profilOuvert()) fermerProfil();
    else ouvrirProfil();
  });
  document.addEventListener("click", (e) => {
    if (profilOuvert() && !popover().contains(e.target) && !e.target.closest("#bouton-profil")) fermerProfil(false);
  });
  window.addEventListener("resize", () => profilOuvert() && placer());
  // Toutes les 30 secondes : la phrase a-t-elle expiré ?
  setInterval(() => {
    if (etat.moi && etat.moi.statut_expire > 0 && Date.now() >= etat.moi.statut_expire) appliquerProfil();
  }, 30000);
  D.abonner("moi", appliquerProfil);
}
