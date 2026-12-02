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

/** Les notes à montrer : épinglées d'abord, puis la plus récemment éditée ; `archivees` choisit la corbeille douce. */
export function notesAffichees(objets, archivees, recherche = "") {
  const q = recherche.trim().toLowerCase();
  return Object.values(objets)
    .filter((o) => vivante(o) && (o.donnees.archived === true) === archivees && (q === "" || String(o.donnees.content).toLowerCase().includes(q)))
    .sort((a, b) => Number(b.donnees.pinned === true) - Number(a.donnees.pinned === true) || (b.donnees.updated_at ?? 0) - (a.donnees.updated_at ?? 0) || comparerTexte(a.id, b.id));
}

// ───────────────────────────── protocole ─────────────────────────────

/** Un échange complet avec le serveur (jeton personnel) ; rend les notes fusionnées. Lève `jeton`, `reseau`, `quota` ou `reponse`. */
export const echanger = (objets, jeton, fetchFn = fetch) =>
  echangerObjets(objets, jeton, fetchFn, { chemin: "/v1/notes/echanger", fusion: fusionner, octetsMax: LOT_OCTETS_MAX });
