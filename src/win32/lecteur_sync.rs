//! **LA SYNCHRONISATION DU LECTEUR AVEC LE SERVEUR** : où l'on en est dans chaque livre, et les surlignages / signets / notes.
//!
//! DEMANDE (2026-12-13) : « enchaîne sur la synchro serveur ». Même serveur, même COMPTE PERSONNEL que les notes
//! (`notes_sync` : le code `NDNT1.…` collé une fois) ; un ESPACE À PART (`POST /v1/livres/echanger`, table `livres`), jamais
//! mélangé aux notes, aux fichiers ni à l'agenda (`agenda_echange::Portee::Livres`, liste positive).
//!
//! **Un livre = un objet `livre`** (empreinte, nom, extension, position, fraction, dernière lecture — JAMAIS le chemin, qui ne
//! quitte pas le PC) ; **une annotation = un objet `annotation`** (surlignage, signet, note). Les identifiants sont DÉRIVÉS
//! (32 hexadécimaux : le début de l'empreinte du livre ; SHA-256 de « livre:aid » pour une annotation) — vecteurs communs
//! avec le serveur dans `serveur_agenda/cas_de_livres.json`. Le plus récent gagne, pierres tombales comprises.
//!
//! ## Qui touche à quoi
//! L'état du Lecteur (`lecteur::Etat`, `Carnet`) vit sur le FIL DE L'INTERFACE (`thread_local!` de `cef_lecteur`) : le fil réseau
//! n'y touche jamais. Il n'échange que le MAGASIN (un `static Mutex`). [`reconcilier`] — appelée par l'interface — fait la
//! navette entre les deux, en comparant trois choses par objet : `L` (l'état d'ici), `M` (le magasin = le dernier état du
//! serveur) et `B` (`base`, l'empreinte du dernier état commun) :
//! * `L == M` : rien à faire ; * `L == B` (ici n'a pas bougé) : on applique `M` ; * `M == B` : on pose `L` dans le magasin ;
//! * les deux ont bougé : le plus récent (`modifie`) gagne, et à égalité le serveur.
//!
//! ## Ce qu'on ne fait JAMAIS
//! * **Un livre absent d'ici mais présent dans `base` n'est ni supprimé là-bas ni ressuscité ici** : « oublier » un livre, ou
//!   l'éviction au-delà de `LIVRES_MAX`, reste LOCAL. Seul un livre jamais vu (absent de `base`) est apporté par le serveur.
//! * Rien n'est supprimé sur le serveur pour un livre ; une annotation supprimée est une pierre tombale (`supprime`).
//! * Un objet reçu est REVÉRIFIÉ (`livre_valide`, `annotation_valide` : mêmes règles que le serveur) avant d'entrer ici ; un
//!   objet d'ici invalide n'est jamais posé (le serveur refuserait TOUTE la requête, la synchro resterait bloquée).
//! * Au-delà de [`OBJETS_MAX_SYNC`] objets ou [`OCTETS_MAX_SYNC`] octets, on ne pose plus (le résumé d'un échange porte tous
//!   les identifiants : `OBJETS_MAX` du protocole, 5000 ; la réponse tient dans `CORPS_MAX`, 8 Mo).
//! * Les FICHIERS des livres ne passent pas par là : routes à part, par empreinte (voir « les fichiers » plus bas), et JAMAIS
//!   automatiquement — un clic sur « Envoyer » ou « Télécharger », un seul transfert à la fois, en flux (jamais entier en mémoire).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::win32::agenda_echange as echange;
use crate::win32::agenda_partage::{maintenant_ms, Genre, Magasin, Objet};
use crate::win32::lecteur::{self, Etat, EXTENSIONS};
use crate::win32::lecteur_annotations::{Annotation, Carnet, Genre as GenreAnnotation, COULEURS};
use crate::win32::{agenda_sync, meteo, notes_sync};

const FICHIER_REGLAGES: &str = "lecteur_sync.json";
const FICHIER_ETAT: &str = "lecteur_sync_etat.json";
const PERIODE_ECHANGE: Duration = Duration::from_secs(60);
const ATTENTE_MAX_S: u64 = 600;
/// Au plus ce nombre d'objets dans le magasin (le serveur en accepte 4000 ; le protocole 5000).
pub const OBJETS_MAX_SYNC: usize = 3900;
/// Au plus ce total d'octets de données (le serveur en accepte 6 Mio).
pub const OCTETS_MAX_SYNC: usize = 5 * 1024 * 1024 + 512 * 1024;
const LOT_OCTETS_MAX: usize = 4 * 1024 * 1024;
/// Les pierres tombales du client : un peu plus que celles du serveur (90 jours).
const TOMBE_JOURS_CLIENT: i64 = 100;
const JOUR_MS: i64 = 86_400_000;
const AUTEUR: &str = "lecteur";

fn verrouiller<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────────── identifiants et validation (miroir du serveur) ─────────────────────────────

/// L'identifiant d'un objet `livre` : les 32 premiers signes de l'empreinte du fichier.
pub fn id_de_livre(empreinte: &str) -> String {
    empreinte.chars().take(32).collect()
}

/// L'identifiant d'un objet `annotation` : SHA-256 de « <empreinte du livre>:<identifiant> », 32 premiers signes.
pub fn id_d_annotation(livre: &str, aid: &str) -> String {
    Sha256::digest(format!("{livre}:{aid}").as_bytes()).iter().take(16).map(|o| format!("{o:02x}")).collect()
}

fn texte_borne(o: &Map<String, Value>, cle: &str, max: usize) -> bool {
    match o.get(cle) {
        None => true,
        Some(Value::String(t)) => t.chars().count() <= max,
        Some(_) => false,
    }
}

fn entier_entre(o: &Map<String, Value>, cle: &str, haut: u64) -> bool {
    match o.get(cle) {
        None => true,
        Some(v) => v.as_u64().is_some_and(|n| n <= haut),
    }
}

