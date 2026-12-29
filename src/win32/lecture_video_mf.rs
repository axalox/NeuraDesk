//! **LIRE LES IMAGES D'UNE VIDÉO** avec Media Foundation, déjà dans Windows :
//! aucun décodeur à livrer. Sert à `export_gif`.
//!
//! ⚠️ À utiliser sur le fil qui l'a ouverte (COM y est initialisé, et défait à
//! la fermeture). Windows « N » sans le Media Feature Pack n'a pas le décodeur :
//! l'erreur est rendue, jamais avalée.

use std::path::Path;

use windows::core::{Interface as _, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32, MFSTARTUP_FULL,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::win32::export_gif::{Image, Images};

const FLUX: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Ce qu'il faut défaire à la fermeture — déclaré APRÈS le lecteur, donc
/// relâché après lui.
struct Session {
    com: bool,
}

impl Session {
    fn ouvrir() -> Result<Self, String> {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        match unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
            Ok(()) => Ok(Self { com }),
            Err(e) => {
                if com {
                    unsafe { CoUninitialize() };
                }
                Err(format!("Media Foundation indisponible : {e}"))
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

pub struct Video {
    lecteur: IMFSourceReader,
    largeur: u32,
    hauteur: u32,
    /// Octets par ligne ; négatif = l'image est rangée de bas en haut.
    pas: i32,
    /// La partie à montrer `[x, y, largeur, hauteur]` : H.264 code des blocs de
    /// 16, et les lignes en trop d'un 1080p (codé 1088) ne sont pas de l'image.
    zone: [u32; 4],
    duree: i64,
    _session: Session,
}

impl Video {
    pub fn ouvrir(chemin: &Path) -> Result<Video, String> {
        let session = Session::ouvrir()?;
        let lecteur = unsafe { creer_le_lecteur(chemin) }.map_err(|e| format!("vidéo illisible : {e}"))?;
        let duree = unsafe { lecteur.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) }
            .ok()
            .and_then(|v| u64::try_from(&v).ok())
            .map_or(0, |d| d as i64);
        let mut video = Video { lecteur, largeur: 0, hauteur: 0, pas: 0, zone: [0; 4], duree, _session: session };
        video.relire_le_format()?;
        Ok(video)
    }

    fn relire_le_format(&mut self) -> Result<(), String> {
        let format: IMFMediaType =
            unsafe { self.lecteur.GetCurrentMediaType(FLUX) }.map_err(|e| format!("format vidéo inconnu : {e}"))?;
        let taille = unsafe { format.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(|e| format!("taille inconnue : {e}"))?;
        self.largeur = (taille >> 32) as u32;
        self.hauteur = taille as u32;
        self.pas = unsafe { format.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(self.largeur as i32 * 4, |p| p as i32);
        if self.largeur == 0 || self.hauteur == 0 {
            return Err("vidéo sans image".to_string());
        }
        // Le format de sortie ne la porte pas toujours : celui du fichier, sinon.
        let origine = unsafe { self.lecteur.GetNativeMediaType(FLUX, 0) }.ok();
        self.zone = ouverture(&format)
            .or_else(|| origine.as_ref().and_then(ouverture))
            .filter(|&[x, y, l, h]| x + l <= self.largeur && y + h <= self.hauteur)
            .unwrap_or([0, 0, self.largeur, self.hauteur]);
        Ok(())
    }

    /// Les pixels BGRX d'un échantillon, remis en RGBA de haut en bas.
    fn pixels(&self, echantillon: &IMFSample) -> windows::core::Result<Vec<u8>> {
        let (l, h) = (self.largeur as usize, self.hauteur as usize);
        let mut rgba = vec![255u8; l * h * 4];
        let mut copier = |ligne0: *const u8, pas: isize| {
            for y in 0..h {
                // SÛRETÉ : le tampon verrouillé porte `h` lignes de `l` pixels,
                // espacées de `pas` octets à partir de `ligne0`.
                let ligne = unsafe { std::slice::from_raw_parts(ligne0.offset(y as isize * pas), l * 4) };
                for (vers, de) in rgba[y * l * 4..(y + 1) * l * 4].chunks_exact_mut(4).zip(ligne.chunks_exact(4)) {
                    vers[0] = de[2];
                    vers[1] = de[1];
                    vers[2] = de[0];
                }
            }
        };
        unsafe {
            let tampon = echantillon.GetBufferByIndex(0)?;
            if let Ok(plan) = tampon.cast::<IMF2DBuffer>() {
                let (mut ligne0, mut pas) = (std::ptr::null_mut(), 0i32);
                plan.Lock2D(&mut ligne0, &mut pas)?;
                copier(ligne0, pas as isize);
                plan.Unlock2D()?;
            } else {
                let continu = echantillon.ConvertToContiguousBuffer()?;
                let (mut debut, mut longueur) = (std::ptr::null_mut(), 0u32);
                continu.Lock(&mut debut, None, Some(&mut longueur))?;
                let pas = self.pas.unsigned_abs() as usize;
                if longueur as usize >= pas * h && pas >= l * 4 {
                    let ligne0 = if self.pas < 0 { debut.add(pas * (h - 1)) } else { debut };
                    copier(ligne0, self.pas as isize);
                }
                continu.Unlock()?;
            }
        }
        Ok(self.decouper(rgba))
    }

    fn decouper(&self, rgba: Vec<u8>) -> Vec<u8> {
        let [x, y, l, h] = self.zone.map(|v| v as usize);
        let pleine = self.largeur as usize;
        if (x, y, l, h) == (0, 0, pleine, self.hauteur as usize) {
            return rgba;
        }
        rgba.chunks_exact(pleine * 4).skip(y).take(h).flat_map(|ligne| &ligne[x * 4..(x + l) * 4]).copied().collect()
    }
}

/// La `MFVideoArea` d'un format : `[x, y, largeur, hauteur]`.
fn ouverture(format: &IMFMediaType) -> Option<[u32; 4]> {
    let mut aire = [0u8; 16];
    unsafe { format.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut aire, None) }.ok()?;
    let entier = |i: usize| i32::from_le_bytes([aire[i], aire[i + 1], aire[i + 2], aire[i + 3]]);
    // Les décalages sont en 16.16 : la partie entière est le mot de poids fort.
    let (x, y) = (entier(0) >> 16, entier(4) >> 16);
    let (l, h) = (entier(8), entier(12));
    (x >= 0 && y >= 0 && l > 0 && h > 0).then_some([x as u32, y as u32, l as u32, h as u32])
}

unsafe fn creer_le_lecteur(chemin: &Path) -> windows::core::Result<IMFSourceReader> {
    let mut attributs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attributs, 1)?;
    if let Some(a) = attributs.as_ref() {
        // La conversion vers le RGB est faite par le lecteur.
        a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    }
    let lecteur = MFCreateSourceReaderFromURL(&HSTRING::from(chemin.as_os_str()), attributs.as_ref())?;
    lecteur.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    lecteur.SetStreamSelection(FLUX, true)?;
    let voulu = MFCreateMediaType()?;
    voulu.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    voulu.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    lecteur.SetCurrentMediaType(FLUX, None, &voulu)?;
    Ok(lecteur)
}

impl Images for Video {
    fn suivante(&mut self) -> Result<Option<Image>, String> {
        loop {
            let (mut drapeaux, mut date, mut echantillon) = (0u32, 0i64, None::<IMFSample>);
            unsafe {
                self.lecteur.ReadSample(FLUX, 0, None, Some(&mut drapeaux), Some(&mut date), Some(&mut echantillon))
            }
            .map_err(|e| format!("lecture de la vidéo : {e}"))?;
            if drapeaux & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.relire_le_format()?;
            }
            if let Some(echantillon) = echantillon {
                let rgba = self.pixels(&echantillon).map_err(|e| format!("image illisible : {e}"))?;
                let [_, _, largeur, hauteur] = self.zone;
                return Ok(Some(Image { date, largeur, hauteur, rgba }));
            }
            if drapeaux & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }

    fn duree(&self) -> i64 {
        self.duree
    }
}
