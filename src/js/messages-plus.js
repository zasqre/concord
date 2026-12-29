// Le menu « + » de la barre d'écriture et tout ce qui va avec :
//   • brouillons (un par salon et par conversation, gardés même quand on change d'écran ou ferme l'appli),
//   • envoyer plus tard (salons : par le serveur ; messages privés : par cet appareil, voir plus bas),
//   • transférer un message, épingler (conversations et messages privés), messages éphémères, sondages.
//
// Les messages privés ne passent jamais par le serveur en clair : leurs brouillons et leurs envois programmés
// sont donc rangés par le cœur Rust, scellés avec la clé du compte (voir local.js), pas dans le navigateur.

import { $, el, toast, heureDe, jourRelatif } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { api, seg, phrase, cmd } from "./reseau.js";
import { enBase64 } from "./images.js";
import { crochets, majBoutonEnvoyer, abreger } from "./chat.js";
import { ouvrirModale, confirmer } from "./modale.js";
import { ouvrirNouveauSondage } from "./sondages.js";
import { ouvrirChoixEmoji } from "./communaute-plus.js";
import { emojisDe } from "./emojis.js";
import { envoyerTexteA } from "./mp.js";
import { chargerLocal, lireLocal, ecrireLocal, oublierLocal, viderMaintenant } from "./local.js";
import {
  NOMS_LOCAUX, brouillonDe, enregistrerBrouillon, convEpinglee, basculerConvEpinglee, epinglesMsg, basculerMsgEpingle,
  ttlDe, definirTtl, DUREES_EPHEMERES, libelleDuree,
} from "./perso.js";

const { etat, PERMS } = D;
const MESSAGE_MAX = 4000;
const PROGRAMMES_MAX = 25;

/* =========================================================
   Où est-on ? (un salon, une conversation privée, ou nulle part)
   ========================================================= */
function contexte() {
  if (etat.vue === "mp") return etat.mp.actuelle ? { genre: "mp", cle: `mp:${etat.mp.actuelle}`, uid: etat.mp.actuelle } : null;
  const salon = D.salonActuel();
  if (etat.vue === "communaute" && salon && salon.genre === "texte") return { genre: "salon", cle: `salon:${salon.id}`, salon };
  return null;
}
const champ = () => $("#texte-message");

/* =========================================================
   Brouillons
   ========================================================= */
let pret = false;        // les données locales de ce compte sont lues
let courant = null;      // la clé du contexte dont le brouillon est dans le champ
let dernierSauve = "";

function synchroBrouillon() {
  if (!pret) return;
  const c = contexte();
  const cle = c?.cle ?? null;
  const f = champ();
  if (cle !== courant) {
    // On a changé de salon ou de conversation : le brouillon de celui-ci remplace le texte du champ.
    courant = cle;
    f.value = cle ? brouillonDe(cle) : "";
    dernierSauve = f.value;
    majBoutonEnvoyer();
    return;
  }
  // Même endroit : le texte a bougé (frappe, envoi réussi, texte rendu après un échec) → on le garde.
  if (cle && f.value !== dernierSauve) {
    dernierSauve = f.value;
    enregistrerBrouillon(cle, f.value);
  }
}

/* =========================================================
   Envoyer plus tard
   ========================================================= */
const MS = { min: 60_000, h: 3_600_000, j: 86_400_000 };
const RETARD_MAX = 24 * MS.h; // un message privé en attente depuis plus longtemps n'est pas envoyé tout seul

const aLaFrancaise = (ts) => `${jourRelatif(ts)} à ${heureDe(ts)}`;

/** Valeur pour <input type="datetime-local"> (heure locale, sans secondes). */
function pourChampDate(ts) {
  const d = new Date(ts - new Date(ts).getTimezoneOffset() * MS.min);
  return d.toISOString().slice(0, 16);
}

function demain9h() {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(9, 0, 0, 0);
  return d.getTime();
}

const programmesMp = () => lireLocal("ui_programmes_mp", []);
const sauverProgrammesMp = (l) => ecrireLocal("ui_programmes_mp", l);

