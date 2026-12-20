//! L'INSTALLATION de la lecture à voix haute — à la demande de l'utilisateur,
//! JAMAIS d'office : téléchargement, vérification, extraction, désinstallation.
//!
//! ## Ce qui est garanti
//!
//! * **Rien sans demande** : aucune fonction de ce module n'est appelée au
//!   démarrage ; `etat_*` ne fait que LIRE le disque.
//! * **Vérifié** : l'empreinte SHA-256 de chaque archive est comparée à celle du
//!   catalogue (`tts_catalogue`). Une différence est annoncée comme « le fichier a
//!   changé en amont », pas comme une panne réseau.
//! * **Tout ou rien** : on extrait dans un dossier de travail (`tmp\`) puis on
//!   RENOMME à la place définitive. Une installation interrompue ne laisse jamais
//!   une voix à moitié dépliée que l'on prendrait pour installée.
//! * **Une à la fois** : une seule installation tourne ; l'état est lu par la page
//!   des Réglages par le compteur `generation()` (comme `win32::maj`).
//! * **Chemins sûrs** : l'extraction passe par le `tar.exe` livré avec Windows, qui
//!   REFUSE les chemins contenant `..` (mesuré : code de sortie 1). Tout code non
//!   nul est un échec.
//!
//! Le réseau réutilise celui de `win32::maj` (WinHTTP, redirections, SHA-256 en
//! flux) : l'archive ne passe jamais entière par la mémoire.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use windows::Win32::Networking::WinHttp::{WinHttpQueryDataAvailable, WinHttpReadData};

use super::maj::{envoyer, longueur_annoncee, session, Hash256};
use super::surveillance::decouper_url;
use super::kitten_moteur::paquet_complet;
use super::tts::{dossier_espeak, dossier_kitten, dossier_moteur, dossier_tts, dossier_voix, moteur_installe};
use super::tts_catalogue::{self as catalogue, Famille, OCTETS_ESPEAK, OCTETS_MOTEUR, SHA256_ESPEAK, SHA256_MOTEUR, URL_ESPEAK, URL_MOTEUR};
use super::tts_moteur::{fichiers_voix, DLL_MOTEUR};

/// La clé du moteur dans l'état ; une voix a pour clé son identifiant.
pub const CLE_MOTEUR: &str = "moteur";
/// La clé des données d'espeak-ng (partagées par les paquets Kitten).
pub const CLE_ESPEAK: &str = "espeak";
/// Préfixe de la clé d'un paquet de langue Kitten : `kitten-fr`.
const PREFIXE_KITTEN: &str = "kitten-";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Aucune archive du catalogue ne dépasse ~25 Mo : au-delà, ce n'est pas la nôtre.
const TAILLE_MAX: u64 = 100 * 1024 * 1024;
const TAMPON_OCTETS: usize = 256 * 1024;
const PAS_DE_PROGRESSION: u64 = 256 * 1024;
const REDIRECTIONS_MAX: usize = 6;
/// Les seules DLL du paquet `-lib` dont le moteur a besoin.
const DLL_A_GARDER: [&str; 3] = [DLL_MOTEUR, "onnxruntime.dll", "onnxruntime_providers_shared.dll"];

/// Où en est l'installation d'un paquet (le moteur ou une voix).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Etat {
    Absent,
    Telechargement { recu: u64, total: Option<u64> },
    Extraction,
    Installe,
    Echec(String),
}

static ETATS: Mutex<Vec<(String, Etat)>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);
static EN_COURS: AtomicBool = AtomicBool::new(false);
static ANNULER: AtomicBool = AtomicBool::new(false);

/// Change à chaque évolution de l'état : la page ne se redessine que si il a bougé.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub fn une_installation_est_en_cours() -> bool {
    EN_COURS.load(Ordering::Relaxed)
}

/// Demande l'arrêt du téléchargement en cours.
pub fn annuler() {
    ANNULER.store(true, Ordering::Relaxed);
}

