// La fenêtre des réglages : Mon compte, Apparence, Notifications, Audio et vidéo, Mises à jour.
// Les réglages de l'appareil sont enregistrés dès qu'on les change (reglages.json) ; le compte, lui, vit sur le serveur.

import { selecteurCouleur } from "./couleur.js";
import { appliquerAccent } from "./themes.js";
import { jouer } from "./sons.js";
import { $, el, avatar, attendre, duree, toast, formats } from "./outils.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { cmd, api, phrase } from "./reseau.js";
import { prefs, enregistrerPrefs } from "./reglages.js";
import { dossierDonnees } from "./stockage.js";
import { versionApp, verifier, versionDisponible, derniereVerification, ouvrirCarte } from "./miseajour.js";
import { libelleProfil } from "./profil.js";
import { demanderPermission } from "./notifications.js";
import { demander, confirmer, ouvrirModale } from "./modale.js";
import { remplirPeripheriques, quitterPagePeripheriques, initPeripheriques } from "./peripheriques.js";

/** La partie « remplie » d'un curseur : on donne sa longueur au style (voir .curseur dans social.css). */
const majPlage = (i) => i.style.setProperty("--p", `${((Number(i.value) - Number(i.min)) / (Number(i.max) - Number(i.min))) * 100}%`);
import { remplirPageDonnees } from "./rgpd.js";
import { estIos } from "./plateforme.js";
import { dessinerReglagesVerrou } from "./verrou.js";

const { etat } = D;
const PAGES = ["compte", "donnees", "securite", "apparence", "notifications", "audio", "maj"];
let crochets = {}; // fonctions fournies par main.js (changer de thème, appliquer les animations…)
let dernierFocus = null;

export const reglagesOuverts = () => !$("#voile").hidden;
const onglet = (nom) => $(`#onglet-${nom}`);

/* ---------- Pages ---------- */
async function remplirPage(nom) {
  if (nom !== "audio") quitterPagePeripheriques();
  if (nom === "compte") {
    $("#compte-avatar").replaceChildren(avatar(etat.moi?.pseudo || "?", 64, etat.moi?.id));
    $("#compte-pseudo").textContent = etat.moi?.pseudo ?? "";
    $("#compte-statut").textContent = libelleProfil();
    $("#compte-point").dataset.statut = etat.moi?.statut ?? "en-ligne";
    $("#dossier-donnees").textContent = await dossierDonnees();
    $("#mdp-etat").textContent = "";
    await remplirAppareils();
  } else if (nom === "donnees") {
    remplirPageDonnees();
    $("#export-etat").textContent = "";
  } else if (nom === "securite") {
    await dessinerReglagesVerrou($("#securite-contenu"));
  } else if (nom === "audio") {
    await remplirPeripheriques();
  } else if (nom === "apparence") {
    $("#option-animations").checked = prefs.animations;
    $("#option-heure12").checked = prefs.heure12;
    $("#taille-messages").value = String(prefs.tailleMessages);
    majPlage($("#taille-messages"));
    afficherTaille();
    dessinerAccent();
    document.querySelectorAll('input[name="affichage"]').forEach((r) => (r.checked = r.value === (prefs.compact ? "compact" : "confortable")));
  } else if (nom === "notifications") {
    const n = prefs.notifs;
    $("#notif-bureau").checked = n.bureau;
    $("#notif-sons").checked = n.sons;
    $("#son-appels").checked = prefs.sons.appels;
    $("#son-vocal").checked = prefs.sons.vocal;
    $("#son-messages").checked = prefs.sons.messages;
    $("#son-volume").value = String(prefs.sons.volume);
    majPlage($("#son-volume"));
    $("#son-volume-valeur").textContent = `${prefs.sons.volume} %`;
    $("#bloc-sons").classList.toggle("inactif", !n.sons);
    $("#notif-apercu").checked = n.apercu;
    document.querySelectorAll('input[name="prevenir"]').forEach((r) => (r.checked = r.value === n.prevenir));
    $("#notif-nuit").checked = n.nuit;
    $("#nuit-de").value = n.de;
    $("#nuit-a").value = n.a;
    marquerNuit();
  } else if (nom === "maj") {
    const v = await versionApp();
    $("#texte-version").textContent = v ? `Tu utilises Concord ${v}.` : "Mode test dans le navigateur (hors application).";
    $("#option-maj-demarrage").checked = prefs.majDemarrage;
    afficherEtatMaj();
  }
}

