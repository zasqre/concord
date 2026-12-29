// Hors ligne : un message écrit quand la connexion est coupée n'est pas perdu. Il attend ici, sur cet appareil
// (rangé avec les autres petites données locales, scellé comme elles), puis part tout seul au retour du réseau.
//
// Ce qui est gardé : du texte, pour un salon ou une conversation privée. Les fichiers et les messages vocaux ne sont
// pas gardés (trop lourds, et leur envoi doit se voir) : là, Concord dit simplement que ça n'a pas marché.
//
// Pas de doublon : pour un salon, le serveur reconnaît le même « nonce » et ne publie le message qu'une fois, même si
// la première tentative était en fait arrivée. Pour un message privé, il reste un risque minuscule (la réponse s'est
// perdue alors que le message est parti) : on l'accepte plutôt que de perdre un message.
//
// Prudence : un message qui attend depuis plus de 24 h ne part pas tout seul (il peut ne plus avoir de sens) ;
// et si le serveur le refuse (salon supprimé, plus le droit d'écrire…), il reste dans la liste avec la raison.

import { $, el, toast } from "./outils.js";
import * as D from "./donnees.js";
import { api, seg, phrase, ErreurConcord } from "./reseau.js";
import { ouvrirModale, confirmer } from "./modale.js";
import { chargerLocal, lireLocal, ecrireLocal } from "./local.js";
import { NOMS_LOCAUX } from "./perso.js";

const { etat } = D;

export const MAX_EN_ATTENTE = 30;
export const TROP_ANCIEN_MS = 24 * 3600 * 1000;
const NOM = "ui_file_envoi";

let envoyerMp = null;      // fourni par mp.js (initSortie)
let envoiEnCours = false;
let minuteur = null;
let dernierRappel = 0;

export const nouveauNonce = () => crypto.randomUUID().replaceAll("-", "").slice(0, 24);

/** Vrai si l'échec vient d'une connexion coupée (et pas d'un refus du serveur). */
export const horsLigne = (e) => e instanceof ErreurConcord && e.genre === "reseau";

const abreger = (t, n) => (t.length > n ? `${t.slice(0, n - 1)}…` : t);
const file = () => lireLocal(NOM, []);
function sauver(liste) {
  ecrireLocal(NOM, liste);
  majBandeau();
  D.notifier("sortie");
}

export const enAttente = () => file().length;

/** Un message qui ne part pas tout seul : refusé par le serveur, ou écrit il y a plus d'un jour (sauf si la personne l'a accepté). */
const estBloque = (m) => Boolean(m.erreur) || (Date.now() - m.cree_le > TROP_ANCIEN_MS && !m.accepte);

/** Range un message pour plus tard. Renvoie faux si la file est pleine. */
function garder(entree) {
  const l = file();
  if (l.length >= MAX_EN_ATTENTE) return false;
  sauver([...l, { id: crypto.randomUUID(), cree_le: Date.now(), ...entree }]);
  armer();
  return true;
}

/**
 * Envoie, ou garde le message si la connexion est coupée.
 * `entree` : { genre: "salon" | "mp", cible, texte, reponse_a?, nonce? }. `envoyer` fait le vrai envoi.
 * Renvoie ce que renvoie `envoyer`, ou { garde: true } si le message attend.
 */
export async function envoyerOuGarder(entree, envoyer) {
  try {
    return await envoyer();
  } catch (e) {
    if (!horsLigne(e)) throw e;
    if (!garder(entree)) throw new ErreurConcord({ message: `Pas de connexion, et ${MAX_EN_ATTENTE} messages attendent déjà. Attends le retour du réseau.`, genre: "interne" });
    if (Date.now() - dernierRappel > 15000) toast("Pas de connexion : ton message partira dès qu'elle revient.", 4500); // une fois, pas à chaque message
    dernierRappel = Date.now();
    return { garde: true };
  }
}

/* ---------- Envoi de ce qui attend ---------- */
async function envoyerUn(m) {
  if (m.genre === "salon") {
    const corps = { texte: m.texte, nonce: m.nonce };
    if (m.reponse_a) corps.reponse_a = m.reponse_a;
    D.ajouterMessage(await api("POST", `/salons/${seg(m.cible)}/messages`, corps));
  } else {
    if (!envoyerMp) throw new ErreurConcord({ message: "Messages privés pas encore prêts.", genre: "interne" });
    await envoyerMp(m.cible, m.texte);
  }
}

const retirer = (id) => sauver(file().filter((x) => x.id !== id));
const noter = (id, suite) => sauver(file().map((x) => (x.id === id ? { ...x, ...suite } : x)));

/** Envoie, dans l'ordre, ce qui attend. S'arrête dès que la connexion est de nouveau coupée. */
export async function envoyerLaFile() {
  if (envoiEnCours || !etat.moi || !etat.enLigne) return;
  envoiEnCours = true;
  let partis = 0;
  try {
    for (const m of [...file()]) {
      if (estBloque(m)) continue; // à la personne de décider
      try {
        await envoyerUn(m);
        retirer(m.id);
        partis++;
      } catch (e) {
        if (horsLigne(e)) break;
        noter(m.id, { erreur: phrase(e) });
      }
    }
  } finally {
    envoiEnCours = false;
  }
  if (partis > 0) toast(partis === 1 ? "Ton message en attente est parti." : `Tes ${partis} messages en attente sont partis.`, 3500);
  if (file().some((m) => !estBloque(m))) armer(); // il en reste : on réessaiera
}

