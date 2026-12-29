// Chef d'orchestre : démarrage, écrans, rideau avec le logo, réglages, connexion et déconnexion.

import { $, el, attendre, duree, animationsReduites, injecterLogos, toast, formats } from "./outils.js";
import { injecterIcones } from "./icones.js";
import { dansTauri } from "./stockage.js";
import { THEMES, appliquerTheme, appliquerAccent, changerTheme, construireThemes } from "./themes.js";
import { initSelecteurs } from "./selecteur.js";
import { initImages } from "./images.js";
import { initPersonnes } from "./personnes.js";
import { verifierBienvenue } from "./bienvenue.js";
import { initMiseAJour, versionApp, disponibleDansCetteAppli } from "./miseajour.js";
import { estMac, estTactile } from "./plateforme.js";
import * as Tel from "./telephone.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { cmd, phrase, reseauDisponible } from "./reseau.js";
import { initConnexion, montrerEcranConnexion } from "./connexion.js";
import { etat, initChat, afficherMessages, envoyer, envoyerVocal, definirCitation, crochets, majBoutonEnvoyer } from "./chat.js";
import * as F from "./fichiers.js";
import { initRail, afficherRail } from "./rail.js";
import { initSalons, afficherSalons } from "./salons.js";
import { initAdmin } from "./admin.js";
import { initRgpd, verifierPolitique, ouvrirRegles } from "./rgpd.js";
import { initFichiers } from "./fichiers.js";
import { initSignalements } from "./signalements.js";
import { initNotifications } from "./notifications.js";
import { initMembres, afficherMembres } from "./membres.js";
import { initFil, fermerFil } from "./fil.js";
import { initRecherche, rechercheOuverte, fermerRecherche } from "./recherche.js";
import { initProfil, appliquerProfil, ouvrirProfil, profilOuvert, fermerProfil } from "./profil.js";
import { initParametres, fermerReglages, reglagesOuverts } from "./parametres.js";
import { initMp, chargerConversations, afficherVue, envoyerTexteA } from "./mp.js";
import { initMessagesPlus } from "./messages-plus.js";
import { initEvenements, ouvrirEvenements } from "./evenements.js";
import { initCommunautePlus } from "./communaute-plus.js";
import { initVerrou } from "./verrou.js";
import { initSortie } from "./sortie.js";
import { viderMaintenant } from "./local.js";
import { initAppel } from "./appel.js";
import { debloquerAudio } from "./sons.js";
import { initVocal, brancherVocal, demarrerVocal } from "./vocal.js";
import { modaleOuverte, fermerToutesModales } from "./modale.js";
import { prefs, chargerPrefs, enregistrerPrefs } from "./reglages.js";

const racine = document.documentElement;

/* =========================================================
   Réglages (thème, animations, affichage) : voir reglages.js et parametres.js
   ========================================================= */
function appliquerAnimations(actives) {
  prefs.animations = actives;
  racine.classList.toggle("sans-anim", !actives);
}

function appliquerCompact(actif) {
  prefs.compact = actif;
  racine.classList.toggle("compact", actif);
}

async function choisirTheme(id, origine) {
  const logoVisible = !$("#ecran-chat").hidden
    ? $("#logo-barre")
    : [...document.querySelectorAll("#ecran-connexion .logo")].find((l) => l.offsetWidth > 0);
  await changerTheme(id, logoVisible ?? origine);
  enregistrerPrefs();
}

/* =========================================================
   Rideau : le logo apparaît à chaque grand changement
   ========================================================= */
const rideau = $("#rideau");

function construireMot() {
  $("#mot").replaceChildren(
    ...[..."Concord"].map((lettre, i) => el("span", { texte: lettre, vars: { "--i": i } }))
  );
}

// Un seul passage de rideau à la fois : si un nouveau passage commence pendant qu'un autre se termine (déconnexion juste
// après l'ouverture, par exemple), l'ancien est annulé, et ses animations annulées ne doivent pas faire échouer le nouveau.
let rideauPassage = 0;

async function rideauMontrer(mode) {
  rideauPassage++;
  rideau.getAnimations().forEach((a) => a.cancel());
  rideau.className = `rideau ${mode}`;
  injecterLogos(rideau); // on recrée le logo pour relancer son animation
  rideau.hidden = false;
  await rideau.animate({ opacity: [0, 1] }, { duration: duree(260), fill: "forwards" }).finished.catch(() => {});
}

async function rideauCacher() {
  const passage = rideauPassage;
  await rideau.animate({ opacity: [1, 0] }, { duration: duree(450), easing: "ease" }).finished.catch(() => {});
  if (passage !== rideauPassage) return; // un autre passage a repris le rideau : c'est à lui de le lever
  rideau.hidden = true;
  rideau.getAnimations().forEach((a) => a.cancel());
}

// Passage d'un écran à l'autre, caché derrière le rideau. Si le changement échoue, le rideau se lève quand même
// et l'erreur est renvoyée à l'appelant (qui peut l'afficher).
async function passer(changement) {
  await rideauMontrer("passage");
  try {
    await changement();
    await attendre(duree(700));
  } finally {
    await rideauCacher();
  }
}

