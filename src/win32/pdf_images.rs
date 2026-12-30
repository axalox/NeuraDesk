//! **UN PDF D'IMAGES** — une capture, ou les images d'un dossier, en un seul
//! fichier. Écrivain minimal : chaque page porte une image JPEG telle quelle
//! (`/DCTDecode`), écrite au fil de l'eau — une seule image en mémoire à la fois.
//!
//! ⚠️ **TOUTE IMAGE EST DÉCODÉE PUIS RÉENCODÉE** : un JPEG recopié tel quel
//! perdrait l'orientation de la photo (EXIF) et casserait sur du CMJN, et un PNG
//! transparent sortirait noir — il est posé sur du blanc.
//!
//! ⚠️ **ÉCRIT À CÔTÉ PUIS RENOMMÉ** : un export interrompu ne laisse jamais un
//! PDF tronqué sous le nom demandé.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageDecoder, RgbaImage};

use crate::win32::wic_image;

/// La largeur d'une page A4, en points : portrait, et paysage.
const A4_LARGEUR: f32 = 595.0;
const A4_HAUTEUR: f32 = 842.0;
/// Au-delà de ce rapport hauteur / largeur, l'image est découpée en pages A4
/// (une capture défilante) au lieu d'une seule page interminable.
const RAPPORT_A_DECOUPER: f32 = 1.6;
const QUALITE_JPEG: u8 = 92;
/// La plus grande dimension qu'un JPEG sache porter.
const COTE_JPEG_MAX: u32 = 65_535;
/// Au-delà, on refuse : ce n'est plus un document.
pub const IMAGES_MAX: usize = 500;
/// Les pages qu'une seule image peut donner, et celles d'un PDF entier.
const TRANCHES_MAX: u32 = 500;
const PAGES_MAX: usize = 2000;
/// Le plus de mémoire que le décodage d'une image peut demander, copie comprise.
const MEMOIRE_IMAGE_MAX: u64 = 1024 * 1024 * 1024;
/// Ce qu'on sait mettre dans un PDF (les formats compilés dans `image`).
pub(crate) const EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "ico", "heic", "heif", "avif"];
/// Ce que la caisse `image` ne lit pas : confié aux codecs de Windows.
const EXTENSIONS_WINDOWS: &[&str] = &["heic", "heif", "avif"];

/// Les tranches `(y, hauteur)` d'une image : une seule, ou des pages A4 qui
/// couvrent chaque ligne une fois et une seule.
pub fn tranches(largeur: u32, hauteur: u32) -> Vec<(u32, u32)> {
    if hauteur as f32 <= largeur as f32 * RAPPORT_A_DECOUPER {
        return vec![(0, hauteur)];
    }
    let pas = pas_de_page(largeur);
    (0..hauteur.div_ceil(pas)).map(|i| (i * pas, pas.min(hauteur - i * pas))).collect()
}

fn pas_de_page(largeur: u32) -> u32 {
    ((largeur as f32 * A4_HAUTEUR / A4_LARGEUR).round() as u32).max(1)
}

/// Le nombre de tranches, SANS les construire : une image d'un pixel de large en
/// donnerait des millions.
fn nombre_de_tranches(largeur: u32, hauteur: u32) -> u32 {
    if hauteur as f32 <= largeur as f32 * RAPPORT_A_DECOUPER {
        1
    } else {
        hauteur.div_ceil(pas_de_page(largeur))
    }
}

/// La page d'une tranche, en points : la largeur d'un A4 (couché si l'image est
/// plus large que haute), la hauteur aux proportions.
fn taille_de_page(largeur_image: u32, hauteur_image: u32, couchee: bool) -> (f32, f32) {
    let l = if couchee { A4_HAUTEUR } else { A4_LARGEUR };
    (l, (hauteur_image as f32 * l / largeur_image.max(1) as f32).max(1.0))
}

struct EcrivainPdf<W: Write> {
    sortie: W,
    position: u64,
    /// La position de chaque objet ; l'indice 0 est l'objet 1.
    positions: Vec<u64>,
    pages: Vec<usize>,
}