fn poser_etat(cle: &str, etat: Etat) {
    if let Ok(mut etats) = ETATS.lock() {
        match etats.iter_mut().find(|(c, _)| c == cle) {
            Some(existant) => existant.1 = etat,
            None => etats.push((cle.to_string(), etat)),
        }
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// L'état d'un paquet : celui d'une opération en cours ou récente, sinon ce que
/// dit le DISQUE (c'est lui qui fait foi après un redémarrage).
pub fn etat(cle: &str) -> Etat {
    let memorise = ETATS.lock().ok().and_then(|e| e.iter().find(|(c, _)| c == cle).map(|(_, s)| s.clone()));
    match memorise {
        Some(Etat::Installe | Etat::Absent) | None => {}
        Some(en_cours_ou_echec) => return en_cours_ou_echec,
    }
    match dossier_tts() {
        Some(base) if installe_sur_disque(&base, cle) => Etat::Installe,
        _ => Etat::Absent,
    }
}

/// Le paquet est-il complet sur le disque ?
pub fn installe_sur_disque(base: &Path, cle: &str) -> bool {
    if cle == CLE_MOTEUR {
        return moteur_installe(base);
    }
    if cle == CLE_ESPEAK {
        return dossier_espeak(base).join("phontab").is_file();
    }
    // Une voix Kitten est installée quand son PAQUET DE LANGUE l'est (et les données d'espeak).
    if let Some(voix) = catalogue::voix_par_id(cle).filter(|v| v.cle_paquet() != v.id) {
        return installe_sur_disque(base, &voix.cle_paquet());
    }
    if let Some(langue) = cle.strip_prefix(PREFIXE_KITTEN).filter(|l| catalogue::paquet_kitten(l).is_some()) {
        return dossier_kitten(base, langue).is_some_and(|d| paquet_complet(&d, langue)) && installe_sur_disque(base, CLE_ESPEAK);
    }
    dossier_voix(base, cle).is_some_and(|d| fichiers_voix(&d).is_ok())
}

// ─── LES PAQUETS ─────────────────────────────────────────────────────────────

struct Paquet {
    url: String,
    octets: u64,
    sha256: &'static str,
}

fn paquet(cle: &str) -> Option<Paquet> {
    if cle == CLE_MOTEUR {
        return Some(Paquet { url: URL_MOTEUR.to_string(), octets: OCTETS_MOTEUR, sha256: SHA256_MOTEUR });
    }
    if cle == CLE_ESPEAK {
        return Some(Paquet { url: URL_ESPEAK.to_string(), octets: OCTETS_ESPEAK, sha256: SHA256_ESPEAK });
    }
    let voix = catalogue::voix_par_id(cle).filter(|v| v.famille == Famille::Piper)?;
    Some(Paquet { url: catalogue::url_voix(voix), octets: voix.octets, sha256: voix.sha256 })
}

/// Compare l'empreinte calculée à celle du catalogue.
pub fn verifier_empreinte(calculee: &str, attendue: &str) -> Result<(), String> {
    if calculee.eq_ignore_ascii_case(attendue) {
        return Ok(());
    }
    Err("le fichier téléchargé ne correspond pas à l'empreinte attendue : l'amont l'a probablement \
         modifié ou remplacé. Rien n'a été installé."
        .to_string())
}

// ─── LE TÉLÉCHARGEMENT ───────────────────────────────────────────────────────

/// Télécharge `url` dans `fichier` en flux et rend son SHA-256.
fn telecharger(url: &str, fichier: &Path, progression: &mut dyn FnMut(u64, Option<u64>)) -> Result<String, String> {
    telecharger_borne(url, fichier, TAILLE_MAX, &ANNULER, "tts", progression)
}

/// Comme `telecharger`, avec SON plafond de taille, SON drapeau d'annulation et son nom d'usage (l'applet « Flux RSS » télécharge
/// un modèle de ~1 Go, que le plafond des voix refuserait).
pub(super) fn telecharger_borne(
    url: &str,
    fichier: &Path,
    taille_max: u64,
    annuler: &AtomicBool,
    usage: &str,
    progression: &mut dyn FnMut(u64, Option<u64>),
) -> Result<String, String> {
    let mut hash = Hash256::ouvrir()?;
    let mut sortie = std::io::BufWriter::new(std::fs::File::create(fichier).map_err(|e| format!("création du fichier : {e}"))?);
    let session = session(usage)?;
    let mut adresse = url.to_string();
    for _ in 0..REDIRECTIONS_MAX {
        let requete = envoyer(&session, &adresse, "application/octet-stream")?;
        if (300..400).contains(&requete.statut) {
            let suivante = requete.emplacement.clone().ok_or("redirection sans destination")?;
            adresse = if suivante.starts_with("http") {
                suivante
            } else {
                let base = decouper_url(&adresse).ok_or("URL illisible")?;
                format!("{}://{}{suivante}", if base.securisee { "https" } else { "http" }, base.hote)
            };
            continue;
        }
        if requete.statut != 200 {
            return Err(format!("le serveur a répondu {}", requete.statut));
        }
        let demande = &requete.demande;
        let total = longueur_annoncee(demande);
        if total.is_some_and(|t| t > taille_max) {
            return Err("fichier anormalement gros : téléchargement refusé".to_string());
        }
        let (mut recu, mut publie) = (0u64, 0u64);
        let mut tampon = vec![0u8; TAMPON_OCTETS];
        progression(0, total);
        loop {
            if annuler.load(Ordering::Relaxed) {
                return Err("téléchargement annulé".to_string());
            }
            let mut disponible = 0u32;
            // SAFETY : `demande` est une requête WinHTTP vivante (la connexion est
            // tenue par `requete`), le tampon fait `TAMPON_OCTETS` et on ne lit
            // jamais plus que sa taille.
            let lus = unsafe {
                WinHttpQueryDataAvailable(demande.0, &mut disponible).map_err(|e| format!("lecture : {e}"))?;
                if disponible == 0 {
                    break;
                }
                let mut lus = 0u32;
                WinHttpReadData(demande.0, tampon.as_mut_ptr().cast(), disponible.min(TAMPON_OCTETS as u32), &mut lus)
                    .map_err(|e| format!("lecture : {e}"))?;
                lus
            };
            if lus == 0 {
                break;
            }
            recu += u64::from(lus);
            if recu > taille_max {
                return Err("fichier anormalement gros : téléchargement interrompu".to_string());
            }
            let bloc = &tampon[..lus as usize];
            sortie.write_all(bloc).map_err(|e| format!("écriture : {e}"))?;
            hash.ajouter(bloc)?;
            if recu - publie >= PAS_DE_PROGRESSION {
                publie = recu;
                progression(recu, total);
            }
        }
        sortie.flush().map_err(|e| format!("écriture : {e}"))?;
        progression(recu, total);
        return hash.terminer();
    }
    Err("trop de redirections".to_string())
}

// ─── L'EXTRACTION ET LA POSE ─────────────────────────────────────────────────

fn tar_de_windows() -> PathBuf {
    let racine = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    racine.join("System32").join("tar.exe")
}

/// Déplie `archive` (.tar.bz2) dans `dossier` avec le `tar.exe` de Windows.
pub fn extraire(archive: &Path, dossier: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier de travail : {e}"))?;
    let sortie = Command::new(tar_de_windows())
        .arg("-xjf")
        .arg(archive)
        .arg("-C")
        .arg(dossier)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("tar.exe introuvable ou refusé : {e}"))?;
    if sortie.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&sortie.stderr);
    Err(format!("extraction refusée : {}", detail.lines().next().unwrap_or("erreur inconnue")))
}

