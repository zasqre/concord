// La barre latérale d'une communauté : son nom (avec le menu), la liste des salons texte et vocaux.

import { peutInviter } from "./invitations.js";
import { $, el, avatar, toast } from "./outils.js";
import { iconeEl } from "./icones.js";
import * as D from "./donnees.js";
import * as A from "./actions.js";
import { confirmer } from "./modale.js";
import { crochets, abreger } from "./chat.js";
import { aUnBrouillon } from "./perso.js";

const { etat, PERMS } = D;

const droitsAdmin = PERMS.GERER_COMMUNAUTE | PERMS.GERER_ROLES | PERMS.GERER_SALONS | PERMS.EXCLURE | PERMS.BANNIR | PERMS.METTRE_EN_SOURDINE | PERMS.VOIR_JOURNAL | PERMS.GERER_MESSAGES;

const nbSignalements = (c) => etat.signalements.get(c.id) ?? 0;

function badge(salon) {
  const u = etat.nonLus.get(salon.id);
  if (!u) return null;
  return u.mention ? el("span", { classe: "salon-pastille", texte: String(Math.min(u.n, 99)), "aria-label": `${u.n} mention${u.n > 1 ? "s" : ""}` }) : null;
}

function ligneSalonTexte(salon, i, animer) {
  const actif = etat.vue === "communaute" && salon.id === etat.salonId;
  const u = etat.nonLus.get(salon.id);
  const dernier = D.listeDe(salon.id).at(-1);
  const vu = actif && D.salonSousLesYeux(salon.id); // sélectionné mais caché (écran verrouillé, liste sur téléphone) : un message neuf reste « non lu »
  return el("button", {
    type: "button", classe: "salon" + (actif ? " actif" : "") + (u && !vu ? " non-lu" : "") + (animer ? " entree" : ""),
    vars: { "--i": i }, "data-id": salon.id,
    "aria-current": actif ? "true" : false,
    "aria-label": `${salon.nom}${u ? ", non lu" : ""}`,
    onClick: () => A.essayer(() => A.choisirSalon(salon.id)),
  },
    el("span", { classe: "salon-hash", "aria-hidden": "true", texte: "#" }),
    el("span", { classe: "salon-texte" },
      el("span", { classe: "salon-nom", texte: salon.nom }),
      el("span", { classe: "salon-apercu", texte: dernier ? `${D.estMoi(dernier.auteur_id) ? "Toi" : dernier.auteur_pseudo} : ${abreger(dernier.texte, 60)}` : salon.sujet || "Aucun message" })
    ),
    !actif && aUnBrouillon(`salon:${salon.id}`) ? el("span", { classe: "salon-brouillon", title: "Brouillon en attente", "aria-label": "Brouillon en attente" }, iconeEl("crayon")) : null,
    badge(salon),
    D.peut(salon.mes_permissions, PERMS.GERER_SALONS)
      ? el("span", { classe: "bouton-rond petit", role: "button", tabindex: "0", title: "Réglages du salon", "aria-label": `Réglages de #${salon.nom}`,
          onClick: (e) => { e.stopPropagation(); crochets.parametresSalon(salon); },
          onKeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); crochets.parametresSalon(salon); } } }, iconeEl("engrenage"))
      : null
  );
}