export function montrerPage(nom, { focus = false } = {}) {
  if (!PAGES.includes(nom)) nom = "compte";
  for (const p of PAGES) {
    const actif = p === nom;
    onglet(p).setAttribute("aria-selected", String(actif));
    onglet(p).tabIndex = actif ? 0 : -1;
    $(`#page-${p}`).hidden = !actif;
  }
  $(".reglages-contenu").scrollTop = 0;
  remplirPage(nom);
  if (focus) onglet(nom).focus();
}

// Trois boutons : annuler (aussi avec Échap) ne supprime rien.
function choisirSuppression() {
  return new Promise((resolve) => {
    let reponse = null;
    ouvrirModale({
      titre: "Que deviennent tes messages ?", classe: "petite", surFermeture: () => resolve(reponse),
      contenu(corps, m) {
        const choisir = (v) => () => { reponse = v; m.fermer(); };
        corps.append(el("p", { classe: "modale-texte", texte: "Tu peux effacer tous tes messages des salons, ou les laisser (ils s'afficheront alors sans ton nom)." }),
          el("div", { classe: "modale-actions colonne" },
            el("button", { type: "button", classe: "bouton secondaire", id: "suppr-annuler", texte: "Annuler, je garde mon compte", onClick: () => m.fermer() }),
            el("button", { type: "button", classe: "bouton secondaire danger", id: "suppr-garder", texte: "Supprimer mon compte, garder mes messages", onClick: choisir("garder") }),
            el("button", { type: "button", classe: "bouton danger-plein", id: "suppr-tout", texte: "Supprimer mon compte et tous mes messages", onClick: choisir("tout") })));
        setTimeout(() => $("#suppr-annuler").focus(), 40);
      },
    });
  });
}

/* ---------- Appareils (chiffrement des messages privés) ---------- */
async function remplirAppareils() {
  const liste = $("#liste-appareils");
  liste.replaceChildren(el("li", { classe: "doux", texte: "Chargement…" }));
  let r;
  try {
    r = await cmd("appareils");
  } catch (e) {
    liste.replaceChildren(el("li", { classe: "doux", texte: phrase(e) }));
    return;
  }
  const court = (id) => id.slice(0, 6);
  liste.replaceChildren(...r.appareils.map((a) => {
    const moi = a.appareil_id === r.mon_appareil;
    return el("li", { classe: "appareil", "data-appareil": a.appareil_id },
      el("span", { classe: "corps" }, el("strong", { texte: moi ? "Cet appareil" : `Appareil ${court(a.appareil_id)}` }),
        el("span", { classe: "doux code-petit", texte: `Clé ${a.cle_identite.slice(0, 10)}…` })),
      moi ? null : el("button", { type: "button", classe: "bouton secondaire danger petit", texte: "Retirer", onClick: async () => {
        const ok = await confirmer({ titre: "Retirer cet appareil ?", texte: "Plus personne ne lui enverra de messages privés. À faire si tu l'as perdu ou revendu.", ok: "Retirer", danger: true });
        if (ok && await A.essayer(() => cmd("retirer_appareil", { id: a.appareil_id }).then(() => true))) { toast("Appareil retiré"); remplirAppareils(); }
      } }));
  }));
}

const afficherTaille = () => {
  $("#taille-messages-valeur").textContent = `${prefs.tailleMessages} px`;
  $("#apercu-taille").style.fontSize = `${prefs.tailleMessages}px`;
};
let paletteAccent = null;
function dessinerAccent() {
  paletteAccent = selecteurCouleur({
    valeur: prefs.accent, vide: "Celle du thème", etiquette: "Couleur d'accent",
    surChangement: (c) => { prefs.accent = c; appliquerAccent(c); enregistrerPrefs(); },
  });
  $("#choix-accent").replaceChildren(paletteAccent);
}
const marquerNuit = () => $("#nuit-heures").classList.toggle("inactif", !prefs.notifs.nuit);

// La ligne « Dernière vérification » et le bouton « Voir la mise à jour ».
function afficherEtatMaj() {
  const quand = derniereVerification();
  $("#maj-derniere").textContent = quand
    ? `Dernière vérification : ${new Date(quand).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })}.`
    : "Pas encore de vérification depuis le lancement.";
  const v = versionDisponible();
  $("#bouton-voir-maj").hidden = !v;
  if (v && !$("#etat-maj").textContent) $("#etat-maj").textContent = `La version ${v} est disponible !`;
}