/** Réessaie de temps en temps tant que des messages attendent (au cas où l'événement « retour du réseau » aurait manqué). */
function armer() {
  clearTimeout(minuteur);
  minuteur = setTimeout(() => { envoyerLaFile(); }, 15000);
}

/* ---------- Ce que voit la personne ---------- */
function etiquette(m) {
  if (m.genre === "mp") return `Message privé · ${D.pseudoDe(m.cible) ?? "?"}`;
  const s = D.trouverSalon(m.cible);
  return s ? `#${s.nom}` : "Salon";
}

function majBandeau() {
  const b = $("#bandeau-sortie");
  if (!b) return;
  const l = file();
  b.hidden = l.length === 0 || !etat.moi;
  if (b.hidden) return;
  const bloques = l.filter(estBloque).length;
  const libres = l.length - bloques;
  const s = (n) => (n > 1 ? "s" : "");
  const partie = libres > 0
    ? `${libres} message${s(libres)} en attente d'envoi. ${etat.enLigne ? (libres > 1 ? "Ils partent" : "Il part") + " dans un instant." : (libres > 1 ? "Ils partiront" : "Il partira") + " dès que la connexion revient."}`
    : "";
  const reste = bloques > 0 ? `${bloques} message${s(bloques)} à vérifier.` : "";
  $("#bandeau-sortie-texte").textContent = [partie, reste].filter(Boolean).join(" ");
}

function ouvrirListe() {
  let desabonner = null;
  ouvrirModale({
    titre: "Messages en attente", classe: "modale-plus",
    contenu(corps, m) {
      const zone = el("div", { classe: "liste-programmes", "aria-live": "polite" });
      const bas = el("div", { classe: "modale-actions" },
        el("button", { type: "button", classe: "bouton secondaire", texte: "Fermer", onClick: () => m.fermer() }));
      corps.append(el("p", { classe: "doux", texte: "Ces messages sont gardés sur cet appareil. Ils partent seuls, dans l'ordre, dès que la connexion revient." }), zone, bas);
      const dessiner = () => {
        if (!zone.isConnected) return;
        const l = file();
        if (l.length === 0) { zone.replaceChildren(el("p", { classe: "doux", texte: "Rien n'attend : tout est parti." })); return; }
        zone.replaceChildren(...l.map((x) => {
          const bloque = estBloque(x);
          const note = x.erreur ? `Refusé : ${x.erreur}` : bloque ? "Écrit il y a plus d'un jour : il ne part pas tout seul." : null;
          return el("div", { classe: "programme" + (bloque ? " en-retard" : ""), "data-cle": x.id },
            el("div", { classe: "programme-tete" }, el("strong", { texte: etiquette(x) }), el("span", { classe: "doux", texte: `écrit à ${new Date(x.cree_le).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })}` })),
            el("p", { classe: "programme-texte", texte: abreger(x.texte, 240) }),
            note ? el("p", { classe: "doux petit-texte", texte: note }) : null,
            el("div", { classe: "programme-actions" },
              bloque ? el("button", { type: "button", classe: "bouton petit", texte: "Envoyer maintenant", onClick: async () => {
                try { await envoyerUn(x); retirer(x.id); toast("Message envoyé"); }
                catch (e) { if (horsLigne(e)) toast(phrase(e), 4000); else noter(x.id, { erreur: phrase(e) }); }
                dessiner();
              } }) : null,
              el("button", { type: "button", classe: "bouton petit secondaire", texte: "Supprimer", onClick: async () => {
                const ok = await confirmer({ titre: "Supprimer ce message ?", texte: "Il ne sera pas envoyé.", ok: "Supprimer", danger: true });
                if (ok) { retirer(x.id); dessiner(); }
              } })));
        }));
      };
      dessiner();
      desabonner = D.abonner("sortie", dessiner);
    },
    surFermeture: () => desabonner?.(),
  });
}

/* ---------- Branchement ---------- */
export function initSortie({ envoyerMessagePrive }) {
  envoyerMp = envoyerMessagePrive;
  $("#bandeau-sortie-bouton")?.addEventListener("click", ouvrirListe);
  const lire = async () => {
    if (!etat.moi) return;
    await chargerLocal(etat.moi.id, NOMS_LOCAUX).catch(() => false);
    if (!etat.moi) return;
    majBandeau();
    if (file().length) envoyerLaFile();
  };
  D.abonner("moi", lire);
  D.abonner("tout", () => { clearTimeout(minuteur); majBandeau(); });
  D.abonner("connexion", () => { majBandeau(); if (etat.enLigne) envoyerLaFile(); });
  window.addEventListener("online", () => envoyerLaFile());
}
