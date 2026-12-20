// L'agenda partagé de NeuraDesk, côté appli web : le MODÈLE et le PROTOCOLE, sans DOM.
// Il reproduit à l'identique `src/win32/agenda_partage.rs` (fusion « la dernière modification
// gagne »), `agenda_echange.rs` (POST /v1/echanger) et `serveur_agenda.py`.
// ⛔ Toute différence d'ordre ou d'empreinte ferait diverger deux copies pour toujours.

export const OBJETS_MAX = 5000;
export const TEXTE_MAX = 4000;
const ID_RE = /^[0-9a-f]{32}$/;
const DATE_RE = /^(\d{4})-(\d{2})-(\d{2})$/;
const HEURE_RE = /^([01]\d|2[0-3]):([0-5]\d)$/;
const COULEUR_RE = /^#[0-9a-f]{6}$/;
const GENRES = ["calendrier", "evenement", "commentaire", "memo"];
const FREQUENCES = ["jour", "semaine", "mois", "an"];
const OCCURRENCES_MAX = 2000;
const RAPPEL_MAX_MIN = 7 * 24 * 60;
/** Les années que `Date::nouvelle` (Rust) accepte. */
const AN_MIN = 1900;
const AN_MAX = 2200;
const DELAI_MS = 15_000;

// ───────────────────────────── empreintes ─────────────────────────────

/** JSON canonique : clés triées, sans espace (comme `serde_json::Value::to_string`). */
export function canonique(v) {
  if (Array.isArray(v)) return "[" + v.map(canonique).join(",") + "]";
  if (v !== null && typeof v === "object") {
    return "{" + Object.keys(v).sort(comparerTexte).map((k) => JSON.stringify(k) + ":" + canonique(v[k])).join(",") + "}";
  }
  return JSON.stringify(v);
}

/** Ordre par POINT de code (celui des octets UTF-8 de Rust et de Python), pas par unité UTF-16. */
export function comparerTexte(a, b) {
  const ca = Array.from(a);
  const cb = Array.from(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const d = ca[i].codePointAt(0) - cb[i].codePointAt(0);
    if (d !== 0) return d < 0 ? -1 : 1;
  }
  return ca.length === cb.length ? 0 : ca.length < cb.length ? -1 : 1;
}

