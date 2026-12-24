//! **CTRL + ALT + MAJ + N OUVRE LES RÉGLAGES** — DEMANDE (2026-12-24) : un accès qui ne dépend d'aucune barre.
//! Avec Maj, parce que Ctrl+Alt+lettre est AltGr sur un clavier AZERTY. Les menus (clic droit sur le logo, bouton
//! d'alimentation) posent la même demande, que la boucle de `app::run` lit à un seul endroit.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_N};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const ID_RACCOURCI: i32 = 0x4E52;

static DEMARRE: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);

pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("raccourci-reglages".into()).spawn(|| {
        let modificateurs = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        // SAFETY : appel Win32 sans pointeur, sur le fil qui lira ses messages.
        if let Err(erreur) = unsafe { RegisterHotKey(None, ID_RACCOURCI, modificateurs, u32::from(VK_N.0)) } {
            crate::diag!("[raccourci] Ctrl+Alt+Maj+N refuse : {erreur}");
            return;
        }
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY && message.wParam.0 as i32 == ID_RACCOURCI {
                demander();
            }
        }
    });
    if let Err(erreur) = lance {
        crate::diag!("[raccourci] le fil n'a pas pu demarrer : {erreur}");
    }
}

pub fn demander() {
    DEMANDE.store(true, Ordering::SeqCst);
}

/// Vrai UNE fois par demande.
pub fn prise() -> bool {
    DEMANDE.swap(false, Ordering::SeqCst)
}
