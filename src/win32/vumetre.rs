//! **LE VUMÈTRE DE LA SORTIE** — la crête de la sortie par défaut (`IAudioMeterInformation::
//! GetPeakValue`), montrée par le panneau Son. ⛔ Mesuré SEULEMENT panneau visible (voir
//! `cef_sound::poll`) ; l'interface est relâchée à la fermeture ([`oublier`]).

use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// La sortie par défaut peut changer panneau ouvert : on la redemande à ce rythme.
const RELIRE_LA_SORTIE: Duration = Duration::from_secs(1);
/// Le bas de l'échelle affichée.
const PLANCHER_DB: f32 = -60.0;

thread_local! {
    static COMPTEUR: RefCell<Option<(Instant, IAudioMeterInformation)>> = const { RefCell::new(None) };
}

fn ouvrir() -> Option<IAudioMeterInformation> {
    // SAFETY : COM initialisé sur le fil principal (voir `main`).
    unsafe {
        let enumerateur: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let sortie = enumerateur.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        sortie.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok()
    }
}

/// La crête actuelle (0 à 1), ou `None` sans sortie.
pub fn crete() -> Option<f32> {
    COMPTEUR.with(|c| {
        let mut c = c.borrow_mut();
        if !c.as_ref().is_some_and(|(quand, _)| quand.elapsed() < RELIRE_LA_SORTIE) {
            *c = ouvrir().map(|compteur| (Instant::now(), compteur));
        }
        // SAFETY : interface valide tant qu'elle est gardée ici.
        c.as_ref().and_then(|(_, compteur)| unsafe { compteur.GetPeakValue().ok() })
    })
}

pub fn oublier() {
    COMPTEUR.with(|c| c.borrow_mut().take());
}

/// PURE : la crête en pourcentage de la barre, sur une échelle en décibels (linéaire, la barre ne
/// bougerait presque pas aux niveaux courants).
pub fn niveau(crete: f32) -> u8 {
    if !crete.is_finite() || crete <= 0.0 {
        return 0;
    }
    let db = 20.0 * crete.log10();
    ((db - PLANCHER_DB) / -PLANCHER_DB * 100.0).round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::niveau;

    #[test]
    fn la_barre_suit_les_decibels() {
        assert_eq!(niveau(1.0), 100);
        assert_eq!(niveau(2.0), 100);
        assert_eq!(niveau(0.1), 67, "-20 dB");
        assert_eq!(niveau(0.001), 0, "-60 dB : le plancher");
        assert_eq!(niveau(0.0), 0);
        assert_eq!(niveau(f32::NAN), 0);
    }
}
