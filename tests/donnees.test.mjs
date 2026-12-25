// Tests de src/js/donnees.js : on rejoue des événements du serveur et on regarde l'état obtenu.
//   node --test tests/donnees.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import * as D from "../src/js/donnees.js";

const { etat } = D;
const msg = (id, extra = {}) => ({
  id, salon_id: "s1", auteur_id: "u2", auteur_pseudo: "bobby", texte: `texte ${id}`, cree_le: 1000,
  modifie_le: null, reponse_a: null, apercu_reponse: null, fil_de: null, aussi_dans_salon: false,
  nb_reponses_fil: 0, reactions: [], ...extra,
});
const detail = () => ({
  communaute: { id: "c1", nom: "Maison", proprietaire_id: "u1", cree_le: 1, mes_permissions: 7 },
  salons: [
    { id: "s2", communaute_id: "c1", nom: "b", genre: "texte", sujet: "", position: 1, mode_lent_s: 0, mes_permissions: 7 },
    { id: "s1", communaute_id: "c1", nom: "a", genre: "texte", sujet: "", position: 0, mode_lent_s: 0, mes_permissions: 7 },
  ],
  roles: [{ id: "r0", communaute_id: "c1", nom: "tout le monde", couleur: "", position: 0, permissions: 7, defaut: true }],
  nb_membres: 2,
});
function depart() {
  D.reinitialiser();
  etat.moi = { id: "u1", pseudo: "alice" };
  D.definirCommunautes([detail().communaute]);
  D.definirDetail(detail());
  etat.commId = "c1";
  etat.salonId = "s1";
}

test("les salons sont rangés par position", () => {
  depart();
  assert.deepEqual(D.communauteActuelle().salons.map((s) => s.id), ["s1", "s2"]);
});

test("un message en double (réponse HTTP + événement) n'est compté qu'une fois", () => {
  depart();
  D.definirMessages("s1", [msg("a1"), msg("a3")], { ancien: false });
  D.appliquerEvenement({ t: "message_cree", d: msg("a2") });
  D.appliquerEvenement({ t: "message_cree", d: msg("a2") });
  assert.deepEqual(D.listeDe("s1").map((m) => m.id), ["a1", "a2", "a3"]);
});

test("un message d'un autre salon ouvert marque le salon non lu, pas le salon courant", () => {
  depart();
  D.definirMessages("s2", [], { ancien: false });
  D.appliquerEvenement({ t: "message_cree", d: msg("b1", { salon_id: "s2" }) });
  assert.equal(etat.nonLus.get("s2").n, 1);
  D.definirMessages("s1", [], { ancien: false });
  D.appliquerEvenement({ t: "message_cree", d: msg("b2") });
  assert.equal(etat.nonLus.has("s1"), false);
  D.marquerLu("s2");
  assert.equal(etat.nonLus.size, 0);
});

test("mes propres messages ne sont jamais « non lus »", () => {
  depart();
  D.appliquerEvenement({ t: "message_cree", d: msg("x1", { salon_id: "s2", auteur_id: "u1", auteur_pseudo: "alice" }) });
  assert.equal(etat.nonLus.size, 0);
});

test("mentions : @alice compte, mais pas « malice » ni un e-mail", () => {
  assert.ok(D.mentionne("salut @alice !", "alice"));
  assert.ok(D.mentionne("@Alice", "alice"));
  assert.ok(!D.mentionne("salut @alicia", "alice"));
  assert.ok(!D.mentionne("a@alice.fr", "alice"));
  assert.ok(!D.mentionne("alice", "alice"));
  depart();
  etat.salonId = "s2";
  D.appliquerEvenement({ t: "message_cree", d: msg("m1", { texte: "coucou @alice" }) });
  assert.equal(etat.nonLus.get("s1").mention, true);
});

test("un pseudo avec des caractères spéciaux ne casse pas la détection des mentions", () => {
  assert.ok(D.mentionne("hey @a.b+c", "a.b+c"));
  assert.ok(!D.mentionne("hey @aXb+c", "a.b+c"));
});

test("réponse dans un fil : compteur du parent, fil ouvert, pas dans le salon sauf « aussi dans le salon »", () => {
  depart();
  D.definirMessages("s1", [msg("p1")], { ancien: false });
  D.definirFil("p1", []);
  const rep = msg("p2", { fil_de: "p1" });
  D.appliquerEvenement({ t: "message_cree", d: rep });
  D.appliquerEvenement({ t: "message_cree", d: rep }); // doublon
  assert.equal(D.listeDe("s1").length, 1);
  assert.equal(D.listeDe("s1")[0].nb_reponses_fil, 1);
  assert.equal(etat.fils.get("p1").length, 1);
  D.appliquerEvenement({ t: "message_cree", d: msg("p3", { fil_de: "p1", aussi_dans_salon: true }) });
  assert.equal(D.listeDe("s1").length, 2);
  assert.equal(D.listeDe("s1")[0].nb_reponses_fil, 2);
});

