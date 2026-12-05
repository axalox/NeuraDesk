//! ⭐ **LES RACCOURCIS GLOBAUX DU REMAPPAGE** (lot 11, 2026-12-05) — fonctionnent quelle que soit la
//! fenêtre au premier plan, même quand le remappage est éteint (ils ne passent PAS par le crochet) :
//!
//! * **Ctrl + Alt + Maj + T** : allume (dernier mode) ou éteint le remappage ;
//! * **Ctrl + Alt + Maj + C** : passe à la configuration SUIVANTE (dans l'ordre alphabétique, en
//!   rebouclant).
//!
//! Même montage que `raccourci_recherche` : un fil à lui enregistre les raccourcis (`RegisterHotKey`
//! sans fenêtre) et pose des drapeaux que `remappage::suivre` lit à chaque image. Ils ne démarrent que
//! si l'applet est visible. ⚠️ Un raccourci déjà pris par une autre application n'est pas enregistré :
//! c'est écrit au journal, l'autre reste disponible. ⛔ Le secours Ctrl+Maj+Alt+Échap est distinct.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const ID_BASCULE: i32 = 0x4E50;
const ID_SUIVANTE: i32 = 0x4E51;
const TOUCHE_T: u32 = 0x54;
const TOUCHE_C: u32 = 0x43;

static DEMARRE: AtomicBool = AtomicBool::new(false);
static BASCULE: AtomicBool = AtomicBool::new(false);
static SUIVANTE: AtomicBool = AtomicBool::new(false);

/// Lance le fil des raccourcis — une seule fois, quels que soient les appels.
pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("raccourcis-remappage".into()).spawn(|| {
        let modificateurs = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        let mut pris = 0;
        for (id, vk, nom) in [(ID_BASCULE, TOUCHE_T, "Ctrl+Alt+Maj+T"), (ID_SUIVANTE, TOUCHE_C, "Ctrl+Alt+Maj+C")] {
            // SAFETY : appel Win32 sans pointeur, sur le fil qui lira ses messages.
            match unsafe { RegisterHotKey(None, id, modificateurs, vk) } {
                Ok(()) => pris += 1,
                Err(e) => crate::diag!("[raccourcis remappage] {nom} refuse (deja pris ?) : {e}"),
            }
        }
        if pris == 0 {
            return;
        }
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY {
                match message.wParam.0 as i32 {
                    ID_BASCULE => BASCULE.store(true, Ordering::SeqCst),
                    ID_SUIVANTE => SUIVANTE.store(true, Ordering::SeqCst),
                    _ => {}
                }
            }
        }
    });
    if let Err(e) = lance {
        crate::diag!("[raccourcis remappage] le fil n'a pas pu demarrer : {e}");
    }
}

/// Vrai UNE fois par pression sur « allumer / éteindre ».
pub fn prise_bascule() -> bool {
    BASCULE.swap(false, Ordering::SeqCst)
}

/// Vrai UNE fois par pression sur « configuration suivante ».
pub fn prise_suivante() -> bool {
    SUIVANTE.swap(false, Ordering::SeqCst)
}

/// La configuration qui suit `active` dans `liste` (triée), en rebouclant. `None` s'il n'y a rien à
/// changer (liste vide, ou une seule configuration). Une `active` inconnue donne la première. PUR.
pub fn configuration_suivante(liste: &[String], active: &str) -> Option<String> {
    if liste.len() < 2 {
        return None;
    }
    let ficher = |n: &str| crate::win32::remappage_configs::ficher(n).unwrap_or_else(|| n.to_string());
    let actuelle = ficher(active);
    let suivant = match liste.iter().position(|n| ficher(n) == actuelle) {
        Some(i) => (i + 1) % liste.len(),
        None => 0,
    };
    Some(liste[suivant].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noms(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn la_suivante_reboucle_a_la_fin() {
        let l = noms(&["Jeu", "Travail", "Web"]);
        assert_eq!(configuration_suivante(&l, "Jeu").as_deref(), Some("Travail"));
        assert_eq!(configuration_suivante(&l, "Travail").as_deref(), Some("Web"));
        assert_eq!(configuration_suivante(&l, "Web").as_deref(), Some("Jeu"));
    }

    #[test]
    fn rien_a_changer_avec_zero_ou_une_configuration() {
        assert_eq!(configuration_suivante(&[], "A"), None);
        assert_eq!(configuration_suivante(&noms(&["Seule"]), "Seule"), None);
    }

    #[test]
    fn une_active_inconnue_donne_la_premiere() {
        assert_eq!(configuration_suivante(&noms(&["A", "B"]), "Fantome").as_deref(), Some("A"));
        assert_eq!(configuration_suivante(&noms(&["A", "B"]), "").as_deref(), Some("A"));
    }

    #[test]
    fn chaque_pression_n_est_lue_qu_une_fois() {
        BASCULE.store(true, Ordering::SeqCst);
        SUIVANTE.store(true, Ordering::SeqCst);
        assert!(prise_bascule() && !prise_bascule());
        assert!(prise_suivante() && !prise_suivante());
    }
}
