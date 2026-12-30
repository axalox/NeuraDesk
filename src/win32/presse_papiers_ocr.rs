//! **LE TEXTE DES IMAGES DU PRESSE-PAPIERS**, lu en arrière-plan par l'OCR de Windows pour que la recherche
//! de l'historique les trouve. Un seul fil, une image à la fois. Le texte est rangé dans l'index chiffré
//! (voir `presse_papiers_disque`) ; il n'est jamais écrit dans le journal.
//!
//! `ClipboardEntry::Image::texte` : `None` = pas encore lue, `Some("")` = lue, sans texte.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use crate::win32::clipboard::ClipboardEntry;

type Resultat = (PathBuf, Option<String>);

struct File {
    demandes: Sender<PathBuf>,
    resultats: Mutex<Receiver<Resultat>>,
    /// En cours de lecture, ou en échec : un échec n'est pas réessayé en boucle.
    deja: Mutex<HashSet<PathBuf>>,
}

fn file() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| {
        let (demandes, a_lire) = channel::<PathBuf>();
        let (rendre, resultats) = channel();
        std::thread::spawn(move || {
            // MTA : les `.join()` de WinRT y sont permis (voir `ocr::lancer_windows`).
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED)
            };
            for chemin in a_lire {
                let texte = lire(&chemin);
                if rendre.send((chemin, texte)).is_err() {
                    break;
                }
            }
        });
        File { demandes, resultats: Mutex::new(resultats), deja: Mutex::default() }
    })
}

/// Le texte d'une image chiffrée de l'historique. Rien n'est écrit en clair sur le disque.
fn lire(chemin: &Path) -> Option<String> {
    let octets = crate::win32::presse_papiers_disque::lire_protege(chemin).ok()?;
    match crate::win32::ocr::reconnaitre_octets(&octets) {
        Ok(texte) => Some(texte),
        Err(motif) => {
            crate::diag!("[presse-papiers] texte d'une image non lu : {motif}");
            None
        }
    }
}

/// Met en file les images pas encore lues. Sans effet pour celles en cours ou en échec.
pub fn demander(historique: &[ClipboardEntry]) {
    let chemins = a_demander(historique, &mut file().deja.lock().unwrap_or_else(|e| e.into_inner()));
    for chemin in chemins {
        let _ = file().demandes.send(chemin);
    }
}

fn a_demander(historique: &[ClipboardEntry], deja: &mut HashSet<PathBuf>) -> Vec<PathBuf> {
    historique
        .iter()
        .filter_map(|entree| match entree {
            ClipboardEntry::Image { texte: None, fichier: Some(chemin), .. } => Some(chemin),
            _ => None,
        })
        .filter(|chemin| deja.insert((*chemin).clone()))
        .cloned()
        .collect()
}

/// Une image lue peut revenir sans texte (tournée puis remise droite) : elle doit pouvoir être relue.
fn oublier_les_reussies(deja: &mut HashSet<PathBuf>, recus: &[Resultat]) {
    for (chemin, lu) in recus {
        if lu.is_some() {
            deja.remove(chemin);
        }
    }
}

/// Range les textes arrivés depuis le dernier appel et rend les index des entrées changées. Ne bloque pas.
pub fn relever(historique: &mut [ClipboardEntry]) -> Vec<usize> {
    let recus: Vec<Resultat> = file().resultats.lock().unwrap_or_else(|e| e.into_inner()).try_iter().collect();
    oublier_les_reussies(&mut file().deja.lock().unwrap_or_else(|e| e.into_inner()), &recus);
    ranger(historique, recus)
}

/// Une entrée disparue entre-temps est ignorée.
fn ranger(historique: &mut [ClipboardEntry], recus: Vec<Resultat>) -> Vec<usize> {
    let mut changes = Vec::new();
    for (chemin, lu) in recus {
        let Some(lu) = lu else { continue };
        for (index, entree) in historique.iter_mut().enumerate() {
            if entree.fichier() == Some(chemin.as_path()) {
                entree.poser_texte(Some(lu.clone()));
                changes.push(index);
            }
        }
    }
    changes
}

#[cfg(test)]
#[path = "presse_papiers_ocr_tests.rs"]
mod tests;
