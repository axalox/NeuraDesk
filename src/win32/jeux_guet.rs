//! LE GUET DES JEUX — quel que soit ce qui les lance (Steam, Epic, GOG, raccourci).
//!
//! DEMANDE (2026-12-27) : « être sûr que les jeux se lancent dans la zone centrale si l'option est
//! activée ». `jeux_fenetres` ne voyait que les jeux lancés par NeuraDesk. Ici, toute fenêtre d'un
//! programme installé dans une bibliothèque de jeux est posée dans la zone, à la même condition
//! (option « jeux en fenêtre »). Aucune injection : on lit les fenêtres et on les déplace.
//!
//! Prudence : seule une fenêtre grande, et sans cadre ou d'un moteur reconnu, est touchée ; au-delà
//! de `SUIVI`, elle est à l'utilisateur. `%APPDATA%\NeuraDesk\jeux_exclus.txt` (un nom d'exécutable
//! par ligne) écarte un programme.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, WS_CAPTION, WS_EX_TOOLWINDOW,
};

use crate::win32::plein_ecran_zone::ATTENTES;

const CADENCE: Duration = Duration::from_millis(500);
/// Passé ce temps après sa première apparition, une fenêtre n'est plus déplacée.
const SUIVI: Duration = Duration::from_secs(60);
const RELIRE_LES_JEUX: Duration = Duration::from_secs(120);
/// Présents dans les bibliothèques de jeux, sans être des jeux.
const PAS_DES_JEUX: [&str; 4] = ["wallpaper32.exe", "wallpaper64.exe", "vrserver.exe", "vrmonitor.exe"];

static AVIS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Les avis à notifier, pris par le fil de l'interface.
pub fn prendre_avis() -> Vec<(String, String)> {
    AVIS.try_lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default()
}

