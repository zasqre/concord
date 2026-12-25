// Administration d'une communauté : réglages, salons, rôles, membres, bannissements, invitations, journal.
// Le serveur vérifie TOUT (droits, hiérarchie des rôles) ; ici on n'affiche que ce qu'on a le droit de faire,
// et on montre clairement l'erreur si le serveur refuse.

import { $, el, avatar, toast, heureDe, dateLongue, jourRelatif } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg, phrase } from "./reseau.js";
import { ouvrirModale, confirmer, demander } from "./modale.js";
import { pageSignalements, peutModerer, nbOuverts } from "./signalements.js";
import { crochets } from "./chat.js";
import { ouvrirInviter, pageInvitations } from "./invitations.js";
import { selecteurCouleur } from "./couleur.js";
import { choisirImage, reduireImage, envoyerImage, retirerImage, habillerIcone, LIMITES_IMAGES } from "./images.js";

const { etat, PERMS } = D;
const PERM_ADMIN = PERMS.GERER_COMMUNAUTE | PERMS.GERER_ROLES | PERMS.GERER_SALONS | PERMS.EXCLURE | PERMS.BANNIR | PERMS.METTRE_EN_SOURDINE | PERMS.VOIR_JOURNAL | PERMS.CREER_INVITATION | PERMS.GERER_BOTS;

/** [bit, nom, aide, délicate ?, groupe] : tout ce qu'un rôle peut permettre. */
export const LISTE_PERMS = [
  [PERMS.VOIR_SALON, "Voir les salons", "Voir qu'ils existent et y entrer.", false, "Texte et fichiers"],
  [PERMS.LIRE_HISTORIQUE, "Lire l'historique", "Voir les messages d'avant son arrivée.", false, "Texte et fichiers"],
  [PERMS.ENVOYER_MESSAGES, "Envoyer des messages", "", false, "Texte et fichiers"],
  [PERMS.REAGIR, "Ajouter des réactions", "", false, "Texte et fichiers"],
  [PERMS.JOINDRE_FICHIERS, "Joindre des fichiers et des images", "", false, "Texte et fichiers"],
  [PERMS.GERER_MESSAGES, "Gérer les messages", "Supprimer les messages des autres.", true, "Texte et fichiers"],
  [PERMS.CONNEXION_VOCALE, "Rejoindre les salons vocaux", "", false, "Vocal et vidéo"],
  [PERMS.PARLER, "Parler", "Sinon, on écoute seulement.", false, "Vocal et vidéo"],
  [PERMS.VIDEO, "Activer la caméra", "", false, "Vocal et vidéo"],
  [PERMS.PARTAGE_ECRAN, "Partager son écran", "", false, "Vocal et vidéo"],
  [PERMS.COUPER_AUTRES, "Couper le micro des autres", "Dans un salon vocal.", true, "Vocal et vidéo"],
  [PERMS.CREER_INVITATION, "Inviter des personnes", "Créer des codes et inviter quelqu'un.", false, "Membres"],
  [PERMS.CHANGER_SURNOM, "Changer son surnom", "Son propre surnom, dans cette communauté.", false, "Membres"],
  [PERMS.EXCLURE, "Exclure des membres", "", true, "Membres"],
  [PERMS.BANNIR, "Bannir des membres", "", true, "Membres"],
  [PERMS.METTRE_EN_SOURDINE, "Mettre en sourdine", "Empêcher quelqu'un d'écrire un moment.", true, "Membres"],
  [PERMS.GERER_SALONS, "Gérer les salons", "Créer, renommer, supprimer, régler les droits.", true, "Communauté"],
  [PERMS.GERER_ROLES, "Gérer les rôles", "Créer des rôles et les donner.", true, "Communauté"],
  [PERMS.GERER_BOTS, "Gérer les bots", "Ajouter, retirer, renouveler le jeton.", true, "Communauté"],
  [PERMS.GERER_COMMUNAUTE, "Gérer la communauté", "La renommer, changer l'icône, la description et les règles.", true, "Communauté"],
  [PERMS.VOIR_JOURNAL, "Voir le journal", "Qui a fait quoi.", false, "Communauté"],
  [PERMS.ADMINISTRATEUR, "Administrateur", "Tous les droits, et ignore les réglages des salons.", true, "Communauté"],
];

/** Des rôles tout prêts : on part d'un modèle, puis on ajuste. (Les droits s'additionnent : un rôle ne peut qu'ajouter.) */
const MODELES_ROLES = [
  { id: "vide", nom: "Rôle vide", couleur: "", aide: "Tu choisis tout toi-même.", perms: 0 },
  { id: "moderateur", nom: "Modérateur", couleur: "#3b73b9", aide: "Supprime les messages, met en sourdine, exclut.", perms: PERMS.GERER_MESSAGES | PERMS.COUPER_AUTRES | PERMS.EXCLURE | PERMS.METTRE_EN_SOURDINE | PERMS.VOIR_JOURNAL },
  { id: "animateur", nom: "Animateur", couleur: "#d9822b", aide: "Fait vivre les salons et accueille les nouveaux.", perms: PERMS.GERER_MESSAGES | PERMS.COUPER_AUTRES | PERMS.GERER_SALONS },
  { id: "bots", nom: "Responsable des bots", couleur: "#7b5ea7", aide: "Ajoute et retire les bots.", perms: PERMS.GERER_BOTS },
  { id: "confiance", nom: "Membre de confiance", couleur: "#4f8a55", aide: "Peut inviter du monde et un peu modérer.", perms: PERMS.CREER_INVITATION | PERMS.METTRE_EN_SOURDINE },
];

const comm = () => D.communauteActuelle();
const proprio = (c = comm()) => c?.proprietaire_id === etat.moi.id;

/* =========================================================
   Sanctions (aussi utilisées par la carte d'un membre)
   ========================================================= */
export async function moderer(action, c, userId) {
  const nom = D.pseudoDe(userId);
  const base = `/communautes/${c.id}/membres/${userId}`;
  if (action === "surnom") {
    const actuel = D.membreDe(userId, c)?.surnom ?? "";
    const v = await demander({ titre: `Surnom de ${nom}`, texte: "Visible seulement dans cette communauté. Laisse vide pour l'enlever.", valeur: actuel, ok: "Enregistrer", maxlength: 32, etiquette: "Surnom", autoriserVide: true });
    if (v === null) return;
    await A.essayer(() => api("PATCH", base, { surnom: v.trim() }).then(() => toast("Surnom enregistré")));
  } else if (action === "sourdine") {
    await ouvrirSourdine(c, userId);
  } else if (action === "exclure") {
    const raison = await demander({ titre: `Exclure ${nom} ?`, texte: "Cette personne sera retirée de la communauté, mais pourra revenir avec une invitation.", etiquette: "Raison (optionnelle)", ok: "Exclure", maxlength: 200, autoriserVide: true });
    if (raison === null) return;
    await A.essayer(() => api("POST", `${base}/exclusion`, { raison: raison.trim() }).then(() => toast(`${nom} a été exclu`)));
  } else if (action === "bannir") {
    await ouvrirBannissement(c, userId);
  }
}

