//! L'ENCODEUR MP4 (H.264) de l'enregistrement « ASCII art » : Media Foundation, déjà dans Windows — aucun fichier de plus.
//!
//! Des images BGRA arrivent une à une avec leur date (en millisecondes) ; le `SinkWriter` les convertit en NV12, les encode
//! en H.264 et écrit le MP4. Le WebM et l'OGV sont ensuite tirés de ce MP4 par VLC (voir `ascii_video::convertir`).
//!
//! ⚠️ Doit tourner sur un fil où COM est initialisé (`CoInitializeEx`) — `Encodeur::nouveau` s'en charge pour le fil appelant
//! et `Drop` défait ce qu'il a fait. Windows « N » sans le Media Feature Pack n'a pas l'encodeur : l'erreur est rendue telle
//! quelle, jamais avalée.

use std::path::Path;

use windows::core::{Result as WinResult, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup,
    MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive, MFSTARTUP_FULL,
    MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_SINK_WRITER_DISABLE_THROTTLING, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Images par seconde annoncées au conteneur ; les dates réelles des images priment.
pub const CADENCE: u32 = 25;
/// Durée d'une image dans le conteneur, en unités de 100 ns.
const DUREE_IMAGE: i64 = 10_000_000 / CADENCE as i64;

// ⭐ **UNE PISTE AUDIO SILENCIEUSE**, et ce n'est pas un caprice : Telegram (et d'autres) affiche un MP4 SANS son comme un GIF
// animé (en boucle, sans barre de lecture). Avec une piste audio, même vide, c'est une vraie vidéo.
const HZ: u32 = 44_100;
const CANAUX: u32 = 2;
/// 16 bits par échantillon et par canal.
const OCTETS_PAR_TRAME: u32 = CANAUX * 2;
/// Octets par seconde du flux AAC (l'encodeur de Windows n'accepte que 12000, 16000, 20000 ou 24000).
const DEBIT_AAC: u32 = 12_000;
/// Échantillons par paquet de silence (≈ 23 ms).
const TRAMES_PAR_PAQUET: u32 = 1024;

pub struct Encodeur {
    /// `Option` pour pouvoir le LIBÉRER avant `MFShutdown` (voir `Drop`) : un objet Media Foundation relâché après l'arrêt plante.
    ecrivain: Option<IMFSinkWriter>,
    flux: u32,
    flux_audio: u32,
    /// Jusqu'où le silence est écrit, en unités de 100 ns.
    audio_ecrit: i64,
    largeur: u32,
    hauteur: u32,
    derniere_date: i64,
    com: bool,
}

fn empaqueter(a: u32, b: u32) -> u64 {
    (u64::from(a) << 32) | u64::from(b)
}

/// Le débit visé : du texte fin en couleur se détruit vite en dessous.
pub fn debit(largeur: u32, hauteur: u32) -> u32 {
    (u64::from(largeur) * u64::from(hauteur) * 4).clamp(2_000_000, 20_000_000) as u32
}

impl Encodeur {
    pub fn nouveau(chemin: &Path, largeur: u32, hauteur: u32) -> Result<Encodeur, String> {
        if largeur < 2 || hauteur < 2 || largeur % 2 != 0 || hauteur % 2 != 0 {
            return Err(format!("dimensions {largeur}x{hauteur} impossibles pour H.264 (paires, au moins 2)"));
        }
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        match Self::ouvrir(chemin, largeur, hauteur, com) {
            Ok(encodeur) => Ok(encodeur),
            Err(erreur) => {
                if com {
                    unsafe { CoUninitialize() };
                }
                Err(format!("encodeur MP4 : {erreur}"))
            }
        }
    }

    fn ouvrir(chemin: &Path, largeur: u32, hauteur: u32, com: bool) -> WinResult<Encodeur> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let mut attributs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributs, 1)?;
            if let Some(a) = attributs.as_ref() {
                a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            }
            let _ = std::fs::remove_file(chemin);
            let ecrivain = MFCreateSinkWriterFromURL(&HSTRING::from(chemin.as_os_str()), None, attributs.as_ref())?;

            let sortie: IMFMediaType = MFCreateMediaType()?;
            sortie.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            sortie.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            sortie.SetUINT32(&MF_MT_AVG_BITRATE, debit(largeur, hauteur))?;
            sortie.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            sortie.SetUINT64(&MF_MT_FRAME_SIZE, empaqueter(largeur, hauteur))?;
            sortie.SetUINT64(&MF_MT_FRAME_RATE, empaqueter(CADENCE, 1))?;
            sortie.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, empaqueter(1, 1))?;
            let flux = ecrivain.AddStream(&sortie)?;

            let entree: IMFMediaType = MFCreateMediaType()?;
            entree.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            entree.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            entree.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            entree.SetUINT64(&MF_MT_FRAME_SIZE, empaqueter(largeur, hauteur))?;
            entree.SetUINT64(&MF_MT_FRAME_RATE, empaqueter(CADENCE, 1))?;
            entree.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, empaqueter(1, 1))?;
            // Pas POSITIF = image de haut en bas (le défaut du RGB dans Media Foundation est de bas en haut).
            entree.SetUINT32(&MF_MT_DEFAULT_STRIDE, largeur * 4)?;
            ecrivain.SetInputMediaType(flux, &entree, None)?;

            let aac: IMFMediaType = MFCreateMediaType()?;
            aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            aac.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            aac.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, HZ)?;
            aac.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CANAUX)?;
            aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, DEBIT_AAC)?;
            aac.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?; // AAC brut (le conteneur MP4 n'a pas besoin d'ADTS)
            aac.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?; // AAC-LC niveau 2
            let flux_audio = ecrivain.AddStream(&aac)?;
            let pcm: IMFMediaType = MFCreateMediaType()?;
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, HZ)?;
            pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CANAUX)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, OCTETS_PAR_TRAME)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, HZ * OCTETS_PAR_TRAME)?;
            ecrivain.SetInputMediaType(flux_audio, &pcm, None)?;

            ecrivain.BeginWriting()?;
            Ok(Encodeur { ecrivain: Some(ecrivain), flux, flux_audio, audio_ecrit: 0, largeur, hauteur, derniere_date: -1, com })
        }
    }

    /// Écrit une image BGRA de `largeur × hauteur` à la date `date_ms`. Une date qui ne dépasse pas la précédente est ignorée
    /// (`Ok(false)`) : Media Foundation exige des dates strictement croissantes.
    pub fn ecrire(&mut self, bgra: &[u8], date_ms: i64) -> Result<bool, String> {
        let octets = (self.largeur * self.hauteur * 4) as usize;
        if bgra.len() != octets {
            return Err(format!("image de {} octets au lieu de {octets}", bgra.len()));
        }
        let date = date_ms.max(0) * 10_000;
        if date <= self.derniere_date {
            return Ok(false);
        }
        let ecrit = (|| -> WinResult<()> {
            unsafe {
                let tampon = MFCreateMemoryBuffer(octets as u32)?;
                let mut pointeur = std::ptr::null_mut();
                tampon.Lock(&mut pointeur, None, None)?;
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), pointeur, octets);
                tampon.Unlock()?;
                tampon.SetCurrentLength(octets as u32)?;
                let echantillon = MFCreateSample()?;
                echantillon.AddBuffer(&tampon)?;
                echantillon.SetSampleTime(date)?;
                echantillon.SetSampleDuration(DUREE_IMAGE)?;
                self.ecrivain()?.WriteSample(self.flux, &echantillon)
            }
        })();
        ecrit.map_err(|e| format!("écriture d'une image : {e}"))?;
        self.derniere_date = date;
        // Le silence suit la vidéo de près : un conteneur dont l'audio arrive tout à la fin s'entrelace mal.
        self.silence_jusqu(date + DUREE_IMAGE).map_err(|e| format!("écriture du silence : {e}"))?;
        Ok(true)
    }

    /// Écrit du silence PCM de `audio_ecrit` jusqu'à `date` (100 ns).
    fn silence_jusqu(&mut self, date: i64) -> WinResult<()> {
        let octets = TRAMES_PAR_PAQUET * OCTETS_PAR_TRAME;
        let duree = i64::from(TRAMES_PAR_PAQUET) * 10_000_000 / i64::from(HZ);
        while self.audio_ecrit < date {
            unsafe {
                let tampon = MFCreateMemoryBuffer(octets)?;
                let mut pointeur = std::ptr::null_mut();
                tampon.Lock(&mut pointeur, None, None)?;
                std::ptr::write_bytes(pointeur, 0, octets as usize);
                tampon.Unlock()?;
                tampon.SetCurrentLength(octets)?;
                let echantillon = MFCreateSample()?;
                echantillon.AddBuffer(&tampon)?;
                echantillon.SetSampleTime(self.audio_ecrit)?;
                echantillon.SetSampleDuration(duree)?;
                self.ecrivain()?.WriteSample(self.flux_audio, &echantillon)?;
            }
            self.audio_ecrit += duree;
        }
        Ok(())
    }

    fn ecrivain(&self) -> WinResult<&IMFSinkWriter> {
        self.ecrivain.as_ref().ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))
    }

    /// Referme le fichier (l'index du MP4 n'est écrit qu'ici : sans cet appel le fichier est inutilisable).
    pub fn finir(self) -> Result<(), String> {
        let fini = self.ecrivain().and_then(|e| unsafe { e.Finalize() });
        fini.map_err(|e| format!("fin du fichier MP4 : {e}"))
    }
}

