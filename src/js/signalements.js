// Signaler un message, et file des signalements pour les personnes qui modèrent.

import { $, el, toast, heureDe, jourRelatif } from "./outils.js";
import { api, phrase } from "./reseau.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { ouvrirModale, confirmer } from "./modale.js";

const { etat, PERMS } = D;

export const MOTIFS = [
  ["spam", "Spam ou publicité"],
  ["harcelement", "Harcèlement ou insultes"],
  ["illegal", "Contenu illégal"],
  ["autre", "Autre"],
];
const motif = (id) => MOTIFS.find(([k]) => k === id)?.[1] ?? id;

/** « Signaler » sur le message d'une autre personne. */
export function ouvrirSignalement(m) {
  ouvrirModale({
    titre: "Signaler ce message", classe: "petite",
    contenu(corps, fen) {
      const choix = el("select", { classe: "champ", id: "signal-motif", "aria-label": "Motif" }, ...MOTIFS.map(([k, t]) => el("option", { value: k, texte: t })));
      const details = el("textarea", { classe: "champ", id: "signal-details", rows: "3", maxlength: "300", placeholder: "Précise si tu veux (facultatif)", "aria-label": "Précisions" });
      const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
      const envoyer = el("button", { type: "submit", classe: "bouton", id: "signal-envoyer", texte: "Envoyer le signalement" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("p", { classe: "modale-texte", texte: `Message de ${m.auteur_pseudo}.` }),
        el("label", { classe: "champ-etiquette", for: "signal-motif", texte: "Pourquoi ?" }), choix,
        details, erreur,
        el("p", { classe: "doux note", texte: "Les modérateurs de cette communauté verront ton pseudo, le message et ce que tu écris ici. Ton signalement n'est pas anonyme pour eux." }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => fen.fermer() }), envoyer));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        envoyer.disabled = true;
        erreur.hidden = true;
        try {
          await api("POST", `/messages/${m.id}/signalement`, { motif: choix.value, ...(details.value.trim() ? { details: details.value.trim() } : {}) });
          toast("Signalement envoyé aux modérateurs.", 3600);
          fen.fermer();
        } catch (err) { erreur.textContent = phrase(err); erreur.hidden = false; envoyer.disabled = false; }
      });
      corps.append(form);
    },
  });
}

/* ---------- Côté modération ---------- */
export const peutModerer = (c) => D.peut(c?.mes_permissions, PERMS.GERER_MESSAGES);

/** Au chargement d'une communauté : combien y a-t-il de signalements à traiter ? */
export async function compterOuverts(commId) {
  const c = D.trouverCommunaute(commId);
  if (!peutModerer(c)) return;
  try {
    const liste = await api("GET", `/communautes/${commId}/signalements`);
    etat.signalements.set(commId, liste.length);
    D.notifier("signalements", commId, liste.length, false);
  } catch { /* pas grave : l'événement en direct corrigera */ }
}

export const nbOuverts = (commId) => etat.signalements.get(commId) ?? 0;

/** La page « Signalements » de la fenêtre d'administration. */
export async function pageSignalements(zone, { c }) {
  let traites = false;
  const dessiner = async () => {
    zone.replaceChildren(el("h3", { texte: "Signalements" }), el("p", { classe: "doux", texte: "Chargement…" }));
    const liste = await api("GET", `/communautes/${c.id}/signalements${traites ? "?traites=true" : ""}`);
    if (!traites) { etat.signalements.set(c.id, liste.length); D.notifier("signalements", c.id, liste.length, false); }
    const bascule = el("button", { type: "button", classe: "bouton secondaire petit", id: "signal-bascule", texte: traites ? "Voir ceux à traiter" : "Voir les signalements déjà traités", onClick: () => { traites = !traites; dessiner().catch(() => {}); } });
    zone.replaceChildren(el("h3", { texte: traites ? "Signalements traités" : "Signalements à traiter" }),
      el("div", { classe: "ligne" }, bascule),
      liste.length === 0
        ? el("p", { classe: "etat-vide", texte: traites ? "Rien dans l'historique récent." : "Aucun signalement à traiter. Tout est calme." })
        : el("div", { classe: "liste-signalements" }, ...liste.map((s) => carte(s))),
      el("p", { classe: "doux note", texte: "Les signalements traités sont effacés automatiquement après 90 jours." }));
  };
  const apres = async (action) => { if (await A.essayer(async () => { await action(); return true; })) dessiner().catch(() => {}); };
  const carte = (s) => el("article", { classe: "signalement", "data-id": s.id },
    el("header", {}, el("strong", { texte: motif(s.motif) }), el("span", { classe: "doux", texte: ` · #${s.salon_nom} · ${jourRelatif(s.cree_le)} à ${heureDe(s.cree_le)}` })),
    el("p", { classe: "doux petit-texte", texte: `Signalé par ${s.signale_par_pseudo || "un ancien membre"} · message de ${s.auteur_pseudo || "un ancien membre"}` }),
    el("blockquote", { classe: "signalement-message", texte: s.message_texte || "(message supprimé)" }),
    s.details ? el("p", { classe: "signalement-details", texte: `« ${s.details} »` }) : null,
    s.traite_le
      ? el("p", { classe: "doux petit-texte", texte: `${s.decision === "classe" ? "Classé sans suite" : "Traité"} par ${s.traite_par_pseudo ?? "un modérateur"} le ${new Date(s.traite_le).toLocaleDateString("fr-FR")}` })
      : el("div", { classe: "ligne" },
          s.message_texte ? el("button", { type: "button", classe: "bouton secondaire danger petit", texte: "Supprimer le message", onClick: async () => {
            const ok = await confirmer({ titre: "Supprimer ce message ?", texte: "Il disparaîtra pour tout le monde, et le signalement avec lui.", ok: "Supprimer", danger: true });
            if (ok) apres(() => api("DELETE", `/messages/${s.message_id}`));
          } }) : null,
          el("button", { type: "button", classe: "bouton secondaire petit", texte: "Marquer comme traité", onClick: () => apres(() => api("POST", `/signalements/${s.id}/traitement`, { decision: "traite" })) }),
          el("button", { type: "button", classe: "bouton secondaire petit", texte: "Classer sans suite", onClick: () => apres(() => api("POST", `/signalements/${s.id}/traitement`, { decision: "classe" })) })));
  await dessiner();
}

export function initSignalements() {
  D.abonner("signalements", (commId, n, hausse) => {
    if (hausse) toast(`Nouveau signalement dans « ${D.trouverCommunaute(commId)?.nom ?? "une communauté"} ».`, 4200);
  });
  // Dès qu'on connaît une communauté où l'on modère, on compte ses signalements.
  const deja = new Set();
  D.abonner("communautes", () => {
    for (const c of etat.communautes) if (c.detaillee && !deja.has(c.id) && peutModerer(c)) { deja.add(c.id); compterOuverts(c.id); }
  });
  D.abonner("moi", () => deja.clear());
}
