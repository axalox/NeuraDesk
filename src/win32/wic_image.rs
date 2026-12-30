//! Lecture d'une image par les codecs de **Windows** (WIC), pour ce que la caisse `image` ne lit pas :
//! HEIC/HEIF et AVIF. Ces codecs viennent des extensions « HEIF Image » et « AV1 Video » du Store.

use std::path::Path;

use image::RgbaImage;
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

/// La première image du fichier, en RGBA droit. `memoire_max` borne ce qu'un en-tête peut faire allouer.
/// L'orientation est laissée au codec.
pub(crate) fn lire(chemin: &Path, memoire_max: u64) -> Result<RgbaImage, String> {
    // Sans effet si le fil a déjà COM, quel que soit son mode.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    decoder(chemin, memoire_max)
        .map_err(|e| format!("codec Windows : {e}"))?
        .ok_or_else(|| "image vide ou trop grande".to_string())
}

fn decoder(chemin: &Path, memoire_max: u64) -> windows::core::Result<Option<RgbaImage>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decodeur = wic.CreateDecoderFromFilename(
            &HSTRING::from(chemin),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let vue = decodeur.GetFrame(0)?;
        let (mut largeur, mut hauteur) = (0u32, 0u32);
        vue.GetSize(&mut largeur, &mut hauteur)?;
        let octets = u64::from(largeur) * u64::from(hauteur) * 4;
        if octets == 0 || octets > memoire_max.min(u64::from(u32::MAX)) {
            return Ok(None);
        }
        let conversion = wic.CreateFormatConverter()?;
        conversion.Initialize(&vue, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0u8; octets as usize];
        conversion.CopyPixels(std::ptr::null(), largeur * 4, &mut pixels)?;
        Ok(RgbaImage::from_raw(largeur, hauteur, pixels))
    }
}
