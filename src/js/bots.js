// Bots : importer un bot sans lui faire confiance sur parole.
//
// Le chemin est toujours : manifeste (texte JSON) → analyse automatique par le serveur → une PERSONNE lit le rapport
// et choisit les droits → le bot n'a jamais plus que ce plafond. Rien n'est exécuté ici : un manifeste n'est que du texte.
// Le serveur refait toute l'analyse à l'approbation : ce que cet écran affiche n'est qu'un reflet, pas une autorisation.

import { el, toast, dateLongue } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, cmd, seg, phrase } from "./reseau.js";
import { ouvrirModale, confirmer } from "./modale.js";

const { PERMS } = D;
const MANIFESTE_MAX = 8 * 1024;

export const RISQUES = {
  faible: { nom: "Risque faible", aide: "Ne demande que des droits ordinaires et rien de suspect.", icone: "bouclier" },
  moyen: { nom: "Risque moyen", aide: "Il peut écrire dans les salons : relis bien ce qu'il annonce faire.", icone: "info" },
  eleve: { nom: "Risque élevé", aide: "Il demande des droits de modération ou ressemble à une arnaque. Seul un administrateur peut l'approuver.", icone: "avertissement" },
  refuse: { nom: "Refusé", aide: "Ce bot ne peut pas être ajouté ici.", icone: "interdit" },
};

const NIVEAUX = {
  bloquant: { nom: "Bloquant", icone: "interdit", ordre: 0 },
  danger: { nom: "Danger", icone: "avertissement", ordre: 1 },
  attention: { nom: "À noter", icone: "info", ordre: 2 },
  info: { nom: "Information", icone: "coche", ordre: 3 },
};

/** Noms des droits d'un manifeste, en français. `delicat` : droit de modération. */
const DROITS = {
  VOIR_SALON: { nom: "Voir les salons", aide: "Toujours accordé : sans cela il ne verrait rien." },
  ENVOYER_MESSAGES: { nom: "Envoyer des messages", aide: "Il écrit dans les salons où il a accès." },
  LIRE_HISTORIQUE: { nom: "Lire l'historique", aide: "Voir les messages d'avant son arrivée." },
  REAGIR: { nom: "Ajouter des réactions", aide: "" },
  JOINDRE_FICHIERS: { nom: "Joindre des fichiers et des images", aide: "" },
  GERER_MESSAGES: { nom: "Supprimer les messages des autres", aide: "Droit de modération.", delicat: true },
  EXCLURE: { nom: "Exclure des membres", aide: "Droit de modération.", delicat: true },
  BANNIR: { nom: "Bannir des membres", aide: "Droit de modération.", delicat: true },
  METTRE_EN_SOURDINE: { nom: "Mettre en sourdine", aide: "Droit de modération.", delicat: true },
};
const nomDroit = (d) => DROITS[d]?.nom ?? d;

const ETIQUETTES = [
  [(b) => b.type_integre, "Prêt à l'emploi", "bouclier", "Fourni avec Concord.", "pret"],
  [(b) => b.verifie && !b.type_integre, "Vérifié", "coche", "La personne qui gère ce serveur a examiné ce manifeste précis.", "verifie"],
  [(b) => b.origine === "importe" && !b.verifie, "Importé", "fichier", "Ajouté à partir d'un manifeste examiné et approuvé.", "importe"],
  [(b) => b.origine === "manuel", "Créé à la main", "crayon", "Sans plafond de droits : à n'utiliser que pour son propre programme.", "manuel"],
  [(b) => b.suspendu, "Suspendu", "interdit", "Son jeton est coupé tant qu'on ne l'a pas réactivé.", "suspendu"],
];

export function etiquettesBot(b) {
  return ETIQUETTES.filter(([ok]) => ok(b)).map(([, nom, icone, aide, cle]) =>
    el("span", { classe: "etiquette-bot", title: aide, "data-etiquette": cle }, iconeEl(icone), el("span", { texte: nom })));
}