let ordinal = 0;
const idLocal = () => `l${Date.now().toString(36)}${(ordinal++).toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/** Le coup d'œil sur ce qui attend : combien de messages programmés (serveur + cet appareil). */
async function programmesServeur() {
  try { return await api("GET", "/moi/programmes"); } catch { return []; }
}

function ouvrirProgrammer(ctx, texteDepart = "") {
  if (!ctx) return;
  const nomDest = ctx.genre === "mp" ? (etat.pseudos.get(ctx.uid) ?? "cette personne") : `#${ctx.salon.nom}`;
  ouvrirModale({
    titre: "Envoyer plus tard", classe: "modale-plus",
    contenu(corps, m) {
      const texte = el("textarea", { classe: "champ", id: "prog-texte", rows: "4", maxlength: String(MESSAGE_MAX), placeholder: "Ton message…", "aria-label": "Message à envoyer plus tard" });
      texte.value = texteDepart;
      const date = el("input", { classe: "champ", type: "datetime-local", id: "prog-date", "aria-label": "Date et heure d'envoi", required: true });
      const choix = [
        ["Dans 10 minutes", () => Date.now() + 10 * MS.min],
        ["Dans 1 heure", () => Date.now() + MS.h],
        ["Demain à 9 h", demain9h],
      ];
      const puces = el("div", { classe: "puces", role: "group", "aria-label": "Choix rapides" },
        ...choix.map(([t, f]) => el("button", { type: "button", classe: "puce", texte: t, onClick: () => { date.value = pourChampDate(f()); recap(); } })));
      const resume = el("p", { classe: "doux petit-texte", "aria-live": "polite" });
      const erreur = el("p", { classe: "erreur", role: "alert", hidden: true });
      const envoyer = el("button", { type: "submit", classe: "bouton", id: "prog-valider", texte: "Programmer" });
      const recap = () => {
        const ts = date.value ? new Date(date.value).getTime() : NaN;
        resume.textContent = Number.isFinite(ts) ? `Part ${aLaFrancaise(ts).toLowerCase()}.` : "";
      };
      date.addEventListener("input", recap);
      date.min = pourChampDate(Date.now() + MS.min);
      date.max = pourChampDate(Date.now() + 30 * MS.j);
      const note = ctx.genre === "mp"
        ? "Un message privé programmé part depuis cet appareil : Concord doit être ouvert à l'heure dite. Il reste chiffré sur ton appareil en attendant."
        : "Le serveur envoie le message à l'heure dite, même si tu as fermé Concord. Tu peux l'annuler avant.";
      const form = el("form", { classe: "modale-form", autocomplete: "off" },
        el("p", { classe: "doux", texte: `Pour : ${nomDest}` }),
        texte,
        el("span", { classe: "champ-etiquette", texte: "Quand ?" }), puces, date, resume,
        el("p", { classe: "doux petit-texte", texte: note }),
        erreur,
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), envoyer));
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        erreur.hidden = true;
        const t = texte.value.trim();
        const quand = date.value ? new Date(date.value).getTime() : NaN;
        const echec = (msg) => { erreur.textContent = msg; erreur.hidden = false; };
        if (!t) { texte.focus(); return; }
        if (!Number.isFinite(quand)) { echec("Choisis une date et une heure."); return; }
        if (quand < Date.now() + MS.min) { echec("Choisis un moment au moins une minute plus tard."); return; }
        if (quand > Date.now() + 30 * MS.j) { echec("Au plus 30 jours à l'avance."); return; }
        envoyer.disabled = true;
        let ok = false;
        if (ctx.genre === "salon") {
          const r = await A.essayer(() => api("POST", `/salons/${seg(ctx.salon.id)}/programmes`, { texte: t, envoi_le: quand }));
          ok = Boolean(r);
        } else if (programmesMp().length >= PROGRAMMES_MAX) {
          echec(`Tu as déjà ${PROGRAMMES_MAX} messages privés programmés.`);
        } else {
          sauverProgrammesMp([...programmesMp(), { id: idLocal(), uid: ctx.uid, texte: t, envoi_le: quand, cree_le: Date.now() }]);
          ok = true;
        }
        envoyer.disabled = false;
        if (!ok) return;
        // Le texte du champ de saisie (s'il venait de là) est parti dans la file : on le vide.
        if (texteDepart && champ().value.trim() === texteDepart.trim()) { champ().value = ""; majBoutonEnvoyer(); }
        toast(`Message programmé ${aLaFrancaise(quand).toLowerCase()}`);
        m.fermer();
      });
      corps.append(form);
      date.value = pourChampDate(Date.now() + MS.h);
      recap();
      setTimeout(() => (texte.value ? date : texte).focus(), 40);
    },
  });
}

