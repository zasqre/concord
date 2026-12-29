// Sondages : création, affichage dans un message, vote, clôture.
// Le serveur compte et vérifie tout (un vote par personne, choix valides, sondage encore ouvert) ; ici on affiche.
// Ce fichier n'importe pas chat.js, pour que chat.js puisse l'utiliser sans dépendance circulaire.

import { el, toast, heureDe, jourRelatif } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg } from "./reseau.js";
import { ouvrirModale, confirmer } from "./modale.js";

const { etat, PERMS } = D;

const DUREES = [
  ["", "Sans limite"],
  ["60", "1 heure"],
  ["1440", "1 jour"],
  ["4320", "3 jours"],
  ["10080", "1 semaine"],
];

const nomVotant = (id) => (D.estMoi(id) ? "toi" : D.pseudoDe(id));

function finTexte(s) {
  if (s.clos) return "Sondage clos";
  if (!s.ferme_le) return "";
  const reste = s.ferme_le - Date.now();
  if (reste <= 0) return "Se termine à l'instant";
  const min = Math.ceil(reste / 60000);
  if (min < 60) return `Se termine dans ${min} min`;
  if (min < 24 * 60) return `Se termine à ${heureDe(s.ferme_le)}`;
  return `Se termine ${jourRelatif(s.ferme_le).toLowerCase()} à ${heureDe(s.ferme_le)}`;
}

/** Le sondage d'un message : une carte avec une barre par choix. */
export function elementSondage(m) {
  const s = m.sondage;
  const moi = etat.moi?.id;
  const electeurs = new Set(s.options.flatMap((o) => o.votants));
  const total = electeurs.size;
  const mes = new Set(s.options.filter((o) => o.votants.includes(moi)).map((o) => o.id));
  const salon = D.trouverSalon(m.salon_id) ?? D.salonActuel();
  const peutClore = !s.clos && (D.estMoi(m.auteur_id) || (salon && D.peut(salon.mes_permissions, PERMS.GERER_MESSAGES)));

  const voter = async (option) => {
    const choix = new Set(mes);
    if (s.multiple) { if (choix.has(option.id)) choix.delete(option.id); else choix.add(option.id); }
    else if (choix.has(option.id)) choix.clear();
    else { choix.clear(); choix.add(option.id); }
    const r = await A.essayer(() => api("PUT", `/sondages/${seg(s.id)}/vote`, { options: [...choix] }));
    if (r) majSondage(m.salon_id, m.id, r);
  };

  const options = s.options.map((o) => {
    const n = o.votants.length;
    const part = total === 0 ? 0 : Math.round((n / total) * 100);
    const coche = mes.has(o.id);
    return el("button", {
      type: "button", classe: "sondage-option" + (coche ? " choisi" : ""), role: s.multiple ? "checkbox" : "radio", "aria-checked": String(coche),
      "data-option": o.id, disabled: s.clos || null, vars: { "--p": `${part}%` },
      title: n ? `Ont voté : ${o.votants.map(nomVotant).join(", ")}` : "Personne pour l'instant",
      onClick: () => voter(o),
    },
      el("span", { classe: "sondage-barre", "aria-hidden": "true" }),
      el("span", { classe: "sondage-coche", "aria-hidden": "true" }, coche ? iconeEl("coche") : null),
      el("span", { classe: "sondage-texte", texte: o.texte }),
      el("span", { classe: "sondage-score", texte: total === 0 ? "" : `${n} · ${part} %` }));
  });

  const resume = [`${total} personne${total > 1 ? "s ont" : " a"} voté`.replace("0 personne a", "Aucun vote"), s.multiple ? "plusieurs choix possibles" : "", finTexte(s)].filter(Boolean).join(" · ");
  return el("div", { classe: "sondage" + (s.clos ? " clos" : ""), "data-sondage": s.id, role: s.multiple ? "group" : "radiogroup", "aria-label": s.question },
    el("div", { classe: "sondage-tete" }, iconeEl("sondage"), el("strong", { classe: "sondage-question", texte: s.question })),
    el("div", { classe: "sondage-options" }, ...options),
    el("div", { classe: "sondage-pied" },
      el("span", { classe: "doux", texte: resume }),
      peutClore ? el("button", { type: "button", classe: "lien-bouton", "data-action": "clore", texte: "Clore le sondage", onClick: async () => {
        const ok = await confirmer({ titre: "Clore ce sondage ?", texte: "Plus personne ne pourra voter. Les résultats restent affichés.", ok: "Clore" });
        if (!ok) return;
        const r = await A.essayer(() => api("POST", `/sondages/${seg(s.id)}/cloture`, {}));
        if (r) majSondage(m.salon_id, m.id, r);
      } }) : null));
}