/// Le dossier racine UNIQUE d'une archive dépliée (`sherpa-…-lib\`, `vits-piper-…\`).
fn racine_unique(dossier: &Path) -> Result<PathBuf, String> {
    let mut sous_dossiers = std::fs::read_dir(dossier)
        .map_err(|e| format!("archive illisible : {e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir());
    match (sous_dossiers.next(), sous_dossiers.next()) {
        (Some(un), None) => Ok(un),
        _ => Err("archive inattendue (pas de dossier racine unique)".to_string()),
    }
}

/// Remplace `cible` par `nouveau` (renommage : tout ou rien).
fn remplacer_le_dossier(nouveau: &Path, cible: &Path) -> Result<(), String> {
    if cible.exists() {
        std::fs::remove_dir_all(cible)
            .map_err(|e| format!("impossible de remplacer l'ancienne version (en cours d'utilisation ?) : {e}"))?;
    }
    if let Some(parent) = cible.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("création du dossier : {e}"))?;
    }
    std::fs::rename(nouveau, cible).map_err(|e| format!("pose du dossier : {e}"))
}

/// Déplie une archive `.zip` (les données d'espeak) avec le `tar.exe` de Windows, qui la lit aussi.
pub(super) fn extraire_zip(archive: &Path, dossier: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier de travail : {e}"))?;
    let sortie = Command::new(tar_de_windows())
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dossier)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("tar.exe introuvable ou refusé : {e}"))?;
    if sortie.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&sortie.stderr);
    Err(format!("extraction refusée : {}", detail.lines().next().unwrap_or("erreur inconnue")))
}

/// Pose les données d'espeak : le dossier racine du zip devient `espeak-ng-data\`.
pub fn poser_espeak(depliee: &Path, base: &Path) -> Result<(), String> {
    let racine = racine_unique(depliee)?;
    if !racine.join("phontab").is_file() {
        return Err("données espeak incomplètes dans l'archive".into());
    }
    remplacer_le_dossier(&racine, &dossier_espeak(base))
}

/// Déplie `membres` (chemins dans l'archive) de `archive` dans `dossier`, avec le `tar.exe` de Windows.
fn extraire_membres(archive: &Path, dossier: &Path, membres: &[&str]) -> Result<(), String> {
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier de travail : {e}"))?;
    let sortie = Command::new(tar_de_windows())
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dossier)
        .args(membres)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("tar.exe introuvable ou refusé : {e}"))?;
    if sortie.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&sortie.stderr);
    Err(format!("extraction refusée : {}", detail.lines().next().unwrap_or("erreur inconnue")))
}

/// Copie `source` vers `cible` (dossiers parents créés).
fn poser_le_fichier(source: &Path, cible: &Path) -> Result<(), String> {
    if let Some(parent) = cible.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("création du dossier : {e}"))?;
    }
    std::fs::copy(source, cible).map(|_| ()).map_err(|e| format!("{} : {e}", cible.display()))
}

/// Télécharge les fichiers d'un paquet de langue Kitten (et ses compléments), vérifie chacun, puis pose le dossier d'un coup.
fn installer_paquet_kitten(base: &Path, cle: &str, langue: &str) -> Result<(), String> {
    let paquet = catalogue::paquet_kitten(langue).ok_or("paquet inconnu")?;
    let travail = base.join("tmp").join(format!("{cle}-dl"));
    let complements = base.join("tmp").join(format!("{cle}-complements"));
    for d in [&travail, &complements] {
        let _ = std::fs::remove_dir_all(d);
    }
    std::fs::create_dir_all(&travail).map_err(|e| format!("dossier de travail : {e}"))?;
    let total = paquet.octets();
    let mut deja = 0u64;
    let resultat = (|| {
        for fichier in paquet.fichiers {
            let debut = deja;
            let cible = travail.join(fichier.nom);
            if let Some(parent) = cible.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("dossier de travail : {e}"))?;
            }
            let empreinte = telecharger(&catalogue::url_kitten(fichier.nom), &cible, &mut |recu, _| {
                poser_etat(cle, Etat::Telechargement { recu: debut + recu, total: Some(total) });
            })?;
            verifier_empreinte(&empreinte, fichier.sha256)?;
            deja += fichier.octets;
        }
        for (rang, complement) in paquet.complements.iter().enumerate() {
            let debut = deja;
            let telecharge = complements.join(format!("{rang}.telecharge"));
            std::fs::create_dir_all(&complements).map_err(|e| format!("dossier de travail : {e}"))?;
            let empreinte = telecharger(complement.url, &telecharge, &mut |recu, _| {
                poser_etat(cle, Etat::Telechargement { recu: debut + recu, total: Some(total) });
            })?;
            verifier_empreinte(&empreinte, complement.sha256)?;
            deja += complement.octets;
            let membres: Vec<&str> = complement.pieces.iter().map(|p| p.membre).filter(|m| !m.is_empty()).collect();
            let depliee = complements.join(format!("{rang}-deplie"));
            if !membres.is_empty() {
                poser_etat(cle, Etat::Extraction);
                extraire_membres(&telecharge, &depliee, &membres)?;
            }
            for piece in complement.pieces {
                let source = if piece.membre.is_empty() { telecharge.clone() } else { depliee.join(piece.membre) };
                poser_le_fichier(&source, &travail.join(piece.destination))?;
            }
        }
        poser_etat(cle, Etat::Extraction);
        let cible = dossier_kitten(base, langue).ok_or("langue invalide")?;
        if !paquet_complet(&travail, langue) {
            return Err("paquet Kitten incomplet".into());
        }
        remplacer_le_dossier(&travail, &cible)
    })();
    for d in [&travail, &complements] {
        let _ = std::fs::remove_dir_all(d);
    }
    resultat
}