/** La liste de ce qui attend : côté serveur (salons) et sur cet appareil (messages privés). */
async function ouvrirProgrammes() {
  ouvrirModale({
    titre: "Messages programmés", classe: "modale-plus",
    contenu(corps, m) {
      const zone = el("div", { classe: "liste-programmes", "aria-live": "polite" });
      corps.append(zone, el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() })));
      const dessiner = async () => {
        const serveur = await programmesServeur();
        const locaux = programmesMp();
        const lignes = [
          ...serveur.map((p) => ({ cle: `s${p.id}`, quand: p.envoi_le, ou: `#${p.salon_nom} · ${p.communaute_nom}`, texte: p.texte, genre: "serveur", ref: p })),
          ...locaux.map((p) => ({ cle: `l${p.id}`, quand: p.envoi_le, ou: `Message privé · ${etat.pseudos.get(p.uid) ?? "?"}`, texte: p.texte, genre: "mp", ref: p })),
        ].sort((a, b) => a.quand - b.quand);
        if (!zone.isConnected) return;
        if (lignes.length === 0) { zone.replaceChildren(el("p", { classe: "doux", texte: "Aucun message programmé. Utilise le « + » à côté de la zone d'écriture." })); return; }
        zone.replaceChildren(...lignes.map((l) => {
          const enRetard = l.genre === "mp" && (l.ref.en_retard || Date.now() - l.quand > RETARD_MAX);
          return el("div", { classe: "programme" + (enRetard ? " en-retard" : ""), "data-cle": l.cle },
            el("div", { classe: "programme-tete" }, el("strong", { texte: l.ou }), el("span", { classe: "doux", texte: enRetard ? `Prévu ${aLaFrancaise(l.quand).toLowerCase()} · en retard` : aLaFrancaise(l.quand) })),
            el("p", { classe: "programme-texte", texte: abreger(l.texte, 240) }),
            enRetard ? el("p", { classe: "doux petit-texte", texte: "Concord était fermé à l'heure prévue. Rien n'est parti tout seul : à toi de voir." }) : null,
            el("div", { classe: "programme-actions" },
              enRetard ? el("button", { type: "button", classe: "bouton petit", texte: "Envoyer maintenant", onClick: async () => {
                const ok = await A.essayer(() => envoyerTexteA(l.ref.uid, l.ref.texte));
                if (ok) { sauverProgrammesMp(programmesMp().filter((x) => x.id !== l.ref.id)); toast("Message envoyé"); dessiner(); }
              } }) : null,
              el("button", { type: "button", classe: "bouton petit secondaire", texte: l.genre === "serveur" ? "Annuler l'envoi" : "Supprimer", onClick: async () => {
                if (l.genre === "serveur") { const ok = await A.essayer(() => api("DELETE", `/programmes/${seg(l.ref.id)}`)); if (ok === undefined) return; }
                else sauverProgrammesMp(programmesMp().filter((x) => x.id !== l.ref.id));
                dessiner();
              } })));
        }));
      };
      zone.replaceChildren(el("p", { classe: "doux", texte: "Chargement…" }));
      dessiner();
    },
  });
}

/* ---------- Envoi des messages privés programmés (depuis cet appareil) ---------- */
let envoiEnCours = false;
const echecs = new Map(); // id → { n, apres }

