import { $, el, animationsReduites } from "./outils.js";

// p1 = couleur du papier, p2 = couleur d'accent, pf = couleur de l'encre (pour les petits aperçus)
export const THEMES = [
  { id: "ivoire", nom: "Ivoire", desc: "Clair, papier crème", p1: "#faf9f5", p2: "#cc785c", pf: "#141413", sombre: false },
  { id: "encre",  nom: "Encre",  desc: "Sombre et chaud",     p1: "#1c1b18", p2: "#d98a6d", pf: "#f1eee4", sombre: true },
  { id: "minuit", nom: "Minuit", desc: "Sombre, bleu nuit", p1: "#12141c", p2: "#7aa2f7", pf: "#e8ebf5", sombre: true },
  { id: "foret", nom: "Forêt", desc: "Sombre, vert mousse", p1: "#131a16", p2: "#8fc38a", pf: "#e6efe7", sombre: true },
  { id: "crepuscule", nom: "Crépuscule", desc: "Sombre, mauve doux", p1: "#1b1624", p2: "#d9a0e6", pf: "#efe9f7", sombre: true },
  { id: "graphite", nom: "Graphite", desc: "Sombre, gris neutre", p1: "#1e1f22", p2: "#6fc2b0", pf: "#eceef1", sombre: true },
  { id: "oled", nom: "Noir profond", desc: "Noir pur, pour les écrans OLED", p1: "#000000", p2: "#e8b07a", pf: "#f2f2f2", sombre: true },
  { id: "contraste", nom: "Contraste fort", desc: "Noir et blanc, lisible de loin", p1: "#000000", p2: "#ffd60a", pf: "#ffffff", sombre: true },
  { id: "lavande", nom: "Lavande", desc: "Clair, lilas", p1: "#f8f6fc", p2: "#a58ada", pf: "#1d1830", sombre: false },
  { id: "ocean", nom: "Océan", desc: "Clair, bleu-vert", p1: "#f4f9fa", p2: "#4aa3b5", pf: "#0f1f26", sombre: false },
  { id: "rose", nom: "Rose poudré", desc: "Clair, rose tendre", p1: "#fdf7f8", p2: "#e591ab", pf: "#2a1519", sombre: false },
  { id: "ardoise", nom: "Ardoise", desc: "Clair, gris neutre", p1: "#f6f7f8", p2: "#5b8def", pf: "#16181c", sombre: false },
  { id: "repere", nom: "Repère", desc: "Clair, bleu et orange (daltonisme)", p1: "#fbfbf8", p2: "#0072b2", pf: "#111111", sombre: false },
];

const racine = document.documentElement;

// ---- Couleur d'accent choisie par la personne : on garde les contrastes lisibles ----
const lin = (c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const rgbDe = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
const luminance = ([r, g, b]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
const contraste = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};
const versHex = ([r, g, b]) => "#" + [r, g, b].map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("");
function enHsl([r, g, b]) {
  const max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2, d = max - min;
  if (!d) return [0, 0, l];
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  const h = max === r ? ((g - b) / d + (g < b ? 6 : 0)) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, s, l];
}
function deHsl(h, s, l) {
  const f = (n) => {
    const k = (n + h / 30) % 12, a = s * Math.min(l, 1 - l);
    return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return [f(0), f(8), f(4)];
}

/**
 * Applique (ou retire, avec "") une couleur d'accent personnelle par-dessus le thème.
 * Le texte coloré est éclairci ou assombri jusqu'à rester lisible sur le fond du thème.
 */
export function appliquerAccent(hex) {
  const style = racine.style;
  const noms = ["--accent", "--accent-texte", "--sur-accent", "--focus", "--selection", "--logo-b"];
  if (!/^#[0-9a-f]{6}$/i.test(hex || "")) {
    noms.forEach((n) => style.removeProperty(n));
    return;
  }
  const rgb = rgbDe(hex);
  const valeurFond = getComputedStyle(racine).getPropertyValue("--fond").trim();
  const fond = rgbDe(/^#[0-9a-f]{6}$/i.test(valeurFond) ? valeurFond : "#ffffff");
  const [h, s, l0] = enHsl(rgb);
  const sombre = luminance(fond) < 0.3;
  let l = l0, texte = rgb;
  for (let i = 0; i < 40 && contraste(texte, fond) < 4.5; i++) {
    l = sombre ? Math.min(0.95, l + 0.02) : Math.max(0.05, l - 0.02);
    texte = deHsl(h, s, l);
  }
  const noir = [0.08, 0.08, 0.075], blanc = [1, 1, 1];
  const sur = contraste(noir, rgb) >= contraste(blanc, rgb) ? noir : blanc;
  const [r, g, b] = rgb.map((v) => Math.round(v * 255));
  style.setProperty("--accent", hex.toLowerCase());
  style.setProperty("--logo-b", hex.toLowerCase());
  style.setProperty("--accent-texte", versHex(texte));
  style.setProperty("--sur-accent", versHex(sur));
  style.setProperty("--focus", `rgba(${r}, ${g}, ${b}, 0.45)`);
  style.setProperty("--selection", `rgba(${r}, ${g}, ${b}, 0.32)`);
}

export const themeActuel = () => racine.dataset.theme || "ivoire";

export function appliquerTheme(id) {
  if (!THEMES.some((t) => t.id === id)) id = "ivoire";
  racine.dataset.theme = id;
  // Une couleur d'accent personnelle est recalculée pour le nouveau fond.
  if (racine.style.getPropertyValue("--accent")) appliquerAccent(racine.style.getPropertyValue("--accent"));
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