function ouvrirSourdine(c, userId) {
  const nom = D.pseudoDe(userId);
  const membre = D.membreDe(userId, c);
  const deja = membre?.sourdine_jusqua && membre.sourdine_jusqua > Date.now();
  return new Promise((ok) => ouvrirModale({
    titre: deja ? `${nom} est en sourdine` : `Mettre ${nom} en sourdine`, classe: "petite", surFermeture: ok,
    contenu(corps, m) {
      const duree = el("select", { classe: "champ", "aria-label": "Durée" },
        ...[["300", "5 minutes"], ["3600", "1 heure"], ["86400", "1 jour"], ["604800", "7 jours"], ["2419200", "28 jours"]].map(([v, t]) => el("option", { value: v, texte: t })));
      const raison = el("input", { classe: "champ", type: "text", maxlength: "200", placeholder: "Raison (optionnelle)", "aria-label": "Raison" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        deja ? el("p", { classe: "modale-texte", texte: `En sourdine jusqu'au ${dateLongue(membre.sourdine_jusqua)} à ${heureDe(membre.sourdine_jusqua)}.` })
             : el("p", { classe: "modale-texte", texte: "Pendant ce temps, la personne ne peut plus écrire ni réagir." }),
        el("label", { classe: "champ-etiquette", texte: "Durée" }), duree, raison,
        el("div", { classe: "modale-actions" },
          deja ? el("button", { type: "button", classe: "bouton secondaire", texte: "Lever la sourdine", onClick: async () => {
            await A.essayer(() => api("DELETE", `/communautes/${c.id}/membres/${userId}/sourdine`).then(() => toast("Sourdine levée")));
            m.fermer();
          } }) : null,
          el("button", { type: "submit", classe: "bouton", texte: deja ? "Changer la durée" : "Mettre en sourdine" })));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        await A.essayer(() => api("PUT", `/communautes/${c.id}/membres/${userId}/sourdine`, { duree_s: Number(duree.value), raison: raison.value.trim() }).then(() => toast(`${nom} est en sourdine`)));
        m.fermer();
      });
      corps.append(form);
    },
  }));
}

function ouvrirBannissement(c, userId) {
  const nom = D.pseudoDe(userId);
  return new Promise((ok) => ouvrirModale({
    titre: `Bannir ${nom} ?`, classe: "petite", surFermeture: ok,
    contenu(corps, m) {
      const raison = el("input", { classe: "champ", type: "text", maxlength: "200", placeholder: "Raison (optionnelle)", "aria-label": "Raison" });
      const jours = el("select", { classe: "champ", "aria-label": "Messages à effacer" },
        ...[["0", "Ne pas effacer ses messages"], ["1", "Effacer le dernier jour de messages"], ["7", "Effacer les 7 derniers jours"]].map(([v, t]) => el("option", { value: v, texte: t })));
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("p", { classe: "modale-texte", texte: "Cette personne est retirée et ne peut plus rejoindre, même avec une invitation, jusqu'à ce que tu la débannisses." }),
        raison, jours,
        el("div", { classe: "modale-actions" },
          el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }),
          el("button", { type: "submit", classe: "bouton danger-plein", texte: "Bannir" })));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        await A.essayer(() => api("PUT", `/communautes/${c.id}/bannis/${userId}`, { raison: raison.value.trim(), effacer_messages_jours: Number(jours.value) }).then(() => toast(`${nom} est banni`)));
        m.fermer();
      });
      corps.append(form);
    },
  }));
}

/** Donner ou retirer des rôles à quelqu'un (chaque case agit tout de suite). */
export function ouvrirRolesMembre(c, userId) {
  ouvrirModale({
    titre: `Rôles de ${D.pseudoDe(userId)}`, classe: "petite",
    contenu(corps) {
      const rendre = () => {
        const membre = D.membreDe(userId, c);
        const roles = c.roles.filter((r) => !r.defaut);
        corps.replaceChildren(
          roles.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucun rôle n'existe encore. Crée-en dans les paramètres de la communauté." })
            : el("div", {}, ...roles.map((r) => {
              const case_ = el("input", { type: "checkbox", id: `rm-${r.id}` });
              case_.checked = membre?.roles.includes(r.id) ?? false;
              case_.addEventListener("change", async () => {
                case_.disabled = true;
                const ok = await A.essayer(() => api(case_.checked ? "PUT" : "DELETE", `/communautes/${c.id}/membres/${userId}/roles/${r.id}`, case_.checked ? {} : null).then(() => true));
                if (ok) {
                  const m = D.membreDe(userId, c);
                  if (m) m.roles = case_.checked ? [...new Set([...m.roles, r.id])] : m.roles.filter((x) => x !== r.id);
                  D.notifier("membres", c.id);
                } else case_.checked = !case_.checked;
                case_.disabled = false;
              });
              return el("label", { classe: "case-ligne", for: case_.id }, case_, el("span", { classe: "etiquette-role", vars: { "--rc": r.couleur || "var(--texte-faible)" } }, el("i"), r.nom));
            }))
        );
      };
      rendre();
    },
  });
}

/* =========================================================
   Paramètres d'un salon (nom, sujet, mode lent, droits)
   ========================================================= */
const LENT = [["0", "Désactivé"], ["5", "5 secondes"], ["10", "10 secondes"], ["30", "30 secondes"], ["60", "1 minute"], ["300", "5 minutes"]];