impl<W: Write> EcrivainPdf<W> {
    fn nouveau(sortie: W) -> std::io::Result<Self> {
        // Les objets 1 (catalogue) et 2 (arbre des pages) sont écrits à la fin.
        let mut pdf = Self { sortie, position: 0, positions: vec![0, 0], pages: Vec::new() };
        pdf.ecrire(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")?;
        Ok(pdf)
    }

    fn ecrire(&mut self, octets: &[u8]) -> std::io::Result<()> {
        self.sortie.write_all(octets)?;
        self.position += octets.len() as u64;
        Ok(())
    }

    fn objet(&mut self, numero: usize, corps: &str, flux: Option<&[u8]>) -> std::io::Result<()> {
        self.positions[numero - 1] = self.position;
        self.ecrire(format!("{numero} 0 obj\n{corps}\n").as_bytes())?;
        if let Some(flux) = flux {
            self.ecrire(b"stream\n")?;
            self.ecrire(flux)?;
            self.ecrire(b"\nendstream\n")?;
        }
        self.ecrire(b"endobj\n")
    }

    fn reserver(&mut self) -> usize {
        self.positions.push(0);
        self.positions.len()
    }

    fn page(&mut self, jpeg: &[u8], largeur: u32, hauteur: u32, couchee: bool) -> std::io::Result<()> {
        let (l, h) = taille_de_page(largeur, hauteur, couchee);
        let (page, contenu, image) = (self.reserver(), self.reserver(), self.reserver());
        self.objet(
            page,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {l:.2} {h:.2}] /Resources << /XObject << /Im0 {image} 0 R >> >> /Contents {contenu} 0 R >>"
            ),
            None,
        )?;
        let dessin = format!("q {l:.2} 0 0 {h:.2} 0 0 cm /Im0 Do Q");
        self.objet(contenu, &format!("<< /Length {} >>", dessin.len()), Some(dessin.as_bytes()))?;
        self.objet(
            image,
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {largeur} /Height {hauteur} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
                jpeg.len()
            ),
            Some(jpeg),
        )?;
        self.pages.push(page);
        Ok(())
    }

    /// Cette image tient-elle encore dans le PDF ? Se demande AVANT d'en écrire
    /// la première page.
    fn accepte(&self, rgba: &RgbaImage) -> Result<(), String> {
        let (largeur, hauteur) = rgba.dimensions();
        if largeur == 0 || hauteur == 0 || largeur > COTE_JPEG_MAX {
            return Err(format!("dimensions impossibles ({largeur} × {hauteur})"));
        }
        let n = nombre_de_tranches(largeur, hauteur);
        let h = if n == 1 { hauteur } else { pas_de_page(largeur) };
        if h > COTE_JPEG_MAX {
            return Err(format!("image trop haute ({h} pixels)"));
        }
        if n > TRANCHES_MAX || self.pages.len() + n as usize > PAGES_MAX {
            return Err(format!("trop de pages ({n})"));
        }
        Ok(())
    }

    /// Ajoute une image : une page, ou plusieurs si elle est très haute.
    fn image(&mut self, rgba: &RgbaImage) -> Result<(), String> {
        let (largeur, hauteur) = rgba.dimensions();
        if largeur == 0 || hauteur == 0 || largeur > COTE_JPEG_MAX {
            return Err(format!("dimensions impossibles ({largeur} × {hauteur})"));
        }
        for (y, h) in tranches(largeur, hauteur) {
            if h > COTE_JPEG_MAX {
                return Err(format!("image trop haute ({h} pixels)"));
            }
            let debut = y as usize * largeur as usize * 4;
            let fin = debut + h as usize * largeur as usize * 4;
            let rgb = sur_blanc(&rgba.as_raw()[debut..fin]);
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITE_JPEG)
                .encode(&rgb, largeur, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| format!("image illisible : {e}"))?;
            self.page(&jpeg, largeur, h, largeur > hauteur).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn terminer(mut self) -> std::io::Result<()> {
        let enfants: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        let nombre = self.pages.len();
        self.objet(1, "<< /Type /Catalog /Pages 2 0 R >>", None)?;
        self.objet(2, &format!("<< /Type /Pages /Kids [{}] /Count {nombre} >>", enfants.trim_end()), None)?;
        let debut_xref = self.position;
        let total = self.positions.len() + 1;
        let mut table = format!("xref\n0 {total}\n0000000000 65535 f \n");
        for p in &self.positions {
            table.push_str(&format!("{p:010} 00000 n \n"));
        }
        table.push_str(&format!("trailer\n<< /Size {total} /Root 1 0 R >>\nstartxref\n{debut_xref}\n%%EOF\n"));
        self.ecrire(table.as_bytes())?;
        self.sortie.flush()
    }
}

