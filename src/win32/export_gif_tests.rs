use std::path::PathBuf;

use super::*;

const SECONDE: i64 = 10_000_000;

/// Des images unies de 64 × 32, à 20 par seconde ; la couleur change toutes les demi-secondes.
struct Unies {
    n: i64,
    total: i64,
}

impl Images for Unies {
    fn suivante(&mut self) -> Result<Option<Image>, String> {
        if self.n >= self.total {
            return Ok(None);
        }
        let v = if (self.n / 10) % 2 == 0 { 20 } else { 220 };
        let date = self.n * SECONDE / 20;
        self.n += 1;
        Ok(Some(Image { date, largeur: 64, hauteur: 32, rgba: [v, v, v, 255].repeat(64 * 32) }))
    }
    fn duree(&self) -> i64 {
        self.total * SECONDE / 20
    }
}

fn dossier(nom: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("neuradesk-gif-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Relit un GIF : `(largeur, hauteur, images, durée en centièmes, dernière couleur)`.
fn relire(chemin: &std::path::Path) -> (u16, u16, usize, u32, u8) {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut lecteur = options.read_info(std::fs::File::open(chemin).unwrap()).unwrap();
    let (l, h) = (lecteur.width(), lecteur.height());
    let (mut images, mut duree, mut couleur) = (0, 0, 0);
    while let Some(trame) = lecteur.read_next_frame().unwrap() {
        images += 1;
        duree += u32::from(trame.delay);
        couleur = trame.buffer[0];
    }
    (l, h, images, duree, couleur)
}

#[test]
fn un_gif_ne_remplace_pas_un_fichier_apparu_pendant_l_export() {
    let d = dossier("intrus");
    let sortie = d.join("a.gif");
    std::fs::write(&sortie, "intrus").unwrap();
    let bilan = convertir(&mut Unies { n: 0, total: 40 }, &sortie, Reglages::default(), &AtomicBool::new(false), &mut |_| {});
    assert_eq!(bilan.map(|b| b.fichier), Ok(d.join("a (2).gif")));
    assert_eq!(std::fs::read_to_string(&sortie).unwrap(), "intrus");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn les_images_identiques_allongent_la_precedente() {
    let d = dossier("unies");
    let sortie = d.join("a.gif");
    let bilan = convertir(&mut Unies { n: 0, total: 40 }, &sortie, Reglages::default(), &AtomicBool::new(false), &mut |_| {});
    assert_eq!(bilan, Ok(Bilan { images: 4, tronque: false, fichier: sortie.clone() }));
    let (l, h, images, duree, _) = relire(&sortie);
    assert_eq!((l, h, images), (64, 32, 4));
    assert!((195..=205).contains(&duree), "durée {duree}");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn la_duree_maximale_coupe_et_le_dit() {
    let d = dossier("longue");
    let reglages = Reglages { duree: 10, ..Reglages::default() };
    let sortie = d.join("a.gif");
    let bilan = convertir(&mut Unies { n: 0, total: 400 }, &sortie, reglages, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(bilan.tronque);
    let (.., duree, _) = relire(&sortie);
    assert!((995..=1005).contains(&duree), "durée {duree}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn annuler_ne_laisse_aucun_fichier() {
    let d = dossier("annule");
    let annule = AtomicBool::new(false);
    let resultat = convertir(&mut Unies { n: 0, total: 40 }, &d.join("a.gif"), Reglages::default(), &annule, &mut |_| {
        annule.store(true, Ordering::Relaxed)
    });
    assert_eq!(resultat, Err(Echec::Annule));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn seuls_les_reglages_proposes_sont_acceptes() {
    let mut r = Reglages::default();
    assert!(r.regler("largeur", 960) && r.regler("cadence", 20) && r.regler("duree", 60));
    assert!(!r.regler("largeur", 4000) && !r.regler("cadence", 60) && !r.regler("duree", 3600) && !r.regler("x", 1));
    assert_eq!(r, Reglages { largeur: 960, cadence: 20, duree: 60 });
}

#[test]
fn la_zone_modifiee_est_la_plus_petite() {
    let avant = vec![0; 10 * 10 * 4];
    let mut apres = avant.clone();
    assert_eq!(zone_modifiee(&avant, &apres, 10), None);
    apres[(3 * 10 + 2) * 4] = 9;
    apres[(5 * 10 + 7) * 4] = 9;
    assert_eq!(zone_modifiee(&avant, &apres, 10), Some([2, 3, 6, 3]));
}

/// La vraie conversion : un MP4 H.264 fabriqué par l'encodeur de Windows (celui
/// de l'applet « ASCII art »), relu par Media Foundation.
#[test]
fn un_vrai_mp4_devient_un_gif() {
    let d = dossier("mp4");
    let video = d.join("v.mp4");
    // ⚠️ Une hauteur qui n'est pas multiple de 16 : H.264 code des lignes en trop.
    let (l, h) = (320u32, 230u32);
    let mut encodeur = crate::win32::ascii_mf::Encodeur::nouveau(&video, l, h).expect("encodeur MP4 de Windows");
    for n in 0..60i64 {
        // Rouge puis bleu : l'ordre des canaux se voit (BGRA en entrée).
        let pixel: [u8; 4] = if n < 30 { [0, 0, 255, 255] } else { [255, 0, 0, 255] };
        let mut image = pixel.repeat((l * h) as usize);
        // Une bande blanche en haut : l'image ne doit pas sortir à l'envers.
        image[..(l * 40 * 4) as usize].fill(255);
        encodeur.ecrire(&image, n * 50).unwrap();
    }
    encodeur.finir().unwrap();

    let sortie = d.join("v.gif");
    let mut source = crate::win32::lecture_video_mf::Video::ouvrir(&video).expect("lecture du MP4");
    let reglages = Reglages { largeur: 480, cadence: 10, duree: 30 };
    let bilan = convertir(&mut source, &sortie, reglages, &AtomicBool::new(false), &mut |_| {}).unwrap();
    drop(source);
    assert!(!bilan.tronque);
    let (gl, gh, images, duree, _) = relire(&sortie);
    assert_eq!((gl, gh), (320, 230));
    assert_eq!(images, bilan.images);
    assert!(images >= 2, "{images}");
    assert!((280..=320).contains(&duree), "durée {duree}");

    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut lecteur = options.read_info(std::fs::File::open(&sortie).unwrap()).unwrap();
    let premiere = lecteur.read_next_frame().unwrap().unwrap().buffer.to_vec();
    let pixel = |x: usize, y: usize| &premiere[(y * 320 + x) * 4..(y * 320 + x) * 4 + 3];
    assert!(pixel(100, 10).iter().all(|&c| c > 220), "haut : {:?}", pixel(100, 10));
    let bas = pixel(100, 200);
    assert!(bas[0] > 200 && bas[1] < 60 && bas[2] < 60, "bas : {bas:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// À la main, sur un fichier sorti de l'enregistreur (chaîne GStreamer) :
/// `NEURADESK_VIDEO_ESSAI=a.mp4 cargo test ... -- --ignored --nocapture un_enregistrement_reel`.
#[test]
#[ignore]
fn un_enregistrement_reel() {
    let video = PathBuf::from(std::env::var("NEURADESK_VIDEO_ESSAI").expect("NEURADESK_VIDEO_ESSAI"));
    let d = dossier("reel");
    let sortie = d.join("r.gif");
    let mut source = crate::win32::lecture_video_mf::Video::ouvrir(&video).expect("lecture");
    let reglages = Reglages { largeur: 960, cadence: 10, duree: 30 };
    let bilan = convertir(&mut source, &sortie, reglages, &AtomicBool::new(false), &mut |_| {}).unwrap();
    let (l, h, images, duree, _) = relire(&sortie);
    println!("GIF {l}x{h}, {images} images, {duree} cs, tronque {}, {}", bilan.tronque, sortie.display());
}
