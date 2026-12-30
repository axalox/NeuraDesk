//! DÉCODER UNE VIDÉO AVEC FFMPEG, À LA VITESSE DU PROCESSEUR (l'enregistrement de `ascii_enreg`).
//!
//! libVLC lit à la cadence normale (son affichage attend la date de chaque image) : 40 s de vidéo prennent 40 s. `ffmpeg.exe`,
//! lui, décode sans horloge. Il est lancé en processus fils, redimensionne chaque image à la grille voulue et écrit du RVB brut
//! sur sa sortie ; un fil lit ces images et les passe, quatre au plus d'avance (le décodage attend le rendu).
//!
//! `ffmpeg.exe` est cherché à côté de NeuraDesk (puis dans `ffmpeg/`, puis `NEURADESK_FFMPEG`) ; absent, l'enregistrement
//! retombe sur libVLC.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::Duration;
use std::sync::Arc;

use crate::win32::ascii_video::{grille, Demande, EtatDecodeur, ImageBrute};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Images d'avance au plus entre le décodage et le rendu.
const AVANCE: usize = 4;
const FPS_MAX: f64 = 30.0;
const FPS_PAR_DEFAUT: f64 = 25.0;
/// Attente de la première image : passé ce délai (ou si ffmpeg s'arrête sans rien donner, p. ex. un codec absent de sa version
/// réduite : Theora, VP8, MPEG-2…), le fichier est laissé à libVLC.
const PREMIERE_IMAGE_MAX: Duration = Duration::from_secs(15);

/// Ce que ffmpeg dit d'une vidéo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sonde {
    pub largeur: u32,
    pub hauteur: u32,
    pub fps: f64,
    pub duree_ms: i64,
}

/// L'exécutable, s'il est là.
pub fn trouver() -> Option<PathBuf> {
    if let Some(chemin) = std::env::var_os("NEURADESK_FFMPEG").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(chemin);
    }
    let dossier = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [dossier.join("ffmpeg.exe"), dossier.join("ffmpeg").join("ffmpeg.exe")].into_iter().find(|p| p.is_file())
}

fn commande(ffmpeg: &Path) -> Command {
    let mut c = Command::new(ffmpeg);
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    c
}

/// « 00:01:02.50 » → millisecondes.
pub(crate) fn duree_en_ms(texte: &str) -> Option<i64> {
    let mut parties = texte.trim().split(':');
    let h: f64 = parties.next()?.parse().ok()?;
    let m: f64 = parties.next()?.parse().ok()?;
    let s: f64 = parties.next()?.parse().ok()?;
    Some(((h * 3600.0 + m * 60.0 + s) * 1000.0).round() as i64)
}

/// Lit le texte que `ffmpeg -i fichier` écrit sur sa sortie d'erreur (durée, taille et cadence du premier flux vidéo).
pub fn lire_la_sonde(texte: &str) -> Option<Sonde> {
    let duree_ms = texte
        .lines()
        .find_map(|l| l.trim().strip_prefix("Duration:").and_then(|r| duree_en_ms(r.split(',').next()?)))
        .unwrap_or(0);
    let ligne = texte.lines().find(|l| l.contains("Video:") && l.contains("Stream #"))?;
    let (mut taille, mut fps) = (None, None);
    for morceau in ligne.split(',').map(str::trim) {
        let premier = morceau.split_whitespace().next().unwrap_or("");
        if taille.is_none() {
            if let Some((l, h)) = premier.split_once('x') {
                if let (Ok(l), Ok(h)) = (l.parse::<u32>(), h.parse::<u32>()) {
                    taille = Some((l, h));
                }
            }
        }
        if fps.is_none() && morceau.ends_with(" fps") {
            fps = premier.parse::<f64>().ok();
        }
    }
    let (largeur, hauteur) = taille.filter(|&(l, h)| l > 0 && h > 0)?;
    let fps = fps.filter(|f| f.is_finite() && *f > 0.0).unwrap_or(FPS_PAR_DEFAUT).min(FPS_MAX);
    Some(Sonde { largeur, hauteur, fps, duree_ms })
}

fn sonder(ffmpeg: &Path, source: &Path) -> Result<Sonde, String> {
    let sortie = commande(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(source)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("ffmpeg ne se lance pas : {e}"))?;
    lire_la_sonde(&String::from_utf8_lossy(&sortie.stderr)).ok_or_else(|| "ffmpeg ne trouve pas de vidéo dans ce fichier.".to_string())
}

/// Un décodage en cours. Même interface que `ascii_video::Decodeur`.
pub struct DecodeurFfmpeg {
    enfant: Child,
    images: Receiver<Vec<u8>>,
    fin: Arc<AtomicBool>,
    erreur: Arc<AtomicBool>,
    colonnes: u32,
    lignes: u32,
    fps: f64,
    duree_ms: i64,
    lues: std::cell::Cell<u64>,
    /// La première image, lue à l'ouverture pour savoir que ffmpeg sait décoder ce fichier.
    premiere: std::cell::RefCell<Option<Vec<u8>>>,
}