/// Pose le moteur : les trois DLL utiles de `lib\`, rien d'autre.
pub fn poser_moteur(depliee: &Path, base: &Path) -> Result<(), String> {
    let lib = racine_unique(depliee)?.join("lib");
    let assemblage = base.join("tmp").join("moteur-assemble");
    let _ = std::fs::remove_dir_all(&assemblage);
    std::fs::create_dir_all(&assemblage).map_err(|e| format!("dossier de travail : {e}"))?;
    for dll in DLL_A_GARDER {
        std::fs::copy(lib.join(dll), assemblage.join(dll)).map_err(|e| format!("{dll} manquante dans l'archive : {e}"))?;
    }
    remplacer_le_dossier(&assemblage, &dossier_moteur(base))
}

/// Pose une voix : le dossier racine de l'archive devient `voix\<id>\`.
pub fn poser_voix(depliee: &Path, base: &Path, id: &str) -> Result<(), String> {
    let cible = dossier_voix(base, id).ok_or("identifiant de voix invalide")?;
    let racine = racine_unique(depliee)?;
    fichiers_voix(&racine).map_err(|e| format!("voix incomplète dans l'archive : {e}"))?;
    remplacer_le_dossier(&racine, &cible)
}

// ─── L'ORCHESTRATION ─────────────────────────────────────────────────────────

fn installer_un(base: &Path, cle: &str) -> Result<(), String> {
    if let Some(langue) = cle.strip_prefix(PREFIXE_KITTEN).filter(|l| catalogue::paquet_kitten(l).is_some()) {
        poser_etat(cle, Etat::Telechargement { recu: 0, total: None });
        let resultat = installer_paquet_kitten(base, cle, langue);
        poser_etat(cle, resultat.as_ref().map_or_else(|e| Etat::Echec(e.clone()), |()| Etat::Installe));
        return resultat;
    }
    let paquet = paquet(cle).ok_or("paquet inconnu")?;
    let travail = base.join("tmp");
    std::fs::create_dir_all(&travail).map_err(|e| format!("dossier de travail : {e}"))?;
    let est_zip = cle == CLE_ESPEAK;
    let archive = travail.join(if est_zip { format!("{cle}.zip") } else { format!("{cle}.tar.bz2") });
    let depliee = travail.join(format!("{cle}-deplie"));
    let _ = std::fs::remove_dir_all(&depliee);

    let resultat = (|| {
        poser_etat(cle, Etat::Telechargement { recu: 0, total: Some(paquet.octets) });
        let empreinte = telecharger(&paquet.url, &archive, &mut |recu, total| {
            poser_etat(cle, Etat::Telechargement { recu, total: total.or(Some(paquet.octets)) });
        })?;
        verifier_empreinte(&empreinte, paquet.sha256)?;
        poser_etat(cle, Etat::Extraction);
        if est_zip {
            extraire_zip(&archive, &depliee)?;
        } else {
            extraire(&archive, &depliee)?;
        }
        if cle == CLE_MOTEUR {
            poser_moteur(&depliee, base)
        } else if est_zip {
            poser_espeak(&depliee, base)
        } else {
            poser_voix(&depliee, base, cle)
        }
    })();
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_dir_all(&depliee);
    match &resultat {
        Ok(()) => poser_etat(cle, Etat::Installe),
        Err(e) => poser_etat(cle, Etat::Echec(e.clone())),
    }
    resultat
}

/// Installe les paquets `cles` l'un après l'autre, SANS BLOQUER : un fil dédié.
/// Refuse (`false`) si une installation tourne déjà.
pub fn installer(cles: Vec<String>) -> bool {
    if EN_COURS.swap(true, Ordering::AcqRel) {
        return false;
    }
    ANNULER.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        if let Some(base) = dossier_tts() {
            for cle in &cles {
                if installer_un(&base, cle).is_err() {
                    break; // inutile d'installer une voix si le moteur a échoué
                }
            }
        }
        EN_COURS.store(false, Ordering::Release);
        GENERATION.fetch_add(1, Ordering::Relaxed);
    });
    true
}

/// Version bloquante (essais).
pub fn installer_et_attendre(cle: &str) -> Result<(), String> {
    let base = dossier_tts().ok_or("dossier d'installation introuvable")?;
    installer_un(&base, cle)
}

/// Désinstalle une voix (ou le moteur). Le dossier d'installation entier disparaît
/// quand il ne reste plus rien dedans.
pub fn desinstaller(cle: &str) -> Result<(), String> {
    let base = dossier_tts().ok_or("dossier d'installation introuvable")?;
    desinstaller_dans(&base, cle)
}

/// Comme [`desinstaller`], dans un dossier donné (les essais n'ont ainsi jamais à changer
/// `NEURADESK_TTS_DIR`, que les autres tests lisent en même temps).
fn desinstaller_dans(base: &Path, cle: &str) -> Result<(), String> {
    let base = base.to_path_buf();
    // Une voix Kitten se désinstalle avec son paquet de langue (tous ses locuteurs).
    let cle = &catalogue::voix_par_id(cle).filter(|v| v.cle_paquet() != v.id).map_or_else(|| cle.to_string(), |v| v.cle_paquet());
    let dossier = if cle == CLE_MOTEUR {
        dossier_moteur(&base)
    } else if cle == CLE_ESPEAK {
        dossier_espeak(&base)
    } else if let Some(langue) = cle.strip_prefix(PREFIXE_KITTEN) {
        dossier_kitten(&base, langue).ok_or("identifiant invalide")?
    } else {
        dossier_voix(&base, cle).ok_or("identifiant invalide")?
    };
    if dossier.exists() {
        retirer_en_une_fois(&base, &dossier, cle)?;
    }
    poser_etat(cle, Etat::Absent);
    let reste_un_kitten = std::fs::read_dir(base.join("kitten")).is_ok_and(|mut d| d.next().is_some());
    if cle.starts_with(PREFIXE_KITTEN) && !reste_un_kitten {
        // Plus aucun paquet Kitten : les données d'espeak ne servent plus à rien.
        let espeak = dossier_espeak(&base);
        if espeak.exists() {
            retirer_en_une_fois(&base, &espeak, CLE_ESPEAK)?;
        }
        poser_etat(CLE_ESPEAK, Etat::Absent);
        let _ = std::fs::remove_dir(base.join("kitten"));
    }
    let reste_des_voix = reste_un_kitten || std::fs::read_dir(base.join("voix")).is_ok_and(|mut d| d.next().is_some());
    if !moteur_installe(&base) && !reste_des_voix {
        let _ = std::fs::remove_dir_all(&base);
    }
    Ok(())
}

