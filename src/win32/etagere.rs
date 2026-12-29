//! **L'ÉTAGÈRE DE FICHIERS — le modèle** : une liste de CHEMINS, sa sauvegarde, et l'état de chaque élément.
//!
//! ⛔ **RIEN ICI NE TOUCHE À UN FICHIER DE L'UTILISATEUR** : ni copie, ni déplacement, ni suppression, ni ouverture.
//! « Retirer » et « Vider » changent la liste, et elle seule. L'état se lit par les seuls ATTRIBUTS : un fichier OneDrive
//! resté en ligne n'est pas téléchargé.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

const FICHIER: &str = "etagere.json";
/// Au-delà, ce n'est plus une étagère : le surplus est refusé, et la page le dit.
pub const MAX_ELEMENTS: usize = 500;
const ATTRIBUT_DOSSIER: u32 = 0x10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    /// Valable pour cette session : la page désigne un élément par lui, jamais par un chemin.
    pub id: u64,
    pub chemin: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Etagere {
    elements: Vec<Element>,
    prochain: u64,
}

/// Ce qu'un ajout a donné.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bilan {
    pub ajoutes: usize,
    pub deja_la: usize,
    /// Étagère pleine, chemin relatif ou impossible à enregistrer.
    pub refuses: usize,
}

