// Petites icônes dessinées au trait (style "Feather"), prêtes à l'emploi.
const ICONES = {
  plus: '<path d="M12 5v14M5 12h14"/>',
  croix: '<path d="M18 6 6 18M6 6l12 12"/>',
  envoyer: '<path d="M22 2 11 13"/><path d="M22 2 15 22l-4-9-9-4z"/>',
  reglages: '<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>',
  power: '<path d="M18.36 6.64a9 9 0 1 1-12.73 0M12 2v10"/>',
  corbeille: '<path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6M10 11v6M14 11v6"/>',
  fleche: '<path d="M5 12h14M12 5l7 7-7 7"/>',
  telecharger: '<path d="M12 3v12M7 10l5 5 5-5M4 21h16"/>',
  actualiser: '<path d="M23 4v6h-6M1 20v-6h6"/><path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15"/>',
};

export function iconeHTML(nom) {
  return `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONES[nom] ?? ""}</svg>`;
}

// Remplit tous les <span data-icone="nom"> de la page (ou d'une partie).
export function injecterIcones(racine = document) {
  racine.querySelectorAll("[data-icone]").forEach((n) => {
    n.innerHTML = iconeHTML(n.dataset.icone);
  });
}
