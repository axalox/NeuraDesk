//! **LE TEXTE D'UN PDF OU D'UN VIEUX FICHIER OFFICE, PAR LES FILTRES DE WINDOWS** (IFilter) —
//! ceux que l'indexeur de Windows utilise : aucune bibliothèque PDF à embarquer.
//!
//! Approche et tables de GUID adaptées de WinRust, `common/src/extract.rs`
//! (<https://github.com/HuhDept/WinRust>, Apache-2.0 — voir `THIRD-PARTY-NOTICES.md`).
//!
//! ⛔ **JAMAIS DANS LE PROCESSUS DU DOCK NI DANS CELUI DE LA RECHERCHE** : un filtre analyse
//! un fichier de l'utilisateur (donnée NON FIABLE), peut planter ou se figer, et le dock est
//! compilé en `panic = "abort"`. [`lire_a_part`] relance donc l'exécutable avec [`DRAPEAU`],
//! sous un délai ; [`executer_si_demande`] est l'autre côté, appelé en tête de `main()`.

use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows::core::GUID;

/// Le premier argument qui fait de l'exécutable un filtre.
pub const DRAPEAU: &str = "--filtre-texte";
/// Le filtre qui dépasse ce délai est tué : le fichier compte comme « à réessayer ».
const DELAI: Duration = Duration::from_secs(20);
/// Borne du texte rendu (en unités UTF-16 : la moitié en caractères).
const TEXTE_MAX: usize = 16 << 20;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Les extensions que seul un filtre sait lire.
pub const EXTENSIONS: [&str; 4] = ["pdf", "doc", "xls", "ppt"];

pub fn est_filtre(extension: &str) -> bool {
    EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(extension))
}

/// Ce que le sous-processus a rendu pour `chemin` : `Some(texte)` (vide : pas de texte, ou le
/// filtre a planté), `None` : illisible ou trop long, à réessayer plus tard.
pub fn lire_a_part(chemin: &Path) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let mut enfant = Command::new(exe)
        .arg(DRAPEAU)
        .arg(chemin)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut tuyau = enfant.stdout.take()?;
    // Lu PENDANT l'exécution : un long texte remplirait le tuyau et bloquerait l'enfant.
    let lecteur = std::thread::spawn(move || {
        let mut sortie = Vec::new();
        let _ = tuyau.read_to_end(&mut sortie);
        sortie
    });
    let fin = Instant::now() + DELAI;
    let statut = loop {
        match enfant.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < fin => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                break None;
            }
        }
    };
    let sortie = lecteur.join().ok()?;
    match statut?.code() {
        Some(0) => Some(String::from_utf8_lossy(&sortie).into_owned()),
        Some(1) => None,
        _ => Some(String::new()),
    }
}

/// À appeler EN TÊTE de `main()` : si le processus a été lancé en filtre, écrit le texte sur la
/// sortie standard et SORT.
pub fn executer_si_demande() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_none_or(|a| a != DRAPEAU) {
        return;
    }
    unsafe { SetErrorMode(0x0001 | 0x0002) }; // pas de boîte d'erreur pour un fichier cassé
    let texte = arguments.next().and_then(|p| filtrer(Path::new(&p)));
    match texte {
        Some(t) => {
            let _ = std::io::stdout().write_all(t.as_bytes());
            std::process::exit(0);
        }
        None => std::process::exit(1),
    }
}

#[repr(C)]
struct VtblFiltre {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(Filtre) -> u32,
    init: unsafe extern "system" fn(Filtre, u32, u32, *const c_void, *mut u32) -> i32,
    get_chunk: unsafe extern "system" fn(Filtre, *mut u32) -> i32,
    get_text: unsafe extern "system" fn(Filtre, *mut u32, *mut u16) -> i32,
}
type Filtre = *mut *const VtblFiltre;

#[repr(C)]
struct VtblInconnu {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    initialize: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32,
}

#[link(name = "query")]
unsafe extern "system" {
    fn LoadIFilter(chemin: *const u16, exterieur: *mut c_void, filtre: *mut Filtre) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserve: *const c_void, modele: u32) -> i32;
    fn CoCreateInstance(classe: *const GUID, exterieur: *mut c_void, contexte: u32, interface: *const GUID, objet: *mut *mut c_void) -> i32;
}
#[link(name = "shlwapi")]
unsafe extern "system" {
    fn SHCreateStreamOnFileEx(chemin: *const u16, mode: u32, attributs: u32, creer: i32, modele: *mut c_void, flux: *mut *mut c_void) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetErrorMode(mode: u32) -> u32;
}