/// **TOUT OU RIEN.** `remove_dir_all` supprime ce qu'il peut puis échoue sur le
/// reste : avec une DLL encore chargée, il laisserait un moteur À MOITIÉ effacé.
/// On RENOME d'abord le dossier (impossible tant qu'un fichier y est tenu :
/// l'échec ne change alors RIEN), puis on le supprime à loisir.
fn retirer_en_une_fois(base: &Path, dossier: &Path, cle: &str) -> Result<(), String> {
    let corbeille = base.join("tmp").join(format!("supprime-{cle}"));
    let _ = std::fs::remove_dir_all(&corbeille);
    std::fs::create_dir_all(base.join("tmp")).map_err(|e| format!("dossier de travail : {e}"))?;
    std::fs::rename(dossier, &corbeille)
        .map_err(|e| format!("suppression impossible, rien n'a été effacé (lecture en cours ?) : {e}"))?;
    let _ = std::fs::remove_dir_all(&corbeille);
    Ok(())
}

/// Ce que l'installation par défaut occupe sur le disque (MESURÉ le 2026-12-03 :
/// moteur 19 Mo + voix française 36 Mo = 55 998 633 octets). Affiché AVANT d'installer.
pub const OCTETS_DISQUE_DEFAUT: u64 = 56_000_000;

/// La voix installée d'office pour une langue d'interface : la première de la
/// langue dans le catalogue, à défaut la toute première du catalogue.
pub fn voix_par_defaut_pour(code_langue: &str) -> &'static catalogue::Voix {
    catalogue::voix_de_la_langue(code_langue).next().unwrap_or(&catalogue::VOIX[0])
}

fn voix_par_defaut() -> &'static catalogue::Voix {
    voix_par_defaut_pour(crate::ui::langue::courante().code())
}

/// Installe le moteur (s'il manque) et la voix `id` (si elle manque). `false` si
/// l'identifiant est inconnu ou si une installation tourne déjà.
pub fn lancer_voix(id: &str) -> bool {
    if catalogue::voix_par_id(id).is_none() {
        crate::diag!("[tts] voix inconnue : {id:?}");
        return false;
    }
    let Some(base) = dossier_tts() else { return false };
    let mut cles = Vec::new();
    if !moteur_installe(&base) {
        cles.push(CLE_MOTEUR.to_string());
    }
    // Kitten : les données d'espeak d'abord (communes), puis le paquet de la langue.
    let voix = catalogue::voix_par_id(id);
    let kitten = voix.filter(|v| v.famille == Famille::Kitten);
    if kitten.is_some() && !installe_sur_disque(&base, CLE_ESPEAK) {
        cles.push(CLE_ESPEAK.to_string());
    }
    let paquet_manque = match kitten {
        Some(v) => !dossier_kitten(&base, v.langue).is_some_and(|d| paquet_complet(&d, v.langue)),
        None => !installe_sur_disque(&base, id),
    };
    if paquet_manque {
        cles.push(voix.map_or_else(|| id.to_string(), |v| v.cle_paquet()));
    }
    cles.is_empty() || installer(cles)
}

/// « Installer » : le moteur et la voix de la langue de l'interface.
pub fn lancer_par_defaut() -> bool {
    lancer_voix(voix_par_defaut().id)
}

/// Désinstalle toutes les voix, puis le moteur.
pub fn tout_desinstaller() -> Result<(), String> {
    for voix in catalogue::toutes() {
        desinstaller(voix.id)?;
    }
    desinstaller(CLE_MOTEUR)
}

// ─── CE QUE LA PAGE VOIT ─────────────────────────────────────────────────────

/// Le relevé du disque, gardé : la page des Réglages est poussée à CHAQUE image
/// et lire vingt dossiers à chaque fois serait absurde.
struct Releve {
    generation: u64,
    pris_a: Instant,
    installes: Vec<String>,
    octets: u64,
}

static RELEVE: Mutex<Option<Releve>> = Mutex::new(None);
const PEREMPTION_DU_RELEVE: Duration = Duration::from_secs(2);

/// Les paquets installés et la place qu'ils prennent. Relu quand l'état change
/// (`generation`) ou toutes les deux secondes (un dossier peut être supprimé à la main).
fn releve_du_disque() -> (Vec<String>, u64) {
    let generation = generation();
    let mut garde = RELEVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(r) = garde.as_ref() {
        if r.generation == generation && r.pris_a.elapsed() < PEREMPTION_DU_RELEVE {
            return (r.installes.clone(), r.octets);
        }
    }
    let (installes, octets) = match dossier_tts() {
        Some(base) => {
            let cles = std::iter::once(CLE_MOTEUR).chain(catalogue::toutes().map(|v| v.id));
            (cles.filter(|c| installe_sur_disque(&base, c)).map(str::to_string).collect(), taille_sur_disque(&base))
        }
        None => (Vec::new(), 0),
    };
    *garde = Some(Releve { generation, pris_a: Instant::now(), installes: installes.clone(), octets });
    (installes, octets)
}

