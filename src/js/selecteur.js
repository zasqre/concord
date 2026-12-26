// Listes déroulantes à la charte de Concord.
//
// Le <select> natif du système (celui que Windows ou macOS dessinent eux-mêmes) ne se met pas aux couleurs
// des thèmes. Ici on le garde, caché, comme « source de vérité » (sa valeur, ses événements « change »,
// l'accessibilité), et on dessine par-dessus un bouton et une liste qui suivent le thème.
// Aucun autre fichier n'a à y penser : tout <select> qui apparaît dans la page est repris automatiquement.

import { el } from "./outils.js";
import { iconeEl } from "./icones.js";

const faits = new WeakMap(); // select → { rafraichir }
let ouverte = null; // { liste, bouton, fermer }

const proprietes = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value");

/** Y a-t-il une liste ouverte ? (modale.js s'en sert pour que Échap ferme la liste, pas la fenêtre.) */
export const listeOuverte = () => ouverte !== null;

function fermer(rendreFocus = true) {
  if (!ouverte) return;
  const { liste, bouton } = ouverte;
  ouverte = null;
  liste.remove();
  bouton.setAttribute("aria-expanded", "false");
  if (rendreFocus && bouton.isConnected) bouton.focus({ preventScroll: true });
}

function libelleDe(select) {
  const o = select.selectedOptions[0] ?? select.options[0];
  return o?.textContent ?? "";
}

function etiquetteDe(select) {
  const direct = select.getAttribute("aria-label");
  if (direct) return direct;
  if (select.id) {
    const l = document.querySelector(`label[for="${CSS.escape(select.id)}"]`);
    if (l) return l.textContent.trim();
  }
  return "";
}