export function fnv1a(octets) {
  let h = 0xcbf29ce484222325n;
  for (const o of octets) {
    h ^= BigInt(o);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h;
}

export function empreinte(o) {
  const octets = new TextEncoder().encode(canonique(o.donnees));
  return [o.modifie, o.auteur, o.supprime, fnv1a(octets).toString(16).padStart(16, "0")];
}

/** Vrai si `a` l'emporte sur `b` : l'ordre total (modifie, auteur, supprime, contenu). */
export function l_emporte(a, b) {
  if (a.modifie !== b.modifie) return a.modifie > b.modifie;
  const parAuteur = comparerTexte(a.auteur, b.auteur);
  if (parAuteur !== 0) return parAuteur > 0;
  if (a.supprime !== b.supprime) return a.supprime;
  return comparerTexte(canonique(a.donnees), canonique(b.donnees)) > 0;
}

// ───────────────────────────── objets ─────────────────────────────

/** L'objet nettoyé, ou null (`Objet::depuis_json`). */
export function objetValide(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  const calendrier = v.calendrier ?? "";
  if (typeof v.id !== "string" || !ID_RE.test(v.id)) return null;
  if (typeof calendrier !== "string" || !(calendrier === "" || ID_RE.test(calendrier))) return null;
  if (!GENRES.includes(v.genre) || !Number.isSafeInteger(v.modifie) || v.modifie < 0) return null;
  if (v.donnees === undefined || new TextEncoder().encode(canonique(v.donnees)).length > 4 * TEXTE_MAX) return null;
  return {
    id: v.id,
    genre: v.genre,
    calendrier,
    donnees: v.donnees,
    modifie: v.modifie,
    supprime: v.supprime === true,
    auteur: typeof v.auteur === "string" ? Array.from(v.auteur).slice(0, 60).join("") : "",
  };
}

export function nouvelId() {
  const o = new Uint8Array(16);
  crypto.getRandomValues(o);
  return Array.from(o, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Fusionne `recus` dans `objets` (un objet `id → objet`) : rend un NOUVEL objet, sans muter. */
export function fusionner(objets, recus) {
  const suite = { ...objets };
  for (const brut of recus) {
    const o = objetValide(brut);
    if (o && (!suite[o.id] || l_emporte(o, suite[o.id]))) suite[o.id] = o;
  }
  return suite;
}

export const vivants = (objets, genre) => Object.values(objets).filter((o) => o.genre === genre && !o.supprime);

// ───────────────────────────── protocole ─────────────────────────────

export function requete(objets) {
  const resume = {};
  for (const o of Object.values(objets).slice(0, OBJETS_MAX)) resume[o.id] = empreinte(o);
  return { objets: [], resume };
}

/**
 * Ce que le serveur a demandé. `octetsMax` borne la requête (le serveur refuse un corps trop gros) : ce qui ne tient pas
 * est demandé de nouveau à l'échange suivant, puisque le serveur le réclame tant qu'il ne l'a pas.
 */
export function requeteDesVoulus(objets, ids, octetsMax = Infinity) {
  const gardes = [];
  let total = 0;
  for (const id of ids) {
    const o = objets[id];
    if (!o) continue;
    if (gardes.length >= OBJETS_MAX) break;
    const taille = new TextEncoder().encode(JSON.stringify(o)).length;
    if (gardes.length > 0 && total + taille > octetsMax) continue;
    total += taille;
    gardes.push(o);
  }
  return { objets: gardes };
}

/** `NDAG1.<base64url>` → `{ jeton }`, ou null. (Les `cibles` ne servent pas : l'appli parle à son serveur.) */
export function lireInvitation(code) {
  const m = /^NDAG1\.([A-Za-z0-9_-]+)={0,2}$/.exec(String(code).trim());
  if (!m) return null;
  try {
    const b64 = m[1].replace(/-/g, "+").replace(/_/g, "/");
    const brut = atob(b64 + "=".repeat((4 - (b64.length % 4)) % 4));
    const json = JSON.parse(new TextDecoder().decode(Uint8Array.from(brut, (c) => c.charCodeAt(0))));
    return typeof json.jeton === "string" && json.jeton.length >= 16 ? { jeton: json.jeton } : null;
  } catch {
    return null;
  }
}

/**
 * Un échange complet avec le serveur ; rend les objets fusionnés. Lève `Error("jeton"|"reseau"|"quota"|"reponse")`.
 * Si le SECOND envoi échoue, l'erreur porte `fusion` : ce que le premier échange a déjà rapporté.
 * `options` : `chemin` (l'agenda `/v1/echanger`, les notes `/v1/notes/echanger`), `fusion` (le validateur de ce genre
 * d'objets) `octetsMax` (taille d'une requête d'envoi) et `extra` (champs ajoutés à la première requête, ex. `familles`).
 */
export async function echanger(objets, jeton, fetchFn = fetch, options = {}) {
  const { chemin = "/v1/echanger", fusion: fusionnerLes = fusionner, octetsMax = Infinity, extra = {} } = options;
  const poster = async (corps) => {
    let r;
    try {
      r = await fetchFn(chemin, {
        method: "POST",
        headers: { Authorization: "Bearer " + jeton, "Content-Type": "application/json" },
        body: JSON.stringify(corps),
        signal: AbortSignal.timeout(DELAI_MS),
      });
    } catch {
      throw new Error("reseau");
    }
    if (r.status === 401) throw new Error("jeton");
    if (r.status === 400 && (await r.json().catch(() => null))?.erreur === "quota") throw new Error("quota");
    if (!r.ok) throw new Error("reponse");
    const json = await r.json().catch(() => null);
    if (!json || !Array.isArray(json.objets) || !Array.isArray(json.voulus)) throw new Error("reponse");
    return json;
  };
  const premiere = await poster({ ...requete(objets), ...extra });
  const fusion = fusionnerLes(objets, premiere.objets);
  const voulus = premiere.voulus.filter((id) => typeof id === "string");
  if (voulus.length > 0) {
    try {
      await poster(requeteDesVoulus(fusion, voulus, octetsMax));
    } catch (e) {
      // Ce que le premier échange a RAPPORTÉ ne doit pas être perdu (serveur plein : on pourrait encore LIRE).
      e.fusion = fusion;
      throw e;
    }
  }
  return fusion;
}

// ───────────────────────────── dates ─────────────────────────────

const MS_JOUR = 86_400_000;
export const jours_dans_le_mois = (an, mois) => new Date(Date.UTC(an, mois, 0)).getUTCDate();

/** « AAAA-MM-JJ » → nombre de jours depuis 1970, ou null si la date n'existe pas. */
export function jourDe(texte) {
  const m = typeof texte === "string" ? DATE_RE.exec(texte) : null;
  if (!m) return null;
  const [an, mois, jour] = [Number(m[1]), Number(m[2]), Number(m[3])];
  if (an < AN_MIN || an > AN_MAX || mois < 1 || mois > 12 || jour < 1 || jour > jours_dans_le_mois(an, mois)) return null;
  return Date.UTC(an, mois - 1, jour) / MS_JOUR;
}

export const texteDe = (jours) => new Date(jours * MS_JOUR).toISOString().slice(0, 10);

/** Le jour de la semaine, lundi = 0. */
export const jourDeSemaine = (jours) => (((jours + 3) % 7) + 7) % 7;

export function plusMois(texte, n) {
  const [an, mois, jour] = texte.split("-").map(Number);
  const total = an * 12 + (mois - 1) + n;
  const [a, m] = [Math.floor(total / 12), ((total % 12) + 12) % 12 + 1];
  return `${String(a).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(Math.min(jour, jours_dans_le_mois(a, m))).padStart(2, "0")}`;
}

function lireHeure(texte) {
  const m = typeof texte === "string" ? HEURE_RE.exec(texte) : null;
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}

const borne = (t) => (typeof t === "string" ? Array.from(t).slice(0, TEXTE_MAX).join("") : "");

/** Un événement lu depuis `donnees` (`Evenement::depuis_donnees`), ou null. */
export function lireEvenement(d) {
  if (!d || typeof d.titre !== "string" || d.titre.trim() === "") return null;
  const debut = jourDe(d.debut);
  if (debut === null) return null;
  const fin = jourDe(d.fin) ?? debut;
  const heure = lireHeure(d.heure);
  const heureFin = lireHeure(d.heure_fin);
  if (fin < debut || (fin === debut && heure !== null && heureFin !== null && heureFin < heure)) return null;
  let repete = null;
  if (d.repete && FREQUENCES.includes(d.repete.freq)) {
    const pas = Number.isInteger(d.repete.pas) ? Math.min(Math.max(d.repete.pas, 1), 366) : 1;
    repete = { freq: d.repete.freq, pas, jusqu: jourDe(d.repete.jusqu) };
  }
  const rappel = Number.isInteger(d.rappel) && d.rappel >= 0 ? Math.min(d.rappel, RAPPEL_MAX_MIN) : null;
  return {
    titre: borne(d.titre),
    debut, fin, heure, heureFin, repete, rappel,
    debutTexte: d.debut,
    lieu: borne(d.lieu),
    note: borne(d.note),
  };
}

/** Les débuts d'occurrence (en jours) dans [du, au]. */
export function occurrences(e, du, au) {
  if (!e.repete) return e.debut >= du && e.debut <= au ? [e.debut] : [];
  const limite = e.repete.jusqu === null ? au : Math.min(e.repete.jusqu, au);
  const sortie = [];
  if (e.repete.freq === "jour" || e.repete.freq === "semaine") {
    const ecart = e.repete.pas * (e.repete.freq === "jour" ? 1 : 7);
    let k = du > e.debut ? Math.ceil((du - e.debut) / ecart) : 0;
    while (sortie.length < OCCURRENCES_MAX && e.debut + k * ecart <= limite) sortie.push(e.debut + k++ * ecart);
  } else {
    const parPas = e.repete.freq === "mois" ? e.repete.pas : 12 * e.repete.pas;
    for (let k = 0; k < OCCURRENCES_MAX; k++) {
      const jour = jourDe(plusMois(e.debutTexte, k * parPas));
      if (jour > limite) break;
      if (jour >= du) sortie.push(jour);
    }
  }
  return sortie.filter((j) => j >= e.debut);
}

export const couvre = (e, jour) => occurrences(e, jour - (e.fin - e.debut), jour).length > 0;

/** Les événements vivants qui couvrent `jour` : `[{ objet, e }]`, journée entière d'abord. */
export function evenementsDuJour(objets, jour) {
  const calendriers = new Set(vivants(objets, "calendrier").map((c) => c.id));
  return vivants(objets, "evenement")
    .filter((o) => calendriers.has(o.calendrier))
    .map((objet) => ({ objet, e: lireEvenement(objet.donnees) }))
    .filter(({ e }) => e !== null && couvre(e, jour))
    .sort((a, b) => (a.e.heure ?? -1) - (b.e.heure ?? -1) || comparerTexte(a.e.titre, b.e.titre) || comparerTexte(a.objet.id, b.objet.id));
}

// ───────────────────────────── modifications ─────────────────────────────

/** Jamais en deçà de la version remplacée, même si l'horloge a reculé. */
export const horodatage = (ancien, maintenant) => (ancien ? Math.max(maintenant, ancien.modifie + 1) : maintenant);

export const posee = (objets, o) => ({ ...objets, [o.id]: o });

/** Crée ou modifie un événement ; `f` est le formulaire. Rend `{ objets }` ou `{ erreur }`. */
export function enregistrerEvenement(objets, f, auteur, maintenant) {
  const cal = objets[f.calendrier];
  if (!cal || cal.genre !== "calendrier" || cal.supprime) return { erreur: "invalide" };
  const ancien = f.id ? objets[f.id] : null;
  if (f.id && (!ancien || ancien.genre !== "evenement" || ancien.supprime)) return { erreur: "inconnu" };
  const donnees = {
    ...(ancien?.donnees ?? {}),
    titre: String(f.titre ?? "").trim(),
    debut: f.debut,
    heure: f.heure || null,
    fin: f.fin || f.debut,
    heure_fin: f.heure_fin || null,
    lieu: String(f.lieu ?? "").trim(),
    note: String(f.note ?? "").trim(),
    repete: f.repete ?? null,
    rappel: f.rappel ?? null,
  };
  if (lireEvenement(donnees) === null) return { erreur: "invalide" };
  const o = { id: f.id || nouvelId(), genre: "evenement", calendrier: f.calendrier, donnees, modifie: horodatage(ancien, maintenant), supprime: false, auteur };
  return { objets: posee(objets, o) };
}

/** Supprime un objet vivant (jamais effacé : `supprime: true`). */
export function supprimer(objets, id, auteur, maintenant) {
  const ancien = objets[id];
  if (!ancien || ancien.supprime) return { erreur: "inconnu" };
  return { objets: posee(objets, { ...ancien, supprime: true, modifie: horodatage(ancien, maintenant), auteur }) };
}

export function enregistrerMemo(objets, f, auteur, maintenant) {
  const cal = objets[f.calendrier];
  const texte = String(f.texte ?? "").trim();
  if (!cal || cal.genre !== "calendrier" || cal.supprime || texte === "") return { erreur: "invalide" };
  const o = { id: nouvelId(), genre: "memo", calendrier: f.calendrier, donnees: { texte: Array.from(texte).slice(0, 1000).join(""), fait: false }, modifie: maintenant, supprime: false, auteur };
  return { objets: posee(objets, o) };
}

export function basculerMemo(objets, id, auteur, maintenant) {
  const ancien = objets[id];
  if (!ancien || ancien.genre !== "memo" || ancien.supprime) return { erreur: "inconnu" };
  const donnees = { ...ancien.donnees, fait: ancien.donnees.fait !== true };
  return { objets: posee(objets, { ...ancien, donnees, modifie: horodatage(ancien, maintenant), auteur }) };
}

export function ajouterCommentaire(objets, evenement, texte, auteur, maintenant) {
  const ev = objets[evenement];
  const t = String(texte ?? "").trim();
  if (!ev || ev.genre !== "evenement" || ev.supprime || t === "") return { erreur: "invalide" };
  const o = { id: nouvelId(), genre: "commentaire", calendrier: ev.calendrier, donnees: { evenement, texte: Array.from(t).slice(0, 2000).join("") }, modifie: maintenant, supprime: false, auteur };
  return { objets: posee(objets, o) };
}

export const couleurValide = (c) => COULEUR_RE.test(c);