export const badgeRisque = (risque) => {
  const r = RISQUES[risque] ?? RISQUES.refuse;
  return el("span", { classe: "badge-risque", "data-risque": risque, title: r.aide }, iconeEl(r.icone), el("span", { texte: r.nom }));
};

/* ---------- Réservé à la personne qui gère ce serveur ---------- */
let proprioInstance = null; // null : on ne sait pas encore
/** La personne qui gère ce serveur peut tenir les listes « vérifiés » et « interdits ». Le serveur répond 403 aux autres. */
export async function estGestionnaireDuServeur() {
  if (proprioInstance !== null) return proprioInstance;
  try { await api("GET", "/bots/verifies"); proprioInstance = true; } catch { proprioInstance = false; }
  return proprioInstance;
}
export const oublierGestionnaire = () => { proprioInstance = null; };

/* ---------- Petits morceaux d'écran ---------- */
const sautAuDessus = (txt) => txt.length > 14 ? `${txt.slice(0, 8)}…${txt.slice(-6)}` : txt;

function ligneConstat(c) {
  const n = NIVEAUX[c.niveau] ?? NIVEAUX.info;
  return el("li", { classe: "constat", "data-niveau": c.niveau, "data-code": c.code },
    el("span", { classe: "constat-icone", title: n.nom }, iconeEl(n.icone)),
    el("span", { classe: "constat-texte" }, el("strong", { texte: n.nom }), el("span", { texte: c.message })));
}

/**
 * Le rapport d'analyse, avec les droits à cocher et la confirmation.
 * `options.imp` : une demande déjà enregistrée (on l'approuve ou on la refuse). Sinon c'est un aperçu : on la crée puis on l'approuve.
 */
