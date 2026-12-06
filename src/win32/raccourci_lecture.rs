//! **LES RACCOURCIS GLOBAUX DE LA LECTURE À VOIX HAUTE** — DEMANDES (2026-12-03) « lire la
//! sélection », puis (2026-12-06) « lire OU enregistrer en MP3 un texte surligné dans n'importe
//! quelle application, avec un raccourci proposé dans les réglages du remappage de touches ».
//!
//! * **Lire la sélection** : `Ctrl+Alt+L` par défaut ;
//! * **Enregistrer la sélection en MP3** : `Ctrl+Alt+M` par défaut, dans `Musique\NeuraDesk`, avec un
//!   toast (cliquer ouvre le fichier, un bouton ouvre le dossier) — pas de boîte de dialogue : elle
//!   volerait le premier plan à l'application où l'on lit.
//!
//! Les deux se CHOISISSENT dans Réglages → Remappage de touches (`lecture_voix_reglages`) ; `aucun`
//! en désactive un. Ils ne démarrent que si l'applet « Lecture à voix haute » est allumée, et un
//! raccourci déjà pris par une autre application est refusé (l'état est montré dans les Réglages).
//!
//! Comment : le fil attend que les touches soient RELÂCHÉES (sinon la copie partirait en
//! `Ctrl+Alt+C`), envoie `Ctrl+C` à la fenêtre au premier plan, attend que le presse-papiers
//! change (numéro de séquence), puis lit son texte.
//!
//! ⚠️ **LA SÉLECTION RESTE DANS LE PRESSE-PAPIERS**, comme après un copier ordinaire : elle entre
//! aussi dans l'historique. C'est le prix d'une lecture qui marche dans toute application.
//! ⛔ Rien n'est lu si rien n'a changé (pas de sélection) : on ne relit pas l'ancien contenu.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VIRTUAL_KEY,
    VK_C, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_USER,
};

use crate::win32::remappage_touches::{lire_combinaison, Touche};

const ID_LIRE: i32 = 0x4E4C;
const ID_MP3: i32 = 0x4E4D;
const WM_RECHARGER: u32 = WM_USER + 7;
const ATTENTE_RELACHEMENT: Duration = Duration::from_millis(1000);
const ATTENTE_COPIE: Duration = Duration::from_millis(600);
const PAS: Duration = Duration::from_millis(15);

pub const DEFAUT_LIRE: &str = "Ctrl+Alt+L";
pub const DEFAUT_MP3: &str = "Ctrl+Alt+M";
/// La valeur écrite pour « pas de raccourci ».
pub const AUCUN: &str = "aucun";

static DEMARRE: AtomicBool = AtomicBool::new(false);
static FIL: AtomicU32 = AtomicU32::new(0);
/// La touche principale de chaque raccourci (lire, mp3), pour attendre son relâchement.
static TOUCHES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// L'état de chaque raccourci pour les Réglages : `actif`, `desactive`, `pris`, `invalide`.
static ETATS: Mutex<[&str; 2]> = Mutex::new(["", ""]);

/// Ce que dit un réglage : `None` → le défaut, `aucun` → désactivé, sinon la combinaison. PUR.
pub fn effectif(choix: &Option<String>, defaut: &str) -> Option<String> {
    match choix.as_deref() {
        None => Some(defaut.to_string()),
        Some(c) if c.eq_ignore_ascii_case(AUCUN) => None,
        Some(c) => Some(c.to_string()),
    }
}

/// **LIT UN RACCOURCI** « Ctrl+Alt+L » → (modificateurs Win32, code de la touche). ⛔ Il faut au
/// moins un modificateur (une lettre seule volerait la frappe de toutes les applications), puis UNE
/// touche du clavier qui n'en est pas un. PUR.
pub fn lire_raccourci(texte: &str) -> Result<(u32, u32), String> {
    let touches = lire_combinaison(texte).ok_or_else(|| format!("raccourci illisible « {} »", texte.trim()))?;
    let (derniere, modificateurs) = touches.split_last().ok_or("raccourci vide")?;
    let mut mods = 0u32;
    for t in modificateurs {
        mods |= match t {
            Touche::Clavier(0x10 | 0xA0 | 0xA1) => MOD_SHIFT.0,
            Touche::Clavier(0x11 | 0xA2 | 0xA3) => MOD_CONTROL.0,
            Touche::Clavier(0x12 | 0xA4 | 0xA5) => MOD_ALT.0,
            Touche::Clavier(0x5B | 0x5C) => MOD_WIN.0,
            _ => return Err("seuls Ctrl, Alt, Maj et Win peuvent précéder la touche".to_string()),
        };
    }
    if mods == 0 {
        return Err("ajoutez au moins Ctrl, Alt, Maj ou Win".to_string());
    }
    match derniere {
        Touche::Clavier(0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) => Err("la combinaison finit par une touche, pas un modificateur".to_string()),
        Touche::Clavier(code) => Ok((mods, u32::from(*code))),
        Touche::Souris(_) => Err("un bouton de souris ne peut pas servir de raccourci".to_string()),
    }
}

