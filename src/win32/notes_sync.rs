//! **LA SYNCHRONISATION DES NOTES** — le réseau et le disque : un fil qui échange avec le serveur de
//! l'agenda (`POST /v1/notes/echanger`, jeton PERSONNEL), et `tick`, appelé par le fil de l'interface,
//! qui met les notes d'accord avec le magasin (voir `notes_echange` pour la logique, pure et testée).
//!
//! DEMANDE (2026-12-02) : « stocker les notes sur le serveur de l'agenda, chaque utilisateur n'ayant
//! accès qu'à ses notes ». Le cloisonnement est fait PAR LE SERVEUR (un jeton par personne, jamais le
//! jeton du groupe) ; ici on ne fait que présenter son propre jeton.
//!
//! ⭐ **UN CODE À PART, `NDNT1.…`** (et non le code `NDAG1.` de l'agenda) : le code du groupe se
//! partage dans la famille, le jeton d'une personne ne se partage JAMAIS. Il est affiché une fois par
//! `serveur_agenda.py utilisateur ajouter`, et chiffré (DPAPI) sur le disque.
//!
//! ⛔ **RÈGLES DE FIL** (les mêmes que `agenda_sync`) :
//! - jamais de verrou tenu pendant un appel réseau ;
//! - le fil réseau ne touche QU'au magasin (`ETAT`) : seul `tick`, sur le fil de l'interface, voit la
//!   liste des notes, donc seul lui les modifie et les sauve ;
//! - le fil ne démarre QU'APRÈS le chargement des notes (`demarrer`), sinon l'état du disque écraserait ce
//!   qui est venu du réseau.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{json, Value};

use crate::win32::agenda_echange as echange;
use crate::win32::agenda_partage::{maintenant_ms, Objet};
use crate::win32::agenda_reglages::cible_valide;
use crate::win32::notes::Note;
use crate::win32::notes_echange::{reconcilier, EtatNotes};
use crate::win32::{agenda_sync, meteo, ssh_serveurs};

const FICHIER_REGLAGES: &str = "notes_sync.json";
const FICHIER_ETAT: &str = "notes_sync_etat.json";
const PREFIXE_INVITATION: &str = "NDNT1.";
/// Le serveur refuse un jeton de moins de 20 caractères (`JETON_MIN`).
const JETON_MIN: usize = 20;
const JETON_MAX: usize = 128;
/// Cadence des échanges, et attente maximale après des échecs répétés.
const PERIODE_ECHANGE: Duration = Duration::from_secs(60);
const ATTENTE_MAX_S: u64 = 600;
/// Cadence à laquelle le fil de l'interface met notes et magasin d'accord.
const PERIODE_RECONCILIATION: Duration = Duration::from_secs(2);

static REGLAGES: Mutex<ReglagesNotes> = Mutex::new(ReglagesNotes { jeton: String::new(), cible: String::new() });
static ETAT: Mutex<EtatNotes> = Mutex::new(EtatNotes::new());
static STATUT: Mutex<Statut> = Mutex::new(Statut { derniere_reussite: None, erreur: None, avertissement: None, avertissement_images: None, en_cours: false });
/// Images dont le téléchargement a rendu 404 (pas encore posées par l'appareil qui les a), et QUAND : on ne les redemande qu'après
/// `ATTENTE_APRES_404` — sinon un appareil éteint garderait la synchro en boucle (et les 6 mêmes noms en tête de file).
static INTROUVABLES: Mutex<std::collections::BTreeMap<String, Instant>> = Mutex::new(std::collections::BTreeMap::new());
const ATTENTE_APRES_404: Duration = Duration::from_secs(600);
/// Les images trop lourdes pour le serveur, déjà signalées dans le journal (une seule fois par lancement).
static TROP_LOURDES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static DERNIERE_RECONCILIATION: Mutex<Option<Instant>> = Mutex::new(None);
static DEMARRE: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);
static MAINTENANT: AtomicBool = AtomicBool::new(false);
static A_RECONCILIER: AtomicBool = AtomicBool::new(false);
static A_ECRIRE: AtomicBool = AtomicBool::new(false);
/// ⛔ **LA GÉNÉRATION DU COMPTE** : `reinitialiser` l'incrémente (sous le verrou de `ETAT`). Un échange parti avec l'ancien
/// compte qui revient APRÈS un changement de compte ne doit RIEN appliquer : ses objets sont ceux de l'autre personne.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// ⭐ LES IMAGES voyagent HORS de `/echanger` (la note ne porte que `images: [{file, width, height}]`) : un `PUT` / `GET` par
/// fichier (`/v1/notes/images/<nom>`), propre à ce compte. Plafond d'une image = `IMAGE_MAX` du serveur.
pub(crate) const IMAGE_OCTETS_MAX: usize = 12 * 1024 * 1024;
/// « Lesquelles manquent ? » : au plus ce nombre de noms par demande (`IMAGES_DEMANDE_MAX` du serveur).
const IMAGES_PAR_DEMANDE: usize = 400;
/// Au plus ce nombre de téléchargements par échange (la suite au tour suivant) : un échange ne dure pas des minutes.
const TELECHARGEMENTS_PAR_ECHANGE: usize = 6;

