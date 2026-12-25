// Un petit sélecteur de couleur : quelques couleurs toutes prêtes + n'importe quelle autre (la roue du système).

import { el } from "./outils.js";
import { iconeEl } from "./icones.js";

export const COULEURS_PROPOSEES = [
  "#c0392b", "#d9822b", "#c9a227", "#4f8a55", "#2a8c8c", "#3b73b9", "#7b5ea7", "#c2548b",
  "#8a8f98", "#1f2937", "#e8b07a", "#7aa2f7",
];

const estCouleur = (v) => /^#[0-9a-f]{6}$/i.test(v ?? "");

/**
 * selecteurCouleur({ valeur, presets, vide, surChangement(couleur) })
 *  - `vide` : un libellé (« Aucune ») pour permettre de ne choisir aucune couleur ; la valeur est alors "".
 * Renvoie l'élément ; `element.valeur()` donne la couleur actuelle.
 */
export function selecteurCouleur({ valeur = "", presets = COULEURS_PROPOSEES, vide = "", surChangement = () => {}, etiquette = "Couleur" } = {}) {
  let courante = estCouleur(valeur) ? valeur.toLowerCase() : "";
  const natif = el("input", { type: "color", classe: "couleur-natif", "aria-label": `${etiquette} : autre couleur`, tabindex: "-1" });
  const racine = el("div", { classe: "couleurs", role: "group", "aria-label": etiquette });

  const choisir = (c) => {
    courante = c;
    dessiner();
    surChangement(c);
  };

  function dessiner() {
    const boutons = [];
    if (vide) {
      boutons.push(el("button", { type: "button", classe: "couleur-vide" + (courante === "" ? " choisi" : ""), "aria-pressed": String(courante === ""), title: vide, "aria-label": vide, onClick: () => choisir("") },
        iconeEl("interdit")));
    }
    for (const c of presets) {
      boutons.push(el("button", { type: "button", classe: "couleur-pastille" + (courante === c ? " choisi" : ""), vars: { "--c": c }, "aria-pressed": String(courante === c), title: c, "aria-label": `Couleur ${c}`, onClick: () => choisir(c) },
        courante === c ? iconeEl("coche") : null));
    }
    const perso = courante !== "" && !presets.includes(courante);
    natif.value = courante || "#888888";
    boutons.push(el("label", { classe: "couleur-pastille couleur-autre" + (perso ? " choisi" : ""), vars: { "--c": perso ? courante : "transparent" }, title: "Une autre couleur" },
      perso ? iconeEl("coche") : iconeEl("palette"), natif));
    racine.replaceChildren(...boutons);
  }

  natif.addEventListener("input", () => { courante = natif.value.toLowerCase(); dessinerSansPerdreLeChamp(); });
  natif.addEventListener("change", () => surChangement(courante));
  // Pendant qu'on glisse dans la roue, on ne reconstruit pas le champ (sinon la roue se ferme).
  function dessinerSansPerdreLeChamp() {
    const perso = !presets.includes(courante);
    const label = natif.parentElement;
    racine.querySelectorAll(".couleur-pastille.choisi:not(.couleur-autre), .couleur-vide.choisi").forEach((b) => b.classList.remove("choisi"));
    label.classList.toggle("choisi", perso);
    label.style.setProperty("--c", courante);
  }

  dessiner();
  racine.valeur = () => courante;
  racine.definir = (v) => { courante = estCouleur(v) ? v.toLowerCase() : ""; dessiner(); };
  return racine;
}
