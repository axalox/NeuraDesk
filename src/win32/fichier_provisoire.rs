//! **ÉCRIRE À CÔTÉ PUIS RENOMMER** — les noms de fichiers des exports (PDF, GIF).

use std::path::{Path, PathBuf};

use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};

/// Autant de noms pris de vitesse d'affilée, ce n'est plus une coïncidence.
const ESSAIS_DE_NOM: usize = 20;

/// Le fichier provisoire d'un export : dans le MÊME dossier (le renommage final
/// ne change pas de volume), jamais sur un nom existant.
pub fn a_cote_de(destination: &Path) -> PathBuf {
    let mut nom = destination.file_name().unwrap_or_default().to_os_string();
    nom.push(format!(".partiel-{}", std::process::id()));
    destination.with_file_name(nom)
}

/// `dossier/base.ext`, ou `base (2).ext`… : un export n'écrase jamais rien.
pub fn nom_libre(dossier: &Path, base: &str, extension: &str) -> PathBuf {
    // Sans extension (un dossier), pas de point au bout du nom.
    let point = if extension.is_empty() { "" } else { "." };
    let mut chemin = dossier.join(format!("{base}{point}{extension}"));
    let mut n = 2;
    while chemin.exists() {
        chemin = dossier.join(format!("{base} ({n}){point}{extension}"));
        n += 1;
    }
    chemin
}

/// Renomme `provisoire` en `voulu` **sans jamais remplacer** : si le nom a été
/// pris depuis qu'il a été choisi, un autre est calculé à partir de `base`.
/// Rend le nom réellement posé.
pub fn publier_sans_ecraser(provisoire: &Path, voulu: &Path, base: &str) -> std::io::Result<PathBuf> {
    let dossier = voulu.parent().unwrap_or_else(|| Path::new(""));
    let extension = voulu.extension().unwrap_or_default().to_string_lossy();
    // La forme `\\?\` : `MoveFileExW` refuserait sinon les chemins de plus de 260
    // caractères, que `rename` acceptait.
    let source = std::fs::canonicalize(provisoire).unwrap_or_else(|_| provisoire.to_path_buf());
    let longue = |c: &Path| match (source.parent(), c.file_name()) {
        (Some(p), Some(n)) => p.join(n),
        _ => c.to_path_buf(),
    };
    let mut cible = voulu.to_path_buf();
    let mut essais = 0;
    loop {
        // SAFETY : les deux chaînes vivent pendant l'appel.
        let resultat = unsafe {
            MoveFileExW(&HSTRING::from(source.as_os_str()), &HSTRING::from(longue(&cible).as_os_str()), MOVE_FILE_FLAGS(0))
        };
        let Err(erreur) = resultat else { return Ok(cible) };
        let pris = erreur.code() == ERROR_ALREADY_EXISTS.to_hresult() || erreur.code() == ERROR_FILE_EXISTS.to_hresult();
        essais += 1;
        if !pris || essais >= ESSAIS_DE_NOM {
            return Err(std::io::Error::other(erreur.message()));
        }
        cible = nom_libre(dossier, base, &extension);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publier_ne_remplace_jamais_un_fichier_apparu_entre_temps() {
        let d = std::env::temp_dir().join(format!("neuradesk-publier-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let provisoire = d.join("p.partiel");
        std::fs::write(&provisoire, "neuf").unwrap();
        std::fs::write(d.join("a.gif"), "intrus").unwrap();
        let pose = publier_sans_ecraser(&provisoire, &d.join("a.gif"), "a").unwrap();
        assert_eq!(pose, d.join("a (2).gif"));
        assert_eq!(std::fs::read_to_string(d.join("a.gif")).unwrap(), "intrus");
        assert_eq!(std::fs::read_to_string(pose).unwrap(), "neuf");
        assert!(!provisoire.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_nom_pris_est_numerote_et_le_provisoire_reste_voisin() {
        let d = std::env::temp_dir().join(format!("neuradesk-noms-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(nom_libre(&d, "a", "pdf"), d.join("a.pdf"));
        std::fs::write(d.join("a.pdf"), "x").unwrap();
        assert_eq!(nom_libre(&d, "a", "pdf"), d.join("a (2).pdf"));
        let p = a_cote_de(&d.join("a.pdf"));
        assert_eq!(p.parent(), Some(d.as_path()));
        assert_ne!(p, d.join("a.pdf"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
