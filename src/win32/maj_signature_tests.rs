//! Les essais de `maj_signature`.

use super::*;

/// Produit par `tools/signer_publication.py` avec la VRAIE clé, pour une version qu'aucune
/// application n'installera jamais. ⛔ En littéral : un fichier subirait la conversion CRLF de git.
const MANIFESTE: &str = "NeuraDesk-manifeste 1\n\
version = portable-2000-01-01\n\
fichier = NeuraDesk-portable.zip\n\
taille = 25\n\
sha256 = a0053c6577c5d708ec5b083ae0738dd10b46166cd64d1fb9bab012e19e293e96\n";
const SIGNATURE: &str = "2bcfe8f30906cc45e702ede66ec3a9364ec94474cdb1c60e35a3b2f173ee591e5c238bdc3d389b5b9a56f0b14a6c224d9afd8007c0811250daf45cd2ba37b86c\n";
const TAG: &str = "portable-2000-01-01";
const AVANT: &str = "portable-1999-12-31";
const ARCHIVE: &[u8] = b"archive de demonstration\n";

fn sha256(octets: &[u8]) -> String {
    let mut hash = crate::win32::maj::Hash256::ouvrir().unwrap();
    hash.ajouter(octets).unwrap();
    hash.terminer().unwrap()
}

/// ⭐ LE BOUT EN BOUT : ce que signe le script est accepté par l'application.
#[test]
fn la_signature_du_script_est_acceptee() {
    let manifeste = manifeste_verifie(MANIFESTE.as_bytes(), SIGNATURE.as_bytes(), TAG, AVANT).unwrap();
    assert_eq!(manifeste.version, TAG);
    assert_eq!(manifeste.controler(ARCHIVE.len() as u64, &sha256(ARCHIVE)), Ok(()));
}

#[test]
fn un_manifeste_ou_une_signature_alteres_sont_refuses() {
    for i in 0..MANIFESTE.len() {
        let mut altere = MANIFESTE.as_bytes().to_vec();
        altere[i] ^= 1;
        assert!(manifeste_verifie(&altere, SIGNATURE.as_bytes(), TAG, AVANT).is_err(), "octet {i}");
    }
    let crlf = MANIFESTE.replace('\n', "\r\n");
    assert!(manifeste_verifie(crlf.as_bytes(), SIGNATURE.as_bytes(), TAG, AVANT).is_err());
    let autre = SIGNATURE.replacen('2', "3", 1);
    for signature in ["", "zz", autre.as_str(), &SIGNATURE[..126], &"0".repeat(128)] {
        assert!(manifeste_verifie(MANIFESTE.as_bytes(), signature.as_bytes(), TAG, AVANT).is_err(), "{signature:?}");
    }
}

#[test]
fn une_autre_cle_est_refusee() {
    // Un point valide de la courbe (son générateur G), qui n'est pas notre clé.
    let g = "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
             4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
    let cle = hexa::<64>(g).unwrap();
    let refus = manifeste_verifie_avec(&cle, MANIFESTE.as_bytes(), SIGNATURE.as_bytes(), TAG, AVANT).unwrap_err();
    assert!(refus.contains("n'est pas valide"), "{refus}");
}

/// ⛔ Une ancienne release est signée elle aussi : la resservir sous un tag neuf doit échouer.
#[test]
fn une_version_plus_ancienne_ou_resservie_est_refusee() {
    let essai = |tag, actuelle| manifeste_verifie(MANIFESTE.as_bytes(), SIGNATURE.as_bytes(), tag, actuelle);
    assert!(essai("portable-2099-01-01", AVANT).unwrap_err().contains("celui de portable-2000-01-01"));
    assert!(essai(TAG, TAG).unwrap_err().contains("pas plus récente"));
    assert!(essai(TAG, "portable-2026-12-28").is_err());
}

#[test]
fn une_archive_differente_du_manifeste_est_refusee() {
    let manifeste = manifeste_verifie(MANIFESTE.as_bytes(), SIGNATURE.as_bytes(), TAG, AVANT).unwrap();
    assert!(manifeste.controler(24, &sha256(ARCHIVE)).is_err());
    assert!(manifeste.controler(25, &sha256(b"archive de demonstratioN\n")).is_err());
}

#[test]
fn un_manifeste_incomplet_est_illisible() {
    assert!(lire(MANIFESTE.as_bytes()).is_some());
    for retire in ["NeuraDesk-manifeste 1\n", "version", "taille", "sha256"] {
        assert!(lire(MANIFESTE.replacen(retire, "", 1).as_bytes()).is_none(), "sans {retire:?}");
    }
}

/// Le script lui-même, avec une clé JETABLE — `#[ignore]` : il demande Python et `cryptography`.
/// `cargo test --bin neuradesk -- --ignored le_script_de_publication`.
#[test]
#[ignore]
fn le_script_de_publication_signe_ce_que_l_application_accepte() {
    let bac = std::env::temp_dir().join(format!("nd_signature_{}", std::process::id()));
    std::fs::create_dir_all(&bac).unwrap();
    let archive = bac.join("NeuraDesk-portable.zip");
    std::fs::write(&archive, ARCHIVE).unwrap();
    let script = |args: &[&str]| {
        let sortie = std::process::Command::new("python")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tools/signer_publication.py"))
            .args(args)
            .output()
            .unwrap();
        (sortie.status.success(), String::from_utf8_lossy(&sortie.stdout).trim().to_string())
    };
    let (cle, zip, dossier) = (bac.join("cle.pem"), archive.to_str().unwrap(), bac.to_str().unwrap());
    let cle = cle.to_str().unwrap();
    let (fait, publique) = script(&["creer-cle", "--cle", cle]);
    assert!(fait);
    let signer = ["signer", "--cle", cle, "--version", TAG, "--zip", zip, "--sortie", dossier];
    assert!(!script(&signer).0, "une clé qui n'est pas celle de l'application est refusée par le script");
    assert!(script(&[signer.as_slice(), &["--publique", &publique]].concat()).0);

    let manifeste = std::fs::read(bac.join(ASSET_MANIFESTE)).unwrap();
    let signature = std::fs::read(bac.join(ASSET_SIGNATURE)).unwrap();
    let jetable = hexa::<64>(&publique).unwrap();
    assert!(manifeste_verifie_avec(&jetable, &manifeste, &signature, TAG, AVANT).is_ok());
    assert!(manifeste_verifie(&manifeste, &signature, TAG, AVANT).is_err(), "la clé jetable n'est pas la nôtre");
    let _ = std::fs::remove_dir_all(&bac);
}

/// Relit ce que le script a signé avec la VRAIE clé (avant publication, puis après, sur les fichiers
/// téléchargés) : `NEURADESK_ESSAI_SIGNATURE=<dossier> NEURADESK_ESSAI_TAG=<tag> NEURADESK_ESSAI_ACTUELLE=<tag>`.
#[test]
#[ignore]
fn une_publication_signee_par_la_vraie_cle_est_acceptee() {
    let lire = |nom: &str| std::env::var(nom).unwrap_or_else(|_| panic!("{nom} manque"));
    let dossier = std::path::PathBuf::from(lire("NEURADESK_ESSAI_SIGNATURE"));
    let manifeste = std::fs::read(dossier.join(ASSET_MANIFESTE)).expect("manifeste");
    let signature = std::fs::read(dossier.join(ASSET_SIGNATURE)).expect("signature");
    manifeste_verifie(&manifeste, &signature, &lire("NEURADESK_ESSAI_TAG"), &lire("NEURADESK_ESSAI_ACTUELLE"))
        .expect("la publication doit être acceptée");
}
