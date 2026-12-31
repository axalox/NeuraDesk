//! **FFMPEG EN RENFORT** de la conversion de son et de vidéo, **s'il est installé** (l'étagère propose de l'installer par winget) :
//! il lit ce que Windows ne sait pas lire et ajoute Opus et WebM. Programme séparé, lancé en processus fils ;
//! `vers` est le fichier provisoire de `conversion_fichiers`, qui publie et nettoie.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

use crate::win32::ascii_ffmpeg::{duree_en_ms, trouver};
use crate::win32::conversion_fichiers::ARRETEE;

const SANS_FENETRE: u32 = 0x0800_0000;
/// Les conteneurs des extensions que l'étagère propose, aucun qui renvoie à un autre fichier.
const FORMATS_LUS: &str = "mov,matroska,avi,asf,mp3,wav,flac,aac,ogg";
const ECHEC: &str = "FFmpeg n'a pas pu convertir ce fichier";

/// `ffmpeg.exe` : celui qu'on pose à côté de NeuraDesk, sinon le premier du `PATH`. Seul un succès est
/// retenu ; absent, on recherche à nouveau (au plus toutes les 5 s) : un FFmpeg installé pendant que
/// NeuraDesk tourne sert sans relancer.
pub fn chemin() -> Option<&'static Path> {
    static TROUVE: OnceLock<PathBuf> = OnceLock::new();
    static CHERCHE: Mutex<Option<Instant>> = Mutex::new(None);
    if let Some(trouve) = TROUVE.get() {
        return Some(trouve);
    }
    let mut cherche = CHERCHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if cherche.is_some_and(|i| i.elapsed() < Duration::from_secs(5)) {
        return None;
    }
    *cherche = Some(Instant::now());
    // Le `PATH` du processus date du lancement : celui du registre voit ce qui a été installé depuis.
    let trouve = trouver()
        .or_else(|| dans_le_path(&std::env::var_os("PATH")?))
        .or_else(|| dans_le_path(&path_du_registre(HKEY_CURRENT_USER, w!("Environment"))?))
        .or_else(|| {
            let cle = w!(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
            dans_le_path(&path_du_registre(HKEY_LOCAL_MACHINE, cle)?)
        })?;
    Some(TROUVE.get_or_init(|| trouve))
}

/// Le premier `ffmpeg.exe` d'une liste de dossiers à la forme du `PATH`.
fn dans_le_path(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        // Un dossier relatif (« . ») désignerait un programme posé n'importe où.
        .filter(|d| d.is_absolute())
        .map(|d| d.join("ffmpeg.exe"))
        .find(|p| p.is_file())
}

