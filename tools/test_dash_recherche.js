// node tools/test_dash_recherche.js
const assert = require("node:assert");
const { plier, noteRecherche, bonusAppris } = require("../assets/popups/dash_recherche.js");

const app = (name, description = "") => ({ name, description });
const note = (nom, q, desc) => noteRecherche(app(nom, desc), plier(q));
const premier = (noms, q) =>
  noms.map((n) => [note(n, q), n]).filter((r) => r[0] !== null).sort((a, b) => b[0] - a[0])[0]?.[1];

assert.ok(note("Visual Studio Code", "vsc") !== null, "initiales");
assert.ok(note("Google Chrome", "chorme") !== null, "lettres échangées");
assert.ok(note("Terminal", "turminal") !== null, "une faute");
assert.ok(note("Paramètres", "parametres") >= 160, "accents repliés");
assert.ok(note("Google Chrome", "navigateur") > 100, "mot de sens");
assert.ok(note("Microsoft Word 2021", "texte") !== null, "le mot de sens couvre les versions");
assert.strictEqual(note("Word Viewer Manuals", "lettre"), null, "pas un autre produit du même début");
assert.strictEqual(note("Bloc-notes", "zzzz"), null);
assert.strictEqual(premier(["Désinstaller Steam", "Steam"], "steam"), "Steam");
assert.strictEqual(premier(["Uninstall VLC", "VLC media player"], "vlc"), "VLC media player");
assert.strictEqual(premier(["Add Text Express", "Bloc-notes"], "texte"), "Bloc-notes");
assert.strictEqual(premier(["Calculatrice", "Calendrier"], "calc"), "Calculatrice");

const choix = { power: { "windows powershell": 2 } };
assert.ok(bonusAppris(choix, "pow", "Windows PowerShell") > bonusAppris(choix, "pow", "PowerPoint"));
assert.ok(bonusAppris(choix, "powers", "Windows PowerShell") > 0);
assert.strictEqual(bonusAppris(choix, "chrome", "Windows PowerShell"), 0);
console.log("classement du dash : OK");