async function traiterProgrammesMp() {
  if (!pret || envoiEnCours || !etat.moi) return;
  const maintenant = Date.now();
  const dus = programmesMp().filter((p) => p.envoi_le <= maintenant && !p.en_retard);
  if (dus.length === 0) return;
  envoiEnCours = true;
  try {
    for (const p of dus) {
      if (maintenant - p.envoi_le > RETARD_MAX) {
        // Concord était fermé bien trop longtemps : on ne l'envoie pas à l'improviste, on le signale.
        sauverProgrammesMp(programmesMp().map((x) => (x.id === p.id ? { ...x, en_retard: true } : x)));
        toast("Un message programmé est en retard : ouvre « Messages programmés » pour décider.", 5000);
        continue;
      }
      const e = echecs.get(p.id);
      if (e && e.apres > maintenant) continue;
      try {
        await envoyerTexteA(p.uid, p.texte);
        sauverProgrammesMp(programmesMp().filter((x) => x.id !== p.id));
        echecs.delete(p.id);
      } catch (err) {
        const n = (e?.n ?? 0) + 1;
        echecs.set(p.id, { n, apres: Date.now() + Math.min(5 * MS.min, 15_000 * n) });
        if (n === 3) toast(`Un message programmé pour ${etat.pseudos.get(p.uid) ?? "quelqu'un"} n'est pas parti : ${phrase(err)}`, 6000);
      }
    }
  } finally {
    envoiEnCours = false;
  }
}

/* =========================================================
   Transférer
   ========================================================= */
function ouvrirTransfert({ texte, de, depuisMp = false }) {
  const corpsTransfert = `↪ Transféré de ${de} :\n${texte}`;
  const final = corpsTransfert.length > MESSAGE_MAX ? `${corpsTransfert.slice(0, MESSAGE_MAX - 1)}…` : corpsTransfert;
  ouvrirModale({
    titre: "Transférer le message", classe: "modale-plus",
    contenu(corps, m) {
      const cherche = el("input", { classe: "champ", type: "search", placeholder: "Chercher une personne ou un salon…", "aria-label": "Chercher une destination" });
      const liste = el("div", { classe: "destinations", role: "list" });
      const aperçu = el("blockquote", { classe: "transfert-apercu", texte: abreger(texte, 200) });
      const avertissement = depuisMp
        ? el("p", { classe: "avert petit-avert", role: "note" }, iconeEl("avertissement"), el("span", { texte: "Ce message est privé. Dans un salon, il sera lisible par ses membres et par le serveur ; vers une autre conversation privée, il reste chiffré." }))
        : null;

      const destinations = () => {
        const dm = [...new Set(etat.mp.conversations)].map((uid) => ({ genre: "mp", uid, nom: etat.pseudos.get(uid) ?? "?", detail: "Message privé" }));
        const salons = [];
        for (const c of etat.communautes ?? []) {
          for (const s of D.salonsDe(c)) {
            if (s.genre === "texte" && D.peut(s.mes_permissions, PERMS.ENVOYER_MESSAGES)) salons.push({ genre: "salon", id: s.id, nom: `#${s.nom}`, detail: c.nom });
          }
        }
        return [...dm, ...salons];
      };
      const dessiner = () => {
        const q = cherche.value.trim().toLowerCase();
        const l = destinations().filter((d) => !q || `${d.nom} ${d.detail}`.toLowerCase().includes(q));
        liste.replaceChildren(...(l.length === 0 ? [el("p", { classe: "doux", texte: "Aucune destination." })] : l.slice(0, 60).map((d) =>
          el("button", { type: "button", classe: "destination", role: "listitem", onClick: async (e) => {
            const b = e.currentTarget;
            b.disabled = true;
            const ok = await A.essayer(async () => {
              if (d.genre === "mp") await envoyerTexteA(d.uid, final);
              else await api("POST", `/salons/${seg(d.id)}/messages`, { texte: final, nonce: crypto.randomUUID().replaceAll("-", "").slice(0, 24) });
              return true;
            });
            b.disabled = false;
            if (ok) { toast(`Transféré à ${d.nom}`); m.fermer(); }
          } }, el("strong", { texte: d.nom }), el("span", { classe: "doux", texte: d.detail })))));
      };
      cherche.addEventListener("input", dessiner);
      corps.append(aperçu, avertissement, cherche, liste);
      dessiner();
      setTimeout(() => cherche.focus(), 40);
    },
  });
}

