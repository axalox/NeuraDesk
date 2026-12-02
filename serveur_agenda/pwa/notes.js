// Les notes privées de NeuraDesk, côté appli web : le MODÈLE et le PROTOCOLE, sans DOM.
// Il écrit exactement ce que `src/win32/notes_echange.rs` relit (`donnees_de`) et parle à
// `POST /v1/notes/echanger` de `serveur_agenda.py`, avec le jeton PERSONNEL de la personne (jamais celui du groupe).
// ⛔ Unités : `created_at` / `updated_at` en SECONDES (comme `Note` côté Rust), `modifie` en MILLISECONDES. Écrire
// `updated_at` en millisecondes ferait gagner cette note contre toutes les autres sur le PC (`instant_local`).
// ⛔ Une note n'a ni calendrier ni auteur : `calendrier: ""`, `auteur: ""` (comme Rust).
import { canonique, comparerTexte, echanger as echangerObjets, horodatage, l_emporte, nouvelId, posee } from "./agenda.js";

export const NOTES_MAX = 1500;
/** Taille maximale du JSON canonique des `donnees`, en OCTETS UTF-8 (`NOTE_MAX` du serveur, `NOTE_JSON_MAX` de Rust : `cas_de_notes.json`). */
export const NOTE_JSON_MAX = 32 * 1024;
/** `MAX_NOTE_CHARS` de notes.rs. */
export const NOTE_CHARS_MAX = 8000;
/** Une pierre tombale reste 100 jours ici (le serveur la purge à 90 : `TOMBE_JOURS_CLIENT`). */
export const TOMBE_JOURS = 100;
/** Le serveur refuse un corps de plus de 8 Mo : on s'arrête bien avant. */
export const LOT_OCTETS_MAX = 4 * 1024 * 1024;
const JOUR_MS = 86_400_000;
const ID_RE = /^[0-9a-f]{32}$/;
const JETON_RE = /^[\x21-\x7e]{20,128}$/;

const nbCaracteres = (texte) => Array.from(texte).length;
const nbOctets = (texte) => new TextEncoder().encode(texte).length;
const secondes = (ms) => Math.floor(ms / 1000);
const vivante = (o) => o !== undefined && o.genre === "note" && !o.supprime;

// ───────────────────────────── invitation ─────────────────────────────

/** Le jeton d'un compte : 20 à 128 caractères ASCII imprimables (`jeton_valide` côté Rust). */
export const jetonValide = (jeton) => typeof jeton === "string" && JETON_RE.test(jeton);

/** `NDNT1.<base64url>` → `{ jeton, cible }`, ou null. (La cible ne sert pas ici : l'appli parle à son propre serveur.) */
export function lireInvitation(code) {
  const m = /^NDNT1\.([A-Za-z0-9_-]+)={0,2}$/.exec(String(code).trim());
  if (!m) return null;
  try {
    const b64 = m[1].replace(/-/g, "+").replace(/_/g, "/");
    const brut = atob(b64 + "=".repeat((4 - (b64.length % 4)) % 4));
    const json = JSON.parse(new TextDecoder().decode(Uint8Array.from(brut, (c) => c.charCodeAt(0))));
    if (!jetonValide(json?.jeton)) return null;
    return { jeton: json.jeton, cible: typeof json.cible === "string" ? json.cible : "" };
  } catch {
    return null;
  }
}

// ───────────────────────────── objets ─────────────────────────────

/** L'objet nettoyé, ou null (`Objet::depuis_json`, genre `note`). Une pierre tombale n'a pas besoin de `content`. */
export function objetNoteValide(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  if (typeof v.id !== "string" || !ID_RE.test(v.id) || v.genre !== "note") return null;
  if ((v.calendrier ?? "") !== "" || !Number.isSafeInteger(v.modifie) || v.modifie < 0) return null;
  const d = v.donnees;
  if (d === null || typeof d !== "object" || Array.isArray(d)) return null;
  if (v.supprime !== true && typeof d.content !== "string") return null;
  if (nbOctets(canonique(d)) > NOTE_JSON_MAX) return null;
  // Un champ présent mais mal typé donnerait `NaN` (donc `null` une fois sérialisé) à la prochaine modification.
  if (["created_at", "updated_at"].some((k) => k in d && !Number.isSafeInteger(d[k]))) return null;
  if (["pinned", "archived"].some((k) => k in d && typeof d[k] !== "boolean")) return null;
  return {
    id: v.id,
    genre: "note",
    calendrier: "",
    donnees: d,
    modifie: v.modifie,
    supprime: v.supprime === true,
    auteur: typeof v.auteur === "string" ? Array.from(v.auteur).slice(0, 60).join("") : "",
  };
}

