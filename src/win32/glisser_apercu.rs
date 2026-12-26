//! **GLISSER UN APERÇU POUR DÉPLACER SA FENÊTRE** (voir `win32::window_previews`),
//! d'après `fursonek/smooth` (GPL-3.0), `crates/shell/src/overlay.rs` (`haul`).
//!
//! La fenêtre va là où on lâche la vignette, sur cet écran ou sur un autre.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowPlacement, GetWindowRect, IsIconic, LoadCursorW, SetCursor, SetWindowPos,
    ShowWindow, IDC_SIZEALL, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_SHOWNORMAL, WINDOWPLACEMENT,
};

/// En deçà, c'est un clic qui a tremblé.
const SEUIL: i32 = 12;

#[derive(Clone, Copy)]
struct Prise {
    cible: HWND,
    depart: POINT,
    glisse: bool,
}

thread_local! {
    static PRISE: Cell<Option<Prise>> = const { Cell::new(None) };
}

fn curseur() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

fn depasse_le_seuil(a: POINT, b: POINT) -> bool {
    (a.x - b.x).abs() > SEUIL || (a.y - b.y).abs() > SEUIL
}

/// Bouton enfoncé sur la vignette de `cible`.
pub fn saisir(panneau: HWND, cible: HWND) {
    PRISE.with(|p| p.set(Some(Prise { cible, depart: curseur(), glisse: false })));
    unsafe { SetCapture(panneau) };
}

/// Tant que la vignette est tenue, le panneau doit rester ouvert.
pub fn en_cours(panneau: HWND) -> bool {
    unsafe { GetCapture() == panneau }
}

/// La capture perdue (autre fenêtre, verrouillage) : plus rien n'est tenu.
pub fn oublier() {
    PRISE.with(|p| p.set(None));
}

pub fn bouger() {
    PRISE.with(|p| {
        let Some(mut prise) = p.get() else { return };
        prise.glisse |= depasse_le_seuil(prise.depart, curseur());
        p.set(Some(prise));
        if prise.glisse {
            if let Ok(croix) = unsafe { LoadCursorW(None, IDC_SIZEALL) } {
                unsafe { SetCursor(Some(croix)) };
            }
        }
    });
}

/// Ce que vaut le relâchement.
pub enum Fin {
    /// Pas de glissement : un clic ordinaire.
    Clic,
    /// Lâchée hors du panneau : la fenêtre a été déplacée, à montrer.
    Deplacee(HWND),
    /// Lâchée sur le panneau : on renonce.
    Abandon,
}

pub fn lacher(panneau: HWND) -> Fin {
    let Some(prise) = PRISE.with(Cell::take) else { return Fin::Clic };
    let _ = unsafe { ReleaseCapture() };
    let ici = curseur();
    if !prise.glisse && !depasse_le_seuil(prise.depart, ici) {
        return Fin::Clic;
    }
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(panneau, &mut r) };
    if ici.x >= r.left && ici.x < r.right && ici.y >= r.top && ici.y < r.bottom {
        return Fin::Abandon;
    }
    let cible = prise.cible.0 as isize;
    let lance = std::thread::Builder::new()
        .name("deplacer-fenetre".into())
        .spawn(move || deplacer(HWND(cible as *mut _), ici));
    if let Err(e) = lance {
        crate::diag!("[apercu] fil non lance : {e}");
    }
    Fin::Deplacee(prise.cible)
}

/// La barre de titre sous le curseur, sans sortir de la zone de travail — et
/// jamais plus grande qu'elle : une fenêtre qui déborde appartient à l'écran où
/// elle est le plus, et s'y agrandirait (Chrome revenait sur son écran).
fn cadre(vers: POINT, largeur: i32, hauteur: i32, travail: RECT) -> (i32, i32, i32, i32) {
    let largeur = largeur.min(travail.right - travail.left);
    let hauteur = hauteur.min(travail.bottom - travail.top);
    let x = (vers.x - largeur / 2).min(travail.right - largeur).max(travail.left);
    let y = (vers.y - 16).min(travail.bottom - hauteur).max(travail.top);
    (x, y, largeur, hauteur)
}

/// ⚠️ Appels SYNCHRONES, donc sur un fil : chaque étape attend la précédente, et
/// une application figée ne bloque que ce fil.
fn deplacer(cible: HWND, vers: POINT) {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromPoint(vers, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool() {
        return;
    }
    let mut place = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(cible, &mut place) }.is_err() {
        return;
    }
    let reduite = unsafe { IsIconic(cible) }.as_bool();
    // `showCmd` garde « agrandie » ; une fenêtre réduite qui l'était le dit par
    // le drapeau 2 (WPF_RESTORETOMAXIMIZED).
    let agrandie = place.showCmd == SW_MAXIMIZE.0 as u32 || (reduite && place.flags.0 & 2 != 0);
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(cible, &mut r) };
    let (mut largeur, mut hauteur) = (r.right - r.left, r.bottom - r.top);
    if reduite || agrandie {
        let n = place.rcNormalPosition;
        (largeur, hauteur) = (n.right - n.left, n.bottom - n.top);
        // `SHOWNORMAL` rend la taille NORMALE, même à une réduite-agrandie.
        let _ = unsafe { ShowWindow(cible, SW_SHOWNORMAL) };
    }
    let (x, y, l, h) = cadre(vers, largeur, hauteur, info.rcWork);
    // Deux fois : en changeant d'échelle d'affichage, la fenêtre se redimensionne
    // elle-même à la première pose.
    for _ in 0..2 {
        if let Err(e) = unsafe { SetWindowPos(cible, None, x, y, l, h, SWP_NOZORDER | SWP_NOACTIVATE) } {
            // Fenêtre lancée en administrateur : Windows refuse.
            crate::diag!("[apercu] deplacement refuse : {e}");
            return;
        }
    }
    if agrandie {
        let _ = unsafe { ShowWindow(cible, SW_MAXIMIZE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRAVAIL: RECT = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };

    #[test]
    fn la_fenetre_suit_le_curseur_sans_sortir_de_l_ecran() {
        let ou = |x, y, l, h| cadre(POINT { x, y }, l, h, TRAVAIL);
        assert_eq!(ou(2880, 500, 800, 500), (2480, 484, 800, 500));
        assert_eq!(ou(1925, 1030, 800, 500), (1920, 540, 800, 500));
        assert_eq!(ou(3830, 4, 800, 500), (3040, 0, 800, 500));
        assert_eq!(ou(2000, 9, 3602, 1298), (1920, 0, 1920, 1040), "plus grande que l'écran : réduite");
    }

    /// Sur une VRAIE fenêtre : `ND_HWND`, `ND_X`, `ND_Y`.
    #[test]
    #[ignore]
    fn deplace_une_vraie_fenetre() {
        let lire = |nom| std::env::var(nom).expect(nom).parse::<i64>().expect(nom);
        crate::win32::dpi::make_process_dpi_aware();
        let vers = POINT { x: lire("ND_X") as i32, y: lire("ND_Y") as i32 };
        deplacer(HWND(lire("ND_HWND") as isize as *mut _), vers);
    }

    #[test]
    fn un_clic_qui_tremble_n_est_pas_un_glissement() {
        let a = POINT { x: 100, y: 100 };
        assert!(!depasse_le_seuil(a, POINT { x: 108, y: 92 }));
        assert!(depasse_le_seuil(a, POINT { x: 100, y: 130 }));
    }
}