fn json_etat(etat: &Etat, installe_sur_disque: bool) -> Value {
    match etat {
        Etat::Telechargement { recu, total } => json!({ "etat": "telechargement", "recu": recu, "total": total }),
        Etat::Extraction => json!({ "etat": "extraction" }),
        Etat::Echec(message) => json!({ "etat": "echec", "message": message }),
        Etat::Installe => json!({ "etat": "installe" }),
        Etat::Absent => json!({ "etat": if installe_sur_disque { "installe" } else { "absent" } }),
    }
}

/// Les identifiants des voix installées (le moteur n'en fait pas partie).
pub fn voix_installees() -> Vec<String> {
    releve_du_disque().0.into_iter().filter(|cle| cle != CLE_MOTEUR).collect()
}

/// L'état complet de la lecture à voix haute pour la page des Réglages.
pub fn etat_json() -> Value {
    let (installes, octets_disque) = releve_du_disque();
    let memorises: Vec<(String, Etat)> = ETATS.lock().map(|e| e.clone()).unwrap_or_default();
    // `cle` : l'identifiant affiché ; `cle_etat` : celle de l'installation (le paquet, pour Kitten).
    let etat_de = |cle: &str, cle_etat: &str| {
        let sur_disque = installes.iter().any(|i| i == cle);
        let memorise = memorises.iter().find(|(c, _)| c == cle_etat).map(|(_, e)| e);
        // Un état « Installé » ou « Absent » mémorisé cède devant le disque, qui fait foi.
        let retenu = match memorise {
            Some(e @ (Etat::Telechargement { .. } | Etat::Extraction | Etat::Echec(_))) => e.clone(),
            _ => Etat::Absent,
        };
        json_etat(&retenu, sur_disque)
    };
    let avec = |mut base: Value, ajout: Value| {
        if let (Some(b), Value::Object(a)) = (base.as_object_mut(), ajout) {
            b.extend(a);
        }
        base
    };
    let par_defaut = voix_par_defaut();
    let espeak_present = dossier_tts().is_some_and(|b| installe_sur_disque(&b, CLE_ESPEAK));
    let voix: Vec<Value> = catalogue::toutes()
        .map(|v| {
            // Kitten : les données d'espeak ne se téléchargent qu'une fois, avec le premier paquet.
            let octets = match v.famille {
                Famille::Piper => v.octets,
                Famille::Kitten if espeak_present => v.octets - OCTETS_ESPEAK,
                Famille::Kitten => v.octets,
            };
            avec(
                etat_de(v.id, &v.cle_paquet()),
                json!({ "id": v.id, "langue": v.langue, "nom": v.nom, "octets": octets, "famille": match v.famille { Famille::Piper => "piper", Famille::Kitten => "kitten" } }),
            )
        })
        .collect();
    json!({
        "moteur": avec(etat_de(CLE_MOTEUR, CLE_MOTEUR), json!({ "octets": OCTETS_MOTEUR })),
        "voix": voix,
        "langues": catalogue::langues().iter().map(|l| json!({ "code": l, "nom": catalogue::nom_langue(l) })).collect::<Vec<_>>(),
        "enCours": une_installation_est_en_cours(),
        "octetsDisque": octets_disque,
        "octetsDisqueDefaut": OCTETS_DISQUE_DEFAUT,
        "octetsTelechargementDefaut": OCTETS_MOTEUR + par_defaut.octets,
        "voixParDefaut": { "id": par_defaut.id, "nom": par_defaut.nom, "langue": par_defaut.langue },
    })
}