function ligneSalonVocal(salon, i) {
  const participants = etat.voix.get(salon.id) ?? [];
  const connecte = etat.appel?.salonId === salon.id;
  const peut = D.peut(salon.mes_permissions, PERMS.CONNEXION_VOCALE);
  return el("div", { classe: "salon-groupe" },
    el("button", {
      type: "button", classe: "salon vocal" + (connecte ? " actif" : ""), vars: { "--i": i }, "data-id": salon.id,
      title: peut ? "Rejoindre le salon vocal" : "Tu ne peux pas rejoindre ce salon vocal",
      "aria-label": `Salon vocal ${salon.nom}, ${participants.length} connecté${participants.length > 1 ? "s" : ""}`,
      onClick: () => (peut ? crochets.rejoindreVocal(salon) : toast("Tu n'as pas le droit de rejoindre ce salon vocal.")),
    },
      el("span", { classe: "salon-hash" }, iconeEl("volume")),
      el("span", { classe: "salon-texte" },
        el("span", { classe: "salon-nom", texte: salon.nom }),
        el("span", { classe: "salon-apercu", texte: participants.length ? `${participants.length} connecté${participants.length > 1 ? "s" : ""}` : "Personne" })),
      D.peut(salon.mes_permissions, PERMS.GERER_SALONS)
        ? el("span", { classe: "bouton-rond petit", role: "button", tabindex: "0", title: "Réglages du salon", "aria-label": `Réglages de ${salon.nom}`,
            onClick: (e) => { e.stopPropagation(); crochets.parametresSalon(salon); } }, iconeEl("engrenage"))
        : null
    ),
    participants.length
      ? el("div", { classe: "vocal-participants" }, ...participants.map((p) =>
          el("div", { classe: "vocal-participant", "data-uid": p.utilisateur_id },
            avatar(p.pseudo, 22, p.utilisateur_id), el("span", { texte: D.nomAffiche(p.utilisateur_id, p.pseudo) }),
            p.main_levee ? Object.assign(iconeEl("main"), { title: "Main levée" }) : null,
            p.sourd ? iconeEl("casque_barre") : p.muet || p.muet_force ? iconeEl("micro_barre") : null)))
      : null
  );
}

/** Le bouton « Paramètres » (engrenage) est visible tout de suite pour les administrateurs : pas besoin de deviner le menu. */
function majBoutonParametres() {
  const c = D.communauteActuelle();
  const bp = $("#comm-parametres");
  const admin = !!c && (D.peut(c.mes_permissions, droitsAdmin) || c.proprietaire_id === etat.moi.id);
  const n = admin ? nbSignalements(c) : 0;
  bp.hidden = !admin;
  $("#comm-parametres-point").hidden = n === 0;
  const titre = n ? `Paramètres de la communauté (${n} signalement${n > 1 ? "s" : ""})` : "Paramètres de la communauté";
  bp.title = titre;
  bp.setAttribute("aria-label", titre);
}

export function afficherSalons(animer = false) {
  const c = D.communauteActuelle();
  const liste = $("#liste-salons");
  const entete = $("#comm-entete");
  $("#comm-nom").textContent = c ? c.nom : "Aucune communauté";
  entete.disabled = !c;
  majBoutonParametres();
  if (!c) { liste.replaceChildren(el("p", { classe: "doux liste-vide", texte: "Crée une communauté ou rejoins-en une avec le + à gauche." })); $("#bouton-nouveau-salon").hidden = true; return; }

  $("#bouton-nouveau-salon").hidden = !D.peut(c.mes_permissions, PERMS.GERER_SALONS);
  const texte = c.salons.filter((s) => s.genre === "texte");
  const vocal = c.salons.filter((s) => s.genre === "vocal");
  liste.replaceChildren(
    ...texte.map((s, i) => ligneSalonTexte(s, i, animer)),
    vocal.length ? el("div", { classe: "titre-section sous-titre" }, el("span", { texte: "Vocal" })) : null,
    ...vocal.map((s, i) => ligneSalonVocal(s, i))
  );
}

/* ---------- Menu de la communauté ---------- */
function fermerMenu() {
  const m = $("#comm-menu");
  m.hidden = true;
  $("#comm-entete").setAttribute("aria-expanded", "false");
}

