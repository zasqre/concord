// « Mon profil » : photo, bannière et couleur, vues par les autres. Les changements s'appliquent tout de suite.

import { el, avatar, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { phrase } from "./reseau.js";
import { ouvrirModale } from "./modale.js";
import { banniere, choisirImage, reduireImage, envoyerImage, retirerImage, LIMITES_IMAGES } from "./images.js";
import { selecteurCouleur } from "./couleur.js";

const { etat } = D;
const mo = (n) => `${Math.round(n / (1024 * 1024))} Mo`;

export function ouvrirEditionProfil() {
  if (!etat.moi) return;
  ouvrirModale({
    titre: "Ma photo et ma bannière",
    classe: "modale-profil-edition",
    contenu(corps, m) {
      const apercu = el("div", { classe: "pe-apercu" });
      const message = el("p", { classe: "doux petit-texte", role: "status", id: "pe-message" });
      const zoneBoutons = el("div", { classe: "pe-boutons" });

      const dessiner = () => {
        const moi = etat.moi;
        apercu.replaceChildren(
          banniere(moi.id, moi.pseudo),
          el("div", { classe: "pe-avatar" }, avatar(moi.pseudo, 84, moi.id)),
          el("div", { classe: "pe-nom" }, el("strong", { texte: moi.pseudo }), el("span", { classe: "doux", texte: moi.apropos || "Voilà ce que les autres voient sur ta carte de profil." })));
        const bouton = (texte, icone, fn, secondaire = true, id = null) => el("button", { type: "button", id, classe: "bouton petit" + (secondaire ? " secondaire" : ""), onClick: fn }, iconeEl(icone), el("span", { texte }));
        zoneBoutons.replaceChildren(
          bouton(moi.avatar ? "Changer la photo" : "Choisir une photo", "image", () => changer("avatar"), false, "pe-photo"),
          moi.avatar ? bouton("Retirer la photo", "corbeille", () => retirer("avatar"), true, "pe-photo-retirer") : null,
          bouton(moi.banniere ? "Changer la bannière" : "Choisir une bannière", "image", () => changer("banniere"), false, "pe-banniere"),
          moi.banniere ? bouton("Retirer la bannière", "corbeille", () => retirer("banniere"), true, "pe-banniere-retirer") : null);
      };

      async function changer(genre) {
        message.textContent = "";
        const fichier = await choisirImage();
        if (!fichier) return;
        message.textContent = "Préparation de l'image…";
        try {
          const { blob } = await reduireImage(fichier, genre);
          message.textContent = "Envoi…";
          const r = await envoyerImage(genre, blob);
          etat.moi = { ...etat.moi, [genre]: r.version };
          D.noterProfil(etat.moi);
          D.notifier("moi");
          message.textContent = genre === "avatar" ? "Ta photo est à jour." : "Ta bannière est à jour.";
          dessiner();
        } catch (e) {
          message.textContent = e?.message && !e.genre ? e.message : phrase(e);
        }
      }

      async function retirer(genre) {
        message.textContent = "";
        const ok = await A.essayer(() => retirerImage(genre).then(() => true));
        if (!ok) return;
        etat.moi = { ...etat.moi, [genre]: 0 };
        D.noterProfil(etat.moi);
        D.notifier("moi");
        message.textContent = genre === "avatar" ? "Photo retirée." : "Bannière retirée.";
        dessiner();
      }

      const couleur = selecteurCouleur({
        valeur: etat.moi.couleur, vide: "Aucune couleur", etiquette: "Couleur du profil",
        surChangement: async (c) => {
          const ok = await A.essayer(() => A.modifierProfil({ couleur: c }).then(() => true));
          if (ok) dessiner();
        },
      });

      corps.append(el("div", { classe: "modale-form" },
        apercu,
        zoneBoutons,
        el("div", { classe: "pe-couleur" }, el("h3", { classe: "personnes-titre", texte: "Couleur du profil" }),
          el("p", { classe: "doux petit-texte", texte: "Elle apparaît derrière ta carte quand tu n'as pas de bannière." }), couleur),
        message,
        el("p", { classe: "doux petit-texte pe-limites", texte: `Photo : ${mo(LIMITES_IMAGES.avatar)} au maximum. Bannière : ${mo(LIMITES_IMAGES.banniere)}. L'image est recadrée et allégée ici, sur ton ordinateur, et les informations cachées dedans (lieu, appareil) sont retirées. Un GIF animé devient une image fixe.` }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton", texte: "Terminé", onClick: () => m.fermer() }))));
      dessiner();
    },
  });
}
