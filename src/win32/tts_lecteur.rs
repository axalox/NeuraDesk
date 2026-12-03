//! Joue un tampon audio mono sur UNE OU PLUSIEURS sorties audio (WASAPI,
//! partagé), pour la lecture à voix haute (voir `win32::tts`).
//!
//! * **Plusieurs sorties à la fois** : le même tampon part sur chacune, un fil
//!   par sortie (casque + entrée virtuelle Voicemeeter, par exemple). Une entrée
//!   virtuelle de Voicemeeter ou de VB-Cable est, pour Windows, un point de
//!   terminaison de RENDU ordinaire : `audio::list_outputs` la liste déjà.
//! * **Pas de rééchantillonnage ici** : on déclare notre format (PCM 16 bits
//!   mono à la cadence de la voix) avec `AUTOCONVERTPCM` et Windows convertit
//!   vers le format de mélange du périphérique (cadence, canaux).
//! * **Sortie disparue** : un identifiant introuvable (casque débranché depuis
//!   le réglage) retombe sur la sortie par défaut au lieu de se taire.
//! * **Arrêt** : un drapeau partagé, relu à chaque tour de boucle (10 ms).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

/// `WAVE_FORMAT_PCM`.
const FORMAT_PCM: u16 = 1;
/// Durée du tampon WASAPI, en unités de 100 ns (200 ms).
const TAMPON_100NS: i64 = 2_000_000;
/// Pas de la boucle de remplissage.
const PAS: Duration = Duration::from_millis(10);

/// Une lecture en cours sur une ou plusieurs sorties.
pub struct Lecture {
    arret: Arc<AtomicBool>,
    /// Combien de sorties ont dû retomber sur la sortie par défaut (identifiant introuvable).
    replis: Arc<AtomicUsize>,
    fils: Vec<JoinHandle<Result<(), String>>>,
}

/// Le bilan d'une lecture terminée.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bilan {
    /// Une entrée par sortie en échec.
    pub erreurs: Vec<String>,
    /// Sorties demandées mais introuvables, jouées sur la sortie par défaut.
    pub replis: usize,
}

impl Lecture {
    /// Coupe le son sur toutes les sorties (les fils se terminent d'eux-mêmes).
    /// Une poignée qui coupe la lecture sans posséder `Lecture` (qu'`attendre` consomme).
    pub fn poignee_d_arret(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.arret)
    }

    pub fn arreter(&self) {
        self.arret.store(true, Ordering::Relaxed);
    }

    /// Toutes les sorties ont-elles fini (ou été arrêtées) ?
    pub fn est_finie(&self) -> bool {
        self.fils.iter().all(JoinHandle::is_finished)
    }

    /// Attend la fin et rend le bilan : les erreurs ET les replis, pour qu'un
    /// identifiant de sortie périmé ne passe pas pour un succès.
    pub fn attendre(self) -> Bilan {
        let erreurs = self
            .fils
            .into_iter()
            .filter_map(|f| match f.join() {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(_) => Some("le fil de lecture a paniqué".to_string()),
            })
            .collect();
        Bilan { erreurs, replis: self.replis.load(Ordering::Relaxed) }
    }
}

/// Float [-1, 1] → PCM 16 bits. Écrête (une voix peut dépasser de peu 1.0) et
/// arrondit, sans jamais déborder.
pub fn en_pcm16(echantillons: &[f32]) -> Vec<i16> {
    echantillons
        .iter()
        .map(|e| {
            let borne = if e.is_nan() { 0.0 } else { e.clamp(-1.0, 1.0) };
            (borne * f32::from(i16::MAX)).round() as i16
        })
        .collect()
}

/// Lance la lecture de `echantillons` (mono, `hz`) sur chaque sortie de `sorties`
/// (identifiants de `audio::list_outputs`) ; liste vide = sortie par défaut.
pub fn jouer(sorties: &[String], echantillons: &[f32], hz: u32) -> Lecture {
    let arret = Arc::new(AtomicBool::new(false));
    let replis = Arc::new(AtomicUsize::new(0));
    let pcm = Arc::new(en_pcm16(echantillons));
    let cibles: Vec<String> = if sorties.is_empty() { vec![String::new()] } else { sorties.to_vec() };
    let fils = cibles
        .into_iter()
        .map(|id| {
            let (pcm, arret, replis) = (Arc::clone(&pcm), Arc::clone(&arret), Arc::clone(&replis));
            std::thread::spawn(move || jouer_sur(&id, &pcm, hz, &arret, &replis))
        })
        .collect();
    Lecture { arret, replis, fils }
}

