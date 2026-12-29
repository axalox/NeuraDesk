//! ⛔ Une clé TEMPORAIRE sous `HKCU\Software\NeuraDeskTestsDemarrage-*` et un dossier temporaire :
//! les vraies entrées de démarrage ne sont jamais touchées.

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::System::Registry::RegDeleteTreeW;

use super::*;
use crate::win32::registry_util::{write_binary_value, write_string_value};

struct Bac {
    cle: String,
    dossier: PathBuf,
}

impl Bac {
    fn neuf() -> Self {
        static NUMERO: AtomicU32 = AtomicU32::new(0);
        let nom = format!("{}-{}", std::process::id(), NUMERO.fetch_add(1, Ordering::Relaxed));
        let dossier = std::env::temp_dir().join(format!("nd-demarrage-{nom}"));
        std::fs::create_dir_all(&dossier).expect("dossier");
        Self { cle: format!(r"Software\NeuraDeskTestsDemarrage-{nom}"), dossier }
    }

    fn sous(&self, nom: &str) -> String {
        format!(r"{}\{nom}", self.cle)
    }

    fn emplacements(&self) -> Vec<Emplacement> {
        let registre = |id, run: &str, approbation: &str| Emplacement {
            id,
            libelle: id,
            source: Source::Registre { racine: HKEY_CURRENT_USER, cle: self.sous(run) },
            racine_approbation: HKEY_CURRENT_USER,
            cle_approbation: self.sous(approbation),
            machine: false,
        };
        vec![
            registre("run", "Run", "OkRun"),
            registre("run32", "Run32", "OkRun32"),
            Emplacement {
                id: "dossier",
                libelle: "dossier",
                source: Source::Dossier(self.dossier.clone()),
                racine_approbation: HKEY_CURRENT_USER,
                cle_approbation: self.sous("OkDossier"),
                machine: false,
            },
        ]
    }

    fn programme(&self, run: &str, nom: &str, commande: &str) {
        assert!(write_string_value(HKEY_CURRENT_USER, &self.sous(run), nom, commande));
    }

    fn approbation(&self, cle: &str, nom: &str, octets: &[u8]) {
        assert!(write_binary_value(HKEY_CURRENT_USER, &self.sous(cle), nom, octets));
    }

    fn lu(&self, cle: &str, nom: &str) -> Option<Vec<u8>> {
        lire_valeurs(HKEY_CURRENT_USER, &self.sous(cle)).expect("lecture").into_iter().find(|v| v.0 == nom).map(|v| v.2)
    }

    fn entree(&self, emplacement: &str, nom: &str) -> Entree {
        lister(&self.emplacements()).0.into_iter().find(|e| e.emplacement == emplacement && e.nom == nom).expect("entrée")
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let cle: Vec<u16> = self.cle.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY : chaîne terminée par zéro ; seule la clé de ce test est visée.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(cle.as_ptr())) };
        let _ = std::fs::remove_dir_all(&self.dossier);
    }
}

fn etat(premier: u8) -> [u8; 12] {
    let mut o = [0u8; 12];
    o[0] = premier;
    o
}

#[test]
fn le_bit_zero_dit_desactive() {
    let binaire = |o: &[u8]| etat_de(Some((REG_BINARY.0, o)));
    assert_eq!(etat_de(None), Etat::Actif);
    for (premier, attendu) in [(2, Etat::Actif), (6, Etat::Actif), (3, Etat::Inactif), (1, Etat::Inactif)] {
        assert_eq!(binaire(&etat(premier)), attendu, "octet {premier}");
    }
    assert_eq!(binaire(&[2, 0]), Etat::Illisible);
    assert_eq!(etat_de(Some((REG_SZ.0, &etat(2)))), Etat::Illisible);
}

