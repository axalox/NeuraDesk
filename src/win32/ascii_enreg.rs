//! L'ENREGISTREMENT DE LA VIDÉO EN CARACTÈRES, DANS UN FIL À PART (« fermer le dash empêche l'enregistrement » : plus maintenant).
//!
//! Un fil de travail fait tout, sans aucun panneau :
//! 1. ffmpeg décode le fichier plus vite que le temps réel (`ascii_ffmpeg`) ; à défaut, libVLC (un `Decodeur` à lui, indépendant
//!    de la lecture du panneau, à la cadence normale) ;
//! 2. chaque image devient des caractères (`ascii_rendu::convertir`, le port de `ascii_conv.js`) puis des pixels ;
//! 3. l'encodeur H.264 de Windows écrit un MP4 (`ascii_mf`) ;
//! 4. pour un `.ogv`, VLC recode ce MP4 (`ascii_video::convertir`).
//!
//! Le panneau n'est qu'un témoin : il relit l'avancement (`avancement`) à chaque image s'il est ouvert ; fermé, la fin est annoncée
//! par un bandeau. Avec libVLC la prise dure ce que dure la vidéo ; `annuler` l'arrête.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::win32::ascii_ffmpeg::DecodeurFfmpeg;
use crate::win32::ascii_mf::Encodeur;
use crate::win32::ascii_rendu::{self, Atlas, RATIO_CELLULE};
use crate::win32::ascii_video::{Decodeur, Demande, EtatDecodeur, ImageBrute};
use crate::win32::cef_ascii::Reglages;

/// Largeur maximale de la vidéo : au-delà, la hauteur des caractères diminue (l'encodeur de Windows plafonne vers 4096).
const LARGEUR_MAX: u32 = 2560;
/// Largeur visée quand les réglages donneraient une image trop petite pour être lue.
const LARGEUR_CIBLE: u32 = 1280;
const HAUTEUR_CELLULE_MIN: u32 = 6;
const HAUTEUR_CELLULE_MAX: u32 = 16;
/// Sans nouvelle image pendant ce temps, la lecture est tenue pour morte.
const SILENCE_MAX: Duration = Duration::from_secs(12);