test("suppression : le message, ses réponses de fil et le compteur", () => {
  depart();
  D.definirMessages("s1", [msg("p1", { nb_reponses_fil: 1 })], { ancien: false });
  D.definirFil("p1", [msg("p2", { fil_de: "p1" })]);
  D.appliquerEvenement({ t: "message_supprime", d: { salon_id: "s1", id: "p2", fil_de: "p1" } });
  assert.equal(etat.fils.get("p1").length, 0);
  assert.equal(D.listeDe("s1")[0].nb_reponses_fil, 0);
  etat.citationId = "p1";
  etat.filId = "p1";
  D.appliquerEvenement({ t: "message_supprime", d: { salon_id: "s1", id: "p1", fil_de: null } });
  assert.equal(D.listeDe("s1").length, 0);
  assert.equal(etat.citationId, null);
  assert.equal(etat.filId, null);
  assert.equal(etat.fils.has("p1"), false);
});

test("modification et réactions", () => {
  depart();
  D.definirMessages("s1", [msg("a1")], { ancien: false });
  D.appliquerEvenement({ t: "message_modifie", d: msg("a1", { texte: "corrigé", modifie_le: 5 }) });
  assert.equal(D.listeDe("s1")[0].texte, "corrigé");
  D.appliquerEvenement({ t: "reaction_maj", d: { salon_id: "s1", message_id: "a1", reactions: [{ emoji: "❤️", utilisateurs: ["u2"] }] } });
  assert.equal(D.listeDe("s1")[0].reactions[0].emoji, "❤️");
});

test("anciens messages : insérés au début, dans l'ordre, sans doublon", () => {
  depart();
  D.definirMessages("s1", [msg("a5"), msg("a6")], { ancien: true });
  D.ajouterAnciens("s1", [msg("a3"), msg("a4"), msg("a5")], { ancien: false });
  assert.deepEqual(D.listeDe("s1").map((m) => m.id), ["a3", "a4", "a5", "a6"]);
  assert.equal(etat.messages.get("s1").ancien, false);
});

test("rattrapage après une coupure : seuls les messages manquants sont ajoutés", () => {
  depart();
  D.definirMessages("s1", [msg("a1"), msg("a2")], { ancien: false });
  assert.equal(D.fusionnerRecents("s1", [msg("a2"), msg("a3"), msg("a4")]), 2);
  assert.deepEqual(D.listeDe("s1").map((m) => m.id), ["a1", "a2", "a3", "a4"]);
});

test("frappe : disparaît au bout de 5 s, ou quand la personne envoie son message", () => {
  depart();
  D.retenirPseudo("u2", "bobby");
  D.quelquunEcrit("s1", "u2", 1000);
  assert.deepEqual(D.ecrivains("s1", 2000), ["bobby"]);
  assert.deepEqual(D.ecrivains("s1", 7000), []);
  D.quelquunEcrit("s1", "u1", 1000); // moi : ignoré
  assert.deepEqual(D.ecrivains("s1", 1500), []);
  D.quelquunEcrit("s1", "u2");
  D.appliquerEvenement({ t: "message_cree", d: msg("z1") });
  assert.deepEqual(D.ecrivains("s1"), []);
});

test("membres : arrivée, départ, présence, et exclusion de moi", () => {
  depart();
  const m = (id, pseudo) => ({ utilisateur: { id, pseudo, presence: "hors-ligne", statut_texte: "", apropos: "" }, surnom: null, roles: [], rejoint_le: 1, sourdine_jusqua: null });
  D.definirMembres("c1", [m("u1", "alice"), m("u2", "bobby")]);
  D.appliquerEvenement({ t: "membre_maj", d: { communaute_id: "c1", membre: m("u3", "carole") } });
  assert.equal(D.communauteActuelle().nb_membres, 3);
  assert.equal(D.pseudoDe("u3"), "carole");
  D.appliquerEvenement({ t: "presence", d: { utilisateur_id: "u3", presence: "en-ligne", statut_texte: "ici" } });
  assert.equal(D.communauteActuelle().membres.get("u3").utilisateur.presence, "en-ligne");
  D.appliquerEvenement({ t: "membre_parti", d: { communaute_id: "c1", utilisateur_id: "u3", raison: "quitte" } });
  assert.equal(D.communauteActuelle().nb_membres, 2);
  assert.equal(D.communauteActuelle().membres.has("u3"), false);
  let prevenu = null;
  D.abonner("exclu", (c, raison) => (prevenu = raison));
  D.appliquerEvenement({ t: "membre_parti", d: { communaute_id: "c1", utilisateur_id: "u1", raison: "exclusion" } });
  assert.equal(prevenu, "exclusion");
  assert.equal(etat.communautes.length, 0);
  assert.equal(etat.commId, null);
});