/** Remplace le sondage d'un message (réponse du serveur ou événement en direct) et redessine. */
export function majSondage(salonId, messageId, sondage) {
  const m = D.listeDe(salonId).find((x) => x.id === messageId);
  if (!m) return;
  m.sondage = sondage;
  D.notifier("messages", salonId, "maj");
}

/* ---------- Créer un sondage ---------- */
export function ouvrirNouveauSondage(salon) {
  ouvrirModale({
    titre: "Nouveau sondage", classe: "modale-sondage",
    contenu(corps, m) {
      const question = el("input", { classe: "champ", id: "sondage-question", type: "text", maxlength: "200", placeholder: "Ex : On mange quoi ce soir ?", "aria-label": "Question" });
      const liste = el("div", { classe: "sondage-saisie" });
      const ajouter = el("button", { type: "button", classe: "bouton secondaire petit", id: "sondage-ajouter", onClick: () => { ajouterChoix(); } }, iconeEl("plus"), el("span", { texte: "Ajouter un choix" }));
      const multiple = el("input", { type: "checkbox", id: "sondage-multiple" });
      const duree = el("select", { id: "sondage-duree", "aria-label": "Durée du sondage" }, ...DUREES.map(([v, t]) => el("option", { value: v, texte: t })));
      const erreur = el("p", { classe: "erreur", role: "alert", id: "sondage-erreur", hidden: true });
      const creer = el("button", { type: "submit", classe: "bouton", id: "sondage-creer", texte: "Publier le sondage" });

      const nb = () => liste.querySelectorAll("input").length;
      const majBoutons = () => {
        ajouter.hidden = nb() >= 10;
        liste.querySelectorAll(".sondage-retirer").forEach((b) => { b.hidden = nb() <= 2; });
      };
      const ajouterChoix = (valeur = "") => {
        if (nb() >= 10) return;
        const i = nb() + 1;
        const champ = el("input", { classe: "champ", type: "text", maxlength: "80", placeholder: `Choix ${i}`, "aria-label": `Choix ${i}`, "data-choix": "" });
        champ.value = valeur;
        const ligne = el("div", { classe: "sondage-ligne" }, champ,
          el("button", { type: "button", classe: "bouton-rond petit sondage-retirer", title: "Retirer ce choix", "aria-label": "Retirer ce choix", onClick: () => { ligne.remove(); majBoutons(); } }, iconeEl("croix")));
        liste.append(ligne);
        majBoutons();
        return champ;
      };
      ajouterChoix(); ajouterChoix();

      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("label", { classe: "champ-etiquette", for: "sondage-question", texte: "Question" }), question,
        el("span", { classe: "champ-etiquette", texte: "Choix (2 à 10)" }), liste, ajouter,
        el("label", { classe: "case-ligne", for: "sondage-multiple" }, multiple, el("span", { texte: "Autoriser plusieurs choix" })),
        el("label", { classe: "champ-etiquette", for: "sondage-duree", texte: "Se termine" }), duree,
        el("p", { classe: "doux petit-texte", texte: "Un sondage n'est pas anonyme : on voit qui a voté quoi, comme pour les réactions." }),
        erreur,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), creer));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        erreur.hidden = true;
        const choix = [...liste.querySelectorAll("input")].map((i) => i.value.trim()).filter(Boolean);
        if (!question.value.trim()) { question.focus(); return; }
        if (choix.length < 2) { erreur.textContent = "Il faut au moins deux choix."; erreur.hidden = false; return; }
        if (new Set(choix.map((c) => c.toLowerCase())).size !== choix.length) { erreur.textContent = "Deux choix sont identiques."; erreur.hidden = false; return; }
        creer.disabled = true;
        const corpsReq = { question: question.value.trim(), options: choix, multiple: multiple.checked, ...(duree.value ? { duree_min: Number(duree.value) } : {}) };
        const r = await A.essayer(() => api("POST", `/salons/${seg(salon.id)}/sondages`, corpsReq));
        creer.disabled = false;
        if (!r) return;
        D.ajouterMessage(r);
        toast("Sondage publié");
        m.fermer();
      });
      corps.append(form);
      setTimeout(() => question.focus(), 40);
    },
  });
}