pub struct Travail {
    pub source: PathBuf,
    pub destination: PathBuf,
    /// `mp4` ou `ogv`.
    pub format: String,
    pub reglages: Reglages,
    /// Le nombre de colonnes que le panneau montrait (l'enregistrement a la même grille que l'aperçu).
    pub colonnes: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Evenement {
    Fini(String),
    Echec(String),
}

/// Où en est la tâche : `pourcent` de 0 à 99 pendant la prise, `-1` quand la durée n'est pas connue (la conversion en `.ogv`).
#[derive(Debug, Clone, PartialEq)]
pub struct Avancement {
    pub pourcent: i32,
    pub texte: String,
}

/// L'avancement COURANT (et non un évènement) : la page le relit à chaque ouverture, le panneau a pu être fermé entre-temps.
static AVANCEMENT: Mutex<Option<Avancement>> = Mutex::new(None);

pub fn avancement() -> Option<Avancement> {
    AVANCEMENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn avancer(pourcent: i32, texte: String) {
    *AVANCEMENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Avancement { pourcent, texte });
}

fn nom_du_fichier(chemin: &Path) -> String {
    chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

static EN_COURS: AtomicBool = AtomicBool::new(false);
static ANNULER: AtomicBool = AtomicBool::new(false);
static EVENEMENTS: Mutex<Vec<Evenement>> = Mutex::new(Vec::new());
static NUMERO: AtomicU32 = AtomicU32::new(0);

pub fn en_cours() -> bool {
    EN_COURS.load(Ordering::Acquire)
}

pub fn annuler() {
    ANNULER.store(true, Ordering::Release);
}

/// Les évènements arrivés depuis le dernier appel, du plus ancien au plus récent.
pub fn evenements() -> Vec<Evenement> {
    std::mem::take(&mut *EVENEMENTS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn dire(evenement: Evenement) {
    EVENEMENTS.lock().unwrap_or_else(|e| e.into_inner()).push(evenement);
}

/// La hauteur d'une cellule. Celle des réglages donne la grille de l'APERÇU ; la vidéo, elle, doit rester lisible : des cellules de
/// 4 × 8 px feraient une image de 400 px de large. On grossit donc jusqu'à `LARGEUR_CIBLE` (borné), puis on réduit tant que
/// `colonnes` cellules dépasseraient `LARGEUR_MAX`.
pub fn hauteur_de_cellule(taille: f64, colonnes: u32) -> u32 {
    let pour_la_cible = (f64::from(LARGEUR_CIBLE) / (f64::from(colonnes.max(1)) * RATIO_CELLULE)).ceil() as u32;
    let mut hauteur = (taille.round() as u32).max(pour_la_cible).clamp(HAUTEUR_CELLULE_MIN, HAUTEUR_CELLULE_MAX);
    let largeur = |h: u32| (f64::from(h) * RATIO_CELLULE).ceil() as u32 * colonnes;
    while hauteur > HAUTEUR_CELLULE_MIN && largeur(hauteur) > LARGEUR_MAX {
        hauteur -= 1;
    }
    hauteur
}

/// Lance l'enregistrement dans un fil. `Err` si un autre tourne déjà.
pub fn demarrer(travail: Travail) -> Result<(), String> {
    if EN_COURS.swap(true, Ordering::AcqRel) {
        return Err("Un enregistrement est déjà en cours.".into());
    }
    ANNULER.store(false, Ordering::Release);
    avancer(0, format!("Enregistrement de {} : 0 %", nom_du_fichier(&travail.destination)));
    let lance = std::thread::Builder::new().name("ascii-enregistrement".into()).spawn(move || {
        let fin = match executer(&travail) {
            Ok(()) => Evenement::Fini(format!("Enregistré : {}", travail.destination.display())),
            Err(erreur) => {
                crate::diag!("[ascii_enreg] {erreur}");
                let _ = std::fs::remove_file(&travail.destination);
                Evenement::Echec(erreur)
            }
        };
        *AVANCEMENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        dire(fin);
        EN_COURS.store(false, Ordering::Release);
    });
    if let Err(e) = lance {
        EN_COURS.store(false, Ordering::Release);
        return Err(format!("Impossible de lancer l'enregistrement : {e}"));
    }
    Ok(())
}

fn executer(travail: &Travail) -> Result<(), String> {
    let reglages = &travail.reglages;
    let (fond, encre) = ascii_rendu::couleurs_du_fond(&reglages.fond);
    let colonnes_voulues = travail.colonnes.clamp(8, 500);
    let hauteur = hauteur_de_cellule(reglages.taille, colonnes_voulues);
    let atlas = Atlas::nouveau(hauteur, &ascii_rendu::jeu(&reglages.jeu))?;
    let ratio = atlas.largeur as f32 / atlas.hauteur as f32;
    let decodeur = Source::ouvrir(&travail.source, Demande { colonnes: colonnes_voulues, ratio })?;

    let mp4 = if travail.format == "mp4" { travail.destination.clone() } else { fichier_intermediaire() };
    let nom = nom_du_fichier(&travail.destination);
    let resultat = filmer(&decodeur, &atlas, reglages, fond, encre, &mp4, &nom);
    drop(decodeur);
    let suite = resultat.and_then(|()| {
        if travail.format == "mp4" {
            return Ok(());
        }
        avancer(-1, format!("Conversion de {} en .{}…", nom_du_fichier(&travail.destination), travail.format));
        crate::win32::ascii_video::convertir(&mp4, &travail.destination, &travail.format)
    });
    if mp4 != travail.destination {
        let _ = std::fs::remove_file(&mp4);
    }
    suite
}

/// Le décodeur : ffmpeg s'il est livré et ouvre le fichier, sinon libVLC.
enum Source {
    Ffmpeg(DecodeurFfmpeg),
    Vlc(Decodeur),
}

impl Source {
    fn ouvrir(source: &Path, demande: Demande) -> Result<Source, String> {
        if let Some(ffmpeg) = crate::win32::ascii_ffmpeg::trouver() {
            match DecodeurFfmpeg::ouvrir(&ffmpeg, source, demande) {
                Ok(d) => return Ok(Source::Ffmpeg(d)),
                Err(e) => crate::diag!("[ascii_enreg] ffmpeg indisponible ({e}), libVLC prend le relais"),
            }
        }
        Decodeur::ouvrir(source, demande).map(Source::Vlc)
    }

    fn image(&self) -> Option<ImageBrute> {
        match self {
            Source::Ffmpeg(d) => d.image(),
            Source::Vlc(d) => d.image(),
        }
    }

    fn etat(&self) -> EtatDecodeur {
        match self {
            Source::Ffmpeg(d) => d.etat(),
            Source::Vlc(d) => d.etat(),
        }
    }

    fn duree_ms(&self) -> i64 {
        match self {
            Source::Ffmpeg(d) => d.duree_ms(),
            Source::Vlc(d) => d.duree_ms(),
        }
    }
}

fn fichier_intermediaire() -> PathBuf {
    std::env::temp_dir().join(format!("neuradesk-ascii-{}-{}.mp4", std::process::id(), NUMERO.fetch_add(1, Ordering::Relaxed)))
}

/// Décode `decodeur` jusqu'au bout et écrit le MP4 `mp4`.
fn filmer(decodeur: &Source, atlas: &Atlas, reglages: &Reglages, fond: [u8; 3], encre: [u8; 3], mp4: &Path, nom: &str) -> Result<(), String> {
    let mut encodeur: Option<(Encodeur, u32, u32, u32, u32)> = None; // encodeur, colonnes, lignes, largeur, hauteur
    let mut image = Vec::new();
    let (mut premiere_date, mut dernier_pourcent, mut ecrites) = (None::<i64>, 0u32, 0u32);
    let mut derniere_activite = Instant::now();
    let mut fini = false;
    loop {
        if ANNULER.load(Ordering::Acquire) {
            return Err("Enregistrement annulé.".into());
        }
        let Some(brute) = decodeur.image() else {
            if fini {
                break;
            }
            match decodeur.etat() {
                // Une dernière image a pu arriver entre l'appel d'`image` et la lecture de l'état : un tour de plus.
                EtatDecodeur::Fini => fini = true,
                EtatDecodeur::Erreur => return Err("VLC n'a pas pu lire cette vidéo.".into()),
                EtatDecodeur::EnCours => {
                    if derniere_activite.elapsed() > SILENCE_MAX {
                        return Err("La lecture de la vidéo s'est arrêtée.".into());
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
            }
            continue;
        };
        derniere_activite = Instant::now();
        let cellules = ascii_rendu::convertir(&brute.rvb, brute.colonnes, brute.lignes, reglages);
        if encodeur.is_none() {
            let (largeur, hauteur) = ascii_rendu::dimensions_video(brute.colonnes, brute.lignes, atlas);
            encodeur = Some((Encodeur::nouveau(mp4, largeur, hauteur)?, brute.colonnes, brute.lignes, largeur, hauteur));
        }
        let Some((encodeur, colonnes, lignes, largeur, hauteur)) = encodeur.as_mut() else { continue };
        if (brute.colonnes, brute.lignes) != (*colonnes, *lignes) {
            continue; // la grille ne change pas en cours de lecture ; une image d'une autre taille serait écartée
        }
        ascii_rendu::peindre(&cellules, atlas, fond, encre, *largeur, *hauteur, &mut image);
        let depart = *premiere_date.get_or_insert(brute.temps_ms);
        if encodeur.ecrire(&image, brute.temps_ms - depart)? {
            ecrites += 1;
        }
        let duree = decodeur.duree_ms();
        if duree > 0 {
            let pourcent = ((brute.temps_ms * 100) / duree).clamp(0, 99) as u32;
            if pourcent != dernier_pourcent {
                dernier_pourcent = pourcent;
                avancer(pourcent as i32, format!("Enregistrement de {nom} : {pourcent} %"));
            }
        }
    }
    let Some((encodeur, ..)) = encodeur else { return Err("Aucune image n'a pu être décodée.".into()) };
    if ecrites == 0 {
        return Err("Aucune image n'a pu être écrite.".into());
    }
    encodeur.finir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_hauteur_de_cellule_suit_les_reglages_dans_ses_bornes() {
        // 300 colonnes : 8 px donnent déjà ~1300 px de large, les réglages décident.
        assert_eq!(hauteur_de_cellule(8.0, 300), 8);
        assert_eq!(hauteur_de_cellule(32.0, 300), HAUTEUR_CELLULE_MAX.min(hauteur_de_cellule(32.0, 300)));
        assert!(hauteur_de_cellule(32.0, 300) <= HAUTEUR_CELLULE_MAX);
        assert!(hauteur_de_cellule(4.0, 500) >= HAUTEUR_CELLULE_MIN);
    }

    #[test]
    fn peu_de_colonnes_grossissent_les_caracteres_pour_une_image_lisible() {
        // 100 colonnes de 8 px = 440 px de large : trop petit, on monte jusqu'à la borne.
        assert_eq!(hauteur_de_cellule(8.0, 100), HAUTEUR_CELLULE_MAX);
        // 200 colonnes : 1280 / (200 × 0,55) = 12 px.
        assert_eq!(hauteur_de_cellule(8.0, 200), 12);
    }

    #[test]
    fn beaucoup_de_colonnes_rapetissent_les_caracteres_pour_tenir_dans_la_largeur() {
        let h = hauteur_de_cellule(16.0, 500);
        assert!(h < 16, "500 colonnes de 16 px ne tiennent pas : {h}");
        assert!(f64::from(h).mul_add(RATIO_CELLULE, 0.0).ceil() as u32 * 500 <= LARGEUR_MAX || h == HAUTEUR_CELLULE_MIN);
    }

    #[test]
    fn un_seul_enregistrement_a_la_fois() {
        // État global : ce test pose et défait le drapeau lui-même, sans lancer de fil.
        EN_COURS.store(true, Ordering::Release);
        let r = demarrer(Travail {
            source: "x.mp4".into(),
            destination: "y.mp4".into(),
            format: "mp4".into(),
            reglages: Reglages::default(),
            colonnes: 80,
        });
        EN_COURS.store(false, Ordering::Release);
        assert_eq!(r.unwrap_err(), "Un enregistrement est déjà en cours.");
    }

    /// RÉEL : VLC + GDI + Media Foundation, de bout en bout, dans un fil. Exige `C:/ndwork/shots_ascii/t_vp9.webm`.
    /// `cargo test --release -- --ignored enregistrement_reel`.
    #[test]
    #[ignore]
    fn enregistrement_reel_dans_un_fil() {
        let formats: Vec<String> = std::env::var("ND_TEST_FORMATS").map_or_else(|_| vec!["mp4".into(), "ogv".into()], |f| f.split(',').map(str::to_string).collect());
        for format in formats.iter().map(String::as_str) {
            let debut_prise = Instant::now();
            let destination = PathBuf::from(format!("C:/ndwork/shots_ascii/ascii_sortie.{format}"));
            let mut reglages = Reglages::default();
            reglages.couleur = true;
            demarrer(Travail { source: std::env::var("ND_TEST_SOURCE").unwrap_or_else(|_| "C:/ndwork/shots_ascii/t_vp9.webm".into()).into(), destination: destination.clone(), format: format.into(), reglages, colonnes: 100 })
                .unwrap();
            let debut = Instant::now();
            let mut fin = None;
            while debut.elapsed() < Duration::from_secs(60) && fin.is_none() {
                for e in evenements() {
                    if matches!(e, Evenement::Fini(_) | Evenement::Echec(_)) {
                        fin = Some(e);
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(matches!(fin, Some(Evenement::Fini(_))), "{format} : {fin:?}");
            assert!(std::fs::metadata(&destination).unwrap().len() > 5000, "{format} trop petit");
            assert!(!en_cours());
            eprintln!("DUREE_PRISE {format} : {:.1} s", debut_prise.elapsed().as_secs_f64());
        }
    }
}
