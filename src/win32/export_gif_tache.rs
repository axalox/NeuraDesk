//! **LA CONVERSION EN GIF, HORS DU FIL D'INTERFACE** — une seule à la fois,
//! annulable, avec son avancement. La fenêtre de l'enregistreur lit `etat_json`
//! à chaque image.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use crate::win32::export_gif::{self, Echec, Reglages, CADENCES, DUREES, LARGEURS};

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Repos,
    EnCours { source: PathBuf },
    Fini { source: PathBuf, gif: PathBuf, tronque: bool },
    Echec { source: PathBuf, message: String },
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Repos);
static REGLAGES: Mutex<Reglages> = Mutex::new(Reglages { largeur: 640, cadence: 10, duree: 30 });
static ANNULE: AtomicBool = AtomicBool::new(false);
static POURCENT: AtomicU32 = AtomicU32::new(0);

fn phase() -> Phase {
    PHASE.lock().map(|p| p.clone()).unwrap_or(Phase::Repos)
}

fn poser(phase: Phase) {
    if let Ok(mut p) = PHASE.lock() {
        *p = phase;
    }
}

fn reglages() -> Reglages {
    REGLAGES.lock().map(|r| *r).unwrap_or_default()
}

/// Un choix de la page ; `false` s'il n'est pas proposé.
pub fn regler(cle: &str, valeur: &str) -> bool {
    let Ok(valeur) = valeur.parse() else { return false };
    REGLAGES.lock().is_ok_and(|mut r| r.regler(cle, valeur))
}

pub fn annuler() {
    ANNULE.store(true, Ordering::SeqCst);
}

/// Lance la conversion de `source` à côté d'elle. `false` si une autre tourne.
pub fn lancer(source: &Path) -> bool {
    let Ok(mut p) = PHASE.lock() else { return false };
    if matches!(*p, Phase::EnCours { .. }) {
        return false;
    }
    *p = Phase::EnCours { source: source.to_path_buf() };
    drop(p);
    ANNULE.store(false, Ordering::SeqCst);
    POURCENT.store(0, Ordering::SeqCst);
    let (source, reglages) = (source.to_path_buf(), reglages());
    let lance = std::thread::Builder::new().name("export-gif".into()).spawn(move || poser(convertir(source, reglages)));
    if let Err(erreur) = lance {
        crate::diag!("[gif] fil impossible : {erreur}");
        poser(Phase::Repos);
        return false;
    }
    true
}

fn convertir(source: PathBuf, reglages: Reglages) -> Phase {
    let dossier = source.parent().map(Path::to_path_buf).unwrap_or_default();
    let base = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let gif = crate::win32::fichier_provisoire::nom_libre(&dossier, &base, "gif");
    let resultat = crate::win32::lecture_video_mf::Video::ouvrir(&source).map_err(Echec::Erreur).and_then(|mut video| {
        export_gif::convertir(&mut video, &gif, reglages, &ANNULE, &mut |p| POURCENT.store(p, Ordering::Relaxed))
    });
    match resultat {
        Ok(bilan) => Phase::Fini { source, gif: bilan.fichier, tronque: bilan.tronque },
        Err(Echec::Annule) => Phase::Repos,
        Err(Echec::Erreur(message)) => {
            crate::diag!("[gif] {} : {message}", source.display());
            Phase::Echec { source, message }
        }
    }
}

/// Le GIF tiré de `fichier`, s'il est prêt.
pub fn produit(fichier: &Path) -> Option<PathBuf> {
    match phase() {
        Phase::Fini { source, gif, .. } if source == fichier => Some(gif),
        _ => None,
    }
}

/// La carte « GIF » de la page, pour l'enregistrement `fichier`.
pub fn etat_json(fichier: &Path) -> serde_json::Value {
    let r = reglages();
    let (nom, detail, tronque) = match phase() {
        Phase::EnCours { .. } => ("en-cours", String::new(), false),
        Phase::Fini { source, gif, tronque } if source == fichier => {
            ("fini", gif.file_name().unwrap_or_default().to_string_lossy().into_owned(), tronque)
        }
        Phase::Echec { source, message } if source == fichier => ("echec", message, false),
        _ => ("repos", String::new(), false),
    };
    serde_json::json!({
        "phase": nom,
        "detail": detail,
        "tronque": tronque,
        // Par paliers : chaque changement reconstruit la page.
        "pourcent": POURCENT.load(Ordering::Relaxed) / 5 * 5,
        "largeur": r.largeur,
        "cadence": r.cadence,
        "duree": r.duree,
        "largeurs": LARGEURS,
        "cadences": CADENCES,
        "durees": DUREES,
    })
}