/// Vérifie le couple de choix venu de la page : chacun lisible (ou `aucun`), et pas le même. PUR.
pub fn verifier_les_choix(lire: &str, mp3: &str) -> Result<(), String> {
    for (nom, texte) in [("lire", lire), ("MP3", mp3)] {
        if !texte.eq_ignore_ascii_case(AUCUN) {
            lire_raccourci(texte).map_err(|e| format!("raccourci « {nom} » : {e}"))?;
        }
    }
    let (a, b) = (lire_raccourci(lire), lire_raccourci(mp3));
    if a.is_ok() && a == b {
        return Err("les deux raccourcis ne peuvent pas être identiques".to_string());
    }
    Ok(())
}

fn verrou<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// L'état des deux raccourcis, pour les Réglages.
pub fn etats() -> [&'static str; 2] {
    *verrou(&ETATS)
}

/// Les raccourcis ont changé dans les Réglages : le fil les réenregistre (sans effet s'il n'est pas
/// lancé — il lira les réglages à son démarrage).
pub fn recharger() {
    let fil = FIL.load(Ordering::SeqCst);
    if fil != 0 {
        // SAFETY : message sans pointeur, posté au fil qui possède la file.
        let _ = unsafe { PostThreadMessageW(fil, WM_RECHARGER, Default::default(), Default::default()) };
    }
}

fn enregistrer_tout() {
    let r = crate::win32::lecture_voix::reglages();
    let souhaits = [(ID_LIRE, effectif(&r.raccourci_lire, DEFAUT_LIRE)), (ID_MP3, effectif(&r.raccourci_mp3, DEFAUT_MP3))];
    let mut etats = ["desactive"; 2];
    for (i, (id, texte)) in souhaits.iter().enumerate() {
        // SAFETY : appels Win32 sans pointeur, sur le fil qui lit les messages.
        let _ = unsafe { UnregisterHotKey(None, *id) };
        TOUCHES[i].store(0, Ordering::SeqCst);
        let Some(texte) = texte else { continue };
        etats[i] = match lire_raccourci(texte) {
            Err(e) => {
                crate::diag!("[raccourci] {texte} invalide : {e}");
                "invalide"
            }
            Ok((mods, vk)) => match unsafe { RegisterHotKey(None, *id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk) } {
                Ok(()) => {
                    TOUCHES[i].store(vk, Ordering::SeqCst);
                    crate::diag!("[raccourci] {texte} enregistre ({})", if i == 0 { "lire la selection" } else { "selection en mp3" });
                    "actif"
                }
                Err(e) => {
                    crate::diag!("[raccourci] {texte} refuse (deja pris ?) : {e}");
                    "pris"
                }
            },
        };
    }
    *verrou(&ETATS) = etats;
}

pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("raccourci-lecture".into()).spawn(|| {
        let mut message = MSG::default();
        // SAFETY : crée la file de messages du fil avant d'annoncer son identifiant.
        unsafe {
            let _ = PeekMessageW(&mut message, None, WM_USER, WM_USER, PM_NOREMOVE);
            FIL.store(GetCurrentThreadId(), Ordering::SeqCst);
        }
        enregistrer_tout();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY {
                match message.wParam.0 as i32 {
                    ID_LIRE => agir(0),
                    ID_MP3 => agir(1),
                    _ => {}
                }
            } else if message.message == WM_RECHARGER {
                enregistrer_tout();
            }
        }
    });
    if let Err(erreur) = lance {
        crate::diag!("[raccourci] le fil de lecture n'a pas pu demarrer : {erreur}");
    }
}

