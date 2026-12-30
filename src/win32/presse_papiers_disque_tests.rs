//! Les essais de `presse_papiers_disque` — dans un dossier temporaire, jamais dans le profil.

use super::*;
use std::fs;

struct Bac {
    racine: PathBuf,
    lieux: Emplacements,
}

impl Bac {
    fn new(nom: &str) -> Self {
        let racine = std::env::temp_dir().join(format!("nd_ppd_{nom}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&racine);
        fs::create_dir_all(&racine).unwrap();
        let lieux = Emplacements {
            index: racine.join(NOM_INDEX),
            images: racine.join(NOM_IMAGES),
            ancien_index: racine.join("clipboard_history.toml"),
            anciennes_images: racine.join("clipboard_images"),
            images_itinerantes: racine.join("itinerant").join("clipboard_images"),
        };
        Self { racine, lieux }
    }

    fn charger(&self) -> (Vec<ClipboardEntry>, Etat) {
        let mut etat = Etat::new();
        let historique = charger(&self.lieux, &mut etat);
        (historique, etat)
    }

    /// L'ancien format : un index et une image EN CLAIR. Rend le PNG.
    fn poser_l_ancien(&self, texte: &str) -> Vec<u8> {
        let png = png(1);
        fs::create_dir_all(&self.lieux.anciennes_images).unwrap();
        fs::write(self.lieux.anciennes_images.join("00000000000000aa.png"), &png).unwrap();
        let ligne = |t: &str| format!("[[entries]]\n{t}\n");
        let index = ligne(&format!("type = \"text\"\nvalue = \"{texte}\""))
            + &*ligne("type = \"image\"\nfile = \"00000000000000aa.png\"\nwidth = 8\nheight = 8");
        fs::write(&self.lieux.ancien_index, index).unwrap();
        png
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.racine);
    }
}

fn pixels(graine: u8) -> Vec<u8> {
    (0..8 * 8 * 4).map(|i| (i as u8).wrapping_mul(graine)).collect()
}

fn png(graine: u8) -> Vec<u8> {
    crate::win32::clipboard::encode_png(8, 8, &pixels(graine)).unwrap()
}

fn image(graine: u8) -> ClipboardEntry {
    ClipboardEntry::Image {
        width: 8,
        height: 8,
        rgba: Some(pixels(graine)),
        fichier: None,
        texte: None,
        thumb_width: 8,
        thumb_height: 8,
        thumb_rgba: pixels(graine),
    }
}

fn texte(t: &str) -> ClipboardEntry {
    ClipboardEntry::Text(t.to_string())
}

fn nombre_de_fichiers(dossier: &Path) -> usize {
    fichiers_de(dossier).unwrap().len()
}

fn contient(foin: &[u8], aiguille: &[u8]) -> bool {
    foin.windows(aiguille.len()).any(|f| f == aiguille)
}

#[test]
fn un_aller_retour_rend_le_meme_historique_et_rien_n_est_en_clair() {
    let bac = Bac::new("aller_retour");
    let (vide, etat) = bac.charger();
    assert!(vide.is_empty());
    let mut historique = vec![texte("mot de passe très secret"), image(3)];
    assert!(sauver(&bac.lieux, &mut historique, &etat));
    assert!(historique[1].rgba_en_memoire().is_none(), "le rgba est rendu une fois l'image écrite");

    let (relu, _) = bac.charger();
    assert_eq!(relu, historique);
    assert_eq!(relu[1].rgba().unwrap(), pixels(3), "l'image se relit");
    assert_eq!(relu[1].to_png_bytes().unwrap(), png(3));

    assert!(!contient(&fs::read(&bac.lieux.index).unwrap(), b"secret"));
    let fichiers = fichiers_de(&bac.lieux.images).unwrap();
    assert_eq!(fichiers.len(), 2, "l'image et sa miniature");
    for fichier in fichiers {
        assert!(fs::read(&fichier).unwrap().starts_with(MAGIE), "{fichier:?} doit être chiffré");
    }
}

#[test]
fn une_image_evincee_est_purgee() {
    let bac = Bac::new("purge");
    let (_, etat) = bac.charger();
    assert!(sauver(&bac.lieux, &mut [image(3), image(5)], &etat));
    assert_eq!(nombre_de_fichiers(&bac.lieux.images), 2);
    assert!(sauver(&bac.lieux, &mut [image(5)], &etat));
    assert_eq!(nombre_de_fichiers(&bac.lieux.images), 1);
}

/// ⛔ LE PIÈGE : un index illisible rendait une liste vide, et la copie suivante effaçait tout.
#[test]
fn un_index_illisible_interdit_l_ecriture_et_la_purge() {
    let bac = Bac::new("illisible");
    let (_, etat) = bac.charger();
    assert!(sauver(&bac.lieux, &mut [texte("a"), image(3)], &etat));
    let mut abime = fs::read(&bac.lieux.index).unwrap();
    let milieu = abime.len() / 2;
    abime[milieu] ^= 0xff;
    fs::write(&bac.lieux.index, &abime).unwrap();

    let (relu, etat) = bac.charger();
    assert!(relu.is_empty());
    assert!(etat.motif.contains(NOM_INDEX), "le motif nomme le fichier : {}", etat.motif);
    let mut nouveau = [image(7)];
    assert!(!sauver(&bac.lieux, &mut nouveau, &etat));
    assert_eq!(fs::read(&bac.lieux.index).unwrap(), abime, "l'index n'est pas touché");
    assert_eq!(nombre_de_fichiers(&bac.lieux.images), 1, "rien de purgé");
    assert!(nouveau[0].rgba_en_memoire().is_none(), "la mémoire est rendue même alors");
    assert_eq!(nouveau[0].rgba().unwrap(), pixels(7), "et l'image se relit pendant la session");
    bac.charger();
    assert!(!bac.lieux.images_de_passage().exists(), "elle ne s'accumule pas");
    assert_eq!(nombre_de_fichiers(&bac.lieux.images), 1);
}

#[test]
fn sans_lecture_prealable_on_n_ecrit_pas() {
    let bac = Bac::new("sans_lecture");
    assert!(!sauver(&bac.lieux, &mut [texte("a")], &Etat::new()));
    assert!(!bac.lieux.index.exists());
}

#[test]
fn un_index_tronque_ou_vide_n_est_pas_un_historique_vide() {
    let bac = Bac::new("tronque");
    for contenu in ["", "autre = 1", "entries = ["] {
        fs::write(&bac.lieux.index, contenu).unwrap();
        let (_, etat) = bac.charger();
        assert!(!sauver(&bac.lieux, &mut [texte("a")], &etat), "{contenu:?}");
    }
}

#[test]
fn une_image_illisible_garde_sa_ligne_et_son_fichier() {
    let bac = Bac::new("image_illisible");
    let (_, etat) = bac.charger();
    assert!(sauver(&bac.lieux, &mut [texte("a"), image(3)], &etat));
    let fichier = fichiers_de(&bac.lieux.images).unwrap().remove(0);
    let bon = fs::read(&fichier).unwrap();
    fs::write(&fichier, [MAGIE.as_slice(), b"pas un blob DPAPI"].concat()).unwrap();

    let (mut relu, etat) = bac.charger();
    assert_eq!(relu, [texte("a")]);
    assert!(sauver(&bac.lieux, &mut relu, &etat), "le reste s'enregistre");
    assert!(fichier.exists(), "l'image illisible n'est pas purgée");

    fs::write(&fichier, bon).unwrap();
    assert_eq!(bac.charger().0, [texte("a"), image(3)], "et elle revient quand elle se relit");
}

#[test]
fn une_image_disparue_est_abandonnee() {
    let bac = Bac::new("image_disparue");
    let (_, etat) = bac.charger();
    assert!(sauver(&bac.lieux, &mut [texte("a"), image(3)], &etat));
    fs::remove_dir_all(&bac.lieux.images).unwrap();
    let (relu, etat) = bac.charger();
    assert_eq!(relu, [texte("a")]);
    assert!(etat.conservees.is_empty());
}

#[test]
fn un_index_non_ecrit_ne_purge_rien_et_une_image_non_ecrite_reste_en_memoire() {
    let bac = Bac::new("echec_ecriture");
    let (_, etat) = bac.charger();
    // Un DOSSIER à la place de l'index : le renommage échoue.
    fs::create_dir_all(bac.lieux.index.join("x")).unwrap();
    fs::create_dir_all(&bac.lieux.images).unwrap();
    fs::write(bac.lieux.images.join("autre.png"), b"x").unwrap();
    assert!(!sauver(&bac.lieux, &mut [texte("a")], &etat));
    assert!(bac.lieux.images.join("autre.png").exists());

    // Un FICHIER à la place du dossier d'images : l'écriture échoue.
    let bac = Bac::new("echec_image");
    let (_, etat) = bac.charger();
    fs::write(&bac.lieux.images, b"x").unwrap();
    let mut historique = [image(3)];
    sauver(&bac.lieux, &mut historique, &etat);
    assert!(historique[0].rgba_en_memoire().is_some(), "l'image n'est pas perdue");
}

// ---- migration ----

#[test]
fn la_migration_chiffre_tout_puis_supprime_le_clair() {
    let bac = Bac::new("migration");
    let png = bac.poser_l_ancien("code 4242");
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 0 }));
    assert!(!bac.lieux.ancien_index.exists());
    assert!(!bac.lieux.anciennes_images.exists());
    assert!(!contient(&fs::read(&bac.lieux.index).unwrap(), b"4242"));

    let (relu, etat) = bac.charger();
    assert_eq!(relu.len(), 2);
    assert_eq!(relu[0], texte("code 4242"));
    assert_eq!(relu[1].to_png_bytes().unwrap(), png);
    assert!(etat.autorisee);
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Rien), "la seconde fois, rien à faire");
}

