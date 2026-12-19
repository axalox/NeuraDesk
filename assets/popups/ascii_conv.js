/* LE MOTEUR DE L'APPLET « ASCII ART » (voir `win32::cef_ascii` et `ascii.html`).
 *
 * PUR : aucune référence au DOM, donc testable sous node (`require`). La page lui donne des PIXELS (`{width, height, data}`
 * au format de `ImageData`, RGBA) déjà réduits à une cellule par pixel, il rend du TEXTE et, en couleur, la couleur de chaque
 * cellule.
 *
 * ⚠️ **L'ORDRE DES JEUX VA DU PLUS CLAIR AU PLUS DENSE** (premier caractère = presque rien, dernier = le plus d'encre).
 * Sur un fond SOMBRE le texte est clair : un pixel clair doit être dense. Sur un fond CLAIR c'est l'inverse. `inverse`
 * retourne le tout (voir `densePourClair`).
 */
(function (racine) {
  "use strict";

  const JEUX = {
    standard: " .:-=+*#%@",
    detail: " .^,:;Il!i><~+-?][}{1)(|/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
    blocs: " ░▒▓█",
    points: " ⠁⠃⠇⡇⣇⣧⣷⣿",
    simple: " .oO@",
  };

  // Largeur d'un caractère rapportée à sa hauteur — la valeur de repli d'une police à chasse fixe. La page la MESURE
  // (`measureText`) : une police différente change toute la grille.
  const RATIO_PAR_DEFAUT = 0.6;
  const COLONNES_MAX = 500;
  const LIGNES_MAX = 400;

  function borne(x, bas, haut) {
    return x < bas ? bas : x > haut ? haut : x;
  }

  function luminance(r, g, b) {
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }

  // Contraste et luminosité, de -100 à 100 chacun, sur une luminance 0..255.
  function ajuster(l, contraste, luminosite) {
    const facteur = 1 + borne(contraste, -100, 100) / 100;
    return borne((l - 128) * facteur + 128 + borne(luminosite, -100, 100) * 2.55, 0, 255);
  }

  // Les dimensions de la grille : `colonnes` fixées, les lignes suivent la forme de l'image ET celle d'une cellule
  // (`ratioCellule` = largeur / hauteur d'un caractère). Une image carrée n'est donc pas écrasée.
  function grille(largeurImage, hauteurImage, colonnes, ratioCellule) {
    const ratio = ratioCellule > 0 ? ratioCellule : RATIO_PAR_DEFAUT;
    const c = borne(Math.round(colonnes) || 1, 1, COLONNES_MAX);
    const l = borne(Math.round((c * hauteurImage * ratio) / Math.max(1, largeurImage)), 1, LIGNES_MAX);
    return { colonnes: c, lignes: l };
  }

  // Le jeu choisi, retourné s'il faut que « clair » désigne le caractère DENSE.
  function rampe(nomDuJeu, denseSurClair) {
    const jeu = Array.from(JEUX[nomDuJeu] || JEUX.standard);
    return denseSurClair ? jeu : jeu.slice().reverse();
  }

  // Sur un fond SOMBRE un pixel clair doit être dense ; `inverse` ou un fond CLAIR retournent ce choix (deux inversions
  // s'annulent : fond clair + inverse = de nouveau « clair = dense »).
  function densePourClair(reglages) {
    return (reglages.fond !== "clair") !== Boolean(reglages.inverse);
  }

  // Convertit `pixels` (une cellule = un pixel). Rend { colonnes, lignes, lignesTexte: [string], couleurs }.
  // `couleurs` : Uint8ClampedArray de 3 octets par cellule en mode couleur, `null` en noir et blanc.
  function convertir(pixels, reglages) {
    const { width: colonnes, height: lignes, data } = pixels;
    const jeu = rampe(reglages.jeu, densePourClair(reglages));
    const dernier = jeu.length - 1;
    const contraste = reglages.contraste || 0;
    const luminosite = reglages.luminosite || 0;
    const couleurs = reglages.couleur ? new Uint8ClampedArray(colonnes * lignes * 3) : null;
    const lignesTexte = [];
    for (let y = 0; y < lignes; y++) {
      let ligne = "";
      for (let x = 0; x < colonnes; x++) {
        const i = (y * colonnes + x) * 4;
        const r = data[i], g = data[i + 1], b = data[i + 2];
        const l0 = luminance(r, g, b);
        const l = ajuster(l0, contraste, luminosite);
        ligne += jeu[Math.round((l / 255) * dernier)];
        if (couleurs) {
          // La couleur suit l'ajustement de luminosité : sans cela le curseur ne changerait que le caractère.
          // Un pixel noir n'a pas de teinte à éclaircir : il devient le gris `l`.
          const o = (y * colonnes + x) * 3;
          if (l0 > 0) {
            const k = l / l0;
            couleurs[o] = r * k;
            couleurs[o + 1] = g * k;
            couleurs[o + 2] = b * k;
          } else {
            couleurs[o] = couleurs[o + 1] = couleurs[o + 2] = l;
          }
        }
      }
      lignesTexte.push(ligne);
    }
    return { colonnes, lignes, lignesTexte, couleurs };
  }

  // Les couleurs sont ramenées à 32 niveaux par canal : des plages de même teinte se regroupent en UN appel de dessin (et
  // en UNE balise à l'export), ce qui rend la vidéo en couleur praticable.
  function quantifier(v) {
    return v & 0xf8;
  }

  // Les plages de caractères de même couleur d'une ligne : [{ texte, r, g, b }]. En noir et blanc, une seule plage SANS
  // couleur (`r` indéfini) — l'encre est alors celle du fond choisi.
  function plages(resultat, y) {
    const texte = resultat.lignesTexte[y];
    if (!resultat.couleurs) return [{ texte }];
    const caracteres = Array.from(texte);
    const sortie = [];
    let courante = null;
    for (let x = 0; x < caracteres.length; x++) {
      const o = (y * resultat.colonnes + x) * 3;
      const r = quantifier(resultat.couleurs[o]), g = quantifier(resultat.couleurs[o + 1]), b = quantifier(resultat.couleurs[o + 2]);
      if (courante && courante.r === r && courante.g === g && courante.b === b) {
        courante.texte += caracteres[x];
      } else {
        courante = { texte: caracteres[x], r, g, b };
        sortie.push(courante);
      }
    }
    return sortie;
  }

  function versTexte(resultat) {
    return resultat.lignesTexte.join("\n") + "\n";
  }

  function echapper(texte) {
    return texte.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  const hex = (n) => n.toString(16).padStart(2, "0");

  // Une page web autonome : fond et encre du réglage, une balise par plage de couleur.
  function versHtml(resultat, reglages) {
    const sombre = reglages.fond !== "clair";
    const fond = sombre ? "#000000" : "#ffffff";
    const encre = sombre ? "#ffffff" : "#000000";
    const corps = [];
    for (let y = 0; y < resultat.lignes; y++) {
      corps.push(
        plages(resultat, y)
          .map((p) => (p.r === undefined ? echapper(p.texte) : `<span style="color:#${hex(p.r)}${hex(p.g)}${hex(p.b)}">${echapper(p.texte)}</span>`))
          .join("")
      );
    }
    const taille = Math.max(1, Number(reglages.taille) || 8);
    return (
      '<!DOCTYPE html>\n<html lang="fr"><head><meta charset="utf-8"><title>ASCII art</title>\n' +
      `<style>body{margin:0;background:${fond}}pre{margin:0;padding:8px;color:${encre};font:${taille}px/1 monospace;white-space:pre}</style>\n` +
      "</head><body><pre>" + corps.join("\n") + "</pre></body></html>\n"
    );
  }

  const api = { JEUX, RATIO_PAR_DEFAUT, COLONNES_MAX, LIGNES_MAX, luminance, ajuster, grille, rampe, densePourClair, convertir, plages, versTexte, versHtml };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else racine.NDAscii = api;
})(typeof window !== "undefined" ? window : globalThis);
