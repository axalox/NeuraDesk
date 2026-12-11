// Les COMMANDES et les SCRIPTS de NeuraDesk, côté appli web : le MODÈLE et le PROTOCOLE, sans DOM.
// Il écrit exactement ce que `src/win32/fichiers_sync.rs` relit et parle à `POST /v1/fichiers/echanger` de `serveur_agenda.py`,
// avec le jeton PERSONNEL (celui des notes : un seul compte). Un fichier = un objet `{famille, ref, contenu}` ; un dossier (même
// vide) = `{famille, ref, dossier: true}` ; une suppression = une pierre tombale (`supprime: true`, contenu vidé).
// ⛔ Unités : `modifie` en MILLISECONDES. ⛔ Les identifiants se DÉDUISENT du chemin (`id_de` de Rust) : un objet dont l'identifiant
// ne correspond pas à son chemin est ignoré par NeuraDesk.
// ⛔ Un script écrit d'ici arrive sur le PC en SALLE D'ATTENTE : il ne se lance qu'après validation sur le PC (jamais d'exécution
// à distance).
import { canonique, comparerTexte, echanger as echangerObjets, horodatage, l_emporte, posee } from "./agenda.js";

export const FAMILLE_COMMANDES = "commandes";
export const FAMILLE_SCRIPT = "script";
const FAMILLES = ["script", "touches", "commandes"];
const ID_RE = /^[0-9a-f]{32}$/;
const LOT_OCTETS_MAX = 4 * 1024 * 1024;
const JOUR_MS = 86_400_000;
/** Pierres tombales gardées 100 jours ici (le serveur les purge à 90). */
export const TOMBE_JOURS = 100;

// Les bornes de `commandes.rs` et de `scripts.rs`.
export const COMMANDES_MAX = 500;
export const DOSSIERS_MAX = 100;
export const NOM_COMMANDE_MAX = 80;
export const TEXTE_COMMANDE_MAX = 16_000;
export const SCRIPT_OCTETS_MAX = 256 * 1024;
export const SCRIPTS_MAX = 200;
const NOM_SCRIPT_MAX = 64;
export const PROFONDEUR_MAX = 4;
export const EXTENSIONS = ["ps1", "bat", "cmd", "py", "vbs", "sh"];
const INTERDITS = "\\/:*?\"<>|&^%!,;=()'`$@{}[]~#+";
const RESERVES = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
  "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "COM0", "LPT0", "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³"];

const nbOctets = (t) => new TextEncoder().encode(t).length;
const nbCaracteres = (t) => Array.from(t).length;
const bornes = (t, n) => Array.from(t).slice(0, n).join("");

// ───────────────────────────── identifiants ─────────────────────────────

