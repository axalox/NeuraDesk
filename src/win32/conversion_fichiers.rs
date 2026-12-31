//! **LA CONVERSION DE FICHIERS** de l'étagère : images, son, vidéo, documents. Le nouveau fichier se pose
//! à côté de l'original, qui n'est jamais modifié, et ⛔ **rien n'est jamais remplacé** : un nom pris est
//! numéroté, et un échec ou un arrêt ne laisse aucun fichier à moitié écrit (voir `fichier_provisoire`).
//!
//! Images : la caisse `image` et `pdf_images` ; les pages d'un PDF : `pdf_pages`. Son et vidéo : le transcodeur de Windows.
//! Documents : LibreOffice, s'il est installé. Une conversion à la fois, hors du fil d'interface.
//!
//! Le transcodage est porté de `src/tools/media.rs` de `Rover1218/PixelPerch` (MIT), voir
//! `THIRD-PARTY-NOTICES.md`.

use std::fs::File;
use std::io::BufWriter;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Foundation::{AsyncActionProgressHandler, AsyncActionWithProgressCompletedHandler, AsyncStatus};
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::StorageFile;

use crate::win32::{conversion_ffmpeg, fichier_provisoire, pdf_images, pdf_pages};

const SONS: &[&str] = &["mp3", "m4a", "wav", "flac", "wma", "aac"];
const VIDEOS: &[&str] = &["mp4", "mov", "mkv", "avi", "wmv", "m4v"];
const DOCUMENTS: &[&str] = &["doc", "docx", "odt", "rtf", "txt"];
const TABLEURS: &[&str] = &["xls", "xlsx", "ods", "csv"];
const PRESENTATIONS: &[&str] = &["ppt", "pptx", "odp"];
const PDF: &[&str] = &["pdf"];
/// Ce que seul FFmpeg sait lire ou écrire.
const SONS_FFMPEG: &[&str] = &["ogg", "opus"];
const VIDEOS_FFMPEG: &[&str] = &["webm"];

/// Le format « vidéo réduite » : un MP4 de 720 lignes.
const MP4_REDUIT: &str = "720p";
/// Au-delà, LibreOffice est tenu pour bloqué.
const DELAI_DOCUMENT: Duration = Duration::from_secs(180);
const SANS_FENETRE: u32 = 0x0800_0000;
pub(super) const ARRETEE: &str = "Conversion arrêtée";
const ILLISIBLE: &str = "Ce fichier n'a pas pu être converti";

const CODEC_ABSENT: &str = "Image illisible : fichier abîmé, ou extension Windows manquante (HEIF et HEVC, ou AV1)";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Genre {
    Image,
    Pdf,
    Son,
    Video,
    Document,
    Tableur,
    Presentation,
}

fn extension(chemin: &Path) -> String {
    chemin.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn genre(chemin: &Path, ffmpeg: bool) -> Option<Genre> {
    let e = extension(chemin);
    if ffmpeg && SONS_FFMPEG.contains(&e.as_str()) {
        return Some(Genre::Son);
    }
    if ffmpeg && VIDEOS_FFMPEG.contains(&e.as_str()) {
        return Some(Genre::Video);
    }
    [
        (pdf_images::EXTENSIONS, Genre::Image),
        (PDF, Genre::Pdf),
        (SONS, Genre::Son),
        (VIDEOS, Genre::Video),
        (DOCUMENTS, Genre::Document),
        (TABLEURS, Genre::Tableur),
        (PRESENTATIONS, Genre::Presentation),
    ]
    .into_iter()
    .find(|(liste, _)| liste.contains(&e.as_str()))
    .map(|(_, g)| g)
}

/// `soffice.exe`, s'il est installé.
fn libreoffice() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|racine| PathBuf::from(racine).join(r"LibreOffice\program\soffice.exe"))
        .find(|p| p.is_file())
}

/// Ce qu'on propose pour ce fichier : jamais le format qu'il a déjà. Vide s'il n'est pas convertible.
pub fn formats(chemin: &Path) -> Vec<&'static str> {
    formats_avec(chemin, conversion_ffmpeg::chemin().is_some())
}

/// Faut-il proposer d'installer FFmpeg pour ce fichier ? Oui pour un son ou une vidéo, quand il manque.
pub fn proposer_ffmpeg(chemin: &Path) -> bool {
    proposer_ffmpeg_avec(chemin, conversion_ffmpeg::chemin().is_some())
}

fn proposer_ffmpeg_avec(chemin: &Path, ffmpeg: bool) -> bool {
    !ffmpeg && matches!(genre(chemin, true), Some(Genre::Son | Genre::Video))
}

