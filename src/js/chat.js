// Le cœur de Concord : l'état (pseudo, salons, messages) et son affichage.
// C'est l'équivalent de app.rs + ui/chat.rs de ton application Rust.

import { $, el, avatar, varsCouleur, heureActuelle, attendre, duree, injecterLogos } from "./outils.js";
import { iconeHTML } from "./icones.js";
import { charger, sauvegarder } from "./stockage.js";

export const etat = { pseudo: "", salons: [], actuel: 0 };

/* =========================================================
   Données
   ========================================================= */
export function salonsParDefaut() {
  return [
    {
      nom: "général",
      messages: [
        { auteur: "Alex", texte: "Salut tout le monde !", heure: "09:12" },
        { auteur: "Sam", texte: "Hello", heure: "09:13" },
        { auteur: "Concord", texte: "Bienvenue ! Crée un salon avec le + à gauche, ou change l'ambiance dans les réglages.", heure: "09:14" },
      ],
    },
    { nom: "gaming", messages: [{ auteur: "Sam", texte: "Qui joue ce soir ?", heure: "18:40" }] },
    { nom: "dev", messages: [] },
  ];
}

// Vérifie qu'un fichier lu est bien une liste de salons (sinon on ignore).
export function normaliserSalons(donnees) {
  if (!Array.isArray(donnees)) return null;
  const salons = donnees
    .filter((s) => s && typeof s.nom === "string" && s.nom.trim() !== "")
    .map((s) => ({
      nom: s.nom.trim(),
      messages: (Array.isArray(s.messages) ? s.messages : [])
        .filter((m) => m && typeof m.auteur === "string" && typeof m.texte === "string")
        .map((m) => ({ auteur: m.auteur, texte: m.texte, heure: typeof m.heure === "string" ? m.heure : "" })),
    }));
  return salons.length > 0 ? salons : null;
}

export async function chargerSalons() {
  etat.salons = normaliserSalons(await charger("salons")) ?? salonsParDefaut();
  etat.actuel = 0;
}

const enregistrer = () => sauvegarder("salons", etat.salons);
const salonActuel = () => etat.salons[etat.actuel];

function membres() {
  const noms = new Set([etat.pseudo]);
  etat.salons.forEach((s) => s.messages.forEach((m) => noms.add(m.auteur)));
  return [...noms].sort((a, b) => a.localeCompare(b, "fr"));
}

/* =========================================================
   Affichage
   ========================================================= */
export function afficherProfil() {
  $("#profil-nom").textContent = etat.pseudo;
  $("#profil-avatar").replaceChildren(avatar(etat.pseudo, 40));
}

export function afficherSalons(animer = false) {
  const liste = $("#liste-salons");
  liste.replaceChildren();
  etat.salons.forEach((salon, i) => {
    const dernier = salon.messages[salon.messages.length - 1];
    const apercu = dernier
      ? `${dernier.auteur === etat.pseudo ? "Toi" : dernier.auteur} : ${dernier.texte}`
      : "Aucun message";
    liste.append(
      el(
        "button",
        {
          type: "button",
          classe: "salon" + (i === etat.actuel ? " actif" : "") + (animer ? " entree" : ""),
          vars: { "--i": i },
          "aria-current": i === etat.actuel ? "true" : false,
          onClick: () => choisirSalon(i),
        },
        el("span", { classe: "salon-anneau", "aria-hidden": "true" }),
        el("span", { classe: "salon-texte" },
          el("span", { classe: "salon-nom", texte: salon.nom }),
          el("span", { classe: "salon-apercu", texte: apercu })
        ),
        dernier?.heure ? el("span", { classe: "salon-heure", texte: dernier.heure }) : null
      )
    );
  });
}

export function afficherMembres() {
  const noms = membres();
  const pile = $("#bouton-membres");
  pile.replaceChildren(
    ...noms.slice(0, 4).map((n) => avatar(n, 34)),
    ...(noms.length > 4 ? [el("span", { classe: "pile-plus", texte: `+${noms.length - 4}` })] : [])
  );
  pile.setAttribute("aria-label", `${noms.length} membre${noms.length > 1 ? "s" : ""}`);

  $("#liste-membres").replaceChildren(
    ...noms.map((n) =>
      el("li", {}, avatar(n, 32),
        el("span", { classe: "pseudo-couleur", vars: varsCouleur(n), texte: n }),
        n === etat.pseudo ? el("span", { classe: "toi", texte: "toi" }) : null
      )
    )
  );
}

function ecranVide(salon) {
  const logo = el("div", { classe: "logo", "data-logo": true });
  const boite = el("div", { classe: "vide" }, logo,
    el("strong", { texte: `#${salon.nom} est vide` }),
    el("span", { classe: "doux", texte: "Écris le premier message pour lancer la conversation." })
  );
  injecterLogos(boite);
  return boite;
}