#[test]
fn une_migration_impossible_laisse_le_clair_et_se_lit_en_lecture_seule() {
    let bac = Bac::new("migration_echec");
    let png = bac.poser_l_ancien("a");
    // Un FICHIER à la place du dossier d'images chiffrées.
    fs::write(&bac.lieux.images, b"x").unwrap();
    assert!(migrer(&bac.lieux).is_err());
    assert!(!bac.lieux.index.exists());

    let (mut relu, etat) = bac.charger();
    assert_eq!(relu.len(), 2, "l'historique reste visible");
    assert!(!sauver(&bac.lieux, &mut relu, &etat));
    assert_eq!(fs::read(bac.lieux.anciennes_images.join("00000000000000aa.png")).unwrap(), png);

    // L'obstacle levé, le lancement suivant y arrive.
    fs::remove_file(&bac.lieux.images).unwrap();
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 0 }));
    assert_eq!(bac.charger().0, relu);
}

#[test]
fn un_ancien_index_abime_n_est_ni_migre_ni_supprime() {
    let bac = Bac::new("migration_abime");
    bac.poser_l_ancien("a");
    fs::write(&bac.lieux.ancien_index, "entries = [ coupé").unwrap();
    assert!(migrer(&bac.lieux).is_err());
    assert!(bac.lieux.ancien_index.exists());
    assert_eq!(nombre_de_fichiers(&bac.lieux.anciennes_images), 1);
    assert!(!sauver(&bac.lieux, &mut [texte("b")], &bac.charger().1));
}