fn formats_avec(chemin: &Path, ffmpeg: bool) -> Vec<&'static str> {
    let Some(g) = genre(chemin, ffmpeg) else { return Vec::new() };
    let tous: &[&str] = match g {
        Genre::Image => &["png", "jpg", "webp", "bmp", "pdf"],
        Genre::Pdf => &["png", "jpg"],
        Genre::Son if ffmpeg => &["mp3", "m4a", "wav", "flac", "opus"],
        Genre::Son => &["mp3", "m4a", "wav", "flac"],
        Genre::Video if ffmpeg => &["mp4", MP4_REDUIT, "webm", "mp3", "wav", "opus"],
        Genre::Video => &["mp4", MP4_REDUIT, "mp3", "wav"],
        _ if libreoffice().is_none() => &[],
        Genre::Document => &["pdf", "docx", "odt", "txt"],
        Genre::Tableur => &["pdf", "xlsx", "ods", "csv"],
        Genre::Presentation => &["pdf", "pptx", "odp"],
    };
    let actuel = match extension(chemin) {
        e if e == "jpeg" => "jpg".to_string(),
        e => e,
    };
    tous.iter().copied().filter(|f| *f != actuel).collect()
}

fn est_arretee(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) { Err(ARRETEE.to_string()) } else { Ok(()) }
}

/// Convertit `source` au `format` et rend le chemin du fichier créé. Bloquant.
fn convertir(source: &Path, format: &str, stop: &AtomicBool, avancer: &dyn Fn(f32)) -> Result<PathBuf, String> {
    if !formats(source).contains(&format) {
        return Err("Ce format n'est pas proposé pour ce fichier".to_string());
    }
    let g = genre(source, conversion_ffmpeg::chemin().is_some()).ok_or(ILLISIBLE)?;
    let dossier = source.parent().ok_or(ILLISIBLE)?;
    let tige = source.file_stem().ok_or(ILLISIBLE)?.to_string_lossy().into_owned();
    // Les pages d'un PDF donnent un fichier ou un dossier : `pdf_pages` nomme et publie lui-même.
    if g == Genre::Pdf {
        return pdf_pages::exporter(source, dossier, &tige, format, stop, avancer);
    }
    let (base, ext) = if format == MP4_REDUIT { (format!("{tige} {MP4_REDUIT}"), "mp4") } else { (tige, format) };
    let voulu = fichier_provisoire::nom_libre(dossier, &base, ext);
    // Le PDF d'images s'écrit et se publie lui-même.
    if g == Genre::Image && format == "pdf" {
        let (illisibles, pose) = pdf_images::exporter_fichiers(&[source.to_path_buf()], &voulu, &base)?;
        return if illisibles == 0 { Ok(pose) } else { Err(ILLISIBLE.to_string()) };
    }
    let provisoire = fichier_provisoire::a_cote_de(&voulu);
    let fait = match g {
        Genre::Image => image(source, &provisoire, format),
        Genre::Son | Genre::Video => media(source, &provisoire, format, stop, avancer),
        _ => document(source, &provisoire, format, stop),
    }
    .and_then(|()| est_arretee(stop))
    .and_then(|()| {
        fichier_provisoire::publier_sans_ecraser(&provisoire, &voulu, &base).map_err(|_| "Impossible d'écrire dans ce dossier".to_string())
    });
    if fait.is_err() {
        let _ = std::fs::remove_file(&provisoire);
    }
    fait
}

fn image(source: &Path, vers: &Path, format: &str) -> Result<(), String> {
    let dire = |e: image::ImageError| {
        crate::diag!("[conversion] {} : {e}", source.display());
        ILLISIBLE.to_string()
    };
    let droite = pdf_images::ouvrir_droite(source).map_err(|e| {
        let illisible = dire(e);
        if pdf_images::demande_un_codec(source) { CODEC_ABSENT.to_string() } else { illisible }
    })?;
    let (l, h) = (droite.width(), droite.height());
    let (format, sans_transparence) = match format {
        "jpg" => (image::ImageFormat::Jpeg, true),
        "bmp" => (image::ImageFormat::Bmp, true),
        "webp" => (image::ImageFormat::WebP, false),
        _ => (image::ImageFormat::Png, false),
    };
    let donnees = if sans_transparence {
        // Posée sur du blanc : sinon le transparent sortirait noir.
        let rgb = image::RgbImage::from_raw(l, h, pdf_images::sur_blanc(droite.as_raw())).ok_or(ILLISIBLE)?;
        image::DynamicImage::ImageRgb8(rgb)
    } else {
        image::DynamicImage::ImageRgba8(droite)
    };
    let mut sortie = BufWriter::new(File::create(vers).map_err(|_| "Impossible d'écrire dans ce dossier".to_string())?);
    donnees.write_to(&mut sortie, format).map_err(dire)?;
    std::io::Write::flush(&mut sortie).map_err(|_| "Impossible d'écrire dans ce dossier".to_string())
}

