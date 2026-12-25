// LaTeX → fonctions de x dans la syntaxe de la calculatrice (`win32::calcul_eval`) — partie pure, testée par
// `tools/equations_fonction_test.cjs`. ⛔ Un petit ANALYSEUR, pas des remplacements : ce qui n'est pas compris est refusé,
// sinon la courbe serait fausse sans le dire. `*` toujours écrit (le moteur lirait « ax » comme un seul nom).
(function (racine) {
  const TRIGO = { sin: "asin", cos: "acos", tan: "atan", sinh: "asinh", cosh: "acosh", tanh: "atanh" };
  const FONCTIONS = new Set([...Object.keys(TRIGO), ...Object.values(TRIGO), "arcsin", "arccos", "arctan", "ln", "log", "exp", "cot", "sec", "csc", "abs"]);
  const ARC = { arcsin: "asin", arccos: "acos", arctan: "atan" };
  // Sans effet sur la valeur : tailles de parenthèses, espacements.
  const IGNOREES = new Set(["left", "right", "bigl", "bigr", "Bigl", "Bigr", "big", "Big", ",", ";", ":", "!", " ", "quad", "qquad", "displaystyle"]);

  class Refus extends Error {}
  const refuser = (message) => { throw new Refus(message); };

  function decouper(latex) {
    const jetons = [];
    const motif = /\s+|\\([a-zA-Z]+|.)|(\d+(?:(?:\{,\}|[.,])\d+)?)|([a-zA-Z])|(.)/gsu;
    for (const [, commande, nombre, lettre, signe] of latex.matchAll(motif)) {
      if (commande !== undefined) {
        if (commande === "{") jetons.push({ t: "(" });
        else if (commande === "}") jetons.push({ t: ")" });
        else if (commande === "|" || commande === "vert" || commande === "lvert" || commande === "rvert") jetons.push({ t: "|" });
        else if (!IGNOREES.has(commande)) jetons.push({ t: "cmd", v: commande });
      } else if (nombre !== undefined) jetons.push({ t: "nombre", v: nombre.replace("{,}", ".").replace(",", ".") });
      else if (lettre !== undefined) jetons.push({ t: "lettre", v: lettre });
      else if (signe !== undefined) jetons.push({ t: signe === "[" ? "[" : signe === "]" ? "]" : signe === "−" ? "-" : signe });
    }
    return jetons;
  }

  function analyser(jetons) {
    let i = 0;
    let barres = 0; // profondeur de |…| : à l'intérieur, une barre FERME
    const voir = () => jetons[i] || { t: "fin" };
    const prendre = () => jetons[i++] || { t: "fin" };
    const est = (t, v) => voir().t === t && (v === undefined || voir().v === v);
    const attendre = (t) => { if (!est(t)) refuser("il manque « " + t + " »"); i++; };

    function somme() {
      let texte = est("-") ? (i++, "-") : est("+") ? (i++, "") : "";
      texte += produit();
      while (est("+") || est("-")) texte += prendre().t + produit();
      return texte;
    }

    // Un jeton qui peut commencer un facteur (multiplication implicite).
    function commence() {
      const j = voir();
      if (j.t === "nombre" || j.t === "lettre" || j.t === "(" || j.t === "{" || j.t === "[") return true;
      if (j.t === "|") return barres === 0;
      return j.t === "cmd" && !["cdot", "times", "div", "end", "\\"].includes(j.v);
    }

    function produit() {
      let texte = facteur();
      for (;;) {
        if (est("cmd", "cdot") || est("cmd", "times") || est("*")) { i++; texte += "*" + signe(); }
        else if (est("cmd", "div") || est("/")) { i++; texte += "/" + signe(); }
        else if (commence()) {
          if (est("nombre")) refuser("un nombre suit un autre facteur : écrivez « × »");
          texte += "*" + facteur();
        } else return texte;
      }
    }

    const signe = () => (est("-") ? (i++, "-" + facteur()) : facteur());

    // Le contenu de `{…}`, ou le seul signe qui suit (`\frac12`, `x^2`).
    function groupe() {
      if (est("{")) { i++; const t = somme(); attendre("}"); return t; }
      if (est("nombre")) {
        const j = voir();
        const premier = j.v[0];
        if (j.v.length === 1) i++;
        else jetons[i] = { t: "nombre", v: j.v.slice(1) };
        return premier;
      }
      if (est("-")) { i++; return "-" + groupe(); }
      return atome();
    }

    const exposant = () => (est("^") ? (i++, "^(" + groupe() + ")") : "");

    function facteur() {
      const base = atome();
      const e = exposant();
      if (est("!")) refuser("la factorielle ne se trace pas");
      if (est("_")) refuser("les indices ne sont pas des variables que je sais tracer");
      return base + e;
    }

    function entre(ouvrant, fermant) {
      i++;
      const t = somme();
      attendre(fermant);
      return t;
    }

    function atome() {
      const j = voir();
      if (j.t === "nombre") { i++; return j.v; }
      if (j.t === "(") return "(" + entre("(", ")") + ")";
      if (j.t === "[") return "(" + entre("[", "]") + ")";
      if (j.t === "{") return "(" + entre("{", "}") + ")";
      if (j.t === "|") {
        i++; barres++;
        const t = somme();
        attendre("|"); barres--;
        return "abs(" + t + ")";
      }
      if (j.t === "lettre") {
        // « abs » tapé lettre à lettre : MathLive n'en fait pas une fonction.
        if (jetons.slice(i, i + 3).map((l) => l.v).join("") === "abs") { i += 3; return fonction("abs"); }
        i++;
        if (j.v === "x" || j.v === "e") return j.v;
        return refuser("« " + j.v + " » n'est pas connu : seule la variable x se trace");
      }
      if (j.t === "cmd") return commande();
      return refuser(j.t === "fin" ? "expression incomplète" : "« " + j.t + " » mal placé");
    }

    // `{abs}`, `{e}` après `\operatorname` ou `\mathrm`.
    function nom() {
      attendre("{");
      let t = "";
      while (est("lettre")) t += prendre().v;
      attendre("}");
      return t;
    }

    function commande() {
      const c = prendre().v;
      if (c === "pi") return "pi";
      if (c === "frac" || c === "dfrac" || c === "tfrac") { const a = groupe(); return "((" + a + ")/(" + groupe() + "))"; }
      if (c === "sqrt") {
        if (!est("[")) return "sqrt(" + groupe() + ")";
        const n = entre("[", "]");
        return "root(" + groupe() + ";" + n + ")";
      }
      if (c === "mathrm") {
        const n = nom();
        if (n === "e") return "e";
        if (FONCTIONS.has(n)) return fonction(n);
        return refuser("« " + n + " » ne se trace pas");
      }
      if (c === "operatorname") return fonction(nom());
      if (FONCTIONS.has(c)) return fonction(c);
      return refuser("« \\" + c + " » ne se trace pas");
    }

    function fonction(brut) {
      let f = ARC[brut] || brut;
      if (!FONCTIONS.has(f)) refuser("fonction « " + brut + " » inconnue");
      if (f === "log" && est("_")) { i++; const base = groupe(); return "logn(" + argument() + ";" + base + ")"; }
      let puissance = "";
      if (est("^")) {
        i++;
        puissance = groupe();
        if (puissance === "-1") {
          if (!TRIGO[f]) refuser("« " + brut + "^{-1} » est ambigu");
          f = TRIGO[f];
          puissance = "";
        }
      }
      const appel = f + "(" + argument() + ")";
      return puissance ? "(" + appel + ")^(" + puissance + ")" : appel;
    }

    // `\sin(…)` : les parenthèses. `\sin 2x` : les facteurs qui suivent, jusqu'à la fonction suivante.
    function argument() {
      // L'exposant qui suit `\sin(…)` porte sur le RÉSULTAT : `facteur` l'ajoute après l'appel.
      if (est("(")) return entre("(", ")");
      if (est("{")) return entre("{", "}");
      let t = facteur();
      while ((est("lettre") || est("cmd", "pi"))) t += "*" + facteur();
      if (est("(") || est("{") || ["frac", "dfrac", "tfrac", "sqrt"].some((c) => est("cmd", c))) refuser("ajoutez des parenthèses autour de l'argument");
      return t;
    }

    const resultat = somme();
    if (!est("fin")) refuser("« " + (voir().v || voir().t) + " » mal placé");
    return resultat;
  }

  // Un membre « y », « f(x) », « g(x) » ne fait que NOMMER la courbe.
  const estUnNom = (m) => /^(y|[a-zA-Z](\\left)?\((x)(\\right)?\))$/.test(m.replace(/\s/g, ""));

  function uneLigne(ligne) {
    const membres = ligne.replace(/&/g, "").split("=").map((m) => m.trim());
    if (membres.length > 2) refuser("plusieurs « = » sur la même ligne");
    const [a, b] = membres;
    const utiles = membres.length === 2 && estUnNom(a) ? [b] : membres.length === 2 && estUnNom(b) ? [a] : membres;
    if (utiles.some((m) => decouper(m).some((j) => j.t === "lettre" && j.v === "y"))) refuser("les courbes implicites (en x et y, comme un cercle) ne se tracent pas");
    return utiles.map((m) => analyser(decouper(m)));
  }

  function fonctions(latex) {
    try {
      const corps = String(latex || "").replace(/\\(begin|end)\{(aligned|align|gathered|lines)\*?\}/g, "");
      const lignes = corps.split(/\\\\|(?<!\\);(?![^{}]*\})/).map((l) => l.replace(/\\$/, "").trim()).filter(Boolean);
      if (!lignes.length) refuser("écrivez une fonction de x");
      const courbes = lignes.flatMap(uneLigne);
      if (courbes.length > 6) refuser("6 courbes au plus");
      return { courbes };
    } catch (e) {
      if (e instanceof Refus) return { erreur: e.message };
      throw e;
    }
  }

  const api = { fonctions };
  if (typeof module !== "undefined") module.exports = api;
  else racine.NDFonction = api;
})(typeof window !== "undefined" ? window : globalThis);
