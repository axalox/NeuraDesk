// La RECHERCHE SUR LE WEB depuis un texte surligné — PARTAGÉE par le Lecteur de NeuraDesk (`lecteur.html`) et la page web du
// serveur. Script classique (pas un module) : il pose `NDRecherche` sur `window`.
//
// ⛔ La table est DOUBLÉE en Rust (`win32/lecteur_recherche.rs`, qui construit l'adresse dans l'application) : le test
// `la_table_js_est_la_meme` les garde identiques — modifier l'une sans l'autre le fait échouer.
// ⚠️ Le texte sélectionné PART chez le moteur : seulement sur un clic de l'utilisateur, jamais automatiquement.
(function () {
  var TEXTE_MAX = 200;
  var DEFAUT = "duckduckgo";
  var MOTEURS = [
    { id: "duckduckgo", libelle: "DuckDuckGo", debut: "https://duckduckgo.com/?q=" },
    { id: "wikipedia", libelle: "Wikipédia", debut: "https://fr.wikipedia.org/w/index.php?search=" },
    { id: "google", libelle: "Google", debut: "https://www.google.com/search?q=" },
    { id: "qwant", libelle: "Qwant", debut: "https://www.qwant.com/?q=" },
  ];
  function nettoyer(texte) {
    return Array.from(String(texte || "").replace(/[\u0000-\u001f\u007f-\u009f]/g, " ").replace(/\s+/g, " ").trim()).slice(0, TEXTE_MAX).join("").trim();
  }
  function moteur(id) {
    for (var i = 0; i < MOTEURS.length; i++) if (MOTEURS[i].id === id) return MOTEURS[i];
    return MOTEURS[0];
  }
  // L'adresse à ouvrir, ou "" si le texte est vide une fois nettoyé.
  function adresse(id, texte) {
    var t = nettoyer(texte);
    return t ? moteur(id).debut + encodeURIComponent(t).replace(/[!'()*]/g, function (c) { return "%" + c.charCodeAt(0).toString(16).toUpperCase(); }) : "";
  }
  window.NDRecherche = { MOTEURS: MOTEURS, DEFAUT: DEFAUT, nettoyer: nettoyer, moteur: moteur, adresse: adresse };
})();