fn touche_enfoncee(vk: u32) -> bool {
    // SAFETY : lecture d'état sans pointeur.
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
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

/// Copie la sélection de la fenêtre au premier plan et rend son texte (`None` : rien n'a changé).
fn copier_la_selection(principale: u32) -> Option<String> {
    // Les modificateurs de NOTRE raccourci doivent être relâchés, sinon la copie devient Ctrl+Alt+C.
    let relaches = attendre(
        || {
            ![VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|v| touche_enfoncee(u32::from(v.0)))
                && (principale == 0 || !touche_enfoncee(principale))
        },
        ATTENTE_RELACHEMENT,
    );
    if !relaches {
        crate::diag!("[raccourci] touches non relachees : copie de la selection abandonnee");
        return None;
    }
    // SAFETY : lecture d'un compteur, sans pointeur.
    let avant = unsafe { GetClipboardSequenceNumber() };
    let entrees = [touche(VK_CONTROL, false), touche(VK_C, false), touche(VK_C, true), touche(VK_CONTROL, true)];
    // SAFETY : tableau d'`INPUT` valide pendant l'appel ; taille de la structure passée.
    let envoyees = unsafe { SendInput(&entrees, std::mem::size_of::<INPUT>() as i32) };
    if envoyees as usize != entrees.len() {
        crate::diag!("[raccourci] Ctrl+C non envoye ({envoyees}/{})", entrees.len());
        return None;
    }
    // SAFETY : idem.
    if !attendre(|| unsafe { GetClipboardSequenceNumber() } != avant, ATTENTE_COPIE) {
        crate::diag!("[raccourci] rien n'a ete copie : pas de selection ?");
        return None;
    }
    crate::win32::clipboard::read_text()
}

/// `0` = lire, `1` = enregistrer en MP3.
fn agir(quoi: usize) {
    let Some(texte) = copier_la_selection(TOUCHES[quoi].load(Ordering::SeqCst)) else { return };
    if quoi == 0 {
        crate::win32::lecture_voix::lire_selection(&texte);
    } else {
        crate::win32::lecture_voix::enregistrer_selection_mp3(&texte);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_raccourcis_par_defaut_se_lisent() {
        assert_eq!(lire_raccourci(DEFAUT_LIRE), Ok((MOD_CONTROL.0 | MOD_ALT.0, u32::from(b'L'))));
        assert_eq!(lire_raccourci(DEFAUT_MP3), Ok((MOD_CONTROL.0 | MOD_ALT.0, u32::from(b'M'))));
        assert_eq!(lire_raccourci("Maj+Win+F9"), Ok((MOD_SHIFT.0 | MOD_WIN.0, 0x78)));
    }

    #[test]
    fn un_raccourci_sans_modificateur_ou_mal_forme_est_refuse() {
        assert!(lire_raccourci("L").is_err(), "une lettre seule volerait la frappe partout");
        assert!(lire_raccourci("F9").is_err());
        assert!(lire_raccourci("Ctrl+Alt").is_err(), "finit par un modificateur");
        assert!(lire_raccourci("L+Ctrl").is_err(), "un modificateur doit précéder");
        assert!(lire_raccourci("Ctrl+Truc").is_err());
        assert!(lire_raccourci("").is_err());
        assert!(lire_raccourci("Ctrl+X1").is_err(), "pas de souris");
    }

    #[test]
    fn les_choix_se_verifient_ensemble() {
        assert!(verifier_les_choix("Ctrl+Alt+L", "Ctrl+Alt+M").is_ok());
        assert!(verifier_les_choix("Ctrl+Alt+L", "aucun").is_ok());
        assert!(verifier_les_choix("aucun", "AUCUN").is_ok());
        assert!(verifier_les_choix("Ctrl+Alt+L", "ctrl+alt+l").is_err(), "identiques");
        assert!(verifier_les_choix("L", "Ctrl+Alt+M").is_err());
    }

    #[test]
    fn un_choix_absent_vaut_le_defaut_et_aucun_desactive() {
        assert_eq!(effectif(&None, DEFAUT_LIRE).as_deref(), Some(DEFAUT_LIRE));
        assert_eq!(effectif(&Some("aucun".into()), DEFAUT_LIRE), None);
        assert_eq!(effectif(&Some("Ctrl+Maj+Y".into()), DEFAUT_LIRE).as_deref(), Some("Ctrl+Maj+Y"));
    }
}