fn profil(format: &str) -> windows::core::Result<MediaEncodingProfile> {
    match format {
        "mp3" => MediaEncodingProfile::CreateMp3(AudioEncodingQuality::High),
        "m4a" => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High),
        "flac" => MediaEncodingProfile::CreateFlac(AudioEncodingQuality::High),
        "mp4" => MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto),
        MP4_REDUIT => MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD720p),
        _ => MediaEncodingProfile::CreateWav(AudioEncodingQuality::High),
    }
}

/// La taille d'un film dont le petit côté fait 720 au plus, sans déformer ni agrandir. Les encodeurs
/// veulent des nombres pairs.
fn taille_reduite(l: u32, h: u32) -> (u32, u32) {
    let k = (720.0 / f64::from(l.min(h).max(1))).min(1.0);
    let pair = |v: u32| ((f64::from(v) * k / 2.0).round() as u32 * 2).max(2);
    (pair(l), pair(h))
}

fn media(source: &Path, vers: &Path, format: &str, stop: &AtomicBool, avancer: &dyn Fn(f32)) -> Result<(), String> {
    let par_ffmpeg = || conversion_ffmpeg::convertir(source, vers, format, stop, avancer);
    let e = extension(source);
    if matches!(format, "opus" | "webm") || SONS_FFMPEG.contains(&e.as_str()) || VIDEOS_FFMPEG.contains(&e.as_str()) {
        return par_ffmpeg();
    }
    // Windows d'abord (matériel, rien à installer) ; FFmpeg quand il n'y arrive pas.
    let fait = transcoder(source, vers, format, stop, avancer).unwrap_or_else(|e| {
        crate::diag!("[conversion] {} : {e}", source.display());
        Err(ILLISIBLE.to_string())
    });
    match fait {
        Err(raison) if raison != ARRETEE && conversion_ffmpeg::chemin().is_some() => par_ffmpeg(),
        autre => autre,
    }
}

