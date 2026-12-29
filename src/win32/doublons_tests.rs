//! Tous les tests travaillent dans un dossier temporaire qu'ils créent, et la « corbeille » y est un simple effacement.

use super::*;

/// Un dossier neuf, effacé en sortie de test.
struct Bac(PathBuf);

impl Bac {
    fn nouveau(nom: &str) -> Bac {
        let chemin = std::env::temp_dir().join(format!("neuradesk-doublons-{}-{nom}", std::process::id()));
        let _ = std::fs::remove_dir_all(&chemin);
        std::fs::create_dir_all(&chemin).expect("dossier de test");
        Bac(chemin)
    }

    fn ecrire(&self, nom: &str, contenu: &[u8]) -> PathBuf {
        let chemin = self.0.join(nom);
        std::fs::create_dir_all(chemin.parent().expect("parent")).expect("sous-dossier");
        std::fs::write(&chemin, contenu).expect("écriture");
        chemin
    }

    fn chercher(&self) -> Bilan {
        chercher(&self.0, &[], &Avancement::default())
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn effacer(chemin: &Path) -> Result<(), Echec> {
    std::fs::remove_file(chemin).map_err(|e| Echec::Refuse(e.to_string()))
}

#[test]
fn seuls_les_contenus_identiques_forment_un_groupe() {
    let bac = Bac::nouveau("contenus");
    let gros = vec![7u8; 300 * 1024];
    let mut milieu_different = gros.clone();
    milieu_different[150 * 1024] = 8;
    bac.ecrire("a.bin", &gros);
    bac.ecrire("sous/b.bin", &gros);
    // Même taille, même début et même fin : seule l'empreinte complète le distingue.
    bac.ecrire("c.bin", &milieu_different);
    bac.ecrire("vide1", b"");
    bac.ecrire("vide2", b"");
    let bilan = bac.chercher();
    assert_eq!(bilan.groupes.len(), 1);
    let noms: Vec<_> = bilan.groupes[0].fichiers.iter().map(|f| f.chemin.file_name().unwrap().to_owned()).collect();
    assert_eq!(noms.len(), 2);
    assert!(!noms.iter().any(|n| n == "c.bin"));
}

#[test]
fn un_lien_physique_est_ignore() {
    let bac = Bac::nouveau("liens");
    let a = bac.ecrire("a.txt", b"bonjour");
    std::fs::hard_link(&a, bac.0.join("lien.txt")).expect("lien physique");
    bac.ecrire("b.txt", b"bonjour");
    let bilan = bac.chercher();
    assert!(bilan.groupes.is_empty());
    assert_eq!(bilan.ignores_liens, 2);
}

#[test]
fn les_attributs_en_ligne_seulement_sont_reconnus() {
    assert!(est_en_ligne_seulement(0x1000));
    assert!(est_en_ligne_seulement(0x0004_0000));
    assert!(est_en_ligne_seulement(0x0040_0000));
    // Un fichier OneDrive présent : archive + point de jonction « nuage ».
    assert!(!est_en_ligne_seulement(0x20 | 0x400));
}

#[test]
fn windows_et_les_programmes_ne_s_analysent_pas() {
    let proteges = [PathBuf::from("C:\\Windows")];
    assert!(racine_refusee(Path::new("c:\\windows\\System32"), &proteges).is_some());
    assert!(racine_refusee(Path::new("C:\\Windows.old"), &proteges).is_none());
}

#[test]
fn on_ne_vide_jamais_un_groupe() {
    let bac = Bac::nouveau("tout-cocher");
    bac.ecrire("a", b"x1");
    bac.ecrire("b", b"x1");
    let bilan = bac.chercher();
    assert!(supprimer(&bilan.groupes, &[(0, 0), (0, 1)], &AtomicBool::new(false), effacer).is_err());
    assert!(supprimer(&bilan.groupes, &[(3, 0)], &AtomicBool::new(false), effacer).is_err());
    assert!(supprimer(&bilan.groupes, &[], &AtomicBool::new(false), effacer).is_err());
    assert!(bac.0.join("a").exists() && bac.0.join("b").exists());
}

#[test]
fn supprime_la_copie_et_garde_un_exemplaire() {
    let bac = Bac::nouveau("supprimer");
    bac.ecrire("a", b"meme contenu");
    bac.ecrire("b", b"meme contenu");
    bac.ecrire("c", b"meme contenu");
    let bilan = bac.chercher();
    let fait = supprimer(&bilan.groupes, &[(0, 1), (0, 2)], &AtomicBool::new(false), effacer).expect("sélection valable");
    assert_eq!(fait.faits.len(), 2);
    assert!(bilan.groupes[0].fichiers[0].chemin.exists());
    assert!(retirer(&bilan.groupes, &fait.faits).is_empty());
}

#[test]
fn rien_ne_part_si_un_fichier_a_change_depuis_la_recherche() {
    let bac = Bac::nouveau("change");
    bac.ecrire("a", b"meme contenu");
    bac.ecrire("b", b"meme contenu");
    let bilan = bac.chercher();
    let [garde, vise] = [&bilan.groupes[0].fichiers[0].chemin, &bilan.groupes[0].fichiers[1].chemin];
    // La copie visée a changé.
    std::fs::write(vise, b"meme contenX").expect("écriture");
    let fait = supprimer(&bilan.groupes, &[(0, 1)], &AtomicBool::new(false), effacer).expect("sélection valable");
    assert_eq!((fait.faits.len(), fait.laisses), (0, 1));
    assert!(vise.exists());
    // L'exemplaire conservé a disparu : la copie restante ne part pas.
    std::fs::write(vise, b"meme contenu").expect("écriture");
    std::fs::remove_file(garde).expect("effacement");
    let fait = supprimer(&bilan.groupes, &[(0, 1)], &AtomicBool::new(false), effacer).expect("sélection valable");
    assert_eq!((fait.faits.len(), fait.laisses), (0, 1));
    assert!(vise.exists());
}

#[test]
fn une_recherche_annulee_le_dit() {
    let bac = Bac::nouveau("annule");
    bac.ecrire("a", b"z");
    bac.ecrire("b", b"z");
    let avancement = Avancement::default();
    avancement.annule.store(true, Ordering::Relaxed);
    assert!(chercher(&bac.0, &[], &avancement).groupes.is_empty());
}

#[test]
fn un_dossier_protege_rencontre_en_route_est_saute() {
    let bac = Bac::nouveau("protege");
    bac.ecrire("a", b"meme");
    bac.ecrire("Systeme/b", b"meme");
    let proteges = [bac.0.join("systeme")];
    assert!(chercher(&bac.0, &proteges, &Avancement::default()).groupes.is_empty());
    assert_eq!(bac.chercher().groupes.len(), 1);
}

#[test]
fn arreter_stoppe_la_suppression_en_cours() {
    let bac = Bac::nouveau("arret");
    for nom in ["a", "b", "c"] {
        bac.ecrire(nom, b"meme contenu");
    }
    let bilan = bac.chercher();
    let annule = AtomicBool::new(false);
    let mut envoyes = 0;
    let fait = supprimer(&bilan.groupes, &[(0, 1), (0, 2)], &annule, |chemin| {
        envoyes += 1;
        annule.store(true, Ordering::Relaxed);
        effacer(chemin)
    })
    .expect("sélection valable");
    assert_eq!((envoyes, fait.faits.len(), fait.laisses), (1, 1, 1));
    assert!(bilan.groupes[0].fichiers[2].chemin.exists());
}

#[test]
fn un_fichier_disparu_sans_confirmation_arrete_tout() {
    let bac = Bac::nouveau("disparu");
    for nom in ["a", "b", "c", "d"] {
        bac.ecrire(nom, b"meme contenu");
    }
    let bilan = bac.chercher();
    let mut appels = 0;
    let fait = supprimer(&bilan.groupes, &[(0, 1), (0, 2), (0, 3)], &AtomicBool::new(false), |chemin| {
        appels += 1;
        if appels == 1 {
            return Err(Echec::Refuse("refus".to_string()));
        }
        std::fs::remove_file(chemin).expect("effacement");
        Err(Echec::Disparu)
    })
    .expect("sélection valable");
    // Le troisième n'est jamais tenté, et le premier refus n'occulte pas la disparition.
    assert_eq!(appels, 2);
    assert!(fait.faits.is_empty());
    assert_eq!(fait.disparu.as_ref().map(|d| d.0), Some((0, 2)));
    assert_eq!(fait.laisses, 2);
}

#[test]
fn le_prefixe_verbatim_est_retire() {
    assert_eq!(sans_prefixe(Path::new(r"\\?\C:\a")), PathBuf::from(r"C:\a"));
    assert_eq!(sans_prefixe(Path::new(r"\\?\UNC\srv\partage\a")), PathBuf::from(r"\\srv\partage\a"));
    assert_eq!(sans_prefixe(Path::new(r"\\?\Volume{x}\a")), PathBuf::from(r"\\?\Volume{x}\a"));
}

#[test]
fn une_jonction_vers_un_dossier_protege_est_refusee() {
    let bac = Bac::nouveau("jonction");
    bac.ecrire("systeme/a", b"x");
    let jonction = bac.0.join("raccourci");
    let cree = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&jonction)
        .arg(bac.0.join("systeme"))
        .output()
        .expect("mklink");
    assert!(cree.status.success());
    let proteges = [chemin_reel(&bac.0.join("systeme")).expect("résolution")];
    let refus = racine_analysable(&jonction, &proteges);
    // La jonction est retirée avant l'effacement du bac.
    let _ = std::fs::remove_dir(&jonction);
    assert!(refus.is_err());
    assert!(racine_analysable(&bac.0.join("absent"), &proteges).is_err());
    assert!(racine_analysable(&bac.0, &proteges).is_ok());
}