test("rôles : ajout, suppression (retiré aussi des membres)", () => {
  depart();
  D.definirMembres("c1", [{ utilisateur: { id: "u2", pseudo: "bobby", presence: "x", statut_texte: "" }, roles: ["r1"] }]);
  D.appliquerEvenement({ t: "role_maj", d: { id: "r1", communaute_id: "c1", nom: "Modo", couleur: "", position: 5, permissions: 0, defaut: false } });
  assert.deepEqual(D.communauteActuelle().roles.map((r) => r.id), ["r1", "r0"]);
  D.appliquerEvenement({ t: "role_supprime", d: { communaute_id: "c1", id: "r1" } });
  assert.deepEqual(D.communauteActuelle().roles.map((r) => r.id), ["r0"]);
  assert.deepEqual(D.communauteActuelle().membres.get("u2").roles, []);
});

test("salon supprimé : on n'y reste pas", () => {
  depart();
  D.appliquerEvenement({ t: "salon_supprime", d: { communaute_id: "c1", id: "s1" } });
  assert.equal(etat.salonId, null);
  assert.deepEqual(D.communauteActuelle().salons.map((s) => s.id), ["s2"]);
});

test("voix : participants, puis salon vide", () => {
  depart();
  D.appliquerEvenement({ t: "voix_etat", d: { communaute_id: "c1", salon_id: "v1", participants: [{ utilisateur_id: "u2", pseudo: "bobby" }] } });
  assert.equal(etat.voix.get("v1").length, 1);
  D.appliquerEvenement({ t: "voix_etat", d: { communaute_id: "c1", salon_id: "v1", participants: [] } });
  assert.equal(etat.voix.has("v1"), false);
});

test("droits : l'administrateur peut tout, un membre seulement ce qu'on lui a donné", () => {
  assert.ok(D.peut(D.PERMS.ADMINISTRATEUR, D.PERMS.BANNIR));
  assert.ok(D.peut(D.PERMS.BANNIR, D.PERMS.BANNIR));
  assert.ok(!D.peut(D.PERMS.REAGIR, D.PERMS.BANNIR));
  assert.ok(!D.peut(0, D.PERMS.VOIR_SALON));
});

test("un événement inconnu ou mal formé ne casse rien", () => {
  depart();
  D.appliquerEvenement({ t: "truc_inconnu", d: {} });
  D.appliquerEvenement({});
  D.appliquerEvenement(null);
  D.appliquerEvenement({ t: "message_cree", d: msg("q1", { salon_id: "inconnu" }) });
});

test("les abonnés qui plantent n'empêchent pas les autres", () => {
  depart();
  let ok = false;
  const o = console.error;
  console.error = () => {};
  D.abonner("test-x", () => { throw new Error("boum"); });
  D.abonner("test-x", () => (ok = true));
  D.notifier("test-x");
  console.error = o;
  assert.ok(ok);
});

test("les signalements à traiter : le compteur suit l'événement et dit s'il y en a un nouveau", () => {
  depart();
  const vus = [];
  D.abonner("signalements", (id, n, hausse) => vus.push([id, n, hausse]));
  D.appliquerEvenement({ t: "signalements_maj", d: { communaute_id: "c1", ouverts: 1 } });
  D.appliquerEvenement({ t: "signalements_maj", d: { communaute_id: "c1", ouverts: 3 } });
  D.appliquerEvenement({ t: "signalements_maj", d: { communaute_id: "c1", ouverts: 2 } });
  assert.deepEqual(vus.slice(-3), [["c1", 1, true], ["c1", 3, true], ["c1", 2, false]]);
  assert.equal(etat.signalements.get("c1"), 2);
  D.reinitialiser();
  assert.equal(etat.signalements.size, 0, "rien ne reste d'une session à l'autre");
});