/// Au plus ce nombre d'octets d'objets par requête (le serveur refuse au-delà de 8 Mo : `CORPS_MAX`).
const LOT_OCTETS_MAX: usize = 4 * 1024 * 1024;

fn verrouiller<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Les noms d'images (pleine résolution) que les notes VIVANTES du magasin référencent.
fn images_du_magasin() -> BTreeSet<String> {
    let etat = verrouiller(&ETAT);
    etat.magasin
        .objets
        .values()
        .filter(|o| o.genre == crate::win32::agenda_partage::Genre::Note && !o.supprime)
        .filter_map(|o| o.donnees.get("images")?.as_array())
        .flatten()
        .filter_map(|i| i.get("file")?.as_str())
        .filter(|f| crate::config::is_valid_note_image_file_name(f))
        .map(str::to_string)
        .collect()
}

/// Les fichiers (pleine résolution ET miniature) que le magasin référence : `save_notes` ne doit pas les effacer comme
/// orphelins quand la note qui les porte n'est pas encore dans la liste (téléchargés AVANT la réconciliation).
pub fn fichiers_d_images_du_magasin() -> std::collections::HashSet<String> {
    images_du_magasin().into_iter().flat_map(|f| [crate::win32::notes::thumb_file_name(&f), f]).collect()
}

// ───────────────────────────── les réglages ─────────────────────────────

/// Le serveur (`hôte:port`) et le jeton PERSONNEL de cette personne.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReglagesNotes {
    pub jeton: String,
    pub cible: String,
}

/// Un jeton personnel : 20 à 128 caractères sans espace ni caractère de contrôle.
pub fn jeton_valide(j: &str) -> bool {
    (JETON_MIN..=JETON_MAX).contains(&j.len()) && j.bytes().all(|c| c.is_ascii_graphic())
}

impl ReglagesNotes {
    pub fn est_configure(&self) -> bool {
        jeton_valide(&self.jeton) && cible_valide(&self.cible).is_some()
    }

    /// Lit un code `NDNT1.…` (espaces et retours à la ligne ignorés : un code collé depuis un message est
    /// souvent coupé). `None` si quoi que ce soit est mal formé.
    pub fn depuis_invitation(code: &str) -> Option<ReglagesNotes> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let brut = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(code.strip_prefix(PREFIXE_INVITATION)?).ok()?;
        let v: Value = serde_json::from_slice(&brut).ok()?;
        let jeton = v.get("jeton")?.as_str().filter(|j| jeton_valide(j))?.to_string();
        let cible = cible_valide(v.get("cible")?.as_str()?)?;
        Some(ReglagesNotes { jeton, cible })
    }

    /// Le code que `serveur_agenda.py` fabrique (ici pour les tests et pour comparer les deux côtés).
    #[cfg(test)]
    fn invitation(&self) -> String {
        let corps = json!({ "jeton": self.jeton, "cible": self.cible }).to_string();
        format!("{PREFIXE_INVITATION}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(corps))
    }
}

