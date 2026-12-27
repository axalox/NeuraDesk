// Le classement de la recherche du dash. Fonctions pures, testées par `tools/test_dash_recherche.js`.
// Barème adapté de Seek (github.com/Aayush-shrma/seek, MIT — voir THIRD-PARTY-NOTICES.md).

// Ce qu'on tape quand on veut une application sans la nommer. Le premier mot est le plus typique.
// Clé : le nom plié, ou son début (« microsoft word » couvre « microsoft word 2021 »).
const MOTS = {
  "google chrome": "navigateur browser internet web",
  "microsoft edge": "navigateur browser internet web",
  "mozilla firefox": "navigateur browser internet web",
  "firefox": "navigateur browser internet web",
  "brave": "navigateur browser internet web",
  "vivaldi": "navigateur browser internet web",
  "opera": "navigateur browser internet web",
  "bloc-notes": "texte editeur notepad",
  "notepad": "texte editeur bloc-notes",
  "notepad++": "texte editeur code",
  "visual studio code": "code editeur developpement vscode",
  "word": "texte document traitement lettre",
  "microsoft word": "texte document traitement lettre",
  "excel": "tableur calcul feuille",
  "microsoft excel": "tableur calcul feuille",
  "powerpoint": "presentation diapositives",
  "microsoft powerpoint": "presentation diapositives",
  "libreoffice writer": "texte document lettre",
  "libreoffice calc": "tableur calcul feuille",
  "libreoffice impress": "presentation diapositives",
  "outlook": "mail courriel email messagerie",
  "thunderbird": "mail courriel email messagerie",
  "calculatrice": "calcul calculator",
  "paint": "dessin image peinture",
  "gimp": "photo image retouche dessin",
  "krita": "dessin peinture image",
  "inkscape": "dessin vectoriel svg",
  "vlc": "video musique lecteur film media",
  "spotify": "musique audio",
  "audacity": "audio son montage enregistrement",
  "obs studio": "enregistrement ecran streaming capture video",
  "discord": "chat vocal messagerie discussion",
  "whatsapp": "chat messagerie discussion",
  "telegram": "chat messagerie discussion",
  "terminal": "console commande shell invite",
  "windows powershell": "console commande shell terminal",
  "powershell": "console commande shell terminal",
  "invite de commandes": "console cmd shell terminal",
  "explorateur de fichiers": "fichiers dossiers explorer",
  "gestionnaire des taches": "processus performances taskmgr",
  "parametres": "reglages configuration options settings",
  "panneau de configuration": "reglages parametres options",
  "outil capture d'ecran": "capture screenshot",
  "7-zip": "archive zip compression",
  "winrar": "archive zip compression",
  "steam": "jeux games",
  "acrobat": "pdf lecteur",
  "sumatrapdf": "pdf lecteur",
};

function plier(texte) {
  return (texte || "").normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase().replace(/\s+/g, " ").trim();
}

function motsDe(texte) {
  return texte.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
}

// Les mots de sens d'un nom plié : la clé la plus longue qui est le nom, ou son début suivi d'une version.
function motsCles(nom) {
  let cle = "";
  for (const k of Object.keys(MOTS)) {
    const reste = nom.slice(k.length);
    if (k.length > cle.length && nom.startsWith(k) && /^( [\d(][^a-z]*(\([^)]*\))?)?$/.test(reste)) cle = k;
  }
  return cle ? MOTS[cle].split(" ") : [];
}

// Insertions, suppressions, substitutions et voisins échangés coûtent 1.
function distance(a, b) {
  const d = Array.from({ length: a.length + 1 }, (_, i) => [i, ...Array(b.length).fill(0)]);
  for (let j = 0; j <= b.length; j++) d[0][j] = j;
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const cout = a[i - 1] === b[j - 1] ? 0 : 1;
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + cout);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1);
    }
  }
  return d[a.length][b.length];
}

function noteFaute(nom, mots, q) {
  const max = q.length <= 3 ? 0 : q.length <= 7 ? 1 : 2;
  if (max === 0) return null;
  let meilleure = null;
  for (const c of [...mots, nom]) {
    const entier = distance(q, c);
    let debut = Infinity;
    for (let n = q.length - 1; n <= q.length + 1 && n < c.length; n++) debut = Math.min(debut, distance(q, c.slice(0, n)));
    const s = entier <= max ? 90 - 8 * entier : debut <= max ? 80 - 8 * debut : null;
    if (s !== null) meilleure = Math.max(meilleure ?? -Infinity, s - nom.length / 8);
  }
  return meilleure;
}

function noteNom(nom, q) {
  if (nom === q) return 200;
  if (nom.startsWith(q)) return 160 - nom.length / 4;
  const mots = motsDe(nom);
  if (mots.some((m) => m.startsWith(q))) return 130 - nom.length / 4;
  if (q.length >= 2 && mots.map((m) => m[0]).join("").startsWith(q)) return 125;
  if (nom.includes(q)) return 95 - nom.length / 4;
  if (q.length >= 3) {
    let a = -1, trous = 0, tout = true;
    for (const c of q) {
      const i = nom.indexOf(c, a + 1);
      if (i < 0) { tout = false; break; }
      if (a >= 0) trous += i - a - 1;
      a = i;
    }
    if (tout && 70 - 3 * trous > 20) return 70 - 3 * trous;
  }
  return noteFaute(nom, mots, q);
}

function noteSens(nom, description, q) {
  if (q.length < 2) return null;
  const cles = motsCles(nom);
  let i = cles.indexOf(q);
  if (i >= 0) return i === 0 ? 140 : 115;
  if (q.length >= 3) {
    i = cles.findIndex((k) => k.startsWith(q));
    if (i >= 0) return i === 0 ? 105 : 95;
    const connus = [...motsDe(nom), ...cles];
    const demandes = q.split(" ");
    if (demandes.length > 1 && demandes.every((t) => [...connus, ...motsDe(description)].some((m) => m.startsWith(t)))) return 76;
    if (description.includes(q)) return 60;
  }
  if (q.length >= 5 && cles.some((k) => distance(q, k) <= (q.length >= 8 ? 2 : 1))) return 72;
  return null;
}

// La note d'une application pour une saisie DÉJÀ PLIÉE ; `null` = elle ne correspond pas.
function noteRecherche(app, q) {
  if (q === "") return 0;
  const nom = plier(app.name);
  const n = noteNom(nom, q);
  const s = n !== null && n >= 160 ? null : noteSens(nom, plier(app.description), q);
  let note = n === null ? s : s === null ? n : Math.max(n, s);
  if (note === null) return null;
  // Un désinstalleur ne doit jamais passer devant le programme qu'il enlève.
  if (/desinstall|uninstall/.test(nom) && !/desinstall|uninstall/.test(q)) note -= 150;
  return note;
}

// Ce qui a été choisi pour une saisie voisine (l'une commence par l'autre).
function bonusAppris(choix, q, nom) {
  if (q === "") return 0;
  const cle = nom.toLowerCase();
  let fois = 0;
  for (const [saisie, apps] of Object.entries(choix)) {
    if (saisie.startsWith(q) || (saisie.length >= 2 && q.startsWith(saisie))) fois += apps[cle] || 0;
  }
  return 60 * Math.min(fois, 5);
}

if (typeof module !== "undefined") module.exports = { plier, noteRecherche, bonusAppris };
