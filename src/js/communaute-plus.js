// Pages d'administration ajoutées en 0.5.0 (rôles automatiques, accueil, tableau de bord, émojis)
// et la question d'accueil posée aux nouvelles personnes.
// Le serveur vérifie tous les droits ; ici on montre ce qu'on a le droit de faire et les erreurs en clair.

import { el, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg, phrase } from "./reseau.js";
import { ouvrirModale, confirmer } from "./modale.js";
import { chargerEmojis, listeEmojis, imageEmoji, preparerEmoji, envoyerEmoji, oublierEmojis, NOM_EMOJI } from "./emojis.js";

const { etat, PERMS } = D;

/* =========================================================
   Rôles automatiques
   ========================================================= */
const GENRES_REGLE = [
  ["anciennete_jours", "Après un certain temps dans la communauté", "jours", 30, (n) => `après ${n} jour${n > 1 ? "s" : ""} dans la communauté`],
  ["messages", "Après un certain nombre de messages", "messages", 50, (n) => `après ${n} message${n > 1 ? "s" : ""} écrits`],
  ["nouveau_jours", "Pour les nouveaux, pendant leurs premiers jours", "jours", 7, (n) => `pendant les ${n} premier${n > 1 ? "s" : ""} jour${n > 1 ? "s" : ""}`],
];
const REGLES_MAX = 10;