impl DecodeurFfmpeg {
    pub fn ouvrir(ffmpeg: &Path, source: &Path, demande: Demande) -> Result<DecodeurFfmpeg, String> {
        let sonde = sonder(ffmpeg, source)?;
        let (colonnes, lignes) = grille(sonde.largeur, sonde.hauteur, demande);
        let mut enfant = commande(ffmpeg)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(source)
            .args(["-an", "-sn", "-vf"])
            .arg(format!("scale={colonnes}:{lignes}:flags=area"))
            .args(["-r", &format!("{}", sonde.fps), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("ffmpeg ne se lance pas : {e}"))?;
        let Some(mut sortie) = enfant.stdout.take() else {
            let _ = enfant.kill();
            return Err("ffmpeg n'a pas de sortie.".into());
        };
        let (envoi, images) = sync_channel::<Vec<u8>>(AVANCE);
        let (fin, erreur) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (fin_fil, erreur_fil) = (fin.clone(), erreur.clone());
        let taille = colonnes as usize * lignes as usize * 3;
        std::thread::Builder::new()
            .name("ascii-ffmpeg".into())
            .spawn(move || {
                let mut nombre = 0u64;
                loop {
                    let mut tampon = vec![0u8; taille];
                    if sortie.read_exact(&mut tampon).is_err() {
                        break;
                    }
                    nombre += 1;
                    if envoi.send(tampon).is_err() {
                        break;
                    }
                }
                if nombre == 0 {
                    erreur_fil.store(true, Ordering::Release);
                }
                fin_fil.store(true, Ordering::Release);
            })
            .map_err(|e| format!("fil de lecture impossible : {e}"))?;
        let premiere = match images.recv_timeout(PREMIERE_IMAGE_MAX) {
            Ok(rvb) => rvb,
            Err(_) => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                return Err("ffmpeg ne décode aucune image de ce fichier.".into());
            }
        };
        Ok(DecodeurFfmpeg {
            enfant,
            images,
            fin,
            erreur,
            colonnes,
            lignes,
            fps: sonde.fps,
            duree_ms: sonde.duree_ms,
            lues: std::cell::Cell::new(0),
            premiere: std::cell::RefCell::new(Some(premiere)),
        })
    }

    pub fn image(&self) -> Option<ImageBrute> {
        let suivante = match self.premiere.borrow_mut().take() {
            Some(rvb) => Ok(rvb),
            None => self.images.try_recv(),
        };
        match suivante {
            Ok(rvb) => {
                let n = self.lues.get();
                self.lues.set(n + 1);
                Some(ImageBrute { colonnes: self.colonnes, lignes: self.lignes, rvb, temps_ms: (n as f64 * 1000.0 / self.fps).round() as i64 })
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    pub fn etat(&self) -> EtatDecodeur {
        if !self.fin.load(Ordering::Acquire) {
            EtatDecodeur::EnCours
        } else if self.erreur.load(Ordering::Acquire) {
            EtatDecodeur::Erreur
        } else {
            EtatDecodeur::Fini
        }
    }

    pub fn duree_ms(&self) -> i64 {
        self.duree_ms
    }
}

impl Drop for DecodeurFfmpeg {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTE: &str = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:00:40.04, start: 0.000000, bitrate: 765 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 640x360 [SAR 1:1 DAR 16:9], 758 kb/s, 25 fps, 25 tbr, 12800 tbn (default)\n";

    #[test]
    fn la_sonde_lit_la_duree_la_taille_et_la_cadence() {
        let s = lire_la_sonde(TEXTE).expect("sonde");
        assert_eq!((s.largeur, s.hauteur), (640, 360));
        assert_eq!(s.fps, 25.0);
        assert_eq!(s.duree_ms, 40_040);
    }

    #[test]
    fn la_sonde_ne_prend_pas_un_nombre_de_debit_pour_la_taille_et_plafonne_la_cadence() {
        let t = "  Duration: 00:01:00.00, start: 0\n  Stream #0:0: Video: vp9, yuv420p, 1920x1080, 60 fps, 60 tbr\n";
        let s = lire_la_sonde(t).expect("sonde");
        assert_eq!((s.largeur, s.hauteur, s.fps, s.duree_ms), (1920, 1080, 30.0, 60_000));
    }

    #[test]
    fn sans_flux_video_pas_de_sonde() {
        assert!(lire_la_sonde("  Duration: 00:00:03.00\n  Stream #0:0: Audio: mp3, 44100 Hz\n").is_none());
    }
}