export function ouvrirParametresSalon(salon) {
  const c = D.communauteDuSalon(salon.id);
  if (!c) return;
  ouvrirModale({
    titre: `${salon.genre === "vocal" ? "Salon vocal" : "#"}${salon.nom}`, classe: "",
    contenu(corps, m) {
      const nom = el("input", { classe: "champ", id: "salon-nom", type: "text", maxlength: "32", value: salon.nom, "aria-label": "Nom du salon" });
      const sujet = el("input", { classe: "champ", id: "salon-sujet", type: "text", maxlength: "200", value: salon.sujet, placeholder: "De quoi parle-t-on ici ?", "aria-label": "Sujet" });
      const lent = el("select", { classe: "champ", id: "salon-lent", "aria-label": "Mode lent" }, ...LENT.map(([v, t]) => el("option", { value: v, texte: t })));
      lent.value = String(salon.mode_lent_s);
      const enreg = el("button", { type: "submit", classe: "bouton", texte: "Enregistrer" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("label", { classe: "champ-etiquette", texte: "Nom" }), nom,
        el("label", { classe: "champ-etiquette", texte: "Sujet" }), sujet,
        salon.genre === "texte" ? el("label", { classe: "champ-etiquette", for: "salon-lent", texte: "Mode lent" }) : null,
        salon.genre === "texte" ? lent : null,
        salon.genre === "texte" ? el("p", { classe: "doux petit-texte", texte: "Chaque personne doit attendre ce délai entre deux messages. Les modérateurs ne sont pas concernés." }) : null,
        el("div", { classe: "modale-actions" }, enreg));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        enreg.disabled = true;
        const ok = await A.essayer(() => api("PATCH", `/salons/${salon.id}`, {
          nom: nom.value.trim().toLowerCase().replace(/\s+/g, "-"), sujet: sujet.value.trim(), ...(salon.genre === "texte" ? { mode_lent_s: Number(lent.value) } : {}),
        }).then(() => true));
        enreg.disabled = false;
        if (ok) { toast("Salon enregistré"); m.fermer(); }
      });

      const droits = el("button", { type: "button", classe: "bouton secondaire", texte: "Permissions du salon…", onClick: () => { m.fermer(); ouvrirDroitsSalon(salon); } });
      const monter = (delta) => A.essayer(() => api("PATCH", `/salons/${salon.id}`, { position: salon.position + delta }));
      const supprimer = el("button", { type: "button", classe: "bouton secondaire danger", texte: "Supprimer le salon…", onClick: async () => {
        const ok = await confirmer({ titre: `Supprimer #${salon.nom} ?`, texte: "Tous ses messages seront effacés. C'est définitif.", ok: "Supprimer", danger: true });
        if (!ok) return;
        await A.essayer(() => api("DELETE", `/salons/${salon.id}`).then(() => toast("Salon supprimé")));
        m.fermer();
      } });
      corps.append(form, el("div", { classe: "bloc" },
        el("div", { classe: "ligne" }, droits),
        el("div", { classe: "ligne", style: "margin-top:10px" },
          el("button", { type: "button", classe: "bouton petit secondaire", id: "salon-monter", "aria-label": "Monter le salon dans la liste", onClick: () => monter(-1) }, iconeEl("chevron_haut"), el("span", { texte: "Monter" })),
          el("button", { type: "button", classe: "bouton petit secondaire", id: "salon-descendre", "aria-label": "Descendre le salon dans la liste", onClick: () => monter(1) }, iconeEl("chevron"), el("span", { texte: "Descendre" }))),
        el("div", { classe: "ligne", style: "margin-top:10px" }, supprimer)));
    },
  });
}

/** Réglages de droits d'un salon : pour chaque rôle, chaque droit est « hérité », « autorisé » ou « refusé ». */
export function ouvrirDroitsSalon(salon) {
  const c = D.communauteDuSalon(salon.id);
  ouvrirModale({
    titre: `Permissions de ${salon.genre === "vocal" ? "" : "#"}${salon.nom}`, large: true, classe: "",
    contenu: async (corps) => {
      let existants = [];
      try { existants = await api("GET", `/salons/${salon.id}/droits`); } catch (e) { corps.replaceChildren(el("p", { classe: "etat-vide", texte: phrase(e) })); return; }
      let cible = { type: "role", id: c.roles.find((r) => r.defaut)?.id ?? c.roles[0]?.id };
      const bitsSalon = LISTE_PERMS.filter(([b]) => b & (PERMS.VOIR_SALON | PERMS.ENVOYER_MESSAGES | PERMS.LIRE_HISTORIQUE | PERMS.REAGIR | PERMS.GERER_MESSAGES | PERMS.CONNEXION_VOCALE | PERMS.PARLER | PERMS.VIDEO | PERMS.PARTAGE_ECRAN | PERMS.COUPER_AUTRES | PERMS.JOINDRE_FICHIERS));

      const menu = el("div", { classe: "admin-menu" }, el("h2", { texte: "Qui ?" }));
      const contenu = el("div", { classe: "admin-contenu" });
      corps.replaceChildren(menu, contenu);

      const droitsDe = (t, id) => existants.find((d) => d.cible === t && d.cible_id === id) ?? { autoriser: 0, refuser: 0 };

      const dessiner = () => {
        menu.replaceChildren(el("h2", { texte: "Qui ?" }),
          ...c.roles.map((r) => el("button", { type: "button", classe: "onglet", "aria-selected": String(cible.type === "role" && cible.id === r.id), onClick: () => { cible = { type: "role", id: r.id }; dessiner(); } },
            el("span", { classe: "etiquette-role", vars: { "--rc": r.couleur || "var(--texte-faible)" } }, el("i"), r.defaut ? "Tout le monde" : r.nom))),
          ...existants.filter((d) => d.cible === "membre").map((d) => el("button", { type: "button", classe: "onglet", "aria-selected": String(cible.type === "membre" && cible.id === d.cible_id), onClick: () => { cible = { type: "membre", id: d.cible_id }; dessiner(); } }, el("span", { texte: `@${D.pseudoDe(d.cible_id)}` }))));
        const d = droitsDe(cible.type, cible.id);
        contenu.replaceChildren(
          el("h3", { texte: "Permissions" }),
          el("p", { classe: "doux", texte: "✓ autorise, ✗ refuse, – laisse la communauté décider. Un refus l'emporte sur les rôles de la communauté ; les administrateurs ne sont pas concernés." }),
          el("div", { classe: "rouleau-perms" }, ...bitsSalon.map(([bit, nom, aide]) => {
            const etatBit = d.autoriser & bit ? "ok" : d.refuser & bit ? "non" : "neutre";
            const b = (valeur, texte, classe) => el("button", {
              type: "button", classe, "aria-pressed": String(etatBit === classe), "aria-label": `${nom} : ${valeur}`, title: valeur, texte,
              onClick: () => changer(bit, classe),
            });
            return el("div", { classe: "perm" }, el("span", { classe: "t" }, el("strong", { texte: nom }), aide ? el("span", { classe: "doux", texte: aide }) : null),
              el("span", { classe: "tri-etat" }, b("refuser", "✗", "non"), b("hériter", "–", "neutre"), b("autoriser", "✓", "ok")));
          })),
          el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Tout réinitialiser pour ce rôle", onClick: reinitialiser }))
        );
      };

      async function changer(bit, valeur) {
        const d = droitsDe(cible.type, cible.id);
        let autoriser = d.autoriser & ~bit, refuser = d.refuser & ~bit;
        if (valeur === "ok") autoriser |= bit;
        if (valeur === "non") refuser |= bit;
        const chemin = `/salons/${salon.id}/droits/${cible.type}/${cible.id}`;
        const ok = await A.essayer(() => (autoriser || refuser ? api("PUT", chemin, { autoriser, refuser }) : api("DELETE", chemin)).then(() => true));
        if (!ok) return;
        existants = existants.filter((x) => !(x.cible === cible.type && x.cible_id === cible.id));
        if (autoriser || refuser) existants.push({ cible: cible.type, cible_id: cible.id, autoriser, refuser });
        dessiner();
      }
      async function reinitialiser() {
        const ok = await A.essayer(() => api("DELETE", `/salons/${salon.id}/droits/${cible.type}/${cible.id}`).then(() => true));
        if (ok) { existants = existants.filter((x) => !(x.cible === cible.type && x.cible_id === cible.id)); dessiner(); }
      }
      dessiner();
    },
  });
}

/* =========================================================
   Fenêtre d'administration de la communauté
   ========================================================= */