/* =========================================================
   Épingles et messages éphémères (messages privés)
   ========================================================= */
function voirEpingles(uid) {
  ouvrirModale({
    titre: "Messages épinglés", classe: "modale-plus",
    contenu(corps, m) {
      const zone = el("div", { classe: "liste-programmes" });
      const dessiner = () => {
        const ids = epinglesMsg(uid);
        zone.replaceChildren(...(ids.length === 0 ? [el("p", { classe: "doux", texte: "Plus aucun message épinglé." })] : ids.map((id) =>
          el("div", { classe: "programme", "data-id": id },
            el("p", { classe: "programme-texte", "data-epingle-texte": id, texte: "…" }),
            el("div", { classe: "programme-actions" },
              el("button", { type: "button", classe: "bouton petit", texte: "Aller au message", onClick: () => { m.fermer(); crochets.allerAuMessageMp?.(uid, id); } }),
              el("button", { type: "button", classe: "bouton petit secondaire", texte: "Retirer", onClick: () => { basculerMsgEpingle(uid, id); dessiner(); } }))))));
        // Le texte vient de la liste déjà chargée à l'écran.
        for (const n of zone.querySelectorAll("[data-epingle-texte]")) {
          const src = document.querySelector(`#messages [data-id="${CSS.escape(n.dataset.epingleTexte)}"] .bulle`);
          n.textContent = src ? abreger(src.textContent, 240) : "(message plus affiché : « Aller au message » le retrouve)";
        }
      };
      corps.append(zone, el("p", { classe: "doux petit-texte", texte: "Les épingles sont pour toi seulement : l'autre personne ne les voit pas." }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() })));
      dessiner();
    },
  });
}

function ouvrirEphemeres(uid, choisie = null) {
  const nom = etat.pseudos.get(uid) ?? "cette personne";
  if (choisie !== null) { definirTtl(uid, choisie); toast(choisie ? `Messages éphémères : ${libelleDuree(choisie).toLowerCase()}` : "Messages éphémères désactivés"); return; }
  ouvrirModale({
    titre: "Messages éphémères", classe: "modale-plus",
    contenu(corps, m) {
      const actuel = ttlDe(uid);
      const choix = DUREES_EPHEMERES.map(([v, t]) => el("label", { classe: "case-ligne" },
        el("input", { type: "radio", name: "ephemere", value: String(v), checked: v === actuel }), el("span", { texte: t })));
      const form = el("form", { classe: "modale-form" },
        el("p", { texte: `Les messages que tu envoies à ${nom} s'effaceront chez vous deux après ce délai, fichiers compris.` }),
        ...choix,
        el("p", { classe: "doux petit-texte", texte: "Ça ne protège pas contre une capture d'écran ni contre quelqu'un qui recopie le message. Les messages déjà envoyés ne changent pas. Ce réglage ne s'applique qu'à toi : si tu veux que les deux côtés soient éphémères, l'autre personne peut l'activer aussi." }),
        el("div", { classe: "modale-actions" }, el("button", { type: "button", classe: "bouton secondaire", texte: "Annuler", onClick: () => m.fermer() }), el("button", { type: "submit", classe: "bouton", texte: "Enregistrer" })));
      form.addEventListener("submit", (e) => {
        e.preventDefault();
        const v = Number(form.querySelector('input[name="ephemere"]:checked')?.value ?? 0);
        definirTtl(uid, v);
        toast(v ? `Messages éphémères : ${libelleDuree(v).toLowerCase()}` : "Messages éphémères désactivés");
        m.fermer();
      });
      corps.append(form);
    },
  });
}

/* =========================================================
   Le menu « + »
   ========================================================= */
let menu = null;

function fermerMenu() {
  if (!menu) return;
  menu.remove();
  menu = null;
  $("#bouton-plus")?.setAttribute("aria-expanded", "false");
}

