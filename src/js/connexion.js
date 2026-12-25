// L'écran de connexion : adresse du serveur, pseudo, mot de passe (et code d'invitation pour créer un compte).
// Le mot de passe part directement au cœur Rust ; il n'est gardé nulle part côté page.

import { $, duree } from "./outils.js";
import { cmd, phrase, reseauDisponible } from "./reseau.js";
import { iconeHTML } from "./icones.js";
import { lirePolitique, montrerCodeSecours, ouvrirRecuperation } from "./rgpd.js";

let mode = "connexion"; // ou « inscription »
let info = null; // ce que le serveur dit de lui (nom, inscription ouverte ou non…)
let essai = 0; // pour ignorer les vieilles réponses quand on tape vite
let minuteur = 0;
let enCours = false;
let rappel = { quandConnecte: async () => {}, dernierServeur: "", dernierPseudo: "" };

const secouer = (n) =>
  n.animate(
    [{ transform: "translateX(0)" }, { transform: "translateX(-8px)" }, { transform: "translateX(8px)" }, { transform: "translateX(-5px)" }, { transform: "translateX(0)" }],
    { duration: duree(350) }
  );

function erreur(texte, champ = null) {
  const e = $("#erreur-connexion");
  e.textContent = texte;
  e.hidden = !texte;
  if (texte && champ) {
    secouer($(champ));
    $(champ).focus();
  }
}

function afficherMode() {
  const inscription = mode === "inscription";
  $("#mode-connexion").setAttribute("aria-selected", String(!inscription));
  $("#mode-inscription").setAttribute("aria-selected", String(inscription));
  $("#connexion-titre").textContent = inscription ? "Crée ton compte" : "Content de te revoir";
  $("#connexion-sous-titre").textContent = inscription
    ? "Choisis un pseudo : il s'affichera à côté de tes messages."
    : "Connecte-toi à ton serveur Concord.";
  $("#texte-entrer").textContent = inscription ? "Créer mon compte" : "Se connecter";
  $("#mdp").autocomplete = inscription ? "new-password" : "current-password";
  $("#aide-mdp").hidden = !inscription;
  $("#champ-inscription").hidden = !(inscription && info);
  $("#mdp-oublie").hidden = inscription || !reseauDisponible;
  if (info?.age_minimum) $("#age-minimum").textContent = String(info.age_minimum);
  const besoinCode = inscription && info && (info.premier_demarrage || !info.inscription_ouverte);
  $("#champ-code").hidden = !besoinCode;
  if (besoinCode) {
    $("#etiquette-code").textContent = info.premier_demarrage ? "Code de démarrage du serveur" : "Code d'invitation";
    $("#aide-code").textContent = info.premier_demarrage
      ? "Ce serveur vient d'être installé : le premier compte en devient le propriétaire. Le code est affiché dans la fenêtre du serveur."
      : "Ce serveur est sur invitation. Demande un code à la personne qui l'héberge.";
  }
  erreur("");
}

function afficherInfo(texte, ton = "") {
  const p = $("#info-serveur");
  p.textContent = texte;
  p.dataset.ton = ton;
  p.hidden = !texte;
}

async function verifierServeur() {
  const adresse = $("#adresse").value.trim();
  const moi = ++essai;
  info = null;
  if (!adresse) {
    afficherInfo("");
    afficherMode();
    return;
  }
  afficherInfo("Recherche du serveur…", "attente");
  try {
    const i = await cmd("info_serveur", { adresse });
    if (moi !== essai) return;
    info = i;
    if (i.version_protocole !== 1) {
      afficherInfo("Ce serveur parle une autre version de Concord. Mets l'application à jour.", "erreur");
    } else {
      const acces = i.premier_demarrage ? "prêt à être configuré" : i.inscription_ouverte ? "inscription ouverte" : "inscription sur invitation";
      afficherInfo(`Serveur « ${i.nom} » · ${acces}`, "ok");
    }
  } catch (e) {
    if (moi !== essai) return;
    afficherInfo(phrase(e), "erreur");
  }
  afficherMode();
}

