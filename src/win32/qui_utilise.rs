//! **« QUI UTILISE CE FICHIER ? »** — par le Gestionnaire de redémarrage de Windows (Restart Manager), l'API que les
//! installeurs emploient pour savoir quoi fermer avant de remplacer un fichier.
//!
//! Suite documentée : `RmStartSession`, `RmRegisterResources`, `RmGetList`, `RmEndSession`
//! (<https://learn.microsoft.com/windows/win32/api/restartmanager/>). `RmEndSession` est appelé DANS TOUS LES CAS, par
//! le `Drop` de [`Session`].
//!
//! ⛔ **UN FICHIER, PAS UN DOSSIER** : le Restart Manager refuse un dossier (accès refusé). La page ne propose donc
//! l'entrée que sur les fichiers.
//!
//! ⚠️ **BLOQUANT** (il interroge les processus) : jamais sur le fil d'interface.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
};

/// La liste peut grandir entre deux appels : on réessaie, mais pas sans fin.
const ESSAIS_MAX: usize = 5;
/// Au-delà, le message dit combien il en reste.
const NOMS_MAX: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utilisateur {
    pub nom: String,
    pub pid: u32,
}

struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        let code = unsafe { RmEndSession(self.0) };
        if code != ERROR_SUCCESS {
            crate::diag!("[qui-utilise] RmEndSession : code {}", code.0);
        }
    }
}

fn verifier(code: WIN32_ERROR, quoi: &str) -> Result<(), String> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Windows n'a pas su dire qui utilise le fichier ({quoi}, code {})", code.0))
    }
}

/// Les programmes qui tiennent `chemin` ouvert.
pub fn chercher(chemin: &Path) -> Result<Vec<Utilisateur>, String> {
    let mut poignee = 0u32;
    let mut cle = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    verifier(unsafe { RmStartSession(&mut poignee, None, PWSTR(cle.as_mut_ptr())) }, "ouverture")?;
    let session = Session(poignee);

    let large: Vec<u16> = chemin.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let fichiers = [PCWSTR(large.as_ptr())];
    verifier(unsafe { RmRegisterResources(session.0, Some(&fichiers), None, None) }, "inscription")?;

    let mut liste: Vec<RM_PROCESS_INFO> = Vec::new();
    for _ in 0..ESSAIS_MAX {
        let (mut requis, mut nombre, mut redemarrage) = (0u32, liste.len() as u32, 0u32);
        let tampon = (!liste.is_empty()).then(|| liste.as_mut_ptr());
        let code = unsafe { RmGetList(session.0, &mut requis, &mut nombre, tampon, &mut redemarrage) };
        if code == ERROR_MORE_DATA {
            liste = vec![RM_PROCESS_INFO::default(); requis as usize];
            continue;
        }
        verifier(code, "liste")?;
        liste.truncate(nombre as usize);
        return Ok(liste
            .iter()
            .map(|p| Utilisateur { nom: texte(&p.strAppName), pid: p.Process.dwProcessId })
            .collect());
    }
    Err("la liste des programmes n'arrête pas de changer : réessayez".to_string())
}

fn texte(tampon: &[u16]) -> String {
    let fin = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
    String::from_utf16_lossy(&tampon[..fin])
}

/// La phrase montrée dans le panneau.
pub fn phrase(fichier: &str, utilisateurs: &[Utilisateur]) -> String {
    if utilisateurs.is_empty() {
        // « Aucun trouvé » et non « libre » : un pilote ou un autre compte peuvent échapper à la recherche.
        return format!("Aucun programme trouvé qui utilise « {fichier} »");
    }
    let mut noms: Vec<String> = utilisateurs
        .iter()
        .take(NOMS_MAX)
        .map(|u| if u.nom.is_empty() { format!("PID {}", u.pid) } else { format!("{} (PID {})", u.nom, u.pid) })
        .collect();
    if utilisateurs.len() > NOMS_MAX {
        noms.push(format!("+ {}", utilisateurs.len() - NOMS_MAX));
    }
    format!("« {fichier} » est utilisé par : {}", noms.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(nom: &str, pid: u32) -> Utilisateur {
        Utilisateur { nom: nom.to_string(), pid }
    }

    #[test]
    fn la_phrase_nomme_les_programmes_et_compte_le_reste() {
        assert_eq!(phrase("a.txt", &[]), "Aucun programme trouvé qui utilise « a.txt »");
        assert_eq!(phrase("a.txt", &[u("Bloc-notes", 12)]), "« a.txt » est utilisé par : Bloc-notes (PID 12)");
        assert_eq!(phrase("a.txt", &[u("", 7)]), "« a.txt » est utilisé par : PID 7");
        let six: Vec<_> = (1..=6).map(|i| u("p", i)).collect();
        assert_eq!(
            phrase("a", &six),
            "« a » est utilisé par : p (PID 1), p (PID 2), p (PID 3), p (PID 4), + 2"
        );
    }

    #[test]
    fn un_fichier_tenu_ouvert_par_ce_processus_est_retrouve() {
        let chemin = std::env::temp_dir().join(format!("neuradesk-qui-utilise-{}.tmp", std::process::id()));
        let tenu = std::fs::File::create(&chemin).unwrap();
        let trouves = chercher(&chemin);
        drop(tenu);
        let _ = std::fs::remove_file(&chemin);
        assert!(trouves.unwrap().iter().any(|p| p.pid == std::process::id()));
    }
}
