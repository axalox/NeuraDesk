# foliate-js vendoré — origine et modifications

* Source : https://github.com/johnfactotum/foliate-js (branche `main`, copie du 2026-12-13), licence MIT (`LICENSE`).
  Seuls les `.js` du moteur sont gardés : ni `reader.js`/`ui/` (démo), ni les tests, ni `opds.js`/`dict.js`/`quote-image.js`
  (pas encore utilisés). `vendor/pdfjs/` : pdf.js de Mozilla (Apache-2.0) tel que fourni par foliate-js, sans les `.map`.
* **Modifications (à refaire à chaque mise à jour du moteur)** :
  1. `paginator.js`, `fixed-layout.js` : le `sandbox` des iframes de section passe de `allow-same-origin allow-scripts` à
     `allow-same-origin`. ⛔ Avec les deux droits, un script de LIVRE (non fiable) s'échappe du bac à sable et appelle la page
     parente (`parent.go(...)`, ouverture de fichiers…). `allow-scripts` n'était là que pour un bogue de WebKit.
     ⚠️ **EXCEPTION, MESURÉE (2026-12-13)** : une page PDF a besoin de `allow-scripts`, car sans scripts Chromium ne rend pas
     les `<canvas>` (spécification : le contenu de repli prend la place) — un canvas, même neuf, y mesure 0×0 et la page reste
     vide. `fixed-layout.js` donne donc `allow-scripts` à une section qui porte `onZoom` (seul pdf.js en fournit) : son HTML est
     celui de pdf.js, jamais celui du livre. Un EPUB à mise en page fixe, lui, reste sans scripts.
  2. `pdf.js` : `addLinkAttributes` ne pose `href` que pour `http(s):` et `mailto:` — le bouchon d'origine posait n'importe quelle
     adresse, donc `javascript:` d'un PDF s'exécutait dans une iframe qui a `allow-scripts` ET `allow-same-origin`.
  3. `pdf.js` : `rendition.spread = 'none'` — sans lui foliate range les pages d'un PDF en double page (la première à droite).
* Servi par `win32::lecteur_fichiers` (liste fermée d'extensions, jamais `..`).