/// Rend le périphérique et `true` si on a dû retomber sur la sortie par défaut
/// alors qu'un identifiant précis était demandé.
fn ouvrir_sortie(enumerateur: &IMMDeviceEnumerator, id: &str) -> Result<(IMMDevice, bool), String> {
    if !id.is_empty() {
        let mut large: Vec<u16> = id.encode_utf16().collect();
        large.push(0);
        // SAFETY : `large` est terminé par NUL et vit pendant l'appel.
        if let Ok(device) = unsafe { enumerateur.GetDevice(PCWSTR(large.as_ptr())) } {
            return Ok((device, false));
        }
    }
    // SAFETY : appel COM simple sur un énumérateur vivant.
    unsafe { enumerateur.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map(|device| (device, !id.is_empty()))
        .map_err(|e| format!("aucune sortie audio : {e}"))
}

fn jouer_sur(id: &str, pcm: &[i16], hz: u32, arret: &AtomicBool, replis: &AtomicUsize) -> Result<(), String> {
    // SAFETY : COM propre à ce fil, libéré en sortie.
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let resultat = jouer_sur_initialise(id, pcm, hz, arret, replis);
    if init.is_ok() {
        // SAFETY : apparié avec le `CoInitializeEx` réussi ci-dessus.
        unsafe { CoUninitialize() };
    }
    resultat
}

fn jouer_sur_initialise(id: &str, pcm: &[i16], hz: u32, arret: &AtomicBool, replis: &AtomicUsize) -> Result<(), String> {
    // SAFETY : création COM standard.
    let enumerateur: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| format!("énumérateur audio : {e}"))?;
    let (device, repli) = ouvrir_sortie(&enumerateur, id)?;
    if repli {
        replis.fetch_add(1, Ordering::Relaxed);
    }
    // SAFETY : activation COM sur un périphérique vivant.
    let client: IAudioClient =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| format!("client audio : {e}"))?;
    let format = WAVEFORMATEX {
        wFormatTag: FORMAT_PCM,
        nChannels: 1,
        nSamplesPerSec: hz,
        nAvgBytesPerSec: hz * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY : `format` vit pendant l'appel ; Windows convertit vers son format de mélange.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            TAMPON_100NS,
            0,
            &format,
            None,
        )
    }
    .map_err(|e| format!("ouverture de la sortie : {e}"))?;
    // SAFETY : `client` est initialisé.
    let rendu: IAudioRenderClient = unsafe { client.GetService() }.map_err(|e| format!("service de rendu : {e}"))?;
    let capacite = unsafe { client.GetBufferSize() }.map_err(|e| format!("taille du tampon : {e}"))?;
    unsafe { client.Start() }.map_err(|e| format!("démarrage : {e}"))?;
    let resultat = remplir(&client, &rendu, capacite, pcm, arret);
    // SAFETY : arrêt et vidage, même après une erreur de remplissage.
    unsafe {
        let _ = client.Stop();
        let _ = client.Reset();
    }
    resultat
}

/// Écrit `pcm` dans le tampon au rythme où Windows le vide, puis attend que le
/// tampon se vide complètement (sinon la fin de la phrase serait coupée).
fn remplir(
    client: &IAudioClient,
    rendu: &IAudioRenderClient,
    capacite: u32,
    pcm: &[i16],
    arret: &AtomicBool,
) -> Result<(), String> {
    let mut ecrits = 0usize;
    while !arret.load(Ordering::Relaxed) {
        // SAFETY : appels COM sur des objets vivants ; `GetBuffer` rend un
        // tampon de `libres` trames mono 16 bits (2 octets), valable jusqu'à
        // `ReleaseBuffer`, et on n'y écrit jamais plus que `n` trames.
        unsafe {
            let remplis = client.GetCurrentPadding().map_err(|e| format!("tampon : {e}"))?;
            if ecrits < pcm.len() {
                let libres = (capacite - remplis) as usize;
                let n = libres.min(pcm.len() - ecrits);
                if n > 0 {
                    let tampon = rendu.GetBuffer(n as u32).map_err(|e| format!("écriture : {e}"))?;
                    std::ptr::copy_nonoverlapping(pcm[ecrits..].as_ptr().cast::<u8>(), tampon, n * 2);
                    rendu.ReleaseBuffer(n as u32, 0).map_err(|e| format!("écriture : {e}"))?;
                    ecrits += n;
                }
            } else if remplis == 0 {
                return Ok(());
            }
        }
        std::thread::sleep(PAS);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_pcm16_couvre_toute_la_plage_sans_deborder() {
        assert_eq!(en_pcm16(&[0.0, 1.0, -1.0]), [0, i16::MAX, -i16::MAX]);
        assert_eq!(en_pcm16(&[0.5]), [16384]);
    }

    #[test]
    fn le_pcm16_ecrete_les_depassements_et_les_valeurs_aberrantes() {
        assert_eq!(en_pcm16(&[2.5, -9.0]), [i16::MAX, -i16::MAX]);
        assert_eq!(en_pcm16(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY]), [0, i16::MAX, -i16::MAX]);
    }

    /// ⭐ **SUR UNE VRAIE SORTIE** — à lancer à la main (`--ignored --nocapture`) :
    /// joue un la (440 Hz, 0,6 s) sur la sortie par défaut ET sur un identifiant
    /// inconnu (qui doit retomber sur la sortie par défaut). Il FAUT l'entendre.
    #[test]
    #[ignore]
    fn essai_reel_un_la_sur_la_sortie_par_defaut() {
        let hz = 22_050u32;
        let la: Vec<f32> = (0..(hz as usize * 6 / 10))
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / hz as f32).sin())
            .collect();
        let lecture = jouer(&[String::new(), "{identifiant-inconnu}".to_string()], &la, hz);
        let bilan = lecture.attendre();
        assert_eq!(bilan, Bilan { erreurs: Vec::new(), replis: 1 }, "l'identifiant inconnu doit être un REPLI");
    }

    /// ⭐ **LISTE LES VRAIES SORTIES** (identifiant + nom) — à lancer à la main, pour
    /// choisir un identifiant à donner à `--tts-dire`.
    #[test]
    #[ignore]
    fn sonde_les_sorties_audio_reelles() {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let defaut = crate::win32::audio::default_output().map(|d| d.id).unwrap_or_default();
        for (i, sortie) in crate::win32::audio::list_outputs().iter().enumerate() {
            let marque = if sortie.id == defaut { "PAR DÉFAUT" } else { "" };
            println!("{i}  {}  |  {}  {marque}", sortie.name, sortie.id);
        }
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
    }
}