/// Ce que la page montre.
#[derive(Debug)]
struct Statut {
    derniere_reussite: Option<i64>,
    erreur: Option<String>,
    /// Ce qui ne va pas SANS être une erreur d'échange (serveur plein) — voir `Bilan::sature`.
    avertissement: Option<String>,
    /// Le plafond d'images du serveur : à part de `avertissement`, que `tick` réécrit toutes les 2 s.
    avertissement_images: Option<String>,
    en_cours: bool,
}

// ───────────────────────────── ce que l'application appelle ─────────────────────────────

/// Relit réglages et état puis lance le fil. Appelé UNE fois, après le chargement des notes.
pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    *verrouiller(&REGLAGES) = lire_les_reglages();
    *verrouiller(&ETAT) = lire_l_etat();
    std::thread::Builder::new().name("notes-sync".into()).spawn(boucle).ok();
}

/// `(hôte:port, jeton)` du compte rejoint, s'il y en a un : la synchro des scripts et des remappages (`fichiers_sync`) s'en
/// sert — c'est le MÊME compte personnel, pas une seconde invitation.
pub fn identifiants() -> Option<(String, String)> {
    let r = verrouiller(&REGLAGES);
    r.est_configure().then(|| (r.cible.clone(), r.jeton.clone()))
}

pub fn est_configure() -> bool {
    verrouiller(&REGLAGES).est_configure()
}

/// Rejoint avec un code `NDNT1.…`. L'état de synchro repart de zéro (les notes d'ici restent, et
/// seront envoyées au compte rejoint : voir `notes_echange`, « premier raccordement »).
pub fn rejoindre(code: &str) -> bool {
    let Some(neuf) = ReglagesNotes::depuis_invitation(code) else {
        verrouiller(&STATUT).erreur = Some("code invalide".into()); // la page le dit (voir `rendreSynchro`)
        return false;
    };
    verrouiller(&STATUT).erreur = None;
    reinitialiser(neuf);
    true
}

/// Arrête de synchroniser : les notes d'ici restent, celles du serveur aussi.
pub fn quitter() {
    reinitialiser(ReglagesNotes::default());
    verrouiller(&STATUT).erreur = None;
}

pub fn synchroniser_maintenant() {
    MAINTENANT.store(true, Ordering::SeqCst);
    DEMANDE.store(true, Ordering::SeqCst);
}

/// L'état pour la page.
pub fn etat_json() -> Value {
    let r = verrouiller(&REGLAGES).clone();
    let s = verrouiller(&STATUT);
    json!({
        "configure": r.est_configure(),
        "serveur": r.cible,
        "en_cours": s.en_cours,
        "derniere_reussite": s.derniere_reussite,
        "erreur": s.erreur,
        "avertissement": s.avertissement.as_ref().or(s.avertissement_images.as_ref()),
    })
}

fn reinitialiser(neuf: ReglagesNotes) {
    ecrire_les_reglages(&neuf);
    *verrouiller(&REGLAGES) = neuf;
    {
        // Un seul verrou pour l'état ET la génération : un échange en vol voit l'un avec l'autre.
        let mut etat = verrouiller(&ETAT);
        *etat = EtatNotes::new();
        GENERATION.fetch_add(1, Ordering::SeqCst);
    }
    // Après avoir lâché `ETAT` : `recevoir_les_images` prend INTROUVABLES puis (via `images_du_magasin`) ETAT, jamais l'inverse.
    verrouiller(&INTROUVABLES).clear();
    ecrire_l_etat(&EtatNotes::new());
    DEMANDE.store(true, Ordering::SeqCst);
    A_RECONCILIER.store(true, Ordering::SeqCst);
}

