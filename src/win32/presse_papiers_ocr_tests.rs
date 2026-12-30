use super::*;

fn image(fichier: &str) -> ClipboardEntry {
    ClipboardEntry::Image {
        width: 1,
        height: 1,
        rgba: None,
        fichier: Some(PathBuf::from(fichier)),
        texte: None,
        thumb_width: 1,
        thumb_height: 1,
        thumb_rgba: vec![0; 4],
    }
}

#[test]
fn un_texte_va_a_son_image_et_une_image_disparue_est_ignoree() {
    let mut historique = vec![ClipboardEntry::Text("a".into()), image("b.png")];
    let recus = vec![
        (PathBuf::from("partie.png"), Some("perdu".into())),
        (PathBuf::from("b.png"), Some("facture".into())),
    ];
    assert_eq!(ranger(&mut historique, recus), [1]);
    assert_eq!(historique[1].texte(), Some("facture"));
}

#[test]
fn un_echec_laisse_l_image_a_lire() {
    let mut historique = vec![image("b.png")];
    assert!(ranger(&mut historique, vec![(PathBuf::from("b.png"), None)]).is_empty());
    assert_eq!(historique[0].texte(), None);
}

/// L'OCR réel, sur une image chiffrée comme celles de l'historique. `NEURADESK_OCR_IMAGE` = un PNG
/// contenant du texte.
#[test]
#[ignore = "OCR de Windows réel : demande NEURADESK_OCR_IMAGE"]
fn sonde_ocr_d_une_image_chiffree() {
    let source = std::env::var("NEURADESK_OCR_IMAGE").expect("NEURADESK_OCR_IMAGE");
    let chiffre = std::env::temp_dir().join(format!("nd-ocr-pp-{}.png", std::process::id()));
    assert!(crate::win32::presse_papiers_disque::ecrire_protege(&chiffre, &std::fs::read(source).unwrap()));
    let lu = std::thread::spawn({
        let chiffre = chiffre.clone();
        move || {
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED)
            };
            lire(&chiffre)
        }
    })
    .join()
    .unwrap();
    let _ = std::fs::remove_file(chiffre);
    let lu = lu.expect("texte");
    println!("{} caractères lus", lu.len());
    assert!(!lu.is_empty());
}

/// Tourner à droite puis à gauche retombe sur le même fichier : il doit être relu, mais un échec
/// n'est pas réessayé en boucle.
#[test]
fn une_image_deja_lue_se_redemande_mais_pas_une_en_echec() {
    let historique = vec![ClipboardEntry::Text("a".into()), image("lue.png"), image("echec.png")];
    let mut deja = HashSet::new();
    assert_eq!(a_demander(&historique, &mut deja), [PathBuf::from("lue.png"), PathBuf::from("echec.png")]);
    assert!(a_demander(&historique, &mut deja).is_empty(), "en cours : pas deux fois");
    oublier_les_reussies(&mut deja, &[(PathBuf::from("lue.png"), Some(String::new())), (PathBuf::from("echec.png"), None)]);
    assert_eq!(a_demander(&historique, &mut deja), [PathBuf::from("lue.png")]);
}