export async function pageReglesRoles(zone, { c }) {
  const roles = c.roles.filter((r) => !r.defaut);
  const nomRole = (id) => c.roles.find((r) => r.id === id)?.nom ?? "(rôle supprimé)";
  const liste = el("div", { classe: "regles-liste" });
  const dessiner = async () => {
    const regles = await api("GET", `/communautes/${seg(c.id)}/regles-roles`);
    liste.replaceChildren(...(regles.length === 0
      ? [el("p", { classe: "etat-vide", texte: "Aucune règle pour l'instant. Exemple : « Ancien » après 30 jours." })]
      : regles.map((r) => {
          const g = GENRES_REGLE.find(([id]) => id === r.genre);
          return el("div", { classe: "regle", "data-regle": r.id },
            iconeEl("couronne"),
            el("span", { classe: "regle-texte" }, "Le rôle ", el("strong", { texte: nomRole(r.role_id) }), ` est donné ${g ? g[4](r.seuil) : `(${r.genre} ${r.seuil})`}`),
            el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer cette règle", "aria-label": "Supprimer cette règle", onClick: async () => {
              const ok = await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/regles-roles/${seg(r.id)}`).then(() => true));
              if (ok) dessiner();
            } }, iconeEl("corbeille")));
        })));
    ajout.hidden = regles.length >= REGLES_MAX || roles.length === 0;
    plein.hidden = regles.length < REGLES_MAX;
    appliquer.hidden = regles.length === 0;
  };

  const role = el("select", { id: "regle-role", "aria-label": "Rôle à donner" }, ...roles.map((r) => el("option", { value: r.id, texte: r.nom })));
  const genre = el("select", { id: "regle-genre", "aria-label": "Quand le donner" }, ...GENRES_REGLE.map(([id, t]) => el("option", { value: id, texte: t })));
  const seuil = el("input", { classe: "champ", id: "regle-seuil", type: "number", min: "1", max: "3650", value: "30", "aria-label": "Valeur" });
  const unite = el("span", { classe: "doux", id: "regle-unite", texte: "jours" });
  genre.addEventListener("change", () => {
    const g = GENRES_REGLE.find(([id]) => id === genre.value);
    unite.textContent = g[2];
    seuil.value = String(g[3]);
    seuil.max = genre.value === "messages" ? "100000" : "3650";
  });
  const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
  const ajout = el("form", { classe: "modale-form regle-form", autocomplete: "off" },
    el("h5", { texte: "Ajouter une règle" }),
    el("label", { classe: "champ-etiquette", for: "regle-role", texte: "Rôle à donner" }), role,
    el("label", { classe: "champ-etiquette", for: "regle-genre", texte: "Quand ?" }), genre,
    el("div", { classe: "ligne-champ" }, seuil, unite), erreur,
    el("div", { classe: "modale-actions" }, el("button", { type: "submit", classe: "bouton", id: "regle-ajouter", texte: "Ajouter la règle" })));
  ajout.addEventListener("submit", async (e) => {
    e.preventDefault();
    erreur.hidden = true;
    try {
      await api("POST", `/communautes/${seg(c.id)}/regles-roles`, { role_id: role.value, genre: genre.value, seuil: Number(seuil.value) });
      toast("Règle ajoutée");
      dessiner();
    } catch (err) { erreur.textContent = phrase(err); erreur.hidden = false; }
  });
  const plein = el("p", { classe: "doux petit-texte", texte: `Tu as atteint les ${REGLES_MAX} règles permises.`, hidden: true });
  const appliquer = el("button", { type: "button", classe: "bouton secondaire", id: "regles-appliquer", texte: "Appliquer maintenant à tout le monde", onClick: async () => {
    const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/regles-roles/application`, {}));
    if (r) toast("Règles appliquées");
  } });

  zone.replaceChildren(
    el("header", { classe: "admin-entete" }, el("h3", { texte: "Rôles automatiques" })),
    el("p", { classe: "doux", texte: "Un rôle qui se donne tout seul : « Ancien » après 30 jours, « Actif » après 50 messages, « Nouveau » pendant la première semaine. Retiré à la main, il revient." }),
    el("p", { classe: "doux petit-texte", texte: "Par sécurité, un rôle automatique ne peut avoir aucun droit de modération ou d'administration : écrire 50 messages ne doit pas suffire à devenir modérateur." }),
    roles.length === 0 ? el("p", { classe: "etat-vide", texte: "Crée d'abord un rôle (onglet Rôles), sans droit de modération." }) : null,
    liste, plein, ajout, appliquer);
  await dessiner();
}

/* =========================================================
   Accueil guidé : réglage
   ========================================================= */
const ACCUEIL_CHOIX_MAX = 6;

export async function pageAccueil(zone, { c }) {
  const a = await api("GET", `/communautes/${seg(c.id)}/accueil`);
  const roles = c.roles.filter((r) => !r.defaut);
  const question = el("input", { classe: "champ", id: "accueil-question", type: "text", maxlength: "120", placeholder: "Ex : Que viens-tu faire ici ?", "aria-label": "Question posée aux nouvelles personnes", value: a.question ?? "" });
  const choix = el("div", { classe: "accueil-choix" });
  const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
  const ajouterChoix = (libelle = "", roleId = "") => {
    if (choix.children.length >= ACCUEIL_CHOIX_MAX) return;
    const i = choix.children.length + 1;
    const l = el("input", { classe: "champ", type: "text", maxlength: "60", placeholder: `Choix ${i}`, "aria-label": `Choix ${i}`, "data-libelle": "" });
    l.value = libelle;
    const r = el("select", { "aria-label": `Rôle donné pour le choix ${i}`, "data-role": "" },
      el("option", { value: "", texte: "Aucun rôle" }), ...roles.map((x) => el("option", { value: x.id, texte: x.nom })));
    r.value = roleId ?? "";
    const ligne = el("div", { classe: "accueil-ligne" }, l, r,
      el("button", { type: "button", classe: "bouton-rond petit", title: "Retirer ce choix", "aria-label": "Retirer ce choix", onClick: () => { ligne.remove(); maj(); } }, iconeEl("croix")));
    choix.append(ligne);
    maj();
  };
  const bAjout = el("button", { type: "button", classe: "bouton secondaire petit", id: "accueil-ajouter-choix", onClick: () => ajouterChoix() }, iconeEl("plus"), el("span", { texte: "Ajouter un choix" }));
  const maj = () => { bAjout.hidden = choix.children.length >= ACCUEIL_CHOIX_MAX; };
  for (const x of a.choix) ajouterChoix(x.libelle, x.role_id);
  if (a.choix.length === 0) { ajouterChoix(); ajouterChoix(); }

  const form = el("form", { classe: "modale-form", autocomplete: "off" },
    el("label", { classe: "champ-etiquette", for: "accueil-question", texte: "Question" }), question,
    el("span", { classe: "champ-etiquette", texte: `Choix (jusqu'à ${ACCUEIL_CHOIX_MAX}) et rôle donné` }), choix, bAjout, erreur,
    el("div", { classe: "modale-actions" },
      el("button", { type: "submit", classe: "bouton", id: "accueil-enregistrer", texte: "Enregistrer" })));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    erreur.hidden = true;
    const lignes = [...choix.children].map((l) => ({ libelle: l.querySelector("[data-libelle]").value.trim(), role_id: l.querySelector("[data-role]").value || null })).filter((x) => x.libelle);
    const q = question.value.trim();
    if (q && lignes.length < 2) { erreur.textContent = "Il faut au moins deux choix (ou vide la question pour désactiver l'accueil)."; erreur.hidden = false; return; }
    try {
      await api("PUT", `/communautes/${seg(c.id)}/accueil`, { question: q, choix: q ? lignes : [] });
      toast(q ? "Accueil enregistré" : "Accueil désactivé");
    } catch (err) { erreur.textContent = phrase(err); erreur.hidden = false; }
  });
  zone.replaceChildren(
    el("header", { classe: "admin-entete" }, el("h3", { texte: "Accueil des nouvelles personnes" })),
    el("p", { classe: "doux", texte: "À leur arrivée, on pose une question : leur choix leur donne un rôle (et ouvre les salons réservés à ce rôle). Elles peuvent aussi passer. Laisse la question vide pour ne rien demander." }),
    el("p", { classe: "doux petit-texte", texte: "Les rôles proposés ici ne peuvent avoir aucun droit de modération ou d'administration." }),
    form);
}