#[test]
fn une_migration_coupee_apres_l_index_se_termine() {
    let bac = Bac::new("migration_coupee");
    bac.poser_l_ancien("a");
    let index = fs::read(&bac.lieux.ancien_index).unwrap();
    assert!(migrer(&bac.lieux).is_ok());
    let attendu = bac.charger().0;
    // Coupée pendant la suppression : les images sont parties, l'index en clair est resté.
    fs::write(&bac.lieux.ancien_index, index).unwrap();
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 0 }));
    assert_eq!(bac.charger().0, attendu, "ni perte ni doublon");
}

#[test]
fn un_clair_reapparu_est_fusionne_sans_doublon() {
    let bac = Bac::new("migration_fusion");
    let (_, etat) = bac.charger();
    assert!(sauver(&bac.lieux, &mut [texte("chiffré"), texte("commun")], &etat));
    fs::write(
        &bac.lieux.ancien_index,
        "[[entries]]\ntype = \"text\"\nvalue = \"récent\"\n[[entries]]\ntype = \"text\"\nvalue = \"commun\"\n",
    )
    .unwrap();
    assert!(migrer(&bac.lieux).is_ok());
    assert_eq!(bac.charger().0, [texte("récent"), texte("commun"), texte("chiffré")]);
}

#[test]
fn un_index_chiffre_illisible_bloque_la_migration() {
    let bac = Bac::new("migration_bloquee");
    bac.poser_l_ancien("a");
    fs::write(&bac.lieux.index, [MAGIE.as_slice(), b"abime"].concat()).unwrap();
    assert!(migrer(&bac.lieux).is_err());
    assert!(bac.lieux.ancien_index.exists());
    assert_eq!(nombre_de_fichiers(&bac.lieux.anciennes_images), 1);
}

