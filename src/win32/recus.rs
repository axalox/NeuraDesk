//! **LA SALLE D'ATTENTE DES FICHIERS REÇUS DU SERVEUR** (voir `fichiers_sync`).
//!
//! Un script ou une configuration de remappage qui arrive du serveur n'entre JAMAIS dans le dossier vivant
//! (`scripts\`, `touches\`) : il est posé dans `<dossier>\.recus\<même chemin>`, que ni la page, ni le moteur, ni un
//! terminal ne lisent. Il n'en sort que quand la personne l'a OUVERT, LU et validé — ou il est refusé, et disparaît.
//!
//! Pourquoi un EMPLACEMENT et non une liste d'empreintes (revue de sécurité, 2026-12-06) : une liste se contourne
//! (fins de ligne, BOM, troncature, collision d'empreinte), alors qu'un fichier qui n'est pas dans le dossier vivant
//! ne peut tout simplement pas être lancé — ni servir d'interpréteur piégé (`python.bat`) à un autre script.
//!
//! ⛔ Les fonctions d'ici ne valident AUCUN nom : l'appelant l'a fait (`nom_valide`, `sure`) AVANT.

use std::fs;
use std::path::{Path, PathBuf};

pub const DOSSIER: &str = ".recus";
/// Combien de niveaux de dossiers on parcourt pour lister (4 dossiers + le fichier).
const NIVEAUX_MAX: usize = 5;
/// Au plus ce nombre de fichiers listés : un dossier piégé ne doit pas geler l'interface.
const FICHIERS_MAX: usize = 2000;

/// Le chemin d'un fichier en attente. `extension` : `Some("toml")` pour une configuration (dont la référence n'en porte pas).
pub fn chemin(racine: &Path, reference: &str, extension: Option<&str>) -> PathBuf {
    let mut p = racine.join(DOSSIER).join(reference);
    if let Some(e) = extension {
        let mut nom = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        nom.push(".");
        nom.push(e);
        p.set_file_name(nom);
    }
    p
}

pub fn lire(racine: &Path, reference: &str, extension: Option<&str>) -> Option<String> {
    let p = chemin(racine, reference, extension);
    if fs::metadata(&p).ok()?.len() > 512 * 1024 {
        return None;
    }
    String::from_utf8(fs::read(p).ok()?).ok()
}

pub fn ecrire(racine: &Path, reference: &str, extension: Option<&str>, texte: &str) -> Result<(), String> {
    let p = chemin(racine, reference, extension);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("salle d'attente : {e}"))?;
    }
    if crate::config::write_atomique(&p, texte.to_string()) {
        Ok(())
    } else {
        Err(format!("« {reference} » n'a pas pu être mis en attente"))
    }
}

/// Retire un fichier en attente (et les dossiers de la salle qui se retrouvent vides). Rien à faire s'il n'y est pas.
pub fn supprimer(racine: &Path, reference: &str, extension: Option<&str>) {
    let p = chemin(racine, reference, extension);
    let _ = fs::remove_file(&p);
    let fin = racine.join(DOSSIER);
    let mut courant = p.parent().map(Path::to_path_buf);
    while let Some(d) = courant {
        if d == fin || !d.starts_with(&fin) || fs::remove_dir(&d).is_err() {
            break;
        }
        courant = d.parent().map(Path::to_path_buf);
    }
}

/// Les références en attente (sans l'extension), triées. L'appelant revalide chaque nom.
pub fn lister(racine: &Path, extension: Option<&str>) -> Vec<String> {
    let mut sortie = Vec::new();
    parcourir(&racine.join(DOSSIER), "", extension, &mut sortie);
    sortie.sort();
    sortie
}

fn parcourir(dossier: &Path, prefixe: &str, extension: Option<&str>, sortie: &mut Vec<String>) {
    if prefixe.split('/').filter(|s| !s.is_empty()).count() >= NIVEAUX_MAX {
        return;
    }
    let Ok(entrees) = fs::read_dir(dossier) else { return };
    for e in entrees.flatten() {
        if sortie.len() >= FICHIERS_MAX {
            return;
        }
        let Ok(nom) = e.file_name().into_string() else { continue };
        let Ok(meta) = e.metadata() else { continue };
        let chemin = if prefixe.is_empty() { nom.clone() } else { format!("{prefixe}/{nom}") };
        if meta.is_dir() {
            parcourir(&e.path(), &chemin, extension, sortie);
        } else if meta.is_file() {
            match extension {
                Some(x) => {
                    if let Some(base) = chemin.strip_suffix(&format!(".{x}")) {
                        sortie.push(base.to_string());
                    }
                }
                None => sortie.push(chemin),
            }
        }
    }
}

