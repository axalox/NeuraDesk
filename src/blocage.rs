//! **RELANCE SUR BLOCAGE** — quand NeuraDesk est figé pour de bon, il se relance (idée de `ReShell/watchdog.rs`
//! de WinRust, <https://github.com/HuhDept/WinRust>, Apache-2.0 : un garde qui remet la barre en route).
//!
//! ## Qu'est-ce qu'un « blocage » ?
//! Les fenêtres du fil principal ne traitent plus leurs messages — le critère de Windows lui-même
//! (`IsHungAppWindow` : « ne répond pas », cinq secondes sans pomper). ⛔ **PAS « la boucle n'a pas battu »** :
//! un menu natif ouvert, un glissement de fenêtre ou un dialogue modal arrêtent la boucle principale sans que
//! l'application soit figée (leurs boucles à eux pompent les messages). Se fier au battement tuerait une
//! application qui attend l'utilisateur.
//!
//! ## Garde-fous
//! - **`SEUIL_S` (90 s) de blocage CONTINU**, relevé toutes les `PERIODE` ; un seul relevé sain remet le compte à zéro.
//! - **Veille / hibernation** : un écart d'horloge entre deux relevés (> `SAUT_MAX_S`) remet le compte à zéro — la
//!   machine dormait, l'application n'était pas figée.
//! - **Aucune fenêtre** (démarrage) : jamais « bloqué ».
//! - Le plafond commun des relances (`plantages::relancer_si_permis` : 3 en 5 minutes) ; au-delà, l'application
//!   figée est LAISSÉE à l'utilisateur plutôt que tuée en boucle.
//! - Désactivable : `NEURADESK_SANS_RELANCE`.
//!
//! Le fil de garde ne touche à aucun état de l'application : il lit l'état des fenêtres, journalise, lance la
//! relève (qui attend la mort de celle-ci) puis termine son propre processus.

use std::time::{Duration, SystemTime};

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, IsHungAppWindow};

const PERIODE: Duration = Duration::from_secs(5);
const SEUIL_S: u64 = 90;
const SAUT_MAX_S: u64 = 15;

/// Le verdict d'un relevé : `(nouveau compte de relevés figés consécutifs, déclencher maintenant ?)`.
/// Déclenche UNE fois, au relevé où le compte atteint `necessaires` : un blocage qui dure ne relance pas en boucle.
fn decider(consecutifs: u32, fige: bool, ecart_s: u64, necessaires: u32) -> (u32, bool) {
    if ecart_s > SAUT_MAX_S || !fige {
        return (0, false);
    }
    let n = consecutifs.saturating_add(1);
    (n, n == necessaires)
}

struct Sonde {
    fenetres: u32,
    figees: u32,
}

unsafe extern "system" fn compter(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY : `lparam` est l'adresse d'une `Sonde` vivante pendant `EnumThreadWindows` (appel synchrone).
    let sonde = unsafe { &mut *(lparam.0 as *mut Sonde) };
    sonde.fenetres += 1;
    // SAFETY : `hwnd` vient de l'énumération ; la fonction ne fait que lire l'état de la file.
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        sonde.figees += 1;
    }
    BOOL(1)
}

/// Vrai si le fil `fil` a des fenêtres ET que Windows en tient au moins une pour « ne répond pas ».
fn le_fil_est_fige(fil: u32) -> bool {
    let mut sonde = Sonde { fenetres: 0, figees: 0 };
    // SAFETY : `compter` a la signature attendue ; `sonde` survit à l'appel.
    unsafe {
        let _ = EnumThreadWindows(fil, Some(compter), LPARAM(&mut sonde as *mut Sonde as isize));
    }
    sonde.fenetres > 0 && sonde.figees > 0
}