export function ouvrirAdmin(page = "general") {
  const c = comm();
  if (!c) return;
  let desabonner = [];
  ouvrirModale({
    titre: `Paramètres de ${c.nom}`, large: true,
    surFermeture: () => { desabonner.forEach((f) => f()); desabonner = []; },
    contenu(corps, m) {
      const PAGES = [
        ["general", "Vue d'ensemble", "info", () => true],
        ["salons", "Salons", "hash", () => D.peut(c.mes_permissions, PERMS.GERER_SALONS)],
        ["roles", "Rôles", "couronne", () => D.peut(c.mes_permissions, PERMS.GERER_ROLES)],
        ["membres", "Membres", "utilisateurs", () => true],
        ["bannis", "Bannissements", "interdit", () => D.peut(c.mes_permissions, PERMS.BANNIR)],
        ["bots", "Bots", "robot", () => D.peut(c.mes_permissions, PERMS.GERER_BOTS)],
        ["invitations", "Invitations", "lien", () => !c.officielle && D.peut(c.mes_permissions, PERMS.CREER_INVITATION)],
        ["signalements", "Signalements", "drapeau", () => peutModerer(c)],
        ["journal", "Journal", "journal", () => D.peut(c.mes_permissions, PERMS.VOIR_JOURNAL)],
      ].filter(([, , , ok]) => ok());
      const menu = el("div", { classe: "admin-menu", role: "tablist", "aria-orientation": "vertical" }, el("h2", { texte: c.nom }));
      const contenu = el("div", { classe: "admin-contenu", role: "tabpanel" });
      corps.append(menu, contenu);
      let courante = null;
      const aller = (id) => {
        courante = PAGES.some(([p]) => p === id) ? id : PAGES[0][0];
        menu.querySelectorAll(".onglet").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.page === courante)));
        contenu.replaceChildren(el("p", { classe: "doux", texte: "Chargement…" }));
        contenu.scrollTop = 0;
        const rendu = rendus[courante]?.(contenu, { c, m, aller });
        Promise.resolve(rendu).catch((e) => contenu.replaceChildren(el("p", { classe: "etat-vide", texte: phrase(e) })));
      };
      menu.append(...PAGES.map(([id, nom, icone]) => el("button", { type: "button", role: "tab", classe: "onglet", "data-page": id, onClick: () => aller(id) },
        iconeEl(icone), el("span", { texte: nom }),
        id === "signalements" ? el("span", { classe: "pastille", id: "pastille-signalements", hidden: nbOuverts(c.id) === 0, texte: String(nbOuverts(c.id)) }) : null)));
      desabonner.push(D.abonner("signalements", (id, n) => {
        const p = $("#pastille-signalements");
        if (id === c.id && p) { p.textContent = String(n); p.hidden = n === 0; }
      }));
      // La liste des membres se redessine quand quelqu'un arrive, part ou change de rôle.
      aller(page);
      desabonner.push(D.abonner("membres", (id) => { if (id === c.id && courante === "membres") rendus.membres(contenu, { c, m, aller }); }));
    },
  });
}

/* ---------- Créer un rôle à partir d'un modèle ---------- */
function nouveauRole(c, quandCree) {
  ouvrirModale({
    titre: "Nouveau rôle", classe: "modale-role",
    contenu(corps, m) {
      let modele = MODELES_ROLES[0];
      let nomModifie = false;
      const nom = el("input", { classe: "champ", id: "nouveau-role-nom", type: "text", maxlength: "32", placeholder: "ex : Modérateur", "aria-label": "Nom du rôle" });
      nom.addEventListener("input", () => { nomModifie = true; });
      const couleur = selecteurCouleur({ valeur: "", vide: "Aucune couleur", etiquette: "Couleur du rôle" });
      const liste = el("div", { classe: "modeles-roles", role: "group", "aria-label": "Modèles de rôles" });
      const dessinerModeles = () => liste.replaceChildren(...MODELES_ROLES.map((mo) => el("button", {
        type: "button", classe: "modele-role" + (mo === modele ? " choisi" : ""), "aria-pressed": String(mo === modele), "data-modele": mo.id,
        onClick: () => {
          modele = mo;
          if (!nomModifie) nom.value = mo.id === "vide" ? "" : mo.nom;
          couleur.definir(mo.couleur);
          dessinerModeles();
        },
      }, el("strong", { texte: mo.nom }), el("span", { classe: "doux petit-texte", texte: mo.aide }))));
      dessinerModeles();
      const creer = el("button", { type: "submit", classe: "bouton", id: "nouveau-role-creer", texte: "Créer le rôle" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("label", { classe: "champ-etiquette", for: "nouveau-role-nom", texte: "Nom" }), nom,
        el("span", { classe: "champ-etiquette", texte: "Partir d'un modèle" }), liste,
        el("span", { classe: "champ-etiquette", texte: "Couleur" }), couleur,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), creer));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        const n = nom.value.trim();
        if (!n) { nom.focus(); return; }
        creer.disabled = true;
        const r = await A.essayer(() => api("POST", `/communautes/${c.id}/roles`, { nom: n, ...(couleur.valeur() ? { couleur: couleur.valeur() } : {}), ...(modele.perms ? { permissions: modele.perms } : {}) }));
        creer.disabled = false;
        if (!r) return;
        D.appliquerEvenement({ t: "role_maj", d: r });
        m.fermer();
        quandCree(r);
      });
      corps.append(form);
      setTimeout(() => nom.focus(), 40);
    },
  });
}

