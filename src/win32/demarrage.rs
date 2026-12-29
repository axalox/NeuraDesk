//! **LES PROGRAMMES AU DÉMARRAGE** — les clés `Run` (utilisateur, ordinateur, et leurs variantes
//! 32 bits `WOW6432Node`) et les deux dossiers « Démarrage ».
//!
//! Activer / désactiver se fait comme Windows le fait : par une valeur binaire de même nom sous
//! `Explorer\StartupApproved\{Run, Run32, StartupFolder}`. **L'entrée elle-même n'est jamais ni
//! supprimée ni modifiée.**
//!
//! Format relevé sur une machine réelle (lecture seule) : 12 octets — un entier de 32 bits
//! d'état, puis un `FILETIME`. **Le bit 0 dit « désactivé »** : `02` et `06` actifs, `03` et
//! `01` désactivés (avec la date). Valeur absente = actif.
//!
//! NON LISTÉS (la page le dit) : tâches planifiées, services, applications du Store, `RunOnce`,
//! clés imposées par une stratégie de groupe.
//!
//! ⛔ Tout prend des [`Emplacement`] en paramètre : les tests passent une clé temporaire et un
//! dossier temporaire, jamais les vrais.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY,
    REG_EXPAND_SZ, REG_SZ,
};

use crate::win32::registry_util::{ecrire_binaire, lire_valeurs};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROUVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
/// Secondes entre 1601 (époque `FILETIME`) et 1970, en tranches de 100 ns.
const DECALAGE_FILETIME: u64 = 116_444_736_000_000_000;
const TAILLE_ETAT: usize = 12;

/// Où les entrées sont rangées.
pub enum Source {
    Registre { racine: HKEY, cle: String },
    Dossier(PathBuf),
}

pub struct Emplacement {
    pub id: &'static str,
    pub libelle: &'static str,
    pub source: Source,
    pub racine_approbation: HKEY,
    pub cle_approbation: String,
    /// Vaut pour tous les utilisateurs : l'écriture exige l'administrateur.
    pub machine: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Actif,
    Inactif,
    /// La valeur d'approbation n'a pas la forme attendue : on n'y touche pas.
    Illisible,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entree {
    pub emplacement: &'static str,
    pub libelle: &'static str,
    /// Nom de la valeur `Run`, ou nom de fichier avec extension.
    pub nom: String,
    /// Ligne de commande, ou chemin du fichier — pour l'AFFICHAGE seulement.
    pub commande: String,
    pub etat: Etat,
    /// Faux : Windows nous refuserait l'écriture (administrateur requis).
    pub modifiable: bool,
}

fn dossier_connu(id: &GUID) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    // SAFETY : chaîne rendue par le système, libérée ci-dessous.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let chemin = p.to_string().ok().map(PathBuf::from);
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        chemin
    }
}

/// Les vrais emplacements de Windows.
pub fn emplacements() -> Vec<Emplacement> {
    use windows::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};
    let registre = |id, libelle, racine: HKEY, cle: &str, approbation: &str| Emplacement {
        id,
        libelle,
        source: Source::Registre { racine, cle: cle.to_string() },
        racine_approbation: racine,
        cle_approbation: format!(r"{APPROUVE}\{approbation}"),
        machine: racine == HKEY_LOCAL_MACHINE,
    };
    let mut liste = vec![
        registre("hkcu", "Utilisateur", HKEY_CURRENT_USER, RUN, "Run"),
        registre("hkcu32", "Utilisateur (32 bits)", HKEY_CURRENT_USER, RUN_32, "Run32"),
        registre("hklm", "Tous les utilisateurs", HKEY_LOCAL_MACHINE, RUN, "Run"),
        registre("hklm32", "Tous les utilisateurs (32 bits)", HKEY_LOCAL_MACHINE, RUN_32, "Run32"),
    ];
    let dossiers = [
        ("dossier", "Dossier Démarrage", &FOLDERID_Startup, HKEY_CURRENT_USER, false),
        ("commun", "Dossier Démarrage commun", &FOLDERID_CommonStartup, HKEY_LOCAL_MACHINE, true),
    ];
    for (id, libelle, connu, racine, machine) in dossiers {
        match dossier_connu(connu) {
            Some(chemin) => liste.push(Emplacement {
                id,
                libelle,
                source: Source::Dossier(chemin),
                racine_approbation: racine,
                cle_approbation: format!(r"{APPROUVE}\StartupFolder"),
                machine,
            }),
            None => crate::diag!("[demarrage] dossier introuvable : {libelle}"),
        }
    }
    liste
}