/* =========================================================
   Écrans
   ========================================================= */
function animerEntree(ecran) {
  ecran.classList.remove("entree");
  void ecran.offsetWidth;
  ecran.classList.add("entree");
  setTimeout(() => ecran.classList.remove("entree"), 1500);
}

function montrerConnexion(message = "") {
  $("#ecran-chat").hidden = true;
  $("#ecran-connexion").hidden = false;
  animerEntree($(".carte-connexion"));
  montrerEcranConnexion({ message, serveur: prefs.serveur, pseudo: prefs.pseudo });
}

/** La taille du texte des messages (réglage de l'apparence). */
export function appliquerTailleMessages(px) {
  racine.style.setProperty("--taille-messages", `${px}px`);
}

async function montrerChat(r) {
  // Sur téléphone, on arrive sur la liste (pas directement dans un salon).
  return Tel.enRestantSurLaListe(() => ouvrirChat(r)).finally(() => Tel.reinitialiser());
}

async function ouvrirChat(r) {
  await A.ouvrirSession(r);
  prefs.serveur = r.adresse;
  prefs.pseudo = r.moi.pseudo;
  enregistrerPrefs();
  $("#ecran-connexion").hidden = true;
  $("#ecran-chat").hidden = false;
  $("#fil").hidden = true;
  $("#ecran-chat").classList.remove("avec-fil");
  definirCitation(null);
  afficherVue();
  appliquerProfil();
  afficherRail();
  afficherSalons(true);
  const premiere = etat.communautes[0];
  if (premiere) await A.choisirCommunaute(premiere.id).catch((e) => toast(phrase(e)));
  else afficherMessages("salon");
  afficherMembres();
  animerEntree($("#ecran-chat"));
  chargerConversations().catch(() => {});
  if (!estTactile()) setTimeout(() => $("#texte-message").focus(), 500); // sur écran tactile, le clavier ne doit pas s'ouvrir tout seul
  verifierBienvenue().catch(() => {});
  // Politique modifiée depuis ta dernière visite ? Elle doit être relue et acceptée (sans bloquer l'affichage).
  verifierPolitique({ deconnecter }).catch(() => {});
}

/* =========================================================
   Déconnexion
   ========================================================= */
let deconnexionEnCours = false;
async function deconnecter({ message = "" } = {}) {
  if (deconnexionEnCours || $("#ecran-chat").hidden) return;
  deconnexionEnCours = true;
  try {
    await fermerReglages();
    fermerToutesModales();
    fermerProfil(false);
    fermerRecherche(false);
    F.vider();
    F.viderCache();
    await viderMaintenant().catch(() => {}); // brouillons et messages programmés : écrits avant de fermer la session
    await cmd("deconnecter").catch(() => {}); // même si le serveur ne répond pas, on oublie la session ici
    await passer(async () => {
      D.reinitialiser();
      Tel.reinitialiser();
      montrerConnexion(message);
    });
  } finally {
    deconnexionEnCours = false;
  }
}

/* =========================================================
   Branchement des événements
   ========================================================= */
function brancherEvenements() {
  // Envoi de message (salon ou message privé)
  const champ = $("#texte-message");
  const bouton = $("#bouton-envoyer");
  $("#form-message").addEventListener("submit", async (e) => {
    e.preventDefault();
    const texte = champ.value;
    const avecFichiers = F.pretes().length > 0;
    if ((texte.trim() === "" && !avecFichiers) || champ.disabled) return;
    if (F.enCours()) { toast("Un fichier est encore en préparation."); return; }
    champ.value = "";
    bouton.disabled = true;
    const ok = etat.vue === "mp" ? await crochets.envoyerMp(texte) : await envoyer(texte);
    if (!ok) {
      // L'envoi a échoué : on rend le texte à la personne (sauf si elle a déjà recommencé à écrire).
      if (champ.value === "") champ.value = texte;
      majBoutonEnvoyer();
    } else {
      bouton.classList.remove("envol");
      void bouton.offsetWidth;
      bouton.classList.add("envol");
    }
    champ.focus();
  });

  // Logo de la barre : petit tour sur lui-même
  $("#logo-barre").addEventListener("click", (e) => {
    if (animationsReduites()) return;
    e.currentTarget.animate(
      [{ transform: "rotate(0) scale(1)" }, { transform: "rotate(200deg) scale(1.25)" }, { transform: "rotate(360deg) scale(1)" }],
      { duration: 750, easing: "cubic-bezier(0.3, 1.2, 0.4, 1)" }
    );
  });

  // Échap : ferme ce qui est ouvert, du plus « devant » au plus « derrière »
  // (les fenêtres, la liste des réactions, les membres et le formulaire de salon se gèrent eux-mêmes).
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || modaleOuverte()) return;
    if (rechercheOuverte()) fermerRecherche();
    else if (reglagesOuverts()) fermerReglages();
    else if (profilOuvert()) fermerProfil();
    else if (etat.filId && $("#fil").contains(document.activeElement)) fermerFil();
  });

  // Indicateur de connexion en direct
  D.abonner("connexion", () => {
    const pastille = $("#statut-reseau");
    pastille.hidden = etat.enLigne;
  });

  // Ce que dit le serveur et qui change l'écran
  D.abonner("session-terminee", () => deconnecter({ message: "Ta session s'est terminée. Connecte-toi à nouveau." }));
  D.abonner("fermeture", (d) => { if (d?.raison) toast(d.raison); });
  const apresDepart = () => {
    if (etat.vue !== "communaute" || etat.commId) return;
    const suivante = etat.communautes[0];
    if (suivante) A.essayer(() => Tel.enRestantSurLaListe(() => A.choisirCommunaute(suivante.id)));
    else { afficherSalons(false); afficherMessages("salon"); }
  };
  D.abonner("exclu", (c, raison) => {
    toast(c ? `Tu n'es plus dans « ${c.nom} »${raison ? ` : ${raison}` : "."}` : "Tu as été retiré d'une communauté.", 5000);
    apresDepart();
  });
  D.abonner("communaute-supprimee", () => { toast("Cette communauté a été supprimée.", 4500); apresDepart(); });
}