/** Fusionne `recus` dans `objets` : rend un NOUVEL objet, sans muter ; les objets d'un autre genre sont ignorés. */
export function fusionner(objets, recus) {
  const suite = { ...objets };
  for (const brut of recus) {
    const o = objetNoteValide(brut);
    if (o && (!suite[o.id] || l_emporte(o, suite[o.id]))) suite[o.id] = o;
  }
  return suite;
}

// ───────────────────────────── modifications ─────────────────────────────
// Chacune rend `{ objets }` (un nouvel objet) ou `{ erreur }` : « vide », « trop_long », « trop_gros », « plein », « inconnue ».

/** Les `donnees` sont-elles acceptables PARTOUT ? Un seul objet refusé fait refuser TOUTE la requête par le serveur. */
function verifier(donnees) {
  if (nbCaracteres(donnees.content) > NOTE_CHARS_MAX) return "trop_long";
  if (nbOctets(canonique(donnees)) > NOTE_JSON_MAX) return "trop_gros"; // 4 octets par emoji, 6 par caractère de contrôle (échappé)
  return null;
}

export function creerNote(objets, contenu, maintenant) {
  const content = String(contenu ?? "").trim();
  if (content === "") return { erreur: "vide" };
  if (Object.keys(objets).length >= NOTES_MAX) return { erreur: "plein" };
  const s = secondes(maintenant);
  const donnees = { content, pinned: false, archived: false, created_at: s, updated_at: s };
  const erreur = verifier(donnees);
  if (erreur) return { erreur };
  return { objets: posee(objets, { id: nouvelId(), genre: "note", calendrier: "", donnees, modifie: maintenant, supprime: false, auteur: "" }) };
}

/** Remplace le texte (l'alarme et les champs inconnus de cette note restent). Même texte : rien ne change. */
export function modifierNote(objets, id, contenu, maintenant) {
  const ancien = objets[id];
  if (!vivante(ancien)) return { erreur: "inconnue" };
  const content = String(contenu ?? "").trim();
  if (content === "") return { erreur: "vide" };
  if (content === ancien.donnees.content) return { objets };
  const donnees = { ...ancien.donnees, content, updated_at: Math.max(secondes(maintenant), ancien.donnees.updated_at ?? 0) };
  const erreur = verifier(donnees);
  if (erreur) return { erreur };
  return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant) }) };
}

/** Épingler / archiver n'est pas éditer le texte : `updated_at` ne bouge pas (comme `toggle-pin` côté Rust). */
function basculer(champ) {
  return (objets, id, maintenant) => {
    const ancien = objets[id];
    if (!vivante(ancien)) return { erreur: "inconnue" };
    const donnees = { ...ancien.donnees, [champ]: ancien.donnees[champ] !== true };
    return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant) }) };
  };
}
// ───────────────────────────── images ─────────────────────────────
// La note ne porte que `images: [{file, width, height}]` (les fichiers voyagent à part). ⛔ Clé ABSENTE quand il n'y en a plus :
// `"images": []` changerait l'empreinte de la note (voir `cas_de_notes.json`) et ferait diverger les appareils.

/** Le plafond d'une image sur le serveur (`IMAGE_MAX`, partagé par `cas_de_notes.json`) et le nombre d'images d'une note. */
export const IMAGE_OCTETS_MAX = 12 * 1024 * 1024;
export const IMAGES_PAR_NOTE_MAX = 8;
const NOM_IMAGE = /^[0-9a-f]{16}[.]png$/;
export const nomDImageValide = (nom) => typeof nom === "string" && NOM_IMAGE.test(nom);
const coteValide = (c) => Number.isSafeInteger(c) && c >= 1 && c <= 65535;

const imagesDe = (o) => (Array.isArray(o.donnees.images) ? o.donnees.images : []);