/// Lance le fil de garde sur le fil APPELANT (celui de la boucle principale). À appeler APRÈS
/// `cef_app::init`, comme `plantages::installer_le_filtre_natif`.
pub fn installer() {
    // SAFETY : sans argument pointeur.
    let fil_principal = unsafe { GetCurrentThreadId() };
    let seuil_s = std::env::var("NEURADESK_DEBUG_BLOCAGE_SEUIL").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(SEUIL_S);
    let necessaires = (seuil_s / PERIODE.as_secs()).max(1) as u32;
    levier_de_blocage(fil_principal);
    let _ = std::thread::Builder::new().name("garde-blocage".into()).spawn(move || {
        let mut consecutifs = 0u32;
        let mut precedent = SystemTime::now();
        loop {
            std::thread::sleep(PERIODE);
            let maintenant = SystemTime::now();
            // Une horloge qui recule compte comme un saut : on repart de zéro.
            let ecart_s = maintenant.duration_since(precedent).map(|d| d.as_secs()).unwrap_or(u64::MAX);
            precedent = maintenant;
            let (nouveau, declencher) = decider(consecutifs, le_fil_est_fige(fil_principal), ecart_s.saturating_sub(PERIODE.as_secs()), necessaires);
            consecutifs = nouveau;
            if declencher {
                reagir(seuil_s);
            }
        }
    });
}

/// L'application est figée depuis `seuil_s` secondes : relève, puis fin de CE processus (la relève l'attend).
fn reagir(seuil_s: u64) {
    crate::plantages::noter(&format!("BLOCAGE : les fenêtres ne répondent plus depuis {seuil_s} s"));
    if crate::plantages::relancer_si_permis("blocage") {
        // Fin brutale : le fil principal est figé, aucune sortie propre n'est possible. Les sous-processus
        // (CEF…) meurent avec nous (objet de travail, voir `cef_app::contain_child_processes`).
        // SAFETY : termine NOTRE processus, volontairement.
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), 0xB10C_0001);
        }
    }
}

/// ⚠️ **LEVIER DE VÉRIFICATION** — `NEURADESK_DEBUG_BLOCAGE=<secondes>` SUSPEND le fil principal après ce délai
/// (jamais repris) : ses fenêtres ne pompent plus, exactement comme un vrai blocage. À combiner avec
/// `NEURADESK_DEBUG_BLOCAGE_SEUIL=<secondes>` pour ne pas attendre 90 s.
fn levier_de_blocage(fil_principal: u32) {
    use windows::Win32::System::Threading::{OpenThread, SuspendThread, THREAD_SUSPEND_RESUME};
    let Some(secondes) = std::env::var("NEURADESK_DEBUG_BLOCAGE").ok().and_then(|s| s.trim().parse::<u64>().ok()) else {
        return;
    };
    let _ = std::thread::Builder::new().name("levier-blocage".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(secondes));
        // SAFETY : suspend volontairement le fil principal ; la poignée reste ouverte (le fil ne reprend jamais).
        unsafe {
            if let Ok(fil) = OpenThread(THREAD_SUSPEND_RESUME, false, fil_principal) {
                SuspendThread(fil);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_blocage_ne_declenche_qu_apres_le_nombre_de_releves_requis() {
        let mut n = 0;
        let mut declenchements = 0;
        for _ in 0..30 {
            let (nouveau, d) = decider(n, true, 0, 18);
            n = nouveau;
            declenchements += d as u32;
        }
        assert_eq!(declenchements, 1, "UNE seule fois, même si le blocage dure");
        assert_eq!(n, 30);
    }

    #[test]
    fn un_releve_sain_remet_le_compte_a_zero() {
        assert_eq!(decider(17, false, 0, 18), (0, false));
        assert_eq!(decider(17, true, 0, 18), (18, true), "sans interruption, le 18e déclenche");
    }

    #[test]
    fn une_veille_remet_le_compte_a_zero_meme_figee() {
        assert_eq!(decider(17, true, SAUT_MAX_S + 1, 18), (0, false), "la machine dormait, pas l'application");
    }

    #[test]
    fn un_fil_sans_fenetre_n_est_jamais_bloque() {
        // Le fil de ce test n'a aucune fenêtre.
        assert!(!le_fil_est_fige(unsafe { GetCurrentThreadId() }));
    }
}