pub(crate) fn sur_blanc(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .flat_map(|p| {
            let a = u32::from(p[3]);
            [p[0], p[1], p[2]].map(|c| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8)
        })
        .collect()
}

/// Écrit le PDF dans un fichier voisin de `destination`, puis le renomme. Rien
/// ne reste en cas d'échec. `base` : `None` remplace la destination (l'écrasement
/// a été confirmé au dialogue) ; `Some` ne remplace jamais et renumérote depuis
/// ce nom. Rend le nom réellement posé.
fn ecrire_fichier(
    destination: &Path,
    base: Option<&str>,
    remplir: impl FnOnce(&mut EcrivainPdf<BufWriter<std::fs::File>>) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let provisoire = crate::win32::fichier_provisoire::a_cote_de(destination);
    let resultat = (|| {
        let fichier = std::fs::File::create(&provisoire).map_err(|e| format!("écriture impossible : {e}"))?;
        let mut pdf = EcrivainPdf::nouveau(BufWriter::new(fichier)).map_err(|e| e.to_string())?;
        remplir(&mut pdf)?;
        if pdf.pages.is_empty() {
            return Err("aucune image lisible".to_string());
        }
        pdf.terminer().map_err(|e| format!("écriture impossible : {e}"))?;
        match base {
            Some(base) => crate::win32::fichier_provisoire::publier_sans_ecraser(&provisoire, destination, base),
            None => std::fs::rename(&provisoire, destination).map(|()| destination.to_path_buf()),
        }
        .map_err(|e| format!("écriture impossible : {e}"))
    })();
    if resultat.is_err() {
        let _ = std::fs::remove_file(&provisoire);
    }
    resultat
}

/// Une capture (PNG en mémoire) vers un PDF.
pub fn exporter_png(png: &[u8], destination: &Path) -> Result<(), String> {
    let image = image::load_from_memory(png).map_err(|e| format!("image illisible : {e}"))?.into_rgba8();
    ecrire_fichier(destination, None, |pdf| {
        pdf.accepte(&image)?;
        pdf.image(&image)
    })
    .map(|_| ())
}