/* =========================================================
   Démarrage
   ========================================================= */
async function reprendreSession() {
  let session = null;
  try { session = await cmd("session_enregistree"); } catch { /* pas de session */ }
  if (!session) return { ecran: "connexion" };
  try {
    return { ecran: "chat", r: await cmd("reprendre") };
  } catch (e) {
    const expiree = e?.statut === 401 || e?.genre === "non_connecte";
    return { ecran: "connexion", message: expiree ? "Ta session a expiré. Connecte-toi à nouveau." : `${phrase(e)} Vérifie que le serveur est démarré.`, serveur: session.adresse };
  }
}

async function demarrer() {
  if (estMac) racine.classList.add("mac"); // barre de titre transparente (pas sur iPhone)

  injecterIcones();
  injecterLogos();
  construireMot();

  await chargerPrefs();
  appliquerAnimations(prefs.animations);
  appliquerCompact(prefs.compact);
  appliquerTheme(prefs.theme);
  appliquerAccent(prefs.accent);
  appliquerTailleMessages(prefs.tailleMessages);
  formats.heure12 = prefs.heure12;
  initSelecteurs();
  initImages();

  construireThemes($("#themes"), "carte", (id, bouton) => choisirTheme(id, bouton));
  construireThemes($("#themes-rapides"), "point", (id, bouton) => choisirTheme(id, bouton));
  brancherEvenements();
  initChat();
  initFichiers();
  initSignalements();
  initRgpd();
  initNotifications();
  crochets.ouvrirRegles = ouvrirRegles;
  initFil();
  initRecherche();
  initProfil();
  initRail();
  Tel.initTelephone();
  initSalons();
  initAdmin();
  initMembres();
  initMp();
  initMessagesPlus();
  initEvenements();
  initCommunautePlus();
  crochets.deconnecter = deconnecter;
  initVerrou();
  initSortie({ envoyerMessagePrive: (uid, texte) => envoyerTexteA(uid, texte) });
  crochets.ouvrirEvenements = () => ouvrirEvenements();
  initPersonnes();
  initAppel();
  debloquerAudio();
  initVocal();
  // Revenir sur l'appli (écran déverrouillé, autre fenêtre) : le salon ouvert est lu, plus de pastille coincée.
  document.addEventListener("visibilitychange", () => { if (!document.hidden) D.lireSalonAffiche(); });
  window.addEventListener("focus", () => D.lireSalonAffiche());
  window.addEventListener("pageshow", () => D.lireSalonAffiche());
  // Le micro : le message vocal part dans le salon ou dans la conversation privée ouverte.
  brancherVocal(() => demarrerVocal((v) => (etat.vue === "mp" ? crochets.envoyerVocalMp(v) : envoyerVocal(v))));
  initConnexion({
    quandConnecte: (r) => passer(() => montrerChat(r)),
    dernierServeur: prefs.serveur,
    dernierPseudo: prefs.pseudo,
  });
  initParametres({ appliquerAnimations, appliquerCompact, appliquerTailleMessages, deconnecter, ouvrirProfil });
  initMiseAJour(() => prefs.majDemarrage);
  if (reseauDisponible) await A.brancherFlux(); // écoute les événements du serveur avant toute connexion

  versionApp().then((v) => ($("#pastille-version").textContent = v ? `v${v}` : "test"));

  // Introduction : le logo se dessine pendant qu'on regarde si une session est déjà ouverte.
  const [debut] = await Promise.all([reseauDisponible ? reprendreSession() : { ecran: "connexion" }, attendre(animationsReduites() ? 350 : 2300)]);
  if (debut.ecran === "chat") {
    try { await montrerChat(debut.r); }
    catch (e) { montrerConnexion(phrase(e)); }
  } else {
    if (debut.serveur) prefs.serveur = debut.serveur;
    montrerConnexion(debut.message ?? "");
  }
  await rideauCacher();
}

demarrer();

// Utile pour les essais dans la console du navigateur (jamais de mot de passe ni de jeton ici : le cœur Rust les garde).
window.concord = { etat, prefs, themes: THEMES, dansTauri, disponibleDansCetteAppli };
