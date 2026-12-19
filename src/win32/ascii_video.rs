//! **LE DÉCODAGE DES VIDÉOS DE L'APPLET « ASCII ART »** (voir `win32::cef_ascii`).
//!
//! ⛔ CEF n'a pas le décodeur H.264 (`canPlayType("video/mp4; codecs=avc1…")` rend `""`, la balise `<video>` lève l'erreur 4) :
//! seules les vidéos WebM s'y lisent. Tout le reste (MP4, MKV, MOV, AVI, OGV…) passe ICI par **libVLC**, déjà livrée avec
//! l'application (même DLL et mêmes plugins que `lecteur_video`), qui embarque FFmpeg.
//!
//! libVLC ne peint rien : elle remet chaque image décodée, DÉJÀ RÉDUITE à la grille de caractères, dans un tampon que nous
//! lui prêtons (`libvlc_video_set_callbacks`). La conversion en caractères reste dans la page (`ascii_conv.js`) : Rust ne lui
//! envoie que des pixels RVB, en base64, une image à la fois.
//!
//! ⚠️ **LA GRILLE EST DÉCIDÉE ICI, DANS `setup`**, parce que c'est là qu'on connaît la forme NATIVE de la vidéo : la page donne
//! le nombre de colonnes voulu et le rapport largeur/hauteur d'un caractère, Rust en tire les lignes (sans écraser l'image) et
//! plafonne le total ([`CELLULES_MAX`]).
//!
//! Les rappels de libVLC arrivent sur SES fils : ils n'écrivent que dans [`Partage`] (un tampon d'écriture qu'eux seuls
//! touchent, une copie sous `Mutex` pour le fil de l'interface). Tout le reste (créer, arrêter, relire) se fait sur le fil de
//! l'interface.

