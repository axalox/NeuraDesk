// Les ARTICLES DE « FLUX RSS » côté appli web : le MODÈLE et le PROTOCOLE, sans DOM. Le téléphone ne relève aucun flux (CORS) :
// NeuraDesk, sur le PC, publie les articles récents dans la famille `rssflux` du magasin « fichiers » (voir `rss_publication.rs`) :
// un objet `f-<identifiant>` par abonnement (titre, dossier, articles) et un objet `etat` (articles lus et favoris). Le téléphone
// ne MODIFIE que `etat`. Même compte que les notes (jeton PERSONNEL).
// ⛔ Rien d'ici n'est du HTML : tout texte entre par `textContent` (dom.js). Un lien ou une image qui n'est pas http(s) est écarté.
import { echanger as echangerObjets, l_emporte } from "./agenda.js";
import { idDe } from "./fichiers.js";

export const FAMILLE = "rssflux";
export const REFERENCE_ETAT = "etat";
const ID_RE = /^[0-9a-f]{32}$/;
const ID_COURT_RE = /^[0-9a-f]{16}$/;
const REF_FLUX_RE = /^f-[0-9a-f]{16}$/;
const LOT_OCTETS_MAX = 4 * 1024 * 1024;
const OCTETS_MAX = 256 * 1024;
const IDENTIFIANTS_MAX = 2000;
const JOUR_MS = 86_400_000;
export const TOMBE_JOURS = 100;

const nbOctets = (t) => new TextEncoder().encode(t).length;
const bornes = (t, n) => Array.from(String(t ?? "")).slice(0, n).join("");

export const referenceValide = (r) => typeof r === "string" && (r === REFERENCE_ETAT || REF_FLUX_RE.test(r));
export const idDeLEtat = () => idDe(FAMILLE, false, REFERENCE_ETAT);

/** L'objet nettoyé, ou null : famille `rssflux`, référence connue, identifiant déduit du chemin, texte de taille raisonnable. */
export function objetValide(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  if (typeof v.id !== "string" || !ID_RE.test(v.id) || v.genre !== "fichier") return null;
  if ((v.calendrier ?? "") !== "" || !Number.isSafeInteger(v.modifie) || v.modifie < 0) return null;
  const d = v.donnees;
  if (d === null || typeof d !== "object" || Array.isArray(d) || d.famille !== FAMILLE || !referenceValide(d.ref)) return null;
  if (typeof d.contenu !== "string" || "dossier" in d || nbOctets(d.contenu) > OCTETS_MAX) return null;
  if (v.id !== idDe(FAMILLE, false, d.ref)) return null;
  return { id: v.id, genre: "fichier", calendrier: "", donnees: d, modifie: v.modifie, supprime: v.supprime === true, auteur: bornes(v.auteur, 60) };
}

/** Fusionne `recus` dans `objets` : un NOUVEL objet ; ce qui n'est pas de la famille `rssflux` est ignoré. */
export function fusionner(objets, recus) {
  const suite = { ...objets };
  for (const brut of recus) {
    const o = objetValide(brut);
    if (o && (!suite[o.id] || l_emporte(o, suite[o.id]))) suite[o.id] = o;
  }
  return suite;
}

/** Un échange complet (le serveur ne renvoie que la famille demandée : pas les scripts). */
export const echanger = (objets, jeton, fetchFn = fetch) =>
  echangerObjets(objets, jeton, fetchFn, { chemin: "/v1/fichiers/echanger", fusion: fusionner, octetsMax: LOT_OCTETS_MAX, extra: { familles: [FAMILLE] } });

/** Efface les pierres tombales de plus de `TOMBE_JOURS` jours, seulement celles plus anciennes que le dernier échange RÉUSSI. */
export function purgerLesTombes(objets, maintenant, derniere) {
  if (!derniere) return objets;
  const horizon = maintenant - TOMBE_JOURS * JOUR_MS;
  const restants = Object.entries(objets).filter(([, o]) => !(o.supprime && o.modifie < horizon && o.modifie < derniere));
  return restants.length === Object.keys(objets).length ? objets : Object.fromEntries(restants);
}

export const nonEnvoyes = (objets, derniere) => Object.values(objets).filter((o) => o.modifie > derniere).length;

// ───────────────────────────── lecture ─────────────────────────────

