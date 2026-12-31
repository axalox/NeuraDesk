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
    assert_eq!(formats_avec(Path::new("a.JPEG"), false), ["png", "webp", "bmp", "pdf"]);
    assert_eq!(formats_avec(Path::new("a.mp3"), false), ["m4a", "wav", "flac"]);
    assert_eq!(formats_avec(Path::new("a.mp4"), false), ["720p", "mp3", "wav"]);
    assert!(formats_avec(Path::new("a.exe"), false).is_empty() && formats_avec(Path::new("sans"), false).is_empty());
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

fn est_rouge(chemin: &Path) -> bool {
    let p = image::open(chemin).unwrap().to_rgb8().get_pixel(4, 2).0;
    p[0] > 180 && p[1] < 60 && p[2] < 60
}

#[test]
fn tiff_gif_et_ico_se_convertissent() {
    let d = dossier("formats-entree");
    let rouge = image::RgbaImage::from_pixel(16, 16, image::Rgba([220, 0, 0, 255]));
    for nom in ["t.tif", "u.tiff", "g.gif", "i.ico"] {
        rouge.save(d.join(nom)).unwrap();
        assert!(est_rouge(&faire(&d.join(nom), "png").unwrap()), "{nom}");
    }
}

#[test]
#[ignore = "demande les extensions « AV1 Video » et « HEIF Image » de Windows"]
fn un_avif_passe_par_les_codecs_de_windows() {
    let d = dossier("avif");
    let source = d.join("photo.avif");
    std::fs::write(&source, include_bytes!("testdata/rouge.avif")).unwrap();
    let cree = faire(&source, "png").unwrap();
    assert_eq!(image::image_dimensions(&cree).unwrap(), (64, 32));
    assert!(est_rouge(&cree));
    assert!(faire(&source, "pdf").is_ok());
}

#[test]
fn un_faux_heic_echoue_sans_rien_laisser() {
    let d = dossier("faux-heic");
    let source = d.join("photo.heic");
    std::fs::write(&source, b"pas une image").unwrap();
    assert!(faire(&source, "png").is_err());
    assert_eq!(entrees(&d), 1);
}

/// Un HEIC écrit par l'encodeur de Windows (extensions « HEIF Image » et « HEVC Video »).
fn heic_rouge(chemin: &Path) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    let pixels: Vec<u8> = [0u8, 0, 220].repeat(64 * 64);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
        let flux = wic.CreateStream().unwrap();
        flux.InitializeFromFilename(&HSTRING::from(chemin), GENERIC_WRITE.0).unwrap();
        let encodeur = wic.CreateEncoder(&GUID_ContainerFormatHeif, std::ptr::null()).unwrap();
        encodeur.Initialize(&flux, WICBitmapEncoderNoCache).unwrap();
        let mut vue = None;
        encodeur.CreateNewFrame(&mut vue, std::ptr::null_mut()).unwrap();
        let vue = vue.unwrap();
        vue.Initialize(None).unwrap();
        vue.SetSize(64, 64).unwrap();
        let mut format = GUID_WICPixelFormat24bppBGR;
        vue.SetPixelFormat(&mut format).unwrap();
        let bitmap = wic.CreateBitmapFromMemory(64, 64, &GUID_WICPixelFormat24bppBGR, 64 * 3, &pixels).unwrap();
        vue.WriteSource(&bitmap, std::ptr::null()).unwrap();
        vue.Commit().unwrap();
        encodeur.Commit().unwrap();
    }
}

#[test]
#[ignore = "demande les extensions « HEIF Image » et « HEVC Video » de Windows"]
fn un_heic_se_convertit() {
    let d = dossier("heic");
    let source = d.join("photo.heic");
    heic_rouge(&source);
    let cree = faire(&source, "jpg").unwrap();
    assert_eq!(image::image_dimensions(&cree).unwrap(), (64, 64));
    assert!(est_rouge(&cree));
}

/// Le fichier est un 64×32 (rouge à gauche, bleu à droite) que sa boîte `irot` demande de tourner d'un
/// quart de tour antihoraire : comme une photo de téléphone tenu debout.
#[test]
#[ignore = "demande l'extension « AV1 Video » de Windows"]
fn la_rotation_d_un_avif_est_appliquee_une_fois() {
    let d = dossier("tourne");
    let source = d.join("photo.avif");
    std::fs::write(&source, include_bytes!("testdata/tourne.avif")).unwrap();
    let image = image::open(faire(&source, "png").unwrap()).unwrap().to_rgb8();
    assert_eq!(image.dimensions(), (32, 64));
    let (haut, bas) = (image.get_pixel(16, 8).0, image.get_pixel(16, 56).0);
    assert!(haut[2] > 180 && haut[0] < 60, "le bleu en haut : {haut:?}");
    assert!(bas[0] > 180 && bas[2] < 60, "le rouge en bas : {bas:?}");
}

/// Un PDF de `pages` pages, écrit par le dépôt lui-même.
fn pdf(d: &Path, pages: usize) -> PathBuf {
    let images: Vec<PathBuf> = (0..pages)
        .map(|i| {
            let p = d.join(format!("i{i}.png"));
            image::RgbImage::from_pixel(120, 80, image::Rgb([200, 30, 30])).save(&p).unwrap();
            p
        })
        .collect();
    let (_, pose) = pdf_images::exporter_fichiers(&images, &d.join("doc.pdf"), "doc").unwrap();
    for p in images {
        std::fs::remove_file(p).unwrap();
    }
    pose
}

