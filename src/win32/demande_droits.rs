//! **LA DEMANDE DE DROITS RESTÉE EN ATTENTE** — quand le programme qui veut des
//! droits d'administrateur n'est pas au premier plan, Windows n'ouvre pas son
//! écran d'approbation : il pose une fenêtre d'attente, qui clignote dans la
//! barre des tâches. NeuraDesk masquant cette barre, on ne voyait rien.
//!
//! MESURÉ le 2026-12-26 (ArtCraft Launcher installant un `.msi`, Chrome au
//! premier plan) : la demande est restée quatorze minutes invisible.
//!
//! On la fait venir ; si Windows refuse (il n'aime pas qu'un programme prenne le
//! premier plan de lui-même), une boîte propose de l'afficher — y répondre nous
//! en donne le droit.

use std::cell::Cell;
use std::time::{Duration, Instant};

use windows::core::{w, BOOL};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindow, MessageBoxW, SetForegroundWindow, IDOK, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND,
    MB_TOPMOST,
};

pub const REGLAGE: &str = "demande_droits";
/// Le temps laissé à l'écran d'approbation pour s'ouvrir avant de proposer.
const DELAI: Duration = Duration::from_secs(2);
const PAS: Duration = Duration::from_millis(500);

#[link(name = "user32")]
extern "system" {
    fn SwitchToThisWindow(hwnd: HWND, alt_tab: BOOL);
}

/// La demande vue, et ce qu'on en a déjà fait.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Suivi {
    fenetre: isize,
    depuis: Instant,
    proposee: bool,
}

#[derive(Debug, PartialEq)]
enum Geste {
    Rien,
    Montrer,
    Proposer,
}

/// La décision, PURE. `attente` : la fenêtre d'attente présente, `visible` :
/// l'écran d'approbation n'est pas ouvert.
fn decider(suivi: Option<Suivi>, attente: Option<isize>, visible: bool, maintenant: Instant) -> (Option<Suivi>, Geste) {
    let Some(fenetre) = attente else { return (None, Geste::Rien) };
    match suivi {
        Some(s) if s.fenetre == fenetre => {
            if !s.proposee && visible && maintenant.duration_since(s.depuis) >= DELAI {
                (Some(Suivi { proposee: true, ..s }), Geste::Proposer)
            } else {
                (suivi, Geste::Rien)
            }
        }
        _ => (Some(Suivi { fenetre, depuis: maintenant, proposee: false }), Geste::Montrer),
    }
}

thread_local! {
    static SUIVI: Cell<Option<Suivi>> = const { Cell::new(None) };
    static SONDE: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn attente() -> Option<HWND> {
    unsafe { FindWindowW(w!("$$$Secure UAP Dummy Window Class For Interim Dialog"), None) }.ok()
}

/// Faux quand l'écran d'approbation (le « bureau sécurisé ») est ouvert.
fn bureau_ordinaire() -> bool {
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) } {
        Ok(bureau) => {
            let _ = unsafe { CloseDesktop(bureau) };
            true
        }
        Err(_) => false,
    }
}

fn montrer(fenetre: HWND) {
    let pris = unsafe { SetForegroundWindow(fenetre) }.as_bool();
    if !pris {
        unsafe { SwitchToThisWindow(fenetre, true.into()) };
    }
    crate::diag!("[droits] demande en attente, premier plan demande : {pris}");
}

fn proposer(fenetre: HWND) {
    let cle = fenetre.0 as isize;
    let lance = std::thread::Builder::new().name("demande-droits".into()).spawn(move || {
        let question = crate::ui::langue::traduire("Un programme attend votre autorisation. L'afficher ?");
        let drapeaux = MB_OKCANCEL | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND;
        let reponse = unsafe { MessageBoxW(None, &windows::core::HSTRING::from(&*question), w!("NeuraDesk"), drapeaux) };
        let fenetre = HWND(cle as *mut _);
        if reponse == IDOK && unsafe { IsWindow(Some(fenetre)) }.as_bool() {
            montrer(fenetre);
        }
    });
    if let Err(e) = lance {
        crate::diag!("[droits] fil non lance : {e}");
    }
}

/// À appeler dans la boucle : elle ne sonde que deux fois par seconde.
pub fn surveiller() {
    let maintenant = Instant::now();
    if SONDE.with(|s| s.get().is_some_and(|t| maintenant.duration_since(t) < PAS)) {
        return;
    }
    SONDE.with(|s| s.set(Some(maintenant)));
    let fenetre = attente();
    if fenetre.is_none() {
        SUIVI.with(|s| s.set(None));
        return;
    }
    if !crate::config::load_bool_setting_or(REGLAGE, true) {
        return;
    }
    let (suivi, geste) = decider(SUIVI.with(Cell::get), fenetre.map(|f| f.0 as isize), bureau_ordinaire(), maintenant);
    SUIVI.with(|s| s.set(suivi));
    match (geste, fenetre) {
        (Geste::Montrer, Some(f)) => montrer(f),
        (Geste::Proposer, Some(f)) => proposer(f),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn montre_une_fois_puis_propose_une_fois() {
        let t = Instant::now();
        let (s, g) = decider(None, Some(1), true, t);
        assert_eq!(g, Geste::Montrer);
        let (s, g) = decider(s, Some(1), true, t + Duration::from_secs(1));
        assert_eq!(g, Geste::Rien);
        let (s, g) = decider(s, Some(1), true, t + DELAI);
        assert_eq!(g, Geste::Proposer);
        assert_eq!(decider(s, Some(1), true, t + DELAI * 9).1, Geste::Rien, "une seule boîte");
        assert_eq!(decider(s, Some(2), true, t + DELAI * 9).1, Geste::Montrer, "une autre demande");
        assert_eq!(decider(s, None, true, t).0, None);
    }

    #[test]
    fn ne_propose_rien_pendant_l_ecran_d_approbation() {
        let t = Instant::now();
        let (s, _) = decider(None, Some(1), true, t);
        assert_eq!(decider(s, Some(1), false, t + DELAI).1, Geste::Rien);
    }
}
