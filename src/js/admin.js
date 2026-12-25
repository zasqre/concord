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

const { etat, PERMS } = D;
const PERM_ADMIN = PERMS.GERER_COMMUNAUTE | PERMS.GERER_ROLES | PERMS.GERER_SALONS | PERMS.EXCLURE | PERMS.BANNIR | PERMS.METTRE_EN_SOURDINE | PERMS.VOIR_JOURNAL | PERMS.CREER_INVITATION;

/** [bit, nom, aide, délicate ?] : tout ce qu'un rôle peut permettre. */
export const LISTE_PERMS = [
  [PERMS.VOIR_SALON, "Voir les salons", "Voir qu'ils existent et y entrer.", false],
  [PERMS.LIRE_HISTORIQUE, "Lire l'historique", "Voir les messages d'avant son arrivée.", false],
  [PERMS.ENVOYER_MESSAGES, "Envoyer des messages", "", false],
  [PERMS.REAGIR, "Ajouter des réactions", "", false],
  [PERMS.GERER_MESSAGES, "Gérer les messages", "Supprimer les messages des autres.", true],
  [PERMS.CONNEXION_VOCALE, "Rejoindre les salons vocaux", "", false],
  [PERMS.PARLER, "Parler", "Sinon, on écoute seulement.", false],
  [PERMS.VIDEO, "Activer la caméra", "", false],
  [PERMS.PARTAGE_ECRAN, "Partager son écran", "", false],
  [PERMS.COUPER_AUTRES, "Couper le micro des autres", "Dans un salon vocal.", true],
  [PERMS.CREER_INVITATION, "Créer des invitations", "", false],
  [PERMS.EXCLURE, "Exclure des membres", "", true],
  [PERMS.BANNIR, "Bannir des membres", "", true],
  [PERMS.METTRE_EN_SOURDINE, "Mettre en sourdine", "Empêcher quelqu'un d'écrire un moment.", true],
  [PERMS.GERER_SALONS, "Gérer les salons", "Créer, renommer, supprimer, régler les droits.", true],
  [PERMS.GERER_ROLES, "Gérer les rôles", "Créer des rôles et les donner.", true],
  [PERMS.GERER_COMMUNAUTE, "Gérer la communauté", "La renommer.", true],
  [PERMS.VOIR_JOURNAL, "Voir le journal", "Qui a fait quoi.", false],
  [PERMS.ADMINISTRATEUR, "Administrateur", "Tous les droits, et ignore les réglages des salons.", true],
];

const COULEURS = ["#c0392b", "#d9822b", "#c9a227", "#4f8a55", "#2a8c8c", "#3b73b9", "#7b5ea7", "#c2548b"];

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
   Invitations
   ========================================================= */
async function copier(texte) {
  try {
    await navigator.clipboard.writeText(texte);
    toast("Copié !");
  } catch {
    toast("Sélectionne le code pour le copier.");
  }
}

const DUREES = [["3600", "1 heure"], ["86400", "1 jour"], ["604800", "7 jours"], ["2592000", "30 jours"], ["", "Sans limite"]];
const USAGES = [["1", "1 personne"], ["5", "5 personnes"], ["10", "10 personnes"], ["25", "25 personnes"], ["", "Sans limite"]];

function formulaireInvitation(c, quandCree) {
  const duree = el("select", { classe: "champ", id: "invit-duree", "aria-label": "Durée de validité" }, ...DUREES.map(([v, t]) => el("option", { value: v, texte: `Valable : ${t.toLowerCase()}` })));
  duree.value = "604800";
  const usages = el("select", { classe: "champ", id: "invit-usages", "aria-label": "Nombre d'utilisations" }, ...USAGES.map(([v, t]) => el("option", { value: v, texte: `Utilisable par : ${t.toLowerCase()}` })));
  usages.value = "";
  const bouton = el("button", { type: "submit", classe: "bouton", texte: "Créer un code" });
  const form = el("form", { classe: "grille-champs", autocomplete: "off" }, duree, usages, el("div", { classe: "ligne" }, bouton));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    bouton.disabled = true;
    const inv = await A.essayer(() => api("POST", `/communautes/${c.id}/invitations`, {
      ...(usages.value ? { utilisations_max: Number(usages.value) } : {}), ...(duree.value ? { duree_s: Number(duree.value) } : {}),
    }));
    bouton.disabled = false;
    if (inv) quandCree(inv);
  });
  return form;
}