#[test]
fn un_pdf_d_une_page_devient_une_image_a_cote() {
    let d = dossier("pdf-une");
    let source = pdf(&d, 1);
    assert_eq!(formats(&source), ["png", "jpg"]);
    for format in ["png", "jpg"] {
        let cree = faire(&source, format).unwrap();
        assert_eq!(cree, d.join(format!("doc.{format}")));
        let image = image::open(&cree).unwrap().to_rgb8();
        let centre = image.get_pixel(image.width() / 2, image.height() / 2).0;
        assert!(centre[0] > 150 && centre[1] < 90, "{format} : {centre:?}");
    }
    assert_eq!(entrees(&d), 3);
}

#[test]
fn un_pdf_de_plusieurs_pages_devient_un_dossier_jamais_remplace() {
    let d = dossier("pdf-trois");
    let source = pdf(&d, 3);
    let premier = faire(&source, "png").unwrap();
    assert_eq!(premier, d.join("doc (pages)"));
    for nom in ["page-001.png", "page-002.png", "page-003.png"] {
        assert!(image::open(premier.join(nom)).is_ok(), "{nom}");
    }
    let second = faire(&source, "png").unwrap();
    assert_eq!(second, d.join("doc (pages) (2)"));
    assert_eq!((entrees(&premier), entrees(&second), entrees(&d)), (3, 3, 3));
}

#[test]
fn un_pdf_arrete_ou_abime_ne_laisse_rien() {
    let d = dossier("pdf-arret");
    let source = pdf(&d, 3);
    let arret = AtomicBool::new(true);
    assert_eq!(convertir(&source, "png", &arret, &|_| {}), Err(ARRETEE.to_string()));
    let abime = d.join("abime.pdf");
    std::fs::write(&abime, b"ceci n'est pas un PDF").unwrap();
    assert!(faire(&abime, "png").is_err());
    assert_eq!(entrees(&d), 2);
}

#[test]
fn ffmpeg_est_propose_pour_le_son_et_la_video_quand_il_manque() {
    for nom in ["a.webm", "a.ogg", "a.opus", "a.mp4", "a.mp3"] {
        assert!(proposer_ffmpeg_avec(Path::new(nom), false), "{nom}");
        assert!(!proposer_ffmpeg_avec(Path::new(nom), true), "{nom}");
    }
    for nom in ["a.png", "a.pdf", "a.docx", "a.zip"] {
        assert!(!proposer_ffmpeg_avec(Path::new(nom), false), "{nom}");
    }
}

#[test]
fn ffmpeg_ajoute_ses_formats_quand_il_est_la() {
    assert_eq!(formats_avec(Path::new("a.opus"), true), ["mp3", "m4a", "wav", "flac"]);
    assert_eq!(formats_avec(Path::new("a.webm"), true), ["mp4", "720p", "mp3", "wav", "opus"]);
    assert_eq!(formats_avec(Path::new("a.mp3"), true), ["m4a", "wav", "flac", "opus"]);
    assert!(formats_avec(Path::new("a.webm"), false).is_empty());
}

#[test]
#[ignore = "demande FFmpeg installé"]
fn essai_reel_de_ffmpeg() {
    let d = dossier("ffmpeg");
    let source = son(&d);
    let opus = faire(&source, "opus").unwrap();
    assert!(std::fs::metadata(&opus).unwrap().len() > 100);
    let film = d.join("film.mkv");
    assert!(std::process::Command::new(conversion_ffmpeg::chemin().unwrap())
        .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=1281x961:rate=10:duration=2"])
        .arg(&film)
        .status()
        .unwrap()
        .success());
    for format in ["webm", "720p"] {
        let parts = std::cell::Cell::new(0.0f32);
        let cree = convertir(&film, format, &AtomicBool::new(false), &|p| parts.set(p)).unwrap();
        assert!(std::fs::metadata(cree).unwrap().len() > 1000, "{format}");
        assert!(parts.get() > 0.5, "{format} : avancement {}", parts.get());
    }
    // Le son 5.1 des films passe aussi.
    let cinq = d.join("cinq.mkv");
    assert!(std::process::Command::new(conversion_ffmpeg::chemin().unwrap())
        .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=64x64:duration=1", "-f", "lavfi", "-i", "anullsrc=channel_layout=5.1(side):sample_rate=48000", "-shortest"])
        .arg(&cinq)
        .status()
        .unwrap()
        .success());
    for format in ["webm", "opus"] {
        faire(&cinq, format).unwrap();
    }
    let avant = entrees(&d);
    let webm = d.join("film.webm");
    let _ = std::fs::remove_file(&webm);
    assert!(conversion_ffmpeg::convertir(&film, &webm, "webm", &AtomicBool::new(true), &|_| {}).is_err());
    std::fs::write(d.join("faux.webm"), b"rien").unwrap();
    assert!(faire(&d.join("faux.webm"), "mp4").is_err());
    let _ = std::fs::remove_file(&webm);
    assert_eq!(entrees(&d), avant);
}

#[test]
#[ignore = "demande FFmpeg installé"]
fn un_faux_film_ne_fait_lire_aucun_autre_fichier() {
    let d = dossier("piege");
    let secret = d.join("secret.mp4");
    assert!(std::process::Command::new(conversion_ffmpeg::chemin().unwrap())
        .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=64x64:duration=1"])
        .arg(&secret)
        .status()
        .unwrap()
        .success());
    let piege = d.join("film.mp4");
    std::fs::write(&piege, r#"<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT1S" minBufferTime="PT1S" profiles="urn:mpeg:dash:profile:isoff-on-demand:2011">
<Period><AdaptationSet mimeType="video/mp4"><Representation id="v" bandwidth="1000"><BaseURL>secret.mp4</BaseURL></Representation></AdaptationSet></Period>
</MPD>"#).unwrap();
    let sortie = d.join("sortie.webm");
    assert!(conversion_ffmpeg::convertir(&piege, &sortie, "webm", &AtomicBool::new(false), &|_| {}).is_err());
}
