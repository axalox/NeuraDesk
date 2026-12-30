//! **LES PAGES D'UN PDF EN IMAGES**, par le moteur PDF de Windows (`Windows.Data.Pdf`). Une page donne
//! un fichier à côté du PDF, plusieurs un dossier « nom (pages) ». Comme toute conversion : rien n'est
//! remplacé, et un échec ou un arrêt ne laisse rien. Bloquant, sur un fil où COM est en MTA.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

use crate::win32::fichier_provisoire;

/// La finesse des images : assez pour relire ou imprimer une page.
const POINTS_PAR_POUCE: f32 = 200.0;
/// Le plus grand côté d'une image, pour les très grandes pages (plans).
const COTE_MAX: f32 = 4000.0;
/// Au-delà, c'est un livre : des milliers d'images ne sont pas ce qu'on voulait.
const PAGES_MAX: u32 = 500;
const ILLISIBLE: &str = "Ce PDF n'a pas pu être lu";
const PROTEGE: &str = "PDF protégé par un mot de passe";
const TROP_LONG: &str = "PDF de plus de 500 pages : non converti";
const ECRITURE: &str = "Impossible d'écrire dans ce dossier";
/// `ERROR_WRONG_PASSWORD` en `HRESULT`.
const MAUVAIS_MOT_DE_PASSE: u32 = 0x8007_052B;

/// La taille en pixels d'une page donnée en points d'écran (96 par pouce).
fn taille(largeur: f32, hauteur: f32) -> (u32, u32) {
    let k = (POINTS_PAR_POUCE / 96.0).min(COTE_MAX / largeur.max(hauteur).max(1.0));
    let pixels = |v: f32| (v * k).round().max(1.0) as u32;
    (pixels(largeur), pixels(hauteur))
}

fn dire(source: &Path, e: windows::core::Error) -> String {
    crate::diag!("[conversion] {} : {e}", source.display());
    if e.code().0 as u32 == MAUVAIS_MOT_DE_PASSE { PROTEGE } else { ILLISIBLE }.to_string()
}

fn rendre(page: &PdfPage, format: &str) -> windows::core::Result<Vec<u8>> {
    let dimensions = page.Size()?;
    let (largeur, hauteur) = taille(dimensions.Width, dimensions.Height);
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(largeur)?;
    options.SetDestinationHeight(hauteur)?;
    // Sans encodeur demandé, Windows écrit du PNG.
    if format == "jpg" {
        options.SetBitmapEncoderId(BitmapEncoder::JpegEncoderId()?)?;
    }
    let flux = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&flux, &options)?.join()?;
    let longueur = flux.Size()? as u32;
    let lecteur = DataReader::CreateDataReader(&flux.GetInputStreamAt(0)?)?;
    lecteur.LoadAsync(longueur)?.join()?;
    let mut octets = vec![0; longueur as usize];
    lecteur.ReadBytes(&mut octets)?;
    Ok(octets)
}

/// ⛔ Sans lui, le dernier fil COM qui se ferme décharge le moteur PDF, dont la fabrique reste en cache :
/// la conversion suivante tombe en violation d'accès. Mesuré le 2026-12-30, tests en parallèle.
fn garder_com_en_vie() {
    static FAIT: std::sync::Once = std::sync::Once::new();
    FAIT.call_once(|| {
        // SAFETY : réserve le MTA pour la vie du processus, jamais rendue.
        if let Err(e) = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() } {
            crate::diag!("[conversion] CoIncrementMTAUsage : {e}");
        }
    });
}

fn ouvrir(source: &Path) -> windows::core::Result<PdfDocument> {
    garder_com_en_vie();
    let fichier = StorageFile::GetFileFromPathAsync(&HSTRING::from(source))?.join()?;
    PdfDocument::LoadFromFileAsync(&fichier)?.join()
}

/// Écrit la page `rang` dans `vers`, après avoir vérifié qu'on ne demande pas l'arrêt.
fn ecrire_page(source: &Path, document: &PdfDocument, rang: u32, vers: &Path, format: &str, stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        return Err(super::conversion_fichiers::ARRETEE.to_string());
    }
    let octets = document.GetPage(rang).and_then(|page| rendre(&page, format)).map_err(|e| dire(source, e))?;
    std::fs::write(vers, octets).map_err(|_| ECRITURE.to_string())
}

/// Convertit `source` en images `format` (« png » ou « jpg ») dans `dossier` et rend ce qui a été créé.
pub fn exporter(
    source: &Path,
    dossier: &Path,
    tige: &str,
    format: &str,
    stop: &AtomicBool,
    avancer: &dyn Fn(f32),
) -> Result<PathBuf, String> {
    let document = ouvrir(source).map_err(|e| dire(source, e))?;
    let pages = document.PageCount().map_err(|e| dire(source, e))?;
    if pages > PAGES_MAX {
        return Err(TROP_LONG.to_string());
    }
    let (base, extension) = match pages {
        0 => return Err(ILLISIBLE.to_string()),
        1 => (tige.to_string(), format),
        _ => (format!("{tige} (pages)"), ""),
    };
    let voulu = fichier_provisoire::nom_libre(dossier, &base, extension);
    let provisoire = fichier_provisoire::a_cote_de(&voulu);
    let fait = if pages == 1 {
        ecrire_page(source, &document, 0, &provisoire, format, stop)
    } else {
        std::fs::create_dir(&provisoire).map_err(|_| ECRITURE.to_string()).and_then(|()| {
            (0..pages).try_for_each(|rang| {
                let vers = provisoire.join(format!("page-{:03}.{format}", rang + 1));
                ecrire_page(source, &document, rang, &vers, format, stop)?;
                avancer((rang + 1) as f32 / pages as f32);
                Ok(())
            })
        })
    }
    .and_then(|()| fichier_provisoire::publier_sans_ecraser(&provisoire, &voulu, &base).map_err(|_| ECRITURE.to_string()));
    if fait.is_err() {
        // L'un des deux ne fait rien : c'est un fichier ou un dossier, le nôtre.
        let _ = std::fs::remove_file(&provisoire);
        let _ = std::fs::remove_dir_all(&provisoire);
    }
    fait
}

#[cfg(test)]
mod tests {
    use super::taille;

    #[test]
    fn une_page_a4_sort_a_200_points_et_un_grand_plan_est_borne() {
        assert_eq!(taille(793.7, 1122.5), (1654, 2339));
        assert_eq!(taille(8000.0, 4000.0), (4000, 2000));
    }
}