/// Combien de place occupe l'installation sur le disque, en octets.
pub fn taille_sur_disque(base: &Path) -> u64 {
    fn parcourir(dossier: &Path) -> u64 {
        std::fs::read_dir(dossier).map_or(0, |entrees| {
            entrees
                .filter_map(Result::ok)
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => parcourir(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        })
    }
    parcourir(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier_temp(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nd-tts-inst-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Fabrique une archive `.tar.bz2` avec le `tar.exe` de Windows (celui-là même
    /// qui servira à l'installation) à partir d'un dossier racine nommé `racine`.
    fn archive_de(source: &Path, racine: &str, sortie: &Path) {
        let statut = Command::new(tar_de_windows())
            .arg("-cjf")
            .arg(sortie)
            .arg("-C")
            .arg(source)
            .arg(racine)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .expect("tar.exe");
        assert!(statut.success(), "fabrication de l'archive d'essai");
    }

    fn fausse_voix(parent: &Path, racine: &str) {
        let d = parent.join(racine);
        std::fs::create_dir_all(d.join("espeak-ng-data")).unwrap();
        std::fs::write(d.join("v.onnx"), b"modele").unwrap();
        std::fs::write(d.join("tokens.txt"), b"jetons").unwrap();
    }

    #[test]
    fn une_voix_est_extraite_puis_posee_a_sa_place() {
        let base = dossier_temp("voix");
        let source = base.join("src");
        fausse_voix(&source, "vits-piper-fr_FR-siwis-medium-int8");
        let archive = base.join("v.tar.bz2");
        archive_de(&source, "vits-piper-fr_FR-siwis-medium-int8", &archive);

        let depliee = base.join("deplie");
        extraire(&archive, &depliee).unwrap();
        poser_voix(&depliee, &base, "fr_FR-siwis-medium").unwrap();

        assert!(installe_sur_disque(&base, "fr_FR-siwis-medium"));
        assert!(base.join("voix").join("fr_FR-siwis-medium").join("tokens.txt").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn le_moteur_ne_garde_que_les_trois_dll_utiles() {
        let base = dossier_temp("moteur");
        let source = base.join("src");
        let lib = source.join("sherpa-onnx-v1.12.40-win-x64-shared-MD-Release-lib").join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        for f in ["sherpa-onnx-c-api.dll", "onnxruntime.dll", "onnxruntime_providers_shared.dll", "sherpa-onnx-cxx-api.dll", "onnxruntime.lib"] {
            std::fs::write(lib.join(f), b"x").unwrap();
        }
        let archive = base.join("m.tar.bz2");
        archive_de(&source, "sherpa-onnx-v1.12.40-win-x64-shared-MD-Release-lib", &archive);

        let depliee = base.join("deplie");
        extraire(&archive, &depliee).unwrap();
        poser_moteur(&depliee, &base).unwrap();

        assert!(moteur_installe(&base));
        let mut presentes: Vec<_> = std::fs::read_dir(dossier_moteur(&base))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        presentes.sort();
        assert_eq!(presentes, ["onnxruntime.dll", "onnxruntime_providers_shared.dll", "sherpa-onnx-c-api.dll"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn une_voix_incomplete_n_est_jamais_posee() {
        let base = dossier_temp("incomplete");
        let source = base.join("src");
        let d = source.join("vits-piper-xx");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("v.onnx"), b"modele").unwrap(); // ni tokens.txt ni espeak-ng-data
        let archive = base.join("v.tar.bz2");
        archive_de(&source, "vits-piper-xx", &archive);
        let depliee = base.join("deplie");
        extraire(&archive, &depliee).unwrap();

        let erreur = poser_voix(&depliee, &base, "fr_FR-siwis-medium").unwrap_err();
        assert!(erreur.contains("incomplète"), "{erreur}");
        assert!(!installe_sur_disque(&base, "fr_FR-siwis-medium"), "rien ne doit être posé");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn une_archive_corrompue_est_un_echec_pas_une_installation() {
        let base = dossier_temp("corrompue");
        let archive = base.join("faux.tar.bz2");
        std::fs::write(&archive, b"ceci n'est pas une archive").unwrap();
        let erreur = extraire(&archive, &base.join("deplie")).unwrap_err();
        assert!(erreur.contains("extraction refusée"), "{erreur}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn une_empreinte_differente_est_annoncee_comme_un_changement_en_amont() {
        assert!(verifier_empreinte("ABC123", "abc123").is_ok(), "la casse ne compte pas");
        let erreur = verifier_empreinte("aaaa", "bbbb").unwrap_err();
        assert!(erreur.contains("amont") && erreur.contains("Rien n'a été installé"), "{erreur}");
    }

    #[test]
    fn chaque_voix_du_catalogue_a_un_paquet_et_le_moteur_aussi() {
        assert!(paquet(CLE_MOTEUR).is_some());
        for v in catalogue::VOIX {
            let p = paquet(v.id).expect(v.id);
            assert_eq!(p.sha256, v.sha256);
            assert!(p.url.starts_with("https://"));
        }
        assert!(paquet("voix-inconnue").is_none());
    }

    #[test]
    fn la_voix_par_defaut_suit_la_langue_et_ne_manque_jamais() {
        assert_eq!(voix_par_defaut_pour("fr").langue, "fr");
        assert_eq!(voix_par_defaut_pour("en").id, "en_US-lessac-medium");
        assert_eq!(voix_par_defaut_pour("klingon").id, catalogue::VOIX[0].id, "langue inconnue : repli sur la première voix");
    }

    #[test]
    fn l_etat_poussee_a_la_page_decrit_chaque_voix_et_le_moteur() {
        let etat = etat_json();
        let voix = etat["voix"].as_array().expect("liste de voix");
        assert_eq!(voix.len(), catalogue::toutes().count());
        for v in voix {
            for cle in ["id", "langue", "nom", "octets", "etat"] {
                assert!(v.get(cle).is_some(), "clé manquante : {cle} dans {v}");
            }
            assert!(["absent", "installe", "telechargement", "extraction", "echec"].contains(&v["etat"].as_str().unwrap()));
        }
        assert!(etat["moteur"]["etat"].is_string());
        assert_eq!(etat["octetsTelechargementDefaut"].as_u64().unwrap(), OCTETS_MOTEUR + voix_par_defaut().octets);
        assert!(etat["langues"].as_array().unwrap().len() >= 10);
    }

    #[test]
    fn les_cles_d_un_paquet_kitten_sont_reconnues_sans_toucher_au_disque() {
        let base = dossier_temp("cles-kitten");
        assert!(!installe_sur_disque(&base, "kitten-fr"));
        assert!(!installe_sur_disque(&base, "kitten-fr-juliette"));
        assert!(!installe_sur_disque(&base, CLE_ESPEAK));
        assert!(!installe_sur_disque(&base, "kitten-xx"), "une langue inconnue n'est jamais installée");
        // Un paquet complet SANS les données d'espeak n'est pas utilisable : pas « installé ».
        let dossier = dossier_kitten(&base, "fr").unwrap();
        std::fs::create_dir_all(&dossier).unwrap();
        for f in ["kitten_tts_2_nano_fr.onnx", "voices_fr.npz", "vocab.json"] {
            std::fs::write(dossier.join(f), b"x").unwrap();
        }
        assert!(!installe_sur_disque(&base, "kitten-fr"));
        std::fs::create_dir_all(dossier_espeak(&base)).unwrap();
        std::fs::write(dossier_espeak(&base).join("phontab"), b"x").unwrap();
        assert!(installe_sur_disque(&base, "kitten-fr"));
        assert!(installe_sur_disque(&base, "kitten-fr-juliette"), "tous les locuteurs de la langue");
        assert!(installe_sur_disque(&base, "kitten-fr-gabriel"));
        assert!(!installe_sur_disque(&base, "kitten-de-anna"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn les_donnees_d_espeak_sont_posees_depuis_un_zip_et_un_zip_incomplet_est_refuse() {
        let base = dossier_temp("espeak-zip");
        let source = base.join("src").join("espeak-ng-data");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("phontab"), b"x").unwrap();
        let archive = base.join("e.zip");
        let statut = Command::new(tar_de_windows()).arg("-a").arg("-cf").arg(&archive).arg("-C").arg(base.join("src")).arg("espeak-ng-data").creation_flags(CREATE_NO_WINDOW).status().expect("tar.exe");
        assert!(statut.success());
        let depliee = base.join("deplie");
        extraire_zip(&archive, &depliee).unwrap();
        poser_espeak(&depliee, &base).unwrap();
        assert!(installe_sur_disque(&base, CLE_ESPEAK));

        let vide = base.join("deplie2").join("espeak-ng-data");
        std::fs::create_dir_all(&vide).unwrap();
        let _ = std::fs::remove_dir_all(dossier_espeak(&base));
        assert!(poser_espeak(&base.join("deplie2"), &base).unwrap_err().contains("incomplètes"));
        assert!(!installe_sur_disque(&base, CLE_ESPEAK));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// DE BOUT EN BOUT, contre Hugging Face et GitHub : installe espeak + le paquet français dans un
    /// dossier jetable (le moteur installé y est copié), puis dit une phrase avec la voix installée.
    #[test]
    #[ignore = "télécharge ~27 Mo (Hugging Face, GitHub) ; demande le moteur TTS installé ; n'utilise que son dossier jetable"]
    fn essai_reel_installation_et_synthese_kitten() {
        let reel = dossier_tts().expect("dossier tts");
        let base = dossier_temp("reel-kitten");
        std::fs::create_dir_all(dossier_moteur(&base)).unwrap();
        for dll in DLL_A_GARDER {
            std::fs::copy(dossier_moteur(&reel).join(dll), dossier_moteur(&base).join(dll)).expect(dll);
        }
        installer_un(&base, CLE_ESPEAK).expect("espeak");
        installer_un(&base, "kitten-fr").expect("paquet fr");
        assert!(installe_sur_disque(&base, "kitten-fr-juliette"));
        let mut moteur = super::super::kitten_moteur::MoteurKitten::charger(&dossier_moteur(&base), &dossier_espeak(&base)).expect("moteur");
        let audio = moteur
            .synthetiser(&dossier_kitten(&base, "fr").unwrap(), "fr", "juliette", "Bonjour, vous avez reçu un nouveau message de Marie.", 1.0)
            .expect("synthèse");
        let secondes = audio.echantillons.len() as f32 / audio.hz as f32;
        println!("{secondes:.2} s d'audio");
        assert!((2.0..9.0).contains(&secondes), "{secondes}");
        drop(moteur);
        // La désinstallation retire le paquet ET les données d'espeak (plus aucun paquet).
        desinstaller_dans(&base, "kitten-fr-juliette").expect("désinstallation");
        assert!(!dossier_kitten(&base, "fr").unwrap().exists());
        assert!(!dossier_espeak(&base).exists());
        assert!(moteur_installe(&base), "le moteur reste");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn une_voix_inconnue_ne_lance_aucune_installation() {
        assert!(!lancer_voix("voix-qui-n-existe-pas"));
        assert!(!une_installation_est_en_cours());
    }

    #[test]
    fn la_taille_sur_disque_compte_tous_les_fichiers() {
        let base = dossier_temp("taille");
        std::fs::create_dir_all(base.join("a").join("b")).unwrap();
        std::fs::write(base.join("un"), vec![0u8; 100]).unwrap();
        std::fs::write(base.join("a").join("b").join("deux"), vec![0u8; 250]).unwrap();
        assert_eq!(taille_sur_disque(&base), 350);
        assert_eq!(taille_sur_disque(&base.join("absent")), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ⭐ **SUR LE VRAI RÉSEAU** — à lancer à la main :
    /// `cargo test --bins essai_reel_installation -- --ignored --nocapture`.
    /// Installe le moteur ET la voix française dans un dossier neuf (téléchargement,
    /// empreinte, extraction), puis SYNTHÉTISE avec pour prouver qu'elles marchent.
    #[test]
    #[ignore]
    fn essai_reel_installation_puis_synthese() {
        let base = dossier_temp("reel");
        std::env::set_var(super::super::tts::VARIABLE_DOSSIER, &base);
        let debut = std::time::Instant::now();
        installer_et_attendre(CLE_MOTEUR).expect("moteur");
        installer_et_attendre("fr_FR-siwis-medium").expect("voix");
        println!("installé en {:?} ; {} octets sur le disque", debut.elapsed(), taille_sur_disque(&base));
        assert_eq!(etat(CLE_MOTEUR), Etat::Installe);
        assert_eq!(etat("fr_FR-siwis-medium"), Etat::Installe);

        let mut moteur = super::super::tts_moteur::Moteur::charger(&dossier_moteur(&base)).expect("charger");
        let voix = dossier_voix(&base, "fr_FR-siwis-medium").unwrap();
        let audio = moteur.synthetiser(&voix, "L'installation fonctionne.", 1.0, 0).expect("synthèse");
        assert!(audio.echantillons.len() > 10_000);

        // Désinstallation. MESURÉ : Windows laisse RENOMMER le dossier d'un moteur dont
        // les DLL sont chargées (il n'interdit que d'en supprimer les fichiers). Le moteur
        // est donc bien désinstallé (état cohérent, plus utilisable à son ancienne place) ;
        // seuls des fichiers verrouillés restent dans `tmp\`, jusqu'à ce que le processus
        // qui les tient (ici le test, dans l'application le sous-processus) se termine.
        desinstaller("fr_FR-siwis-medium").unwrap();
        assert_eq!(etat("fr_FR-siwis-medium"), Etat::Absent);
        desinstaller(CLE_MOTEUR).unwrap();
        assert!(!moteur_installe(&base));
        assert_eq!(etat(CLE_MOTEUR), Etat::Absent);
        drop(moteur);
        let _ = std::fs::remove_dir_all(&base); // peut laisser les DLL verrouillées : sans conséquence
    }
}
