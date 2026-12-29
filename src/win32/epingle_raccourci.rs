//! **LA SORTIE DU MODE « LES CLICS TRAVERSENT L'ÉPINGLE »** : un raccourci GLOBAL qui rend les clics à toutes les
//! épingles. Une épingle traversable ne reçoit plus ni souris ni clavier ; c'est le seul moyen de la refermer.
//!
//! Même montage que `raccourci_reglages` : un fil à lui enregistre le raccourci (`RegisterHotKey` sans fenêtre) et lit
//! ses messages. Il n'est lié à AUCUNE épingle : en fermer une ne prive pas les autres de leur sortie.
//!
//! Ctrl+Alt+Maj, comme les autres : Ctrl+Alt+lettre est AltGr sur un clavier AZERTY.

use std::sync::{Mutex, OnceLock};

use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const ID_RACCOURCI: i32 = 0x4550;

/// Essayés dans l'ordre : le premier que personne n'a pris.
const CANDIDATS: [(u32, &str); 3] = [(0x45, "Ctrl+Alt+Maj+E"), (0x49, "Ctrl+Alt+Maj+I"), (0x7B, "Ctrl+Alt+Maj+F12")];

/// Les épingles à qui il faudra rendre les clics.
static TRAVERSABLES: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Réserve le raccourci (une seule fois) et rend son nom. `None` : tous sont pris, aucune épingle ne doit devenir
/// traversable.
pub fn reserver() -> Option<&'static str> {
    static NOM: OnceLock<Option<&'static str>> = OnceLock::new();
    *NOM.get_or_init(|| {
        let (rendre, recevoir) = std::sync::mpsc::channel();
        let lance = std::thread::Builder::new().name("raccourci-epingle".into()).spawn(move || {
            let modificateurs = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
            // SAFETY : appel Win32 sans pointeur, sur le fil qui lira ses messages.
            let pris = CANDIDATS
                .iter()
                .find(|(vk, _)| unsafe { RegisterHotKey(None, ID_RACCOURCI, modificateurs, *vk) }.is_ok())
                .map(|(_, nom)| *nom);
            let _ = rendre.send(pris);
            if pris.is_none() {
                crate::diag!("[epingle] aucun raccourci libre pour reprendre les clics");
                return;
            }
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                if message.message == WM_HOTKEY && message.wParam.0 as i32 == ID_RACCOURCI {
                    super::epingle::demander_la_reprise(&prendre());
                }
            }
        });
        if let Err(erreur) = lance {
            crate::diag!("[epingle] le fil du raccourci n'a pas démarré : {erreur}");
            return None;
        }
        recevoir.recv().ok().flatten()
    })
}

pub fn retenir(fenetre: isize) {
    if let Ok(mut liste) = TRAVERSABLES.lock() {
        if !liste.contains(&fenetre) {
            liste.push(fenetre);
        }
    }
}

fn prendre() -> Vec<isize> {
    TRAVERSABLES.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_epingle_est_rendue_une_fois() {
        retenir(1);
        retenir(2);
        retenir(1);
        assert_eq!(prendre(), [1, 2]);
        assert!(prendre().is_empty());
    }
}
