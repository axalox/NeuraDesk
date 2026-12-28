//! Menu du CLIC DROIT sur un aperçu de fenêtre : la déplacer vers un autre bureau virtuel,
//! comme le propose la vue des tâches de Windows. Page : `assets/popups/fenetre_bureau.html`.
//!
//! L'API publique (`IVirtualDesktopManager`) refuse de déplacer la fenêtre d'un AUTRE
//! programme : on passe par l'interface interne du shell, via la bibliothèque `winvd`.
//! Tous ses appels partent d'un fil à part : ils traversent COM jusqu'à l'Explorateur, qui
//! peut tarder, et le fil d'interface ne doit ni se figer ni pomper des messages ici.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, IsWindow};

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::menu;

/// Première version de Windows dont `winvd` suit l'interface interne (build, révision).
/// ⛔ En dessous, la table des méthodes diffère : un appel tomberait sur la mauvaise, ce
/// qu'aucun `Result` ne rattrape. Le menu n'y est simplement pas proposé.
const MINIMUM: (u32, u32) = (26100, 2605);

/// Ce que le menu montre, lu au moment du clic.
#[derive(Debug, Clone, PartialEq)]
struct Etat {
    /// Le nom de chaque bureau, VIDE s'il n'en a pas (la page écrit « Bureau N »).
    noms: Vec<String>,
    /// Bureau où se trouve la fenêtre.
    courant: usize,
    /// La fenêtre est affichée sur tous les bureaux.
    epinglee: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choix {
    Aller(usize),
    Nouveau,
    Tous,
}

thread_local! {
    static SLOT: PopupSlot = const { PopupSlot::new() };
    /// La fenêtre visée (son `HWND` en entier) et ce que le menu en montre.
    static CIBLE: RefCell<Option<(isize, Etat)>> = const { RefCell::new(None) };
    /// La lecture des bureaux en cours, et le rectangle où ouvrir le menu à sa réponse.
    static ATTENTE: RefCell<Option<(isize, [i32; 4], f32, Receiver<Option<Etat>>)>> = const { RefCell::new(None) };
    static OUVERTURES: Cell<u64> = const { Cell::new(0) };
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefFenetreBureauWindow"),
    window_title: w!("NeuraDesk — Bureaux"),
    html_file: "fenetre_bureau.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: true,
    fades: true,
    fenetre: false,
};

fn windows_suffit(build: u32, revision: u32) -> bool {
    (build, revision) >= MINIMUM
}

/// Le menu existe sur ce Windows.
pub fn disponible() -> bool {
    static DISPONIBLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DISPONIBLE.get_or_init(|| {
        let (build, revision) = crate::win32::desktops::version_de_windows();
        windows_suffit(build, revision)
    })
}

/// Le script qui pose l'état dans la page.
fn script(ouverture: u64, etat: &Etat) -> String {
    format!(
        "window.setState({})",
        serde_json::json!({ "open": ouverture, "bureaux": etat.noms, "courant": etat.courant, "epinglee": etat.epinglee })
    )
}

fn choix_depuis(action: &str) -> Option<Choix> {
    match action.strip_prefix("fenetre_bureau/")? {
        "nouveau" => Some(Choix::Nouveau),
        "tous" => Some(Choix::Tous),
        autre => autre.strip_prefix("aller/")?.parse().ok().map(Choix::Aller),
    }
}

fn fenetre(brut: isize) -> windows058::Win32::Foundation::HWND {
    windows058::Win32::Foundation::HWND(brut as *mut _)
}

fn lire(brut: isize) -> Option<Etat> {
    let hwnd = fenetre(brut);
    let bureaux = winvd::get_desktops().map_err(|e| crate::diag!("[bureaux] liste : {e:?}")).ok()?;
    // ⛔ Une fenêtre affichée sur tous les bureaux n'est sur AUCUN pour Windows : la demander
    // échoue, et le menu ne s'ouvrirait jamais pour la détacher. Elle se voit sur le bureau courant.
    let epinglee = winvd::is_pinned_window(hwnd).unwrap_or(false);
    let bureau = if epinglee { winvd::get_current_desktop() } else { winvd::get_desktop_by_window(hwnd) };
    let courant = bureau
        .and_then(|d| d.get_index())
        .map_err(|e| crate::diag!("[bureaux] bureau de la fenetre : {e:?}"))
        .ok()?;
    Some(Etat {
        noms: bureaux.iter().map(|d| d.get_name().unwrap_or_default()).collect(),
        courant: courant as usize,
        epinglee,
    })
}

/// Exécute `choix` sur la fenêtre. On NE change PAS de bureau : Windows ne le fait pas non plus.
fn appliquer(brut: isize, choix: Choix, epinglee: bool) -> Result<(), winvd::Error> {
    let hwnd = fenetre(brut);
    // Déplacer une fenêtre affichée partout n'aurait aucun effet visible.
    if epinglee && choix != Choix::Tous {
        winvd::unpin_window(hwnd)?;
    }
    match choix {
        Choix::Aller(index) => winvd::move_window_to_desktop(index as u32, &hwnd),
        Choix::Nouveau => winvd::move_window_to_desktop(winvd::create_desktop()?, &hwnd),
        Choix::Tous if epinglee => winvd::unpin_window(hwnd),
        Choix::Tous => winvd::pin_window(hwnd),
    }
}

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// Demande le menu pour la fenêtre `cible` ; il s'ouvre quand les bureaux sont lus (voir `poll`).
pub fn demander(cible: HWND, rect: [i32; 4], content_scale: f32) {
    let brut = cible.0 as isize;
    let (envoi, reception) = channel();
    std::thread::spawn(move || {
        let _ = envoi.send(lire(brut));
    });
    ATTENTE.with(|a| *a.borrow_mut() = Some((brut, rect, content_scale, reception)));
}

/// Le menu est ouvert, ou sur le point de l'être : les aperçus ne doivent pas se rouvrir dessus.
pub fn occupe() -> bool {
    ATTENTE.with(|a| a.borrow().is_some()) || cef_popup::is_visible(&SLOT)
}

fn pousser() {
    let ouverture = OUVERTURES.with(Cell::get);
    if let Some(js) = CIBLE.with(|c| c.borrow().as_ref().map(|(_, etat)| script(ouverture, etat))) {
        cef_popup::execute_js(&SLOT, &js);
    }
}

/// À chaque frame : ouvre le menu demandé, repousse son état, exécute le choix.
pub fn poll(gfx: &GfxDevice) {
    let pret = ATTENTE.with(|a| {
        let mut attente = a.borrow_mut();
        let reponse = match attente.as_ref()?.3.try_recv() {
            Err(TryRecvError::Empty) => return None,
            reponse => reponse.ok().flatten(),
        };
        let (brut, rect, scale, _) = attente.take()?;
        Some((brut, rect, scale, reponse?))
    });
    if let Some((brut, rect, scale, etat)) = pret {
        CIBLE.with(|c| *c.borrow_mut() = Some((brut, etat)));
        CONTENT_SCALE.with(|c| c.set(scale));
        OUVERTURES.with(|c| c.set(c.get() + 1));
        cef_popup::toggle(&SLOT, &SPEC, rect, gfx);
    }
    if cef_popup::is_visible(&SLOT) {
        pousser();
    }
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(choix) = choix_depuis(&action) else {
            eprintln!("[neuradesk][cef] action de bureau inconnue : {action:?}");
            continue;
        };
        cef_popup::hide_if_visible(&SLOT);
        let Some((brut, etat)) = CIBLE.with(|c| c.borrow_mut().take()) else { continue };
        // La fenêtre a pu se fermer pendant que le menu était ouvert.
        if unsafe { IsWindow(Some(HWND(brut as *mut _))) }.as_bool() {
            std::thread::spawn(move || {
                if let Err(e) = appliquer(brut, choix, etat.epinglee) {
                    crate::diag!("[bureaux] {choix:?} a echoue : {e:?}");
                }
            });
        }
    }
}