async function nbProgrammes() {
  return (await programmesServeur()).length + programmesMp().length;
}

function ouvrirMenu() {
  const c = contexte();
  const bouton = $("#bouton-plus");
  if (!c || bouton.disabled) return;
  fermerMenu();
  const entree = (icone, texte, fn, extra = {}) =>
    el("button", { type: "button", role: "menuitem", classe: "menu-item", onClick: () => { fermerMenu(); fn(); }, ...extra }, iconeEl(icone), el("span", { texte }));
  const texteSaisi = champ().value;
  const items = [];
  if (c.genre === "salon") {
    if (D.peut(c.salon.mes_permissions, PERMS.ENVOYER_MESSAGES)) items.push(entree("sondage", "Créer un sondage", () => ouvrirNouveauSondage(c.salon), { id: "plus-sondage" }));
    const comm = D.communauteActuelle();
    if (comm && emojisDe(comm.id).size > 0) {
      items.push(entree("sourire", "Émojis de la communauté…", () => ouvrirChoixEmoji(comm, (t) => {
        const f = champ();
        const pos = f.selectionStart ?? f.value.length;
        f.value = `${f.value.slice(0, pos)}${t}${f.value.slice(f.selectionEnd ?? pos)}`;
        f.focus();
        f.setSelectionRange(pos + t.length, pos + t.length);
        f.dispatchEvent(new Event("input", { bubbles: true }));
      }), { id: "plus-emojis" }));
    }
  } else {
    items.push(entree("epingle", convEpinglee(c.uid) ? "Désépingler la conversation" : "Épingler la conversation", () => basculerConvEpinglee(c.uid), { id: "plus-epingler-conv" }));
    items.push(entree("sablier", ttlDe(c.uid) ? `Messages éphémères (${libelleDuree(ttlDe(c.uid)).toLowerCase()})` : "Messages éphémères…", () => ouvrirEphemeres(c.uid), { id: "plus-ephemeres" }));
    items.push(entree("telecharger", "Exporter cette conversation (.txt)", () => exporterConversation(c.uid), { id: "plus-exporter" }));
  }
  items.push(entree("horloge", "Envoyer plus tard…", () => ouvrirProgrammer(c, texteSaisi), { id: "plus-programmer" }));
  const liste = entree("calendrier", "Messages programmés", () => ouvrirProgrammes(), { id: "plus-programmes" });
  items.push(liste);

  menu = el("div", { classe: "menu-plus", role: "menu", id: "menu-plus", "aria-label": "Plus d'actions" }, ...items);
  document.body.append(menu);
  bouton.setAttribute("aria-expanded", "true");
  const r = bouton.getBoundingClientRect();
  const largeur = Math.min(280, window.innerWidth - 16);
  menu.style.width = `${largeur}px`;
  menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - largeur - 8))}px`;
  menu.style.bottom = `${Math.max(8, window.innerHeight - r.top + 8)}px`;
  menu.querySelector("button")?.focus({ preventScroll: true });
  // Le nombre de messages programmés, quand on l'a (sans retarder l'ouverture du menu).
  nbProgrammes().then((n) => { if (menu && n > 0) liste.append(el("span", { classe: "menu-compte", texte: String(n) })); });
}

function brancherMenu() {
  const bouton = $("#bouton-plus");
  bouton.addEventListener("click", (e) => { e.stopPropagation(); if (menu) fermerMenu(); else ouvrirMenu(); });
  document.addEventListener("click", (e) => { if (menu && !menu.contains(e.target) && !e.target.closest("#bouton-plus")) fermerMenu(); });
  document.addEventListener("keydown", (e) => {
    if (!menu) return;
    if (e.key === "Escape") { fermerMenu(); bouton.focus(); e.stopPropagation(); return; }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const l = [...menu.querySelectorAll("button")];
      const i = l.indexOf(document.activeElement);
      l[(i + (e.key === "ArrowDown" ? 1 : -1) + l.length) % l.length]?.focus();
    }
  }, true);
  window.addEventListener("resize", fermerMenu);
}

/** Le bouton « + » n'a de sens que dans un salon texte ou une conversation, et seulement si on peut y écrire. */
function majBouton() {
  const b = $("#bouton-plus");
  if (!b) return;
  const c = contexte();
  const peut = c && (c.genre === "mp" || D.peut(c.salon.mes_permissions, PERMS.ENVOYER_MESSAGES)) && !champ().disabled;
  b.hidden = !c;
  b.disabled = !peut;
  if (!peut) fermerMenu();
}

/* =========================================================
   Exporter une conversation privée
   ========================================================= */
const lienHeure = new Intl.DateTimeFormat("fr-FR", { dateStyle: "short", timeStyle: "short" });

/** Le texte de l'export : un message par ligne, avec l'heure. Les fichiers et vocaux sont nommés, pas inclus. */
export function texteExport(messages, { moi, autre, maintenant = Date.now() }) {
  const lignes = [
    `Conversation Concord avec ${autre}`,
    `Exportée le ${lienHeure.format(maintenant)} par ${moi}.`,
    "Ce sont les messages gardés sur cet appareil : ceux qui se sont effacés tout seuls (messages éphémères) n'y sont plus. Les fichiers et les messages vocaux ne sont pas inclus.",
    "",
  ];
  for (const m of messages) {
    const qui = m.de_moi ? moi : autre;
    const piece = m.piece ? (m.piece.genre?.startsWith("audio/") && m.piece.duree_ms != null ? "(message vocal)" : `(fichier : ${m.piece.nom})`) : "";
    const texte = [m.texte, piece].filter(Boolean).join(" ");
    const [premiere, ...suite] = String(texte).split("\n");
    lignes.push(`[${lienHeure.format(m.cree_le)}] ${qui} : ${premiere}`, ...suite.map((l) => `    ${l}`));
  }
  return `${lignes.join("\n")}\n`;
}

async function exporterConversation(uid) {
  const autre = D.pseudoDe(uid);
  try {
    const messages = await cmd("mp_toutes", { avec: uid });
    if (!messages.length) { toast("Cette conversation est vide : rien à exporter."); return; }
    const texte = texteExport(messages, { moi: etat.moi.pseudo, autre });
    const d = new Date();
    const p = (n) => String(n).padStart(2, "0");
    const nom = `Concord messages avec ${autre} ${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}.txt`;
    const r = await cmd("enregistrer_local", { nom, donnees: await enBase64(new Blob([texte], { type: "text/plain;charset=utf-8" })) });
    toast(`Conversation exportée : ${r.chemin}`, 9000);
  } catch (e) { toast(phrase(e)); }
}

/* =========================================================
   Démarrage
   ========================================================= */
export function initMessagesPlus() {
  brancherMenu();
  crochets.transferer = ouvrirTransfert;
  crochets.voirEpingles = voirEpingles;
  crochets.reglerEphemeres = (uid, secondes) => ouvrirEphemeres(uid, secondes);
  crochets.ouvrirProgrammes = ouvrirProgrammes;

  // Les données de ce compte sont lues dès qu'on est connecté ; on les oublie à la déconnexion.
  const charger = async () => {
    if (!etat.moi || pret) return;
    const nouveau = await chargerLocal(etat.moi.id, NOMS_LOCAUX).catch(() => false);
    if (!etat.moi) return;
    pret = true;
    courant = null; // force la relecture du brouillon du salon ouvert
    if (nouveau) { D.notifier("brouillons"); D.notifier("epingles"); D.notifier("ephemeres"); }
    synchroBrouillon();
  };
  D.abonner("moi", charger);
  D.abonner("tout", async () => {
    pret = false;
    courant = null;
    dernierSauve = "";
    fermerMenu();
    await oublierLocal();
  });
  D.abonner("salon", () => { synchroBrouillon(); majBouton(); });
  D.abonner("communautes", majBouton);
  champ().addEventListener("input", () => { synchroBrouillon(); });
  setInterval(() => { synchroBrouillon(); majBouton(); }, 150);
  setInterval(traiterProgrammesMp, 5000);
  window.addEventListener("pagehide", () => { viderMaintenant(); });
}