async function rechercherMiseAJour() {
  const etatTexte = $("#etat-maj");
  etatTexte.textContent = "Recherche…";
  const r = await verifier();
  if (r.etat === "indisponible") etatTexte.textContent = estIos ? "Sur iPhone, les nouvelles versions s'installent avec Xcode (ou TestFlight)." : "Disponible seulement dans l'application installée.";
  else if (r.etat === "a-jour") etatTexte.textContent = "Tu as la dernière version ✓";
  else if (r.etat === "disponible") etatTexte.textContent = `La version ${r.version} est disponible !`;
  else etatTexte.textContent = `Impossible de vérifier : ${r.message}`;
  afficherEtatMaj();
}

/* ---------- Ouvrir et fermer ---------- */
export async function ouvrirReglages(page = "compte") {
  const voile = $("#voile");
  if (!voile.hidden) return;
  dernierFocus = document.activeElement;
  $("#etat-maj").textContent = "";
  versionApp().then((v) => ($("#reglages-version").textContent = v ? `Concord ${v}` : "Concord (test)"));
  voile.hidden = false;
  voile.classList.remove("sortie", "entree");
  void voile.offsetWidth; // relance l'animation d'ouverture
  voile.classList.add("entree");
  montrerPage(page, { focus: true });
}

export async function fermerReglages() {
  const voile = $("#voile");
  if (voile.hidden) return;
  voile.classList.remove("entree");
  voile.classList.add("sortie");
  await attendre(duree(230));
  voile.hidden = true;
  voile.classList.remove("sortie");
  if (dernierFocus?.isConnected) dernierFocus.focus();
}