fn avertir(titre: String, texte: String) {
    AVIS.lock().unwrap_or_else(|e| e.into_inner()).push((titre, texte));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Geste {
    Poser,
    Attendre,
    Rien,
    Abandonner,
}

/// PURE : que faire d'une fenêtre de jeu ?
fn decider(en_place: bool, age: Duration, essais: usize, depuis_dernier: Duration) -> Geste {
    if en_place || age > SUIVI {
        Geste::Rien
    } else if essais > ATTENTES.len() {
        Geste::Abandonner
    } else if essais > 0 && depuis_dernier < ATTENTES[essais - 1] {
        Geste::Attendre
    } else {
        Geste::Poser
    }
}

/// PURE : assez grande pour être le jeu (et pas un écran d'accueil), sans cadre ou d'un moteur connu.
fn ressemble_a_un_jeu(fenetre: RECT, ecran: RECT, a_un_cadre: bool, moteur_connu: bool) -> bool {
    let grande = (fenetre.right - fenetre.left) * 100 >= (ecran.right - ecran.left) * 45
        && (fenetre.bottom - fenetre.top) * 100 >= (ecran.bottom - ecran.top) * 45;
    grande && (!a_un_cadre || moteur_connu)
}

struct Suivi {
    vue: Instant,
    essais: usize,
    dernier: Instant,
    fini: bool,
}

/// Les dossiers des jeux installés.
fn racines() -> Vec<PathBuf> {
    let mut r = crate::win32::steam_apps::dossiers_communs();
    let exes = crate::win32::epic_apps::enumerate()
        .into_iter()
        .map(|j| j.exe)
        .chain(crate::win32::gog_apps::enumerate().into_iter().map(|j| j.exe));
    r.extend(exes.map(|e| crate::win32::jeux_fenetres::racine_du_jeu(&e)));
    r
}

fn exclus() -> Vec<String> {
    crate::config::config_dir()
        .and_then(|d| std::fs::read_to_string(d.join("jeux_exclus.txt")).ok())
        .map(|t| t.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

fn fenetres() -> Vec<HWND> {
    unsafe extern "system" fn chaque(hwnd: HWND, l: LPARAM) -> BOOL {
        let liste = unsafe { &mut *(l.0 as *mut Vec<HWND>) };
        let candidate = unsafe {
            IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && GetWindow(hwnd, GW_OWNER).is_err()
                && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
        };
        if candidate {
            liste.push(hwnd);
        }
        true.into()
    }
    let mut liste = Vec::new();
    let _ = unsafe { EnumWindows(Some(chaque), LPARAM(&mut liste as *mut Vec<HWND> as isize)) };
    liste
}

/// Un passage sur toutes les fenêtres.
fn passer(racines: &[PathBuf], exclus: &[String], suivis: &mut HashMap<isize, Suivi>) {
    let mut presentes = Vec::new();
    for hwnd in fenetres() {
        let cle = hwnd.0 as isize;
        presentes.push(cle);
        if suivis.get(&cle).is_some_and(|s| s.fini) {
            continue;
        }
        let mut rect = RECT::default();
        let moniteur = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() || !unsafe { GetMonitorInfoW(moniteur, &mut info) }.as_bool() {
            continue;
        }
        let (ecran, zone) = (info.rcMonitor, info.rcWork);
        // Le filtre de taille d'abord : il évite d'ouvrir le processus des petites fenêtres.
        if zone == ecran || !ressemble_a_un_jeu(rect, ecran, false, true) {
            continue;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let Some((nom, chemin)) = crate::win32::app_identity::process_image_name(pid) else { continue };
        let chemin = Path::new(&chemin);
        let nom_bas = nom.to_lowercase();
        if PAS_DES_JEUX.contains(&nom_bas.as_str())
            || exclus.contains(&nom_bas)
            || !racines.iter().any(|r| crate::win32::jeux_fenetres::sous(chemin, r))
        {
            continue;
        }
        let a_un_cadre = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if !suivis.contains_key(&cle) && !ressemble_a_un_jeu(rect, ecran, a_un_cadre, crate::win32::jeux_fenetres::moteur_connu(chemin)) {
            continue;
        }
        let maintenant = Instant::now();
        let s = suivis.entry(cle).or_insert(Suivi { vue: maintenant, essais: 0, dernier: maintenant, fini: false });
        match decider(rect == zone && !a_un_cadre, s.vue.elapsed(), s.essais, s.dernier.elapsed()) {
            Geste::Attendre | Geste::Rien => {}
            Geste::Abandonner => {
                s.fini = true;
                crate::diag!("[jeux] {nom} ne reste pas dans la zone");
                avertir(
                    format!("{nom} : plein écran non redirigé"),
                    format!("{nom} ne reste pas dans la zone centrale. Dans ses options graphiques, choisissez le mode « fenêtré sans bordure »."),
                );
            }
            Geste::Poser => {
                if !crate::win32::autrui::repond(hwnd, crate::win32::autrui::DELAI_REPONSE) {
                    continue;
                }
                s.essais += 1;
                s.dernier = maintenant;
                if crate::win32::jeux_fenetres::poser(hwnd, zone) {
                    crate::diag!("[jeux] {nom} pose dans la zone centrale");
                } else {
                    s.fini = true;
                    avertir(
                        format!("{nom} : plein écran non redirigé"),
                        format!("{nom} ne peut pas être déplacé : il est lancé avec des droits d'administrateur. Lancez-le sans ces droits."),
                    );
                }
            }
        }
    }
    suivis.retain(|h, _| presentes.contains(h));
}

/// Démarre le fil de guet, une fois. Il dort tant que l'option est coupée.
pub fn demarrer() {
    static UNE: Once = Once::new();
    UNE.call_once(|| {
        let _ = std::thread::Builder::new().name("jeux-guet".into()).spawn(|| {
            let mut suivis = HashMap::new();
            let mut jeux: Option<(Instant, Vec<PathBuf>)> = None;
            loop {
                std::thread::sleep(CADENCE);
                if !crate::win32::jeux_fenetres::est_active() {
                    suivis.clear();
                    continue;
                }
                if jeux.as_ref().is_none_or(|(lu, _)| lu.elapsed() > RELIRE_LES_JEUX) {
                    jeux = Some((Instant::now(), racines()));
                }
                if let Some((_, r)) = &jeux {
                    passer(r, &exclus(), &mut suivis);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ECRAN: RECT = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };

    #[test]
    fn les_essais_sont_espaces_puis_abandonnes() {
        let ms = Duration::from_millis;
        assert_eq!(decider(false, ms(0), 0, ms(0)), Geste::Poser);
        assert_eq!(decider(false, ms(500), 2, ms(500)), Geste::Attendre);
        assert_eq!(decider(false, ms(1500), 2, ms(1200)), Geste::Poser);
        assert_eq!(decider(false, ms(30_000), ATTENTES.len() + 1, ms(9000)), Geste::Abandonner);
        assert_eq!(decider(true, ms(0), 0, ms(0)), Geste::Rien);
        assert_eq!(decider(false, SUIVI + ms(1), 0, ms(0)), Geste::Rien);
    }

    #[test]
    fn seule_une_grande_fenetre_de_jeu_est_touchee() {
        let fhd = RECT { left: 960, top: 540, right: 2880, bottom: 1620 };
        let accueil = RECT { left: 1620, top: 880, right: 2220, bottom: 1280 };
        assert!(ressemble_a_un_jeu(ECRAN, ECRAN, false, false));
        assert!(ressemble_a_un_jeu(fhd, ECRAN, false, false), "plus petite que l'écran : prise aussi");
        assert!(!ressemble_a_un_jeu(accueil, ECRAN, false, true));
        assert!(!ressemble_a_un_jeu(fhd, ECRAN, true, false), "un logiciel à cadre reste où il est");
        assert!(ressemble_a_un_jeu(fhd, ECRAN, true, true));
    }

    /// ⭐ SUR UNE VRAIE FENÊTRE (`--ignored`, NeuraDesk ouvert) : sans cadre, plein écran, montrée sans
    /// prendre le premier plan ; un passage du guet la pose dans la zone.
    #[test]
    #[ignore]
    fn essai_reel_une_fenetre_de_jeu_est_rattrapee() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, ShowWindow, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WS_POPUP};
        let fenetre = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("essai guet"), WS_POPUP, 0, 0, 3840, 2160, None, None, None, None)
        }
        .expect("fenêtre d'essai");
        unsafe {
            let _ = ShowWindow(fenetre, SW_SHOWNOACTIVATE);
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(fenetre, MONITOR_DEFAULTTONEAREST), &mut info) };
        let racine = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        passer(&[racine], &[], &mut HashMap::new());
        let mut rect = RECT::default();
        unsafe { GetWindowRect(fenetre, &mut rect) }.unwrap();
        unsafe { DestroyWindow(fenetre) }.unwrap();
        println!("zone {:?}  fenetre {rect:?}", info.rcWork);
        assert_eq!(rect, info.rcWork);
    }
}
