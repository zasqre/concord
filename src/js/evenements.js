// Événements d'une communauté : une date, un titre, et chacun répond « je viens », « peut-être » ou « non ».
// Le serveur envoie un rappel (15 minutes avant) à ceux qui ont répondu « oui » ou « peut-être ».
// Créer ou supprimer un événement demande le droit « Gérer les salons » ; répondre est ouvert à tous les membres.

import { el, toast, heureDe, dateLongue } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg } from "./reseau.js";
import { ouvrirModale, confirmer } from "./modale.js";

const { etat, PERMS } = D;

const REPONSES = [
  ["oui", "Je viens"],
  ["peut-etre", "Peut-être"],
  ["non", "Pas là"],
];
const TITRE_MAX = 80;
const DESCRIPTION_MAX = 500;

const MS = { min: 60_000, h: 3_600_000, j: 86_400_000 };
const pourChampDate = (ts) => new Date(ts - new Date(ts).getTimezoneOffset() * MS.min).toISOString().slice(0, 16);

const peutGerer = (c) => D.peut(c.mes_permissions, PERMS.GERER_SALONS);

function quand(ev) {
  const debut = new Date(ev.debut);
  const jour = new Intl.DateTimeFormat("fr-FR", { weekday: "long", day: "numeric", month: "long" }).format(debut);
  const fin = ev.fin ? ` → ${new Date(ev.fin).toDateString() === debut.toDateString() ? heureDe(ev.fin) : dateLongue(ev.fin)}` : "";
  return `${jour[0].toUpperCase()}${jour.slice(1)} à ${heureDe(ev.debut)}${fin}`;
}

function etatTemps(ev) {
  const maintenant = Date.now();
  if (ev.debut <= maintenant && (ev.fin ?? ev.debut + 2 * MS.h) >= maintenant) return { texte: "En cours", classe: "ev-en-cours" };
  const min = Math.round((ev.debut - maintenant) / MS.min);
  if (min <= 0) return { texte: "Terminé", classe: "ev-fini" };
  if (min < 60) return { texte: `Dans ${min} min`, classe: "ev-bientot" };
  if (min < 24 * 60) return { texte: `Dans ${Math.round(min / 60)} h`, classe: "ev-bientot" };
  return { texte: `Dans ${Math.round(min / 1440)} j`, classe: "" };
}

function carte(c, ev, rafraichir) {
  const moi = etat.moi.id;
  const mienne = ev.reponses.find((r) => r.utilisateur_id === moi)?.reponse ?? null;
  const compte = (v) => ev.reponses.filter((r) => r.reponse === v).length;
  const salon = ev.salon_id ? D.trouverSalon(ev.salon_id) : null;
  const t = etatTemps(ev);
  const repondre = async (valeur) => {
    const r = await A.essayer(() => api("PUT", `/evenements/${seg(ev.id)}/reponse`, { reponse: valeur }));
    if (r) rafraichir();
  };
  const noms = (v) => ev.reponses.filter((r) => r.reponse === v).map((r) => (r.utilisateur_id === moi ? "toi" : r.pseudo));
  const detail = REPONSES.map(([v, libelle]) => (noms(v).length ? el("p", { classe: "doux petit-texte" }, el("strong", { texte: `${libelle} · ` }), noms(v).join(", ")) : null));
  return el("article", { classe: `evenement ${t.classe}`, "data-evenement": ev.id },
    el("header", { classe: "evenement-tete" },
      el("div", { classe: "evenement-titre" }, el("strong", { texte: ev.titre }), el("span", { classe: "evenement-etat", texte: t.texte })),
      peutGerer(c) ? el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer l'événement", "aria-label": `Supprimer l'événement ${ev.titre}`, onClick: async () => {
        const ok = await confirmer({ titre: "Supprimer cet événement ?", texte: `« ${ev.titre} » disparaît pour tout le monde.`, ok: "Supprimer", danger: true });
        if (!ok) return;
        const r = await A.essayer(() => api("DELETE", `/evenements/${seg(ev.id)}`).then(() => true));
        if (r) { toast("Événement supprimé"); rafraichir(); }
      } }, iconeEl("corbeille")) : null),
    el("p", { classe: "evenement-quand" }, iconeEl("calendrier"), el("span", { texte: quand(ev) })),
    salon ? el("p", { classe: "evenement-salon doux" }, iconeEl("hash"), el("span", { texte: salon.nom })) : null,
    ev.description ? el("p", { classe: "evenement-description", texte: ev.description }) : null,
    el("div", { classe: "evenement-reponses", role: "group", "aria-label": `Ta réponse pour ${ev.titre}` },
      ...REPONSES.map(([v, libelle]) => el("button", { type: "button", classe: "puce" + (mienne === v ? " choisie" : ""), "aria-pressed": String(mienne === v), "data-reponse": v, onClick: () => repondre(v) },
        el("span", { texte: libelle }), el("span", { classe: "evenement-nb", texte: String(compte(v)) })))),
    ev.reponses.length ? el("details", { classe: "evenement-qui" }, el("summary", { texte: `${ev.reponses.length} réponse${ev.reponses.length > 1 ? "s" : ""}` }), ...detail) : null);
}

function formulaire(c, fini) {
  const titre = el("input", { classe: "champ", id: "ev-titre", type: "text", maxlength: String(TITRE_MAX), placeholder: "Ex : Soirée jeux", "aria-label": "Titre de l'événement" });
  const description = el("textarea", { classe: "champ", id: "ev-description", rows: "2", maxlength: String(DESCRIPTION_MAX), placeholder: "Détails (facultatif)", "aria-label": "Description" });
  const debut = el("input", { classe: "champ", id: "ev-debut", type: "datetime-local", required: true, "aria-label": "Début" });
  const fin = el("input", { classe: "champ", id: "ev-fin", type: "datetime-local", "aria-label": "Fin (facultatif)" });
  const salon = el("select", { id: "ev-salon", "aria-label": "Salon lié" },
    el("option", { value: "", texte: "Aucun salon en particulier" }),
    ...D.salonsDe(c).filter((s) => s.genre !== "categorie").map((s) => el("option", { value: s.id, texte: `${s.genre === "vocal" ? "🔊 " : "# "}${s.nom}` })));
  const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
  const envoyer = el("button", { type: "submit", classe: "bouton", id: "ev-creer", texte: "Créer l'événement" });
  const base = Date.now() + 2 * MS.h;
  debut.value = pourChampDate(Math.ceil(base / (15 * MS.min)) * 15 * MS.min);
  const form = el("form", { classe: "modale-form evenement-form", autocomplete: "off", novalidate: "" },
    el("label", { classe: "champ-etiquette", for: "ev-titre", texte: "Titre" }), titre,
    el("label", { classe: "champ-etiquette", for: "ev-description", texte: "Description" }), description,
    el("div", { classe: "grille-champs" },
      el("div", {}, el("label", { classe: "champ-etiquette", for: "ev-debut", texte: "Début" }), debut),
      el("div", {}, el("label", { classe: "champ-etiquette", for: "ev-fin", texte: "Fin (facultatif)" }), fin)),
    el("label", { classe: "champ-etiquette", for: "ev-salon", texte: "Salon lié" }), salon,
    erreur, el("div", { classe: "modale-actions" }, envoyer));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    erreur.hidden = true;
    const echec = (t) => { erreur.textContent = t; erreur.hidden = false; };
    const d = debut.value ? new Date(debut.value).getTime() : NaN;
    const f = fin.value ? new Date(fin.value).getTime() : null;
    if (!titre.value.trim()) { titre.focus(); return; }
    if (!Number.isFinite(d)) return echec("Choisis une date de début.");
    if (d < Date.now() - MS.min) return echec("Le début doit être dans le futur.");
    if (f !== null && f <= d) return echec("La fin doit venir après le début.");
    envoyer.disabled = true;
    const corps = { titre: titre.value.trim(), description: description.value.trim(), debut: d, ...(f ? { fin: f } : {}), ...(salon.value ? { salon_id: salon.value } : {}) };
    const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/evenements`, corps));
    envoyer.disabled = false;
    if (!r) return;
    toast("Événement créé");
    fini();
  });
  return form;
}

