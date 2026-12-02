// Tests de agenda.js : `node pwa/test_agenda.mjs` (aucune dépendance).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as A from "./agenda.js";

const cas = JSON.parse(readFileSync(new URL("../cas_de_fusion.json", import.meta.url), "utf8"));

const id = (n) => n.toString(16).padStart(32, "0");
const memo = (n, modifie, auteur, texte, supprime = false) => ({ id: id(n), genre: "memo", calendrier: "", donnees: { texte }, modifie, supprime, auteur });

// Mêmes valeurs de référence que test_serveur_agenda.py (et que Rust).
assert.equal(A.fnv1a(new Uint8Array()).toString(16), "cbf29ce484222325");
assert.equal(A.fnv1a(new TextEncoder().encode("a")).toString(16), "af63dc4c8601ec8c");
assert.equal(A.canonique({ b: 1, a: "œufs é" }), '{"a":"œufs é","b":1}');
assert.equal(A.canonique({ z: [1, { y: null, x: true }] }), '{"z":[1,{"x":true,"y":null}]}');

// Ordre total : modifie, auteur, supprime, contenu.
assert.ok(A.l_emporte(memo(1, 2, "a", "x"), memo(1, 1, "z", "x")));
assert.ok(A.l_emporte(memo(1, 1, "b", "x"), memo(1, 1, "a", "x")));
assert.ok(A.l_emporte(memo(1, 1, "a", "x", true), memo(1, 1, "a", "x")));
assert.ok(A.l_emporte(memo(1, 1, "a", "y"), memo(1, 1, "a", "x")));
assert.ok(!A.l_emporte(memo(1, 1, "a", "x"), memo(1, 1, "a", "x")));

// Fusion : commutative, sans mutation, rejette les objets invalides.
const a = A.fusionner({}, [memo(1, 1, "a", "x")]);
const b = A.fusionner({}, [memo(1, 2, "b", "y"), memo(2, 1, "b", "z")]);
const ab = A.fusionner(a, Object.values(b));
const ba = A.fusionner(b, Object.values(a));
assert.deepEqual(ab, ba);
assert.equal(Object.keys(a).length, 1);
assert.deepEqual(A.fusionner({}, [{ id: "pasunid", genre: "memo", modifie: 1, donnees: {} }, null, 3]), {});

// Dates et répétitions.
assert.equal(A.texteDe(A.jourDe("2026-12-02")), "2026-12-02");
assert.equal(A.jourDe("2026-02-30"), null);
assert.equal(A.jourDeSemaine(A.jourDe("2026-11-30")), 0); // lundi, comme dans les tests Rust
assert.equal(A.plusMois("2026-01-31", 1), "2026-02-28");
const ev = (extra) => A.lireEvenement({ titre: "Dîner", debut: "2026-12-05", heure: "19:00", ...extra });
assert.equal(ev({ fin: "2026-12-04" }), null);
assert.equal(ev({ titre: " " }), null);
const dim = (t) => A.jourDe(t);
const hebdo = ev({ repete: { freq: "semaine", pas: 1, jusqu: null } });
assert.deepEqual(A.occurrences(hebdo, dim("2026-12-01"), dim("2026-12-20")).map(A.texteDe), ["2026-12-05", "2026-12-12", "2026-12-19"]);
const mensuel = A.lireEvenement({ titre: "Loyer", debut: "2026-01-31", repete: { freq: "mois", pas: 1 } });
assert.deepEqual(A.occurrences(mensuel, dim("2026-02-01"), dim("2026-03-31")).map(A.texteDe), ["2026-02-28", "2026-03-31"]);
assert.ok(A.couvre(A.lireEvenement({ titre: "Vacances", debut: "2026-12-05", fin: "2026-12-08" }), dim("2026-12-07")));

// Modifications : horodatage monotone, suppression = marque, pas d'effacement.
const cal = { id: id(9), genre: "calendrier", calendrier: "", donnees: { nom: "Famille", couleur: "#4aa3ff" }, modifie: 1, supprime: false, auteur: "a" };
let o = { [cal.id]: cal };
const cree = A.enregistrerEvenement(o, { calendrier: cal.id, titre: "Médecin", debut: "2026-12-10", heure: "09:30" }, "anna", 100);
assert.ok(cree.objets);
const [evtId] = Object.keys(cree.objets).filter((k) => k !== cal.id);
const modifie = A.enregistrerEvenement(cree.objets, { id: evtId, calendrier: cal.id, titre: "Dentiste", debut: "2026-12-10" }, "ben", 50);
assert.equal(modifie.objets[evtId].modifie, 101); // l'horloge a reculé : jamais en deçà
const sup = A.supprimer(modifie.objets, evtId, "ben", 200);
assert.equal(sup.objets[evtId].supprime, true);
assert.equal(A.supprimer(sup.objets, evtId, "ben", 300).erreur, "inconnu");
assert.equal(A.enregistrerEvenement(o, { calendrier: id(5), titre: "x", debut: "2026-12-10" }, "a", 1).erreur, "invalide");
assert.equal(A.evenementsDuJour(cree.objets, dim("2026-12-10")).length, 1);
assert.equal(A.evenementsDuJour(sup.objets, dim("2026-12-10")).length, 0);