function ouvrirMenu() {
  const c = D.communauteActuelle();
  if (!c) return;
  const item = (icone, texte, fn, danger = false) =>
    el("button", { type: "button", role: "menuitem", classe: "menu-item" + (danger ? " danger" : ""), onClick: () => { fermerMenu(); fn(); } }, iconeEl(icone), el("span", { texte }));
  const m = $("#comm-menu");
  const proprio = c.proprietaire_id === etat.moi.id;
  const admin = D.peut(c.mes_permissions, droitsAdmin) || proprio;
  m.replaceChildren(
    peutInviter(c) ? item("utilisateurs", "Inviter des personnes", () => crochets.inviter()) : null,
    item("calendrier", "Événements", () => crochets.ouvrirEvenements?.()),
    admin ? item("engrenage", nbSignalements(c) ? `Paramètres de la communauté (${nbSignalements(c)} signalement${nbSignalements(c) > 1 ? "s" : ""})` : "Paramètres de la communauté", () => crochets.ouvrirAdmin(nbSignalements(c) ? "signalements" : "general")) : null,
    c.regles ? item("info", "Règles de la communauté", () => crochets.ouvrirRegles(c)) : null,
    D.peut(c.mes_permissions, PERMS.GERER_SALONS) ? item("plus", "Créer un salon", () => { $("#bouton-nouveau-salon").click(); }) : null,
    !proprio ? el("div", { classe: "menu-separateur" }) : null,
    !proprio ? item("porte", "Quitter la communauté", async () => {
      const ok = await confirmer({ titre: `Quitter « ${c.nom} » ?`, texte: "Tu perdras l'accès à ses salons. Tu pourras revenir avec un nouveau code d'invitation.", ok: "Quitter", danger: true });
      if (ok) await A.essayer(() => A.quitterCommunaute(c.id));
    }, true) : null
  );
  m.hidden = false;
  $("#comm-entete").setAttribute("aria-expanded", "true");
  m.querySelector("button")?.focus();
}

export function initSalons() {
  D.abonner("signalements", () => majBoutonParametres());
  D.abonner("brouillons", () => { if (D.communauteActuelle()) afficherSalons(); });
  $("#comm-parametres").addEventListener("click", () => {
    const c = D.communauteActuelle();
    if (c) crochets.ouvrirAdmin(nbSignalements(c) ? "signalements" : "general");
  });
  $("#comm-entete").addEventListener("click", (e) => {
    e.stopPropagation();
    if ($("#comm-menu").hidden) ouvrirMenu(); else fermerMenu();
  });
  document.addEventListener("click", (e) => { if (!$("#comm-menu").hidden && !$("#comm-menu").contains(e.target)) fermerMenu(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !$("#comm-menu").hidden) { fermerMenu(); $("#comm-entete").focus(); e.stopPropagation(); } }, true);

  // Création d'un salon
  const form = $("#form-salon"), plus = $("#bouton-nouveau-salon");
  const basculer = (ouvrir) => {
    form.classList.toggle("ouvert", ouvrir);
    plus.setAttribute("aria-expanded", String(ouvrir));
    if (ouvrir) setTimeout(() => $("#nom-salon").focus(), 120);
  };
  plus.addEventListener("click", () => basculer(!form.classList.contains("ouvert")));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const c = D.communauteActuelle();
    const nom = $("#nom-salon").value.trim().toLowerCase().replace(/\s+/g, "-");
    if (!c || !nom) return;
    const genre = $("#genre-salon").value;
    const ok = await A.essayer(async () => {
      const salon = await A.creerSalon(c.id, nom, genre);
      return salon;
    });
    if (!ok) return;
    $("#nom-salon").value = "";
    basculer(false);
    toast(`Salon ${genre === "vocal" ? "vocal " : "#"}${ok.nom} créé`);
  });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && form.classList.contains("ouvert") && form.contains(document.activeElement)) { basculer(false); e.stopPropagation(); } }, true);

  D.abonner("communautes", () => afficherSalons(false));
  D.abonner("salon", (g) => afficherSalons(g !== "ouverture"));
  D.abonner("messages", (salonId, genre) => { if (genre === "nouveau" || genre === "salon" || genre === "suppression") afficherSalons(false); });
  D.abonner("nonlus", () => afficherSalons(false));
  D.abonner("voix", () => afficherSalons(false));
  D.abonner("appel", () => afficherSalons(false));
}
