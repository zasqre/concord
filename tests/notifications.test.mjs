// Les règles des bulles de notification : quand en montrer, et ce qu'elles disent.
import test from "node:test";
import assert from "node:assert/strict";
import { dansLaNuit, fautIlPrevenir, texteBulle } from "../src/js/regles-notif.js";

const N = { bureau: true, sons: true, apercu: true, prevenir: "mentions", nuit: false, de: "22:00", a: "08:00" };
const a = (h, m = 0) => new Date(2026, 11, 24, h, m);
const base = { type: "message", mention: false, fenetreActive: false, statut: "en-ligne", notifs: N, maintenant: a(14) };

test("les heures de nuit passent minuit", () => {
  const nuit = { ...N, nuit: true };
  assert.equal(dansLaNuit(nuit, a(23)), true);
  assert.equal(dansLaNuit(nuit, a(3)), true);
  assert.equal(dansLaNuit(nuit, a(22, 0)), true);
  assert.equal(dansLaNuit(nuit, a(8, 0)), false, "8h00 pile : la nuit est finie");
  assert.equal(dansLaNuit(nuit, a(14)), false);
  assert.equal(dansLaNuit({ ...nuit, de: "09:00", a: "17:00" }, a(12)), true, "plage dans la même journée");
  assert.equal(dansLaNuit({ ...nuit, de: "09:00", a: "17:00" }, a(18)), false);
  assert.equal(dansLaNuit({ ...N, nuit: false }, a(3)), false, "mode nuit éteint");
  assert.equal(dansLaNuit({ ...nuit, de: "10:00", a: "10:00" }, a(10)), false, "plage vide : jamais");
});

test("un message de salon : seulement les mentions, ou tout si on l'a demandé", () => {
  assert.equal(fautIlPrevenir({ ...base }), false);
  assert.equal(fautIlPrevenir({ ...base, mention: true }), true);
  assert.equal(fautIlPrevenir({ ...base, notifs: { ...N, prevenir: "tous" } }), true);
  assert.equal(fautIlPrevenir({ ...base, notifs: { ...N, prevenir: "rien" }, mention: true }), false);
});

test("un message privé ou un appel s'adresse à moi : on prévient, sauf si « rien »", () => {
  assert.equal(fautIlPrevenir({ ...base, type: "mp" }), true);
  assert.equal(fautIlPrevenir({ ...base, type: "appel" }), true);
  assert.equal(fautIlPrevenir({ ...base, type: "mp", notifs: { ...N, prevenir: "rien" } }), false);
});

test("jamais de bulle quand la fenêtre est devant, en « ne pas déranger », la nuit ou si c'est coupé", () => {
  for (const type of ["message", "mp", "appel"]) {
    const b = { ...base, type, mention: true, notifs: { ...N, prevenir: "tous" } };
    assert.equal(fautIlPrevenir(b), true, `${type} : cas de référence`);
    assert.equal(fautIlPrevenir({ ...b, fenetreActive: true }), false, `${type} : fenêtre devant`);
    assert.equal(fautIlPrevenir({ ...b, statut: "ne-pas-deranger" }), false, `${type} : ne pas déranger`);
    assert.equal(fautIlPrevenir({ ...b, notifs: { ...b.notifs, bureau: false } }), false, `${type} : bulles coupées`);
    assert.equal(fautIlPrevenir({ ...b, notifs: { ...b.notifs, nuit: true }, maintenant: a(23, 30) }), false, `${type} : nuit`);
    assert.equal(fautIlPrevenir({ ...b, notifs: { ...b.notifs, nuit: true }, maintenant: a(12) }), true, `${type} : mode nuit mais en journée`);
  }
});

test("le texte de la bulle", () => {
  assert.deepEqual(texteBulle({ type: "message", de: "Bob", lieu: "La bande #général", texte: "salut @alice" }), { titre: "Bob · La bande #général", corps: "salut @alice" });
  assert.deepEqual(texteBulle({ type: "mp", de: "Bob", texte: "coucou" }), { titre: "Bob", corps: "coucou" });
  assert.deepEqual(texteBulle({ type: "appel", de: "Bob" }), { titre: "Bob", corps: "t'appelle…" });
  // Sans aperçu : rien du contenu.
  const secret = "mon code est 1234";
  for (const t of [
    texteBulle({ type: "message", de: "Bob", lieu: "La bande #général", texte: secret, apercu: false }),
    texteBulle({ type: "mp", de: "Bob", texte: secret, apercu: false }),
    texteBulle({ type: "message", de: "Bob", lieu: "x", texte: secret, apercu: false, nombre: 5 }),
  ]) assert.ok(!JSON.stringify(t).includes("1234"), JSON.stringify(t));
  assert.equal(texteBulle({ type: "message", de: "Bob", lieu: "x", texte: "a", mention: true, apercu: false }).corps, "T'a mentionné");
  assert.equal(texteBulle({ type: "mp", de: "Bob", texte: "a", apercu: false }).corps, "Nouveau message privé");
  // Regroupement, fichiers, longs textes.
  assert.deepEqual(texteBulle({ type: "message", de: "Bob", lieu: "La bande #général", texte: "a", nombre: 3 }), { titre: "La bande #général", corps: "3 nouveaux messages" });
  assert.equal(texteBulle({ type: "mp", de: "Bob", texte: "a", nombre: 2 }).titre, "Bob");
  assert.equal(texteBulle({ type: "message", de: "Bob", lieu: "x", texte: "", fichiers: 1 }).corps, "A envoyé un fichier");
  assert.equal(texteBulle({ type: "message", de: "Bob", lieu: "x", texte: "", fichiers: 3 }).corps, "3 fichiers");
  const long = texteBulle({ type: "mp", de: "Bob", texte: "mot ".repeat(200) });
  assert.ok(long.corps.length <= 140 && long.corps.endsWith("…"), long.corps.length);
  assert.equal(texteBulle({ type: "mp", de: "Bob", texte: "ligne1\n\n   ligne2" }).corps, "ligne1 ligne2");
});