/// ⛔ Le déménagement du 2026-10-29 COPIE quand les deux dossiers sont sur deux volumes :
/// l'original en clair restait dans le profil itinérant.
#[test]
fn les_images_restees_dans_le_dossier_itinerant_partent_aussi() {
    let bac = Bac::new("migration_itinerant");
    let contenu = bac.poser_l_ancien("a");
    fs::create_dir_all(&bac.lieux.images_itinerantes).unwrap();
    fs::write(bac.lieux.images_itinerantes.join("00000000000000aa.png"), &contenu).unwrap();
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 0 }));
    assert!(!bac.lieux.images_itinerantes.exists());
    assert_eq!(bac.charger().0[1].to_png_bytes().unwrap(), contenu);
}

/// ⛔ Un ancien index impossible à supprimer faisait REVENIR les entrées effacées depuis.
#[test]
fn une_entree_effacee_ne_revient_pas_d_un_index_indestructible() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let bac = Bac::new("migration_verrou");
    bac.poser_l_ancien("mot de passe");
    let verrou = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&bac.lieux.ancien_index).unwrap();
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 1 }));

    let (mut historique, etat) = bac.charger();
    historique.remove(0);
    assert!(sauver(&bac.lieux, &mut historique, &etat));
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 1 }));
    assert_eq!(bac.charger().0, historique, "le mot de passe effacé ne revient pas");

    drop(verrou);
    assert_eq!(migrer(&bac.lieux), Ok(Migration::Faite { restes: 0 }));
    assert_eq!(bac.charger().0, historique);
    assert!(!bac.lieux.marque().exists());
}

#[test]
fn le_texte_lu_dans_une_image_survit_au_rechargement() {
    let bac = Bac::new("texte-lu");
    let (_, etat) = bac.charger();
    let mut historique = vec![image(3), image(5)];
    historique[0].poser_texte(Some("Facture été".into()));
    assert!(sauver(&bac.lieux, &mut historique, &etat));
    assert!(!contient(&fs::read(&bac.lieux.index).unwrap(), b"Facture"));
    // Par le cache de miniature s'il est là, puis par le décodage complet.
    for tour in 0..2 {
        let (relu, _) = bac.charger();
        assert_eq!(relu[0].texte(), Some("Facture été"), "tour {tour}");
        assert_eq!(relu[1].texte(), None, "pas encore lue");
        for fichier in fichiers_de(&bac.lieux.images).unwrap() {
            if fichier.to_string_lossy().ends_with(".vig") {
                fs::remove_file(fichier).unwrap();
            }
        }
    }
}