test("les règles d'une communauté et leur acceptation suivent les mises à jour (propres à chaque personne)", () => {
  depart();
  D.appliquerEvenement({ t: "communaute_maj", d: { ...detail().communaute, regles: "- Sois gentil", regles_version: 2, regles_acceptees: false } });
  let c = D.trouverCommunaute("c1");
  assert.equal(c.regles, "- Sois gentil");
  assert.equal(c.regles_acceptees, false);
  D.appliquerEvenement({ t: "communaute_maj", d: { ...detail().communaute, regles: "- Sois gentil", regles_version: 2, regles_acceptees: true } });
  c = D.trouverCommunaute("c1");
  assert.equal(c.regles_acceptees, true);
  assert.equal(c.salons.length, 2, "les salons ne sont pas perdus par la mise à jour");
});

/* ---------- Contacts, invitations, profils (photo, bannière, couleur) ---------- */
const pers = (id, pseudo, extra = {}) => ({ id, pseudo, apropos: "", avatar: 0, banniere: 0, couleur: "", bot: false, presence: "hors-ligne", statut_texte: "", ...extra });

test("un événement « profil_maj » met à jour la personne partout où elle apparaît", () => {
  depart();
  D.definirMembres("c1", [
    { utilisateur: pers("u1", "alice"), roles: [], surnom: null, depuis: 1 },
    { utilisateur: pers("u2", "bobby"), roles: [], surnom: null, depuis: 1 },
  ]);
  D.definirContacts({ contacts: [pers("u2", "bobby")], recues: [], envoyees: [] });
  const profils = [];
  const fin = D.abonner("profil", (u) => profils.push(u.id));
  D.appliquerEvenement({ t: "profil_maj", d: pers("u2", "bobby", { avatar: 3, banniere: 2, couleur: "#3b73b9" }) });
  assert.equal(etat.communautes[0].membres.get("u2").utilisateur.avatar, 3);
  assert.equal(etat.communautes[0].membres.get("u2").utilisateur.banniere, 2);
  assert.equal(etat.social.contacts[0].couleur, "#3b73b9");
  assert.deepEqual(profils, ["u2"]);
  // …et pour moi
  D.appliquerEvenement({ t: "profil_maj", d: pers("u1", "alice", { avatar: 1 }) });
  assert.equal(etat.moi.avatar, 1);
  fin();
});

test("un profil sans identifiant ou un événement vide ne casse rien", () => {
  depart();
  D.appliquerProfil(null);
  D.appliquerProfil({});
  D.appliquerEvenement({ t: "profil_maj", d: null });
  assert.equal(etat.moi.pseudo, "alice");
});

test("contacts : la liste est remplacée, et les demandes reçues se comptent", () => {
  depart();
  assert.equal(etat.social.charge, false);
  D.definirContacts({ contacts: [pers("u2", "bobby")], recues: [pers("u3", "carol")], envoyees: [pers("u4", "dave")] });
  assert.equal(etat.social.charge, true);
  assert.deepEqual(etat.social.recues.map((u) => u.pseudo), ["carol"]);
  assert.equal(D.pseudoDe("u4"), "dave", "les pseudos des demandes sont retenus pour les afficher");
  D.definirContacts({ contacts: [], recues: [], envoyees: [] });
  assert.equal(etat.social.recues.length, 0);
});

test("« contacts_maj » et « invitations_maj » demandent un rechargement sans rien supposer", () => {
  depart();
  const vus = [];
  const f1 = D.abonner("contacts-a-recharger", () => vus.push("contacts"));
  const f2 = D.abonner("invitations-a-recharger", () => vus.push("invitations"));
  D.appliquerEvenement({ t: "contacts_maj" });
  D.appliquerEvenement({ t: "invitations_maj" });
  assert.deepEqual(vus, ["contacts", "invitations"]);
  f1(); f2();
});

test("invitations reçues : remplacées à chaque lecture", () => {
  depart();
  D.definirInvitationsRecues([{ id: "i1", communaute_nom: "Atelier", nb_membres: 3, de: pers("u2", "bobby") }]);
  assert.equal(etat.social.invitations.length, 1);
  D.definirInvitationsRecues(null);
  assert.equal(etat.social.invitations.length, 0);
});

test("droits : « tous les droits » couvre les nouveaux droits (fichiers, surnom, bots) et rien de plus", () => {
  assert.equal(D.PERMS_TOUTES, (1 << 22) - 1);
  for (const nom of ["JOINDRE_FICHIERS", "CHANGER_SURNOM", "GERER_BOTS"]) {
    assert.ok(D.PERMS[nom] > 0 && (D.PERMS[nom] & D.PERMS_TOUTES) === D.PERMS[nom], nom);
  }
  const bits = Object.values(D.PERMS);
  assert.equal(new Set(bits).size, bits.length, "aucun droit n'a le même bit qu'un autre");
  assert.ok(bits.every((b) => (b & (b - 1)) === 0), "chaque droit est un seul bit");
});
