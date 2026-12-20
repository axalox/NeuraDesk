// Les LIVRES du Lecteur de NeuraDesk, côté appli web : le MODÈLE et le PROTOCOLE, sans DOM.
// Il écrit exactement ce que `src/win32/lecteur_sync.rs` relit et parle à `POST /v1/livres/echanger` de `serveur_agenda.py`, avec le
// jeton PERSONNEL (celui des notes : un seul compte). Une fiche de livre = un objet `livre`, une annotation = un objet `annotation`.
// ⛔ Les identifiants se DÉDUISENT (livre : les 32 premiers signes de l'empreinte du fichier ; annotation : SHA-256 de
// « <empreinte>:<aid> », 32 premiers signes) : un objet dont l'identifiant ne correspond pas est ignoré. Vecteurs communs avec Rust
// et Python : `cas_de_livres.json`. ⛔ Un chemin de fichier n'existe jamais ici (il ne quitte pas le PC).
// ⛔ Unités : `modifie` et `luMs` en MILLISECONDES.

import { canonique, echanger as echangerObjets, horodatage, l_emporte, posee } from "./agenda.js";

const ID_RE = /^[0-9a-f]{32}$/;
const SHA_RE = /^[0-9a-f]{64}$/;
const AID_RE = /^[A-Za-z0-9_-]{1,40}$/;
const LOT_OCTETS_MAX = 4 * 1024 * 1024;
const JOUR_MS = 86_400_000;
export const TOMBE_JOURS = 100;
// Les bornes du serveur (`LIVRE_*` de serveur_agenda.py) et de `lecteur.rs` / `lecteur_annotations.rs`.
export const EXTENSIONS = ["epub", "mobi", "azw", "azw3", "fb2", "fbz", "cbz", "pdf"];
export const COULEURS = ["jaune", "vert", "bleu", "rose"];
export const GENRES_ANNOTATION = ["surlignage", "signet"];
export const OBJET_OCTETS_MAX = 8 * 1024;
export const TAILLE_MAX = 512 * 1024 * 1024;
export const ENTIER_MAX = Number.MAX_SAFE_INTEGER;
/** Ce que le lecteur web sait ouvrir SANS danger : pas de PDF (sa page garde `allow-scripts` à côté de `allow-same-origin`). */
export const EXTENSIONS_WEB = ["epub", "mobi", "azw", "azw3", "fb2", "fbz", "cbz"];

const nbOctets = (t) => new TextEncoder().encode(t).length;
const nbCaracteres = (t) => Array.from(t).length;

// ───────────────────────────── SHA-256 (synchrone : `crypto.subtle` est asynchrone) ─────────────────────────────

const K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
  0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
  0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
  0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
  0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
  0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

