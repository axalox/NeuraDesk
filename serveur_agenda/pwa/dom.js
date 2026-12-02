// Les petits outils de DOM partagés par l'agenda (app.js) et les notes (notes_ui.js).
// Tout texte entre par `append` / `textContent` : jamais de `innerHTML` (une note est une donnée, pas du code).

/** `h("div", { class: "x", onclick }, enfants…)` : un élément ; `cle` pose `data-k` (voir `restaurerLesSaisies`). */
export function h(tag, attrs = {}, ...enfants) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === false || v === null || v === undefined) continue;
    if (k === "cle") el.dataset.k = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else if (k === "couleur") el.style.setProperty("--couleur", v);
    else if (k === "value") el.value = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const e of enfants.flat(Infinity)) if (e !== null && e !== undefined && e !== false) el.append(e);
  return el;
}

export const bouton = (texte, onclick, classe = "") => h("button", { type: "button", class: classe, onclick }, texte);