const lienWeb = (l) => (typeof l === "string" && /^https?:\/\//i.test(l) && l.length <= 2000 ? l : "");

function articleValide(a, flux) {
  if (a === null || typeof a !== "object" || typeof a.id !== "string" || !ID_COURT_RE.test(a.id)) return null;
  return {
    id: a.id, flux,
    titre: bornes(a.titre, 300) || "(sans titre)",
    date: Number.isSafeInteger(a.date) && a.date > 0 ? a.date : 0,
    auteur: bornes(a.auteur, 120),
    lien: lienWeb(a.lien),
    image: lienWeb(a.image),
    texte: bornes(a.texte, 1500),
  };
}

/** Les abonnements publiés : `[{ id, titre, dossier, site, articles }]`, un objet illisible est sauté. */
export function flux(objets) {
  const sortie = [];
  for (const o of Object.values(objets)) {
    if (o.supprime || !REF_FLUX_RE.test(o.donnees?.ref ?? "")) continue;
    let v;
    try {
      v = JSON.parse(o.donnees.contenu);
    } catch {
      continue;
    }
    const id = String(o.donnees.ref).slice(2);
    if (!v || !Array.isArray(v.articles)) continue;
    const articles = v.articles.map((a) => articleValide(a, id)).filter(Boolean);
    sortie.push({ id, titre: bornes(v.titre, 300) || "(flux)", dossier: bornes(v.dossier, 80).trim(), site: lienWeb(v.site), articles });
  }
  return sortie.sort((a, b) => a.titre.localeCompare(b.titre, "fr", { sensitivity: "base" }));
}

/** `{ lus: Set, favoris: Set }` : ce que dit l'objet d'état (rien s'il manque ou est illisible). */
export function etat(objets) {
  const vide = { lus: new Set(), favoris: new Set() };
  const o = objets[idDeLEtat()];
  if (!o || o.supprime) return vide;
  try {
    const v = JSON.parse(o.donnees.contenu);
    const liste = (k) => new Set((Array.isArray(v[k]) ? v[k] : []).filter((x) => typeof x === "string" && ID_COURT_RE.test(x)).slice(0, IDENTIFIANTS_MAX));
    return { lus: liste("lus"), favoris: liste("favoris") };
  } catch {
    return vide;
  }
}

/** Les dossiers (noms triés, `""` = sans dossier en dernier) avec leurs abonnements. */
export function dossiers(liste) {
  const par = new Map();
  for (const f of liste) par.set(f.dossier, [...(par.get(f.dossier) ?? []), f]);
  const noms = [...par.keys()].sort((a, b) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b, "fr", { sensitivity: "base" })));
  return noms.map((nom) => ({ nom, flux: par.get(nom) }));
}

/**
 * Les articles à montrer, du plus récent au plus ancien. `portee` : `{}` (tout), `{ flux }` ou `{ dossier }` ; `non_lus` et
 * `favoris` filtrent d'après `etat`.
 */
export function articles(liste, st, { flux: idFlux, dossier, non_lus = false, favoris = false } = {}) {
  const choisis = liste.filter((f) => (idFlux === undefined || f.id === idFlux) && (dossier === undefined || f.dossier === dossier));
  const tous = choisis.flatMap((f) => f.articles.map((a) => ({ ...a, flux_titre: f.titre, lu: st.lus.has(a.id), favori: st.favoris.has(a.id) })));
  return tous
    .filter((a) => (!non_lus || !a.lu) && (!favoris || a.favori))
    .sort((a, b) => b.date - a.date || (a.id < b.id ? -1 : 1));
}

export const nombreDeNonLus = (liste, st, portee = {}) => articles(liste, st, { ...portee, non_lus: true }).length;

// ───────────────────────────── écriture : « lu » et favori ─────────────────────────────

const triee = (ensemble) => [...ensemble].sort();

/**
 * Pose « lu » (`quoi = "lu"`) ou « favori » sur des articles : un NOUVEL ensemble d'objets dont l'objet d'état est remplacé,
 * `modifie` toujours plus grand que le précédent. Les identifiants inconnus de l'état restent (ils parlent d'articles que ce
 * téléphone ne voit peut-être pas) ; le PC les nettoiera.
 */
export function marquer(objets, ids, quoi, valeur, maintenant) {
  if (quoi !== "lu" && quoi !== "favori") return objets;
  const st = etat(objets);
  const ensemble = quoi === "lu" ? new Set(st.lus) : new Set(st.favoris);
  for (const id of ids) {
    if (!ID_COURT_RE.test(id)) continue;
    if (valeur) ensemble.add(id);
    else ensemble.delete(id);
  }
  const lus = quoi === "lu" ? ensemble : st.lus;
  const favoris = quoi === "favori" ? ensemble : st.favoris;
  if (triee(lus).join() === triee(st.lus).join() && triee(favoris).join() === triee(st.favoris).join()) return objets;
  const id = idDeLEtat();
  const precedent = objets[id];
  const contenu = JSON.stringify({ favoris: triee(favoris), lus: triee(lus), version: 1 }); // même ordre de clés que `rss_publication.rs` : le PC n'a pas à renvoyer le même état
  if (nbOctets(contenu) > OCTETS_MAX) return objets;
  const modifie = Math.max(maintenant, precedent ? precedent.modifie + 1 : 0);
  return { ...objets, [id]: { id, genre: "fichier", calendrier: "", donnees: { famille: FAMILLE, ref: REFERENCE_ETAT, contenu }, modifie, supprime: false, auteur: "" } };
}
