//! **ALT + ESPACE OUVRE LA RECHERCHE** — DEMANDE (2026-12-03), idée n°5 du relevé de PearUI :
//! « Alt+Espace ouvre une recherche unique ». Un raccourci GLOBAL : il marche quelle que soit
//! la fenêtre au premier plan.
//!
//! * Un fil à lui enregistre le raccourci (`RegisterHotKey` sans fenêtre : `WM_HOTKEY` arrive
//!   dans la file de CE fil) et pose un drapeau ; la boucle de `app::run` le lit (`prise`) et
//!   ouvre le panneau. Le fil du dessin ne touche donc jamais à la file de ce raccourci.
//! * ⚠️ **ALT+ESPACE EST AUSSI LE MENU SYSTÈME DES FENÊTRES** : une fois enregistré, il ne
//!   l'ouvre plus nulle part tant que NeuraDesk tourne. C'est le prix du raccourci, et la
//!   raison pour laquelle il ne démarre que si l'applet « Recherche » est allumée.
//! * ⚠️ **S'IL EST DÉJÀ PRIS** (PowerToys Run, un autre lanceur), l'enregistrement échoue :
//!   c'est écrit au journal, une seule fois, et rien d'autre ne change. Le clic sur l'icône
//!   reste là.
//! * `MOD_NOREPEAT` : maintenir les touches n'ouvre ni ne ferme dix fois le panneau.
//! * ⛔ Éteindre l'applet en cours de session ne libère pas le raccourci avant la prochaine
//!   fermeture ; la boucle, elle, ignore alors la demande (voir l'appelant).

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_NOREPEAT, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

/// L'identifiant du raccourci pour CE fil (sans signification hors de lui).
const ID_RACCOURCI: i32 = 0x4E44;

static DEMARRE: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);

/// Lance le fil du raccourci — une seule fois, quels que soient les appels.
pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("raccourci-recherche".into()).spawn(|| {
        // SAFETY : appel Win32 sans pointeur, sur le fil qui lira ses messages.
        let pris = unsafe { RegisterHotKey(None, ID_RACCOURCI, MOD_ALT | MOD_NOREPEAT, u32::from(VK_SPACE.0)) };
        if let Err(erreur) = pris {
            crate::diag!("[raccourci] Alt+Espace refuse (deja pris par une autre application ?) : {erreur}");
            return;
        }
        crate::diag!("[raccourci] Alt+Espace enregistre : il ouvre la recherche");
        let mut message = MSG::default();
        // `GetMessageW` rend 0 à `WM_QUIT`, -1 sur erreur : on sort dans les deux cas.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY && message.wParam.0 as i32 == ID_RACCOURCI {
                DEMANDE.store(true, Ordering::SeqCst);
            }
        }
    });
    if let Err(erreur) = lance {
        crate::diag!("[raccourci] le fil n'a pas pu demarrer : {erreur}");
    }
}

/// Vrai UNE fois par pression : la demande est consommée en la lisant.
pub fn prise() -> bool {
    DEMANDE.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⛔ **UNE PRESSION, UNE OUVERTURE** : lue deux fois, la demande ne doit pas ouvrir
    /// (puis refermer) le panneau à l'image suivante.
    #[test]
    fn une_pression_n_est_lue_qu_une_fois() {
        DEMANDE.store(true, Ordering::SeqCst);
        assert!(prise(), "la première lecture voit la pression");
        assert!(!prise(), "la seconde ne la revoit pas");
    }

    #[test]
    fn sans_pression_rien_n_est_lu() {
        DEMANDE.store(false, Ordering::SeqCst);
        assert!(!prise());
    }
}