/// L'état dit par la valeur d'approbation : `(type, octets)`, ou rien si elle n'existe pas.
pub fn etat_de(approbation: Option<(u32, &[u8])>) -> Etat {
    match approbation {
        None => Etat::Actif,
        Some((genre, octets)) if genre == REG_BINARY.0 && octets.len() == TAILLE_ETAT => {
            if octets[0] & 1 == 0 {
                Etat::Actif
            } else {
                Etat::Inactif
            }
        }
        Some(_) => Etat::Illisible,
    }
}

/// Les 12 octets à écrire. Le bit 2 (`06`) d'une valeur existante est conservé.
pub fn nouveaux_octets(anciens: Option<&[u8]>, activer: bool, horodatage: u64) -> [u8; TAILLE_ETAT] {
    let ancien = anciens.and_then(|o| o.first().copied()).unwrap_or(0);
    let mut octets = [0u8; TAILLE_ETAT];
    if activer {
        octets[0] = (ancien | 2) & !1;
    } else {
        octets[0] = ancien | 3;
        octets[4..].copy_from_slice(&horodatage.to_le_bytes());
    }
    octets
}

fn maintenant_filetime() -> u64 {
    let depuis_1970 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    DECALAGE_FILETIME + (depuis_1970.as_nanos() / 100) as u64
}

/// Le texte d'une valeur `REG_SZ` / `REG_EXPAND_SZ` (les variables restent telles quelles).
fn texte(genre: u32, octets: &[u8]) -> Option<String> {
    if genre != REG_SZ.0 && genre != REG_EXPAND_SZ.0 {
        return None;
    }
    let unites: Vec<u16> = octets.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|&u| u != 0).collect();
    Some(String::from_utf16_lossy(&unites))
}

/// `(nom, commande)` de chaque entrée d'une source.
fn entrees_de(source: &Source) -> Result<Vec<(String, String)>, String> {
    match source {
        Source::Registre { racine, cle } => {
            let valeurs = lire_valeurs(*racine, cle).map_err(|code| format!("erreur Windows {code}"))?;
            Ok(valeurs
                .into_iter()
                // La valeur « (par défaut) » n'a pas de nom : ce n'est pas un programme.
                .filter(|(nom, _, _)| !nom.is_empty())
                .filter_map(|(nom, genre, octets)| texte(genre, &octets).map(|commande| (nom, commande)))
                .collect())
        }
        Source::Dossier(dossier) => {
            let contenu = match std::fs::read_dir(dossier) {
                Ok(contenu) => contenu,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(e) => return Err(e.to_string()),
            };
            let mut entrees = Vec::new();
            for element in contenu {
                let element = element.map_err(|e| e.to_string())?;
                let nom = element.file_name().to_string_lossy().into_owned();
                if element.path().is_file() && !nom.eq_ignore_ascii_case("desktop.ini") {
                    entrees.push((nom, element.path().display().to_string()));
                }
            }
            Ok(entrees)
        }
    }
}

/// Windows nous laisserait-il écrire l'approbation ? (ouverture seule, rien n'est écrit)
fn modifiable(e: &Emplacement) -> bool {
    let cle: Vec<u16> = e.cle_approbation.encode_utf16().chain(std::iter::once(0)).collect();
    let mut poignee = HKEY::default();
    // SAFETY : chaîne terminée par zéro ; la poignée ouverte est refermée.
    unsafe {
        let statut = RegOpenKeyExW(e.racine_approbation, PCWSTR(cle.as_ptr()), Some(0), KEY_SET_VALUE, &mut poignee);
        if statut == ERROR_SUCCESS {
            let _ = RegCloseKey(poignee);
        }
        // Clé absente : créable chez l'utilisateur.
        statut == ERROR_SUCCESS || (statut == ERROR_FILE_NOT_FOUND && !e.machine)
    }
}