impl Drop for Encodeur {
    fn drop(&mut self) {
        self.ecrivain = None;
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_debit_a_un_plancher_et_un_plafond() {
        assert_eq!(debit(64, 64), 2_000_000);
        assert_eq!(debit(4096, 2304), 20_000_000);
        assert_eq!(debit(1920, 1080), 8_294_400);
        assert!(debit(1280, 720) > 2_000_000 && debit(1280, 720) < 20_000_000);
    }

    #[test]
    fn des_dimensions_impaires_sont_refusees_avant_toute_ecriture() {
        let r = Encodeur::nouveau(Path::new("jamais.mp4"), 101, 50);
        assert!(r.err().unwrap().contains("paires"));
    }

    /// RÉEL : écrit 2 s d'un dégradé animé avec l'encodeur de Windows. `cargo test --release -- --ignored mp4_reel`.
    #[test]
    #[ignore]
    fn mp4_reel() {
        let chemin = std::env::temp_dir().join("nd-test-mf.mp4");
        let (l, h) = (320u32, 180u32);
        let mut e = Encodeur::nouveau(&chemin, l, h).expect("encodeur");
        for i in 0..50i64 {
            let mut image = vec![0u8; (l * h * 4) as usize];
            for (n, p) in image.chunks_exact_mut(4).enumerate() {
                let (x, y) = ((n as u32 % l) as i64, (n as u32 / l) as i64);
                // En haut : rouge ; en bas : bleu ; une barre blanche qui avance. Sert à vérifier le SENS de l'image.
                p.copy_from_slice(&[if y > 90 { 255 } else { 0 }, 0, if y <= 90 { 255 } else { 0 }, 255]);
                if (x - i * 6).abs() < 4 {
                    p.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
            assert!(e.ecrire(&image, i * 40).expect("image"));
        }
        assert!(!e.ecrire(&vec![0u8; (l * h * 4) as usize], 40).unwrap(), "date non croissante ignorée");
        e.finir().expect("fin");
        let octets = std::fs::read(&chemin).unwrap();
        assert!(octets.len() > 2000, "{} octets", octets.len());
        assert_eq!(&octets[4..8], b"ftyp");
        assert!(octets.windows(4).any(|f| f == b"mp4a"), "sans piste audio, Telegram affiche la vidéo comme un GIF");

        std::fs::copy(&chemin, "C:/ndwork/shots_ascii/mf_test.mp4").unwrap();
        let _ = std::fs::remove_file(&chemin);
    }
}