fn id_d_annotation_valide(texte: &str) -> bool {
    !texte.is_empty() && texte.len() <= 40 && texte.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Les données d'une fiche de livre : MÊMES règles que `livre_valide` du serveur.
pub fn livre_valide(id: &str, donnees: &Value) -> bool {
    let Some(o) = donnees.as_object() else { return false };
    if !o.keys().all(|k| ["sha", "nom", "taille", "ext", "position", "fraction", "luMs", "dossier", "rangeMs"].contains(&k.as_str())) {
        return false;
    }
    let Some(sha) = o.get("sha").and_then(Value::as_str) else { return false };
    if !lecteur::est_une_empreinte(sha) || id != id_de_livre(sha) {
        return false;
    }
    let ext_ok = o.get("ext").is_none_or(|e| e.as_str().is_some_and(|e| EXTENSIONS.contains(&e)));
    let fraction_ok = o.get("fraction").is_none_or(|f| f.as_f64().is_some_and(|f| (0.0..=1.0).contains(&f)));
    ext_ok
        && fraction_ok
        && texte_borne(o, "nom", 300)
        && texte_borne(o, "position", 2048)
        && entier_entre(o, "taille", lecteur::TAILLE_MAX)
        && entier_entre(o, "luMs", i64::MAX as u64)
        && entier_entre(o, "rangeMs", i64::MAX as u64)
        && o.get("dossier").is_none_or(chemin_de_dossier_valide)
}

/// Le rangement d'un livre : la liste des NOMS de dossiers de la racine au dossier (liste vide : la racine). MÊMES règles que
/// `dossier_de_livre_valide` du serveur. Les identifiants de dossier sont locaux à chaque PC, seuls les noms voyagent ; chaque nom
/// doit être DÉJÀ épuré (ni espace aux bords, ni caractère de contrôle, ni « / ») : on le recrée tel quel, et un nom qu'un PC
/// réécrirait ferait rebondir la fiche entre deux PC.
pub fn chemin_de_dossier_valide(v: &Value) -> bool {
    let Some(noms) = v.as_array() else { return false };
    noms.len() <= lecteur::PROFONDEUR_MAX
        && noms.iter().all(|n| {
            n.as_str().is_some_and(|n| {
                (1..=lecteur::NOM_DOSSIER_MAX).contains(&n.chars().count()) && n == n.trim() && !n.contains('/') && !n.chars().any(char::is_control)
            })
        })
}

/// Les données d'une annotation : MÊMES règles que `annotation_valide` du serveur.
pub fn annotation_valide(id: &str, donnees: &Value) -> bool {
    let Some(o) = donnees.as_object() else { return false };
    if !o.keys().all(|k| ["livre", "aid", "genre", "cfi", "couleur", "extrait", "note", "creeMs"].contains(&k.as_str())) {
        return false;
    }
    let (Some(livre), Some(aid)) = (o.get("livre").and_then(Value::as_str), o.get("aid").and_then(Value::as_str)) else { return false };
    if !lecteur::est_une_empreinte(livre) || !id_d_annotation_valide(aid) || id != id_d_annotation(livre, aid) {
        return false;
    }
    if !o.get("genre").and_then(Value::as_str).is_some_and(|g| GenreAnnotation::depuis_texte(g).is_some()) {
        return false;
    }
    let cfi_ok = o.get("cfi").and_then(Value::as_str).is_some_and(|c| !c.is_empty() && c.chars().count() <= 2048);
    let couleur_ok = o.get("couleur").is_none_or(|c| c.as_str().is_some_and(|c| c.is_empty() || COULEURS.contains(&c)));
    cfi_ok && couleur_ok && texte_borne(o, "extrait", 600) && texte_borne(o, "note", 2000) && entier_entre(o, "creeMs", i64::MAX as u64)
}

/// Les données d'un objet qu'on dit d'un genre de ce module : `false` pour tout autre genre.
fn objet_valide(o: &Objet) -> bool {
    match o.genre {
        Genre::Livre => livre_valide(&o.id, &o.donnees),
        Genre::Annotation => annotation_valide(&o.id, &o.donnees),
        _ => false,
    }
}

// ───────────────────────────── d'ici vers le magasin, et retour ─────────────────────────────

fn fnv(octets: &[u8]) -> u64 {
    octets.iter().fold(0xcbf2_9ce4_8422_2325, |h, o| (h ^ u64::from(*o)).wrapping_mul(0x0100_0000_01b3))
}

/// L'empreinte du CONTENU d'un objet (données, date, suppression) : `serde_json` trie les clés, deux copies donnent la même.
fn empreinte(o: &Objet) -> u64 {
    fnv(format!("{}|{}|{}|{}", o.genre.code(), o.donnees, o.modifie, o.supprime).as_bytes())
}

fn en_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn objet_du_livre(l: &lecteur::Livre, etat: &Etat) -> Option<Objet> {
    let mut donnees = json!({
        "sha": l.id, "nom": l.nom, "position": l.position,
        "fraction": (l.fraction * 10_000.0).round() / 10_000.0, "luMs": l.lu_ms,
    });
    // Le rangement : seulement si ce livre a été rangé un jour (sinon le serveur ne saurait pas distinguer « à la racine » de
    // « jamais dit » et un vieux PC écraserait le rangement d'un autre). Un chemin illisible (dossier perdu) : à la racine.
    if l.range_ms > 0 {
        let chemin = l.dossier.as_deref().and_then(|d| etat.chemin_du_dossier(d)).unwrap_or_default();
        donnees["dossier"] = json!(chemin);
        donnees["rangeMs"] = json!(l.range_ms);
    }
    // L'extension vient du NOM (jamais du chemin) ; hors liste, elle est omise plutôt que de faire refuser la fiche.
    let ext = std::path::Path::new(&l.nom).extension().map(|e| e.to_string_lossy().to_lowercase());
    if let Some(ext) = ext.filter(|e| EXTENSIONS.contains(&e.as_str())) {
        donnees["ext"] = json!(ext);
    }
    let id = id_de_livre(&l.id);
    // La date de l'objet est la plus récente des deux gestes (lire, ranger) : « le plus récent gagne » vaut pour les deux.
    // ⭐ +1 ms pour une fiche qui PORTE un rangement : à date égale, le serveur départage sur le CONTENU (au hasard des clés), et la
    // fiche d'un PC qui a lu le livre sans avoir reçu le rangement effaçait celui des autres. Avec ce millième, le PC qui le possède
    // le réaffirme, et les deux convergent.
    let modifie = en_i64(l.lu_ms.max(l.range_ms) + u64::from(l.range_ms > 0));
    livre_valide(&id, &donnees).then(|| Objet { id, genre: Genre::Livre, calendrier: String::new(), donnees, modifie, supprime: false, auteur: AUTEUR.into() })
}

fn objet_de_l_annotation(livre: &str, a: &Annotation) -> Option<Objet> {
    let donnees = json!({
        "livre": livre, "aid": a.id, "genre": a.genre.texte(), "cfi": a.cfi, "couleur": a.couleur,
        "extrait": a.extrait, "note": a.note, "creeMs": a.cree_ms,
    });
    let id = id_d_annotation(livre, &a.id);
    annotation_valide(&id, &donnees).then(|| Objet { id, genre: Genre::Annotation, calendrier: String::new(), donnees, modifie: en_i64(a.modifie_ms), supprime: a.supprime, auteur: AUTEUR.into() })
}

/// Tout ce que ce PC a, sous la forme d'objets (ce qui ne passerait pas la validation est laissé de côté).
fn objets_d_ici(livres: &Etat, carnet: &Carnet) -> BTreeMap<String, Objet> {
    let des_livres = livres.livres.iter().filter_map(|l| objet_du_livre(l, livres));
    let des_annotations = carnet.toutes().filter_map(|(livre, a)| objet_de_l_annotation(livre, a));
    des_livres.chain(des_annotations).map(|o| (o.id.clone(), o)).collect()
}

/// Applique un objet reçu à l'état d'ici. `Some(true)` = les livres ont changé, `Some(false)` = le carnet ; `None` = refusé.
fn appliquer(o: &Objet, livres: &mut Etat, carnet: &mut Carnet) -> Option<bool> {
    if !objet_valide(o) {
        return None;
    }
    let d = &o.donnees;
    let texte = |cle: &str| d.get(cle).and_then(Value::as_str).unwrap_or("");
    match o.genre {
        Genre::Livre => {
            // `noter` garde le chemin déjà connu ; un livre venu d'ailleurs n'en a pas (« pas sur ce PC »).
            let fraction = d.get("fraction").and_then(Value::as_f64).unwrap_or(0.0);
            // La date de LECTURE est « luMs » (la date de l'objet est la plus récente de lire et ranger) ; une fiche d'avant n'en a pas.
            let lu_ms = d.get("luMs").and_then(Value::as_u64).unwrap_or_else(|| u64::try_from(o.modifie).unwrap_or(0));
            if !livres.noter(texte("sha"), texte("nom"), None, texte("position"), fraction, lu_ms) {
                return None;
            }
            appliquer_le_rangement(livres, texte("sha"), d);
            livres.livres.sort_by(|a, b| b.lu_ms.cmp(&a.lu_ms));
            Some(true)
        }
        _ => {
            let genre = GenreAnnotation::depuis_texte(texte("genre"))?;
            let nombre = |cle: &str| d.get(cle).and_then(Value::as_u64).unwrap_or(0);
            let couleur = if genre == GenreAnnotation::Surlignage { texte("couleur").to_string() } else { String::new() };
            let couleur = if genre == GenreAnnotation::Surlignage && couleur.is_empty() { COULEURS[0].to_string() } else { couleur };
            let a = Annotation {
                id: texte("aid").to_string(),
                genre,
                cfi: texte("cfi").to_string(),
                couleur,
                extrait: texte("extrait").to_string(),
                note: texte("note").to_string(),
                cree_ms: nombre("creeMs"),
                modifie_ms: u64::try_from(o.modifie).unwrap_or(0),
                supprime: o.supprime,
            };
            carnet.poser_distante(texte("livre"), a).then_some(false)
        }
    }
}

/// Range le livre `sha` comme le dit la fiche reçue. Une fiche SANS « dossier » (d'avant, ou jamais rangé) ne touche à rien. Les
/// dossiers manquants sont créés ; si on ne le peut pas (trop profond, trop de dossiers), le livre reste où il est — la date de
/// rangement de la fiche est tout de même gardée, pour que les deux PC ne se renvoient pas la fiche indéfiniment.
fn appliquer_le_rangement(livres: &mut Etat, sha: &str, d: &Value) {
    let Some(noms) = d.get("dossier").and_then(Value::as_array) else { return };
    let noms: Vec<String> = noms.iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
    let range_ms = d.get("rangeMs").and_then(Value::as_u64).unwrap_or(0);
    let cible = livres.dossier_du_chemin(&noms);
    if let Some(l) = livres.livres.iter_mut().find(|l| l.id == sha) {
        match cible {
            Ok(dossier) => l.dossier = dossier,
            Err(e) => crate::diag!("[lecteur-sync] rangement non appliqué : {e}"),
        }
        l.range_ms = range_ms;
    }
}

// ───────────────────────────── la réconciliation ─────────────────────────────

/// Le magasin (dernier état du serveur) et `base` (par objet, l'empreinte du dernier état COMMUN avec ce PC).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EtatSync {
    pub magasin: Magasin,
    pub base: BTreeMap<String, u64>,
}