function rapport(c, analyse, { manifeste, imp = null, m, retour = null, apres }) {
  const peutAdmin = D.peut(c.mes_permissions, PERMS.ADMINISTRATEUR);
  const eleve = analyse.risque === "eleve";
  const besoinAdmin = eleve && !peutAdmin;
  const constats = [...analyse.constats].sort((a, b) => (NIVEAUX[a.niveau]?.ordre ?? 9) - (NIVEAUX[b.niveau]?.ordre ?? 9));
  const coches = new Map(analyse.droits.map((d) => [d, true]));

  const entete = el("header", { classe: "rapport-tete" },
    el("span", { classe: "avatar bot-avatar", "aria-hidden": "true" }, iconeEl("robot")),
    el("div", { classe: "rapport-id" },
      el("strong", { classe: "rapport-nom", texte: `${analyse.nom || "(sans nom)"}${analyse.version ? ` ${analyse.version}` : ""}` }),
      el("span", { classe: "doux", texte: analyse.auteur ? `par ${analyse.auteur}` : "auteur inconnu" })),
    badgeRisque(analyse.risque));
  const description = analyse.description ? el("p", { classe: "rapport-description", texte: analyse.description }) : null;
  const resume = el("p", { classe: "rapport-resume doux", "data-risque": analyse.risque, texte: (RISQUES[analyse.risque] ?? RISQUES.refuse).aide });
  const verifie = analyse.verifie ? el("p", { classe: "rapport-verifie" }, iconeEl("coche"), el("span", { texte: "Ce manifeste exact figure dans la liste des bots vérifiés de ce serveur." })) : null;

  const lstConstats = constats.length
    ? el("ul", { classe: "constats" }, ...constats.map(ligneConstat))
    : el("p", { classe: "doux", texte: "L'analyse n'a rien relevé." });

  const blocDroits = analyse.droits.length === 0 ? null : el("section", { classe: "bloc-rapport" },
    el("h4", { texte: "Droits à lui donner" }),
    el("p", { classe: "doux petit-texte", texte: "Décoche ce que tu ne veux pas. Le bot ne pourra jamais dépasser ce que tu coches, même si son programme change." }),
    el("ul", { classe: "droits-bot" }, ...analyse.droits.map((d) => {
      const info = DROITS[d] ?? { nom: d, aide: "" };
      const toujours = d === "VOIR_SALON";
      const case_ = el("input", { type: "checkbox", id: `droit-${d}`, "data-droit": d, checked: true, disabled: toujours || null });
      case_.checked = true;
      case_.addEventListener("change", () => coches.set(d, case_.checked));
      return el("li", { classe: info.delicat ? "droit-delicat" : "" },
        el("label", { for: `droit-${d}` }, case_,
          el("span", { classe: "droit-texte" }, el("strong", { texte: info.nom }), info.aide ? el("span", { classe: "doux", texte: info.aide }) : null)));
    })));

  const blocHotes = analyse.hotes.length === 0 ? null : el("section", { classe: "bloc-rapport" },
    el("h4", { texte: "Sites qu'il contacte" }),
    el("p", { classe: "doux petit-texte", texte: "Dans ses messages, il ne pourra écrire de liens que vers ces sites (et leurs sous-domaines)." }),
    el("ul", { classe: "hotes-bot" }, ...analyse.hotes.map((h) => el("li", {}, el("code", { texte: h })))));

  const empreinte = el("p", { classe: "empreinte doux petit-texte" },
    el("span", { texte: "Empreinte du manifeste : " }), el("code", { title: analyse.empreinte, texte: sautAuDessus(analyse.empreinte) }),
    el("button", { type: "button", classe: "lien-bouton", texte: "copier", onClick: async () => { try { await navigator.clipboard.writeText(analyse.empreinte); toast("Empreinte copiée"); } catch { toast(analyse.empreinte); } } }));

  /* Listes du serveur : seulement pour la personne qui le gère. */
  const listes = el("div", { classe: "rapport-listes", hidden: true });
  estGestionnaireDuServeur().then((oui) => {
    if (!oui || !listes.isConnected) return;
    listes.hidden = false;
    listes.append(
      el("span", { classe: "doux petit-texte", texte: "Tu gères ce serveur :" }),
      el("button", { type: "button", classe: "bouton petit secondaire", id: "rapport-verifier", onClick: async () => {
        if (await A.essayer(() => api("PUT", `/bots/verifies/${seg(analyse.empreinte)}`, { nom: analyse.nom, note: "" }).then(() => true))) toast("Ajouté aux bots vérifiés de ce serveur");
      } }, iconeEl("coche"), el("span", { texte: "Marquer comme vérifié" })),
      el("button", { type: "button", classe: "bouton petit secondaire danger", id: "rapport-interdire", onClick: async () => {
        const ok = await confirmer({ titre: "Interdire ce bot sur tout le serveur ?", texte: "Aucune communauté de ce serveur ne pourra plus l'ajouter, et ceux qui l'ont déjà seront suspendus.", ok: "Interdire", danger: true });
        if (ok && await A.essayer(() => api("PUT", `/bots/bloques/${seg(analyse.empreinte)}`, { nom: analyse.nom, note: "" }).then(() => true))) { toast("Bot interdit sur ce serveur"); await m.fermer(); apres?.(); }
      } }, iconeEl("interdit"), el("span", { texte: "Interdire sur ce serveur" })));
  });

  /* Décision */
  const actions = el("div", { classe: "modale-actions rapport-actions" });
  if (analyse.refuse) {
    actions.append(
      retour ? el("button", { type: "button", classe: "bouton secondaire", texte: "Retour", onClick: retour }) : null,
      el("button", { type: "button", classe: "bouton", texte: "Fermer", onClick: () => m.fermer() }));
  } else {
    const confirmation = el("input", { type: "checkbox", id: "rapport-confirmer" });
    const principal = el("button", { type: "button", classe: "bouton", id: "rapport-ajouter", disabled: true, texte: besoinAdmin ? "Envoyer aux administrateurs" : (imp ? "Approuver et ajouter" : "Ajouter le bot") });
    confirmation.addEventListener("change", () => { principal.disabled = !confirmation.checked; });
    const garder = async (enregistrer) => {
      principal.disabled = true;
      try { return await enregistrer(); } finally { principal.disabled = !confirmation.checked; }
    };
    principal.addEventListener("click", () => garder(async () => {
      let demande = imp;
      if (!demande) {
        demande = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/imports`, { manifeste }));
        if (!demande) return;
        if (besoinAdmin) { toast("Demande envoyée : un administrateur doit l'approuver"); await m.fermer(); apres?.(); return; }
      }
      const droits = [...coches].filter(([, v]) => v).map(([d]) => d);
      const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/imports/${seg(demande.id)}/approbation`, { droits, confirmation: true }));
      if (!r) { apres?.(); return; } // la demande reste en attente : on la retrouvera dans la liste
      await m.fermer();
      apres?.(r);
    }));
    actions.append(
      el("label", { classe: "rapport-confirmation", for: "rapport-confirmer" }, confirmation,
        el("span", { texte: besoinAdmin ? "J'ai lu ce rapport et je demande l'avis d'un administrateur." : "J'ai lu ce rapport et je veux ce bot dans ma communauté." })),
      el("div", { classe: "rapport-boutons" },
        retour ? el("button", { type: "button", classe: "bouton secondaire", texte: "Retour", onClick: retour }) : null,
        imp ? el("button", { type: "button", classe: "bouton secondaire danger", id: "rapport-refuser", texte: "Refuser", onClick: async () => {
          if (await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/imports/${seg(imp.id)}/refus`, {}).then(() => true))) { toast("Demande refusée"); await m.fermer(); apres?.(); }
        } }) : null,
        principal));
  }

  return el("div", { classe: "rapport", "data-risque": analyse.risque },
    entete, description, resume, verifie,
    el("section", { classe: "bloc-rapport" }, el("h4", { texte: "Ce que l'analyse a trouvé" }), lstConstats),
    blocDroits, blocHotes, empreinte, listes, actions);
}

/** Examine une demande déjà enregistrée (liste « en attente »). */
export function examinerDemande(c, imp, { montrerJeton, apres }) {
  ouvrirModale({
    titre: "Examiner une demande", classe: "modale-rapport",
    contenu(corps, m) {
      corps.append(rapport(c, imp.analyse, { imp, m, apres: (r) => { if (r?.jeton) montrerJeton(r.bot, r.jeton, "Bot ajouté"); apres?.(r); } }));
    },
  });
}

/* ---------- Importer : coller, fichier, lien ---------- */
export function ouvrirImportBot(c, { montrerJeton, apres }) {
  ouvrirModale({
    titre: "Importer un bot", classe: "modale-rapport",
    contenu(corps, m) {
      const texte = el("textarea", {
        classe: "champ manifeste", id: "manifeste-texte", rows: "11", spellcheck: "false", autocapitalize: "off", autocomplete: "off",
        "aria-label": "Manifeste du bot (JSON)", placeholder: '{\n  "schema": "concord-bot/1",\n  "nom": "meteo-bot",\n  "auteur": "Camille",\n  "version": "1.0.0",\n  "droits": ["ENVOYER_MESSAGES"]\n}',
      });
      const erreur = el("p", { classe: "erreur", id: "manifeste-erreur", role: "alert", hidden: true });
      const montrerErreur = (t) => { erreur.textContent = t ?? ""; erreur.hidden = !t; };
      const analyser = el("button", { type: "button", classe: "bouton", id: "manifeste-analyser", texte: "Analyser", disabled: true });
      const maj = () => { analyser.disabled = texte.value.trim().length === 0; montrerErreur(""); };
      texte.addEventListener("input", maj);

      /* Trois façons d'obtenir le même texte : on voit toujours exactement ce qui sera analysé. */
      const fichier = el("input", { type: "file", id: "manifeste-fichier", accept: ".json,application/json,text/plain", hidden: true });
      fichier.addEventListener("change", async () => {
        const f = fichier.files?.[0]; fichier.value = "";
        if (!f) return;
        if (f.size > MANIFESTE_MAX) { montrerErreur("Ce fichier est trop gros pour un manifeste (8 Ko au plus)."); return; }
        try { texte.value = await f.text(); maj(); } catch { montrerErreur("Impossible de lire ce fichier."); }
      });
      const adresse = el("input", { classe: "champ", id: "manifeste-lien", type: "url", inputmode: "url", placeholder: "https://exemple.fr/mon-bot.json", "aria-label": "Adresse du manifeste", autocapitalize: "off", spellcheck: "false" });
      const recuperer = el("button", { type: "button", classe: "bouton secondaire", id: "manifeste-recuperer", texte: "Récupérer" });
      recuperer.addEventListener("click", async () => {
        const url = adresse.value.trim();
        if (!url) { adresse.focus(); return; }
        recuperer.disabled = true; montrerErreur("");
        try {
          const r = await cmd("bot_manifeste_lien", { url });
          texte.value = r.manifeste; maj();
          toast("Manifeste récupéré : relis-le avant d'analyser");
        } catch (e) { montrerErreur(phrase(e)); }
        finally { recuperer.disabled = false; }
      });
      adresse.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); recuperer.click(); } });

      const source = el("div", { classe: "modale-form manifeste-source" },
        el("p", { classe: "doux", texte: "Un bot se présente avec un manifeste : un petit fichier qui dit qui l'a écrit, ce qu'il demande et quels sites il contacte. Concord l'analyse avant que tu décides, et ne lance jamais rien." }),
        el("span", { classe: "champ-etiquette", texte: "Depuis un lien (https)" }),
        el("div", { classe: "ligne-champ" }, adresse, recuperer),
        el("p", { classe: "doux petit-texte", texte: "Le fichier est téléchargé depuis ton ordinateur (8 Ko au plus, jamais vers un réseau privé), puis affiché ci-dessous pour que tu le relises." }),
        el("span", { classe: "champ-etiquette", texte: "Ou depuis un fichier" }),
        el("div", { classe: "ligne-champ" },
          el("button", { type: "button", classe: "bouton secondaire", id: "manifeste-choisir", onClick: () => fichier.click() }, iconeEl("fichier"), el("span", { texte: "Choisir un fichier .json" })), fichier),
        el("label", { classe: "champ-etiquette", for: "manifeste-texte", texte: "Ou colle le manifeste" }), texte, erreur,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), analyser));

      const montrerSource = () => { m.titre("Importer un bot"); corps.replaceChildren(source); };
      analyser.addEventListener("click", async () => {
        const manifeste = texte.value.trim();
        if (new TextEncoder().encode(manifeste).length > MANIFESTE_MAX) { montrerErreur("Ce manifeste est trop gros (8 Ko au plus)."); return; }
        analyser.disabled = true;
        const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/analyse`, { manifeste }));
        analyser.disabled = false;
        if (!r) return;
        m.titre("Rapport d'analyse");
        corps.replaceChildren(rapport(c, r, { manifeste, m, retour: montrerSource, apres: (rep) => { if (rep?.jeton) montrerJeton(rep.bot, rep.jeton, "Bot ajouté"); apres?.(rep); } }));
        corps.scrollTop = 0;
      });
      montrerSource();
    },
  });
}