/** Dessine la liste des événements d'une communauté dans `zone` (utilisée par la fenêtre et par les paramètres). */
export function rendreEvenements(zone, c, { avecCreation = peutGerer(c) } = {}) {
  const liste = el("div", { classe: "liste-evenements", "aria-live": "polite" });
  const creation = el("div", { classe: "evenement-creation" });
  zone.replaceChildren(liste);
  let formVisible = false;
  const majCreation = () => {
    creation.replaceChildren(formVisible ? formulaire(c, () => { formVisible = false; majCreation(); charger(); })
      : el("button", { type: "button", classe: "bouton", id: "ev-nouveau", onClick: () => { formVisible = true; majCreation(); creation.querySelector("input")?.focus(); } }, iconeEl("plus"), el("span", { texte: "Nouvel événement" })));
  };
  if (avecCreation) { majCreation(); zone.prepend(creation); }
  const charger = async () => {
    let evs;
    try { evs = await api("GET", `/communautes/${seg(c.id)}/evenements`); }
    catch (e) { liste.replaceChildren(el("p", { classe: "etat-vide", texte: "Impossible de lire les événements pour l'instant." })); return; }
    if (!liste.isConnected) return;
    evs.sort((a, b) => a.debut - b.debut);
    liste.replaceChildren(...(evs.length === 0
      ? [el("p", { classe: "etat-vide", texte: avecCreation ? "Aucun événement prévu. Crée le premier : une soirée, un tournoi, une réunion." : "Aucun événement prévu pour l'instant." })]
      : evs.map((ev) => carte(c, ev, charger))));
  };
  const desabonner = D.abonner("evenements", (id) => { if (id === c.id) { if (!liste.isConnected) desabonner(); else charger(); } });
  // L'état « Dans 10 min » se tient à jour tant que la liste est affichée.
  const minuteur = setInterval(() => { if (!liste.isConnected) { clearInterval(minuteur); desabonner(); } else if (!document.hidden && !formVisible) charger(); }, 60_000);
  return charger();
}

export function ouvrirEvenements(c = D.communauteActuelle()) {
  if (!c) return;
  ouvrirModale({
    titre: `Événements · ${c.nom}`, classe: "modale-evenements",
    contenu(corps, m) {
      const zone = el("div", { classe: "zone-evenements" });
      corps.append(zone, el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() })));
      rendreEvenements(zone, c);
    },
  });
}

/** Rappel envoyé par le serveur : un petit message, et un clic ouvre la liste. */
export function initEvenements() {
  D.abonner("evenement-rappel", (d) => {
    const c = D.trouverCommunaute(d.communaute_id);
    const min = Math.max(1, Math.round((d.debut - Date.now()) / MS.min));
    toast(`📅 « ${d.titre} »${c ? ` (${c.nom})` : ""} commence dans ${min} min`, 8000);
  });
}