/// Ce qu'une réconciliation a fait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bilan {
    /// La liste des livres a changé (à réécrire sur disque).
    pub livres: bool,
    /// Le carnet d'annotations a changé.
    pub carnet: bool,
    /// Des objets attendent d'être envoyés.
    pub a_envoyer: bool,
    /// Des objets d'ici n'ont pas pu être posés (plafond atteint).
    pub refuses: usize,
}

fn octets_du_magasin(m: &Magasin) -> usize {
    m.objets.values().map(|o| o.donnees.to_string().len()).sum()
}

/// Retire du magasin les pierres tombales trop vieilles (le serveur les purge aussi) et l'état commun qui les concernait.
fn purger_les_tombes(etat: &mut EtatSync, maintenant: i64) {
    let limite = maintenant - TOMBE_JOURS_CLIENT * JOUR_MS;
    let vieux: Vec<String> = etat.magasin.objets.values().filter(|o| o.supprime && o.modifie < limite).map(|o| o.id.clone()).collect();
    for id in vieux {
        etat.magasin.objets.remove(&id);
        etat.magasin.a_pousser.remove(&id);
        etat.base.remove(&id);
    }
}

enum Decision {
    Rien,
    Distant,
    Local,
}

fn decider(l: Option<&Objet>, m: Option<&Objet>, base: Option<u64>) -> Decision {
    match (l, m) {
        (None, None) => Decision::Rien,
        // Absent d'ici mais déjà connu : « oublié » ici, ni supprimé là-bas ni ressuscité ici.
        (None, Some(_)) if base.is_some() => Decision::Rien,
        (None, Some(_)) => Decision::Distant,
        // Une pierre tombale que le serveur a déjà purgée n'a rien à lui apprendre.
        (Some(l), None) if l.supprime => Decision::Rien,
        (Some(_), None) => Decision::Local,
        (Some(l), Some(m)) => {
            let (el, em) = (Some(empreinte(l)), Some(empreinte(m)));
            if base == el {
                Decision::Distant
            } else if base == em {
                Decision::Local
            } else if m.modifie >= l.modifie {
                Decision::Distant
            } else {
                Decision::Local
            }
        }
    }
}

/// Fait la navette entre l'état d'ici (`livres`, `carnet`) et le magasin. À appeler sur le fil de l'interface.
pub fn reconcilier(etat: &mut EtatSync, livres: &mut Etat, carnet: &mut Carnet, maintenant: i64) -> Bilan {
    let mut bilan = Bilan::default();
    purger_les_tombes(etat, maintenant);
    let mut d_ici = objets_d_ici(livres, carnet);
    let ids: BTreeSet<String> = d_ici.keys().chain(etat.magasin.objets.keys()).chain(etat.base.keys()).cloned().collect();
    let mut octets = octets_du_magasin(&etat.magasin);
    for id in ids {
        let l = d_ici.remove(&id);
        // Un objet d'un autre genre dans ce magasin n'est pas le nôtre : on n'y touche pas.
        let m = etat.magasin.objets.get(&id).filter(|o| matches!(o.genre, Genre::Livre | Genre::Annotation)).cloned();
        let (el, em) = (l.as_ref().map(empreinte), m.as_ref().map(empreinte));
        let base = etat.base.get(&id).copied();
        if el == em {
            match el {
                Some(h) => etat.base.insert(id, h),
                None => etat.base.remove(&id),
            };
            continue;
        }
        match decider(l.as_ref(), m.as_ref(), base) {
            Decision::Rien => {}
            Decision::Distant => {
                let Some(m) = m else { continue };
                if l.is_none() && m.supprime {
                    etat.base.insert(id, empreinte(&m));
                    continue;
                }
                match appliquer(&m, livres, carnet) {
                    Some(des_livres) => {
                        etat.base.insert(id, empreinte(&m));
                        if des_livres {
                            bilan.livres = true;
                        } else {
                            bilan.carnet = true;
                        }
                    }
                    None => crate::diag!("[lecteur-sync] objet reçu refusé : {id}"),
                }
            }
            Decision::Local => {
                let Some(l) = l else { continue };
                let taille = l.donnees.to_string().len();
                let nouveau = !etat.magasin.objets.contains_key(&id);
                if (nouveau && etat.magasin.objets.len() >= OBJETS_MAX_SYNC) || octets + taille > OCTETS_MAX_SYNC {
                    bilan.refuses += 1;
                    continue;
                }
                octets += taille;
                etat.base.insert(id, empreinte(&l));
                etat.magasin.poser(l);
                bilan.a_envoyer = true;
            }
        }
    }
    bilan.a_envoyer |= !etat.magasin.a_pousser.is_empty();
    bilan
}

// ───────────────────────────── l'état en mémoire et sur le disque ─────────────────────────────

#[derive(Debug, Default)]
struct Statut {
    derniere_reussite: Option<i64>,
    erreur: Option<String>,
    en_cours: bool,
    /// Des objets d'ici n'ont pas pu être posés (plafond atteint).
    limite: bool,
}