use std::cell::{RefCell, UnsafeCell};
use std::ffi::{c_char, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use windows::core::{s, HSTRING, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};

/// Au plus ce nombre de cellules par image : chacune pèse 3 octets (4 en base64) à envoyer à la page, 25 fois par seconde.
pub const CELLULES_MAX: u32 = 16_000;
const COLONNES_MIN: u32 = 8;
const COLONNES_MAX: u32 = 500;
/// `libvlc_state_t` : fin de lecture.
const ETAT_FINI: i32 = 6;
/// `libvlc_state_t` : erreur.
const ETAT_ERREUR: i32 = 7;

type Ptr = *mut c_void;
type Setup = unsafe extern "C" fn(*mut Ptr, *mut c_char, *mut u32, *mut u32, *mut u32, *mut u32) -> u32;
type Cleanup = unsafe extern "C" fn(Ptr);
type Lock = unsafe extern "C" fn(Ptr, *mut *mut c_void) -> Ptr;
type Unlock = unsafe extern "C" fn(Ptr, Ptr, *const *mut c_void);
type Display = unsafe extern "C" fn(Ptr, Ptr);

struct Api {
    media_new_path: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    media_release: unsafe extern "C" fn(Ptr),
    media_add_option: unsafe extern "C" fn(Ptr, *const c_char),
    lecteur_depuis_media: unsafe extern "C" fn(Ptr) -> Ptr,
    lecteur_release: unsafe extern "C" fn(Ptr),
    set_callbacks: unsafe extern "C" fn(Ptr, Lock, Unlock, Display, Ptr),
    set_format_callbacks: unsafe extern "C" fn(Ptr, Setup, Cleanup),
    play: unsafe extern "C" fn(Ptr) -> i32,
    set_pause: unsafe extern "C" fn(Ptr, i32),
    stop: unsafe extern "C" fn(Ptr),
    get_length: unsafe extern "C" fn(Ptr) -> i64,
    get_time: unsafe extern "C" fn(Ptr) -> i64,
    set_time: unsafe extern "C" fn(Ptr, i64),
    get_state: unsafe extern "C" fn(Ptr) -> i32,
    instance: usize,
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Api> = OnceLock::new();
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let api = charger()?;
    Ok(API.get_or_init(|| api))
}

fn charger() -> Result<Api, String> {
    let dll = crate::win32::lecteur_video::dossiers_vlc()
        .into_iter()
        .map(|d| d.join("libvlc.dll"))
        .find(|p| p.is_file())
        .ok_or_else(|| "Le décodeur vidéo (dossier « vlc » à côté de NeuraDesk) est introuvable : les vidéos MP4, MKV, MOV, AVI et OGV ne peuvent pas être lues.".to_string())?;
    let module = unsafe { LoadLibraryExW(&HSTRING::from(dll.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
        .map_err(|e| format!("libVLC ne se charge pas : {e}"))?;
    let resoudre = |nom: PCSTR| unsafe { GetProcAddress(module, nom) };
    macro_rules! fonction {
        ($nom:literal) => {
            match resoudre(s!($nom)) {
                // SAFETY : prototypes de `libvlc.h` / `libvlc_media_player.h` (libVLC 3).
                Some(f) => unsafe { std::mem::transmute_copy(&f) },
                None => return Err(format!("libVLC trop ancienne : {} manque", $nom)),
            }
        };
    }
    let nouvelle: unsafe extern "C" fn(i32, *const *const c_char) -> Ptr = fonction!("libvlc_new");
    // Aperçu muet, sans fenêtre ni titre.
    let options = [c"--no-audio", c"--quiet", c"--no-video-title-show", c"--no-snapshot-preview"];
    let arguments: Vec<*const c_char> = options.iter().map(|o| o.as_ptr()).collect();
    let instance = unsafe { nouvelle(arguments.len() as i32, arguments.as_ptr()) };
    if instance.is_null() {
        return Err("libVLC refuse de démarrer (plugins introuvables ?)".into());
    }
    Ok(Api {
        media_new_path: fonction!("libvlc_media_new_path"),
        media_release: fonction!("libvlc_media_release"),
        media_add_option: fonction!("libvlc_media_add_option"),
        lecteur_depuis_media: fonction!("libvlc_media_player_new_from_media"),
        lecteur_release: fonction!("libvlc_media_player_release"),
        set_callbacks: fonction!("libvlc_video_set_callbacks"),
        set_format_callbacks: fonction!("libvlc_video_set_format_callbacks"),
        play: fonction!("libvlc_media_player_play"),
        set_pause: fonction!("libvlc_media_player_set_pause"),
        stop: fonction!("libvlc_media_player_stop"),
        get_length: fonction!("libvlc_media_player_get_length"),
        get_time: fonction!("libvlc_media_player_get_time"),
        set_time: fonction!("libvlc_media_player_set_time"),
        get_state: fonction!("libvlc_media_player_get_state"),
        instance: instance as usize,
    })
}

/// La grille qu'on veut : `colonnes` caractères de large, un caractère mesurant `ratio` (largeur / hauteur).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demande {
    pub colonnes: u32,
    pub ratio: f32,
}

/// Les dimensions de la grille pour une vidéo de `largeur` × `hauteur` pixels : les lignes suivent la forme de l'image ET celle
/// d'un caractère ; au-delà de [`CELLULES_MAX`] les colonnes diminuent. Jamais zéro.
pub fn grille(largeur: u32, hauteur: u32, demande: Demande) -> (u32, u32) {
    let (l, h) = (largeur.max(1) as f64, hauteur.max(1) as f64);
    let ratio = if demande.ratio.is_finite() && demande.ratio > 0.05 { f64::from(demande.ratio) } else { 0.6 };
    let mut colonnes = f64::from(demande.colonnes.clamp(COLONNES_MIN, COLONNES_MAX));
    if colonnes * (colonnes * h / l * ratio) > f64::from(CELLULES_MAX) {
        colonnes = (f64::from(CELLULES_MAX) * l / (h * ratio)).sqrt().floor().max(f64::from(COLONNES_MIN));
    }
    let lignes = (colonnes * h / l * ratio).round().max(1.0);
    (colonnes as u32, lignes as u32)
}

/// Ce que partagent le fil de l'interface et ceux de libVLC.
struct Partage {
    demande: Demande,
    /// Écrit par `setup` puis par libVLC SEULEMENT (`lock` rend ce pointeur).
    ecriture: UnsafeCell<Vec<u8>>,
    /// La dernière image complète : (colonnes, lignes, octets BGRX).
    derniere: Mutex<(u32, u32, Vec<u8>)>,
    nouvelle: AtomicBool,
}

// SAFETY : `ecriture` n'est touché que par les rappels de libVLC, appelés l'un après l'autre.
unsafe impl Sync for Partage {}
unsafe impl Send for Partage {}

unsafe extern "C" fn setup(opaque: *mut Ptr, chroma: *mut c_char, largeur: *mut u32, hauteur: *mut u32, pitches: *mut u32, lignes: *mut u32) -> u32 {
    // SAFETY : `*opaque` est le `Partage` prêté par `Lecture::demarrer`, vivant tant que le lecteur existe.
    unsafe {
        let partage = &*(*opaque as *const Partage);
        let (colonnes, rangees) = grille(*largeur, *hauteur, partage.demande);
        crate::diag!("[ascii_video] vidéo {}x{} → grille {colonnes}x{rangees}", *largeur, *hauteur);
        std::ptr::copy_nonoverlapping(b"RV32".as_ptr().cast::<c_char>(), chroma, 4);
        *largeur = colonnes;
        *hauteur = rangees;
        *pitches = colonnes * 4;
        *lignes = rangees;
        *partage.ecriture.get() = vec![0u8; (colonnes * rangees * 4) as usize];
        if let Ok(mut d) = partage.derniere.lock() {
            *d = (colonnes, rangees, Vec::new());
        }
    }
    1
}

unsafe extern "C" fn cleanup(_opaque: Ptr) {}

unsafe extern "C" fn verrouiller(opaque: Ptr, planes: *mut *mut c_void) -> Ptr {
    // SAFETY : voir `setup`.
    unsafe {
        let partage = &*(opaque as *const Partage);
        *planes = (*partage.ecriture.get()).as_mut_ptr().cast();
    }
    std::ptr::null_mut()
}

unsafe extern "C" fn deverrouiller(_opaque: Ptr, _image: Ptr, _planes: *const *mut c_void) {}

unsafe extern "C" fn afficher(opaque: Ptr, _image: Ptr) {
    // SAFETY : voir `setup`.
    let partage = unsafe { &*(opaque as *const Partage) };
    let tampon = unsafe { &*partage.ecriture.get() };
    if let Ok(mut d) = partage.derniere.lock() {
        d.2.clear();
        d.2.extend_from_slice(tampon);
        partage.nouvelle.store(true, Ordering::Release);
    }
}

/// Une lecture en cours.
struct Lecture {
    api: &'static Api,
    media: Ptr,
    lecteur: Ptr,
    partage: *mut Partage,
    chemin: PathBuf,
    en_pause: bool,
}

impl Lecture {
    fn demarrer(chemin: &Path, demande: Demande, depart_ms: i64) -> Result<Lecture, String> {
        let api = api()?;
        // VLC refuse les `/` d'un chemin Windows (`media_new_path` veut des `\`).
        let chemin_c = CString::new(chemin.to_string_lossy().replace('/', "\\").as_bytes()).map_err(|_| "chemin invalide")?;
        let media = unsafe { (api.media_new_path)(api.instance as Ptr, chemin_c.as_ptr()) };
        if media.is_null() {
            return Err("VLC n'ouvre pas ce fichier".into());
        }
        let lecteur = unsafe { (api.lecteur_depuis_media)(media) };
        if lecteur.is_null() {
            unsafe { (api.media_release)(media) };
            return Err("VLC ne crée pas de lecteur".into());
        }
        let partage = Box::into_raw(Box::new(Partage {
            demande,
            ecriture: UnsafeCell::new(Vec::new()),
            derniere: Mutex::new((0, 0, Vec::new())),
            nouvelle: AtomicBool::new(false),
        }));
        unsafe {
            (api.set_callbacks)(lecteur, verrouiller, deverrouiller, afficher, partage.cast());
            (api.set_format_callbacks)(lecteur, setup, cleanup);
        }
        if unsafe { (api.play)(lecteur) } != 0 {
            let mut perdue = Lecture { api, media, lecteur, partage, chemin: chemin.to_path_buf(), en_pause: false };
            perdue.liberer();
            return Err("VLC ne démarre pas la lecture".into());
        }
        if depart_ms > 0 {
            unsafe { (api.set_time)(lecteur, depart_ms) };
        }
        Ok(Lecture { api, media, lecteur, partage, chemin: chemin.to_path_buf(), en_pause: false })
    }

    /// Arrête (bloque jusqu'à ce que les fils de libVLC soient finis : plus aucun rappel ensuite) puis libère tout.
    fn liberer(&mut self) {
        if self.lecteur.is_null() {
            return;
        }
        unsafe {
            (self.api.stop)(self.lecteur);
            (self.api.lecteur_release)(self.lecteur);
            (self.api.media_release)(self.media);
            drop(Box::from_raw(self.partage));
        }
        self.lecteur = std::ptr::null_mut();
    }
}

impl Drop for Lecture {
    fn drop(&mut self) {
        self.liberer();
    }
}

thread_local! {
    static COURANTE: RefCell<Option<Lecture>> = const { RefCell::new(None) };
    static DEMANDE: RefCell<Demande> = const { RefCell::new(Demande { colonnes: 120, ratio: 0.6 }) };
}

/// Une image prête pour la page.
#[derive(Debug, PartialEq)]
pub struct Image {
    pub colonnes: u32,
    pub lignes: u32,
    /// RVB, 3 octets par cellule, en base64.
    pub rvb_base64: String,
    pub temps_ms: i64,
    pub duree_ms: i64,
}

/// Lance (ou relance) la lecture de `chemin`.
pub fn lancer(chemin: &Path) -> Result<(), String> {
    arreter();
    let demande = DEMANDE.with(|d| *d.borrow());
    let lecture = Lecture::demarrer(chemin, demande, 0)?;
    COURANTE.with(|c| *c.borrow_mut() = Some(lecture));
    Ok(())
}

pub fn arreter() {
    COURANTE.with(|c| *c.borrow_mut() = None);
}

pub fn en_cours() -> bool {
    COURANTE.with(|c| c.borrow().is_some())
}

/// La page change de taille ou de caractères : on retient la grille voulue ; si elle a vraiment bougé, la lecture repart
/// DE LA MÊME SECONDE avec la nouvelle (libVLC ne change pas le format d'une lecture en cours).
pub fn demander_la_grille(demande: Demande) {
    let change = DEMANDE.with(|d| {
        let ancienne = *d.borrow();
        *d.borrow_mut() = demande;
        ancienne.colonnes.abs_diff(demande.colonnes) > 1 || (ancienne.ratio - demande.ratio).abs() > 0.01
    });
    if !change {
        return;
    }
    let reprise = COURANTE.with(|c| c.borrow().as_ref().map(|l| (l.chemin.clone(), unsafe { (l.api.get_time)(l.lecteur) }, l.en_pause)));
    let Some((chemin, temps, pause)) = reprise else { return };
    arreter();
    match Lecture::demarrer(&chemin, demande, temps) {
        Ok(mut l) => {
            if pause {
                unsafe { (l.api.set_pause)(l.lecteur, 1) };
                l.en_pause = true;
            }
            COURANTE.with(|c| *c.borrow_mut() = Some(l));
        }
        Err(e) => crate::diag!("[ascii_video] relance impossible : {e}"),
    }
}

pub fn basculer_pause() {
    COURANTE.with(|c| {
        if let Some(l) = c.borrow_mut().as_mut() {
            l.en_pause = !l.en_pause;
            unsafe { (l.api.set_pause)(l.lecteur, i32::from(l.en_pause)) };
        }
    });
}

pub fn en_pause() -> bool {
    COURANTE.with(|c| c.borrow().as_ref().is_some_and(|l| l.en_pause))
}

/// Saute à `millieme` / 1000 de la durée.
pub fn aller_a(millieme: i64) {
    COURANTE.with(|c| {
        if let Some(l) = c.borrow().as_ref() {
            let duree = unsafe { (l.api.get_length)(l.lecteur) };
            if duree > 0 {
                unsafe { (l.api.set_time)(l.lecteur, duree * millieme.clamp(0, 1000) / 1000) };
            }
        }
    });
}

/// Octets BGRX (`RV32`) → RVB.
pub fn bgrx_vers_rvb(bgrx: &[u8]) -> Vec<u8> {
    let mut rvb = Vec::with_capacity(bgrx.len() / 4 * 3);
    for pixel in bgrx.chunks_exact(4) {
        rvb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    rvb
}

/// La prochaine image si libVLC en a posé une depuis le dernier appel ; relance la vidéo à sa fin (lecture en boucle).
pub fn prochaine_image() -> Option<Image> {
    COURANTE.with(|c| {
        let courante = c.borrow();
        let l = courante.as_ref()?;
        if unsafe { (l.api.get_state)(l.lecteur) } == ETAT_FINI {
            // Un état « fini » est lu sur le fil de l'interface : on relance sans toucher au tampon.
            unsafe {
                (l.api.stop)(l.lecteur);
                (l.api.play)(l.lecteur);
            }
        }
        let brute = l.image_brute()?;
        Some(Image {
            colonnes: brute.colonnes,
            lignes: brute.lignes,
            rvb_base64: BASE64.encode(brute.rvb),
            temps_ms: brute.temps_ms,
            duree_ms: unsafe { (l.api.get_length)(l.lecteur) },
        })
    })
}

/// Une image décodée, en RVB brut.
pub struct ImageBrute {
    pub colonnes: u32,
    pub lignes: u32,
    pub rvb: Vec<u8>,
    pub temps_ms: i64,
}

impl Lecture {
    /// L'image que libVLC vient de poser, si elle est nouvelle depuis le dernier appel.
    fn image_brute(&self) -> Option<ImageBrute> {
        let partage = unsafe { &*self.partage };
        if !partage.nouvelle.swap(false, Ordering::Acquire) {
            return None;
        }
        let d = partage.derniere.lock().ok()?;
        let (colonnes, lignes) = (d.0, d.1);
        if d.2.len() != (colonnes * lignes * 4) as usize || colonnes == 0 {
            return None;
        }
        let rvb = bgrx_vers_rvb(&d.2);
        drop(d);
        Some(ImageBrute { colonnes, lignes, rvb, temps_ms: unsafe { (self.api.get_time)(self.lecteur) } })
    }
}

/// Où en est un décodeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EtatDecodeur {
    EnCours,
    Fini,
    Erreur,
}

/// UNE LECTURE POUR UN FIL DE TRAVAIL (l'enregistrement hors panneau, voir `win32::ascii_enreg`) : indépendante de celle du
/// panneau (`COURANTE`), créée, lue et détruite par le MÊME fil. Muette, sans boucle : elle s'arrête à la fin.
pub struct Decodeur(Lecture);

impl Decodeur {
    pub fn ouvrir(chemin: &Path, demande: Demande) -> Result<Decodeur, String> {
        Lecture::demarrer(chemin, demande, 0).map(Decodeur)
    }

    pub fn image(&self) -> Option<ImageBrute> {
        self.0.image_brute()
    }

    pub fn etat(&self) -> EtatDecodeur {
        match unsafe { (self.0.api.get_state)(self.0.lecteur) } {
            ETAT_FINI => EtatDecodeur::Fini,
            ETAT_ERREUR => EtatDecodeur::Erreur,
            _ => EtatDecodeur::EnCours,
        }
    }

    pub fn duree_ms(&self) -> i64 {
        unsafe { (self.0.api.get_length)(self.0.lecteur) }
    }
}

/// Les formats que VLC sait écrire à partir du MP4 de l'enregistreur : `(mux, codec vidéo)`.
fn encodage(format: &str) -> Option<(&'static str, &'static str)> {
    match format {
        "mp4" => Some(("mp4", "h264")),
        "ogv" => Some(("ogg", "theo")),
        _ => None,
    }
}

/// L'option `:sout=…` qui recode la vidéo (sans son : la page n'en a pas) vers `destination`. Chemin entre apostrophes, `/`
/// partout : VLC lit `\` comme un échappement.
pub fn option_de_conversion(format: &str, destination: &Path) -> Option<String> {
    let (mux, codec) = encodage(format)?;
    let chemin = destination.to_string_lossy().replace('\\', "/");
    if chemin.contains('\'') {
        return None;
    }
    Some(format!(":sout=#transcode{{vcodec={codec},vb=4000,fps=25,acodec=none}}:std{{access=file,mux={mux},dst='{chemin}'}}"))
}

/// Recode `source` en `destination` (MP4 → WebM ou OGV) : BLOQUANT, à appeler depuis un fil de travail.
pub fn convertir(source: &Path, destination: &Path, format: &str) -> Result<(), String> {
    let option = option_de_conversion(format, destination).ok_or("format ou chemin refusé")?;
    let api = api()?;
    let chemin = CString::new(source.to_string_lossy().replace('/', "\\").as_bytes()).map_err(|_| "chemin invalide")?;
    let option = CString::new(option).map_err(|_| "option invalide")?;
    let _ = std::fs::remove_file(destination);
    unsafe {
        let media = (api.media_new_path)(api.instance as Ptr, chemin.as_ptr());
        if media.is_null() {
            return Err("VLC refuse la source".into());
        }
        (api.media_add_option)(media, option.as_ptr());
        let lecteur = (api.lecteur_depuis_media)(media);
        if lecteur.is_null() {
            (api.media_release)(media);
            return Err("lecteur de conversion introuvable".into());
        }
        let mut resultat = if (api.play)(lecteur) == 0 { Ok(()) } else { Err("VLC ne démarre pas la conversion".to_string()) };
        let debut = std::time::Instant::now();
        while resultat.is_ok() {
            match (api.get_state)(lecteur) {
                ETAT_FINI => break,
                7 => resultat = Err("VLC a signalé une erreur".into()),
                _ if debut.elapsed() > std::time::Duration::from_secs(600) => resultat = Err("délai dépassé".into()),
                _ => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
        // `stop` attend la fermeture du fichier de sortie : sans lui le MP4 n'a pas son index.
        (api.stop)(lecteur);
        (api.lecteur_release)(lecteur);
        (api.media_release)(media);
        resultat?;
    }
    match std::fs::metadata(destination) {
        Ok(m) if m.len() > 0 => Ok(()),
        _ => Err("fichier de sortie vide".into()),
    }
}

#[cfg(test)]
mod tests {
    /// Réel : exige VLC et `C:/ndwork/shots_ascii/t_vp9.webm`. `cargo test --release -- --ignored conversion_reelle`.
    #[test]
    #[ignore]
    fn conversion_reelle_webm_vers_mp4_et_ogv() {
        let source = Path::new("C:/ndwork/shots_ascii/t_vp9.webm");
        for (format, entete_a, decalage) in [("mp4", b"ftyp".as_slice(), 4usize), ("ogv", b"OggS".as_slice(), 0)] {
            let sortie = std::env::temp_dir().join(format!("nd-test-conv.{format}"));
            convertir(source, &sortie, format).unwrap();
            let octets = std::fs::read(&sortie).unwrap();
            assert!(octets.len() > 1000, "{format} trop petit : {}", octets.len());
            assert_eq!(&octets[decalage..decalage + 4], entete_a, "{format} : mauvais en-tête");
            std::fs::copy(&sortie, format!("C:/ndwork/shots_ascii/sortie.{format}")).unwrap();
            let _ = std::fs::remove_file(&sortie);
        }
    }

    #[test]
    fn la_conversion_vise_le_bon_conteneur() {
        let mp4 = option_de_conversion("mp4", Path::new(r"C:\Users\a b\clip.mp4")).unwrap();
        assert!(mp4.contains("vcodec=h264") && mp4.contains("mux=mp4") && mp4.contains("dst='C:/Users/a b/clip.mp4'"));
        let ogv = option_de_conversion("ogv", Path::new("x.ogv")).unwrap();
        assert!(ogv.contains("vcodec=theo") && ogv.contains("mux=ogg"));
        // ⛔ Le VLC fourni n'a NI encodeur VP8 NI multiplexeur WebM (mesuré le 2026-12-19) : pas de .webm.
        assert_eq!(option_de_conversion("webm", Path::new("x.webm")), None);
        assert_eq!(option_de_conversion("mp4", Path::new("l'ete.mp4")), None);
    }

    use super::*;

    fn demande(colonnes: u32, ratio: f32) -> Demande {
        Demande { colonnes, ratio }
    }

    #[test]
    fn les_lignes_suivent_la_forme_de_l_image_et_du_caractere() {
        // 16:9, un caractère deux fois plus haut que large : 160 colonnes → 160 × 9/16 × 0,5 = 45 lignes.
        assert_eq!(grille(1920, 1080, demande(160, 0.5)), (160, 45));
        // Une image carrée n'est pas écrasée : 100 colonnes de 0,5 → 50 lignes.
        assert_eq!(grille(500, 500, demande(100, 0.5)), (100, 50));
    }

    #[test]
    fn la_grille_ne_depasse_jamais_le_plafond_de_cellules() {
        for (l, h) in [(1920, 1080), (1080, 1920), (3840, 2160), (100, 100)] {
            let (c, r) = grille(l, h, demande(500, 0.6));
            assert!(c * r <= CELLULES_MAX + c, "{l}x{h} → {c}x{r} = {}", c * r);
            assert!(c >= COLONNES_MIN && r >= 1);
        }
    }

    #[test]
    fn une_demande_absurde_donne_une_grille_valide() {
        assert_eq!(grille(0, 0, demande(0, f32::NAN)).0, COLONNES_MIN);
        let (c, r) = grille(10, 100_000, demande(10_000, -3.0));
        assert!(c <= COLONNES_MAX && r >= 1);
    }

    #[test]
    fn la_conversion_de_pixels_met_le_rouge_en_premier() {
        // libVLC « RV32 » = octets B, V, R, X.
        assert_eq!(bgrx_vers_rvb(&[1, 2, 3, 0, 10, 20, 30, 0]), vec![3, 2, 1, 30, 20, 10]);
        assert!(bgrx_vers_rvb(&[]).is_empty());
    }

    #[test]
    fn sans_lecture_rien_ne_se_passe() {
        arreter();
        assert!(!en_cours());
        assert!(prochaine_image().is_none());
        basculer_pause();
        aller_a(500);
        assert!(!en_pause());
    }
}