/// **À APPELER À CHAQUE IMAGE, sur le fil qui possède les notes.** Met les notes d'accord avec le magasin
/// (au plus toutes les 2 s, ou tout de suite après un échange qui a apporté du neuf) ; rend `true` si la
/// liste a changé — les notes sont alors DÉJÀ sauvées, il reste à redessiner (et à oublier l'historique d'annulation :
/// voir `cef_notes::oublier_l_historique`, « annuler » ne doit pas défaire ce qui est venu d'un autre appareil).
///
/// ⛔ **RIEN SI LES NOTES N'ONT PAS PU ÊTRE LUES** (`config::notes_sont_lisibles`) : la liste est alors VIDE, et la
/// réconcilier ferait croire que l'utilisateur a tout supprimé — les pierres tombales partiraient au serveur puis
/// sur ses autres appareils. `save_notes` a déjà cette protection pour le fichier ; la synchro doit avoir la sienne.
pub fn tick(notes: &mut Vec<Note>) -> bool {
    if !est_configure() || !crate::config::notes_sont_lisibles() {
        return false;
    }
    let force = A_RECONCILIER.swap(false, Ordering::SeqCst);
    {
        let mut derniere = verrouiller(&DERNIERE_RECONCILIATION);
        if !force && derniere.is_some_and(|t| t.elapsed() < PERIODE_RECONCILIATION) {
            return false;
        }
        *derniere = Some(Instant::now());
    }
    // `swap` AVANT de copier : une demande d'écriture levée par le fil réseau pendant la copie reste pour le tour suivant.
    let ecriture_demandee = A_ECRIRE.swap(false, Ordering::SeqCst);
    let (bilan, a_envoyer, copie) = {
        let mut etat = verrouiller(&ETAT);
        let bilan = reconcilier(&mut etat, notes, maintenant_ms(), "");
        let copie = (bilan.etat_change || ecriture_demandee).then(|| etat.clone());
        (bilan, !etat.magasin.a_pousser.is_empty(), copie)
    };
    verrouiller(&STATUT).avertissement = bilan.sature.then(|| format!("serveur plein ({} notes, suppressions récentes comprises)", crate::win32::notes_echange::NOTES_MAX));
    if bilan.suspect {
        crate::diag!("[notes] liste vide alors que des notes étaient synchronisées : AUCUNE suppression envoyée");
    }
    if a_envoyer && bilan.etat_change {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    // ⛔ Les NOTES d'abord, l'état ensuite : un arrêt entre les deux laisse un état en retard (la note sera reposée,
    // sans dommage), jamais en avance (une note que l'état croit avoir et que le fichier n'a pas, prise pour une suppression).
    if bilan.notes_changees {
        crate::config::save_notes(notes);
    }
    if let Some(copie) = copie {
        ecrire_l_etat(&copie);
    }
    // Les images arrivées depuis la dernière fois : leur miniature n'existait pas encore dans la note.
    let miniatures = crate::config::remplir_les_miniatures_en_attente(notes);
    bilan.notes_changees || miniatures
}

// ───────────────────────────── le disque ─────────────────────────────

fn lire_json(fichier: &str) -> Value {
    crate::config::config_path(fichier)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null)
}

fn lire_les_reglages() -> ReglagesNotes {
    let v = lire_json(FICHIER_REGLAGES);
    let jeton = v.get("jeton").and_then(Value::as_str).filter(|j| !j.is_empty()).and_then(ssh_serveurs::dechiffrer).filter(|j| jeton_valide(j));
    let cible = v.get("cible").and_then(Value::as_str).and_then(cible_valide);
    match (jeton, cible) {
        (Some(jeton), Some(cible)) => ReglagesNotes { jeton, cible },
        _ => ReglagesNotes::default(),
    }
}

fn ecrire_les_reglages(r: &ReglagesNotes) {
    // ⛔ Un test ne touche JAMAIS aux vrais réglages de l'utilisateur.
    if cfg!(test) {
        return;
    }
    let jeton = if r.jeton.is_empty() {
        String::new()
    } else {
        let Some(chiffre) = ssh_serveurs::chiffrer(&r.jeton) else {
            crate::diag!("[notes] ⛔ jeton non chiffrable : réglages de synchro NON écrits");
            return;
        };
        chiffre
    };
    if !crate::config::write_config_atomique(FICHIER_REGLAGES, json!({ "jeton": jeton, "cible": r.cible }).to_string()) {
        crate::diag!("[notes] ⛔ réglages de synchro non écrits");
    }
}