static ACTIF: AtomicBool = AtomicBool::new(false);
static ETAT: Mutex<EtatSync> = Mutex::new(EtatSync { magasin: Magasin::new(), base: BTreeMap::new() });
static STATUT: Mutex<Statut> = Mutex::new(Statut { derniere_reussite: None, erreur: None, en_cours: false, limite: false });
static COMPTE: Mutex<String> = Mutex::new(String::new());
static DEMARRE: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);
static MAINTENANT: AtomicBool = AtomicBool::new(false);
/// L'état d'ici ou le magasin a changé : l'interface doit réconcilier (voir [`passe_de_l_interface`]).
static A_RECONCILIER: AtomicBool = AtomicBool::new(false);

fn lire_json(fichier: &str) -> Value {
    crate::config::config_path(fichier)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null)
}

fn etat_en_json(etat: &EtatSync, compte: &str) -> Value {
    let base: Map<String, Value> = etat.base.iter().map(|(id, h)| (id.clone(), json!(format!("{h:016x}")))).collect();
    json!({ "compte": compte, "magasin": etat.magasin.en_json(), "base": base })
}

fn etat_depuis_json(v: &Value) -> (EtatSync, String) {
    let magasin = if v["magasin"].is_null() { Magasin::new() } else { Magasin::depuis_json(&v["magasin"]) };
    let base = v["base"]
        .as_object()
        .map(|m| m.iter().filter_map(|(id, h)| Some((id.clone(), u64::from_str_radix(h.as_str()?, 16).ok()?))).collect())
        .unwrap_or_default();
    (EtatSync { magasin, base }, v["compte"].as_str().unwrap_or("").to_string())
}

fn ecrire_l_etat(etat: &EtatSync, compte: &str) {
    if cfg!(test) {
        return;
    }
    if !crate::config::write_config_atomique(FICHIER_ETAT, etat_en_json(etat, compte).to_string()) {
        crate::diag!("[lecteur-sync] ⛔ état de synchro non écrit");
    }
}

/// Un compte différent (autre code d'invitation) repart d'un état vide : ce qui est ici restera et sera envoyé.
fn empreinte_du_compte(cible: &str, jeton: &str) -> String {
    Sha256::digest(format!("{cible}\n{jeton}").as_bytes()).iter().take(8).map(|o| format!("{o:02x}")).collect()
}

// ───────────────────────────── ce que l'application appelle ─────────────────────────────

pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    ACTIF.store(lire_json(FICHIER_REGLAGES)["actif"].as_bool().unwrap_or(false), Ordering::SeqCst);
    let (etat, compte) = etat_depuis_json(&lire_json(FICHIER_ETAT));
    *verrouiller(&ETAT) = etat;
    *verrouiller(&COMPTE) = compte;
    A_RECONCILIER.store(true, Ordering::SeqCst);
    std::thread::Builder::new().name("lecteur-sync".into()).spawn(boucle).ok();
}

pub fn est_actif() -> bool {
    ACTIF.load(Ordering::SeqCst)
}

/// Allume ou éteint la synchro. Éteindre ne supprime rien, ni ici ni sur le serveur.
pub fn basculer() {
    let actif = !ACTIF.fetch_xor(true, Ordering::SeqCst);
    if !cfg!(test) {
        crate::config::write_config_atomique(FICHIER_REGLAGES, json!({ "actif": actif }).to_string());
    }
    verrouiller(&STATUT).erreur = None;
    A_RECONCILIER.store(true, Ordering::SeqCst);
    DEMANDE.store(true, Ordering::SeqCst);
}

pub fn synchroniser_maintenant() {
    MAINTENANT.store(true, Ordering::SeqCst);
    DEMANDE.store(true, Ordering::SeqCst);
}

/// L'interface vient de changer un livre ou une annotation : la prochaine passe les portera au magasin.
pub fn signaler_un_changement_local() {
    if est_actif() {
        A_RECONCILIER.store(true, Ordering::SeqCst);
    }
}

/// À appeler à chaque tour sur le fil de l'interface : réconcilie si un changement l'a demandé (sinon, presque gratuit).
pub fn passe_de_l_interface(livres: &mut Etat, carnet: &mut Carnet) -> Bilan {
    if !est_actif() || !A_RECONCILIER.swap(false, Ordering::SeqCst) {
        return Bilan::default();
    }
    let (bilan, copie) = {
        let mut etat = verrouiller(&ETAT);
        let avant = etat.clone();
        let bilan = reconcilier(&mut etat, livres, carnet, maintenant_ms());
        (bilan, (*etat != avant).then(|| etat.clone()))
    };
    if let Some(copie) = copie {
        ecrire_l_etat(&copie, &verrouiller(&COMPTE).clone());
    }
    verrouiller(&STATUT).limite = bilan.refuses > 0;
    if bilan.a_envoyer {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    bilan
}

/// Ce que la page montre.
pub fn etat_json() -> Value {
    let s = verrouiller(&STATUT);
    json!({
        "actif": est_actif(),
        "compte": notes_sync::est_configure(),
        "en_cours": s.en_cours,
        "derniere_reussite": s.derniere_reussite,
        "erreur": s.erreur,
        "limite": s.limite,
        "transfert": transfert_json(),
    })
}

// ───────────────────────────── le fil réseau ─────────────────────────────

fn boucle() {
    let mut prochaine = Instant::now();
    let mut echecs: u32 = 0;
    let mut jusqu_a = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let demande = DEMANDE.swap(false, Ordering::SeqCst);
        let tout_de_suite = MAINTENANT.swap(false, Ordering::SeqCst);
        if !demande && Instant::now() < prochaine {
            continue;
        }
        let Some((cible, jeton)) = notes_sync::identifiants().filter(|_| est_actif()) else { continue };
        if !tout_de_suite && Instant::now() < jusqu_a {
            continue;
        }
        prochaine = Instant::now() + PERIODE_ECHANGE;
        verrouiller(&STATUT).en_cours = true;
        let issue = std::panic::catch_unwind(|| cycle(&cible, &jeton)).unwrap_or_else(|_| Err("erreur interne".into()));
        let mut statut = verrouiller(&STATUT);
        statut.en_cours = false;
        match issue {
            Ok(()) => {
                echecs = 0;
                statut.derniere_reussite = Some(maintenant_ms());
                statut.erreur = None;
            }
            Err(motif) => {
                crate::diag!("[lecteur-sync] échange avec {cible} : {motif}");
                echecs += 1;
                jusqu_a = Instant::now() + Duration::from_secs((30u64 << echecs.min(5)).min(ATTENTE_MAX_S));
                statut.erreur = Some(motif);
            }
        }
    }
}

fn cycle(cible: &str, jeton: &str) -> Result<(), String> {
    let compte = empreinte_du_compte(cible, jeton);
    {
        let mut c = verrouiller(&COMPTE);
        if *c != compte {
            *verrouiller(&ETAT) = EtatSync::default();
            *c = compte.clone();
            A_RECONCILIER.store(true, Ordering::SeqCst);
        }
    }
    let client = meteo::Client::ouvrir("lecteur")?;
    echanger_les_objets(&client, cible, jeton, &compte).map_err(|m| if m.contains("404") { "le serveur n'est pas encore à jour (pas d'espace « livres »)".to_string() } else { m })
}

/// Les objets à envoyer maintenant : dans l'ordre, tant que le total tient (au moins un). Le reste partira au cycle suivant.
fn lot(objets: Vec<Objet>, octets_max: usize) -> (Vec<Objet>, bool) {
    let mut total = 0usize;
    let mut gardes = Vec::new();
    let mut reste = false;
    for o in objets {
        let taille = o.en_json().to_string().len();
        if !gardes.is_empty() && total + taille > octets_max {
            reste = true;
            continue;
        }
        total += taille;
        gardes.push(o);
    }
    (gardes, reste)
}