/// Windows ne distingue pas la casse ; `C:\a\` et `C:\a` sont le même dossier.
fn cle(chemin: &Path) -> String {
    chemin.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

impl Etagere {
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    pub fn chemin(&self, id: u64) -> Option<&Path> {
        self.elements.iter().find(|e| e.id == id).map(|e| e.chemin.as_path())
    }

    /// L'étagère augmentée de ces chemins, sans doublon.
    pub fn avec(&self, chemins: &[PathBuf]) -> (Etagere, Bilan) {
        let mut suite = self.clone();
        let mut connus: std::collections::HashSet<String> = suite.elements.iter().map(|e| cle(&e.chemin)).collect();
        let mut bilan = Bilan::default();
        for chemin in chemins {
            if connus.contains(&cle(chemin)) {
                bilan.deja_la += 1;
            } else if suite.elements.len() >= MAX_ELEMENTS || !chemin.is_absolute() || chemin.to_str().is_none() {
                bilan.refuses += 1;
            } else {
                connus.insert(cle(chemin));
                suite.elements.push(Element { id: suite.prochain, chemin: chemin.clone() });
                suite.prochain += 1;
                bilan.ajoutes += 1;
            }
        }
        (suite, bilan)
    }

    pub fn sans(&self, id: u64) -> Etagere {
        Etagere { elements: self.elements.iter().filter(|e| e.id != id).cloned().collect(), prochain: self.prochain }
    }

    /// Les numéros ne repartent pas de zéro : un geste en retard de la page ne désigne jamais un autre élément.
    pub fn videe(&self) -> Etagere {
        Etagere { elements: Vec::new(), prochain: self.prochain }
    }

    fn en_texte(&self) -> String {
        let chemins: Vec<&str> = self.elements.iter().filter_map(|e| e.chemin.to_str()).collect();
        json!({ "version": 1, "chemins": chemins }).to_string()
    }

    /// `None` si le texte n'est pas une étagère.
    fn depuis_texte(texte: &str) -> Option<Etagere> {
        let lu: Value = serde_json::from_str(texte).ok()?;
        let chemins: Vec<PathBuf> = lu.get("chemins")?.as_array()?.iter().filter_map(|c| c.as_str().map(PathBuf::from)).collect();
        Some(Etagere::default().avec(&chemins).0)
    }
}

/// Lit l'étagère enregistrée. Un fichier illisible n'est JAMAIS écrasé : il est mis de côté (`etagere.json.illisible`), et
/// si même cela échoue, `Err` — l'appelant n'enregistre alors plus rien.
pub fn charger() -> Result<Etagere, String> {
    crate::config::config_path(FICHIER).map_or_else(|| Err("dossier de configuration introuvable".to_string()), |c| charger_de(&c))
}

fn charger_de(chemin: &Path) -> Result<Etagere, String> {
    let texte = match std::fs::read_to_string(chemin) {
        Ok(texte) => texte,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Etagere::default()),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if let Some(etagere) = Etagere::depuis_texte(&texte) {
        return Ok(etagere);
    }
    let cote = chemin.with_extension("json.illisible");
    crate::diag!("[etagere] fichier illisible, mis de côté : {}", cote.display());
    std::fs::rename(chemin, cote).map(|()| Etagere::default()).map_err(|e| e.to_string())
}

/// Les chemins de l'étagère enregistrée, en LECTURE SEULE (`charger` met de côté
/// un fichier illisible). `None` : on ne sait pas ce qu'elle tient.
pub fn chemins_enregistres() -> Option<Vec<PathBuf>> {
    let texte = match std::fs::read_to_string(crate::config::config_path(FICHIER)?) {
        Ok(texte) => texte,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    Etagere::depuis_texte(&texte).map(|e| e.elements.into_iter().map(|e| e.chemin).collect())
}

pub fn enregistrer(etagere: &Etagere) -> bool {
    crate::config::write_config_atomique(FICHIER, etagere.en_texte())
}

/// Ce qu'on sait d'un élément sans l'ouvrir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Present { dossier: bool, en_ligne: bool },
    /// Déplacé, renommé ou supprimé.
    Disparu,
    /// Disque débranché, partage réseau absent, droits : le fichier existe peut-être encore.
    Injoignable,
}

/// ⚠️ Peut BLOQUER plusieurs secondes sur un partage réseau absent : jamais sur le fil des fenêtres.
pub fn examiner(chemin: &Path) -> Etat {
    match std::fs::symlink_metadata(chemin) {
        Ok(m) => Etat::Present {
            dossier: m.file_attributes() & ATTRIBUT_DOSSIER != 0,
            en_ligne: crate::win32::doublons::est_en_ligne_seulement(m.file_attributes()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && racine_presente(chemin) => Etat::Disparu,
        Err(_) => Etat::Injoignable,
    }
}

/// Un lecteur débranché répond lui aussi « introuvable » : la racine (`E:\`) tranche.
fn racine_presente(chemin: &Path) -> bool {
    chemin.ancestors().last().is_some_and(|racine| std::fs::metadata(racine).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chemins(noms: &[&str]) -> Vec<PathBuf> {
        noms.iter().map(PathBuf::from).collect()
    }

    fn bac(nom: &str) -> PathBuf {
        let bac = std::env::temp_dir().join(format!("neuradesk-etagere-{nom}-{}", std::process::id()));
        std::fs::create_dir_all(&bac).expect("bac");
        bac
    }

    #[test]
    fn un_element_deja_la_n_est_pas_double() {
        let (e, bilan) = Etagere::default().avec(&chemins(&["C:\\a\\B.txt", "c:\\A\\b.TXT", "C:\\a\\", "C:\\a", "relatif.txt"]));
        assert_eq!(bilan, Bilan { ajoutes: 2, deja_la: 2, refuses: 1 });
        assert_eq!(e.elements().len(), 2);
    }

    #[test]
    fn l_etagere_pleine_refuse_le_surplus() {
        let trop: Vec<PathBuf> = (0..MAX_ELEMENTS + 3).map(|i| PathBuf::from(format!("C:\\{i}"))).collect();
        assert_eq!(Etagere::default().avec(&trop).1, Bilan { ajoutes: MAX_ELEMENTS, deja_la: 0, refuses: 3 });
    }

    #[test]
    fn un_numero_n_est_jamais_reutilise() {
        let (e, _) = Etagere::default().avec(&chemins(&["C:\\a", "C:\\b"]));
        let (e, _) = e.videe().avec(&chemins(&["C:\\c"]));
        assert_eq!(e.elements()[0].id, 2);
        assert_eq!(e.chemin(0), None);
    }

    #[test]
    fn retirer_et_vider_laissent_les_fichiers() {
        let bac = bac("retirer");
        let fichier = bac.join("précieux.txt");
        std::fs::write(&fichier, "contenu").unwrap();
        let (e, _) = Etagere::default().avec(&[fichier.clone(), bac.clone()]);
        assert!(e.sans(0).videe().elements().is_empty());
        assert_eq!(std::fs::read_to_string(&fichier).unwrap(), "contenu");
        let _ = std::fs::remove_dir_all(bac);
    }

    #[test]
    fn la_liste_survit_a_un_enregistrement() {
        let (e, _) = Etagere::default().avec(&chemins(&["C:\\été\\a \"b\".txt", "\\\\serveur\\partage\\c"]));
        assert_eq!(Etagere::depuis_texte(&e.en_texte()), Some(e));
    }

    #[test]
    fn un_fichier_illisible_est_mis_de_cote_pas_ecrase() {
        let bac = bac("illisible");
        let chemin = bac.join(FICHIER);
        assert_eq!(charger_de(&chemin), Ok(Etagere::default()), "absent : étagère vide");
        std::fs::write(&chemin, "{\"chemins\": [tronq").unwrap();
        assert_eq!(charger_de(&chemin), Ok(Etagere::default()));
        assert_eq!(std::fs::read_to_string(bac.join("etagere.json.illisible")).unwrap(), "{\"chemins\": [tronq");
        let _ = std::fs::remove_dir_all(bac);
    }

    #[test]
    fn l_etat_distingue_disparu_et_injoignable() {
        let bac = bac("etat");
        let fichier = bac.join("f.txt");
        std::fs::write(&fichier, "x").unwrap();
        assert_eq!(examiner(&fichier), Etat::Present { dossier: false, en_ligne: false });
        assert_eq!(examiner(&bac), Etat::Present { dossier: true, en_ligne: false });
        std::fs::remove_file(&fichier).unwrap();
        assert_eq!(examiner(&fichier), Etat::Disparu);
        // Une lettre de lecteur libre, s'il y en a une.
        if let Some(libre) = ('D'..='Z').rev().map(|l| format!("{l}:\\")).find(|r| std::fs::metadata(r).is_err()) {
            assert_eq!(examiner(&Path::new(&libre).join("f.txt")), Etat::Injoignable);
        }
        let _ = std::fs::remove_dir_all(bac);
    }
}
