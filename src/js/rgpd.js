// Tout ce qui touche à tes données personnelles : politique de confidentialité, code de secours,
// mot de passe oublié, téléchargement de tes données, et règles des communautés à accepter.

import { $, el, toast } from "./outils.js";
import { cmd, api, phrase } from "./reseau.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { ouvrirModale, demander } from "./modale.js";
import { rendreMarkdown } from "./markdown.js";

const { etat } = D;

/* =========================================================
   Politique de confidentialité
   ========================================================= */
/** Affiche la politique du serveur (lisible avant même d'avoir un compte). */
export function lirePolitique(adresse) {
  return new Promise((fini) => {
    ouvrirModale({
      titre: "Politique de confidentialité", large: true, classe: "texte-modale", surFermeture: fini,
      contenu(corps) {
        corps.append(el("p", { classe: "doux", texte: "Chargement…" }));
        cmd("politique", { adresse }).then((p) => {
          corps.replaceChildren(
            el("p", { classe: "doux petit-texte", texte: `Version ${p.version} · Responsable : ${p.responsable || "non renseigné"} · Contact : ${p.contact || "non renseigné"}` }),
            rendreMarkdown(p.texte));
        }).catch((e) => corps.replaceChildren(el("p", { classe: "erreur", texte: phrase(e) })));
      },
    });
  });
}

/** Après la connexion : si la politique a changé depuis ce que tu as accepté, il faut la relire. */
export async function verifierPolitique({ deconnecter }) {
  if (!etat.moi || !etat.adresse) return;
  let p;
  try { p = await cmd("politique", { adresse: etat.adresse }); } catch { return; }
  if (etat.moi.politique_acceptee === p.version) return;
  await new Promise((fini) => {
    ouvrirModale({
      titre: etat.moi.politique_acceptee ? "La politique de confidentialité a changé" : "Politique de confidentialité",
      large: true, classe: "texte-modale", verrouillee: true, surFermeture: fini,
      contenu(corps, m) {
        const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
        const accepter = el("button", { type: "button", classe: "bouton", id: "politique-accepter", texte: "J'accepte" });
        const refuser = el("button", { type: "button", classe: "bouton secondaire", id: "politique-refuser", texte: "Je refuse : me déconnecter" });
        accepter.addEventListener("click", async () => {
          accepter.disabled = true;
          try {
            await api("POST", "/moi/politique", { version: p.version });
            etat.moi.politique_acceptee = p.version;
            m.deverrouiller();
            m.fermer();
          } catch (e) { erreur.textContent = phrase(e); erreur.hidden = false; accepter.disabled = false; }
        });
        refuser.addEventListener("click", () => { m.deverrouiller(); m.fermer(); deconnecter(); });
        corps.append(
          el("p", { classe: "modale-texte", texte: "Pour continuer à utiliser ce serveur, lis cette politique et accepte-la. Si tu refuses, tu seras déconnecté ; tu peux alors télécharger tes données ou supprimer ton compte en te reconnectant." }),
          el("div", { classe: "texte-defilant" }, rendreMarkdown(p.texte)),
          erreur,
          el("div", { classe: "modale-actions" }, refuser, accepter));
      },
    });
  });
}

/* =========================================================
   Code de secours
   ========================================================= */