pub fn hide_if_focus_elsewhere() {
    cef_popup::hide_if_focus_elsewhere(&SLOT);
}

pub fn hide_if_visible() {
    ATTENTE.with(|a| *a.borrow_mut() = None);
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(tint_rgba: [f32; 4]) {
    let scale = CONTENT_SCALE.with(Cell::get);
    let palette = cef_popup::PopupPalette::Menu { zoom_level: cef_popup::menu_zoom_level(scale) };
    cef_popup::render_if_visible(&SLOT, tint_rgba, menu::menu_corner_radius(), palette);
}

pub fn debug_dump_backbuffer(path: &Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_verbes_de_la_page_sont_ceux_que_rust_lit() {
        let page = include_str!("../../assets/popups/fenetre_bureau.html");
        assert!(page.contains(r#""neuradesk://fenetre_bureau/" + verbe"#));
        for (dans_la_page, verbe, choix) in [
            (r#"go("nouveau")"#, "nouveau", Choix::Nouveau),
            (r#"go("tous")"#, "tous", Choix::Tous),
            (r#"go("aller/" + i)"#, "aller/2", Choix::Aller(2)),
        ] {
            assert!(page.contains(dans_la_page), "{dans_la_page}");
            assert_eq!(choix_depuis(&format!("fenetre_bureau/{verbe}")), Some(choix));
        }
        assert_eq!(choix_depuis("fenetre_bureau/aller/x"), None);
        assert_eq!(choix_depuis("confirm/yes"), None);
    }

    /// Un nom de bureau est saisi par l'utilisateur : il arrive intact et sans casser le script.
    #[test]
    fn l_etat_pousse_les_noms_tels_quels() {
        let etat = Etat { noms: vec![String::new(), "Jeux \"du\" soir\\".into()], courant: 1, epinglee: true };
        let js = script(3, &etat);
        let json = js.strip_prefix("window.setState(").and_then(|s| s.strip_suffix(')')).expect("appel");
        let relu: serde_json::Value = serde_json::from_str(json).expect("JSON");
        assert_eq!(relu["bureaux"], serde_json::json!(["", "Jeux \"du\" soir\\"]));
        assert_eq!((relu["open"].as_u64(), relu["courant"].as_u64()), (Some(3), Some(1)));
        assert_eq!(relu["epinglee"], true);
    }

    /// Le déplacement RÉEL, sur une fenêtre d'essai que l'on fournit (elle doit être sur le bureau courant ou
    /// ailleurs, peu importe) : `ND_HWND=<HWND> cargo test deplacement_reel -- --ignored`.
    #[test]
    #[ignore]
    fn deplacement_reel() {
        let brut: isize = std::env::var("ND_HWND").expect("ND_HWND").parse().expect("entier");
        let avant = lire(brut).expect("bureaux lisibles");
        let cible = (avant.courant + 1) % avant.noms.len();
        appliquer(brut, Choix::Aller(cible), false).expect("aller");
        assert_eq!(lire(brut).expect("relu").courant, cible);
        appliquer(brut, Choix::Tous, false).expect("tous les bureaux");
        assert!(lire(brut).expect("relu").epinglee);
        // Depuis « tous les bureaux », choisir un bureau détache d'abord.
        appliquer(brut, Choix::Aller(avant.courant), true).expect("retour");
        let apres = lire(brut).expect("relu");
        assert_eq!((apres.courant, apres.epinglee), (avant.courant, false));
    }

    #[test]
    fn le_menu_n_est_propose_qu_a_partir_de_la_version_suivie() {
        assert!(!windows_suffit(19045, 6000), "Windows 10");
        assert!(!windows_suffit(22631, 9999), "Windows 11 23H2");
        assert!(!windows_suffit(26100, 2604));
        assert!(windows_suffit(26100, 2605));
        assert!(windows_suffit(26300, 1));
    }
}