/* ---------- Branchement ---------- */
export function initParametres(fonctions) {
  crochets = fonctions;

  $("#bouton-reglages").addEventListener("click", () => ouvrirReglages());
  $("#fermer-reglages").addEventListener("click", fermerReglages);
  $("#voile").addEventListener("mousedown", (e) => {
    if (e.target.id === "voile") fermerReglages();
  });
  $("#bouton-deconnexion").addEventListener("click", () => crochets.deconnecter());

  // Menu de gauche : clic, et flèches haut/bas pour passer d'une page à l'autre.
  for (const nom of PAGES) onglet(nom).addEventListener("click", () => montrerPage(nom));
  $(".reglages-onglets").addEventListener("keydown", (e) => {
    const sens = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    if (!sens && e.key !== "Home" && e.key !== "End") return;
    e.preventDefault();
    const actuel = PAGES.findIndex((p) => onglet(p).getAttribute("aria-selected") === "true");
    const suivant = e.key === "Home" ? 0 : e.key === "End" ? PAGES.length - 1 : (actuel + sens + PAGES.length) % PAGES.length;
    montrerPage(PAGES[suivant], { focus: true });
  });

  // Mon compte
  $("#bouton-profil-reglages").addEventListener("click", async () => {
    await fermerReglages();
    crochets.ouvrirProfil();
  });

  initPeripheriques();

  // Changer le mot de passe
  $("#form-mdp").addEventListener("submit", async (e) => {
    e.preventDefault();
    const ancien = $("#mdp-ancien").value, nouveau = $("#mdp-nouveau").value;
    const etatTexte = $("#mdp-etat");
    if (nouveau.length < 10) { etatTexte.textContent = "Le nouveau mot de passe doit faire au moins 10 caractères."; return; }
    etatTexte.textContent = "Un instant…";
    try {
      await api("PUT", "/mot-de-passe", { ancien, nouveau });
      $("#mdp-ancien").value = $("#mdp-nouveau").value = "";
      etatTexte.textContent = "Mot de passe changé ✓";
    } catch (err) {
      etatTexte.textContent = phrase(err);
    }
  });

  // Supprimer mon compte
  $("#bouton-suppression").addEventListener("click", async () => {
    const mdp = await demander({ titre: "Supprimer mon compte", texte: "Ton compte, tes appareils et tes messages privés sont effacés du serveur. Il n'y a pas de retour en arrière. Entre ton mot de passe pour continuer.", etiquette: "Mot de passe", motDePasse: true, ok: "Continuer", maxlength: 200 });
    if (mdp === null) return;
    const choix = await choisirSuppression();
    if (choix === null) return;
    const ok = await A.essayer(() => api("POST", "/moi/suppression", { mot_de_passe: mdp, supprimer_messages: choix === "tout" }).then(() => true));
    if (ok) { await fermerReglages(); toast("Ton compte est supprimé."); crochets.deconnecter({ deja: true }); }
  });

  // Apparence
  document.querySelectorAll('input[name="affichage"]').forEach((r) =>
    r.addEventListener("change", () => {
      prefs.compact = r.value === "compact";
      crochets.appliquerCompact(prefs.compact);
      enregistrerPrefs();
    })
  );
  $("#option-animations").addEventListener("change", (e) => {
    crochets.appliquerAnimations(e.target.checked);
    enregistrerPrefs();
  });

  $("#option-heure12").addEventListener("change", (e) => { prefs.heure12 = e.target.checked; formats.heure12 = prefs.heure12; enregistrerPrefs(); D.notifier("salon"); });
  document.querySelectorAll(".curseur input[type=range]").forEach((i) => i.addEventListener("input", () => majPlage(i)));
  $("#taille-messages").addEventListener("input", (e) => {
    prefs.tailleMessages = Number(e.target.value);
    crochets.appliquerTailleMessages?.(prefs.tailleMessages);
    afficherTaille();
  });
  $("#taille-messages").addEventListener("change", () => enregistrerPrefs());

  // Notifications
  $("#notif-bureau").addEventListener("change", (e) => {
    prefs.notifs.bureau = e.target.checked;
    enregistrerPrefs();
    if (e.target.checked) demanderPermission(); // la fenêtre du système (Mac, Windows) s'ouvre ici, pas au hasard plus tard
  });
  $("#notif-apercu").addEventListener("change", (e) => { prefs.notifs.apercu = e.target.checked; enregistrerPrefs(); });
  $("#notif-sons").addEventListener("change", (e) => { prefs.notifs.sons = e.target.checked; $("#bloc-sons").classList.toggle("inactif", !e.target.checked); enregistrerPrefs(); });
  for (const [id, cle] of [["#son-appels", "appels"], ["#son-vocal", "vocal"], ["#son-messages", "messages"]]) {
    $(id).addEventListener("change", (e) => { prefs.sons[cle] = e.target.checked; enregistrerPrefs(); });
  }
  $("#son-volume").addEventListener("input", (e) => {
    prefs.sons.volume = Number(e.target.value);
    $("#son-volume-valeur").textContent = `${prefs.sons.volume} %`;
  });
  $("#son-volume").addEventListener("change", () => { enregistrerPrefs(); jouer("message", { forcer: true }); });
  $("#son-test-appel").addEventListener("click", () => jouer("entrant", { forcer: true }));
  $("#son-test-vocal").addEventListener("click", () => { jouer("rejoindre", { forcer: true }); setTimeout(() => jouer("quitter", { forcer: true }), 700); });
  $("#son-test-message").addEventListener("click", () => jouer("message", { forcer: true }));
  document.querySelectorAll('input[name="prevenir"]').forEach((r) =>
    r.addEventListener("change", () => { if (r.checked) { prefs.notifs.prevenir = r.value; enregistrerPrefs(); } })
  );
  $("#notif-nuit").addEventListener("change", (e) => { prefs.notifs.nuit = e.target.checked; marquerNuit(); enregistrerPrefs(); });
  for (const [id, cle] of [["#nuit-de", "de"], ["#nuit-a", "a"]]) {
    $(id).addEventListener("change", (e) => {
      if (/^([01]\d|2[0-3]):[0-5]\d$/.test(e.target.value)) prefs.notifs[cle] = e.target.value;
      else e.target.value = prefs.notifs[cle]; // champ vidé : on remet l'ancienne heure
      enregistrerPrefs();
    });
  }

  // Mises à jour
  $("#option-maj-demarrage").addEventListener("change", (e) => { prefs.majDemarrage = e.target.checked; enregistrerPrefs(); });
  $("#bouton-verifier").addEventListener("click", rechercherMiseAJour);
  $("#bouton-voir-maj").addEventListener("click", async () => {
    await fermerReglages();
    ouvrirCarte();
  });
}

