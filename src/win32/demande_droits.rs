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

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClassNameW, IsWindow, MessageBoxW, SetForegroundWindow, IDOK, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND,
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

const CLASSE: PCWSTR = w!("$$$Secure UAP Dummy Window Class For Interim Dialog");

fn attente() -> Option<HWND> {
    unsafe { FindWindowW(CLASSE, None) }.ok()
}

fn classe_d_attente(classe: &[u16]) -> bool {
    classe == unsafe { CLASSE.as_wide() }
}

/// Cette fenêtre est-elle une demande en attente ? La barre la montre
/// (`app_identity`) et un clic la fait venir (`appicon::focus_window`).
pub fn est_la_fenetre(hwnd: HWND) -> bool {
    let mut tampon = [0u16; 80];
    let n = unsafe { GetClassNameW(hwnd, &mut tampon) };
    classe_d_attente(&tampon[..n.max(0) as usize])
}

/// L'identité affichée : `consent.exe` tourne en système, son processus ne se
/// laisse pas lire.
pub fn executable() -> (String, String) {
    let racine = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    ("consent.exe".into(), format!(r"{racine}\System32\consent.exe"))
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

pub fn montrer(fenetre: HWND) {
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
    fn la_classe_d_attente_est_reconnue_en_entier() {
        let entiere: Vec<u16> = "$$$Secure UAP Dummy Window Class For Interim Dialog".encode_utf16().collect();
        assert!(classe_d_attente(&entiere));
        assert!(!classe_d_attente(&entiere[..10]));
        assert!(!classe_d_attente(&[]));
    }

    #[test]
    fn ne_propose_rien_pendant_l_ecran_d_approbation() {
        let t = Instant::now();
        let (s, _) = decider(None, Some(1), true, t);
        assert_eq!(decider(s, Some(1), false, t + DELAI).1, Geste::Rien);
    }
}