/// La valeur `Path` d'une clé, ses `%VAR%` développées par Windows.
fn path_du_registre(racine: HKEY, cle: PCWSTR) -> Option<OsString> {
    let mut tampon = vec![0u16; 32_768];
    let mut octets = (tampon.len() * 2) as u32;
    // SAFETY : `tampon` fait `octets` octets et vit pendant l'appel.
    let r = unsafe {
        RegGetValueW(racine, cle, w!("Path"), RRF_RT_REG_SZ, None, Some(tampon.as_mut_ptr().cast()), Some(&mut octets))
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let fin = tampon.iter().position(|c| *c == 0).unwrap_or(tampon.len());
    Some(OsString::from_wide(&tampon[..fin]))
}

/// Les réglages de sortie d'un format.
fn reglages(format: &str) -> &'static [&'static str] {
    // H.264 en 4:2:0 veut des côtés pairs.
    const PAIRS: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    // Le petit côté à 720 au plus, sans agrandir.
    const REDUIT: &str = "scale='if(gt(iw,ih),-2,trunc(min(720,iw)/2)*2)':'if(gt(iw,ih),trunc(min(720,ih)/2)*2,-2)'";
    match format {
        "mp3" => &["-vn", "-c:a", "libmp3lame", "-q:a", "2", "-f", "mp3"],
        "m4a" => &["-vn", "-c:a", "aac", "-b:a", "192k", "-f", "ipod"],
        "flac" => &["-vn", "-c:a", "flac", "-f", "flac"],
        // `-ac 2` : libopus refuse la disposition « 5.1(side) » des films.
        "opus" => &["-vn", "-ac", "2", "-c:a", "libopus", "-b:a", "128k", "-f", "opus"],
        "webm" => &["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-ac", "2", "-c:a", "libopus", "-f", "webm"],
        "mp4" => &["-vf", PAIRS, "-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mp4"],
        "720p" => &["-vf", REDUIT, "-c:v", "libx264", "-crf", "23", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mp4"],
        _ => &["-vn", "-f", "wav"],
    }
}

/// Ce que dit une ligne de FFmpeg : la durée totale (en-tête) ou le temps écrit (`-progress`), en ms.
fn duree_ou_temps(ligne: &str) -> (Option<i64>, Option<i64>) {
    let duree = ligne.trim_start().strip_prefix("Duration: ").and_then(|r| duree_en_ms(r.split(',').next()?));
    let temps = ligne.strip_prefix("out_time=").and_then(duree_en_ms);
    (duree, temps)
}

/// Convertit `source` dans `vers`. Bloquant.
pub fn convertir(source: &Path, vers: &Path, format: &str, stop: &AtomicBool, avancer: &dyn Fn(f32)) -> Result<(), String> {
    let ffmpeg = chemin().ok_or("FFmpeg est introuvable")?;
    let mut entree = std::ffi::OsString::from("file:");
    entree.push(source);
    let mut sortie = std::ffi::OsString::from("file:");
    sortie.push(vers);
    let mut enfant = Command::new(ffmpeg)
        .args(["-nostdin", "-hide_banner", "-nostats", "-progress", "pipe:2"])
        // ⛔ Un fichier piégé (liste de lecture nommée .mp4) ne doit rien aller chercher sur le réseau.
        .args(["-protocol_whitelist", "file,crypto,data"])
        // ⛔ Ni DASH, ni HLS, ni « concat » : eux font lire d'AUTRES fichiers (ou un partage réseau).
        .args(["-format_whitelist", FORMATS_LUS, "-i"])
        .arg(entree)
        .args(reglages(format))
        .arg("-y")
        .arg(sortie)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(SANS_FENETRE)
        .spawn()
        .map_err(|_| "FFmpeg n'a pas démarré".to_string())?;
    // Un fil vide le tube sans arrêt, sinon FFmpeg se bloquerait ; il se termine avec le processus.
    let (dire, ecouter) = channel();
    if let Some(erreurs) = enfant.stderr.take() {
        std::thread::spawn(move || {
            for octets in BufReader::new(erreurs).split(b'\n').map_while(Result::ok) {
                let _ = dire.send(String::from_utf8_lossy(&octets).trim_end().to_string());
            }
        });
    }
    let mut total = None;
    let mut derniere = String::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = enfant.kill();
            let _ = enfant.wait();
            return Err(ARRETEE.to_string());
        }
        match ecouter.recv_timeout(Duration::from_millis(100)) {
            Ok(ligne) => {
                let (duree, temps) = duree_ou_temps(&ligne);
                total = total.or(duree);
                if let (Some(t), Some(d)) = (temps, total.filter(|d| *d > 0)) {
                    avancer((t as f32 / d as f32).clamp(0.0, 1.0));
                }
                derniere = ligne;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let fini = enfant.wait().map_err(|_| ECHEC.to_string())?;
    if fini.success() {
        Ok(())
    } else {
        crate::diag!("[conversion] ffmpeg {fini} sur {} : {derniere}", source.display());
        Err(ECHEC.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::duree_ou_temps;

    #[test]
    fn la_duree_et_le_temps_ecrit_sont_lus() {
        assert_eq!(duree_ou_temps("  Duration: 00:01:00.50, start: 0.0, bitrate: 1 kb/s"), (Some(60_500), None));
        assert_eq!(duree_ou_temps("out_time=00:00:30.250000"), (None, Some(30_250)));
        assert_eq!(duree_ou_temps("frame=12"), (None, None));
    }
}