/** Ajoute une image (déjà posée sur le serveur) à la note. Même nom : rien ne change. Épingler/archiver-like : `updated_at` ne bouge pas. */
export function ajouterImage(objets, id, image, maintenant) {
  const ancien = objets[id];
  if (!vivante(ancien)) return { erreur: "inconnue" };
  if (!image || !nomDImageValide(image.file) || !coteValide(image.width) || !coteValide(image.height)) return { erreur: "image" };
  const liste = imagesDe(ancien);
  if (liste.some((i) => i.file === image.file)) return { objets };
  if (liste.length >= IMAGES_PAR_NOTE_MAX) return { erreur: "trop_d_images" };
  const donnees = { ...ancien.donnees, images: [...liste, { file: image.file, width: image.width, height: image.height }] };
  const erreur = verifier(donnees);
  if (erreur) return { erreur };
  return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant) }) };
}

/**
 * Remplace une image par une autre (rotation : un fichier NOUVEAU, nommé par son contenu), à la MÊME place. Un fichier déjà dans la
 * note n'y figure pas deux fois. Même nom qu'avant (quatre quarts de tour) : rien ne change.
 */
export function remplacerImage(objets, id, ancienFichier, image, maintenant) {
  const ancien = objets[id];
  if (!vivante(ancien)) return { erreur: "inconnue" };
  if (!image || !nomDImageValide(image.file) || !coteValide(image.width) || !coteValide(image.height)) return { erreur: "image" };
  const liste = imagesDe(ancien);
  const place = liste.findIndex((i) => i.file === ancienFichier);
  if (place < 0 || image.file === ancienFichier) return { objets };
  const neuve = liste.map((i, k) => (k === place ? { file: image.file, width: image.width, height: image.height } : i));
  const sans_doublon = neuve.filter((i, k) => neuve.findIndex((j) => j.file === i.file) === k);
  const donnees = { ...ancien.donnees, images: sans_doublon };
  const erreur = verifier(donnees);
  if (erreur) return { erreur };
  return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant) }) };
}

/** Retire une image de la note (le fichier reste sur le serveur jusqu'au ramasse-miettes). Plus aucune image : la clé disparaît. */
export function retirerImage(objets, id, file, maintenant) {
  const ancien = objets[id];
  if (!vivante(ancien)) return { erreur: "inconnue" };
  const liste = imagesDe(ancien);
  if (!liste.some((i) => i.file === file)) return { objets };
  const { images, ...sans } = ancien.donnees;
  const reste = liste.filter((i) => i.file !== file);
  const donnees = reste.length > 0 ? { ...sans, images: reste } : sans;
  return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant) }) };
}

export const basculerEpingle = basculer("pinned");
export const basculerArchive = basculer("archived");

/**
 * Jamais effacée d'ici : une pierre tombale (`supprime: true`), pour que la suppression atteigne les autres appareils.
 * ⛔ Elle ne garde PAS le texte (`donnees: {}`) : il resterait lisible 90 jours sur le serveur et 100 jours ici.
 */
export function supprimerNote(objets, id, maintenant) {
  const ancien = objets[id];
  if (!vivante(ancien)) return { erreur: "inconnue" };
  return { objets: posee(objets, { ...ancien, donnees: {}, supprime: true, modifie: horodatage(ancien, maintenant) }) };
}

/**
 * Efface les pierres tombales de plus de `TOMBE_JOURS` jours — mais seulement celles plus anciennes que le dernier
 * échange RÉUSSI (`derniere`, en ms) : une suppression faite hors ligne depuis plus de 100 jours n'a peut-être jamais
 * atteint le serveur, et l'effacer ferait revenir la note. Sans échange réussi, rien n'est purgé (même objet rendu).
 */
export function purgerLesTombes(objets, maintenant, derniere) {
  if (!derniere) return objets;
  const horizon = maintenant - TOMBE_JOURS * JOUR_MS;
  const restants = Object.entries(objets).filter(([, o]) => !(o.genre === "note" && o.supprime && o.modifie < horizon && o.modifie < derniere));
  return restants.length === Object.keys(objets).length ? objets : Object.fromEntries(restants);
}

/** Combien d'objets n'ont pas atteint le serveur (modifiés après le dernier échange réussi) : un départ les PERDRAIT. */
export const nonEnvoyees = (objets, derniere) => Object.values(objets).filter((o) => o.modifie > derniere).length;

