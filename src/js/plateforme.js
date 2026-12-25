// Sur quel appareil tourne Concord ? (iPhone/iPad, Mac, autre)
// Attention : le texte d'identification d'un iPhone contient « like Mac OS X » : il ne suffit pas de chercher « Mac ».

const ua = navigator.userAgent;

/** iPhone, iPad ou iPod (un iPad récent se présente comme un Mac, mais avec un écran tactile). */
export const estIos = /iPhone|iPad|iPod/.test(ua) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);

/** Un vrai Mac (pas un iPhone). */
export const estMac = !estIos && /Mac/i.test(ua);

/** Écran tactile sans souris : pas de survol possible. */
export const estTactile = () => window.matchMedia("(hover: none) and (pointer: coarse)").matches;
