// Mise en page « téléphone » (écran étroit) : on ne voit qu'un panneau à la fois,
// la liste (communautés, salons, profil) ou la conversation, avec un bouton « Retour » en haut à gauche.
// Tout le dessin est dans css/telephone.css ; ici on ne gère que ce qui est affiché, le clavier et les gestes.

import { $ } from "./outils.js";
import { estIos, estTactile } from "./plateforme.js";
import { abonner, lireSalonAffiche } from "./donnees.js";

const requete = window.matchMedia("(max-width: 700px)");
const racine = document.documentElement;
let verrou = 0; // > 0 : une ouverture automatique de salon ne doit pas faire passer à la conversation

export const estTelephone = () => requete.matches;
export const panneauActuel = () => $("#ecran-chat").dataset.panneau ?? "liste";

/** Rend inutilisable (et invisible aux lecteurs d'écran) le panneau qui est hors de l'écran. */
function appliquer() {
  const ecran = $("#ecran-chat");
  const tel = requete.matches;
  racine.classList.toggle("telephone", tel);
  const p = ecran.dataset.panneau ?? "liste";
  for (const n of ecran.querySelectorAll(".rail, .barre")) n.toggleAttribute("inert", tel && p !== "liste");
  for (const n of ecran.querySelectorAll(".principal")) n.toggleAttribute("inert", tel && p !== "conversation");
}

/** Passe à la liste ou à la conversation. Sans effet visible sur un grand écran. */
export function montrer(panneau) {
  const ecran = $("#ecran-chat");
  if (ecran.dataset.panneau === panneau) return;
  ecran.dataset.panneau = panneau;
  ecran.scrollLeft = 0;
  appliquer();
  if (panneau === "conversation") lireSalonAffiche();
  if (requete.matches && panneau === "liste") document.activeElement?.blur?.(); // le clavier se range
}

/** Exécute une action qui ouvre un salon tout seul (changer de communauté, par exemple) en restant sur la liste. */
export async function enRestantSurLaListe(action) {
  verrou++;
  try {
    return await action();
  } finally {
    verrou--;
    montrer("liste");
  }
}

/** Remet la liste au premier plan, sans animation (connexion, déconnexion). */
export function reinitialiser() {
  const ecran = $("#ecran-chat");
  ecran.classList.add("sans-glisse");
  ecran.dataset.panneau = "liste";
  appliquer();
  requestAnimationFrame(() => requestAnimationFrame(() => ecran.classList.remove("sans-glisse")));
}

/* ---------- Clavier ---------- */
// Sur iPhone, le clavier recouvre le bas de la page : on mesure la partie réellement visible
// pour que la zone de saisie reste juste au-dessus du clavier et que l'en-tête ne soit pas poussé hors de l'écran.
function suivreClavier() {
  const vv = window.visualViewport;
  if (!vv) return;
  const maj = () => {
    const clavier = requete.matches && window.innerHeight - vv.height > 120;
    racine.classList.toggle("clavier", clavier);
    if (clavier) {
      racine.style.setProperty("--hauteur-visible", `${Math.round(vv.height)}px`);
      racine.style.setProperty("--decalage-visible", `${Math.round(vv.offsetTop)}px`);
      const z = $("#messages");
      if (z && document.activeElement === $("#texte-message")) z.scrollTop = z.scrollHeight;
    } else {
      racine.style.removeProperty("--hauteur-visible");
      racine.style.removeProperty("--decalage-visible");
    }
  };
  vv.addEventListener("resize", maj);
  vv.addEventListener("scroll", maj);
}

/* ---------- Gestes ---------- */
// Glisser depuis le bord gauche vers la droite : retour à la liste (comme dans les autres applis).
function geste() {
  let depart = null;
  document.addEventListener("touchstart", (e) => {
    const t = e.touches[0];
    depart = requete.matches && panneauActuel() === "conversation" && t.clientX <= 24 && e.touches.length === 1 ? { x: t.clientX, y: t.clientY } : null;
  }, { passive: true });
  document.addEventListener("touchend", (e) => {
    if (!depart) return;
    const t = e.changedTouches[0];
    const dx = t.clientX - depart.x;
    const dy = Math.abs(t.clientY - depart.y);
    depart = null;
    if (dx > 70 && dy < 60 && $("#voile").hidden && !document.querySelector(".voile-modale") && $("#fil").hidden) montrer("liste");
  }, { passive: true });
  // Sans souris, un message se touche pour montrer ses boutons (répondre, réagir…).
  $("#messages").addEventListener("click", (e) => {
    if (!estTactile() || e.target.closest("button, a, img, video, input, .bulle-fichier, .piece-image-cadre, .mention")) return;
    const m = e.target.closest(".msg");
    for (const autre of document.querySelectorAll("#messages .msg.touche")) if (autre !== m) autre.classList.remove("touche");
    m?.classList.toggle("touche");
  });
  // Un bouton d'action utilisé : la barre se referme.
  $("#messages").addEventListener("click", (e) => {
    if (e.target.closest(".msg-actions button")) setTimeout(() => document.querySelectorAll("#messages .msg.touche").forEach((n) => n.classList.remove("touche")), 0);
  });
}

export function initTelephone() {
  racine.classList.toggle("ios", estIos);
  racine.classList.toggle("tactile", estTactile());
  $("#ecran-chat").dataset.panneau = "liste";
  requete.addEventListener("change", appliquer);
  appliquer();
  $("#bouton-retour").addEventListener("click", () => montrer("liste"));
  // Un salon ou une conversation qui s'ouvre : on passe à la conversation (sauf ouverture automatique, voir enRestantSurLaListe).
  abonner("salon", (genre) => {
    if ((genre === "ouverture" || genre === "ouverture-mp") && verrou === 0) montrer("conversation");
  });
  suivreClavier();
  geste();
}