fn lister_un(e: &Emplacement) -> Result<Vec<Entree>, String> {
    let entrees = entrees_de(&e.source)?;
    if entrees.is_empty() {
        return Ok(Vec::new());
    }
    let approbations = lire_valeurs(e.racine_approbation, &e.cle_approbation).map_err(|code| format!("erreur Windows {code}"))?;
    let modifiable = modifiable(e);
    Ok(entrees
        .into_iter()
        .map(|(nom, commande)| {
            // Les noms de valeur du registre ignorent la casse.
            let trouvee = approbations.iter().find(|(n, _, _)| n.to_lowercase() == nom.to_lowercase());
            let etat = etat_de(trouvee.map(|(_, genre, octets)| (*genre, octets.as_slice())));
            Entree { emplacement: e.id, libelle: e.libelle, nom, commande, etat, modifiable }
        })
        .collect())
}

/// Toutes les entrées, triées par nom, et les emplacements qui n'ont pas pu être lus.
pub fn lister(emplacements: &[Emplacement]) -> (Vec<Entree>, Vec<String>) {
    let (mut entrees, mut erreurs) = (Vec::new(), Vec::new());
    for e in emplacements {
        match lister_un(e) {
            Ok(liste) => entrees.extend(liste),
            Err(raison) => {
                crate::diag!("[demarrage] lecture impossible ({}) : {raison}", e.id);
                erreurs.push(e.libelle.to_string());
            }
        }
    }
    entrees.sort_by(|a, b| (a.nom.to_lowercase(), a.emplacement).cmp(&(b.nom.to_lowercase(), b.emplacement)));
    (entrees, erreurs)
}

/// Ce qu'on dit quand Windows refuse l'écriture.
pub fn message_de_refus(code: u32) -> String {
    if code == ERROR_ACCESS_DENIED.0 {
        "Droits d'administrateur requis : cette entrée vaut pour tous les utilisateurs. Rien n'a été changé.".to_string()
    } else {
        format!("Windows a refusé l'écriture (erreur {code}). Rien n'a été changé.")
    }
}

/// Active ou désactive l'entrée `voulue`, telle qu'elle a été montrée : elle est REVÉRIFIÉE
/// (même emplacement, même nom, même commande), écrite, puis relue.
pub fn regler(emplacements: &[Emplacement], voulue: &Entree, activer: bool) -> Result<(), String> {
    const PERIMEE: &str = "Cette entrée a changé ou disparu. La liste a été actualisée.";
    let e = emplacements.iter().find(|e| e.id == voulue.emplacement).ok_or(PERIMEE)?;
    let actuelle = lister_un(e)?
        .into_iter()
        .find(|a| a.nom == voulue.nom && a.commande == voulue.commande)
        .ok_or(PERIMEE)?;
    if actuelle.etat == Etat::Illisible {
        return Err("La valeur que Windows garde pour cette entrée est illisible : rien n'a été changé.".to_string());
    }
    let anciens = lire_valeurs(e.racine_approbation, &e.cle_approbation)
        .map_err(message_de_refus)?
        .into_iter()
        .find(|(n, _, _)| n.to_lowercase() == actuelle.nom.to_lowercase());
    let octets = nouveaux_octets(anciens.as_ref().map(|(_, _, o)| o.as_slice()), activer, maintenant_filetime());
    ecrire_binaire(e.racine_approbation, &e.cle_approbation, &actuelle.nom, &octets).map_err(message_de_refus)?;
    // Après l'écriture, plus jamais « rien n'a été changé » : ce serait faux.
    let confirmee = lire_valeurs(e.racine_approbation, &e.cle_approbation).is_ok_and(|valeurs| {
        valeurs.iter().any(|(n, genre, lus)| {
            n.to_lowercase() == actuelle.nom.to_lowercase() && *genre == REG_BINARY.0 && lus[..] == octets
        })
    });
    if confirmee {
        Ok(())
    } else {
        Err("L'écriture a été faite, mais la relecture ne la confirme pas : vérifiez dans le Gestionnaire de tâches de Windows.".to_string())
    }
}

#[cfg(test)]
#[path = "demarrage_tests.rs"]
mod tests;