async function valider(e) {
  e.preventDefault();
  if (enCours) return;
  const adresse = $("#adresse").value.trim();
  const pseudo = $("#pseudo").value.trim();
  const mdp = $("#mdp").value;
  const inscription = mode === "inscription";
  if (!adresse) return erreur("Entre l'adresse de ton serveur.", "#adresse");
  if (pseudo.length < 3) return erreur("Le pseudo doit faire au moins 3 caractères.", "#pseudo");
  if (!mdp) return erreur("Entre ton mot de passe.", "#mdp");
  if (inscription && [...mdp].length < 10) return erreur("Le mot de passe doit faire au moins 10 caractères.", "#mdp");
  const code = $("#code-invitation").value.trim();
  if (inscription && !$("#champ-code").hidden && !code) return erreur("Entre le code demandé.", "#code-invitation");
  if (inscription && !info) return erreur("Le serveur ne répond pas : impossible de créer un compte pour l'instant.", "#adresse");
  if (inscription && !$("#case-age").checked) return erreur(`Confirme que tu as au moins ${info.age_minimum ?? 15} ans.`, "#case-age");
  if (inscription && !$("#case-politique").checked) return erreur("Lis la politique de confidentialité et coche la case pour l'accepter.", "#case-politique");

  erreur("");
  enCours = true;
  $("#bouton-entrer").disabled = true;
  try {
    const r = await cmd(inscription ? "inscrire" : "connecter", {
      adresse, pseudo, mot_de_passe: mdp,
      ...(inscription && code ? { code_invitation: code } : {}),
      ...(inscription ? { politique_acceptee: info.politique_version ?? 1, age_confirme: true } : {}),
    });
    $("#mdp").value = "";
    $("#code-invitation").value = "";
    // Le compte existe déjà : on montre le code de secours AVANT de passer à la suite (il ne sera plus jamais montré).
    if (r.code_secours) await montrerCodeSecours(r.code_secours, { titre: "Ton compte est créé" });
    delete r.code_secours;
    await rappel.quandConnecte(r, { adresse, pseudo });
  } catch (err) {
    const t = phrase(err);
    erreur(t, err.statut === 401 ? "#mdp" : err.statut === 409 ? "#pseudo" : err.statut === 403 && !$("#champ-code").hidden ? "#code-invitation" : null);
    if (err.statut === 401 && !inscription) $("#mdp").select?.();
  } finally {
    enCours = false;
    $("#bouton-entrer").disabled = false;
  }
}

export function montrerEcranConnexion({ message = "", serveur = rappel.dernierServeur, pseudo = rappel.dernierPseudo } = {}) {
  $("#pseudo").value = pseudo;
  $("#mdp").value = "";
  $("#code-invitation").value = "";
  if (!$("#adresse").value) $("#adresse").value = serveur;
  mode = "connexion";
  $("#case-age").checked = $("#case-politique").checked = false;
  afficherMode();
  erreur(message);
  if (!reseauDisponible) afficherInfo("Cette page doit être ouverte dans l'application Concord.", "erreur");
  else if ($("#adresse").value) verifierServeur();
  setTimeout(() => ($("#adresse").value ? ($("#pseudo").value ? $("#mdp") : $("#pseudo")) : $("#adresse")).focus(), 420);
}

export function initConnexion(options) {
  rappel = { ...rappel, ...options };
  $("#voir-mdp .ico").innerHTML = iconeHTML("oeil");
  $("#form-connexion").addEventListener("submit", valider);
  $("#mode-connexion").addEventListener("click", () => { mode = "connexion"; afficherMode(); });
  $("#mode-inscription").addEventListener("click", () => { mode = "inscription"; afficherMode(); $("#mdp").focus(); });
  $("#adresse").addEventListener("input", () => { clearTimeout(minuteur); minuteur = setTimeout(verifierServeur, 600); erreur(""); });
  $("#adresse").addEventListener("blur", () => { clearTimeout(minuteur); if (essai === 0 || $("#adresse").value.trim() !== (info?.__adresse ?? "")) verifierServeur(); });
  for (const id of ["#pseudo", "#mdp", "#code-invitation"]) $(id).addEventListener("input", () => erreur(""));
  $("#lire-politique").addEventListener("click", () => lirePolitique($("#adresse").value.trim()));
  $("#mdp-oublie").addEventListener("click", () => ouvrirRecuperation({
    adresse: $("#adresse").value.trim(), pseudo: $("#pseudo").value.trim(),
    quandRecupere: async (r, { adresse, pseudo }) => {
      if (r.code_secours) await montrerCodeSecours(r.code_secours, { titre: "Ton compte est récupéré", intro: "Ton ancien code ne sert plus. Voici le nouveau : note-le, il ne sera plus montré." });
      delete r.code_secours;
      await rappel.quandConnecte(r, { adresse, pseudo });
    },
  }));
  $("#voir-mdp").addEventListener("click", () => {
    const voir = $("#mdp").type === "password";
    $("#mdp").type = voir ? "text" : "password";
    $("#voir-mdp").setAttribute("aria-pressed", String(voir));
    $("#voir-mdp .ico").innerHTML = iconeHTML(voir ? "oeil_barre" : "oeil");
    $("#voir-mdp").setAttribute("aria-label", voir ? "Masquer le mot de passe" : "Afficher le mot de passe");
  });
}
