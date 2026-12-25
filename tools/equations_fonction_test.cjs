// node tools/equations_fonction_test.cjs
// Les mêmes cas sont ÉVALUÉS par le moteur de la calculatrice dans `cef_equations::tests` : les deux bouts concordent.
const assert = require("node:assert");
const F = require("../assets/popups/equations_fonction.js");
const E = require("../assets/popups/equations_export.js");
const CAS = require("./equations_fonction_cas.json");

for (const cas of CAS) {
  assert.deepStrictEqual(F.fonctions(E.preparer(cas.latex)), { courbes: cas.courbes }, cas.latex);
}

// Tout ce qui n'est pas compris est REFUSÉ : jamais une courbe fausse en silence.
for (const latex of [
  "", "x^2+y^2=1", "ax+b", "y", "\\int x", "\\sum_{n=1}^{3}x", "\\begin{pmatrix}x\\end{pmatrix}", "x_1", "\\sin", "x=2=3",
  "\\square", "\\frac{x}{}", "x!!?", "\\lim_{x\\to0}x", "f(t)=t", "2^", "(x", "x)", "\\alpha x", "x\\pm1", "|x", "\\sin2\\sqrt{x}", "\\sin2\\frac{x}{3}", "\\sin 2(x+1)",
]) {
  const r = F.fonctions(E.preparer(latex));
  assert.ok(r.erreur && !r.courbes, `« ${latex} » aurait dû être refusé : ${JSON.stringify(r)}`);
}
console.log("equations_fonction : OK");