/// Le filtre PDF de Windows (`Windows.Data.Pdf.dll`) n'accepte qu'un FLUX : `LoadIFilter`, qui
/// donne un chemin, échoue — on l'instancie à la main.
unsafe fn filtre_pdf(chemin: &[u16]) -> Option<Filtre> {
    const CLASSE: GUID = GUID::from_u128(0x6c337b26_3e38_4f98_813b_fba18bab64f5);
    const INCONNU: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
    const AVEC_FLUX: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
    const FILTRE: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);
    const INPROC_SERVER: u32 = 1;
    const SHARE_DENY_NONE: u32 = 0x40;
    unsafe {
        let vtbl = |p: *mut c_void| &**(p as *const *const VtblInconnu);
        let (mut objet, mut init, mut filtre, mut flux) = (null_mut(), null_mut(), null_mut(), null_mut());
        if CoCreateInstance(&CLASSE, null_mut(), INPROC_SERVER, &INCONNU, &mut objet) < 0 {
            return None;
        }
        if (vtbl(objet).query_interface)(objet, &AVEC_FLUX, &mut init) >= 0 {
            if SHCreateStreamOnFileEx(chemin.as_ptr(), SHARE_DENY_NONE, 0, 0, null_mut(), &mut flux) >= 0 {
                if (vtbl(init).initialize)(init, flux, 0) >= 0 {
                    (vtbl(objet).query_interface)(objet, &FILTRE, &mut filtre);
                }
                (vtbl(flux).release)(flux);
            }
            (vtbl(init).release)(init);
        }
        (vtbl(objet).release)(objet);
        (!filtre.is_null()).then_some(filtre as Filtre)
    }
}

/// Le texte de `chemin` d'après son filtre ; `None` si aucun filtre ne le lit.
fn filtrer(chemin: &Path) -> Option<String> {
    let large: Vec<u16> = chemin.as_os_str().encode_wide().chain([0]).collect();
    const COINIT_MULTITHREADED: u32 = 0;
    const ERREUR_INTEGREE_INDISPONIBLE: [i32; 2] = [0x8004_1707_u32 as i32, 0x8004_1708_u32 as i32];
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED);
        let mut f: Filtre = null_mut();
        if LoadIFilter(large.as_ptr(), null_mut(), &mut f) < 0 || f.is_null() {
            f = filtre_pdf(&large)?;
        }
        let v = &**f;
        let (mut sortie, mut drapeaux) = (Vec::<u16>::new(), 0u32);
        let ok = (v.init)(f, 1 | 2 | 4 | 8 | 16, 0, std::ptr::null(), &mut drapeaux) >= 0;
        let mut bloc = [0u32; 32]; // plus grand que STAT_CHUNK
        let mut tampon = [0u16; 4096];
        while ok && sortie.len() < TEXTE_MAX / 2 {
            let hr = (v.get_chunk)(f, bloc.as_mut_ptr());
            if ERREUR_INTEGREE_INDISPONIBLE.contains(&hr) {
                continue;
            }
            if hr < 0 {
                break;
            }
            if bloc[2] & 1 == 0 {
                continue; // pas du texte
            }
            if bloc[1] != 0 {
                sortie.push(b'\n' as u16);
            }
            loop {
                let mut n = tampon.len() as u32;
                if (v.get_text)(f, &mut n, tampon.as_mut_ptr()) < 0 || n == 0 || sortie.len() >= TEXTE_MAX / 2 {
                    break;
                }
                sortie.extend_from_slice(&tampon[..(n as usize).min(tampon.len())]);
            }
        }
        (v.release)(f);
        ok.then(|| String::from_utf16_lossy(&sortie))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_pdf_et_vieux_office_passent_par_un_filtre() {
        assert!(est_filtre("PDF") && est_filtre("doc") && est_filtre("xls") && est_filtre("ppt"));
        assert!(!est_filtre("docx") && !est_filtre("txt") && !est_filtre(""));
    }
}