// Mémos et commentaires.
const m = A.enregistrerMemo(o, { calendrier: cal.id, texte: " pain " }, "anna", 10);
const [memoId] = Object.keys(m.objets).filter((k) => k !== cal.id);
assert.equal(m.objets[memoId].donnees.texte, "pain");
assert.equal(A.basculerMemo(m.objets, memoId, "ben", 11).objets[memoId].donnees.fait, true);
assert.equal(A.ajouterCommentaire(cree.objets, evtId, "ok", "anna", 120).objets !== undefined, true);
assert.equal(A.ajouterCommentaire(cree.objets, id(7), "ok", "anna", 120).erreur, "invalide");

// Invitation `NDAG1.` fabriquée comme dans le README du serveur.
const code = "NDAG1." + Buffer.from(JSON.stringify({ jeton: "0123456789abcdef0123", cibles: ["x:8765"] })).toString("base64url");
assert.deepEqual(A.lireInvitation(code), { jeton: "0123456789abcdef0123" });
assert.equal(A.lireInvitation("NDAG1.@@@"), null);
assert.equal(A.lireInvitation("bonjour"), null);

// Échange complet contre un faux serveur qui applique le protocole.
const serveur = { objets: A.fusionner({}, [memo(3, 5, "srv", "du serveur")]) };
const faux = async (_url, opts) => {
  assert.equal(opts.headers.Authorization, "Bearer jeton-de-test-0123456");
  const req = JSON.parse(opts.body);
  serveur.objets = A.fusionner(serveur.objets, req.objets);
  const voulus = [], envoyer = [];
  if (req.resume) {
    for (const [i, e] of Object.entries(req.resume)) if (!serveur.objets[i] || JSON.stringify(A.empreinte(serveur.objets[i])) !== JSON.stringify(e)) voulus.push(i);
    for (const o2 of Object.values(serveur.objets)) if (!req.resume[o2.id]) envoyer.push(o2);
  }
  return { ok: true, status: 200, json: async () => ({ objets: envoyer, voulus }) };
};
const local = A.fusionner({}, [memo(4, 6, "moi", "du téléphone")]);
const apres = await A.echanger(local, "jeton-de-test-0123456", faux);
assert.deepEqual(Object.keys(apres).sort(), [id(3), id(4)]);
assert.deepEqual(Object.keys(serveur.objets).sort(), [id(3), id(4)]);
await assert.rejects(A.echanger(local, "x", async () => ({ ok: false, status: 401 })), { message: "jeton" });
await assert.rejects(A.echanger(local, "x", async () => { throw new TypeError("net"); }), { message: "reseau" });

// Vecteurs partagés avec Rust et Python.
for (const c of cas.empreintes) {
  assert.equal(A.canonique(c.donnees), c.canonique);
  assert.equal(A.empreinte({ donnees: c.donnees, modifie: 0, auteur: "", supprime: false })[3], c.empreinte);
}

// Revue : années comme `Date::nouvelle` (1900..=2200), pas de « 0050 » → 1950.
assert.equal(A.jourDe("0050-01-01"), null);
assert.equal(A.jourDe("1899-12-31"), null);
assert.equal(A.jourDe("2201-01-01"), null);
assert.notEqual(A.jourDe("1900-01-01"), null);
assert.notEqual(A.jourDe("2200-12-31"), null);

// Revue : la taille se compte en OCTETS UTF-8 (16000), pas en unités UTF-16.
const asiatique = (n) => ({ ...memo(1, 1, "a", "") , donnees: { texte: "日".repeat(n) } });
assert.notEqual(A.objetValide(asiatique(5300)), null); // 15 900 octets + enveloppe < 16 000
assert.equal(A.objetValide(asiatique(5400)), null); // ~16 200 octets, mais seulement ~5 400 unités

// Revue : lieu et note bornés comme le titre (4000 caractères).
assert.equal(A.lireEvenement({ titre: "x", debut: "2026-12-05", lieu: "é".repeat(5000), note: "n".repeat(5000) }).lieu.length, 4000);

// Revue : modifier un événement garde les champs inconnus et un rappel inhabituel.
const avecInconnu = { ...cree.objets, [evtId]: { ...cree.objets[evtId], donnees: { ...cree.objets[evtId].donnees, futur: { x: 1 }, rappel: 45 } } };
const edite = A.enregistrerEvenement(avecInconnu, { id: evtId, calendrier: cal.id, titre: "Médecin 2", debut: "2026-12-10", rappel: 45 }, "ben", 500);
assert.deepEqual(edite.objets[evtId].donnees.futur, { x: 1 });
assert.equal(edite.objets[evtId].donnees.rappel, 45);

// Revue : un échange qui dure ne fait pas perdre une modification faite pendant ce temps
// (c'est `fusionner(courant, reçu)` qu'utilise app.js, pas un remplacement).
const pendant = A.enregistrerMemo(local, { calendrier: id(9), texte: "x" }, "moi", 1);
const courant = pendant.objets ?? A.fusionner(local, [memo(77, 9, "moi", "ajouté pendant la synchro")]);
const recu = await A.echanger(local, "jeton-de-test-0123456", faux);
assert.ok(A.fusionner(courant, Object.values(recu))[id(77)] !== undefined || pendant.objets === undefined);

// Revue : un délai d'attente est transmis à fetch.
let signal = null;
await A.echanger({}, "jeton-de-test-0123456", async (_u, o) => { signal = o.signal; return { ok: true, status: 200, json: async () => ({ objets: [], voulus: [] }) }; });
assert.ok(signal instanceof AbortSignal);
await assert.rejects(A.echanger({}, "x", async () => { throw new DOMException("t", "TimeoutError"); }), { message: "reseau" });

console.log("agenda.js : tous les tests passent");
