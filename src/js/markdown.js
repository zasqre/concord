// Un tout petit lecteur de Markdown pour la politique de confidentialité et les règles d'une communauté.
// Sûr par construction : il fabrique des éléments (jamais de HTML), et il n'y a ni lien ni image.
// Compris : # titres, paragraphes, - listes, 1. listes numérotées, tableaux | a | b |, **gras**, *italique*, `code`.

import { el } from "./outils.js";

function enLigne(texte) {
  const noeuds = [];
  const re = /\*\*(.+?)\*\*|\*(.+?)\*|`(.+?)`/g;
  let fin = 0;
  for (const m of texte.matchAll(re)) {
    if (m.index > fin) noeuds.push(texte.slice(fin, m.index));
    if (m[1] !== undefined) noeuds.push(el("strong", { texte: m[1] }));
    else if (m[2] !== undefined) noeuds.push(el("em", { texte: m[2] }));
    else noeuds.push(el("code", { texte: m[3] }));
    fin = m.index + m[0].length;
  }
  if (fin < texte.length) noeuds.push(texte.slice(fin));
  return noeuds;
}

const cellules = (ligne) => ligne.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
const estSeparateurTableau = (l) => /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(l);

/** Renvoie un <div class="texte-long"> prêt à être inséré. */
export function rendreMarkdown(source) {
  const racine = el("div", { classe: "texte-long" });
  const lignes = String(source ?? "").replace(/\r\n?/g, "\n").split("\n");
  let i = 0;
  while (i < lignes.length) {
    const l = lignes[i];
    if (l.trim() === "") { i++; continue; }

    const titre = /^(#{1,3})\s+(.*)$/.exec(l);
    if (titre) {
      racine.append(el(`h${titre[1].length + 2}`, {}, ...enLigne(titre[2])));
      i++;
      continue;
    }
    // Tableau : une ligne d'en-tête, une ligne de tirets, puis des lignes.
    if (l.includes("|") && i + 1 < lignes.length && estSeparateurTableau(lignes[i + 1])) {
      const tete = cellules(l);
      const corps = [];
      i += 2;
      while (i < lignes.length && lignes[i].includes("|") && lignes[i].trim() !== "") corps.push(cellules(lignes[i++]));
      racine.append(el("div", { classe: "tableau-defilant" }, el("table", {},
        el("thead", {}, el("tr", {}, ...tete.map((c) => el("th", {}, ...enLigne(c))))),
        el("tbody", {}, ...corps.map((r) => el("tr", {}, ...r.map((c) => el("td", {}, ...enLigne(c)))))))));
      continue;
    }
    if (/^\s*[-*]\s+/.test(l) || /^\s*\d+\.\s+/.test(l)) {
      const numerote = /^\s*\d+\.\s+/.test(l);
      const re = numerote ? /^\s*\d+\.\s+(.*)$/ : /^\s*[-*]\s+(.*)$/;
      const items = [];
      while (i < lignes.length && re.test(lignes[i])) items.push(el("li", {}, ...enLigne(re.exec(lignes[i++])[1])));
      racine.append(el(numerote ? "ol" : "ul", {}, ...items));
      continue;
    }
    // Paragraphe : les lignes qui se suivent forment un seul bloc.
    const bloc = [];
    while (i < lignes.length && lignes[i].trim() !== "" && !/^#{1,3}\s/.test(lignes[i]) && !/^\s*[-*]\s+/.test(lignes[i]) && !/^\s*\d+\.\s+/.test(lignes[i])) {
      if (lignes[i].includes("|") && i + 1 < lignes.length && estSeparateurTableau(lignes[i + 1])) break;
      bloc.push(lignes[i++].trim());
    }
    racine.append(el("p", {}, ...enLigne(bloc.join(" "))));
  }
  return racine;
}