/* ---------- Bots : créer, montrer le jeton une seule fois ---------- */
function montrerJeton(bot, jeton, titre = "Jeton du bot") {
  ouvrirModale({
    titre, classe: "modale-jeton", verrouillee: true,
    contenu(corps, m) {
      corps.append(el("div", { classe: "modale-form" },
        el("p", { classe: "modale-texte", texte: `Voici le jeton de « ${bot.utilisateur.pseudo} ». Copie-le maintenant : il ne sera plus jamais affiché. Quiconque le connaît peut agir à la place du bot.` }),
        el("div", { classe: "jeton-copie" },
          el("code", { classe: "code code-invit", id: "jeton-bot", texte: jeton }),
          el("button", { type: "button", classe: "bouton petit", id: "copier-jeton", onClick: async () => { try { await navigator.clipboard.writeText(jeton); toast("Jeton copié"); } catch { toast("Sélectionne le jeton pour le copier."); } } }, iconeEl("copier"), el("span", { texte: "Copier" }))),
        el("p", { classe: "doux petit-texte", texte: "Le bot l'envoie dans l'en-tête « Authorization: Bearer … » de chaque requête (voir docs/BOTS.md)." }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton", id: "jeton-ok", texte: "J'ai copié le jeton", onClick: () => m.fermer({ force: true }) }))));
    },
  });
}

function creerBot(c) {
  return new Promise((ok) => {
    let fini = false;
    const terminer = (v) => { if (!fini) { fini = true; ok(v); } };
    ouvrirModale({
      titre: "Nouveau bot", surFermeture: () => terminer(null),
      contenu(corps, m) {
        const nom = el("input", { classe: "champ", id: "bot-nom", type: "text", maxlength: "32", placeholder: "ex : meteo-bot", "aria-label": "Nom du bot", autocapitalize: "off", spellcheck: "false" });
        const description = el("input", { classe: "champ", id: "bot-description", type: "text", maxlength: "300", placeholder: "À quoi il sert (facultatif)", "aria-label": "Description du bot" });
        const bouton = el("button", { type: "submit", classe: "bouton", id: "bot-creer", texte: "Créer le bot" });
        const form = el("form", { classe: "modale-form", autocomplete: "off" },
          el("label", { classe: "champ-etiquette", for: "bot-nom", texte: "Nom" }), nom,
          el("p", { classe: "doux petit-texte", texte: "Comme un pseudo : 3 à 32 caractères, lettres sans accent, chiffres, « _ », « - » et « . »." }),
          el("label", { classe: "champ-etiquette", for: "bot-description", texte: "Description" }), description,
          el("p", { classe: "doux petit-texte", texte: "Un bot n'a que les droits du rôle « tout le monde » au début. Un bot ne peut pas écrire en privé, appeler, ni rejoindre une autre communauté." }),
          el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), bouton));
        form.addEventListener("submit", async (e) => {
          e.preventDefault();
          if (!nom.value.trim()) { nom.focus(); return; }
          bouton.disabled = true;
          const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots`, { nom: nom.value.trim(), ...(description.value.trim() ? { description: description.value.trim() } : {}) }));
          bouton.disabled = false;
          if (!r) return;
          terminer(r);
          await m.fermer();
          montrerJeton(r.bot, r.jeton, "Bot créé");
        });
        corps.append(form);
        setTimeout(() => nom.focus(), 40);
      },
    });
  });
}

/* ---------- Règles de la communauté ---------- */
function blocRegles(c) {
  const droit = D.peut(c.mes_permissions, PERMS.GERER_COMMUNAUTE);
  const champ = el("textarea", {
    classe: "champ", id: "adm-regles", rows: "6", maxlength: "2000", disabled: !droit, "aria-label": "Règles de la communauté",
    placeholder: "Par exemple :\n- Sois respectueux.\n- Pas de publicité.\n- Pas de contenu choquant.",
  });
  champ.value = c.regles ?? "";
  const bouton = el("button", { type: "submit", classe: "bouton", id: "adm-regles-enregistrer", texte: "Enregistrer les règles", disabled: !droit });
  const form = el("form", { classe: "grille-champs", autocomplete: "off" }, champ, el("div", { classe: "ligne" }, bouton));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const nouveau = champ.value.trim();
    if (nouveau === (c.regles ?? "").trim()) return;
    if (nouveau && !(await confirmer({ titre: "Changer les règles ?", texte: "Chaque membre devra les accepter de nouveau avant de pouvoir écrire.", ok: "Enregistrer" }))) return;
    const ok = await A.essayer(() => api("PATCH", `/communautes/${c.id}`, { regles: nouveau }).then(() => true));
    if (ok) toast(nouveau ? "Règles enregistrées" : "Règles retirées");
  });
  return el("section", { classe: "bloc" }, el("h4", { texte: "Règles" }),
    el("p", { classe: "doux petit-texte", texte: "Chaque personne doit les accepter pour écrire. Laisse vide pour ne pas en demander." }), form);
}

const rendus = {
  signalements: pageSignalements,

  /* ---------- Vue d'ensemble ---------- */
  general(zone, { c, m }) {
    const droit = D.peut(c.mes_permissions, PERMS.GERER_COMMUNAUTE);
    const nom = el("input", { classe: "champ", id: "adm-nom", type: "text", maxlength: "32", value: c.nom, "aria-label": "Nom de la communauté", disabled: !droit });
    const description = el("textarea", { classe: "champ", id: "adm-description", rows: "3", maxlength: "300", disabled: !droit, "aria-label": "Description de la communauté", placeholder: "De quoi on parle ici ? Qui peut venir ?" });
    description.value = c.description ?? "";
    const rolesArrivee = c.roles.filter((r) => !r.defaut);
    const arrivee = el("select", { classe: "champ", id: "adm-arrivee", "aria-label": "Rôle donné aux nouveaux", disabled: !droit },
      el("option", { value: "", texte: "Aucun : ils ont seulement les droits de « tout le monde »" }),
      ...rolesArrivee.map((r) => el("option", { value: r.id, texte: r.nom })));
    arrivee.value = c.role_arrivee_id ?? "";
    const bouton = el("button", { type: "submit", classe: "bouton", id: "adm-identite-enregistrer", texte: "Enregistrer", disabled: !droit });
    const form = el("form", { classe: "grille-champs", autocomplete: "off" },
      el("label", { classe: "champ-etiquette", for: "adm-nom", texte: "Nom" }), nom,
      el("label", { classe: "champ-etiquette", for: "adm-description", texte: "Description" }), description,
      el("label", { classe: "champ-etiquette", for: "adm-arrivee", texte: "Rôle des nouveaux arrivants" }), arrivee,
      el("div", { classe: "ligne" }, bouton));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const corps = {};
      if (nom.value.trim() !== c.nom) corps.nom = nom.value.trim();
      if (description.value.trim() !== (c.description ?? "")) corps.description = description.value.trim();
      if (arrivee.value !== (c.role_arrivee_id ?? "")) corps.role_arrivee = arrivee.value;
      if (!Object.keys(corps).length) { toast("Rien à enregistrer"); return; }
      const ok = await A.essayer(() => api("PATCH", `/communautes/${c.id}`, corps).then(() => true));
      if (ok) toast("Enregistré");
    });

    // L'icône : choisie, recadrée et allégée ici, puis envoyée.
    const apercuIcone = el("div", { classe: "comm-icone", "aria-hidden": "true" });
    const messageIcone = el("p", { classe: "doux petit-texte", role: "status", id: "adm-icone-message" });
    const dessinerIcone = () => {
      apercuIcone.className = "comm-icone";
      apercuIcone.replaceChildren(el("span", { texte: [...c.nom.trim()].slice(0, 2).join("").toUpperCase() || "?" }));
      habillerIcone(apercuIcone, c);
    };
    const changerIcone = async () => {
      messageIcone.textContent = "";
      const fichier = await choisirImage();
      if (!fichier) return;
      try {
        messageIcone.textContent = "Préparation…";
        const { blob } = await reduireImage(fichier, "icone");
        const r = await envoyerImage("icone", blob, c.id);
        c.icone = r.version;
        D.notifier("communautes");
        dessinerIcone();
        messageIcone.textContent = "L'icône est à jour.";
      } catch (err) { messageIcone.textContent = err?.message && !err.genre ? err.message : phrase(err); }
    };
    const retirerIcone = async () => {
      if (!(await A.essayer(() => retirerImage("icone", c.id).then(() => true)))) return;
      c.icone = 0;
      D.notifier("communautes");
      dessinerIcone();
      messageIcone.textContent = "Icône retirée.";
    };
    dessinerIcone();

    const proprietaire = D.nomAffiche(c.proprietaire_id);
    zone.replaceChildren(
      el("h3", { texte: "Vue d'ensemble" }),
      c.officielle ? el("p", { classe: "bandeau-info" }, iconeEl("etincelle"), el("span", { texte: "C'est la communauté officielle de ce serveur : tout le monde y entre à son arrivée. Elle ne peut pas être supprimée." })) : null,
      el("section", { classe: "bloc" }, el("h4", { texte: "Identité" }),
        el("div", { classe: "identite-comm" },
          apercuIcone,
          el("div", { classe: "identite-boutons" },
            el("button", { type: "button", classe: "bouton petit secondaire", id: "adm-icone-changer", disabled: !droit, onClick: changerIcone }, iconeEl("image"), el("span", { texte: "Changer l'icône" })),
            el("button", { type: "button", classe: "bouton petit secondaire", id: "adm-icone-retirer", disabled: !droit, onClick: retirerIcone }, iconeEl("corbeille"), el("span", { texte: "Retirer" })),
            el("span", { classe: "doux petit-texte", texte: `Image de ${Math.round(LIMITES_IMAGES.icone / (1024 * 1024))} Mo au maximum, recadrée en carré.` }))),
        messageIcone, form),
      blocRegles(c),
      el("section", { classe: "bloc" },
        el("p", { classe: "doux", texte: `${c.nb_membres} membre${c.nb_membres > 1 ? "s" : ""} · créée le ${dateLongue(c.cree_le)}` }),
        el("p", { classe: "doux", texte: `Propriétaire : ${proprietaire}` })),
      proprio(c) && !c.officielle
        ? el("section", { classe: "bloc bloc-danger" },
            el("h4", { texte: "Zone sensible" }),
            el("div", { classe: "ligne" },
              el("button", { type: "button", classe: "bouton secondaire danger petit", texte: "Donner la communauté à quelqu'un…", onClick: () => transferer(c, m) }),
              el("button", { type: "button", classe: "bouton secondaire danger petit", id: "bouton-suppr-comm", texte: "Supprimer la communauté…", onClick: async () => {
                const v = await demander({ titre: "Supprimer la communauté", texte: `Tous les salons et les messages seront effacés, pour tout le monde. Pour confirmer, retape exactement : ${c.nom}`, etiquette: "Nom de la communauté", ok: "Supprimer pour toujours", confirmation: c.nom, maxlength: 64 });
                if (v === null) return;
                const ok = await A.essayer(() => api("POST", `/communautes/${c.id}/suppression`, { confirmation: v }).then(() => true));
                if (ok) { toast("Communauté supprimée"); m.fermer(); }
              } })))
        : null
    );
  },

  /* ---------- Salons ---------- */
  salons(zone, { c }) {
    const dessiner = () => {
      zone.replaceChildren(
        el("div", { classe: "admin-entete" }, el("h3", { texte: "Salons" }),
          el("button", { type: "button", classe: "bouton petit", texte: "Nouveau salon", onClick: async () => {
            const nom = await demander({ titre: "Nouveau salon", etiquette: "Nom du salon", maxlength: 32, ok: "Créer", placeholder: "ex : discussions" });
            if (nom) await A.essayer(() => A.creerSalon(c.id, nom.trim().toLowerCase().replace(/\s+/g, "-"), "texte"));
          } })),
        el("ul", { classe: "admin-liste" }, ...c.salons.map((s) => el("li", { classe: "admin-ligne" },
          el("span", { classe: "salon-hash", texte: s.genre === "vocal" ? "" : "#" }, s.genre === "vocal" ? iconeEl("volume") : null),
          el("span", { classe: "corps" }, el("strong", { texte: s.nom }), el("span", { classe: "doux", texte: s.genre === "vocal" ? "Salon vocal" : s.sujet || "Salon texte" })),
          el("span", { classe: "actions" },
            el("button", { type: "button", classe: "bouton-rond petit", title: "Réglages", "aria-label": `Réglages de ${s.nom}`, onClick: () => ouvrirParametresSalon(s) }, iconeEl("engrenage")))))));
    };
    dessiner();
    const f = D.abonner("communautes", () => { if (zone.isConnected) dessiner(); else f(); });
  },

  /* ---------- Rôles ---------- */
  async roles(zone, { c }) {
    if (!c.membres) await A.chargerMembres(c.id).catch(() => {});
    let choisi = null;
    const nombreAvec = (r) => (c.membres ? [...c.membres.values()].filter((m) => r.defaut || m.roles.includes(r.id)).length : null);
    const dessiner = () => {
      const role = c.roles.find((r) => r.id === choisi);
      zone.replaceChildren(
        el("div", { classe: "admin-entete" }, el("h3", { texte: "Rôles" }),
          el("button", { type: "button", classe: "bouton petit", id: "nouveau-role", onClick: () => nouveauRole(c, (r) => { choisi = r.id; dessiner(); }) }, iconeEl("plus"), el("span", { texte: "Nouveau rôle" }))),
        el("p", { classe: "doux", texte: "Les droits d'un membre s'additionnent : chaque rôle qu'il a lui en donne. Plus un rôle est haut dans la liste, plus il a de poids : on ne peut gérer que les rôles et les membres situés en dessous du sien." }),
        el("ul", { classe: "admin-liste" }, ...c.roles.map((r, i) => {
          const n = nombreAvec(r);
          return el("li", { classe: "admin-ligne" + (r.id === choisi ? " selectionnee" : ""), "data-role": r.id },
            el("span", { classe: "corps" },
              el("span", { classe: "etiquette-role", vars: { "--rc": r.couleur || "var(--texte-faible)" } }, el("i"), el("strong", { texte: r.defaut ? "Tout le monde" : r.nom })),
              n === null ? null : el("span", { classe: "doux petit-texte", texte: `${n} membre${n > 1 ? "s" : ""}` })),
            el("span", { classe: "actions" },
              !r.defaut ? el("button", { type: "button", classe: "bouton-rond petit", title: "Monter", "aria-label": `Monter ${r.nom}`, disabled: i === 0, onClick: () => decaler(r, 1) }, iconeEl("chevron_haut")) : null,
              !r.defaut ? el("button", { type: "button", classe: "bouton-rond petit", title: "Descendre", "aria-label": `Descendre ${r.nom}`, disabled: i >= c.roles.length - 2, onClick: () => decaler(r, -1) }, iconeEl("chevron")) : null,
              el("button", { type: "button", classe: "bouton-rond petit", title: "Modifier", "aria-label": `Modifier ${r.defaut ? "tout le monde" : r.nom}`, onClick: () => { choisi = r.id; dessiner(); } }, iconeEl("crayon"))));
        })),
        role ? editeurRole(role) : null
      );
    };
    const decaler = async (r, delta) => { await A.essayer(() => api("PATCH", `/communautes/${c.id}/roles/${r.id}`, { position: r.position + delta })); };
    const editeurRole = (r) => {
      let perms = r.permissions, couleur = r.couleur;
      const nom = el("input", { classe: "champ", id: "role-nom", type: "text", maxlength: "32", value: r.defaut ? "Tout le monde" : r.nom, disabled: r.defaut, "aria-label": "Nom du rôle" });
      const palette = selecteurCouleur({ valeur: couleur, vide: "Aucune couleur", etiquette: "Couleur du rôle", surChangement: (v) => { couleur = v; } });
      const groupes = [];
      for (const [bit, titre, aide, delicate, groupe] of LISTE_PERMS) {
        let g = groupes.find((x) => x.nom === groupe);
        if (!g) groupes.push((g = { nom: groupe, lignes: [] }));
        const i = el("input", { type: "checkbox", id: `perm-${bit}`, "aria-label": titre });
        i.checked = (perms & bit) !== 0;
        i.addEventListener("change", () => { perms = i.checked ? perms | bit : perms & ~bit; });
        g.lignes.push(el("label", { classe: "perm" + (delicate ? " dangereuse" : ""), for: i.id },
          el("span", { classe: "t" }, el("strong", { texte: titre }), aide ? el("span", { classe: "doux", texte: aide }) : null),
          el("span", { classe: "interrupteur" }, i, el("span", { classe: "piste-inter" }))));
      }
      const liste = el("div", { classe: "rouleau-perms" }, ...groupes.flatMap((g) => [el("h5", { classe: "perm-groupe", texte: g.nom }), ...g.lignes]));
      const enreg = el("button", { type: "button", classe: "bouton", id: "role-enregistrer", texte: "Enregistrer le rôle", onClick: async () => {
        const ok = await A.essayer(() => api("PATCH", `/communautes/${c.id}/roles/${r.id}`, { ...(r.defaut ? {} : { nom: nom.value.trim() }), couleur, permissions: perms }).then(() => true));
        if (ok) toast("Rôle enregistré");
      } });
      return el("section", { classe: "bloc" }, el("h4", { texte: r.defaut ? "Droits de tout le monde" : `Rôle « ${r.nom} »` }),
        !r.defaut ? el("div", { classe: "grille-champs" }, nom, palette) : null,
        liste,
        el("div", { classe: "modale-actions" },
          !r.defaut ? el("button", { type: "button", classe: "bouton secondaire danger", texte: "Supprimer le rôle", onClick: async () => {
            const ok = await confirmer({ titre: `Supprimer le rôle « ${r.nom} » ?`, texte: "Les membres qui l'ont le perdent.", ok: "Supprimer", danger: true });
            if (ok && await A.essayer(() => api("DELETE", `/communautes/${c.id}/roles/${r.id}`).then(() => true))) { choisi = null; dessiner(); }
          } }) : null, enreg));
    };
    dessiner();
    const f = D.abonner("communautes", () => { if (zone.isConnected) dessiner(); else f(); });
  },

  /* ---------- Bots ---------- */
  async bots(zone, { c }) {
    const liste = await api("GET", `/communautes/${seg(c.id)}/bots`);
    const dessiner = (l) => zone.replaceChildren(
      el("div", { classe: "admin-entete" }, el("h3", { texte: "Bots" }),
        el("button", { type: "button", classe: "bouton petit", id: "nouveau-bot", onClick: async () => {
          const r = await creerBot(c);
          if (r) dessiner([...l, r.bot]);
        } }, iconeEl("plus"), el("span", { texte: "Nouveau bot" }))),
      el("p", { classe: "doux", texte: "Un bot est un compte automatique : un programme (le tien, ou celui d'un ami) qui lit et écrit dans les salons que tu lui ouvres. Il se connecte avec un jeton secret. Donne-lui des rôles dans l'onglet Membres, comme à une personne." }),
      l.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucun bot pour l'instant." })
        : el("ul", { classe: "admin-liste" }, ...l.map((b) => el("li", { classe: "admin-ligne", "data-uid": b.utilisateur.id },
          el("span", { classe: "avatar bot-avatar", "aria-hidden": "true" }, iconeEl("robot")),
          el("span", { classe: "corps" }, el("strong", { texte: b.utilisateur.pseudo }), el("span", { classe: "doux", texte: b.description || `Ajouté le ${dateLongue(b.cree_le)}` })),
          el("span", { classe: "actions" },
            D.peut(c.mes_permissions, PERMS.GERER_ROLES) ? el("button", { type: "button", classe: "bouton-rond petit", title: "Rôles", "aria-label": `Rôles de ${b.utilisateur.pseudo}`, onClick: async () => { if (!c.membres) await A.chargerMembres(c.id).catch(() => {}); ouvrirRolesMembre(c, b.utilisateur.id); } }, iconeEl("couronne")) : null,
            el("button", { type: "button", classe: "bouton-rond petit", title: "Nouveau jeton", "aria-label": `Nouveau jeton pour ${b.utilisateur.pseudo}`, onClick: async () => {
              const ok = await confirmer({ titre: `Nouveau jeton pour « ${b.utilisateur.pseudo} » ?`, texte: "L'ancien jeton cesse de fonctionner tout de suite : le programme du bot devra utiliser le nouveau.", ok: "Créer un nouveau jeton" });
              if (!ok) return;
              const r = await A.essayer(() => api("POST", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}/jeton`, {}));
              if (r) montrerJeton(r.bot, r.jeton, "Nouveau jeton");
            } }, iconeEl("cle")),
            el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer", "aria-label": `Supprimer ${b.utilisateur.pseudo}`, onClick: async () => {
              const ok = await confirmer({ titre: `Supprimer le bot « ${b.utilisateur.pseudo} » ?`, texte: "Il quitte la communauté et son jeton ne fonctionne plus. Ses anciens messages restent.", ok: "Supprimer", danger: true });
              if (ok && await A.essayer(() => api("DELETE", `/communautes/${seg(c.id)}/bots/${seg(b.utilisateur.id)}`).then(() => true))) { toast("Bot supprimé"); dessiner(l.filter((x) => x !== b)); }
            } }, iconeEl("corbeille")))))));
    dessiner(liste);
  },

  /* ---------- Membres ---------- */
  async membres(zone, { c }) {
    if (!c.membres) await A.chargerMembres(c.id);
    const filtre = el("input", { classe: "champ", id: "adm-recherche-membre", type: "search", placeholder: "Chercher un membre", "aria-label": "Chercher un membre" });
    const liste = el("ul", { classe: "admin-liste", id: "adm-membres" });
    const dessiner = () => {
      const q = filtre.value.trim().toLowerCase();
      const tous = [...(c.membres?.values() ?? [])].sort((a, b) => a.utilisateur.pseudo.localeCompare(b.utilisateur.pseudo, "fr"));
      const vus = tous.filter((m) => !q || m.utilisateur.pseudo.toLowerCase().includes(q) || (m.surnom ?? "").toLowerCase().includes(q));
      liste.replaceChildren(...vus.map((m) => {
        const u = m.utilisateur, moi = u.id === etat.moi.id, chef = u.id === c.proprietaire_id;
        const roles = c.roles.filter((r) => !r.defaut && m.roles.includes(r.id));
        const act = (icone, titre, fn) => el("button", { type: "button", classe: "bouton-rond petit", title: titre, "aria-label": `${titre} : ${u.pseudo}`, onClick: fn }, iconeEl(icone));
        const enSourdine = m.sourdine_jusqua && m.sourdine_jusqua > Date.now();
        return el("li", { classe: "admin-ligne", "data-uid": u.id },
          avatar(u.pseudo, 34, u.id),
          el("span", { classe: "corps" },
            el("strong", {}, D.nomAffiche(u.id), chef ? el("span", { classe: "couronne", title: "Propriétaire" }, iconeEl("couronne")) : null, moi ? " (toi)" : ""),
            el("span", { classe: "doux", texte: [m.surnom ? `@${u.pseudo}` : "", roles.map((r) => r.nom).join(", "), enSourdine ? "en sourdine" : ""].filter(Boolean).join(" · ") || "Membre" })),
          !chef && !moi ? el("span", { classe: "actions" },
            D.peut(c.mes_permissions, PERMS.GERER_ROLES) ? act("couronne", "Rôles", () => ouvrirRolesMembre(c, u.id)) : null,
            D.peut(c.mes_permissions, PERMS.GERER_ROLES) ? act("crayon", "Surnom", () => moderer("surnom", c, u.id)) : null,
            D.peut(c.mes_permissions, PERMS.METTRE_EN_SOURDINE) ? act("micro_barre", "Sourdine", () => moderer("sourdine", c, u.id)) : null,
            D.peut(c.mes_permissions, PERMS.EXCLURE) ? act("porte", "Exclure", () => moderer("exclure", c, u.id)) : null,
            D.peut(c.mes_permissions, PERMS.BANNIR) ? act("interdit", "Bannir", () => moderer("bannir", c, u.id)) : null) : null);
      }), vus.length === 0 ? el("li", { classe: "etat-vide", texte: "Personne ne correspond." }) : null);
    };
    filtre.addEventListener("input", dessiner);
    zone.replaceChildren(el("div", { classe: "admin-entete" }, el("h3", { texte: `Membres (${c.nb_membres})` }), filtre), liste);
    dessiner();
    filtre.focus({ preventScroll: true });
  },

  /* ---------- Bannissements ---------- */
  async bannis(zone, { c }) {
    const liste = await api("GET", `/communautes/${c.id}/bannis`);
    const dessiner = (l) => zone.replaceChildren(
      el("h3", { texte: "Bannissements" }),
      l.length === 0 ? el("p", { classe: "etat-vide", texte: "Personne n'est banni." })
        : el("ul", { classe: "admin-liste" }, ...l.map((b) => el("li", { classe: "admin-ligne" },
          avatar(b.pseudo, 34),
          el("span", { classe: "corps" }, el("strong", { texte: b.pseudo }), el("span", { classe: "doux", texte: `${b.raison || "Sans raison"} · ${dateLongue(b.cree_le)}` })),
          el("span", { classe: "actions" }, el("button", { type: "button", classe: "bouton petit secondaire", texte: "Débannir", onClick: async () => {
            if (await A.essayer(() => api("DELETE", `/communautes/${c.id}/bannis/${b.utilisateur_id}`).then(() => true))) { toast(`${b.pseudo} est débanni`); dessiner(l.filter((x) => x !== b)); }
          } }))))));
    dessiner(liste);
  },

  /* ---------- Invitations ---------- */
  async invitations(zone, { c }) {
    await pageInvitations(zone, c);
  },

  /* ---------- Journal ---------- */
  async journal(zone, { c }) {
    const LIBELLES = {
      communaute_creee: "a créé la communauté", communaute_renommee: "a renommé la communauté", communaute_transferee: "a transféré la communauté à",
      invitation_creee: "a créé une invitation", invitation_supprimee: "a supprimé une invitation", membre_banni: "a banni", membre_debanni: "a débanni",
      membre_exclu: "a exclu", membre_parti: "est parti", membre_rejoint: "a rejoint la communauté", membre_sourdine: "a mis en sourdine", sourdine_levee: "a levé la sourdine de",
      message_supprime: "a supprimé un message de", role_cree: "a créé un rôle", role_donne: "a donné un rôle à", role_modifie: "a modifié un rôle", role_retire: "a retiré un rôle à",
      role_supprime: "a supprimé un rôle", salon_cree: "a créé un salon", salon_droits: "a changé les droits d'un salon", salon_modifie: "a modifié un salon", salon_supprime: "a supprimé un salon",
    };
    const entrees = await api("GET", `/communautes/${c.id}/journal?limite=100`);
    zone.replaceChildren(el("h3", { texte: "Journal" }), el("p", { classe: "doux", texte: "Les actions de modération, les plus récentes en premier." }),
      entrees.length === 0 ? el("p", { classe: "etat-vide", texte: "Rien pour l'instant." })
        : el("ul", { classe: "admin-liste" }, ...entrees.map((e) => el("li", { classe: "admin-ligne journal-ligne" },
          el("span", { classe: "corps" },
            el("strong", { texte: `${e.acteur_pseudo ?? "Quelqu'un"} ${LIBELLES[e.action] ?? e.action}${e.cible_id && !["membre_rejoint", "membre_parti"].includes(e.action) && D.etat.pseudos.has(e.cible_id) ? ` ${D.pseudoDe(e.cible_id)}` : ""}` }),
            el("span", { classe: "doux", texte: `${jourRelatif(e.cree_le)} à ${heureDe(e.cree_le)}${e.details ? ` · ${e.details}` : ""}` }))))));
  },
};