export function ouvrirInviter() {
  const c = comm();
  if (!c) return;
  ouvrirModale({
    titre: "Inviter des personnes", classe: "",
    contenu(corps, m) {
      const zone = el("div", { id: "zone-invitation" });
      const montrer = (inv) => {
        zone.replaceChildren(
          el("p", { classe: "modale-texte", texte: "Envoie ce code à ceux que tu veux inviter. Ils le collent dans « Rejoindre avec un code »." }),
          el("div", { classe: "jeton-copie" },
            el("code", { classe: "code code-invit", id: "code-genere", texte: inv.code }),
            el("button", { type: "button", classe: "bouton petit", texte: "Copier", onClick: () => copier(inv.code) })),
          el("p", { classe: "doux petit-texte", texte: `${inv.utilisations_max ? `Utilisable ${inv.utilisations_max} fois` : "Utilisable sans limite"}${inv.expire_le ? `, jusqu'au ${dateLongue(inv.expire_le)}` : ", sans date de fin"}.` }),
          el("div", { classe: "modale-actions" },
            el("button", { type: "button", classe: "bouton secondaire", texte: "Nouveau code", onClick: formulaire }),
            el("button", { type: "button", classe: "bouton", texte: "Terminé", onClick: () => m.fermer() }))
        );
      };
      const formulaire = () => {
        zone.replaceChildren(
          el("p", { classe: "modale-texte", texte: `Crée un code pour inviter dans « ${c.nom} ».` }),
          formulaireInvitation(c, montrer)
        );
      };
      formulaire();
      corps.append(zone);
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
      const lent = el("select", { classe: "champ", id: "salon-lent", "aria-label": "Mode lent" }, ...LENT.map(([v, t]) => el("option", { value: v, texte: `Mode lent : ${t.toLowerCase()}` })));
      lent.value = String(salon.mode_lent_s);
      const enreg = el("button", { type: "submit", classe: "bouton", texte: "Enregistrer" });
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("label", { classe: "champ-etiquette", texte: "Nom" }), nom,
        el("label", { classe: "champ-etiquette", texte: "Sujet" }), sujet,
        salon.genre === "texte" ? lent : null,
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
        el("div", { classe: "ligne" }, droits,
          el("button", { type: "button", classe: "bouton-rond petit", title: "Monter", "aria-label": "Monter le salon", onClick: () => monter(-1) }, iconeEl("chevron")),
          el("button", { type: "button", classe: "bouton-rond petit", title: "Descendre", "aria-label": "Descendre le salon", onClick: () => monter(1) }, iconeEl("chevron"))),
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
      const bitsSalon = LISTE_PERMS.filter(([b]) => b & (PERMS.VOIR_SALON | PERMS.ENVOYER_MESSAGES | PERMS.LIRE_HISTORIQUE | PERMS.REAGIR | PERMS.GERER_MESSAGES | PERMS.CONNEXION_VOCALE | PERMS.PARLER | PERMS.VIDEO | PERMS.PARTAGE_ECRAN | PERMS.COUPER_AUTRES));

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
        ["invitations", "Invitations", "lien", () => D.peut(c.mes_permissions, PERMS.CREER_INVITATION)],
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
    const nom = el("input", { classe: "champ", id: "adm-nom", type: "text", maxlength: "32", value: c.nom, "aria-label": "Nom de la communauté", disabled: !D.peut(c.mes_permissions, PERMS.GERER_COMMUNAUTE) });
    const bouton = el("button", { type: "submit", classe: "bouton", texte: "Enregistrer", disabled: !D.peut(c.mes_permissions, PERMS.GERER_COMMUNAUTE) });
    const form = el("form", { classe: "grille-champs", autocomplete: "off" }, nom, el("div", { classe: "ligne" }, bouton));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const ok = await A.essayer(() => api("PATCH", `/communautes/${c.id}`, { nom: nom.value.trim() }).then(() => true));
      if (ok) toast("Nom enregistré");
    });
    const proprietaire = D.nomAffiche(c.proprietaire_id);
    zone.replaceChildren(
      el("h3", { texte: "Vue d'ensemble" }),
      el("section", { classe: "bloc" }, el("h4", { texte: "Nom" }), form),
      blocRegles(c),
      el("section", { classe: "bloc" },
        el("p", { classe: "doux", texte: `${c.nb_membres} membre${c.nb_membres > 1 ? "s" : ""} · créée le ${dateLongue(c.cree_le)}` }),
        el("p", { classe: "doux", texte: `Propriétaire : ${proprietaire}` })),
      proprio(c)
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
  roles(zone, { c }) {
    let choisi = null;
    const dessiner = () => {
      const role = c.roles.find((r) => r.id === choisi);
      zone.replaceChildren(
        el("div", { classe: "admin-entete" }, el("h3", { texte: "Rôles" }),
          el("button", { type: "button", classe: "bouton petit", id: "nouveau-role", texte: "Nouveau rôle", onClick: async () => {
            const nom = await demander({ titre: "Nouveau rôle", etiquette: "Nom du rôle", maxlength: 32, ok: "Créer", placeholder: "ex : Modérateur" });
            if (!nom) return;
            const r = await A.essayer(() => api("POST", `/communautes/${c.id}/roles`, { nom: nom.trim() }));
            if (r) { D.appliquerEvenement({ t: "role_maj", d: r }); choisi = r.id; dessiner(); }
          } })),
        el("p", { classe: "doux", texte: "Plus un rôle est haut dans la liste, plus il a de poids : on ne peut gérer que les rôles et les membres situés en dessous du sien." }),
        el("ul", { classe: "admin-liste" }, ...c.roles.map((r, i) => el("li", { classe: "admin-ligne" + (r.id === choisi ? " selectionnee" : "") },
          el("span", { classe: "corps" }, el("span", { classe: "etiquette-role", vars: { "--rc": r.couleur || "var(--texte-faible)" } }, el("i"), el("strong", { texte: r.defaut ? "Tout le monde" : r.nom }))),
          el("span", { classe: "actions" },
            !r.defaut ? el("button", { type: "button", classe: "bouton-rond petit", title: "Monter", "aria-label": `Monter ${r.nom}`, disabled: i === 0, onClick: () => decaler(r, 1) }, iconeEl("chevron")) : null,
            !r.defaut ? el("button", { type: "button", classe: "bouton-rond petit", title: "Descendre", "aria-label": `Descendre ${r.nom}`, disabled: i >= c.roles.length - 2, onClick: () => decaler(r, -1) }, iconeEl("chevron")) : null,
            el("button", { type: "button", classe: "bouton-rond petit", title: "Modifier", "aria-label": `Modifier ${r.defaut ? "tout le monde" : r.nom}`, onClick: () => { choisi = r.id; dessiner(); } }, iconeEl("crayon")))))),
        role ? editeurRole(role) : null
      );
    };
    const decaler = async (r, delta) => { await A.essayer(() => api("PATCH", `/communautes/${c.id}/roles/${r.id}`, { position: r.position + delta })); };
    const editeurRole = (r) => {
      let perms = r.permissions, couleur = r.couleur;
      const nom = el("input", { classe: "champ", id: "role-nom", type: "text", maxlength: "32", value: r.defaut ? "Tout le monde" : r.nom, disabled: r.defaut, "aria-label": "Nom du rôle" });
      const pastilles = el("div", { classe: "couleurs", role: "group", "aria-label": "Couleur" });
      const pastillesDessiner = () => pastilles.replaceChildren(
        el("button", { type: "button", classe: "aucune", "aria-pressed": String(!couleur), title: "Aucune couleur", "aria-label": "Aucune couleur", texte: "∅", onClick: () => { couleur = ""; pastillesDessiner(); } }),
        ...COULEURS.map((col) => el("button", { type: "button", vars: { "--c": col }, "aria-pressed": String(couleur === col), title: col, "aria-label": `Couleur ${col}`, onClick: () => { couleur = col; pastillesDessiner(); } })));
      pastillesDessiner();
      const liste = el("div", { classe: "rouleau-perms" }, ...LISTE_PERMS.map(([bit, titre, aide, delicate]) => {
        const i = el("input", { type: "checkbox", id: `perm-${bit}`, "aria-label": titre });
        i.checked = (perms & bit) !== 0;
        i.addEventListener("change", () => { perms = i.checked ? perms | bit : perms & ~bit; });
        return el("label", { classe: "perm" + (delicate ? " dangereuse" : ""), for: i.id },
          el("span", { classe: "t" }, el("strong", { texte: titre }), aide ? el("span", { classe: "doux", texte: aide }) : null),
          el("span", { classe: "interrupteur" }, i, el("span", { classe: "piste-inter" })));
      }));
      const enreg = el("button", { type: "button", classe: "bouton", id: "role-enregistrer", texte: "Enregistrer le rôle", onClick: async () => {
        const ok = await A.essayer(() => api("PATCH", `/communautes/${c.id}/roles/${r.id}`, { ...(r.defaut ? {} : { nom: nom.value.trim() }), couleur, permissions: perms }).then(() => true));
        if (ok) toast("Rôle enregistré");
      } });
      return el("section", { classe: "bloc" }, el("h4", { texte: r.defaut ? "Droits de tout le monde" : `Rôle « ${r.nom} »` }),
        !r.defaut ? el("div", { classe: "grille-champs" }, nom, pastilles) : null,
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
          avatar(u.pseudo, 34),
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
    const dessiner = (liste) => zone.replaceChildren(
      el("h3", { texte: "Invitations" }),
      el("section", { classe: "bloc" }, formulaireInvitation(c, (inv) => { toast("Code créé"); dessiner([inv, ...liste]); })),
      liste.length === 0 ? el("p", { classe: "etat-vide", texte: "Aucune invitation active." })
        : el("ul", { classe: "admin-liste" }, ...liste.map((i) => el("li", { classe: "admin-ligne" },
          el("span", { classe: "corps" }, el("strong", { classe: "code-invit", texte: i.code }),
            el("span", { classe: "doux", texte: `${i.utilisations}${i.utilisations_max ? ` / ${i.utilisations_max}` : ""} utilisation${i.utilisations > 1 ? "s" : ""} · ${i.expire_le ? `expire le ${dateLongue(i.expire_le)}` : "sans date de fin"}` })),
          el("span", { classe: "actions" },
            el("button", { type: "button", classe: "bouton-rond petit", title: "Copier", "aria-label": "Copier le code", onClick: () => copier(i.code) }, iconeEl("copier")),
            el("button", { type: "button", classe: "bouton-rond petit", title: "Supprimer", "aria-label": "Supprimer ce code", onClick: async () => {
              if (await A.essayer(() => api("DELETE", `/invitations/${seg(i.code)}`).then(() => true))) dessiner(liste.filter((x) => x !== i));
            } }, iconeEl("corbeille")))))));
    dessiner(await api("GET", `/communautes/${c.id}/invitations`));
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