/** Montre le code UNE fois. La fenêtre ne se ferme que quand la personne confirme l'avoir noté. */
export function montrerCodeSecours(code, { titre = "Ton code de secours", intro = "" } = {}) {
  return new Promise((fini) => {
    ouvrirModale({
      titre, classe: "code-secours-modale", verrouillee: true, surFermeture: fini,
      contenu(corps, m) {
        const case_ = el("input", { type: "checkbox", id: "secours-note" });
        const continuer = el("button", { type: "button", classe: "bouton", id: "secours-continuer", texte: "Continuer", disabled: true });
        const copier = el("button", { type: "button", classe: "bouton secondaire petit", id: "secours-copier", texte: "Copier" });
        copier.addEventListener("click", async () => {
          try { await navigator.clipboard.writeText(code); copier.textContent = "Copié ✓"; }
          catch { copier.textContent = "Sélectionne le code pour le copier"; }
        });
        case_.addEventListener("change", () => (continuer.disabled = !case_.checked));
        continuer.addEventListener("click", () => { m.deverrouiller(); m.fermer(); });
        corps.append(
          el("p", { classe: "modale-texte", texte: intro || "Si tu oublies ton mot de passe, ce code est le seul moyen de récupérer ton compte. Personne d'autre que toi ne peut le revoir : ni le serveur, ni les modérateurs." }),
          el("code", { classe: "code-secours", id: "code-secours", texte: code }),
          el("div", { classe: "ligne" }, copier),
          el("p", { classe: "doux note", texte: "Note-le sur papier ou dans ton gestionnaire de mots de passe. Il ne sert qu'une fois : après chaque récupération, tu en reçois un nouveau." }),
          el("label", { classe: "case" }, case_, el("span", { classe: "case-boite", "aria-hidden": "true" }), el("span", { texte: "Je l'ai noté en lieu sûr." })),
          el("div", { classe: "modale-actions" }, continuer));
      },
    });
  });
}

/** « Mot de passe oublié ? » : le code de secours donne un nouveau mot de passe. */
export function ouvrirRecuperation({ adresse, pseudo, quandRecupere }) {
  ouvrirModale({
    titre: "Récupérer mon compte", classe: "petite",
    contenu(corps, m) {
      const champ = (id, etiquette, props = {}) => [
        el("label", { classe: "champ-etiquette", for: id, texte: etiquette }),
        el("input", { id, classe: "champ", spellcheck: "false", autocapitalize: "off", autocorrect: "off", ...props }),
      ];
      const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
      const bouton = el("button", { type: "submit", classe: "bouton", id: "recup-valider", texte: "Récupérer mon compte" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("p", { classe: "modale-texte", texte: "Entre le code de secours que tu as noté à la création de ton compte, puis choisis un nouveau mot de passe." }),
        ...champ("recup-adresse", "Adresse du serveur", { type: "text", value: adresse, maxlength: "200" }),
        ...champ("recup-pseudo", "Pseudo", { type: "text", value: pseudo, maxlength: "24" }),
        ...champ("recup-code", "Code de secours", { type: "text", placeholder: "XXXX-XXXX-XXXX-XXXX-XXXX", maxlength: "40" }),
        ...champ("recup-mdp", "Nouveau mot de passe (10 caractères minimum)", { type: "password", maxlength: "128", autocomplete: "new-password" }),
        erreur,
        el("div", { classe: "modale-actions" },
          el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), bouton));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        const v = (id) => $(`#${id}`, form).value;
        erreur.hidden = true;
        if ([...v("recup-mdp")].length < 10) { erreur.textContent = "Le nouveau mot de passe doit faire au moins 10 caractères."; erreur.hidden = false; return; }
        bouton.disabled = true;
        try {
          const r = await cmd("recuperer", {
            adresse: v("recup-adresse").trim(), pseudo: v("recup-pseudo").trim(), code_secours: v("recup-code").trim(), nouveau_mot_de_passe: v("recup-mdp"),
          });
          $("#recup-mdp", form).value = "";
          await m.fermer();
          await quandRecupere(r, { adresse: v("recup-adresse").trim(), pseudo: v("recup-pseudo").trim() });
        } catch (err) {
          erreur.textContent = phrase(err);
          erreur.hidden = false;
          bouton.disabled = false;
        }
      });
      corps.append(form);
    },
  });
}

async function nouveauCode() {
  const mdp = await demander({
    titre: "Nouveau code de secours", texte: "Entre ton mot de passe. L'ancien code ne fonctionnera plus dès que le nouveau sera créé.",
    etiquette: "Mot de passe", motDePasse: true, ok: "Créer le code", maxlength: 200,
  });
  if (mdp === null) return;
  const r = await A.essayer(() => api("POST", "/moi/code-secours", { mot_de_passe: mdp }));
  if (!r?.code) return;
  etat.moi.a_code_secours = true;
  remplirPageDonnees();
  await montrerCodeSecours(r.code, { titre: "Ton nouveau code de secours" });
}

/* =========================================================
   Page « Mes données » des réglages
   ========================================================= */
