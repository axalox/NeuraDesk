// L'historique « défaire / refaire » de l'applet « Équations » — partie pure, testée par `tools/equations_historique_test.cjs`.
// Celui de MathLive ne voit ni la zone LaTeX ni « Effacer » : un seul historique, sur le code LaTeX.
(function (racine) {
  const ETAPES_MAX = 200;
  const PAUSE_MS = 600; // une frappe plus rapprochée prolonge l'étape en cours

  const creer = (latex) => ({ passe: [], present: latex, futur: [], frappe: false, instant: 0 });
  const peutDefaire = (h) => h.passe.length > 0;
  const peutRefaire = (h) => h.futur.length > 0;

  function noter(h, latex, { frappe = false, instant = Date.now() } = {}) {
    if (latex === h.present) return h;
    const fondre = frappe && h.frappe && instant - h.instant < PAUSE_MS;
    const passe = fondre ? h.passe : [...h.passe, h.present].slice(-ETAPES_MAX);
    return { passe, present: latex, futur: [], frappe, instant };
  }

  function defaire(h) {
    if (!peutDefaire(h)) return h;
    return { passe: h.passe.slice(0, -1), present: h.passe[h.passe.length - 1], futur: [h.present, ...h.futur], frappe: false, instant: 0 };
  }

  function refaire(h) {
    if (!peutRefaire(h)) return h;
    return { passe: [...h.passe, h.present], present: h.futur[0], futur: h.futur.slice(1), frappe: false, instant: 0 };
  }

  const api = { ETAPES_MAX, creer, noter, defaire, refaire, peutDefaire, peutRefaire };
  if (typeof module !== "undefined") module.exports = api;
  else racine.NDHistorique = api;
})(typeof window !== "undefined" ? window : globalThis);
