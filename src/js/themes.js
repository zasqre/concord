import { $, el, animationsReduites } from "./outils.js";

// p1 = couleur du papier, p2 = couleur d'accent, pf = couleur de l'encre (pour les petits aperçus)
export const THEMES = [
  { id: "ivoire", nom: "Ivoire", desc: "Clair, papier crème", p1: "#faf9f5", p2: "#cc785c", pf: "#141413" },
  { id: "encre",  nom: "Encre",  desc: "Sombre et chaud",     p1: "#1c1b18", p2: "#d98a6d", pf: "#f1eee4" },
];

const racine = document.documentElement;

export const themeActuel = () => racine.dataset.theme || "ivoire";

export function appliquerTheme(id) {
  if (!THEMES.some((t) => t.id === id)) id = "ivoire";
  racine.dataset.theme = id;
  document.querySelectorAll("[data-theme-id]").forEach((b) => {
    b.setAttribute("aria-checked", String(b.dataset.themeId === id));
  });
}

/**
 * Change de thème avec une onde de couleur qui part du logo.
 * (API "View Transition" ; si elle n'existe pas, on change simplement.)
 */
export async function changerTheme(id, origine) {
  if (id === themeActuel()) return;
  if (!document.startViewTransition || animationsReduites()) {
    appliquerTheme(id);
    return;
  }
  const r = (origine ?? document.body).getBoundingClientRect();
  const x = r.left + r.width / 2;
  const y = r.top + r.height / 2;
  const rayon = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));

  const transition = document.startViewTransition(() => appliquerTheme(id));
  try {
    await transition.ready;
  } catch {
    return;
  }
  racine.animate(
    { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${rayon}px at ${x}px ${y}px)`] },
    { duration: 800, easing: "cubic-bezier(0.4, 0, 0.2, 1)", pseudoElement: "::view-transition-new(root)" }
  );
  await transition.finished.catch(() => {});
}

/** Construit les boutons de choix de thème (en "cartes" ou en petits "points"). */
export function construireThemes(conteneur, variante, quandChoisi) {
  conteneur.replaceChildren(
    ...THEMES.map((t) => {
      const vars = { "--p1": t.p1, "--p2": t.p2, "--pf": t.pf };
      const bouton =
        variante === "point"
          ? el("button", { type: "button", classe: "theme-point", role: "radio", title: t.nom, "aria-label": t.nom, vars })
          : el(
              "button",
              { type: "button", classe: "theme", role: "radio", vars },
              el("span", { classe: "theme-apercu" }),
              el("span", { classe: "theme-nom" }, el("strong", { texte: t.nom }), el("span", { texte: t.desc }))
            );
      bouton.dataset.themeId = t.id;
      bouton.setAttribute("aria-checked", String(t.id === themeActuel()));
      bouton.addEventListener("click", () => quandChoisi(t.id, bouton));
      return bouton;
    })
  );
}