// ───────────────────────────── affichage ─────────────────────────────

/** Un caractère d'étiquette : alphanumérique Unicode, `_`, `-` ou `/` (même règle que `notes::extract_tags` de l'application). */
const carEtiquette = (c) => /[\p{L}\p{N}_\-/]/u.test(c);

/** Le texte SANS ses blocs ``` (clôture comprise ; un bloc non refermé court jusqu'à la fin) ni ses `code` de ligne. */
function sansCode(texte) {
  let enBloc = false;
  return texte.split("\n").map((ligne) => {
    if (/^[ \t]*```/.test(ligne)) { enBloc = !enBloc; return ""; }
    return enBloc ? "" : ligne.replace(/`[^`\n]*`/g, (m) => " ".repeat(m.length));
  }).join("\n");
}

/** Les étiquettes `#mot` / `#a/b` d'un texte, dédupliquées sans tenir compte de la casse (casse de la 1re occurrence). */
export function extraireEtiquettes(contenu) {
  const c = [...sansCode(String(contenu))];
  const vues = new Set();
  const rendu = [];
  for (let i = 0; i < c.length; i += 1) {
    if (c[i] !== "#" || (i > 0 && !/\s/u.test(c[i - 1]))) continue;
    let j = i + 1;
    while (j < c.length && carEtiquette(c[j])) j += 1;
    const tag = c.slice(i + 1, j).join("").split("/").filter(Boolean).join("/");
    if (tag && /[\p{L}\p{N}_-]/u.test(tag) && !vues.has(tag.toLowerCase())) { vues.add(tag.toLowerCase()); rendu.push(tag); }
    i = j - 1;
  }
  return rendu;
}

/** Une étiquette en porte aussi ses descendantes : filtrer sur `projets` garde `#projets/x` (`cle` en minuscules). */
const porteEtiquette = (contenu, cle) => extraireEtiquettes(contenu).some((t) => { const l = t.toLowerCase(); return l === cle || l.startsWith(cle + "/"); });

/** Les notes à montrer : épinglées d'abord, puis la plus récemment éditée ; `archivees` choisit la corbeille douce.
 *  `filtres` : `epinglees` (seulement les épinglées) et `etiquette` (nom, sans tenir compte de la casse). */
export function notesAffichees(objets, archivees, recherche = "", { epinglees = false, etiquette = "" } = {}) {
  const q = recherche.trim().toLowerCase();
  const cle = etiquette.toLowerCase();
  return Object.values(objets)
    .filter((o) => vivante(o) && (o.donnees.archived === true) === archivees && (q === "" || String(o.donnees.content).toLowerCase().includes(q))
      && (!epinglees || o.donnees.pinned === true) && (cle === "" || porteEtiquette(o.donnees.content, cle)))
    .sort((a, b) => Number(b.donnees.pinned === true) - Number(a.donnees.pinned === true) || (b.donnees.updated_at ?? 0) - (a.donnees.updated_at ?? 0) || comparerTexte(a.id, b.id));
}

/** Les puces : chaque étiquette portée par une note vivante du mode (Notes / Archivées), avec son nombre de notes, triées par nom. */
export function etiquettesDesNotes(objets, archivees) {
  const comptes = new Map();
  for (const o of Object.values(objets)) {
    if (!vivante(o) || (o.donnees.archived === true) !== archivees) continue;
    for (const t of extraireEtiquettes(o.donnees.content)) {
      const k = t.toLowerCase();
      comptes.set(k, { nom: comptes.get(k)?.nom ?? t, nombre: (comptes.get(k)?.nombre ?? 0) + 1 });
    }
  }
  return [...comptes.values()].sort((a, b) => comparerTexte(a.nom.toLowerCase(), b.nom.toLowerCase()));
}

// ───────────────────────────── protocole ─────────────────────────────

/** Un échange complet avec le serveur (jeton personnel) ; rend les notes fusionnées. Lève `jeton`, `reseau`, `quota` ou `reponse`. */
export const echanger = (objets, jeton, fetchFn = fetch) =>
  echangerObjets(objets, jeton, fetchFn, { chemin: "/v1/notes/echanger", fusion: fusionner, octetsMax: LOT_OCTETS_MAX });
