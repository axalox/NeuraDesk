//! **LES FUSEAUX HORAIRES PAR LEUR NOM**, d'après l'ICU livré avec Windows : aucune table à embarquer.
//! Sert à l'import `.ics`, où une heure est écrite en UTC (`…Z`) ou dans un fuseau nommé (`TZID=`).
//! Les instants sont comptés en MINUTES depuis le 1ᵉʳ janvier 1970 ; le décalage est celui de la DATE
//! convertie (été ou hiver), jamais celui d'aujourd'hui.
//!
//! Repris de l'idée de `src/calendar/zone.rs` de `Rover1218/PixelPerch` (MIT), voir `THIRD-PARTY-NOTICES.md`.

use core::ffi::c_void;
use windows::core::PCSTR;
use windows::Win32::Globalization::{
    ucal_close, ucal_get, ucal_getCanonicalTimeZoneID, ucal_getTimeZoneIDForWindowsID, ucal_open, ucal_setMillis,
    UCAL_DST_OFFSET, UCAL_GREGORIAN, UCAL_ZONE_OFFSET, U_ZERO_ERROR,
};

const NOM_MAX: usize = 64;
const UN_JOUR: i64 = 24 * 60;

/// Un fuseau que Windows connaît, refermé à la sortie de portée.
pub struct Fuseau(*mut *mut c_void);

impl Drop for Fuseau {
    fn drop(&mut self) {
        // SAFETY : rendu par `ucal_open`, fermé une seule fois.
        unsafe { ucal_close(self.0) }
    }
}

impl Fuseau {
    /// Le fuseau réglé sur ce PC.
    pub fn du_pc() -> Option<Fuseau> {
        Fuseau::ouvrir(&[])
    }

    /// Par son nom IANA (`Europe/Paris`) ou Windows (`Romance Standard Time`, ce qu'écrit Outlook).
    /// ⛔ ICU ouvre un nom inconnu en GMT SANS ERREUR : le nom est donc vérifié avant.
    pub fn nomme(nom: &str) -> Option<Fuseau> {
        let large: Vec<u16> = nom.encode_utf16().collect();
        if large.is_empty() || large.len() > NOM_MAX {
            return None;
        }
        if connu(&large) {
            return Fuseau::ouvrir(&large);
        }
        let mut sortie = [0u16; NOM_MAX];
        let mut etat = U_ZERO_ERROR;
        // SAFETY : les deux tampons vivent pendant l'appel, leurs tailles sont données.
        let n = unsafe {
            ucal_getTimeZoneIDForWindowsID(large.as_ptr(), large.len() as i32, PCSTR::null(), sortie.as_mut_ptr(), NOM_MAX as i32, &mut etat)
        };
        (etat.0 <= 0 && n > 0).then(|| Fuseau::ouvrir(&sortie[..(n as usize).min(NOM_MAX)])).flatten()
    }

    fn ouvrir(nom: &[u16]) -> Option<Fuseau> {
        let mut etat = U_ZERO_ERROR;
        let pointeur = if nom.is_empty() { std::ptr::null() } else { nom.as_ptr() };
        // SAFETY : `nom` vit pendant l'appel ; un pointeur nul demande le fuseau du PC.
        let calendrier = unsafe { ucal_open(pointeur, nom.len() as i32, PCSTR(c"en".as_ptr().cast()), UCAL_GREGORIAN, &mut etat) };
        (etat.0 <= 0 && !calendrier.is_null()).then(|| Fuseau(calendrier))
    }

    /// L'avance de ce fuseau sur UTC, en minutes, à l'instant UTC donné.
    fn avance(&self, utc: i64) -> Option<i64> {
        let mut etat = U_ZERO_ERROR;
        // SAFETY : calendrier ouvert par `ouvrir`, utilisé sur ce seul fil (`Fuseau` n'est pas `Send`).
        let ms = unsafe {
            ucal_setMillis(self.0, (utc * 60_000) as f64, &mut etat);
            ucal_get(self.0.cast_const().cast(), UCAL_ZONE_OFFSET, &mut etat)
                + ucal_get(self.0.cast_const().cast(), UCAL_DST_OFFSET, &mut etat)
        };
        (etat.0 <= 0).then(|| i64::from(ms) / 60_000)
    }

    /// Ce que montrent les horloges de ce fuseau à l'instant UTC donné.
    pub fn horloge(&self, utc: i64) -> Option<i64> {
        Some(utc + self.avance(utc)?)
    }

    /// L'instant UTC où les horloges de ce fuseau montrent `local`. Une heure montrée deux fois
    /// (passage à l'heure d'hiver) prend la première ; une heure sautée est repoussée d'autant.
    pub fn utc(&self, local: i64) -> Option<i64> {
        let autour = [self.avance(local - UN_JOUR)?, self.avance(local + UN_JOUR)?];
        let exact = autour.into_iter().map(|a| local - a).filter(|u| self.horloge(*u) == Some(local)).min();
        Some(exact.unwrap_or(local - autour[0]))
    }
}

/// `true` si `nom` est un identifiant IANA que Windows connaît.
fn connu(nom: &[u16]) -> bool {
    let mut sortie = [0u16; NOM_MAX];
    let (mut systeme, mut etat) = (0i8, U_ZERO_ERROR);
    // SAFETY : les tampons vivent pendant l'appel, leurs tailles sont données.
    unsafe {
        ucal_getCanonicalTimeZoneID(nom.as_ptr(), nom.len() as i32, sortie.as_mut_ptr(), NOM_MAX as i32, &mut systeme, &mut etat);
    }
    etat.0 <= 0
}