/// ⛔ Aucun verrou tenu pendant l'envoi.
fn echanger_les_objets(client: &meteo::Client, cible: &str, jeton: &str, compte: &str) -> Result<(), String> {
    let url = format!("http://{cible}/v1/livres/echanger");
    let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: application/json".to_string()];
    let (corps, envoyes, deborde) = {
        let etat = verrouiller(&ETAT);
        let mut corps = echange::requete(&etat.magasin);
        let (envoyes, deborde) = lot(etat.magasin.objets_a_pousser().into_iter().take(echange::OBJETS_MAX).collect(), LOT_OCTETS_MAX);
        corps["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
        (corps, envoyes, deborde)
    };
    let reponse = agenda_sync::poster(client, &url, &entetes, &corps)?;
    let appliquee = {
        let mut etat = verrouiller(&ETAT);
        echange::appliquer_la_reponse_livres(&mut etat.magasin, &envoyes, &reponse).map_err(|c| format!("réponse mal formée ({c})"))?
    };
    if appliquee.changes > 0 {
        A_RECONCILIER.store(true, Ordering::SeqCst);
    }
    if deborde {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    if !appliquee.voulus.is_empty() {
        let (second, envoyes) = {
            let etat = verrouiller(&ETAT);
            let voulus: Vec<Objet> = appliquee.voulus.iter().filter_map(|id| etat.magasin.objets.get(id).cloned()).collect();
            let (envoyes, _) = lot(voulus, LOT_OCTETS_MAX);
            let mut second = echange::requete_des_voulus(&etat.magasin, &appliquee.voulus);
            second["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
            (second, envoyes)
        };
        agenda_sync::poster(client, &url, &entetes, &second)?;
        echange::confirmer_l_envoi(&mut verrouiller(&ETAT).magasin, &envoyes);
    }
    let copie = verrouiller(&ETAT).clone();
    ecrire_l_etat(&copie, compte);
    Ok(())
}

// ───────────────────────────── les fichiers (sur demande) ─────────────────────────────

/// Où va un livre téléchargé : `<config>/livres/<empreinte>.<extension>`. L'extension vient de la FICHE (donc du serveur) : elle doit
/// être de la liste, sinon refus. Le nom ne contient que l'empreinte validée et une extension connue : aucune injection de chemin.
pub fn nom_local(empreinte: &str, nom: &str) -> Option<String> {
    if !lecteur::est_une_empreinte(empreinte) {
        return None;
    }
    let ext = std::path::Path::new(nom).extension()?.to_string_lossy().to_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then(|| format!("{empreinte}.{ext}"))
}

fn entetes_du_jeton(jeton: &str) -> [String; 1] {
    [format!("Authorization: Bearer {jeton}")]
}

/// Envoie le fichier d'un livre s'il manque sur le serveur. `Ok(true)` = envoyé, `Ok(false)` = déjà là.
/// ⛔ Le fichier est ré-empreinté d'abord : s'il a changé depuis son inscription, on n'envoie pas sous un faux nom.
pub fn envoyer_le_fichier(client: &meteo::Client, cible: &str, jeton: &str, chemin: &std::path::Path, empreinte: &str) -> Result<bool, String> {
    let taille = std::fs::metadata(chemin).map_err(|e| format!("fichier illisible : {e}"))?.len();
    if let Some(refus) = lecteur::refus_d_ouverture(chemin, Some(taille)) {
        return Err(refus);
    }
    if lecteur::empreinte_du_fichier(chemin).map_err(|e| format!("fichier illisible : {e}"))? != empreinte {
        return Err("le fichier a changé depuis qu'il a été ouvert".into());
    }
    let mut entetes = entetes_du_jeton(jeton).to_vec();
    entetes.push("Content-Type: application/json".into());
    let corps = json!({ "empreintes": [empreinte] });
    let reponse = agenda_sync::poster(client, &format!("http://{cible}/v1/livres/manquants"), &entetes, &corps)?;
    let manque = reponse["manquants"].as_array().is_some_and(|l| l.iter().any(|e| e.as_str() == Some(empreinte)));
    if !manque {
        return Ok(false);
    }
    let mut fichier = std::fs::File::open(chemin).map_err(|e| format!("fichier illisible : {e}"))?;
    let mut entetes = entetes_du_jeton(jeton).to_vec();
    entetes.push("Content-Type: application/octet-stream".into());
    match client.envoyer_fichier(&format!("http://{cible}/v1/livres/fichier/{empreinte}"), &entetes, &mut fichier, taille)? {
        200 => Ok(true),
        507 => Err("le serveur n'a plus de place pour vos livres".into()),
        404 => Err("le serveur n'est pas encore à jour (pas d'espace « livres »)".into()),
        401 => Err("jeton refusé".into()),
        autre => Err(format!("le serveur a répondu {autre}")),
    }
}

/// Télécharge un livre dans `dossier` sous `nom_local`. Écrit dans un `.part`, vérifie la taille ET l'empreinte SHA-256, puis renomme :
/// un fichier qui n'est pas celui annoncé (serveur compromis, coupure) n'arrive jamais sous son vrai nom.
pub fn telecharger_le_fichier(client: &meteo::Client, cible: &str, jeton: &str, empreinte: &str, nom_final: &str, dossier: &std::path::Path) -> Result<std::path::PathBuf, String> {
    if !lecteur::est_une_empreinte(empreinte) || !nom_final.starts_with(empreinte) || nom_final.contains(['/', '\\']) {
        return Err("nom de fichier refusé".into());
    }
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier des livres : {e}"))?;
    let final_ = dossier.join(nom_final);
    let partiel = dossier.join(format!("{empreinte}.part"));
    let resultat = (|| {
        let mut f = std::fs::File::create(&partiel).map_err(|e| format!("fichier : {e}"))?;
        let (statut, _) = client.telecharger(&format!("http://{cible}/v1/livres/fichier/{empreinte}"), &entetes_du_jeton(jeton), &mut f, lecteur::TAILLE_MAX)?;
        match statut {
            200 => {}
            404 => return Err("ce livre n'est pas sur le serveur (envoyez-le d'abord depuis le PC qui l'a)".to_string()),
            401 => return Err("jeton refusé".to_string()),
            autre => return Err(format!("le serveur a répondu {autre}")),
        }
        f.sync_all().map_err(|e| format!("fichier : {e}"))?;
        drop(f);
        if lecteur::empreinte_du_fichier(&partiel).map_err(|e| format!("fichier : {e}"))? != empreinte {
            return Err("le fichier reçu n'est pas celui attendu : abandonné".to_string());
        }
        std::fs::rename(&partiel, &final_).map_err(|e| format!("fichier : {e}"))?;
        Ok(final_.clone())
    })();
    if resultat.is_err() {
        let _ = std::fs::remove_file(&partiel);
    }
    resultat
}

#[derive(Clone, Debug, PartialEq)]
pub enum Sens {
    Envoi,
    Telechargement,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Avancement {
    EnCours,
    Fini(Option<std::path::PathBuf>),
    Echec(String),
}

#[derive(Clone, Debug)]
pub struct Transfert {
    pub livre: String,
    pub sens: Sens,
    pub avancement: Avancement,
}

static TRANSFERT: Mutex<Option<Transfert>> = Mutex::new(None);

/// Lance UN transfert en tâche de fond ; refuse s'il y en a déjà un. `chemin` : le fichier à envoyer (envoi) ou ignoré (téléchargement).
pub fn lancer_un_transfert(livre: &str, nom: &str, sens: Sens, chemin: Option<std::path::PathBuf>) -> Result<(), String> {
    let Some((cible, jeton)) = notes_sync::identifiants() else { return Err("aucun serveur n'est configuré (code d'invitation des notes)".into()) };
    let nom_final = nom_local(livre, nom).ok_or("format de livre non reconnu")?;
    let dossier = crate::config::config_path("livres").ok_or("dossier de configuration introuvable")?;
    {
        let mut t = verrouiller(&TRANSFERT);
        if matches!(t.as_ref().map(|t| &t.avancement), Some(Avancement::EnCours)) {
            return Err("un transfert est déjà en cours".into());
        }
        *t = Some(Transfert { livre: livre.to_string(), sens: sens.clone(), avancement: Avancement::EnCours });
    }
    let livre = livre.to_string();
    std::thread::Builder::new()
        .name("lecteur-transfert".into())
        .spawn(move || {
            let issue = std::panic::catch_unwind(|| -> Result<Option<std::path::PathBuf>, String> {
                let client = meteo::Client::ouvrir("lecteur")?;
                match sens {
                    Sens::Envoi => envoyer_le_fichier(&client, &cible, &jeton, &chemin.ok_or("fichier absent")?, &livre).map(|_| None),
                    Sens::Telechargement => telecharger_le_fichier(&client, &cible, &jeton, &livre, &nom_final, &dossier).map(Some),
                }
            })
            .unwrap_or_else(|_| Err("erreur interne".into()));
            if let Some(t) = verrouiller(&TRANSFERT).as_mut() {
                t.avancement = match issue {
                    Ok(chemin) => Avancement::Fini(chemin),
                    Err(motif) => Avancement::Echec(motif),
                };
            }
        })
        .map_err(|e| format!("fil de transfert : {e}"))?;
    Ok(())
}

/// Un transfert terminé, une seule fois (`Fini` ou `Echec`) : l'interface en tire la conséquence (un chemin pour un téléchargement).
pub fn prendre_le_transfert_termine() -> Option<Transfert> {
    let mut t = verrouiller(&TRANSFERT);
    match t.as_ref().map(|t| &t.avancement) {
        Some(Avancement::EnCours) | None => None,
        _ => t.take(),
    }
}

/// Ce que la page montre d'un transfert en cours : `{ livre, sens }`, ou `null`.
pub fn transfert_json() -> Value {
    match verrouiller(&TRANSFERT).as_ref() {
        Some(t) if t.avancement == Avancement::EnCours => json!({ "livre": t.livre, "sens": if t.sens == Sens::Envoi { "envoi" } else { "telechargement" } }),
        _ => Value::Null,
    }
}

// ───────────────────────────── les tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::agenda_echange::{appliquer_la_reponse_livres, requete, requete_des_voulus, traiter_livres};

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    /// Un « maintenant » réaliste : une pierre tombale datée de 1970 serait purgée aussitôt.
    const T0: u64 = 1_800_000_000_000;
    const AUTRE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// Un PC : l'état du Lecteur d'ici, le carnet, et l'état de synchro.
    #[derive(Default)]
    struct Pc {
        livres: Etat,
        carnet: Carnet,
        etat: EtatSync,
        temps: i64,
    }

    impl Pc {
        fn lire(&mut self, sha: &str, nom: &str, position: &str, lu_ms: u64) {
            self.livres.noter(sha, nom, Some("C:/livres/x.epub"), position, 0.5, lu_ms);
        }

        fn surligner(&mut self, livre: &str, id: &str, cfi: &str, maintenant: u64) {
            assert!(self.carnet.ajouter(livre, id, "surlignage", "vert", cfi, "un extrait", maintenant));
        }

        fn passe(&mut self) -> Bilan {
            self.temps += 1;
            reconcilier(&mut self.etat, &mut self.livres, &mut self.carnet, 1_800_000_000_000 + self.temps)
        }

        fn cycle(&mut self, serveur: &mut Magasin) {
            self.passe();
            let corps = requete(&self.etat.magasin);
            let envoyes = self.etat.magasin.objets_a_pousser();
            let (reponse, _) = traiter_livres(serveur, &corps).unwrap();
            let a = appliquer_la_reponse_livres(&mut self.etat.magasin, &envoyes, &reponse).unwrap();
            if !a.voulus.is_empty() {
                let second = requete_des_voulus(&self.etat.magasin, &a.voulus);
                traiter_livres(serveur, &second).unwrap();
                crate::win32::agenda_echange::confirmer_l_envoi(&mut self.etat.magasin, &envoyes);
            }
            self.passe();
        }

        fn annotation(&self, livre: &str, id: &str) -> Option<Annotation> {
            self.carnet.toutes().find(|(l, a)| *l == livre && a.id == id).map(|(_, a)| a.clone())
        }
    }

    /// ESSAI RÉEL contre un serveur LOCAL JETABLE (jamais le vrai) : `NEURADESK_TEST_LIVRES=127.0.0.1:PORT|JETON cargo test -- --ignored`.
    /// Envoie un fichier de plusieurs morceaux, le télécharge, vérifie qu'il est identique, puis qu'un second envoi est « déjà là ».
    #[test]
    #[ignore = "demande un serveur local : voir le commentaire"]
    fn un_livre_voyage_en_flux_vers_un_serveur_local_et_revient_identique() {
        let Ok(env) = std::env::var("NEURADESK_TEST_LIVRES") else { panic!("NEURADESK_TEST_LIVRES absente") };
        let (cible, jeton) = env.split_once('|').unwrap();
        assert!(cible.starts_with("127.0.0.1:"), "uniquement un serveur local");
        let dossier = std::env::temp_dir().join(format!("nd_livres_{}", std::process::id()));
        std::fs::create_dir_all(&dossier).unwrap();
        let source = dossier.join("essai.epub");
        let octets: Vec<u8> = (0..(3 * 256 * 1024 + 123)).map(|n: u32| (n.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(&source, &octets).unwrap();
        let empreinte = lecteur::empreinte_du_fichier(&source).unwrap();
        let client = meteo::Client::ouvrir("essai").unwrap();
        assert_eq!(envoyer_le_fichier(&client, cible, jeton, &source, &empreinte), Ok(true));
        assert_eq!(envoyer_le_fichier(&client, cible, jeton, &source, &empreinte), Ok(false), "déjà sur le serveur");
        let recu = telecharger_le_fichier(&client, cible, jeton, &empreinte, &format!("{empreinte}.epub"), &dossier.join("livres")).unwrap();
        assert_eq!(std::fs::read(&recu).unwrap(), octets);
        let inconnu = "f".repeat(64);
        let refus = telecharger_le_fichier(&client, cible, jeton, &inconnu, &format!("{inconnu}.epub"), &dossier.join("livres"));
        assert!(refus.is_err(), "{refus:?}");
        assert!(!dossier.join("livres").join(format!("{inconnu}.part")).exists(), "pas de reste");
        let faux = telecharger_le_fichier(&client, cible, "x".repeat(40).as_str(), &empreinte, &format!("{empreinte}.epub"), &dossier.join("autre"));
        assert!(faux.is_err());
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn le_nom_local_ne_contient_que_l_empreinte_et_une_extension_connue() {
        assert_eq!(nom_local(SHA, "Le livre.EPUB"), Some(format!("{SHA}.epub")));
        assert_eq!(nom_local(SHA, "x.exe"), None);
        assert_eq!(nom_local(SHA, "sans_extension"), None);
        assert_eq!(nom_local("../../x", "x.epub"), None);
        assert_eq!(nom_local(SHA, "..\\..\\evil.epub"), Some(format!("{SHA}.epub")), "le nom du serveur n'entre jamais dans le chemin");
    }

    #[test]
    fn un_second_transfert_est_refuse_tant_que_le_premier_court() {
        *verrouiller(&TRANSFERT) = Some(Transfert { livre: SHA.into(), sens: Sens::Envoi, avancement: Avancement::EnCours });
        assert_eq!(transfert_json()["sens"], "envoi");
        assert!(prendre_le_transfert_termine().is_none());
        *verrouiller(&TRANSFERT) = Some(Transfert { livre: SHA.into(), sens: Sens::Telechargement, avancement: Avancement::Echec("x".into()) });
        assert_eq!(transfert_json(), Value::Null);
        assert!(prendre_le_transfert_termine().is_some());
        assert!(prendre_le_transfert_termine().is_none(), "une seule fois");
    }

    #[test]
    fn les_identifiants_sont_ceux_du_serveur() {
        let cas: Value = serde_json::from_str(include_str!("../../serveur_agenda/cas_de_livres.json")).unwrap();
        for c in cas["ids_livres"].as_array().unwrap() {
            assert_eq!(id_de_livre(c["sha"].as_str().unwrap()), c["id"].as_str().unwrap());
        }
        for c in cas["ids_annotations"].as_array().unwrap() {
            assert_eq!(id_d_annotation(c["sha"].as_str().unwrap(), c["aid"].as_str().unwrap()), c["id"].as_str().unwrap());
        }
    }

    /// Les mêmes cas que `test_serveur_agenda.py` : une règle qui diverge ferait refuser la requête ENTIÈRE par le serveur.
    #[test]
    fn la_validation_est_celle_du_serveur() {
        let cas: Value = serde_json::from_str(include_str!("../../serveur_agenda/cas_de_livres.json")).unwrap();
        for c in cas["donnees_valides"].as_array().unwrap() {
            let d = &c["donnees"];
            let id = match c["genre"].as_str().unwrap() {
                "livre" => d.get("sha").and_then(Value::as_str).map(id_de_livre).unwrap_or_else(|| "0".repeat(32)),
                _ => match (d.get("livre").and_then(Value::as_str), d.get("aid").and_then(Value::as_str)) {
                    (Some(l), Some(a)) => id_d_annotation(l, a),
                    _ => "0".repeat(32),
                },
            };
            let resultat = if c["genre"] == "livre" { livre_valide(&id, d) } else { annotation_valide(&id, d) };
            assert_eq!(resultat, c["valide"].as_bool().unwrap(), "{}", c["pourquoi"]);
        }
    }

    #[test]
    fn un_livre_lu_sur_un_pc_arrive_sur_l_autre_sans_chemin() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "Le livre.epub", "epubcfi(/6/4)", 100);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        let l = b.livres.trouver(SHA).expect("le livre est arrivé");
        assert_eq!((l.nom.as_str(), l.position.as_str(), l.lu_ms), ("Le livre.epub", "epubcfi(/6/4)", 100));
        assert_eq!(l.chemin, None, "le chemin ne quitte jamais le PC");
        assert!(serveur.objets.values().all(|o| !o.donnees.to_string().contains("C:/")), "aucun chemin dans ce qui voyage");
    }

    impl Pc {
        /// Range le livre dans `Fiction/SF` (créé au besoin) à la date `quand` (fixée : le test ne dépend pas de l'horloge).
        fn ranger_dans(&mut self, sha: &str, chemin: &[&str], quand: u64) {
            let noms: Vec<String> = chemin.iter().map(|s| s.to_string()).collect();
            let dossier = self.livres.dossier_du_chemin(&noms).unwrap();
            assert!(self.livres.ranger(sha, dossier.as_deref()));
            self.livres.livres.iter_mut().find(|l| l.id == sha).unwrap().range_ms = quand;
        }

        fn chemin_de(&self, sha: &str) -> Option<Vec<String>> {
            let d = self.livres.trouver(sha)?.dossier.as_deref()?;
            self.livres.chemin_du_dossier(d)
        }
    }

    #[test]
    fn le_rangement_d_un_livre_arrive_sur_l_autre_pc_sous_forme_de_dossiers() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "Le livre.epub", "", 100);
        a.ranger_dans(SHA, &["Fiction", "SF"], 500);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.chemin_de(SHA).unwrap(), ["Fiction", "SF"], "les dossiers sont recréés chez B");
        assert_eq!(b.livres.trouver(SHA).unwrap().lu_ms, 100, "ranger ne change pas la date de lecture");
        assert_eq!(b.livres.trouver(SHA).unwrap().range_ms, 500);
        // Rien ne rebondit : un cycle de plus de chaque côté ne change plus rien.
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(a.chemin_de(SHA).unwrap(), ["Fiction", "SF"]);
        assert_eq!(b.livres.dossiers.len(), 2);
    }

    #[test]
    fn le_rangement_le_plus_recent_gagne_et_remettre_a_la_racine_voyage() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "", 100);
        a.ranger_dans(SHA, &["Fiction"], 500);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.ranger_dans(SHA, &["Lus"], 800);
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.chemin_de(SHA).unwrap(), ["Lus"], "le rangement de B est plus récent");
        // Remis à la racine chez A, plus tard : la racine est un rangement comme un autre.
        let l = a.livres.livres.iter_mut().find(|l| l.id == SHA).unwrap();
        l.dossier = None;
        l.range_ms = 900;
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.livres.trouver(SHA).unwrap().dossier, None);
    }

    #[test]
    fn un_pc_qui_n_a_jamais_range_n_ecrase_pas_le_rangement_des_autres() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "", 100);
        a.ranger_dans(SHA, &["Fiction"], 500);
        a.cycle(&mut serveur);
        // B lit le même livre plus tard (sans l'avoir jamais rangé) avant d'avoir reçu quoi que ce soit.
        b.lire(SHA, "x.epub", "epubcfi(/6/8)", 700);
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.chemin_de(SHA).unwrap(), ["Fiction"], "la lecture de B ne défait pas le rangement de A");
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.chemin_de(SHA).unwrap(), ["Fiction"], "et B finit par le recevoir");
        assert_eq!(b.livres.trouver(SHA).unwrap().position, "epubcfi(/6/8)", "sans perdre sa lecture, plus récente");
    }

    #[test]
    fn une_fiche_d_avant_les_dossiers_ne_deplace_pas_le_livre() {
        let mut livres = Etat::default();
        livres.noter(SHA, "x.epub", None, "", 0.0, 10);
        let sf = livres.dossier_du_chemin(&["SF".to_string()]).unwrap();
        livres.ranger(SHA, sf.as_deref());
        let ancienne = json!({ "sha": SHA, "nom": "x.epub", "ext": "epub", "position": "", "fraction": 0.0, "luMs": 50 });
        let o = Objet { id: id_de_livre(SHA), genre: Genre::Livre, calendrier: String::new(), donnees: ancienne, modifie: 50, supprime: false, auteur: "lecteur".into() };
        assert_eq!(appliquer(&o, &mut livres, &mut Carnet::default()), Some(true));
        assert_eq!(livres.trouver(SHA).unwrap().dossier, sf, "sans « dossier » dans la fiche, le rangement d'ici reste");
    }

    #[test]
    fn un_chemin_de_dossier_recu_est_reverifie() {
        for faux in [json!("Fiction"), json!([""]), json!([" x"]), json!(["a/b"]), json!(["a\nb"]), json!([1]), json!(vec!["x"; 9])] {
            assert!(!chemin_de_dossier_valide(&faux), "{faux}");
        }
        assert!(chemin_de_dossier_valide(&json!([])));
        assert!(chemin_de_dossier_valide(&json!(["Fiction", "SF"])));
    }

    #[test]
    fn la_position_la_plus_recente_gagne_sans_perdre_le_chemin() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "epubcfi(/6/4)", 100);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.lire(SHA, "x.epub", "epubcfi(/6/8)", 200);
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        let l = a.livres.trouver(SHA).unwrap();
        assert_eq!(l.position, "epubcfi(/6/8)");
        assert_eq!(l.chemin.as_deref(), Some("C:/livres/x.epub"), "le fichier d'ici reste là où il est");
    }

    #[test]
    fn un_surlignage_voyage_puis_sa_suppression_aussi() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "", 100);
        a.surligner(SHA, "s1", "epubcfi(/6/4!/4)", T0 + 150);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.annotation(SHA, "s1").map(|x| (x.couleur, x.extrait, x.supprime)), Some(("vert".into(), "un extrait".into(), false)));
        assert!(b.carnet.supprimer(SHA, "s1", T0 + 300));
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert!(a.annotation(SHA, "s1").unwrap().supprime, "la suppression se propage");
        assert_eq!(a.carnet.pour_le_livre(SHA).len(), 0);
    }

    #[test]
    fn une_note_ajoutee_apres_coup_gagne_sur_la_version_plus_ancienne() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.surligner(SHA, "s1", "epubcfi(/6/4!/4)", 150);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert!(b.carnet.modifier(SHA, "s1", "", "ma note", 400));
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.annotation(SHA, "s1").unwrap().note, "ma note");
    }

    #[test]
    fn deux_modifications_la_plus_recente_gagne_chez_les_deux() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.surligner(SHA, "s1", "epubcfi(/6/4!/4)", 150);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert!(a.carnet.modifier(SHA, "s1", "", "version A", 500));
        assert!(b.carnet.modifier(SHA, "s1", "", "version B", 600));
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.annotation(SHA, "s1").unwrap().note, "version B");
        assert_eq!(b.annotation(SHA, "s1").unwrap().note, "version B");
    }

    /// ⛔ « Oublier » est LOCAL : ni supprimé là-bas, ni ressuscité ici.
    #[test]
    fn oublier_un_livre_reste_local() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "epubcfi(/6/4)", 100);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.livres.oublier(SHA);
        b.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert!(b.livres.trouver(SHA).is_none(), "pas ressuscité ici");
        a.cycle(&mut serveur);
        assert!(a.livres.trouver(SHA).is_some(), "pas supprimé chez l'autre");
        assert!(serveur.objets.values().any(|o| o.genre == Genre::Livre && !o.supprime), "pas supprimé sur le serveur");
    }

    #[test]
    fn un_livre_relu_apres_l_avoir_oublie_reprend_la_synchro() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "x.epub", "epubcfi(/6/4)", 100);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.livres.oublier(SHA);
        b.cycle(&mut serveur);
        b.lire(SHA, "x.epub", "epubcfi(/6/20)", 900);
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.livres.trouver(SHA).unwrap().position, "epubcfi(/6/20)");
    }

    #[test]
    fn deux_livres_restent_deux_livres_et_l_ordre_suit_la_lecture() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.lire(SHA, "a.epub", "", 100);
        a.lire(AUTRE, "b.epub", "", 300);
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        let ordre: Vec<&str> = b.livres.livres.iter().map(|l| l.nom.as_str()).collect();
        assert_eq!(ordre, ["b.epub", "a.epub"]);
    }

    #[test]
    fn un_objet_invalide_venu_du_serveur_n_entre_pas() {
        let mut serveur = Magasin::new();
        let mauvais = Objet { id: id_de_livre(SHA), genre: Genre::Livre, calendrier: String::new(), donnees: json!({ "sha": SHA, "ext": "exe", "nom": "x" }), modifie: 10, supprime: false, auteur: "x".into() };
        serveur.poser(mauvais);
        let mut b = Pc::default();
        let avant = b.livres.clone();
        b.cycle(&mut serveur);
        assert_eq!(b.livres, avant, "rien n'est entré");
    }

    #[test]
    fn un_objet_d_un_autre_genre_dans_le_magasin_est_ignore() {
        let mut pc = Pc::default();
        let memo = Objet { id: format!("{:032x}", 7), genre: Genre::Memo, calendrier: String::new(), donnees: json!({ "texte": "x" }), modifie: 1, supprime: false, auteur: "x".into() };
        pc.etat.magasin.objets.insert(memo.id.clone(), memo.clone());
        pc.passe();
        assert_eq!(pc.etat.magasin.objets.get(&memo.id), Some(&memo), "intact");
        assert!(pc.livres.livres.is_empty());
    }

    #[test]
    fn au_dela_du_plafond_on_ne_pose_plus_et_on_le_dit() {
        let mut pc = Pc::default();
        for n in 0..OBJETS_MAX_SYNC {
            let id = format!("{n:032x}");
            pc.etat.magasin.objets.insert(id.clone(), Objet { id, genre: Genre::Livre, calendrier: String::new(), donnees: json!({}), modifie: 1, supprime: false, auteur: String::new() });
        }
        pc.surligner(SHA, "s1", "epubcfi(/6/4!/4)", 5);
        let bilan = pc.passe();
        assert_eq!(bilan.refuses, 1);
        assert!(pc.etat.magasin.a_pousser.is_empty());
    }

    #[test]
    fn une_pierre_tombale_deja_purgee_du_serveur_n_est_pas_renvoyee() {
        let mut serveur = Magasin::new();
        let mut a = Pc::default();
        a.surligner(SHA, "s1", "epubcfi(/6/4!/4)", T0 + 5);
        assert!(a.carnet.supprimer(SHA, "s1", T0 + 6));
        a.cycle(&mut serveur);
        assert!(serveur.objets.is_empty(), "rien à apprendre au serveur sur ce qui n'a jamais été vivant ailleurs");
    }

    #[test]
    fn les_vieilles_tombes_sont_purgees_du_magasin() {
        let mut etat = EtatSync::default();
        let vieux = Objet { id: format!("{:032x}", 1), genre: Genre::Annotation, calendrier: String::new(), donnees: json!({}), modifie: 1000, supprime: true, auteur: String::new() };
        etat.base.insert(vieux.id.clone(), 5);
        etat.magasin.poser(vieux);
        purger_les_tombes(&mut etat, 1000 + 101 * JOUR_MS);
        assert!(etat.magasin.objets.is_empty() && etat.base.is_empty() && etat.magasin.a_pousser.is_empty());
    }

    #[test]
    fn l_etat_de_synchro_survit_a_une_ecriture_et_une_relecture() {
        let mut serveur = Magasin::new();
        let mut a = Pc::default();
        a.lire(SHA, "x.epub", "", 100);
        a.surligner(SHA, "s1", "epubcfi(/6/4!/4)", 150);
        a.cycle(&mut serveur);
        let (relu, compte) = etat_depuis_json(&etat_en_json(&a.etat, "abc"));
        assert_eq!((relu, compte.as_str()), (a.etat, "abc"));
    }
}
