// Chef d'orchestre : démarrage, écrans, rideau avec le logo, réglages.

import { $, el, attendre, duree, animationsReduites, injecterLogos, toast } from "./outils.js";
import { injecterIcones } from "./icones.js";
import { charger, sauvegarder, dossierDonnees, dansTauri } from "./stockage.js";
import { THEMES, themeActuel, appliquerTheme, changerTheme, construireThemes } from "./themes.js";
import { verifier, initMiseAJour, versionApp, disponibleDansCetteAppli } from "./miseajour.js";
import { etat, chargerSalons, afficherProfil, afficherSalons, afficherMessages, afficherMembres, envoyer, creerSalon } from "./chat.js";

const racine = document.documentElement;
const reglages = { theme: "ivoire", animations: true, pseudo: "" };

/* =========================================================
   Réglages (thème, animations, pseudo retenu)
   ========================================================= */
const enregistrerReglages = () =>
  sauvegarder("reglages", { theme: themeActuel(), animations: reglages.animations, pseudo: etat.pseudo || "" });

function appliquerAnimations(actives) {
  reglages.animations = actives;
  racine.classList.toggle("sans-anim", !actives);
}

async function choisirTheme(id, origine) {
  const logoVisible = !$("#ecran-chat").hidden
    ? $("#logo-barre")
    : [...document.querySelectorAll("#ecran-connexion .logo")].find((l) => l.offsetWidth > 0);
  await changerTheme(id, logoVisible ?? origine);
  enregistrerReglages();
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

async function rideauMontrer(mode) {
  rideau.className = `rideau ${mode}`;
  injecterLogos(rideau); // on recrée le logo pour relancer son animation
  rideau.hidden = false;
  await rideau.animate({ opacity: [0, 1] }, { duration: duree(260), fill: "forwards" }).finished;
}

async function rideauCacher() {
  await rideau.animate({ opacity: [1, 0] }, { duration: duree(450), easing: "ease" }).finished;
  rideau.hidden = true;
  rideau.getAnimations().forEach((a) => a.cancel());
}

// Passage d'un écran à l'autre, caché derrière le rideau.
async function passer(changement) {
  await rideauMontrer("passage");
  await changement();
  await attendre(duree(700));
  await rideauCacher();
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

function montrerConnexion() {
  $("#ecran-chat").hidden = true;
  $("#ecran-connexion").hidden = false;
  animerEntree($(".carte-connexion"));
  $("#pseudo").value = "";
  $("#erreur-connexion").hidden = true;
  setTimeout(() => $("#pseudo").focus(), 400);
}

async function montrerChat(pseudo) {
  etat.pseudo = pseudo;
  await chargerSalons();
  $("#ecran-connexion").hidden = true;
  $("#ecran-chat").hidden = false;
  afficherProfil();
  afficherSalons(true);
  afficherMessages("salon");
  afficherMembres();
  animerEntree($("#ecran-chat"));
  enregistrerReglages();
  setTimeout(() => $("#texte-message").focus(), 500);
}

/* =========================================================
   Réglages : fenêtre
   ========================================================= */
async function ouvrirReglages() {
  const voile = $("#voile");
  const v = await versionApp();
  $("#texte-version").textContent = v ? `Tu utilises Concord ${v}.` : "Mode test dans le navigateur (hors application).";
  $("#option-animations").checked = reglages.animations;
  $("#etat-maj").textContent = "";
  $("#dossier-donnees").textContent = await dossierDonnees();
  voile.hidden = false;
  voile.classList.remove("sortie");
  voile.classList.add("entree");
}

async function fermerReglages() {
  const voile = $("#voile");
  if (voile.hidden) return;
  voile.classList.remove("entree");
  voile.classList.add("sortie");
  await attendre(duree(230));
  voile.hidden = true;
  voile.classList.remove("sortie");
}

async function rechercherMiseAJour() {
  const etatTexte = $("#etat-maj");
  etatTexte.textContent = "Recherche…";
  const r = await verifier();
  if (r.etat === "indisponible") etatTexte.textContent = "Disponible seulement dans l'application installée.";
  else if (r.etat === "a-jour") etatTexte.textContent = "Tu as la dernière version ✓";
  else if (r.etat === "disponible") etatTexte.textContent = `La version ${r.version} est disponible !`;
  else etatTexte.textContent = `Impossible de vérifier : ${r.message}`;
}

/* =========================================================
   Branchement des événements
   ========================================================= */
function brancherEvenements() {
  // Connexion
  $("#form-connexion").addEventListener("submit", async (e) => {
    e.preventDefault();
    const pseudo = $("#pseudo").value.trim();
    if (!pseudo) {
      $("#erreur-connexion").hidden = false;
      $("#pseudo").animate(
        [{ transform: "translateX(0)" }, { transform: "translateX(-8px)" }, { transform: "translateX(8px)" }, { transform: "translateX(-5px)" }, { transform: "translateX(0)" }],
        { duration: duree(350) }
      );
      return;
    }
    $("#erreur-connexion").hidden = true;
    await passer(() => montrerChat(pseudo));
  });
  $("#pseudo").addEventListener("input", () => ($("#erreur-connexion").hidden = true));

  // Envoi de message
  const champ = $("#texte-message");
  const bouton = $("#bouton-envoyer");
  champ.addEventListener("input", () => (bouton.disabled = champ.value.trim() === ""));
  $("#form-message").addEventListener("submit", (e) => {
    e.preventDefault();
    if (envoyer(champ.value)) {
      champ.value = "";
      bouton.disabled = true;
      bouton.classList.remove("envol");
      void bouton.offsetWidth;
      bouton.classList.add("envol");
    }
    champ.focus();
  });

  // Nouveau salon
  const form = $("#form-salon");
  const plus = $("#bouton-nouveau-salon");
  const basculerFormSalon = (ouvrir) => {
    form.classList.toggle("ouvert", ouvrir);
    plus.setAttribute("aria-expanded", String(ouvrir));
    if (ouvrir) setTimeout(() => $("#nom-salon").focus(), 120);
  };
  plus.addEventListener("click", () => basculerFormSalon(!form.classList.contains("ouvert")));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const r = creerSalon($("#nom-salon").value);
    if (!r) return;
    $("#nom-salon").value = "";
    basculerFormSalon(false);
    toast(r.existait ? `Le salon #${r.nom} existe déjà, on y va !` : `Salon #${r.nom} créé`);
  });

  // Membres (fenêtre flottante)
  const pile = $("#bouton-membres");
  const pop = $("#popover-membres");
  const basculerMembres = (ouvrir) => {
    pop.hidden = !ouvrir;
    pile.setAttribute("aria-expanded", String(ouvrir));
  };
  pile.addEventListener("click", (e) => { e.stopPropagation(); basculerMembres(pop.hidden); });
  document.addEventListener("click", (e) => { if (!pop.hidden && !pop.contains(e.target)) basculerMembres(false); });

  // Logo de la barre : petit tour sur lui-même
  $("#logo-barre").addEventListener("click", (e) => {
    if (animationsReduites()) return;
    e.currentTarget.animate(
      [{ transform: "rotate(0) scale(1)" }, { transform: "rotate(200deg) scale(1.25)" }, { transform: "rotate(360deg) scale(1)" }],
      { duration: 750, easing: "cubic-bezier(0.3, 1.2, 0.4, 1)" }
    );
  });

  // Réglages
  $("#bouton-reglages").addEventListener("click", ouvrirReglages);
  $("#fermer-reglages").addEventListener("click", fermerReglages);
  $("#voile").addEventListener("mousedown", (e) => { if (e.target.id === "voile") fermerReglages(); });
  $("#option-animations").addEventListener("change", (e) => { appliquerAnimations(e.target.checked); enregistrerReglages(); });
  $("#bouton-verifier").addEventListener("click", rechercherMiseAJour);
  $("#bouton-deconnexion").addEventListener("click", async () => {
    await fermerReglages();
    etat.pseudo = "";
    await enregistrerReglages();
    await passer(async () => montrerConnexion());
  });

  // Clavier
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (!$("#voile").hidden) fermerReglages();
    else if (!pop.hidden) basculerMembres(false);
    else if (form.classList.contains("ouvert")) basculerFormSalon(false);
  });
}

