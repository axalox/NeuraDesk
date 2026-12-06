// L'ARBRE DE DOSSIERS commun aux pages qui rangent des choses dans des dossiers
// imbriqués (les scripts des Automatisations, les configurations du remappage de
// touches). DEMANDE EXPLICITE (2026-12-06) : « le glisser-déposer sur le dossier »,
// puis « ranger un dossier dans un autre dossier ».
//
// Un dossier est un CHEMIN (`Réseau/Linux`) ; la racine est `""`. Dans l'URL d'une
// action, la racine s'écrit « . » (un segment vide finirait en « / » final qu'une
// URL peut avaler, et aucun nom de dossier ne peut valoir « . »).
//
// ⛔ PAS DE GLISSER-DÉPOSER HTML5 : CEF rendu HORS ÉCRAN ne le prend pas en charge
// (aucun `StartDragging` dans le dépôt). Le glisser est donc fait à la main, aux
// évènements du pointeur. Une cible porte `data-depot` (le chemin du dossier, « . »
// pour la racine) ; une charge est `{ sorte: "dossier" | <autre>, id, libelle }` —
// seule la sorte « dossier » est traitée à part (elle ne peut pas entrer dans
// elle-même, ni dans ses descendants, ni dépasser `max` niveaux).
//
// Les règles CSS (`.dnd-fantome`, `body.dnd-glisse`, `.dnd-cible`) sont dans
// `style.css`.
(function () {
  const estDans = (chemin, ancetre) => chemin === ancetre || chemin.startsWith(ancetre + "/");
  const profondeurDe = (chemin) => (chemin ? chemin.split("/").length : 0);
  const parentDe = (chemin) => chemin.slice(0, Math.max(0, chemin.lastIndexOf("/")));
  const dernierNom = (chemin) => chemin.slice(chemin.lastIndexOf("/") + 1);
  const joindre = (dossier, nom) => (dossier ? dossier + "/" + nom : nom);
  // « * » : ni « . » (un segment « . » est normalisé par une URL) ni un nom de dossier possible.
  const enUrl = (dossier) => (dossier && dossier !== ".") ? dossier : "*";

  // De combien de niveaux s'épaissit le sous-arbre d'un dossier.
  function hauteurDe(dossiers, chemin) {
    return Math.max(0, ...dossiers.filter((d) => estDans(d, chemin)).map((d) => profondeurDe(d) - profondeurDe(chemin)));
  }

  // `depot` : la valeur de `data-depot` (« . » = racine), ou null s'il n'y a pas de cible.
  function cibleValide(charge, depot, dossiers, max) {
    if (depot === null) return false;
    const dossier = depot === "." ? "" : depot;
    if (dossier === parentDe(charge.id)) return false;
    if (charge.sorte !== "dossier") return true;
    return !estDans(dossier, charge.id) && profondeurDe(dossier) + 1 + hauteurDe(dossiers, charge.id) <= max;
  }

  const SEUIL = 6;

  // `options` : { dossiers(): les chemins connus, max, surDepot(charge, depot) }.
  // Rend { glissable(element, charge), vientDeGlisser() }.
  function installer(options) {
    let glisse = null;
    let vientDeGlisser = false;

    const cibleSousLePointeur = (x, y) => {
      const noeud = document.elementFromPoint(x, y);
      return (noeud && noeud.closest("[data-depot]")) || null;
    };
    const nettoyer = () => {
      document.removeEventListener("pointermove", surGlisser, true);
      document.removeEventListener("pointerup", surRelache, true);
      document.removeEventListener("pointercancel", surAnnule, true);
      if (glisse && glisse.fantome) glisse.fantome.remove();
      document.querySelectorAll(".dnd-cible").forEach((n) => n.classList.remove("dnd-cible"));
      document.body.classList.remove("dnd-glisse");
    };
    function finir(valider, x, y) {
      if (!glisse) return;
      const { charge, actif } = glisse;
      const cible = actif ? cibleSousLePointeur(x, y) : null;
      nettoyer();
      glisse = null;
      if (!actif) return;
      // Le « click » qui suit le relâchement ne doit pas replier un dossier.
      vientDeGlisser = true;
      setTimeout(() => { vientDeGlisser = false; }, 0);
      const depot = cible ? cible.getAttribute("data-depot") : null;
      if (valider && cibleValide(charge, depot, options.dossiers(), options.max)) options.surDepot(charge, depot);
    }
    function surGlisser(e) {
      if (!glisse) return;
      if (!glisse.actif) {
        if (Math.hypot(e.clientX - glisse.x0, e.clientY - glisse.y0) < SEUIL) return;
        glisse.actif = true;
        document.body.classList.add("dnd-glisse");
        // Le fantôme est posé sur <html>, HORS du `zoom` éventuel du <body> : sa
        // position se lit alors dans les mêmes unités que `clientX`.
        const fantome = document.createElement("div");
        fantome.className = "dnd-fantome";
        fantome.textContent = glisse.charge.libelle;
        document.documentElement.appendChild(fantome);
        glisse.fantome = fantome;
      }
      glisse.fantome.style.left = (e.clientX + 12) + "px";
      glisse.fantome.style.top = (e.clientY + 8) + "px";
      document.querySelectorAll(".dnd-cible").forEach((n) => n.classList.remove("dnd-cible"));
      const cible = cibleSousLePointeur(e.clientX, e.clientY);
      if (cible && cibleValide(glisse.charge, cible.getAttribute("data-depot"), options.dossiers(), options.max)) {
        cible.classList.add("dnd-cible");
      }
    }
    function surRelache(e) { finir(true, e.clientX, e.clientY); }
    function surAnnule(e) { finir(false, e.clientX, e.clientY); }

    document.addEventListener("click", (e) => {
      if (vientDeGlisser) { e.stopPropagation(); e.preventDefault(); }
    }, true);

    return {
      // Rend `element` glissable, SAUF depuis ses boutons et ses champs — un bouton marqué
      // `data-glisse` (le nom, qui occupe presque toute la ligne) reste une prise.
      glissable(element, charge) {
        element.addEventListener("pointerdown", (e) => {
          if (e.button !== 0 || e.target.closest("button:not([data-glisse]), input")) return;
          glisse = { charge, x0: e.clientX, y0: e.clientY, actif: false, fantome: null };
          document.addEventListener("pointermove", surGlisser, true);
          document.addEventListener("pointerup", surRelache, true);
          document.addEventListener("pointercancel", surAnnule, true);
        });
        return element;
      },
    };
  }

  window.arbreDossiers = { estDans, profondeurDe, parentDe, dernierNom, joindre, enUrl, hauteurDe, cibleValide, installer };
})();