export function remplirPageDonnees() {
  $("#donnees-politique-etat").textContent = etat.moi?.politique_acceptee
    ? `Tu as accepté la version ${etat.moi.politique_acceptee}.` : "";
  $("#secours-etat").textContent = etat.moi?.a_code_secours
    ? "Tu as un code de secours (il n'est montré qu'une seule fois, à sa création)."
    : "Tu n'as pas de code de secours : si tu oublies ton mot de passe, ton compte sera perdu. Crées-en un.";
  $("#bouton-secours").textContent = etat.moi?.a_code_secours ? "Créer un nouveau code de secours" : "Créer mon code de secours";
}

async function telecharger() {
  const bouton = $("#bouton-export");
  const etatTexte = $("#export-etat");
  bouton.disabled = true;
  etatTexte.textContent = "Préparation… (cela peut prendre un moment s'il y a beaucoup de fichiers)";
  try {
    const r = await cmd("exporter_donnees");
    const morceaux = [`${r.nb_messages} message${r.nb_messages > 1 ? "s" : ""}`, `${r.nb_messages_prives} message${r.nb_messages_prives > 1 ? "s" : ""} privé${r.nb_messages_prives > 1 ? "s" : ""}`, `${r.nb_fichiers} fichier${r.nb_fichiers > 1 ? "s" : ""}`];
    etatTexte.textContent = `Terminé : ${morceaux.join(", ")}. Dossier créé dans Téléchargements : ${r.dossier.split(/[\\/]/).pop()}`;
    if (r.fichiers_manquants) etatTexte.textContent += ` (${r.fichiers_manquants} fichier${r.fichiers_manquants > 1 ? "s" : ""} non récupéré${r.fichiers_manquants > 1 ? "s" : ""})`;
  } catch (e) {
    etatTexte.textContent = phrase(e);
  } finally {
    bouton.disabled = false;
  }
}

/* =========================================================
   Règles d'une communauté
   ========================================================= */
const dejaProposees = new Set(); // « id:version » déjà montrées pendant cette session

export function ouvrirRegles(c) {
  if (!c?.regles) return;
  ouvrirModale({
    titre: `Règles de ${c.nom}`, classe: "texte-modale",
    contenu(corps, m) {
      const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
      const actions = el("div", { classe: "modale-actions" });
      if (c.regles_acceptees) {
        actions.append(el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() }));
      } else {
        const ok = el("button", { type: "button", classe: "bouton", id: "regles-accepter", texte: "J'accepte les règles" });
        ok.addEventListener("click", async () => {
          ok.disabled = true;
          try {
            const maj = await api("POST", `/communautes/${c.id}/regles/acceptation`, {});
            Object.assign(c, maj);
            c.regles_acceptees = true;
            D.notifier("communautes");
            m.fermer();
          } catch (e) { erreur.textContent = phrase(e); erreur.hidden = false; ok.disabled = false; }
        });
        actions.append(el("button", { type: "button", classe: "bouton secondaire", texte: "Plus tard", onClick: () => m.fermer() }), ok);
      }
      corps.append(
        c.regles_acceptees ? null : el("p", { classe: "modale-texte", texte: "Tu dois accepter ces règles pour écrire dans cette communauté. Tu peux continuer à lire sans les accepter." }),
        el("div", { classe: "texte-defilant" }, rendreMarkdown(c.regles)), erreur, actions);
    },
  });
}

function proposerRegles() {
  const c = D.communauteActuelle();
  if (!c?.regles || c.regles_acceptees) return;
  const cle = `${c.id}:${c.regles_version}`;
  if (dejaProposees.has(cle) || $("#modales").children.length > 0 || $("#ecran-chat").hidden) return;
  dejaProposees.add(cle);
  ouvrirRegles(c);
}

/* =========================================================
   Branchement
   ========================================================= */
export function initRgpd() {
  $("#bouton-politique").addEventListener("click", () => lirePolitique(etat.adresse));
  $("#bouton-export").addEventListener("click", telecharger);
  $("#bouton-secours").addEventListener("click", nouveauCode);
  $("#bandeau-regles-bouton").addEventListener("click", () => ouvrirRegles(D.communauteActuelle()));
  D.abonner("communautes", () => setTimeout(proposerRegles, 250));
}