export function ameliorer(select) {
  if (faits.has(select) || select.multiple || select.size > 1 || select.dataset.natif === "oui") return;

  const bouton = el("button", {
    type: "button", classe: "sel-bouton champ", "aria-haspopup": "listbox", "aria-expanded": "false",
  });
  const texte = el("span", { classe: "sel-texte" });
  bouton.append(texte, iconeEl("chevron"));
  const enveloppe = el("div", { classe: "sel" });
  select.replaceWith(enveloppe);
  enveloppe.append(select, bouton);
  select.classList.add("sel-source");
  select.tabIndex = -1;
  select.setAttribute("aria-hidden", "true");

  const rafraichir = () => {
    texte.textContent = libelleDe(select);
    texte.classList.toggle("sel-vide", !select.value);
    bouton.disabled = select.disabled;
    const etiquette = etiquetteDe(select);
    if (etiquette) bouton.setAttribute("aria-label", `${etiquette} : ${libelleDe(select)}`);
    if (select.id) bouton.dataset.pour = select.id;
  };

  // `select.value = …` (écrit par le code, sans événement) doit aussi rafraîchir le bouton.
  Object.defineProperty(select, "value", {
    configurable: true,
    get() { return proprietes.get.call(this); },
    set(v) { proprietes.set.call(this, v); rafraichir(); },
  });

  const observateur = new MutationObserver(rafraichir);
  observateur.observe(select, { childList: true, subtree: true, attributes: true, characterData: true });
  select.addEventListener("change", rafraichir);

  function ouvrir() {
    if (ouverte?.bouton === bouton) { fermer(); return; }
    fermer(false);
    const options = [...select.options];
    if (options.length === 0) return;
    const id = `sel-${Math.random().toString(36).slice(2, 8)}`;
    const liste = el("ul", { classe: "sel-liste panneau", role: "listbox", id, tabindex: "-1" });
    let actif = Math.max(0, select.selectedIndex);
    const lignes = options.map((o, i) => {
      const li = el("li", {
        role: "option", id: `${id}-${i}`, classe: "sel-option" + (o.disabled ? " desactivee" : ""),
        "aria-selected": String(i === select.selectedIndex), "aria-disabled": o.disabled ? "true" : null,
      }, el("span", { texte: o.textContent }), i === select.selectedIndex ? iconeEl("coche") : null);
      li.addEventListener("mousemove", () => { if (!o.disabled) marquer(i, false); });
      li.addEventListener("mousedown", (e) => e.preventDefault()); // garde le focus sur le bouton
      li.addEventListener("click", () => { if (!o.disabled) choisir(i); });
      return li;
    });
    liste.append(...lignes);
    document.body.append(liste);

    // Position : sous le bouton, ou au-dessus s'il n'y a pas la place.
    const r = bouton.getBoundingClientRect();
    liste.style.minWidth = `${r.width}px`;
    liste.style.maxWidth = `${Math.max(r.width, 360)}px`;
    const haut = Math.min(liste.scrollHeight, 288);
    const place = innerHeight - r.bottom - 12;
    const dessus = place < haut && r.top > place;
    liste.style.maxHeight = `${Math.max(120, Math.min(288, dessus ? r.top - 12 : place))}px`;
    liste.style.left = `${Math.min(Math.max(8, r.left), innerWidth - liste.offsetWidth - 8)}px`;
    liste.style.top = dessus ? `${Math.max(8, r.top - liste.offsetHeight - 6)}px` : `${r.bottom + 6}px`;
    liste.classList.toggle("au-dessus", dessus);

    bouton.setAttribute("aria-expanded", "true");
    bouton.setAttribute("aria-controls", id);
    ouverte = { liste, bouton };

    function marquer(i, defiler = true) {
      actif = i;
      lignes.forEach((li, k) => li.classList.toggle("actif", k === i));
      bouton.setAttribute("aria-activedescendant", lignes[i].id);
      if (defiler) lignes[i].scrollIntoView({ block: "nearest" });
    }
    function choisir(i) {
      if (select.selectedIndex !== i) {
        select.selectedIndex = i;
        rafraichir();
        select.dispatchEvent(new Event("input", { bubbles: true }));
        select.dispatchEvent(new Event("change", { bubbles: true }));
      }
      fermer();
    }
    ouverte.marquer = marquer;
    ouverte.choisir = choisir;
    ouverte.nb = options.length;
    ouverte.desactivee = (i) => options[i].disabled;
    ouverte.actif = () => actif;
    marquer(actif);
  }

  bouton.addEventListener("click", ouvrir);
  bouton.addEventListener("keydown", (e) => {
    const o = ouverte?.bouton === bouton ? ouverte : null;
    const suivante = (depart, pas) => {
      const n = (o?.nb ?? select.options.length);
      for (let k = 1; k <= n; k++) {
        const i = (depart + pas * k + n * 4) % n;
        if (!(o ? o.desactivee(i) : select.options[i].disabled)) return i;
      }
      return depart;
    };
    if (["ArrowDown", "ArrowUp"].includes(e.key)) {
      e.preventDefault();
      if (!o) { ouvrir(); return; }
      o.marquer(suivante(o.actif(), e.key === "ArrowDown" ? 1 : -1));
    } else if (o && (e.key === "Home" || e.key === "End")) {
      e.preventDefault();
      o.marquer(e.key === "Home" ? suivante(-1, 1) : suivante(o.nb, -1));
    } else if ((e.key === "Enter" || e.key === " ") && o) {
      e.preventDefault();
      o.choisir(o.actif());
    } else if ((e.key === "Enter" || e.key === " ") && !o) {
      e.preventDefault();
      ouvrir();
    } else if (e.key === "Tab" && o) fermer(false);
  });

  faits.set(select, { rafraichir });
  rafraichir();
}

/** Reprend tous les <select> de la page, ceux qui y sont déjà et ceux qui apparaîtront. */
export function initSelecteurs() {
  const balayer = (racine) => {
    if (racine.nodeType !== 1) return;
    if (racine.matches?.("select")) ameliorer(racine);
    racine.querySelectorAll?.("select").forEach(ameliorer);
  };
  balayer(document.body);
  new MutationObserver((lots) => { for (const l of lots) l.addedNodes.forEach(balayer); }).observe(document.body, { childList: true, subtree: true });

  // Clic ailleurs, défilement, redimensionnement : la liste se ferme. Échap aussi (avant la fenêtre qui la contient).
  document.addEventListener("mousedown", (e) => { if (ouverte && !ouverte.liste.contains(e.target) && !ouverte.bouton.contains(e.target)) fermer(false); }, true);
  window.addEventListener("resize", () => fermer(false));
  document.addEventListener("scroll", (e) => { if (ouverte && !ouverte.liste.contains(e.target)) fermer(false); }, true);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && ouverte) { e.stopPropagation(); e.preventDefault(); fermer(); }
  }, true);
}
