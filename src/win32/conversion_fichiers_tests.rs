use super::*;

fn dossier(nom: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nd-conv-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn entrees(d: &Path) -> usize {
    std::fs::read_dir(d).unwrap().count()
}

fn faire(source: &Path, format: &str) -> Result<PathBuf, String> {
    convertir(source, format, &AtomicBool::new(false), &|_| {})
}

fn image_transparente(d: &Path) -> PathBuf {
    let p = d.join("a.png");
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 0, 0, 0])).save(&p).unwrap();
    p
}

/// Une seconde de son : un WAV mono 8 kHz.
fn son(d: &Path) -> PathBuf {
    let donnees: Vec<u8> = (0..8000).flat_map(|i| (((i as f32 * 0.06).sin() * 8000.0) as i16).to_le_bytes()).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + donnees.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    for v in [16u32.to_le_bytes().to_vec(), [1, 0, 1, 0].to_vec(), 8000u32.to_le_bytes().to_vec(), 16000u32.to_le_bytes().to_vec(), [2, 0, 16, 0].to_vec()] {
        b.extend(v);
    }
    b.extend(b"data");
    b.extend((donnees.len() as u32).to_le_bytes());
    b.extend(donnees);
    let p = d.join("son.wav");
    std::fs::write(&p, b).unwrap();
    p
}

#[test]
fn le_format_actuel_n_est_pas_propose() {
    assert_eq!(formats(Path::new("a.JPEG")), ["png", "webp", "bmp", "pdf"]);
    assert_eq!(formats(Path::new("a.mp3")), ["m4a", "wav", "flac"]);
    assert_eq!(formats(Path::new("a.mp4")), ["720p", "mp3", "wav"]);
    assert!(formats(Path::new("a.exe")).is_empty() && formats(Path::new("sans")).is_empty());
}

#[test]
fn une_image_se_convertit_a_cote_sans_rien_remplacer() {
    let d = dossier("image");
    let source = image_transparente(&d);
    std::fs::write(d.join("a.jpg"), b"precieux").unwrap();
    let cree = faire(&source, "jpg").unwrap();
    assert_eq!(cree.file_name().unwrap(), "a (2).jpg");
    assert_eq!(std::fs::read(d.join("a.jpg")).unwrap(), b"precieux");
    let pixel = image::open(&cree).unwrap().to_rgb8().get_pixel(0, 0).0;
    assert!(pixel.iter().all(|c| *c > 250), "le transparent sort blanc : {pixel:?}");
    for format in ["webp", "bmp", "pdf"] {
        assert!(std::fs::metadata(faire(&source, format).unwrap()).unwrap().len() > 0, "{format}");
    }
    assert_eq!(entrees(&d), 6, "aucun fichier provisoire ne reste");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn un_echec_ne_laisse_rien() {
    let d = dossier("echec");
    let faux = d.join("faux.png");
    std::fs::write(&faux, b"pas une image").unwrap();
    assert!(faire(&faux, "jpg").is_err());
    assert!(faire(&faux, "exe").is_err());
    assert_eq!(entrees(&d), 1);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn un_film_reduit_garde_sa_forme() {
    assert_eq!(taille_reduite(1920, 1080), (1280, 720));
    assert_eq!(taille_reduite(1080, 1920), (720, 1280));
    assert_eq!(taille_reduite(640, 360), (640, 360));
}

/// Le transcodeur de CE Windows : `cargo test conversion -- --ignored`.
#[test]
#[ignore]
fn essai_reel_du_son() {
    // SAFETY : initialisation COM de ce fil d'essai.
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let d = dossier("son");
    let source = son(&d);
    for format in ["mp3", "m4a", "flac"] {
        let cree = faire(&source, format).unwrap_or_else(|e| panic!("{format} : {e}"));
        assert!(std::fs::metadata(cree).unwrap().len() > 100, "{format}");
    }
    let casse = d.join("casse.mp3");
    std::fs::write(&casse, b"rien").unwrap();
    assert!(faire(&casse, "wav").is_err());
    assert_eq!(entrees(&d), 5);
    std::fs::remove_dir_all(d).unwrap();
}

/// LibreOffice de ce PC.
#[test]
#[ignore]
fn essai_reel_des_documents() {
    let d = dossier("doc avec espaces");
    let texte = d.join("note été.txt");
    std::fs::write(&texte, "Bonjour\n").unwrap();
    for format in ["pdf", "docx", "odt"] {
        let cree = faire(&texte, format).unwrap_or_else(|e| panic!("{format} : {e}"));
        assert!(std::fs::metadata(cree).unwrap().len() > 100, "{format}");
    }
    let tableur = d.join("t.csv");
    std::fs::write(&tableur, "a,b\n1,2\n").unwrap();
    let xlsx = faire(&tableur, "xlsx").unwrap();
    assert!(std::fs::read_to_string(faire(&xlsx, "csv").unwrap()).unwrap().contains("a,b"));
    assert_eq!(entrees(&d), 7);
    std::fs::remove_dir_all(d).unwrap();
}