/* =========================================================
   Démarrage
   ========================================================= */
async function demarrer() {
  if (/Mac/i.test(navigator.userAgent)) racine.classList.add("mac"); // barre de titre transparente

  injecterIcones();
  injecterLogos();
  construireMot();

  const sauve = (await charger("reglages")) ?? {};
  if (typeof sauve.animations === "boolean") appliquerAnimations(sauve.animations);
  appliquerTheme(typeof sauve.theme === "string" ? sauve.theme : "ivoire");

  construireThemes($("#themes"), "carte", (id, bouton) => choisirTheme(id, bouton));
  construireThemes($("#themes-rapides"), "point", (id, bouton) => choisirTheme(id, bouton));
  brancherEvenements();
  initMiseAJour();

  versionApp().then((v) => ($("#pastille-version").textContent = v ? `v${v}` : "test"));

  // Introduction : le logo se dessine, puis on révèle l'écran qui convient.
  await attendre(animationsReduites() ? 350 : 2300);
  const pseudo = typeof sauve.pseudo === "string" ? sauve.pseudo.trim() : "";
  if (pseudo) await montrerChat(pseudo);
  else montrerConnexion();
  await rideauCacher();
}

demarrer();

// Utile pour les essais dans la console du navigateur.
window.concord = { etat, themes: THEMES, dansTauri, disponibleDansCetteAppli };
