// L'accueil dans la communauté officielle du serveur : une petite animation, une seule fois par compte et par appareil.

import { $, el, injecterLogos, animationsReduites } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { prefs, enregistrerPrefs } from "./reglages.js";
import { jouer } from "./sons.js";

const { etat } = D;
const COULEURS_CONFETTIS = ["var(--accent)", "var(--logo-a)", "var(--succes)", "var(--texte-faible)"];

let ouvert = null;

/** À appeler une fois la session ouverte : montre l'accueil si on ne l'a jamais vu pour cette communauté. */
export async function verifierBienvenue() {
  const c = etat.communautes.find((x) => x.officielle);
  if (!c || !etat.moi || ouvert) return false;
  const cle = `${etat.adresse}|${etat.moi.id}|${c.id}`;
  if (prefs.accueillie.includes(cle)) return false;
  prefs.accueillie = [...prefs.accueillie, cle].slice(-50);
  enregistrerPrefs();
  await montrerBienvenue(c);
  return true;
}

export function montrerBienvenue(c) {
  return new Promise((fini) => {
    const role = c.roles?.find((r) => r.id === c.role_arrivee_id) ?? null;
    const reduit = animationsReduites();
    const etiquette = role
      ? el("span", { classe: "etiquette-role bv-role-pastille", vars: { "--rc": role.couleur || "var(--texte-faible)" } }, el("i"), el("strong", { texte: role.nom }))
      : null;

    const confettis = reduit ? null : el("div", { classe: "bv-confettis", "aria-hidden": "true" },
      ...Array.from({ length: 18 }, (_, i) => el("i", { vars: {
        "--x": `${(i * 53) % 100}%`, "--d": `${(i % 6) * 0.12}s`, "--r": `${(i * 47) % 360}deg`, "--c": COULEURS_CONFETTIS[i % COULEURS_CONFETTIS.length], "--t": `${6 + (i % 4) * 2}px`,
      } })));

    const points = [
      c.salons?.some((s) => s.nom === "général") ? "Passe dire bonjour dans #général." : "Passe dire bonjour dans un salon.",
      c.regles ? "Lis les règles : tu devras les accepter pour pouvoir écrire." : null,
      "Pour discuter en privé avec quelqu'un d'ici, envoie-lui une demande de contact depuis sa carte de profil.",
    ].filter(Boolean);

    const bouton = el("button", { type: "button", classe: "bouton bv-bouton", id: "bienvenue-entrer", texte: "Découvrir la communauté" });
    const carte = el("div", { classe: "bv-carte" },
      el("div", { classe: "bv-logo", "data-logo": "" }),
      el("h2", { id: "bv-titre", texte: `Bienvenue dans ${c.nom}` }),
      el("p", { classe: "bv-sous-titre", texte: (c.description || "Tous ceux qui utilisent ce serveur se retrouvent ici.").replace(/ ([:;!?»])/g, "\u00a0$1").replace(/« /g, "«\u00a0") }),
      etiquette ? el("div", { classe: "bv-role" }, el("span", { classe: "doux", texte: "Tu arrives avec le rôle" }), etiquette) : null,
      el("ul", { classe: "bv-points" }, ...points.map((t) => el("li", {}, iconeEl("coche"), el("span", { texte: t })))),
      bouton);
    const racine = el("div", { classe: "bienvenue" + (reduit ? " sans-animation" : ""), role: "dialog", "aria-modal": "true", "aria-labelledby": "bv-titre" }, confettis, carte);
    document.body.append(racine);
    injecterLogos(racine);
    jouer("connecte");

    const fermer = async () => {
      document.removeEventListener("keydown", surTouche, true);
      racine.classList.add("sortie");
      setTimeout(() => racine.remove(), reduit ? 0 : 280);
      ouvert = null;
      const salon = c.salons?.find((s) => s.nom === "général" && s.genre === "texte") ?? c.salons?.find((s) => s.genre === "texte");
      await A.essayer(async () => { await A.choisirCommunaute(c.id); if (salon) await A.choisirSalon(salon.id); });
      fini();
    };
    function surTouche(e) {
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); fermer(); }
      else if (e.key === "Tab") { e.preventDefault(); bouton.focus(); } // un seul bouton : le focus reste dessus
    }
    document.addEventListener("keydown", surTouche, true);
    bouton.addEventListener("click", fermer);
    ouvert = racine;
    setTimeout(() => bouton.focus({ preventScroll: true }), reduit ? 0 : 900);
  });
}

export const bienvenueOuverte = () => ouvert !== null;