/**
 * mode : "salon"   → on vient d'ouvrir le salon : les derniers messages arrivent en cascade
 *        "nouveau" → on vient d'envoyer un message : seul le dernier est animé
 *        "aucun"   → simple mise à jour, sans animation (on garde la position de défilement)
 */
export function afficherMessages(mode = "aucun") {
  const salon = salonActuel();
  const zone = $("#messages");
  const hautAvant = zone.scrollTop;

  $("#titre-salon").textContent = salon.nom;
  const n = salon.messages.length;
  $("#sous-titre-salon").textContent = n === 0 ? "Aucun message" : `${n} message${n > 1 ? "s" : ""}`;
  $("#texte-message").placeholder = `Écrire dans #${salon.nom}…`;

  zone.replaceChildren();
  if (n === 0) {
    zone.append(ecranVide(salon));
    return;
  }

  const premierAnime = Math.max(0, n - 14);
  salon.messages.forEach((m, i) => {
    const precedent = salon.messages[i - 1];
    const suite = Boolean(precedent && precedent.auteur === m.auteur);
    const moi = m.auteur === etat.pseudo;

    const anime = (mode === "salon" && i >= premierAnime) || (mode === "nouveau" && i === n - 1);
    const classe = ["msg", moi ? "moi" : "autre", suite ? "suite" : "", anime ? "entree" : ""].filter(Boolean).join(" ");

    const bulle = el("div", { classe: "bulle", texte: m.texte });
    const colonne = el("div", { classe: "msg-col" },
      !suite && !moi
        ? el("div", { classe: "msg-nom" },
            el("span", { classe: "pseudo-couleur", vars: varsCouleur(m.auteur), texte: m.auteur }),
            m.heure ? el("span", { classe: "msg-heure", texte: m.heure }) : null)
        : null,
      bulle
    );

    const actions = el("div", { classe: "msg-actions" },
      m.heure && (moi || suite) ? el("span", { texte: m.heure }) : null, // le premier message d'un groupe a déjà son heure à côté du nom
      moi
        ? el("button", {
            type: "button", classe: "bouton-rond petit", title: "Supprimer ce message", "aria-label": "Supprimer ce message",
            onClick: (e) => supprimer(i, e.currentTarget.closest(".msg")),
          })
        : null
    );
    const corbeille = actions.querySelector("button");
    if (corbeille) corbeille.innerHTML = `<span class="ico">${iconeHTML("corbeille")}</span>`;

    const ligne = el("article", { classe, vars: { "--i": Math.max(0, i - premierAnime) } });
    if (moi) {
      ligne.append(actions, colonne);
    } else {
      ligne.append(
        el("div", { classe: "msg-avatar" }, !suite ? avatar(m.auteur, 40) : null),
        colonne,
        actions
      );
    }
    zone.append(ligne);
  });

  if (mode === "aucun") zone.scrollTop = hautAvant;
  else if (mode === "nouveau") zone.scrollTo({ top: zone.scrollHeight, behavior: "smooth" });
  else zone.scrollTop = zone.scrollHeight;
}

export function afficherTout(mode = "aucun") {
  afficherSalons(mode === "salon");
  afficherMessages(mode);
  afficherMembres();
}

/* =========================================================
   Actions
   ========================================================= */
export function choisirSalon(i) {
  if (i === etat.actuel) return;
  etat.actuel = i;
  afficherSalons();
  afficherMessages("salon");
  const entete = $(".entete");
  entete.classList.remove("change");
  void entete.offsetWidth; // relance l'animation
  entete.classList.add("change");
  $("#texte-message").focus();
}

export function envoyer(texte) {
  const propre = texte.trim();
  if (propre === "") return false;
  salonActuel().messages.push({ auteur: etat.pseudo, texte: propre, heure: heureActuelle() });
  enregistrer();
  afficherSalons();
  afficherMessages("nouveau");
  afficherMembres();
  return true;
}

async function supprimer(index, ligne) {
  ligne?.classList.add("sortie");
  await attendre(duree(260));
  salonActuel().messages.splice(index, 1);
  enregistrer();
  afficherSalons();
  afficherMessages("aucun");
  afficherMembres();
}

/** Crée un salon (ou ouvre celui qui existe déjà). Renvoie { nom, existait } ou null. */
export function creerSalon(saisie) {
  const nom = saisie.trim().toLowerCase().replace(/\s+/g, "-").slice(0, 24);
  if (nom === "") return null;
  const existant = etat.salons.findIndex((s) => s.nom === nom);
  if (existant >= 0) {
    choisirSalon(existant);
    return { nom, existait: true };
  }
  etat.salons.push({ nom, messages: [] });
  etat.actuel = etat.salons.length - 1;
  enregistrer();
  afficherSalons();
  afficherMessages("salon");
  afficherMembres();
  return { nom, existait: false };
}