fn lire_l_etat() -> EtatNotes {
    EtatNotes::depuis_json(&lire_json(FICHIER_ETAT))
}

fn ecrire_l_etat(etat: &EtatNotes) {
    if cfg!(test) {
        return;
    }
    if !crate::config::write_config_atomique(FICHIER_ETAT, etat.en_json().to_string()) {
        crate::diag!("[notes] ⛔ état de synchro non écrit");
    }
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
        let r = verrouiller(&REGLAGES).clone();
        if !r.est_configure() {
            continue;
        }
        if !tout_de_suite && Instant::now() < jusqu_a {
            continue;
        }
        prochaine = Instant::now() + PERIODE_ECHANGE;
        verrouiller(&STATUT).en_cours = true;
        let issue = std::panic::catch_unwind(|| echanger_avec(&r.cible, &r.jeton)).unwrap_or_else(|_| Err("erreur interne".into()));
        let mut statut = verrouiller(&STATUT);
        statut.en_cours = false;
        match issue {
            Ok(()) => {
                echecs = 0;
                statut.derniere_reussite = Some(maintenant_ms());
                statut.erreur = None;
            }
            Err(motif) => {
                crate::diag!("[notes] échange avec {} : {motif}", r.cible);
                echecs += 1;
                jusqu_a = Instant::now() + Duration::from_secs((30u64 << echecs.min(5)).min(ATTENTE_MAX_S));
                statut.erreur = Some(motif);
            }
        }
    }
}

/// Les objets à envoyer maintenant : dans l'ordre, tant que le total tient dans `octets_max` (au moins un, pour qu'un
/// objet énorme ne bloque pas toute la file). Le reste partira à l'échange suivant.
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

/// Un échange complet : les images d'ici d'abord (le serveur doit les avoir AVANT qu'une note qui les nomme arrive aux
/// autres appareils), puis les notes, puis les images qui manquent ici. ⛔ Une image qui échoue ne bloque JAMAIS les notes.
fn echanger_avec(cible: &str, jeton: &str) -> Result<(), String> {
    let client = meteo::Client::ouvrir("notes")?;
    if let Err(motif) = envoyer_les_images(&client, cible, jeton) {
        crate::diag!("[notes] envoi des images : {motif}");
    }
    echanger_les_objets(&client, cible, jeton)?;
    if let Err(motif) = recevoir_les_images(&client, cible, jeton) {
        crate::diag!("[notes] réception des images : {motif}");
    }
    Ok(())
}

/// Pose sur le serveur les images référencées par les notes et que le serveur n'a pas. `Err` au premier incident de réseau.
fn envoyer_les_images(client: &meteo::Client, cible: &str, jeton: &str) -> Result<(), String> {
    let locales: Vec<String> = images_du_magasin().into_iter().filter(|f| peut_partir(f)).take(IMAGES_PAR_DEMANDE).collect();
    if locales.is_empty() {
        return Ok(());
    }
    let mut plein = false;
    let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: application/json".to_string()];
    let reponse = agenda_sync::poster(client, &format!("http://{cible}/v1/notes/images/manquantes"), &entetes, &json!({ "fichiers": locales }))?;
    let manquantes: Vec<String> = reponse.get("manquantes").and_then(Value::as_array).ok_or("réponse mal formée")?.iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
    for nom in manquantes.into_iter().filter(|n| locales.contains(n)) {
        let Some(png) = crate::config::load_note_image_png(&nom) else { continue };
        if png.len() > IMAGE_OCTETS_MAX {
            continue; // grossie entre-temps : `peut_partir` la refusera désormais
        }
        let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: image/png".to_string()];
        let (statut, _) = client.envoyer("PUT", &format!("http://{cible}/v1/notes/images/{nom}"), &entetes, &png)?;
        match statut {
            200 => {}
            507 => {
                crate::diag!("[notes] le serveur refuse l'image {nom} : quota d'images atteint");
                plein = true;
            }
            400 => crate::diag!("[notes] le serveur refuse l'image {nom} : fichier refusé (pas un PNG ?)"),
            autre => return Err(format!("image {nom} : le serveur a répondu {autre}")),
        }
    }
    // ⛔ Le serveur n'efface jamais une image (pas de nettoyage des orphelines) : le quota finira par être atteint, et personne
    // ne doit l'apprendre par des images qui ne partent pas sans un mot.
    verrouiller(&STATUT).avertissement_images = plein.then(|| "espace d'images du serveur plein : les nouvelles images ne partent plus".to_string());
    Ok(())
}