#[test]
fn les_octets_ecrits_suivent_le_format_de_windows() {
    let date = 0x01DC_BBCB_DA44_6480u64;
    let coupe = nouveaux_octets(None, false, date);
    assert_eq!(coupe[..4], [3, 0, 0, 0]);
    assert_eq!(coupe[4..], date.to_le_bytes());
    assert_eq!(nouveaux_octets(Some(&coupe), true, date), etat(2));
    assert_eq!(nouveaux_octets(Some(&etat(1)), true, date), etat(2));
    assert_eq!(nouveaux_octets(Some(&etat(6)), false, date)[0], 7);
    assert_eq!(nouveaux_octets(Some(&etat(7)), true, date), etat(6));
}

#[test]
fn liste_les_sources_et_ignore_les_approbations_orphelines() {
    let bac = Bac::neuf();
    bac.programme("Run", "Outil", r"C:\outil.exe -x");
    bac.programme("Run32", "Outil", r"C:\outil32.exe");
    bac.approbation("OkRun32", "Outil", &etat(3));
    bac.approbation("OkRun", "Disparu", &etat(2));
    std::fs::write(bac.dossier.join("Raccourci.lnk"), b"x").expect("fichier");
    std::fs::write(bac.dossier.join("desktop.ini"), b"x").expect("fichier");

    let (entrees, erreurs) = lister(&bac.emplacements());

    assert!(erreurs.is_empty(), "{erreurs:?}");
    let vues: Vec<_> = entrees.iter().map(|e| (e.emplacement, e.nom.as_str(), e.etat)).collect();
    assert_eq!(vues, [("run", "Outil", Etat::Actif), ("run32", "Outil", Etat::Inactif), ("dossier", "Raccourci.lnk", Etat::Actif)]);
}

#[test]
fn desactiver_puis_activer_sans_toucher_a_l_entree() {
    let bac = Bac::neuf();
    bac.programme("Run", "Outil", r"C:\outil.exe");

    regler(&bac.emplacements(), &bac.entree("run", "Outil"), false).expect("désactivé");
    assert_eq!(bac.entree("run", "Outil").etat, Etat::Inactif);
    assert_eq!(bac.lu("OkRun", "Outil").expect("valeur")[0], 3);
    assert_eq!(bac.entree("run", "Outil").commande, r"C:\outil.exe");

    regler(&bac.emplacements(), &bac.entree("run", "Outil"), true).expect("activé");
    assert_eq!(bac.lu("OkRun", "Outil"), Some(etat(2).to_vec()));
}

#[test]
fn un_fichier_du_dossier_se_desactive_sans_etre_deplace() {
    let bac = Bac::neuf();
    let fichier = bac.dossier.join("Outil.lnk");
    std::fs::write(&fichier, b"x").expect("fichier");

    regler(&bac.emplacements(), &bac.entree("dossier", "Outil.lnk"), false).expect("désactivé");

    assert_eq!(bac.entree("dossier", "Outil.lnk").etat, Etat::Inactif);
    assert!(fichier.is_file());
}

#[test]
fn une_entree_perimee_n_est_pas_ecrite() {
    let bac = Bac::neuf();
    bac.programme("Run", "Outil", r"C:\ancien.exe");
    let montree = bac.entree("run", "Outil");
    bac.programme("Run", "Outil", r"C:\autre.exe");

    assert!(regler(&bac.emplacements(), &montree, false).is_err());
    assert_eq!(bac.lu("OkRun", "Outil"), None);
}

#[test]
fn une_approbation_illisible_reste_intacte() {
    let bac = Bac::neuf();
    bac.programme("Run", "Outil", r"C:\outil.exe");
    bac.programme("OkRun", "Outil", "texte");
    let montree = bac.entree("run", "Outil");
    assert_eq!(montree.etat, Etat::Illisible);
    let avant = bac.lu("OkRun", "Outil");

    assert!(regler(&bac.emplacements(), &montree, false).is_err());
    assert_eq!(bac.lu("OkRun", "Outil"), avant);
}

#[test]
fn un_refus_d_acces_parle_d_administrateur() {
    assert!(message_de_refus(ERROR_ACCESS_DENIED.0).contains("administrateur"));
    assert!(message_de_refus(1).contains("erreur 1"));
}