function fnv(octets, graine) {
  let h = graine;
  for (const o of octets) {
    h ^= BigInt(o);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h;
}

/** `id_de` de fichiers_sync.rs : 32 hexadécimaux tirés de (famille, genre, chemin en minuscules). */
export function idDe(famille, dossier, reference) {
  const octets = new TextEncoder().encode(`${famille}:${dossier ? "d" : "f"}:${reference.toLowerCase()}`);
  const hex = (g) => fnv(octets, g).toString(16).padStart(16, "0");
  return hex(0xcbf29ce484222325n) + hex(0x9e3779b97f4a7c15n);
}

export const REFERENCE_COMMANDES = "commandes";
export const idDesCommandes = () => idDe(FAMILLE_COMMANDES, false, REFERENCE_COMMANDES);

// ───────────────────────────── objets ─────────────────────────────

/** L'objet nettoyé, ou null (`element_de_objet` de Rust). Le NOM n'est pas revalidé ici (les familles `touches` s'ignorent). */
export function objetFichierValide(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  if (typeof v.id !== "string" || !ID_RE.test(v.id) || v.genre !== "fichier") return null;
  if ((v.calendrier ?? "") !== "" || !Number.isSafeInteger(v.modifie) || v.modifie < 0) return null;
  const d = v.donnees;
  if (d === null || typeof d !== "object" || Array.isArray(d) || !FAMILLES.includes(d.famille) || typeof d.ref !== "string") return null;
  const dossier = d.dossier === true;
  if (dossier ? "contenu" in d : typeof d.contenu !== "string" || "dossier" in d) return null;
  if (!dossier && nbOctets(d.contenu) > SCRIPT_OCTETS_MAX) return null;
  if (v.id !== idDe(d.famille, dossier, d.ref)) return null;
  return {
    id: v.id, genre: "fichier", calendrier: "", donnees: d, modifie: v.modifie, supprime: v.supprime === true,
    auteur: typeof v.auteur === "string" ? bornes(v.auteur, 60) : "",
  };
}

/** Fusionne `recus` dans `objets` : rend un NOUVEL objet, sans muter ; les objets d'un autre genre sont ignorés. */
export function fusionner(objets, recus) {
  const suite = { ...objets };
  for (const brut of recus) {
    const o = objetFichierValide(brut);
    if (o && (!suite[o.id] || l_emporte(o, suite[o.id]))) suite[o.id] = o;
  }
  return suite;
}

/** Un échange complet avec le serveur (jeton personnel). Lève `jeton`, `reseau`, `quota` ou `reponse`. */
export const echanger = (objets, jeton, fetchFn = fetch) =>
  echangerObjets(objets, jeton, fetchFn, { chemin: "/v1/fichiers/echanger", fusion: fusionner, octetsMax: LOT_OCTETS_MAX });

/** Efface les pierres tombales de plus de `TOMBE_JOURS` jours, mais seulement celles plus anciennes que le dernier échange RÉUSSI. */
export function purgerLesTombes(objets, maintenant, derniere) {
  if (!derniere) return objets;
  const horizon = maintenant - TOMBE_JOURS * JOUR_MS;
  const restants = Object.entries(objets).filter(([, o]) => !(o.supprime && o.modifie < horizon && o.modifie < derniere));
  return restants.length === Object.keys(objets).length ? objets : Object.fromEntries(restants);
}

/** Combien d'objets n'ont pas atteint le serveur (modifiés après le dernier échange réussi). */
export const nonEnvoyes = (objets, derniere) => Object.values(objets).filter((o) => o.modifie > derniere).length;

// ───────────────────────────── les commandes ─────────────────────────────
// La liste est UN objet, dont le contenu est le JSON canonique de `{ commandes: [{ dossier, executer, nom, texte }], dossiers }`
// (`texte_de_synchro` de commandes.rs : le MÊME texte octet pour octet, vérifié par `cas_de_commandes.json`).

/** `Liste::normaliser` de Rust : chaque dossier cité y figure une fois, sans nom vide, au plus `DOSSIERS_MAX`. */
export function normaliserCommandes(liste) {
  const nomDeDossier = (n) => bornes(String(n ?? "").trim(), NOM_COMMANDE_MAX);
  const commandes = (liste?.commandes ?? [])
    .map((c) => ({
      nom: bornes(String(c?.nom ?? "").trim(), NOM_COMMANDE_MAX),
      texte: bornes(String(c?.texte ?? ""), TEXTE_COMMANDE_MAX),
      executer: c?.executer !== false,
      dossier: nomDeDossier(c?.dossier),
    }))
    .filter((c) => c.texte.trim() !== "")
    .slice(0, COMMANDES_MAX);
  const dossiers = [];
  for (const d of [...(liste?.dossiers ?? []).map(nomDeDossier), ...commandes.map((c) => c.dossier)]) {
    if (d !== "" && !dossiers.includes(d) && dossiers.length < DOSSIERS_MAX) dossiers.push(d);
  }
  return { commandes: commandes.map((c) => (dossiers.includes(c.dossier) ? c : { ...c, dossier: "" })), dossiers };
}

/** Le texte envoyé au serveur pour cette liste. */
export const texteDesCommandes = (liste) => canonique(normaliserCommandes(liste));

/**
 * La liste des commandes du magasin : `{ liste, ancien, presente }`. `ancien` : le serveur porte la liste dans l'ancien format
 * (TOML, versions de NeuraDesk du 2026-12-11) que le navigateur ne lit pas ; il faut ouvrir la nouvelle version de NeuraDesk.
 */
export function lireCommandes(objets) {
  const o = objets[idDesCommandes()];
  const vide = { commandes: [], dossiers: [] };
  if (!o || o.supprime) return { liste: vide, ancien: false, presente: false };
  const texte = String(o.donnees.contenu).trim();
  if (!texte.startsWith("{")) return { liste: vide, ancien: texte !== "", presente: true };
  try {
    return { liste: normaliserCommandes(JSON.parse(texte)), ancien: false, presente: true };
  } catch {
    return { liste: vide, ancien: true, presente: true };
  }
}

/** Écrit la liste : `{ objets }` (même objet si rien ne change) ou `{ erreur }`. */
export function enregistrerCommandes(objets, liste, maintenant) {
  const neuve = normaliserCommandes(liste);
  if (neuve.commandes.length > COMMANDES_MAX) return { erreur: "plein" };
  const contenu = canonique(neuve);
  if (nbOctets(contenu) > SCRIPT_OCTETS_MAX) return { erreur: "trop_gros" };
  const id = idDesCommandes();
  const ancien = objets[id];
  if (ancien && !ancien.supprime && ancien.donnees.contenu === contenu) return { objets };
  const donnees = { famille: FAMILLE_COMMANDES, ref: REFERENCE_COMMANDES, contenu };
  return { objets: posee(objets, { id, genre: "fichier", calendrier: "", donnees, modifie: horodatage(ancien, maintenant), supprime: false, auteur: "" }) };
}

/** Les actions sur la liste : chacune rend une NOUVELLE liste (jamais de mutation). `i` est l'indice dans `liste.commandes`. */
export const avecCommande = (liste, i, commande) => {
  const commandes = i < 0 ? [...liste.commandes, commande] : liste.commandes.map((c, k) => (k === i ? commande : c));
  return { ...liste, commandes };
};
export const sansCommande = (liste, i) => ({ ...liste, commandes: liste.commandes.filter((_, k) => k !== i) });
export const avecDossier = (liste, nom) => ({ ...liste, dossiers: [...liste.dossiers, nom] });
/** Supprimer un dossier range ses commandes HORS dossier (comme le volet de NeuraDesk). */
export const sansDossier = (liste, nom) => ({
  commandes: liste.commandes.map((c) => (c.dossier === nom ? { ...c, dossier: "" } : c)),
  dossiers: liste.dossiers.filter((d) => d !== nom),
});

// ───────────────────────────── les scripts ─────────────────────────────

const decouper = (ref) => {
  const i = ref.lastIndexOf("/");
  return i < 0 ? ["", ref] : [ref.slice(0, i), ref.slice(i + 1)];
};
const premierSegment = (nom) => nom.split(".")[0].trimEnd().toUpperCase();

/** `nom_de_dossier_valide` de scripts.rs : un message, ou null si le nom est bon. */
function erreurDeNomDeDossier(nom) {
  if (nom.trim() === "") return "Donnez un nom au dossier.";
  if (nom !== nom.trim() || nom.startsWith(".") || nom.endsWith(".")) return "Le nom ne peut pas commencer ou finir par un espace ou un point.";
  if (nbCaracteres(nom) > NOM_SCRIPT_MAX) return `Le nom dépasse ${NOM_SCRIPT_MAX} caractères.`;
  const interdit = Array.from(nom).find((c) => c.codePointAt(0) < 32 || c.codePointAt(0) === 127 || INTERDITS.includes(c));
  if (interdit) return `Le caractère « ${interdit} » est interdit dans un nom.`;
  if (RESERVES.includes(premierSegment(nom))) return `« ${premierSegment(nom)} » est un nom réservé par Windows.`;
  return null;
}

/** `dossier_valide` : un chemin de dossier (`a/b`), ou une erreur. */
export function erreurDeDossier(chemin) {
  if (chemin === "") return "Donnez un nom au dossier.";
  if (chemin.split("/").length > PROFONDEUR_MAX) return `${PROFONDEUR_MAX} niveaux de dossiers au plus.`;
  for (const segment of chemin.split("/")) {
    const e = erreurDeNomDeDossier(segment);
    if (e) return e;
  }
  return null;
}

/** `nom_valide` : une référence de script (`nom.ext`, `dossier/nom.ext`), ou une erreur. */
export function erreurDeScript(ref) {
  const [dossier, nom] = decouper(ref);
  if (ref.includes("/")) {
    const e = erreurDeDossier(dossier);
    if (e) return e;
  }
  if (nom.trim() === "") return "Donnez un nom au script.";
  if (nom !== nom.trim() || nom.startsWith(".") || nom.endsWith(".")) return "Le nom ne peut pas commencer ou finir par un espace ou un point.";
  if (nbCaracteres(nom) > NOM_SCRIPT_MAX) return `Le nom dépasse ${NOM_SCRIPT_MAX} caractères.`;
  const interdit = Array.from(nom).find((c) => c.codePointAt(0) < 32 || c.codePointAt(0) === 127 || INTERDITS.includes(c));
  if (interdit) return `Le caractère « ${interdit} » est interdit dans un nom de script.`;
  const point = nom.lastIndexOf(".");
  const extension = point > 0 ? nom.slice(point + 1).toLowerCase() : "";
  if (!EXTENSIONS.includes(extension)) return `L'extension doit être l'une de : ${EXTENSIONS.join(", ")}.`;
  const radical = nom.slice(0, point);
  if (radical.trim() === "") return "Donnez un nom au script, pas seulement une extension.";
  if (RESERVES.includes(premierSegment(radical))) return `« ${premierSegment(radical)} » est un nom réservé par Windows.`;
  return null;
}

/** Le texte tel que NeuraDesk le range : fins de ligne LF, sans BOM (le même sur tous les PC). */
export const normaliserTexte = (texte) => String(texte).replace(/^﻿/, "").replace(/\r\n?/g, "\n");

/** Les scripts et dossiers vivants : `{ scripts: [{ ref, contenu }], dossiers: [ref] }`, triés par chemin. */
export function lireScripts(objets) {
  const vivants = Object.values(objets).filter((o) => !o.supprime && o.donnees.famille === FAMILLE_SCRIPT);
  const scripts = vivants.filter((o) => o.donnees.dossier !== true).map((o) => ({ ref: o.donnees.ref, contenu: o.donnees.contenu }));
  const dossiers = vivants.filter((o) => o.donnees.dossier === true).map((o) => o.donnees.ref);
  const ordre = (a, b) => comparerTexte(a.toLowerCase(), b.toLowerCase());
  return { scripts: scripts.sort((a, b) => ordre(a.ref, b.ref)), dossiers: dossiers.sort(ordre) };
}

function poserElement(objets, famille, ref, contenu, maintenant, supprime = false) {
  const dossier = contenu === null;
  const id = idDe(famille, dossier, ref);
  const ancien = objets[id];
  const donnees = dossier ? { famille, ref, dossier: true } : { famille, ref, contenu };
  return posee(objets, { id, genre: "fichier", calendrier: "", donnees, modifie: horodatage(ancien, maintenant), supprime, auteur: "" });
}

/** Crée ou modifie un script. Même contenu : rien ne change. Erreurs : `nom` (avec `message`), `trop_gros`, `plein`. */
export function enregistrerScript(objets, ref, contenu, maintenant) {
  const message = erreurDeScript(ref);
  if (message) return { erreur: "nom", message };
  const texte = normaliserTexte(contenu);
  if (nbOctets(texte) > SCRIPT_OCTETS_MAX) return { erreur: "trop_gros" };
  const ancien = objets[idDe(FAMILLE_SCRIPT, false, ref)];
  if (ancien && !ancien.supprime && ancien.donnees.contenu === texte) return { objets };
  if ((!ancien || ancien.supprime) && lireScripts(objets).scripts.length >= SCRIPTS_MAX) return { erreur: "plein" };
  return { objets: poserElement(objets, FAMILLE_SCRIPT, ref, texte, maintenant) };
}

/** Une pierre tombale pour le script (son contenu est vidé : il ne reste pas lisible sur le serveur). */
export function supprimerScript(objets, ref, maintenant) {
  const ancien = objets[idDe(FAMILLE_SCRIPT, false, ref)];
  if (!ancien || ancien.supprime) return { erreur: "inconnu" };
  return { objets: poserElement(objets, FAMILLE_SCRIPT, ref, "", maintenant, true) };
}

export function creerDossierDeScripts(objets, chemin, maintenant) {
  const message = erreurDeDossier(chemin);
  if (message) return { erreur: "nom", message };
  const ancien = objets[idDe(FAMILLE_SCRIPT, true, chemin)];
  if (ancien && !ancien.supprime) return { objets };
  return { objets: poserElement(objets, FAMILLE_SCRIPT, chemin, null, maintenant) };
}

/** Un dossier se supprime VIDE seulement : y effacer des scripts d'un geste serait trop facile à regretter. */
export function supprimerDossierDeScripts(objets, chemin, maintenant) {
  const ancien = objets[idDe(FAMILLE_SCRIPT, true, chemin)];
  if (!ancien || ancien.supprime) return { erreur: "inconnu" };
  const {scripts, dossiers} = lireScripts(objets);
  if (scripts.some((s) => s.ref.startsWith(chemin + "/")) || dossiers.some((d) => d.startsWith(chemin + "/"))) return { erreur: "pas_vide" };
  return { objets: poserElement(objets, FAMILLE_SCRIPT, chemin, null, maintenant, true) };
}
