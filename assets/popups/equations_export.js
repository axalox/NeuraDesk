// L'applet « Équations » — la partie PURE (sans DOM), testée par `node tools/equations_export_test.cjs`.
// MathLive sert à saisir ; l'image enregistrée vient de MathJax (SVG à contours, sans police à embarquer).
(function (global) {
  "use strict";

  const COULEURS = ["#000000", "#ffffff", "#1d4ed8", "#c00000", "#15803d"];
  const FONDS = ["transparent", "#ffffff", "#000000"];
  const TAILLE_MIN = 16;
  const TAILLE_MAX = 200;
  // Au-delà, un canvas Chromium rend une image vide sans lever d'erreur.
  const COTE_MAX = 12000;

  // Ce que MathLive écrit et que TeX ne connaît pas.
  function preparer(latex) {
    return String(latex || "")
      .replace(/\\placeholder(\[[^\]]*\])?\{\}/g, "\\square ")
      .replace(/\\placeholder(\[[^\]]*\])?\{([^{}]*)\}/g, "{$2}")
      .replace(/\\mleft(?![a-zA-Z])/g, "\\left")
      .replace(/\\mright(?![a-zA-Z])/g, "\\right")
      .replace(/\\differentialD(?![a-zA-Z])/g, "\\mathrm{d}")
      .replace(/\\exponentialE(?![a-zA-Z])/g, "\\mathrm{e}")
      .replace(/\\imaginaryI(?![a-zA-Z])/g, "\\mathrm{i}")
      .replace(/\\imaginaryJ(?![a-zA-Z])/g, "\\mathrm{j}")
      .trim();
  }

  // Un bouton de la palette s'écrit avec les jetons d'insertion de MathLive : à l'affichage, ce sont des cases vides.
  function etiquette(modele) {
    return preparer(String(modele).replace(/#[@?0]/g, "\\square "));
  }

  // Le SVG autonome : `viewBox` et `contenu` viennent du SVG de MathJax (1000 unités = 1 em).
  function composer({ viewBox, contenu, taille, couleur, fond, marge }) {
    const v = String(viewBox).trim().split(/[\s,]+/).map(Number);
    if (v.length !== 4 || !v.every(Number.isFinite) || v[2] <= 0 || v[3] <= 0) throw new Error("viewBox illisible : " + viewBox);
    const px = borner(taille, TAILLE_MIN, TAILLE_MAX, 48);
    const bord = borner(marge, 0, 200, 12) * 1000 / px;
    const boite = [v[0] - bord, v[1] - bord, v[2] + 2 * bord, v[3] + 2 * bord];
    const reduction = Math.min(1, COTE_MAX / (Math.max(boite[2], boite[3]) * px / 1000));
    const largeur = Math.max(1, Math.ceil(boite[2] * px / 1000 * reduction));
    const hauteur = Math.max(1, Math.ceil(boite[3] * px / 1000 * reduction));
    const encre = COULEURS.includes(couleur) ? couleur : COULEURS[0];
    const rectangle = FONDS.includes(fond) && fond !== "transparent"
      ? `<rect x="${boite[0]}" y="${boite[1]}" width="${boite[2]}" height="${boite[3]}" fill="${fond}"/>`
      : "";
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${largeur}" height="${hauteur}" viewBox="${boite.join(" ")}">`
      + rectangle + `<g color="${encre}">` + String(contenu).replace(/currentColor/g, encre) + "</g></svg>";
    return { svg, largeur, hauteur };
  }

  function borner(n, min, max, defaut) {
    const x = Number(n);
    return Number.isFinite(x) ? Math.min(max, Math.max(min, x)) : defaut;
  }

  const api = { preparer, etiquette, composer, COULEURS, FONDS, TAILLE_MIN, TAILLE_MAX, COTE_MAX };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else global.NDEquations = api;
})(typeof window !== "undefined" ? window : globalThis);
