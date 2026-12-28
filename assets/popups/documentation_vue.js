// L'onglet « Documentation » de l'Aide : menu à gauche, texte et captures à droite.
// Commun à aide.html et aide.en.html ; le texte vient de documentation(.en).js.
"use strict";

(function () {
  const style = document.createElement("style");
  style.textContent = `
    header .onglets { margin-right: auto; display: flex; gap: 6px; }
    .onglets button, #doc nav button { font: inherit; font-size: 12.5px; color: inherit; cursor: pointer; border: none;
      padding: 4px 10px; border-radius: var(--nd-rayon-controle, 6px);
      background: rgba(var(--popup-fg-rgb, 255, 255, 255), calc(.10 * var(--popup-fond-alpha, 1))); }
    .onglets button:hover, #doc nav button:hover { background: rgba(var(--popup-fg-rgb, 255, 255, 255), calc(.2 * var(--popup-fond-alpha, 1))); }
    .onglets button.actif { font-weight: 600; background: rgba(var(--popup-fg-rgb, 255, 255, 255), calc(.28 * var(--popup-fond-alpha, 1))); }
    #corps[hidden], #doc[hidden] { display: none; }
    #doc { flex: 1 1 auto; min-height: 0; display: flex; }
    #doc nav { flex: 0 0 200px; display: flex; flex-direction: column; gap: 4px; padding: 6px 0 18px 14px; overflow-y: auto; }
    #doc nav button { text-align: left; }
    #doc nav .groupe { font-size: 11px; font-weight: 600; text-transform: uppercase; opacity: .7; margin: 10px 0 2px; }
    #doc-corps { flex: 1 1 auto; min-width: 0; overflow-y: auto; padding: 4px 18px 24px; user-select: text; }
    #doc-corps h1 { font-size: 16px; margin: 22px 0 2px; }
    #doc-corps h1:first-child { margin-top: 6px; }
    #doc-corps figure { margin: 8px 0 14px; max-width: 760px; }
    #doc-corps figure img { display: block; width: 100%; max-width: 100%; height: auto; border-radius: var(--nd-rayon-controle, 6px); -webkit-user-drag: none; }
  `;
  document.head.appendChild(style);

  const doc = document.getElementById("doc");
  const nav = doc.querySelector("nav");
  const texte = document.getElementById("doc-corps");
  const onglets = document.querySelectorAll(".onglets button");

  const balise = (nom, parent, contenu) => {
    const el = document.createElement(nom);
    if (contenu) el.textContent = contenu;
    parent.appendChild(el);
    return el;
  };

  for (const [groupe, fiches] of window.DOCUMENTATION || []) {
    balise("div", nav, groupe).className = "groupe";
    balise("h1", texte, groupe);
    for (const [id, titre, image, html] of fiches) {
      const titreH2 = balise("h2", texte, titre);
      titreH2.id = "doc-" + id;
      balise("button", nav, titre).addEventListener("click", () => titreH2.scrollIntoView({ block: "start" }));
      if (image) {
        const figure = balise("figure", texte);
        const img = balise("img", figure);
        img.loading = "lazy";
        img.alt = titre;
        img.src = "doc/" + image + ".jpg";
        // Les vignettes de la barre du haut : à leur taille, sans les étirer.
        if (image.startsWith("w-")) img.style.width = "auto";
      }
      balise("div", texte).innerHTML = html;
    }
  }

  const montrer = (documentation) => {
    doc.hidden = !documentation;
    document.getElementById("corps").hidden = documentation;
    onglets.forEach((b) => b.classList.toggle("actif", (b.dataset.onglet === "doc") === documentation));
  };
  onglets.forEach((b) => b.addEventListener("click", () => montrer(b.dataset.onglet === "doc")));
  montrer(false);

  // Appelé par la page avant d'amener une ancre à l'écran : « doc… » ouvre l'onglet Documentation.
  window.montrerOnglet = (ancre) => {
    montrer(Boolean(ancre) && (ancre === "doc" || ancre.startsWith("doc-")));
    const cible = ancre && document.getElementById(ancre);
    // Un redimensionnement qui suit l'ouverture décale le texte : on y revient, une fois.
    if (cible) {
      const pose = performance.now();
      window.addEventListener("resize", () => {
        if (performance.now() - pose < 3000) cible.scrollIntoView({ block: "start" });
      }, { once: true });
    }
  };
})();
