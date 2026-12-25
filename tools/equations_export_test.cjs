// node tools/equations_export_test.cjs
const assert = require("node:assert");
const e = require("../assets/popups/equations_export.js");

assert.strictEqual(e.preparer("\\frac{\\placeholder{}}{2}"), "\\frac{\\square }{2}");
assert.strictEqual(e.preparer("\\placeholder[a]{x}+1"), "{x}+1");
assert.strictEqual(e.preparer("\\mleft(x\\mright)\\differentialD x"), "\\left(x\\right)\\mathrm{d} x");
// Une commande qui COMMENCE pareil n'est pas touchée.
assert.strictEqual(e.preparer("\\mrightarrow"), "\\mrightarrow");
assert.strictEqual(e.etiquette("\\frac{#@}{#?}"), "\\frac{\\square }{\\square }");

const base = { viewBox: "0 -800 2000 1000", contenu: '<g fill="currentColor" stroke="currentColor"/>', taille: 100, couleur: "#c00000", fond: "transparent", marge: 10 };
const r = e.composer(base);
assert.deepStrictEqual([r.largeur, r.hauteur], [220, 120]);
assert.ok(r.svg.includes('viewBox="-100 -900 2200 1200"'));
assert.ok(!r.svg.includes("currentColor") && !r.svg.includes("<rect"));
assert.ok(e.composer({ ...base, fond: "#ffffff" }).svg.includes('<rect x="-100" y="-900" width="2200" height="1200" fill="#ffffff"/>'));
// Une couleur ou un fond hors liste (réglage abîmé) ne passe pas dans le fichier.
assert.ok(!e.composer({ ...base, couleur: '"><script>', fond: '"><script>' }).svg.includes("script"));
// Une équation très longue est réduite pour rester dessinable.
assert.strictEqual(e.composer({ ...base, viewBox: "0 0 1000000 1000", taille: 200 }).largeur, e.COTE_MAX);
assert.throws(() => e.composer({ ...base, viewBox: "0 0 0 0" }));
console.log("equations_export : tout est bon");