/// Cette image peut-elle partir ? Présente, et pas plus lourde que le serveur n'en accepte (mesuré sans lire le fichier ; une
/// image trop lourde est signalée UNE fois dans le journal, puis passée sous silence).
fn peut_partir(fichier: &str) -> bool {
    let Some(octets) = crate::config::note_image_octets(fichier) else { return false };
    if octets <= IMAGE_OCTETS_MAX as u64 {
        return true;
    }
    if verrouiller(&TROP_LOURDES).insert(fichier.to_string()) {
        crate::diag!("[notes] image {fichier} trop lourde pour le serveur ({octets} octets) : elle reste locale");
    }
    false
}

/// Télécharge les images que les notes référencent et que ce PC n'a pas (au plus `TELECHARGEMENTS_PAR_ECHANGE` à la fois).
fn recevoir_les_images(client: &meteo::Client, cible: &str, jeton: &str) -> Result<(), String> {
    let maintenant = Instant::now();
    // ⛔ La génération AVANT la liste : un changement de compte entre les deux ferait télécharger les noms de l'ancien compte
    // avec le jeton de l'ancien, sans que le contrôle d'avant l'écriture le voie. Et le magasin AVANT de verrouiller
    // INTROUVABLES (ordre des verrous : voir `reinitialiser`).
    let generation = GENERATION.load(Ordering::SeqCst);
    let referencees = images_du_magasin();
    let absentes: Vec<String> = {
        let mut introuvables = verrouiller(&INTROUVABLES);
        introuvables.retain(|_, quand| maintenant.duration_since(*quand) < ATTENTE_APRES_404);
        referencees.into_iter().filter(|f| !crate::config::note_image_presente(f) && !introuvables.contains_key(f)).collect()
    };
    if absentes.is_empty() {
        return Ok(());
    }
    let mut recues = 0usize;
    let entetes = [format!("Authorization: Bearer {jeton}")];
    for nom in absentes.iter().take(TELECHARGEMENTS_PAR_ECHANGE) {
        let (statut, octets) = client.envoyer_borne("GET", &format!("http://{cible}/v1/notes/images/{nom}"), &entetes, &[], IMAGE_OCTETS_MAX)?;
        match statut {
            200 if octets.len() <= IMAGE_OCTETS_MAX => {
                // ⛔ Le compte a changé pendant le téléchargement : ce fichier est celui de l'AUTRE personne.
                if GENERATION.load(Ordering::SeqCst) != generation {
                    return Err("le compte a changé pendant le téléchargement (abandonné)".into());
                }
                match crate::config::enregistrer_une_image_recue(nom, &octets) {
                    Ok(_) => {
                        recues += 1;
                        A_RECONCILIER.store(true, Ordering::SeqCst);
                    }
                    Err(motif) => crate::diag!("[notes] image {nom} refusée : {motif}"),
                }
            }
            404 => {
                // Pas encore posée par l'appareil qui l'a. Rien si le compte a changé : ce 404 serait celui de l'autre compte.
                if GENERATION.load(Ordering::SeqCst) == generation {
                    verrouiller(&INTROUVABLES).insert(nom.clone(), Instant::now());
                }
            }
            autre => crate::diag!("[notes] image {nom} : réponse {autre} ({} octets)", octets.len()),
        }
    }
    // La suite sans attendre la période, SEULEMENT si ce tour a reçu quelque chose : sinon (tout en 404) on bouclerait.
    if recues > 0 && absentes.len() > TELECHARGEMENTS_PAR_ECHANGE {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// L'échange des notes elles-mêmes. ⛔ Aucun verrou tenu pendant l'envoi.
fn echanger_les_objets(client: &meteo::Client, cible: &str, jeton: &str) -> Result<(), String> {
    let url = format!("http://{cible}/v1/notes/echanger");
    let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: application/json".to_string()];

    let (corps, envoyes, generation, deborde) = {
        let etat = verrouiller(&ETAT);
        let mut corps = echange::requete(&etat.magasin);
        let (envoyes, deborde) = lot(etat.magasin.objets_a_pousser().into_iter().take(echange::OBJETS_MAX).collect(), LOT_OCTETS_MAX);
        corps["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
        (corps, envoyes, GENERATION.load(Ordering::SeqCst), deborde)
    };
    let reponse = agenda_sync::poster(client, &url, &entetes, &corps)?;
    let appliquee = {
        let mut etat = verrouiller(&ETAT);
        if GENERATION.load(Ordering::SeqCst) != generation {
            return Err("le compte a changé pendant l'échange (abandonné)".into());
        }
        let appliquee = echange::appliquer_la_reponse_notes(&mut etat.magasin, &envoyes, &reponse).map_err(|c| format!("réponse mal formée ({c})"))?;
        // Le serveur a répondu : on sait maintenant ce qu'il a, la réconciliation peut commencer (voir `EtatNotes::amorce`).
        etat.amorce = true;
        appliquee
    };
    A_ECRIRE.store(true, Ordering::SeqCst);
    if appliquee.changes > 0 || !envoyes.is_empty() || deborde {
        A_RECONCILIER.store(true, Ordering::SeqCst); // du neuf à mettre dans les notes, sans attendre 2 s
    }
    if deborde {
        DEMANDE.store(true, Ordering::SeqCst); // la suite du lot, sans attendre la période
    }
    if appliquee.voulus.is_empty() {
        return Ok(());
    }
    let (second, envoyes) = {
        let etat = verrouiller(&ETAT);
        let envoyes: Vec<Objet> = appliquee.voulus.iter().filter_map(|id| etat.magasin.objets.get(id).cloned()).collect();
        let (envoyes, _) = lot(envoyes, LOT_OCTETS_MAX);
        let mut second = echange::requete_des_voulus(&etat.magasin, &appliquee.voulus);
        second["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
        (second, envoyes)
    };
    agenda_sync::poster(client, &url, &entetes, &second)?;
    {
        let mut etat = verrouiller(&ETAT);
        if GENERATION.load(Ordering::SeqCst) != generation {
            return Err("le compte a changé pendant l'échange (abandonné)".into());
        }
        echange::confirmer_l_envoi(&mut etat.magasin, &envoyes);
    }
    A_ECRIRE.store(true, Ordering::SeqCst);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jeton() -> String {
        "k".repeat(43)
    }

    #[test]
    fn le_code_fait_l_aller_retour_meme_coupe_en_lignes() {
        let r = ReglagesNotes { jeton: jeton(), cible: "agenda.ts.net:8765".into() };
        let code = r.invitation();
        assert!(code.starts_with("NDNT1."));
        let coupe = format!("  {}\n{}\r\n", &code[..20], &code[20..]);
        assert_eq!(ReglagesNotes::depuis_invitation(&coupe), Some(r));
    }

    /// ⭐ LE CODE QUE FABRIQUE `serveur_agenda.py utilisateur ajouter --hote …` : le même texte figure dans
    /// `test_le_code_de_reference_est_celui_que_lit_neuradesk` (test_serveur_agenda.py). Si l'un des deux côtés
    /// change de format, l'autre test casse au lieu de laisser une invitation illisible.
    #[test]
    fn le_code_du_serveur_python_est_lu_par_neuradesk() {
        let code = "NDNT1.eyJqZXRvbiI6ImpqampqampqampqampqampqampqampqampqampqampqampqampqampqamoiLCJjaWJsZSI6InNlcnZldXItYWdlbmRhLnRzLm5ldDo4NzY1In0";
        assert_eq!(
            ReglagesNotes::depuis_invitation(code),
            Some(ReglagesNotes { jeton: "j".repeat(43), cible: "serveur-agenda.ts.net:8765".into() })
        );
    }

    #[test]
    fn un_code_abime_ou_du_groupe_est_refuse() {
        let b = |v: Value| format!("NDNT1.{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string()));
        for mauvais in ["", "NDNT1.", "NDNT1.!!!", "NDNT1.e30", "NDAG1.eyJ9"] {
            assert!(ReglagesNotes::depuis_invitation(mauvais).is_none(), "{mauvais}");
        }
        assert!(ReglagesNotes::depuis_invitation(&b(json!({ "jeton": "court", "cible": "x.ts.net:8765" }))).is_none());
        assert!(ReglagesNotes::depuis_invitation(&b(json!({ "jeton": jeton(), "cible": "http://evil/" }))).is_none());
        assert!(ReglagesNotes::depuis_invitation(&b(json!({ "jeton": jeton(), "cible": "x y:8765" }))).is_none());
        assert!(ReglagesNotes::depuis_invitation(&b(json!({ "jeton": jeton(), "cible": "x.ts.net:8765" }))).is_some());
        // Le code de l'agenda (jeton de groupe) n'ouvre PAS les notes : autre préfixe, autre champ.
        let groupe = format!("NDAG1.{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json!({ "jeton": jeton(), "cibles": ["x.ts.net:8765"] }).to_string()));
        assert!(ReglagesNotes::depuis_invitation(&groupe).is_none());
    }

    fn objet(n: u128, texte: &str) -> Objet {
        Objet { id: format!("{n:032x}"), genre: crate::win32::agenda_partage::Genre::Note, calendrier: String::new(), donnees: json!({ "content": texte }), modifie: 1, supprime: false, auteur: String::new() }
    }

    #[test]
    fn un_lot_respecte_la_taille_et_garde_l_ordre_sans_jamais_bloquer() {
        let gros = "x".repeat(1000);
        let tous: Vec<Objet> = (1..=10).map(|n| objet(n, &gros)).collect();
        let (lot_1, reste) = lot(tous.clone(), 3500);
        assert!(reste);
        assert!(lot_1.len() >= 2 && lot_1.len() < 10);
        assert_eq!(lot_1.iter().map(|o| o.id.clone()).collect::<Vec<_>>(), tous.iter().take(lot_1.len()).map(|o| o.id.clone()).collect::<Vec<_>>());
        let (tout, reste) = lot(tous.clone(), usize::MAX);
        assert!(!reste && tout.len() == 10);
        // Un objet plus gros que la limite passe quand même, seul : la file ne reste jamais bloquée.
        let (seul, reste) = lot(vec![objet(1, &"y".repeat(10_000)), objet(2, "petit")], 100);
        assert_eq!(seul.len(), 1);
        assert!(reste);
    }

    #[test]
    fn sans_reglages_complets_rien_n_est_configure() {
        assert!(!ReglagesNotes::default().est_configure());
        assert!(!ReglagesNotes { jeton: jeton(), cible: String::new() }.est_configure());
        assert!(!ReglagesNotes { jeton: "court".into(), cible: "x.ts.net:8765".into() }.est_configure());
        assert!(ReglagesNotes { jeton: jeton(), cible: "x.ts.net:8765".into() }.est_configure());
    }

    #[test]
    fn un_jeton_a_les_memes_bornes_que_le_serveur() {
        assert!(!jeton_valide(&"a".repeat(JETON_MIN - 1)));
        assert!(jeton_valide(&"a".repeat(JETON_MIN)));
        assert!(jeton_valide(&"a".repeat(JETON_MAX)));
        assert!(!jeton_valide(&"a".repeat(JETON_MAX + 1)));
        assert!(!jeton_valide(&format!("{} b", "a".repeat(30))));
    }
}