/* ---------- Accueil guidé : la question vue par la personne qui arrive ---------- */
const demandes = new Set(); // communautés déjà proposées pendant cette session

async function proposerAccueil() {
  const c = D.communauteActuelle();
  if (!c || etat.vue !== "communaute" || demandes.has(c.id)) return;
  if (c.regles && !c.regles_acceptees) return; // d'abord les règles
  demandes.add(c.id);
  let a;
  try { a = await api("GET", `/communautes/${seg(c.id)}/accueil`); } catch { return; }
  if (!a.question || a.fait || a.choix.length === 0) return;
  ouvrirModale({
    titre: `Bienvenue sur ${c.nom}`, classe: "modale-accueil",
    contenu(corps, m) {
      const repondre = async (id) => {
        const ok = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/accueil/reponse`, { choix_id: id }).then(() => true));
        if (ok) { if (id) toast("C'est noté, bienvenue !"); m.fermer(); }
      };
      corps.append(
        el("p", { classe: "accueil-question", texte: a.question }),
        el("div", { classe: "accueil-boutons", role: "group", "aria-label": a.question },
          ...a.choix.map((x) => el("button", { type: "button", classe: "bouton secondaire gros", "data-choix": x.id, texte: x.libelle, onClick: (e) => { e.currentTarget.disabled = true; repondre(x.id); } }))),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", id: "accueil-passer", texte: "Passer", onClick: () => repondre(null) })));
    },
  });
}

/* =========================================================
   Tableau de bord
   ========================================================= */
const nombre = (n) => new Intl.NumberFormat("fr-FR").format(n);

export async function pageStats(zone, { c, aller }) {
  const s = await api("GET", `/communautes/${seg(c.id)}/stats`);
  const jours = s.jours;
  const max = Math.max(1, ...jours.map((j) => j.messages));
  const jourCourt = (ts) => new Intl.DateTimeFormat("fr-FR", { weekday: "short", day: "numeric", timeZone: "UTC" }).format(new Date(ts));
  const carte = (valeur, titre, aide) => el("div", { classe: "stat" }, el("strong", { classe: "stat-valeur", texte: nombre(valeur) }), el("span", { classe: "stat-titre", texte: titre }), aide ? el("span", { classe: "doux petit-texte", texte: aide }) : null);
  const maxSalon = Math.max(1, ...s.salons.map((x) => x.messages));
  const alertes = [
    s.signalements_ouverts ? ["drapeau", `${s.signalements_ouverts} signalement${s.signalements_ouverts > 1 ? "s" : ""} à traiter`, "signalements"] : null,
    s.bots_en_attente ? ["robot", `${s.bots_en_attente} bot${s.bots_en_attente > 1 ? "s" : ""} en attente d'approbation`, "bots"] : null,
    s.evenements_a_venir ? ["calendrier", `${s.evenements_a_venir} événement${s.evenements_a_venir > 1 ? "s" : ""} à venir`, "evenements"] : null,
  ].filter(Boolean);
  zone.replaceChildren(
    el("header", { classe: "admin-entete" }, el("h3", { texte: "Tableau de bord" })),
    el("div", { classe: "stats-cartes" },
      carte(s.membres, "Membres"), carte(s.actifs_7j, "Actifs", "ont écrit ces 7 jours"), carte(s.nouveaux_7j, "Nouveaux", "ces 7 jours"), carte(s.messages_7j, "Messages", "ces 7 jours")),
    alertes.length ? el("div", { classe: "stats-alertes" }, ...alertes.map(([ico, t, page]) => el("button", { type: "button", classe: "stat-alerte", onClick: () => aller(page) }, iconeEl(ico), el("span", { texte: t })))) : null,
    el("section", { classe: "bloc" }, el("h4", { texte: `Messages par jour (${jours.length} derniers jours)` }),
      el("div", { classe: "graphique", role: "img", "aria-label": `Messages par jour : ${jours.map((j) => `${jourCourt(j.jour)} ${j.messages}`).join(", ")}` },
        ...jours.map((j) => el("div", { classe: "graphique-col", title: `${jourCourt(j.jour)} : ${j.messages} message${j.messages > 1 ? "s" : ""}, ${j.nouveaux} nouveau${j.nouveaux > 1 ? "x" : ""}` },
          el("span", { classe: "graphique-valeur", texte: j.messages ? String(j.messages) : "" }),
          el("span", { classe: "graphique-barre", vars: { "--h": `${Math.round((j.messages / max) * 100)}%` } }),
          el("span", { classe: "graphique-jour", texte: jourCourt(j.jour).replace(/\.$/, "") }))))),
    el("section", { classe: "bloc" }, el("h4", { texte: "Salons les plus actifs (7 jours)" }),
      s.salons.length === 0 ? el("p", { classe: "doux", texte: "Aucun message cette semaine." })
        : el("div", { classe: "classement" }, ...s.salons.map((x) => el("div", { classe: "classement-ligne" },
            el("span", { classe: "classement-nom", texte: `# ${x.nom}` }),
            el("span", { classe: "classement-barre" }, el("span", { vars: { "--p": `${Math.round((x.messages / maxSalon) * 100)}%` } })),
            el("span", { classe: "classement-nb", texte: nombre(x.messages) }))))),
    el("p", { classe: "doux petit-texte", texte: `${s.bots} bot${s.bots > 1 ? "s" : ""} dans la communauté. Ces chiffres ne comptent que des totaux : aucun contenu de message n'est lu.` }));
}

/* =========================================================
   Émojis personnalisés : gestion
   ========================================================= */
export async function pageEmojis(zone, { c }) {
  const max = 50;
  const grille = el("div", { classe: "emojis-grille" });
  const dessiner = async () => {
    const liste = await chargerEmojis(c.id, { force: true });
    grille.replaceChildren(...(liste.length === 0 ? [el("p", { classe: "etat-vide", texte: "Aucun émoji pour l'instant." })] : liste.map((e) =>
      el("div", { classe: "emoji-carte", "data-emoji": e.nom },
        imageEmoji(c.id, e),
        el("code", { texte: `:${e.nom}:` }),
        el("button", { type: "button", classe: "bouton-rond petit", title: `Supprimer :${e.nom}:`, "aria-label": `Supprimer l'émoji ${e.nom}`, onClick: async () => {
          const ok = await confirmer({ titre: "Supprimer cet émoji ?", texte: `:${e.nom}: ne s'affichera plus comme une image dans les anciens messages.`, ok: "Supprimer", danger: true });
          if (!ok) return;
          const r = await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/emojis/${seg(e.id)}`).then(() => true));
          if (r) dessiner();
        } }, iconeEl("corbeille"))))));
    ajout.hidden = liste.length >= max;
    compte.textContent = `${liste.length} sur ${max}`;
  };
  const compte = el("span", { classe: "doux petit-texte" });
  const nom = el("input", { classe: "champ", id: "emoji-nom", type: "text", maxlength: "24", placeholder: "nom_de_l_emoji", "aria-label": "Nom de l'émoji (minuscules, chiffres, _)", autocapitalize: "off", spellcheck: "false" });
  const fichier = el("input", { type: "file", id: "emoji-fichier", accept: "image/png,image/jpeg,image/gif,image/webp", hidden: true });
  const choisi = el("span", { classe: "doux petit-texte", id: "emoji-choisi", texte: "Aucune image choisie" });
  const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
  let blob = null;
  fichier.addEventListener("change", async () => {
    erreur.hidden = true;
    const f = fichier.files?.[0];
    if (!f) return;
    try {
      blob = await preparerEmoji(f);
      choisi.textContent = `${f.name} · prêt (${Math.max(1, Math.round(blob.size / 1024))} Ko)`;
      if (!nom.value) nom.value = f.name.replace(/\.[^.]+$/, "").toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 24);
    } catch (e) { blob = null; erreur.textContent = e.message; erreur.hidden = false; choisi.textContent = "Aucune image choisie"; }
  });
  const ajout = el("form", { classe: "modale-form emoji-form", autocomplete: "off" },
    el("h5", { texte: "Ajouter un émoji" }),
    el("div", { classe: "ligne-champ" },
      el("button", { type: "button", classe: "bouton secondaire", id: "emoji-choisir", onClick: () => fichier.click() }, iconeEl("image"), el("span", { texte: "Choisir une image" })), choisi),
    fichier,
    el("label", { classe: "champ-etiquette", for: "emoji-nom", texte: "Nom (ce qu'on écrit entre deux « : »)" }), nom,
    erreur,
    el("div", { classe: "modale-actions" }, el("button", { type: "submit", classe: "bouton", id: "emoji-ajouter", texte: "Ajouter" })));
  ajout.addEventListener("submit", async (e) => {
    e.preventDefault();
    erreur.hidden = true;
    const echec = (t) => { erreur.textContent = t; erreur.hidden = false; };
    if (!blob) return echec("Choisis d'abord une image.");
    if (!NOM_EMOJI.test(nom.value)) return echec("Le nom : 2 à 24 minuscules, chiffres ou « _ ».");
    try {
      await envoyerEmoji(c.id, nom.value, blob);
      toast(`:${nom.value}: ajouté`);
      blob = null; fichier.value = ""; nom.value = ""; choisi.textContent = "Aucune image choisie";
      dessiner();
    } catch (err) { echec(phrase(err)); }
  });
  zone.replaceChildren(
    el("header", { classe: "admin-entete" }, el("h3", { texte: "Émojis" }), compte),
    el("p", { classe: "doux", texte: "Des images à toi, utilisables dans tous les salons de la communauté : on écrit :nom: dans un message." }),
    grille, ajout);
  await dessiner();
}

/* =========================================================
   Choisir un émoji en écrivant
   ========================================================= */
export function ouvrirChoixEmoji(c, inserer) {
  ouvrirModale({
    titre: "Émojis de la communauté", classe: "modale-plus",
    contenu(corps, m) {
      const grille = el("div", { classe: "emojis-grille choix" });
      corps.append(grille, el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() })));
      chargerEmojis(c.id).then(() => {
        const l = listeEmojis(c.id);
        grille.replaceChildren(...(l.length === 0 ? [el("p", { classe: "doux", texte: "Cette communauté n'a pas encore d'émoji." })] : l.map((e) =>
          el("button", { type: "button", classe: "emoji-carte choix", title: `:${e.nom}:`, "aria-label": `Insérer :${e.nom}:`, onClick: () => { inserer(`:${e.nom}:`); m.fermer(); } }, imageEmoji(c.id, e), el("code", { texte: `:${e.nom}:` })))));
      });
    },
  });
}

/* =========================================================
   Démarrage
   ========================================================= */
export function initCommunautePlus() {
  let precedente = null;
  const quandCommunaute = () => {
    const c = D.communauteActuelle();
    if (!c || etat.vue !== "communaute") return;
    if (c.id !== precedente) { precedente = c.id; chargerEmojis(c.id, { force: true }); }
    proposerAccueil();
  };
  D.abonner("communautes", quandCommunaute);
  D.abonner("salon", quandCommunaute);
  D.abonner("tout", () => { precedente = null; demandes.clear(); oublierEmojis(); });
}
