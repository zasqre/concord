// La colonne des communautés (à gauche), et la fenêtre « Créer ou rejoindre une communauté ».

import { $, el, avatar, varsCouleur, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg, phrase } from "./reseau.js";
import { ouvrirModale } from "./modale.js";
import { crochets } from "./chat.js";
import { habillerIcone } from "./images.js";
import { enRestantSurLaListe } from "./telephone.js";

const { etat } = D;

const initiales = (nom) => [...nom.trim()].slice(0, 2).join("").toUpperCase() || "?";

export function afficherRail() {
  const liste = $("#rail-liste");
  liste.replaceChildren(
    ...etat.communautes.map((c) => {
      const non = c.salons.map((s) => etat.nonLus.get(s.id)).filter(Boolean);
      const mentions = non.filter((u) => u.mention).reduce((t, u) => t + u.n, 0);
      const actif = etat.vue === "communaute" && c.id === etat.commId;
      const icone = el("span", { classe: "nom-court", texte: initiales(c.nom) });
      habillerIcone(icone, c);
      return el("button", {
        type: "button", classe: "rail-bouton" + (actif ? " actif" : "") + (c.officielle ? " officielle" : "") + (c.icone ? " avec-icone" : ""), title: c.officielle ? `${c.nom} (officielle)` : c.nom, "data-id": c.id,
        "aria-label": c.nom + (mentions ? `, ${mentions} mention${mentions > 1 ? "s" : ""}` : non.length ? ", messages non lus" : ""),
        "aria-current": actif ? "true" : false,
        onClick: () => A.essayer(() => enRestantSurLaListe(() => A.choisirCommunaute(c.id))),
      },
        icone,
        mentions ? el("span", { classe: "rail-pastille", texte: String(Math.min(mentions, 99)) }) : non.length && !actif ? el("span", { classe: "rail-point" }) : null
      );
    })
  );
  const mp = $("#rail-mp");
  mp.classList.toggle("actif", etat.vue === "mp");
  // Messages non lus + demandes de contact et invitations en attente (voir personnes.js)
  const totalMp = [...etat.mp.nonLus.values()].reduce((t, n) => t + n, 0) + etat.social.recues.length + etat.social.invitations.length;
  $("#rail-mp-pastille").hidden = totalMp === 0;
  $("#rail-mp-pastille").textContent = String(Math.min(totalMp, 99));
}

/* ---------- Créer ou rejoindre ---------- */
export function ouvrirAjoutCommunaute(depart = "choix") {
  ouvrirModale({
    titre: "Ajouter une communauté",
    contenu(corps, api_) {
      const vers = { choix: choix, creer, rejoindre };
      const montrer = (nom) => vers[nom]();

      function choix() {
        api_.titre("Ajouter une communauté");
        corps.replaceChildren(
          el("p", { classe: "modale-texte", texte: "Une communauté, c'est un endroit où discuter avec ses amis : des salons, des rôles, des appels." }),
          el("div", { classe: "choix-grand" },
            el("button", { type: "button", id: "choix-creer", onClick: () => montrer("creer") },
              iconeEl("plus"), el("strong", { texte: "Créer la mienne" }), el("span", { classe: "doux", texte: "Je choisis un nom, puis j'invite qui je veux." })),
            el("button", { type: "button", id: "choix-rejoindre", onClick: () => montrer("rejoindre") },
              iconeEl("lien"), el("strong", { texte: "Rejoindre avec un code" }), el("span", { classe: "doux", texte: "Un ami m'a envoyé un code d'invitation." })))
        );
      }

      function creer() {
        api_.titre("Créer ma communauté");
        const nom = el("input", { classe: "champ", id: "nom-communaute", type: "text", maxlength: "32", placeholder: "ex : La bande", spellcheck: "false", "aria-label": "Nom de la communauté" });
        const erreur = el("p", { classe: "erreur", hidden: true, role: "alert" });
        const bouton = el("button", { type: "submit", classe: "bouton", texte: "Créer" });
        const form = el("form", { classe: "modale-form", autocomplete: "off" },
          el("label", { classe: "champ-etiquette", texte: "Nom de la communauté" }), nom, erreur,
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", texte: "Retour", onClick: () => montrer("choix") }), bouton));
        form.addEventListener("submit", async (e) => {
          e.preventDefault();
          const v = nom.value.trim();
          if (!v) return;
          bouton.disabled = true;
          try {
            await A.creerCommunaute(v);
            toast(`Communauté « ${v} » créée`);
            api_.fermer();
          } catch (err) {
            erreur.textContent = phrase(err);
            erreur.hidden = false;
            bouton.disabled = false;
          }
        });
        corps.replaceChildren(form);
        setTimeout(() => nom.focus(), 30);
      }

      function rejoindre() {
        api_.titre("Rejoindre une communauté");
        const code = el("input", { classe: "champ code-invit", id: "code-communaute", type: "text", maxlength: "64", placeholder: "Colle le code ici", spellcheck: "false", autocapitalize: "off", "aria-label": "Code d'invitation" });
        const apercu = el("p", { classe: "info-serveur", hidden: true });
        const erreur = el("p", { classe: "erreur", hidden: true, role: "alert" });
        const bouton = el("button", { type: "submit", classe: "bouton", texte: "Rejoindre", disabled: true });
        let essai = 0, minuteur = 0;
        code.addEventListener("input", () => {
          clearTimeout(minuteur);
          erreur.hidden = true;
          const v = code.value.trim();
          bouton.disabled = v === "";
          apercu.hidden = true;
          if (!v) return;
          const moi = ++essai;
          minuteur = setTimeout(async () => {
            try {
              const a = await api("GET", `/invitations/${seg(v)}`);
              if (moi !== essai) return;
              apercu.textContent = `« ${a.communaute_nom} » · ${a.nb_membres} membre${a.nb_membres > 1 ? "s" : ""}`;
              apercu.dataset.ton = "ok";
              apercu.hidden = false;
            } catch (err) {
              if (moi !== essai) return;
              apercu.textContent = err.statut === 404 ? "Ce code n'existe pas ou n'est plus valable." : phrase(err);
              apercu.dataset.ton = "erreur";
              apercu.hidden = false;
            }
          }, 450);
        });
        const form = el("form", { classe: "modale-form", autocomplete: "off" },
          el("label", { classe: "champ-etiquette", texte: "Code d'invitation" }), code, apercu, erreur,
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", texte: "Retour", onClick: () => montrer("choix") }), bouton));
        form.addEventListener("submit", async (e) => {
          e.preventDefault();
          if (!code.value.trim()) return;
          bouton.disabled = true;
          try {
            const d = await A.rejoindreAvecCode(code.value);
            toast(`Bienvenue dans « ${d.communaute.nom} »`);
            api_.fermer();
          } catch (err) {
            erreur.textContent = err.statut === 404 ? "Ce code n'existe pas ou n'est plus valable." : err.statut === 403 ? `${phrase(err)}` : phrase(err);
            erreur.hidden = false;
            bouton.disabled = false;
          }
        });
        corps.replaceChildren(form);
        setTimeout(() => code.focus(), 30);
      }

      montrer(depart);
    },
  });
}

export function initRail() {
  crochets.ajoutCommunaute = ouvrirAjoutCommunaute;
  $("#rail-ajout").addEventListener("click", () => ouvrirAjoutCommunaute());
  $("#rail-mp").addEventListener("click", () => enRestantSurLaListe(() => crochets.ouvrirMp()));
  D.abonner("communautes", afficherRail);
  D.abonner("salon", afficherRail);
  D.abonner("nonlus", afficherRail);
}