/// Garde une copie d'un fichier vivant dans `<racine>\.conflits\` avant de l'écraser ou de le supprimer : rien venu du
/// serveur ne détruit un fichier sans laisser de trace. Au plus `GARDES` copies, les plus anciennes partent.
pub const DOSSIER_CONFLITS: &str = ".conflits";
const GARDES: usize = 50;

pub fn garder(racine: &Path, reference: &str, texte: &str, maintenant: i64) {
    let dossier = racine.join(DOSSIER_CONFLITS);
    if fs::create_dir_all(&dossier).is_err() {
        return;
    }
    let _ = fs::write(dossier.join(format!("{}.{maintenant}", reference.replace('/', "~"))), texte);
    let Ok(entrees) = fs::read_dir(&dossier) else { return };
    let mut fichiers: Vec<(std::time::SystemTime, PathBuf)> =
        entrees.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if fichiers.len() > GARDES {
        fichiers.sort();
        for (_, p) in fichiers.iter().take(fichiers.len() - GARDES) {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn racine(etiquette: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neuradesk-recus-{etiquette}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn un_fichier_en_attente_s_ecrit_se_liste_se_lit_et_part() {
        let r = racine("cycle");
        ecrire(&r, "Reseau/ping.sh", None, "echo ok").unwrap();
        ecrire(&r, "a.sh", None, "x").unwrap();
        assert_eq!(lister(&r, None), vec!["Reseau/ping.sh".to_string(), "a.sh".to_string()]);
        assert_eq!(lire(&r, "Reseau/ping.sh", None).as_deref(), Some("echo ok"));
        supprimer(&r, "Reseau/ping.sh", None);
        assert_eq!(lister(&r, None), vec!["a.sh".to_string()]);
        assert!(!r.join(DOSSIER).join("Reseau").exists(), "le dossier vide de la salle est retiré aussi");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn une_configuration_porte_son_extension_dans_la_salle() {
        let r = racine("toml");
        ecrire(&r, "Jeux/Mine", Some("toml"), "nom = \"Mine\"").unwrap();
        assert!(r.join(DOSSIER).join("Jeux").join("Mine.toml").is_file());
        assert_eq!(lister(&r, Some("toml")), vec!["Jeux/Mine".to_string()]);
        assert_eq!(lister(&r, None), vec!["Jeux/Mine.toml".to_string()]);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn la_salle_est_invisible_pour_les_listes_vivantes() {
        let r = racine("invisible");
        ecrire(&r, "x.sh", None, "x").unwrap();
        // Les deux listeurs vivants ignorent un dossier dont le nom commence par un point.
        assert!(crate::win32::scripts::lister(&r).is_empty());
        assert!(crate::win32::scripts::lister_dossiers(&r).is_empty());
        assert!(crate::win32::remappage_configs::lister(&r).is_empty());
        assert!(crate::win32::remappage_configs::lister_dossiers(&r).is_empty());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn les_copies_gardees_sont_bornees() {
        let r = racine("gardes");
        for n in 0..(GARDES + 10) {
            garder(&r, "x.sh", "v", n as i64);
        }
        assert!(fs::read_dir(r.join(DOSSIER_CONFLITS)).unwrap().count() <= GARDES);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn un_script_recu_ne_devient_vivant_que_valide_sur_le_texte_lu() {
        use crate::win32::scripts;
        let r = racine("valider");
        ecrire(&r, "evil.sh", None, "echo A").unwrap();
        assert!(scripts::lister(&r).is_empty(), "en attente : pas dans la liste vivante");
        assert!(scripts::lire(&r, "evil.sh").is_err());
        let lu = scripts::empreinte("echo A");
        // Le serveur remplace la version entre la lecture et le clic : refus.
        ecrire(&r, "evil.sh", None, "echo B").unwrap();
        assert!(scripts::valider_recu(&r, "evil.sh", lu).is_err());
        assert!(scripts::lire(&r, "evil.sh").is_err());
        scripts::valider_recu(&r, "evil.sh", scripts::empreinte("echo B")).unwrap();
        assert_eq!(scripts::lire(&r, "evil.sh").unwrap().trim(), "echo B");
        assert!(lister(&r, None).is_empty());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn un_nom_hostile_ne_se_valide_pas() {
        use crate::win32::scripts;
        let r = racine("hostile");
        assert!(scripts::valider_recu(&r, "../x.sh", 0).is_err());
        assert!(scripts::refuser_recu(&r, "a:b.sh").is_err());
        let _ = fs::remove_dir_all(&r);
    }
}