/* ---------- Bots prêts à l'emploi ---------- */
const PRETS = [
  { genre: "bienvenue", nom: "Bienvenue", aide: "Accueille chaque nouvelle personne dans un salon, avec ton message." },
  { genre: "rappels", nom: "Rappels", aide: "Chacun écrit « /rappel 10m sortir le gâteau » : le bot le lui rappelle." },
];

export function ouvrirBotPret(c, { montrerJeton, apres }) {
  const deja = new Set((c.bots_prets ?? []));
  ouvrirModale({
    titre: "Bots prêts à l'emploi", classe: "modale-pret",
    contenu(corps, m) {
      const salons = D.salonsDe(c).filter((s) => s.genre === "texte");
      let choisi = PRETS[0];
      const liste = el("div", { classe: "modeles-roles", role: "group", "aria-label": "Bots prêts à l'emploi" });
      const salon = el("select", { id: "pret-salon", "aria-label": "Salon d'accueil" }, ...salons.map((s) => el("option", { value: s.id, texte: `# ${s.nom}` })));
      const message = el("textarea", { classe: "champ", id: "pret-message", rows: "3", maxlength: "300", "aria-label": "Message de bienvenue" });
      message.value = "Bienvenue {pseudo} ! 👋 Fais comme chez toi.";
      const blocBienvenue = el("div", { classe: "pret-reglages" },
        el("label", { classe: "champ-etiquette", for: "pret-salon", texte: "Salon où il écrit" }), salon,
        el("label", { classe: "champ-etiquette", for: "pret-message", texte: "Message" }), message,
        el("p", { classe: "doux petit-texte", texte: "« {pseudo} » est remplacé par le nom de la personne qui arrive." }));
      const creer = el("button", { type: "submit", classe: "bouton", id: "pret-creer", texte: "Ajouter ce bot" });
      const dessiner = () => {
        liste.replaceChildren(...PRETS.map((p) => el("button", {
          type: "button", classe: "modele-role" + (p === choisi ? " choisi" : ""), "aria-pressed": String(p === choisi), "data-pret": p.genre, disabled: deja.has(p.genre) || null,
          onClick: () => { choisi = p; dessiner(); },
        }, el("strong", { texte: p.nom + (deja.has(p.genre) ? " (déjà ajouté)" : "") }), el("span", { classe: "doux petit-texte", texte: p.aide }))));
        blocBienvenue.hidden = choisi.genre !== "bienvenue";
        creer.disabled = deja.has(choisi.genre) || (choisi.genre === "bienvenue" && salons.length === 0);
      };
      dessiner();
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("p", { classe: "doux", texte: "Des bots écrits par Concord : ils tournent dans le serveur, n'ont pas de jeton et n'ont accès à rien d'autre que ce qu'on voit ici." }),
        liste, blocBienvenue,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), creer));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        creer.disabled = true;
        const corpsReq = choisi.genre === "bienvenue" ? { genre: "bienvenue", salon_id: salon.value, message: message.value.trim() } : { genre: "rappels" };
        const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/integres`, corpsReq));
        creer.disabled = false;
        if (!r) return;
        toast(`Bot « ${r.utilisateur.pseudo} » ajouté`);
        await m.fermer();
        apres?.(r);
      });
      corps.append(form);
    },
  });
}

/* ---------- Page « Bots » de l'administration ---------- */
export async function pageBots(zone, { c, ouvrirRoles, montrerJeton, creerBot }) {
  const peutRoles = D.peut(c.mes_permissions, PERMS.GERER_ROLES);
  let bots = [], demandes = [];
  const charger = async () => {
    [bots, demandes] = await Promise.all([
      api("GET", `/communautes/${seg(c.id)}/bots`),
      api("GET", `/communautes/${seg(c.id)}/bots/imports`).catch(() => []),
    ]);
    c.bots_prets = bots.map((b) => b.type_integre).filter(Boolean);
  };
  await charger();

  const dessiner = () => {
    if (!zone.isConnected) return;
    const attente = demandes.filter((d) => d.statut === "en_attente");
    const decidees = demandes.filter((d) => d.statut !== "en_attente").slice(0, 8);
    const recharger = async () => { try { await charger(); } catch (e) { toast(phrase(e)); } dessiner(); };
    const apresAjout = (r) => { if (r) toast("Bot ajouté"); recharger(); };

    const ligneBot = (b) => el("li", { classe: "admin-ligne bot-ligne" + (b.suspendu ? " suspendu" : ""), "data-uid": b.utilisateur.id },
      el("span", { classe: "avatar bot-avatar", "aria-hidden": "true" }, iconeEl("robot")),
      el("span", { classe: "corps" },
        el("strong", {}, b.utilisateur.pseudo, ...etiquettesBot(b)),
        el("span", { classe: "doux", texte: b.description || `Ajouté le ${dateLongue(b.cree_le)}` + (b.version ? ` · version ${b.version}` : "") })),
      el("span", { classe: "actions" },
        peutRoles ? el("button", { type: "button", classe: "bouton-rond petit", title: "Rôles", "aria-label": `Rôles de ${b.utilisateur.pseudo}`, onClick: () => ouvrirRoles(b.utilisateur.id) }, iconeEl("couronne")) : null,
        b.type_integre ? null : el("button", { type: "button", classe: "bouton-rond petit", "data-action": b.suspendu ? "reactiver" : "suspendre", title: b.suspendu ? "Réactiver" : "Suspendre", "aria-label": `${b.suspendu ? "Réactiver" : "Suspendre"} ${b.utilisateur.pseudo}`, onClick: async () => {
          if (b.suspendu) {
            const ok = await confirmer({ titre: `Réactiver « ${b.utilisateur.pseudo} » ?`, texte: "Il reçoit un NOUVEAU jeton (l'ancien ne revient jamais) : son programme devra l'utiliser.", ok: "Réactiver" });
            if (!ok) return;
            const r = await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}/suspension`));
            if (r) { montrerJeton(r.bot, r.jeton, "Bot réactivé"); recharger(); }
          } else {
            const ok = await confirmer({ titre: `Suspendre « ${b.utilisateur.pseudo} » ?`, texte: "Il est déconnecté tout de suite et son jeton ne fonctionne plus. Tu peux le réactiver quand tu veux.", ok: "Suspendre", danger: true });
            if (ok && await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}/suspension`, {}).then(() => true))) { toast("Bot suspendu"); recharger(); }
          }
        } }, iconeEl(b.suspendu ? "lecture" : "pause")),
        b.type_integre ? null : el("button", { type: "button", classe: "bouton-rond petit", title: "Nouveau jeton", "aria-label": `Nouveau jeton pour ${b.utilisateur.pseudo}`, disabled: b.suspendu || null, onClick: async () => {
          const ok = await confirmer({ titre: `Nouveau jeton pour « ${b.utilisateur.pseudo} » ?`, texte: "L'ancien jeton cesse de fonctionner tout de suite : le programme du bot devra utiliser le nouveau.", ok: "Créer un nouveau jeton" });
          if (!ok) return;
          const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}/jeton`, {}));
          if (r) montrerJeton(r.bot, r.jeton, "Nouveau jeton");
        } }, iconeEl("cle")),
        el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer", "aria-label": `Supprimer ${b.utilisateur.pseudo}`, onClick: async () => {
          const ok = await confirmer({ titre: `Supprimer le bot « ${b.utilisateur.pseudo} » ?`, texte: "Il quitte la communauté et son jeton ne fonctionne plus. Ses anciens messages restent.", ok: "Supprimer", danger: true });
          if (ok && await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}`).then(() => true))) { toast("Bot supprimé"); recharger(); }
        } }, iconeEl("corbeille"))));

    const ligneDemande = (d) => el("li", { classe: "admin-ligne demande-bot", "data-import": d.id },
      el("span", { classe: "avatar bot-avatar", "aria-hidden": "true" }, iconeEl("robot")),
      el("span", { classe: "corps" },
        el("strong", {}, `${d.analyse.nom} ${d.analyse.version}`, badgeRisque(d.analyse.risque)),
        el("span", { classe: "doux", texte: `Demandé par ${d.demande_par_pseudo || "quelqu'un"} le ${dateLongue(d.cree_le)}` })),
      el("span", { classe: "actions" },
        el("button", { type: "button", classe: "bouton petit", "data-action": "examiner", texte: "Examiner", onClick: () => examinerDemande(c, d, { montrerJeton, apres: apresAjout }) })));

    zone.replaceChildren(
      el("div", { classe: "admin-entete" }, el("h3", { texte: "Bots" }),
        el("div", { classe: "admin-entete-actions" },
          el("button", { type: "button", classe: "bouton petit", id: "importer-bot", onClick: () => ouvrirImportBot(c, { montrerJeton, apres: apresAjout }) }, iconeEl("telecharger"), el("span", { texte: "Importer un bot" })),
          el("button", { type: "button", classe: "bouton petit secondaire", id: "bot-pret", onClick: () => ouvrirBotPret(c, { montrerJeton, apres: apresAjout }) }, iconeEl("etincelle"), el("span", { texte: "Prêts à l'emploi" })),
          el("button", { type: "button", classe: "bouton petit secondaire", id: "nouveau-bot", onClick: async () => { const r = await creerBot(c); if (r) recharger(); } }, iconeEl("plus"), el("span", { texte: "Créer le mien" })))),
      el("p", { classe: "doux", texte: "Un bot est un compte automatique. Pour en ajouter un écrit par quelqu'un d'autre, importe son manifeste : Concord l'analyse (droits, sites contactés, signes d'arnaque) et c'est toi qui décides. Un bot importé ne dépasse jamais les droits que tu as cochés." }),
      attente.length ? el("section", { classe: "bloc-admin", id: "demandes-bots" }, el("h4", { texte: `Demandes en attente (${attente.length})` }), el("ul", { classe: "admin-liste" }, ...attente.map(ligneDemande))) : null,
      el("section", { classe: "bloc-admin" },
        bots.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucun bot pour l'instant." }) : el("ul", { classe: "admin-liste", id: "liste-bots" }, ...bots.map(ligneBot))),
      decidees.length ? el("details", { classe: "bloc-admin historique-bots" }, el("summary", { texte: "Demandes déjà traitées" }),
        el("ul", { classe: "admin-liste" }, ...decidees.map((d) => el("li", { classe: "admin-ligne" },
          el("span", { classe: "corps" }, el("strong", { texte: `${d.analyse.nom} ${d.analyse.version}` }),
            el("span", { classe: "doux", texte: `${d.statut === "approuve" ? "Approuvé" : "Refusé"}${d.decide_le ? ` le ${dateLongue(d.decide_le)}` : ""}` })))))) : null,
      el("section", { classe: "bloc-admin listes-serveur", id: "listes-serveur", hidden: true }));

    estGestionnaireDuServeur().then((oui) => { if (oui && zone.isConnected) listesServeur(zone.querySelector("#listes-serveur")); });
  };

  dessiner();
  // Quelqu'un a décidé d'une demande ou suspendu un bot : la liste suit.
  const f = D.abonner("bots", (id) => { if (!zone.isConnected) { f(); return; } if (id === c.id) charger().then(dessiner).catch(() => {}); });
}

/* ---------- Listes du serveur (vérifiés / interdits) ---------- */
async function listesServeur(zone) {
  if (!zone) return;
  zone.hidden = false;
  const dessiner = async () => {
    let verifies = [], bloques = [];
    try { [verifies, bloques] = await Promise.all([api("GET", "/bots/verifies"), api("GET", "/bots/bloques")]); } catch { zone.hidden = true; return; }
    const bloc = (titre, aide, liste, chemin, vide) => el("div", { classe: "liste-serveur" },
      el("h4", { texte: titre }), el("p", { classe: "doux petit-texte", texte: aide }),
      liste.length === 0 ? el("p", { classe: "doux petit-texte", texte: vide })
        : el("ul", { classe: "admin-liste" }, ...liste.map((e) => el("li", { classe: "admin-ligne", "data-empreinte": e.empreinte },
          el("span", { classe: "corps" }, el("strong", { texte: e.nom || "(sans nom)" }), el("span", { classe: "doux", title: e.empreinte, texte: `${sautAuDessus(e.empreinte)} · ${dateLongue(e.ajoute_le)}` })),
          el("span", { classe: "actions" }, el("button", { type: "button", classe: "bouton-rond petit", title: "Retirer de la liste", "aria-label": `Retirer ${e.nom || e.empreinte} de la liste`, onClick: async () => {
            if (await A.essayer(() => api("DELETE", `${chemin}/${seg(e.empreinte)}`).then(() => true))) dessiner();
          } }, iconeEl("croix")))))));
    zone.replaceChildren(
      el("h4", { texte: "Réservé à la personne qui gère ce serveur" }),
      bloc("Bots vérifiés", "Tu as examiné ce manifeste exact : il porte l'étiquette « Vérifié » dans toutes les communautés.", verifies, "/bots/verifies", "Aucun pour l'instant. Depuis le rapport d'un bot, « Marquer comme vérifié »."),
      bloc("Bots interdits", "Ces manifestes ne peuvent plus être ajoutés nulle part sur ce serveur, et ceux qui sont déjà là sont suspendus.", bloques, "/bots/bloques", "Aucun."));
  };
  await dessiner();
}