fn transcoder(
    source: &Path,
    vers: &Path,
    format: &str,
    stop: &AtomicBool,
    avancer: &dyn Fn(f32),
) -> windows::core::Result<Result<(), String>> {
    File::create(vers)?;
    let entree = StorageFile::GetFileFromPathAsync(&HSTRING::from(source))?.join()?;
    let sortie = StorageFile::GetFileFromPathAsync(&HSTRING::from(vers))?.join()?;
    let profil = profil(format)?;
    if format == MP4_REDUIT {
        // Le profil 720p impose 1280×720 : un film debout ou large serait bordé de noir.
        let image = MediaEncodingProfile::CreateFromFileAsync(&entree)?.join()?.Video()?;
        let (l, h) = (image.Width()?, image.Height()?);
        if l > 0 && h > 0 {
            let (nl, nh) = taille_reduite(l, h);
            profil.Video()?.SetWidth(nl)?;
            profil.Video()?.SetHeight(nh)?;
        }
    }
    let pret = MediaTranscoder::new()?.PrepareFileTranscodeAsync(&entree, &sortie, &profil)?.join()?;
    if !pret.CanTranscode()? {
        return Ok(Err("Windows ne sait pas convertir ce format".to_string()));
    }
    let travail = pret.TranscodeAsync()?;
    enum Nouvelle {
        Part(f64),
        Fin(AsyncStatus),
    }
    let (dire, ecouter) = channel();
    let fin = dire.clone();
    travail.SetProgress(&AsyncActionProgressHandler::<f64>::new(move |_, p| {
        let _ = dire.send(Nouvelle::Part(p));
        Ok(())
    }))?;
    travail.SetCompleted(&AsyncActionWithProgressCompletedHandler::new(move |_, s| {
        let _ = fin.send(Nouvelle::Fin(s));
        Ok(())
    }))?;
    let mut arret_demande = false;
    loop {
        match ecouter.recv_timeout(Duration::from_millis(100)) {
            Ok(Nouvelle::Part(p)) => avancer((p / 100.0).clamp(0.0, 1.0) as f32),
            Ok(Nouvelle::Fin(AsyncStatus::Completed)) => return Ok(Ok(())),
            Ok(Nouvelle::Fin(_)) | Err(RecvTimeoutError::Disconnected) => {
                return Ok(Err(if arret_demande { ARRETEE } else { ILLISIBLE }.to_string()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !arret_demande && stop.load(Ordering::Relaxed) {
            arret_demande = true;
            travail.Cancel()?;
        }
    }
}

/// Le filtre de LibreOffice pour un format.
fn filtre(format: &str) -> &str {
    match format {
        "txt" => "txt:Text (encoded):UTF8",
        "csv" => "csv:Text - txt - csv (StarCalc):44,34,76",
        autre => autre,
    }
}

fn document(source: &Path, vers: &Path, format: &str, stop: &AtomicBool) -> Result<(), String> {
    let soffice = libreoffice().ok_or("LibreOffice est introuvable")?;
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let travail = std::env::temp_dir().join(format!("neuradesk-conv-{}-{}", std::process::id(), NUMERO.fetch_add(1, Ordering::Relaxed)));
    let fait = lancer_libreoffice(&soffice, &travail, source, format, stop).and_then(|produit| {
        std::fs::copy(produit, vers).map(|_| ()).map_err(|_| "Impossible d'écrire dans ce dossier".to_string())
    });
    let _ = std::fs::remove_dir_all(&travail);
    fait
}

/// Convertit dans `travail`, avec un profil à part : un LibreOffice ouvert par l'utilisateur n'est pas dérangé.
fn lancer_libreoffice(soffice: &Path, travail: &Path, source: &Path, format: &str, stop: &AtomicBool) -> Result<PathBuf, String> {
    let sortie = travail.join("sortie");
    std::fs::create_dir_all(&sortie).map_err(|_| ILLISIBLE.to_string())?;
    let profil = travail.join("profil").to_string_lossy().replace('\\', "/").replace(' ', "%20");
    let mut enfant = Command::new(soffice)
        .arg(format!("-env:UserInstallation=file:///{profil}"))
        .args(["--headless", "--norestore", "--convert-to", filtre(format), "--outdir"])
        .arg(&sortie)
        .arg(source)
        .creation_flags(SANS_FENETRE)
        .spawn()
        .map_err(|_| "LibreOffice n'a pas démarré".to_string())?;
    let debut = Instant::now();
    while enfant.try_wait().map_err(|_| ILLISIBLE.to_string())?.is_none() {
        if stop.load(Ordering::Relaxed) || debut.elapsed() > DELAI_DOCUMENT {
            // `soffice.exe` lance `soffice.bin` : c'est tout NOTRE arbre qu'il faut arrêter.
            let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &enfant.id().to_string()]).creation_flags(SANS_FENETRE).status();
            let _ = enfant.wait();
            return Err(if stop.load(Ordering::Relaxed) { ARRETEE } else { ILLISIBLE }.to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // LibreOffice rend 0 même quand il échoue : seul le fichier fait foi.
    std::fs::read_dir(&sortie)
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path()).find(|p| extension(p) == format))
        .ok_or_else(|| ILLISIBLE.to_string())
}

// ───────────────────────────── la tâche de fond ─────────────────────────────

/// Où en est la conversion en cours.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnCours {
    pub nom: String,
    /// `None` quand l'outil ne dit pas son avancement (images, documents).
    pub pourcent: Option<u8>,
}

static EN_COURS: Mutex<Option<EnCours>> = Mutex::new(None);
static RESULTAT: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);
static ARRET: AtomicBool = AtomicBool::new(false);

fn en_cours_mut() -> std::sync::MutexGuard<'static, Option<EnCours>> {
    EN_COURS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn en_cours() -> Option<EnCours> {
    en_cours_mut().clone()
}

/// Le résultat d'une conversion finie, rendu UNE fois.
pub fn prendre_resultat() -> Option<Result<PathBuf, String>> {
    RESULTAT.lock().unwrap_or_else(|e| e.into_inner()).take()
}

pub fn annuler() {
    ARRET.store(true, Ordering::Relaxed);
}

/// Lance la conversion sur un fil à part. `false` si une autre tourne déjà.
pub fn lancer(source: PathBuf, format: String) -> bool {
    {
        let mut en_cours = en_cours_mut();
        if en_cours.is_some() {
            return false;
        }
        let nom = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
        *en_cours = Some(EnCours { nom, pourcent: None });
        ARRET.store(false, Ordering::Relaxed);
    }
    let fil = std::thread::Builder::new().name("conversion".into()).spawn(move || {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        // SAFETY : initialisation COM de ce fil, défaite à la fin.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let avancer = |part: f32| {
            if let Some(e) = en_cours_mut().as_mut() {
                e.pourcent = Some((part * 100.0) as u8);
            }
        };
        // Une panique d'un décodeur ne doit pas laisser « en cours » pour toujours.
        let fait = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convertir(&source, &format, &ARRET, &avancer)))
            .unwrap_or_else(|_| Err(ILLISIBLE.to_string()));
        *RESULTAT.lock().unwrap_or_else(|e| e.into_inner()) = Some(fait);
        *en_cours_mut() = None;
        if com.is_ok() {
            // SAFETY : répond à l'initialisation réussie ci-dessus.
            unsafe { CoUninitialize() };
        }
    });
    if fil.is_err() {
        *en_cours_mut() = None;
        return false;
    }
    true
}

#[cfg(test)]
#[path = "conversion_fichiers_tests.rs"]
mod tests;