async function transferer(c, m) {
  if (!c.membres) await A.chargerMembres(c.id);
  const autres = [...c.membres.values()].filter((x) => x.utilisateur.id !== etat.moi.id);
  if (autres.length === 0) return toast("Il n'y a personne d'autre dans la communauté.");
  ouvrirModale({
    titre: "Donner la communauté", classe: "petite",
    contenu(corps, f) {
      const choix = el("select", { classe: "champ", id: "transfert-choix", "aria-label": "Nouveau propriétaire" }, ...autres.map((x) => el("option", { value: x.utilisateur.id, texte: x.utilisateur.pseudo })));
      corps.append(el("div", { classe: "modale-form" },
        el("p", { classe: "modale-texte", texte: "La personne choisie devient propriétaire : elle aura tous les droits, et tu deviendras un membre ordinaire." }), choix,
        el("div", { classe: "modale-actions" },
          el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => f.fermer() }),
          el("button", { type: "button", classe: "bouton danger-plein", texte: "Donner", onClick: async () => {
            const nom = choix.selectedOptions[0].textContent;
            if (!(await confirmer({ titre: `Donner la communauté à ${nom} ?`, texte: "Tu ne pourras pas annuler : seule cette personne pourra te la redonner.", ok: "Donner", danger: true }))) return;
            if (await A.essayer(() => api("POST", `/communautes/${c.id}/transfert`, { utilisateur_id: choix.value }).then(() => true))) { toast(`${nom} est maintenant propriétaire`); f.fermer(); m.fermer(); }
          } }))));
    },
  });
}

export function initAdmin() {
  crochets.ouvrirAdmin = ouvrirAdmin;
  crochets.inviter = ouvrirInviter;
  crochets.parametresSalon = ouvrirParametresSalon;
}
