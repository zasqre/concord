// Fenêtres générales : une coquille réutilisable (titre, croix, Échap, clic à côté pour fermer),
// plus deux raccourcis : confirmer() et demander().

import { $, el, attendre, duree } from "./outils.js";
import { iconeEl } from "./icones.js";
import { listeOuverte } from "./selecteur.js";

const pile = []; // les fenêtres ouvertes, la plus « devant » en dernier

export const modaleOuverte = () => pile.length > 0;

/**
 * ouvrirModale({ titre, large, classe, contenu }) → { corps, fermer, racine }
 *  - contenu(corps, api) remplit la fenêtre ; api.fermer() la ferme.
 *  - fermer() renvoie une promesse qui se termine quand l'animation de sortie est finie.
 */
export function ouvrirModale({ titre, large = false, classe = "", contenu, surFermeture, verrouillee = false } = {}) {
  const precedentFocus = document.activeElement;
  const corps = el("div", { classe: "modale-corps" });
  const fermerBouton = el("button", { type: "button", classe: "bouton-rond", "aria-label": "Fermer", title: "Fermer" }, iconeEl("croix"));
  const titreId = `titre-modale-${pile.length}-${Date.now() % 100000}`;
  const fenetre = el("section", {
    classe: `modale panneau generique ${large ? "large" : ""} ${classe}`.trim(), role: "dialog", "aria-modal": "true", "aria-labelledby": titreId,
  },
    el("header", { classe: "modale-tete" }, el("h2", { id: titreId, texte: titre ?? "" }), fermerBouton),
    corps
  );
  const racine = el("div", { classe: "voile entree voile-modale" }, fenetre);
  $("#modales").append(racine);

  // Une fenêtre « verrouillée » ne se ferme que par une réponse : ni croix, ni Échap, ni clic à côté.
  let fermee = false, verrou = verrouillee;
  if (verrou) fermerBouton.hidden = true;
  const api = {
    corps, racine, fenetre,
    get verrouillee() { return verrou; },
    deverrouiller() { verrou = false; fermerBouton.hidden = false; },
    titre: (t) => ($(`#${titreId}`).textContent = t),
    async fermer({ force = false } = {}) {
      if (fermee || (verrou && !force)) return;
      fermee = true;
      const i = pile.indexOf(api);
      if (i >= 0) pile.splice(i, 1);
      racine.classList.remove("entree");
      racine.classList.add("sortie");
      await attendre(duree(170));
      racine.remove();
      if (precedentFocus?.isConnected) precedentFocus.focus({ preventScroll: true });
      surFermeture?.();
    },
  };
  pile.push(api);
  fermerBouton.addEventListener("click", () => api.fermer());
  racine.addEventListener("mousedown", (e) => { if (e.target === racine) api.fermer(); });
  racine.dataset.verrouillee = verrou ? "oui" : "non";
  contenu?.(corps, api);
  const premier = fenetre.querySelector("input:not([type=hidden]), select, textarea, button.bouton:not(.secondaire)");
  setTimeout(() => {
    // Une liste déroulante : on met le focus sur son bouton, pas sur le <select> caché derrière.
    const cible = premier?.matches?.("select") ? premier.parentElement?.querySelector(".sel-bouton") ?? premier : premier;
    (cible ?? fermerBouton).focus({ preventScroll: true });
  }, 30);
  return api;
}

export function fermerToutesModales() {
  [...pile].forEach((m) => m.fermer({ force: true }));
}

// Échap ferme la fenêtre du dessus (avant tout le reste).
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || pile.length === 0 || listeOuverte()) return; // une liste déroulante ouverte passe avant
  e.stopPropagation();
  e.preventDefault();
  pile[pile.length - 1].fermer();
}, true);

// Tab reste dans la fenêtre du dessus.
document.addEventListener("keydown", (e) => {
  if (e.key !== "Tab" || pile.length === 0) return;
  const f = pile[pile.length - 1].fenetre;
  const liste = [...f.querySelectorAll("button:not(:disabled), input:not(:disabled), select:not(:disabled):not(.sel-source), textarea:not(:disabled), [tabindex]:not([tabindex='-1'])")]
    .filter((n) => n.offsetParent !== null);
  if (liste.length === 0) return;
  const premier = liste[0], dernier = liste[liste.length - 1];
  if (!f.contains(document.activeElement)) { premier.focus(); e.preventDefault(); }
  else if (e.shiftKey && document.activeElement === premier) { dernier.focus(); e.preventDefault(); }
  else if (!e.shiftKey && document.activeElement === dernier) { premier.focus(); e.preventDefault(); }
});

/** Oui / non. Renvoie true si la personne confirme. */
export function confirmer({ titre, texte, ok = "Confirmer", danger = false, annuler = "Annuler" }) {
  return new Promise((resolve) => {
    let reponse = false;
    ouvrirModale({
      titre, classe: "petite",
      surFermeture: () => resolve(reponse),
      contenu(corps, api) {
        const bOk = el("button", { type: "button", classe: `bouton ${danger ? "danger-plein" : ""}`.trim(), texte: ok });
        bOk.addEventListener("click", () => { reponse = true; api.fermer(); });
        const bNon = el("button", { type: "button", classe: "bouton secondaire", texte: annuler, onClick: () => api.fermer() });
        corps.append(el("p", { classe: "modale-texte", texte }), el("div", { classe: "modale-actions" }, bNon, bOk));
        setTimeout(() => (danger ? bNon : bOk).focus(), 40);
      },
    });
  });
}

/** Une question avec un champ de texte. Renvoie le texte, ou null si on annule. */
export function demander({ titre, texte, etiquette, valeur = "", ok = "Valider", maxlength = 100, placeholder = "", motDePasse = false, confirmation = null, autoriserVide = false }) {
  return new Promise((resolve) => {
    let reponse = null;
    ouvrirModale({
      titre, classe: "petite",
      surFermeture: () => resolve(reponse),
      contenu(corps, api) {
        const champ = el("input", { classe: "champ", type: motDePasse ? "password" : "text", maxlength, placeholder, value: valeur, "aria-label": etiquette ?? titre, spellcheck: "false" });
        const erreur = el("p", { classe: "erreur", hidden: true, role: "alert" });
        const form = el("form", { autocomplete: "off", classe: "modale-form" },
          texte ? el("p", { classe: "modale-texte", texte }) : null,
          etiquette ? el("label", { classe: "champ-etiquette", texte: etiquette }) : null,
          champ, erreur,
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => api.fermer() }),
            el("button", { type: "submit", classe: "bouton", texte: ok }))
        );
        form.addEventListener("submit", (e) => {
          e.preventDefault();
          const v = champ.value;
          if (confirmation && v !== confirmation) {
            erreur.textContent = "Ce n'est pas exactement le bon texte.";
            erreur.hidden = false;
            return;
          }
          if (v.trim() === "" && !motDePasse && !autoriserVide) return;
          reponse = v;
          api.fermer();
        });
        corps.append(form);
        setTimeout(() => champ.focus(), 40);
      },
    });
  });
}
