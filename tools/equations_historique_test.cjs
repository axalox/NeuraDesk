// node tools/equations_historique_test.cjs
const assert = require("node:assert");
const H = require("../assets/popups/equations_historique.js");

let h = H.creer("x^2");
assert.ok(!H.peutDefaire(h) && !H.peutRefaire(h));
assert.strictEqual(H.defaire(h), h, "rien à défaire : l'historique est rendu tel quel");

// Une frappe continue ne fait qu'une étape ; après une pause, une autre.
h = H.noter(h, "x^2+", { frappe: true, instant: 1000 });
h = H.noter(h, "x^2+1", { frappe: true, instant: 1200 });
h = H.noter(h, "x^2+1=y", { frappe: true, instant: 5000 });
h = H.defaire(h);
assert.strictEqual(h.present, "x^2+1");
h = H.defaire(h);
assert.strictEqual(h.present, "x^2", "le texte de départ n'est jamais fondu avec la première frappe");
assert.ok(!H.peutDefaire(h));
h = H.refaire(H.refaire(h));
assert.strictEqual(h.present, "x^2+1=y");

// Un bloc (palette, Effacer) a toujours sa propre étape, et la frappe qui suit aussi.
h = H.noter(h, "", { instant: 5001 });
h = H.noter(h, "a", { frappe: true, instant: 5002 });
assert.strictEqual(H.defaire(h).present, "");
assert.strictEqual(H.defaire(H.defaire(h)).present, "x^2+1=y");

// Écrire après avoir défait abandonne la suite ; le même texte ne crée rien ; la pile est bornée.
h = H.noter(H.defaire(h), "b", { instant: 9000 });
assert.ok(!H.peutRefaire(h));
assert.strictEqual(H.noter(h, "b", { instant: 9001 }), h);
for (let i = 0; i < 500; i++) h = H.noter(h, "n" + i, { instant: 10000 + i });
assert.strictEqual(h.passe.length, H.ETAPES_MAX);
console.log("equations_historique : OK");