/// Vrai pour les images que seuls les codecs de Windows savent lire.
pub(crate) fn demande_un_codec(chemin: &Path) -> bool {
    chemin.extension().is_some_and(|e| EXTENSIONS_WINDOWS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Lit une image en respectant l'orientation que la photo déclare.
pub(crate) fn ouvrir_droite(chemin: &Path) -> Result<RgbaImage, image::ImageError> {
    if demande_un_codec(chemin) {
        return wic_image::lire(chemin, MEMOIRE_IMAGE_MAX)
            .map_err(|e| image::ImageError::IoError(std::io::Error::other(e)));
    }
    let mut decodeur = image::ImageReader::open(chemin)?.with_guessed_format()?.into_decoder()?;
    let orientation = decodeur.orientation()?;
    // ⛔ `into_decoder` puis `from_decoder` ne réserve rien : sans ceci un en-tête
    // qui ment fait allouer des gigaoctets. Au décodage s'ajoute une copie
    // (rotation, ou passage en RGBA).
    let (largeur, hauteur) = decodeur.dimensions();
    let decodee = decodeur.total_bytes();
    let copie = decodee.max(u64::from(largeur).saturating_mul(u64::from(hauteur)).saturating_mul(4));
    let mut limites = image::Limits::default();
    limites.max_alloc = Some(MEMOIRE_IMAGE_MAX);
    limites.reserve(decodee.saturating_add(copie))?;
    decodeur.set_limits(limites)?;
    let mut image = DynamicImage::from_decoder(decodeur)?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}

/// Les images d'un export : celles de la sélection, ou — si elle est un seul
/// dossier — celles de ce dossier (sans descendre), rangées comme à l'écran
/// (`2` avant `10`). Le second membre compte ce qui a été laissé de côté.
pub fn images_de(chemins: &[PathBuf]) -> (Vec<PathBuf>, usize) {
    let candidats: Vec<PathBuf> = match chemins {
        [seul] if seul.is_dir() => std::fs::read_dir(seul)
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
            .unwrap_or_default(),
        _ => chemins.to_vec(),
    };
    let total = candidats.len();
    let mut images: Vec<PathBuf> = candidats.into_iter().filter(|p| est_une_image(p)).collect();
    images.sort_by_cached_key(|p| cle_naturelle(&p.file_name().unwrap_or_default().to_string_lossy()));
    let laisses = total - images.len();
    (images, laisses)
}

fn est_une_image(chemin: &Path) -> bool {
    chemin.is_file()
        && chemin.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Le nom découpé en texte et en nombres, pour que `page2` précède `page10`.
fn cle_naturelle(nom: &str) -> Vec<(String, u128)> {
    let mut cle = Vec::new();
    let (mut texte, mut nombre) = (String::new(), None::<u128>);
    for c in nom.to_lowercase().chars() {
        match c.to_digit(10) {
            Some(d) => nombre = Some(nombre.unwrap_or(0).saturating_mul(10).saturating_add(u128::from(d))),
            None => {
                if let Some(n) = nombre.take() {
                    cle.push((std::mem::take(&mut texte), n));
                }
                texte.push(c);
            }
        }
    }
    cle.push((texte, nombre.unwrap_or(0)));
    cle
}

/// Plusieurs images en un seul PDF, sans rien remplacer. Rend le nombre d'images
/// passées (illisibles, ou trop longues) et le nom réellement posé.
pub fn exporter_fichiers(images: &[PathBuf], destination: &Path, base: &str) -> Result<(usize, PathBuf), String> {
    if images.len() > IMAGES_MAX {
        return Err(format!("trop d'images ({IMAGES_MAX} au plus)"));
    }
    let mut illisibles = 0;
    let pose = ecrire_fichier(destination, Some(base), |pdf| {
        for chemin in images {
            match ouvrir_droite(chemin) {
                Ok(image) => match pdf.accepte(&image) {
                    // L'écriture, elle, reste fatale : disque plein.
                    Ok(()) => pdf.image(&image)?,
                    Err(raison) => {
                        crate::diag!("[pdf] {} : {raison}", chemin.display());
                        illisibles += 1;
                    }
                },
                Err(erreur) => {
                    crate::diag!("[pdf] {} : {erreur}", chemin.display());
                    illisibles += 1;
                }
            }
        }
        Ok(())
    })?;
    Ok((illisibles, pose))
}

/// Le geste du panneau « dossier » : les images choisies (ou celles d'un
/// dossier) en un PDF posé dans `dossier`, sous un nom libre. Rend le message.
pub fn pdf_dans(chemins: &[PathBuf], dossier: &Path) -> String {
    let (images, laisses) = images_de(chemins);
    if images.is_empty() {
        return "Aucune image à mettre dans un PDF".to_string();
    }
    let base = match chemins {
        [seul] if seul.is_dir() => seul.file_name(),
        _ => images[0].file_stem(),
    }
    .map_or_else(|| "Images".to_string(), |n| n.to_string_lossy().into_owned());
    let sortie = crate::win32::fichier_provisoire::nom_libre(dossier, &base, "pdf");
    match exporter_fichiers(&images, &sortie, &base) {
        Ok((passees, pose)) => {
            let nom = pose.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match laisses + passees {
                0 => format!("PDF créé : {nom}"),
                n => format!("PDF créé : {nom} (fichiers laissés de côté : {n})"),
            }
        }
        Err(erreur) => format!("PDF impossible : {erreur}"),
    }
}

/// Un seul export de dossier à la fois : deux se disputeraient le même nom.
static EN_COURS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `pdf_dans` sur un fil à part ; `fini` reçoit le message. `false` si un
/// export tourne déjà.
pub fn lancer_pdf_dans(chemins: Vec<PathBuf>, dossier: PathBuf, fini: impl FnOnce(String) + Send + 'static) -> bool {
    use std::sync::atomic::Ordering;
    if EN_COURS.swap(true, Ordering::SeqCst) {
        return false;
    }
    let lance = std::thread::Builder::new().name("pdf-dossier".into()).spawn(move || {
        let message = pdf_dans(&chemins, &dossier);
        EN_COURS.store(false, Ordering::SeqCst);
        fini(message);
    });
    if let Err(erreur) = lance {
        crate::diag!("[pdf] fil impossible : {erreur}");
        EN_COURS.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neuradesk-pdf-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Relit la table `xref` : chaque position doit tomber sur son objet.
    fn verifier(pdf: &[u8]) -> usize {
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        // `from_utf8_lossy` déplacerait les positions : on lit octet par octet.
        let texte: String = pdf.iter().map(|&o| o as char).collect();
        let xref: usize = texte.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        let mut lignes = pdf[xref..].split(|&o| o == b'\n').map(|l| String::from_utf8_lossy(l).into_owned());
        assert_eq!(lignes.next().unwrap(), "xref");
        let total: usize = lignes.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        lignes.next();
        for numero in 1..total {
            let position: usize = lignes.next().unwrap()[..10].parse().unwrap();
            assert!(pdf[position..].starts_with(format!("{numero} 0 obj").as_bytes()), "objet {numero} mal placé");
        }
        texte.matches("/Type /Page /Parent").count()
    }

    #[test]
    fn les_tranches_couvrent_chaque_ligne_une_fois() {
        assert_eq!(tranches(1920, 1080), vec![(0, 1080)]);
        assert_eq!(tranches(1000, 1600), vec![(0, 1600)]);
        for hauteur in [1601, 5000, 14_150, 14_151] {
            let t = tranches(1000, hauteur);
            assert!(t.len() >= 2);
            let mut y = 0;
            for (debut, h) in t {
                assert_eq!(debut, y);
                assert!(h > 0 && h <= 1415);
                y += h;
            }
            assert_eq!(y, hauteur);
        }
    }

    #[test]
    fn une_capture_haute_fait_plusieurs_pages_sans_fichier_provisoire() {
        let d = dossier("capture");
        let image = RgbaImage::from_pixel(100, 500, image::Rgba([255, 0, 0, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let sortie = d.join("c.pdf");
        exporter_png(png.get_ref(), &sortie).unwrap();
        assert_eq!(verifier(&std::fs::read(&sortie).unwrap()), 4);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "un fichier provisoire est resté");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn le_jpeg_embarque_garde_les_couleurs_et_blanchit_la_transparence() {
        let mut image = RgbaImage::from_pixel(32, 16, image::Rgba([255, 0, 0, 255]));
        for y in 0..16 {
            for x in 16..32 {
                image.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
        let d = dossier("couleurs");
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let sortie = d.join("c.pdf");
        exporter_png(png.get_ref(), &sortie).unwrap();
        let pdf = std::fs::read(&sortie).unwrap();
        let debut = pdf.windows(3).position(|w| w == [0xFF, 0xD8, 0xFF]).unwrap();
        let relu = image::load_from_memory(&pdf[debut..]).unwrap().into_rgb8();
        let rouge = relu.get_pixel(4, 8).0;
        assert!(rouge[0] > 230 && rouge[1] < 30 && rouge[2] < 30, "{rouge:?}");
        assert!(relu.get_pixel(28, 8).0.iter().all(|&c| c > 230), "la transparence est sortie noire");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_dossier_donne_ses_images_dans_l_ordre_naturel_et_un_seul_pdf() {
        let d = dossier("dossier");
        for nom in ["page10.png", "page2.PNG", "page1.jpg"] {
            let image = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(40, 30, image::Rgb([1, 2, 3])));
            image.save(d.join(nom)).unwrap();
        }
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        std::fs::write(d.join("casse.png"), "pas une image").unwrap();
        let (images, laisses) = images_de(std::slice::from_ref(&d));
        let noms: Vec<String> = images.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(noms, ["casse.png", "page1.jpg", "page2.PNG", "page10.png"]);
        assert_eq!(laisses, 1);
        let sortie = d.join("tout.pdf");
        assert_eq!(exporter_fichiers(&images, &sortie, "tout"), Ok((1, sortie.clone())));
        assert_eq!(verifier(&std::fs::read(&sortie).unwrap()), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn le_panneau_nomme_le_pdf_et_n_ecrase_rien() {
        let d = dossier("panneau");
        let album = d.join("Album");
        std::fs::create_dir_all(&album).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9])).save(album.join("a.png")).unwrap();
        std::fs::write(album.join("b.txt"), "x").unwrap();
        assert_eq!(pdf_dans(std::slice::from_ref(&album), &d), "PDF créé : Album.pdf (fichiers laissés de côté : 1)");
        assert_eq!(pdf_dans(&[album.join("a.png")], &d), "PDF créé : a.pdf");
        assert_eq!(pdf_dans(&[album.join("a.png")], &d), "PDF créé : a (2).pdf");
        assert_eq!(pdf_dans(&[album.join("b.txt")], &d), "Aucune image à mettre dans un PDF");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn une_image_piegee_est_refusee_avant_d_allouer() {
        let d = dossier("piege");
        // En-tête BMP seul, qui annonce 20000 × 20000 en 24 bits : 1,2 Go.
        let mut bmp = b"BM".to_vec();
        for champ in [54u32, 0, 54, 40, 20_000, 20_000] {
            bmp.extend_from_slice(&champ.to_le_bytes());
        }
        bmp.extend_from_slice(&[1, 0, 24, 0]);
        bmp.resize(54, 0);
        std::fs::write(d.join("piege.bmp"), bmp).unwrap();
        let resultat = ouvrir_droite(&d.join("piege.bmp"));
        assert!(matches!(resultat, Err(image::ImageError::Limits(_))), "{:?}", resultat.err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn les_pages_sont_bornees_par_image_et_au_total() {
        let d = dossier("bornes");
        let poser = |nom: &str, hauteur: u32| {
            image::RgbImage::new(10, hauteur).save(d.join(nom)).unwrap();
            d.join(nom)
        };
        // 10 px de large : une page tous les 14 px.
        let longue = poser("longue.png", 14 * 500 + 1);
        let pleine = poser("pleine.png", 14 * 500);
        let images = [longue, pleine.clone(), pleine.clone(), pleine.clone(), pleine.clone(), pleine];
        let sortie = d.join("x.pdf");
        assert_eq!(exporter_fichiers(&images, &sortie, "x"), Ok((2, sortie.clone())));
        assert_eq!(verifier(&std::fs::read(&sortie).unwrap()), PAGES_MAX);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn une_image_trop_large_est_laissee_de_cote_sans_perdre_les_autres() {
        let d = dossier("large");
        image::RgbImage::new(70_000, 10).save(d.join("large.png")).unwrap();
        image::RgbImage::new(10, 10).save(d.join("normale.png")).unwrap();
        let sortie = d.join("x.pdf");
        let images = [d.join("large.png"), d.join("normale.png")];
        assert_eq!(exporter_fichiers(&images, &sortie, "x"), Ok((1, sortie.clone())));
        assert_eq!(verifier(&std::fs::read(&sortie).unwrap()), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_pdf_de_dossier_ne_remplace_pas_un_fichier_apparu() {
        let d = dossier("intrus");
        image::RgbImage::new(10, 10).save(d.join("a.png")).unwrap();
        let voulu = d.join("x.pdf");
        std::fs::write(&voulu, "intrus").unwrap();
        assert_eq!(exporter_fichiers(&[d.join("a.png")], &voulu, "x"), Ok((0, d.join("x (2).pdf"))));
        assert_eq!(std::fs::read_to_string(&voulu).unwrap(), "intrus");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn l_export_d_une_capture_remplace_le_fichier_confirme() {
        let d = dossier("remplace");
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::new(8, 8).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let sortie = d.join("c.pdf");
        std::fs::write(&sortie, "ancien").unwrap();
        exporter_png(png.get_ref(), &sortie).unwrap();
        assert_eq!(verifier(&std::fs::read(&sortie).unwrap()), 1);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sans_image_lisible_rien_n_est_ecrit() {
        let d = dossier("vide");
        std::fs::write(d.join("casse.png"), "non").unwrap();
        let sortie = d.join("x.pdf");
        assert!(exporter_fichiers(&[d.join("casse.png")], &sortie, "x").is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