/** L'empreinte SHA-256 d'un texte, en hexadécimal minuscule. */
export function sha256(texte) {
  const octets = new TextEncoder().encode(texte);
  const bits = octets.length * 8;
  const total = (((octets.length + 9 + 63) >> 6) << 6);
  const m = new Uint8Array(total);
  m.set(octets);
  m[octets.length] = 0x80;
  new DataView(m.buffer).setUint32(total - 4, bits >>> 0);
  new DataView(m.buffer).setUint32(total - 8, Math.floor(bits / 2 ** 32));
  const h = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
  const w = new Uint32Array(64);
  const vue = new DataView(m.buffer);
  const rot = (x, n) => (x >>> n) | (x << (32 - n));
  for (let bloc = 0; bloc < total; bloc += 64) {
    for (let i = 0; i < 16; i++) w[i] = vue.getUint32(bloc + i * 4);
    for (let i = 16; i < 64; i++) {
      const s0 = rot(w[i - 15], 7) ^ rot(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rot(w[i - 2], 17) ^ rot(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) | 0;
    }
    let [a, b, c, d, e, f, g, hh] = h;
    for (let i = 0; i < 64; i++) {
      const t1 = (hh + (rot(e, 6) ^ rot(e, 11) ^ rot(e, 25)) + ((e & f) ^ (~e & g)) + K[i] + w[i]) | 0;
      const t2 = ((rot(a, 2) ^ rot(a, 13) ^ rot(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
      hh = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
    }
    h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
  }
  return Array.from(h, (x) => x.toString(16).padStart(8, "0")).join("");
}

// ───────────────────────────── identifiants ─────────────────────────────

export const idDeLivre = (empreinte) => empreinte.slice(0, 32);
export const idDAnnotation = (empreinte, aid) => sha256(`${empreinte}:${aid}`).slice(0, 32);

// ───────────────────────────── validation (miroir de `livre_valide` / `annotation_valide`) ─────────────────────────────

const texteBorne = (d, cle, max) => !(cle in d) || (typeof d[cle] === "string" && nbCaracteres(d[cle]) <= max);
const entierEntre = (d, cle, haut) => !(cle in d) || (Number.isSafeInteger(d[cle]) && d[cle] >= 0 && d[cle] <= haut);
const objetSimple = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

export function livreValide(id, d) {
  if (!objetSimple(d) || !Object.keys(d).every((k) => ["sha", "nom", "taille", "ext", "position", "fraction", "luMs", "dossier", "rangeMs"].includes(k))) return false;
  if (typeof d.sha !== "string" || !SHA_RE.test(d.sha) || id !== idDeLivre(d.sha)) return false;
  if ("ext" in d && !EXTENSIONS.includes(d.ext)) return false;
  if ("fraction" in d && !(typeof d.fraction === "number" && d.fraction >= 0 && d.fraction <= 1)) return false;
  if ("dossier" in d && !cheminDeDossierValide(d.dossier)) return false;
  return texteBorne(d, "nom", 300) && texteBorne(d, "position", 2048) && entierEntre(d, "taille", TAILLE_MAX) && entierEntre(d, "luMs", ENTIER_MAX)
    && entierEntre(d, "rangeMs", ENTIER_MAX);
}

/** Le rangement d'un livre : la liste des NOMS de dossiers de la racine au dossier (vide : la racine). MÊMES règles que
 *  `dossier_de_livre_valide` du serveur. Le téléphone ne range pas : il garde le rangement que le PC a posé (voir `noterLaPosition`). */
export function cheminDeDossierValide(chemin) {
  if (!Array.isArray(chemin) || chemin.length > 8) return false;
  return chemin.every((n) => typeof n === "string" && nbCaracteres(n) >= 1 && nbCaracteres(n) <= 80 && n === n.trim() && !n.includes("/") && !/[\u0000-\u001f\u007f-\u009f]/.test(n));
}

export function annotationValide(id, d) {
  if (!objetSimple(d) || !Object.keys(d).every((k) => ["livre", "aid", "genre", "cfi", "couleur", "extrait", "note", "creeMs"].includes(k))) return false;
  if (typeof d.livre !== "string" || !SHA_RE.test(d.livre) || typeof d.aid !== "string" || !AID_RE.test(d.aid)) return false;
  if (id !== idDAnnotation(d.livre, d.aid) || !GENRES_ANNOTATION.includes(d.genre)) return false;
  if (typeof d.cfi !== "string" || d.cfi.length === 0 || nbCaracteres(d.cfi) > 2048) return false;
  if ("couleur" in d && !(d.couleur === "" || COULEURS.includes(d.couleur))) return false;
  return texteBorne(d, "extrait", 600) && texteBorne(d, "note", 2000) && entierEntre(d, "creeMs", ENTIER_MAX);
}

/** L'objet nettoyé, ou null (`Objet::depuis_json` + la validation de son genre). */
export function objetLivreValide(v) {
  if (!objetSimple(v) || typeof v.id !== "string" || !ID_RE.test(v.id)) return null;
  if ((v.calendrier ?? "") !== "" || !Number.isSafeInteger(v.modifie) || v.modifie < 0) return null;
  if (v.genre !== "livre" && v.genre !== "annotation") return null;
  if (v.donnees === undefined || nbOctets(canonique(v.donnees)) > OBJET_OCTETS_MAX) return null;
  if (!(v.genre === "livre" ? livreValide : annotationValide)(v.id, v.donnees)) return null;
  return {
    id: v.id, genre: v.genre, calendrier: "", donnees: v.donnees, modifie: v.modifie, supprime: v.supprime === true,
    auteur: typeof v.auteur === "string" ? Array.from(v.auteur).slice(0, 60).join("") : "",
  };
}

/** Fusionne `recus` dans `objets` : rend un NOUVEL objet, sans muter ; ce qui n'est pas un livre ni une annotation est ignoré. */
export function fusionner(objets, recus) {
  const suite = { ...objets };
  for (const brut of recus) {
    const o = objetLivreValide(brut);
    if (o && (!suite[o.id] || l_emporte(o, suite[o.id]))) suite[o.id] = o;
  }
  return suite;
}

/** Un échange complet avec le serveur (jeton personnel). Lève `jeton`, `reseau`, `quota` ou `reponse`. */
export const echanger = (objets, jeton, fetchFn = fetch) =>
  echangerObjets(objets, jeton, fetchFn, { chemin: "/v1/livres/echanger", fusion: fusionner, octetsMax: LOT_OCTETS_MAX });

export function purgerLesTombes(objets, maintenant, derniere) {
  if (!derniere) return objets;
  const horizon = maintenant - TOMBE_JOURS * JOUR_MS;
  const restants = Object.entries(objets).filter(([, o]) => !(o.supprime && o.modifie < horizon && o.modifie < derniere));
  return restants.length === Object.keys(objets).length ? objets : Object.fromEntries(restants);
}

export const nonEnvoyes = (objets, derniere) => Object.values(objets).filter((o) => o.modifie > derniere).length;

// ───────────────────────────── lire ─────────────────────────────

/** Les livres, du plus récemment lu au plus ancien. */
export function livres(objets) {
  return Object.values(objets)
    .filter((o) => o.genre === "livre" && !o.supprime)
    .map((o) => ({ id: o.id, ...o.donnees, nom: o.donnees.nom ?? "", fraction: o.donnees.fraction ?? 0, luMs: o.donnees.luMs ?? 0 }))
    .sort((a, b) => b.luMs - a.luMs || (a.sha < b.sha ? -1 : 1));
}

const cleDeNom = (nom) => nom.toLowerCase();

/** Le chemin le plus long de `chemin` qui existe encore dans `liste` (un dossier peut disparaître après une synchro). */
export function cheminExistant(liste, chemin) {
  const existant = [];
  for (const nom of chemin) {
    const suite = [...existant, nom];
    if (!liste.some((l) => (l.dossier ?? []).length >= suite.length && suite.every((n, i) => cleDeNom(l.dossier[i]) === cleDeNom(n)))) break;
    existant.push(nom);
  }
  return existant;
}

/**
 * Ce qu'on voit en ouvrant le dossier `chemin` (liste de noms ; vide : la racine) : ses sous-dossiers, avec le nombre de livres qu'ils
 * contiennent (tous niveaux), et les livres rangés DIRECTEMENT ici. Un livre sans « dossier » est à la racine. Les noms se comparent
 * sans tenir compte de la casse, comme sur le PC ; un dossier prend le nom (et la casse) du premier livre qui le nomme, dans l'ordre
 * alphabétique des livres — le même d'un affichage à l'autre. Les dossiers vides n'existent pas ici : seul un livre fait un dossier.
 */
export function contenuDuDossier(liste, chemin) {
  const profondeur = chemin.length;
  const dans = (l) => (l.dossier ?? []);
  const sous = new Map();
  const ici = [];
  const ordonnes = [...liste].sort((a, b) => (a.nom ?? "").localeCompare(b.nom ?? "", "fr") || (a.sha < b.sha ? -1 : 1));
  for (const l of ordonnes) {
    const d = dans(l);
    if (d.length < profondeur || !chemin.every((n, i) => cleDeNom(d[i]) === cleDeNom(n))) continue;
    if (d.length === profondeur) {
      ici.push(l);
      continue;
    }
    const nom = d[profondeur];
    const fiche = sous.get(cleDeNom(nom)) ?? { nom, total: 0 };
    fiche.total += 1;
    sous.set(cleDeNom(nom), fiche);
  }
  const dossiers = [...sous.values()].sort((a, b) => a.nom.localeCompare(b.nom, "fr"));
  // Les livres d'un dossier : du plus récemment lu au plus ancien, comme la liste d'avant.
  ici.sort((a, b) => b.luMs - a.luMs || (a.sha < b.sha ? -1 : 1));
  return { dossiers, livres: ici };
}

/** Les annotations VISIBLES d'un livre, dans l'ordre où elles ont été créées. */
export function annotationsDuLivre(objets, sha) {
  return Object.values(objets)
    .filter((o) => o.genre === "annotation" && !o.supprime && o.donnees.livre === sha)
    .map((o) => ({ id: o.id, ...o.donnees, couleur: o.donnees.couleur ?? "", extrait: o.donnees.extrait ?? "", note: o.donnees.note ?? "", creeMs: o.donnees.creeMs ?? 0 }))
    .sort((a, b) => a.creeMs - b.creeMs || (a.aid < b.aid ? -1 : 1));
}

// ───────────────────────────── écrire (jamais de mutation : on rend de NOUVEAUX objets) ─────────────────────────────

const AUTEUR = "web";

/** Note où l'on en est dans un livre ; la fiche est créée si elle n'existe pas encore (livre lu d'abord ici). */
export function noterLaPosition(objets, sha, { nom = "", ext, taille, position, fraction }, maintenant) {
  if (!SHA_RE.test(sha)) return objets;
  const id = idDeLivre(sha);
  const ancien = objets[id];
  const d = { sha, nom: nom || ancien?.donnees.nom || "", position: String(position ?? "").slice(0, 2048), luMs: maintenant };
  d.fraction = Number.isFinite(fraction) ? Math.round(Math.min(1, Math.max(0, fraction)) * 10_000) / 10_000 : 0;
  const extension = ext ?? ancien?.donnees.ext;
  if (EXTENSIONS.includes(extension)) d.ext = extension;
  const t = taille ?? ancien?.donnees.taille;
  if (Number.isSafeInteger(t) && t >= 0 && t <= TAILLE_MAX) d.taille = t;
  // ⛔ Le rangement vient du PC : lire un livre ici ne doit PAS l'effacer (la fiche, plus récente, l'emporterait partout).
  if (ancien && "dossier" in ancien.donnees) d.dossier = ancien.donnees.dossier;
  if (ancien && "rangeMs" in ancien.donnees) d.rangeMs = ancien.donnees.rangeMs;
  if (!livreValide(id, d)) return objets;
  return posee(objets, { id, genre: "livre", calendrier: "", donnees: d, modifie: horodatage(ancien, maintenant), supprime: false, auteur: AUTEUR });
}

function neuveAnnotation(objets, sha, aid, champs, maintenant, supprime = false) {
  const id = idDAnnotation(sha, aid);
  const d = { livre: sha, aid, genre: champs.genre, cfi: champs.cfi, couleur: champs.couleur ?? "", extrait: champs.extrait ?? "", note: champs.note ?? "", creeMs: champs.creeMs };
  if (!annotationValide(id, d)) return objets;
  return posee(objets, { id, genre: "annotation", calendrier: "", donnees: d, modifie: horodatage(objets[id], maintenant), supprime, auteur: AUTEUR });
}

/** Ajoute un surlignage ou un signet. L'identifiant (`aid`) est tiré au hasard ; un signet n'a pas de couleur. */
export function ajouterAnnotation(objets, sha, { genre, cfi, couleur, extrait }, aid, maintenant) {
  const surlignage = genre === "surlignage";
  if (surlignage && !COULEURS.includes(couleur)) return objets;
  const champs = { genre, cfi, couleur: surlignage ? couleur : "", extrait: String(extrait ?? "").slice(0, 600), note: "", creeMs: maintenant };
  return neuveAnnotation(objets, sha, aid, champs, maintenant);
}

export function modifierAnnotation(objets, sha, aid, { couleur, note }, maintenant) {
  const o = objets[idDAnnotation(sha, aid)];
  if (!o || o.supprime) return objets;
  const d = o.donnees;
  const neuf = { ...d, note: note !== undefined ? String(note).slice(0, 2000) : d.note ?? "" };
  if (d.genre === "surlignage" && COULEURS.includes(couleur)) neuf.couleur = couleur;
  return neuveAnnotation(objets, sha, aid, neuf, maintenant);
}

/** Supprime en laissant une pierre tombale (texte et note vidés), comme `Carnet::supprimer`. */
export function supprimerAnnotation(objets, sha, aid, maintenant) {
  const o = objets[idDAnnotation(sha, aid)];
  if (!o || o.supprime) return objets;
  return neuveAnnotation(objets, sha, aid, { ...o.donnees, extrait: "", note: "" }, maintenant, true);
}

/** Un identifiant d'annotation au hasard (`[A-Za-z0-9_-]`, 22 signes). */
export function nouvelAid() {
  const o = new Uint8Array(16);
  crypto.getRandomValues(o);
  return Array.from(o, (b) => b.toString(16).padStart(2, "0")).join("").slice(0, 22);
}
