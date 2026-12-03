//! **CTRL + ALT + L LIT LA SÉLECTION À VOIX HAUTE** — DEMANDE (2026-12-03) : « lire la sélection »,
//! touche globale à choisir. Choix : `Ctrl+Alt+L` (L comme « lire »), qui ne heurte aucun
//! raccourci courant de Windows ; il ne démarre que si l'applet « Lecture à voix haute » est
//! allumée, et s'il est déjà pris l'échec est écrit au journal, une seule fois.
//!
//! Comment : le fil attend que les touches soient RELÂCHÉES (sinon la copie partirait en
//! `Ctrl+Alt+C`), envoie `Ctrl+C` à la fenêtre au premier plan, attend que le presse-papiers
//! change (numéro de séquence), puis lit son texte.
//!
//! ⚠️ **LA SÉLECTION RESTE DANS LE PRESSE-PAPIERS**, comme après un copier ordinaire : elle entre
//! aussi dans l'historique. C'est le prix d'une lecture qui marche dans toute application.
//! ⛔ Rien n'est lu si rien n'a changé (pas de sélection) : on ne relit pas l'ancien contenu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_L, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const ID_RACCOURCI: i32 = 0x4E4C;
const ATTENTE_RELACHEMENT: Duration = Duration::from_millis(1000);
const ATTENTE_COPIE: Duration = Duration::from_millis(600);
const PAS: Duration = Duration::from_millis(15);

static DEMARRE: AtomicBool = AtomicBool::new(false);

pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("raccourci-lecture".into()).spawn(|| {
        // SAFETY : appel Win32 sans pointeur, sur le fil qui lira ses messages.
        let pris = unsafe { RegisterHotKey(None, ID_RACCOURCI, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(VK_L.0)) };
        if let Err(erreur) = pris {
            crate::diag!("[raccourci] Ctrl+Alt+L refuse (deja pris ?) : {erreur}");
            return;
        }
        crate::diag!("[raccourci] Ctrl+Alt+L enregistre : il lit la selection a voix haute");
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY && message.wParam.0 as i32 == ID_RACCOURCI {
                lire_la_selection();
            }
        }
    });
    if let Err(erreur) = lance {
        crate::diag!("[raccourci] le fil de lecture n'a pas pu demarrer : {erreur}");
    }
}

fn touche_enfoncee(vk: VIRTUAL_KEY) -> bool {
    // SAFETY : lecture d'état sans pointeur.
    (unsafe { GetAsyncKeyState(i32::from(vk.0)) } as u16 & 0x8000) != 0
}

fn attendre(condition: impl Fn() -> bool, delai: Duration) -> bool {
    let debut = Instant::now();
    while !condition() {
        if debut.elapsed() >= delai {
            return false;
        }
        std::thread::sleep(PAS);
    }
    true
}

fn touche(vk: VIRTUAL_KEY, relache: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if relache { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn lire_la_selection() {
    // Les modificateurs de NOTRE raccourci doivent être relâchés, sinon la copie devient Ctrl+Alt+C.
    let relaches = attendre(|| !touche_enfoncee(VK_CONTROL) && !touche_enfoncee(VK_MENU) && !touche_enfoncee(VK_L), ATTENTE_RELACHEMENT);
    if !relaches {
        crate::diag!("[raccourci] touches non relachees : lecture de la selection abandonnee");
        return;
    }
    // SAFETY : lecture d'un compteur, sans pointeur.
    let avant = unsafe { GetClipboardSequenceNumber() };
    let entrees = [touche(VK_CONTROL, false), touche(VK_C, false), touche(VK_C, true), touche(VK_CONTROL, true)];
    // SAFETY : tableau d'`INPUT` valide pendant l'appel ; taille de la structure passée.
    let envoyees = unsafe { SendInput(&entrees, std::mem::size_of::<INPUT>() as i32) };
    if envoyees as usize != entrees.len() {
        crate::diag!("[raccourci] Ctrl+C non envoye ({envoyees}/{})", entrees.len());
        return;
    }
    // SAFETY : idem.
    if !attendre(|| unsafe { GetClipboardSequenceNumber() } != avant, ATTENTE_COPIE) {
        crate::diag!("[raccourci] rien n'a ete copie : pas de selection ?");
        return;
    }
    if let Some(texte) = crate::win32::clipboard::read_text() {
        crate::win32::lecture_voix::lire_selection(&texte);
    }
}
