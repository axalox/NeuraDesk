//! **GLISSER UNE CAPTURE HORS DE SA FENÊTRE**, comme un fichier, dans un courriel
//! ou une conversation. Repris de l'ancienne carte de capture (`38e87bd`).
//!
//! ⚠️ **GLISSER EST UNE BOUCLE MODALE** (`DoDragDrop`) : la barre ne se redessine
//! pas tant que le bouton est tenu.

use std::path::{Path, PathBuf};

use windows::core::{implement, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFree, IShellItem, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, BHID_DataObject};

/// Au-delà, un fichier glissé la veille a eu le temps d'être lu.
const DUREE_DE_VIE_S: u64 = 24 * 3600;

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, echap: windows::core::BOOL, touches: MODIFIERKEYS_FLAGS) -> HRESULT {
        if echap.as_bool() {
            DRAGDROP_S_CANCEL
        } else if touches.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effet: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

const DOSSIER_CAPTURES: &str = "NeuraDesk-captures";

fn dossier_temporaire() -> PathBuf {
    std::env::temp_dir().join(DOSSIER_CAPTURES)
}

/// Le fichier n'est pas supprimé après le dépôt : le programme qui l'a reçu peut
/// ne le lire que plus tard. ⛔ Un fichier posé sur l'étagère (`gardes`) reste.
fn purger_vieux_fichiers(dossier: &Path, gardes: &[PathBuf]) {
    // Par le NOM : le dossier temporaire s'écrit aussi en forme courte (`NOM~1`).
    let gardes: std::collections::HashSet<String> = gardes
        .iter()
        .filter(|c| c.parent().and_then(Path::file_name).is_some_and(|d| d.eq_ignore_ascii_case(DOSSIER_CAPTURES)))
        .filter_map(|c| c.file_name())
        .map(|n| n.to_string_lossy().to_lowercase())
        .collect();
    let Ok(entrees) = std::fs::read_dir(dossier) else { return };
    for entree in entrees.flatten() {
        let vieux = entree
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age.as_secs() > DUREE_DE_VIE_S);
        if vieux && !gardes.contains(&entree.file_name().to_string_lossy().to_lowercase()) {
            let _ = std::fs::remove_file(entree.path());
        }
    }
}

/// Glisse `png` sous le nom `nom`. À appeler sur le fil qui a reçu l'appui,
/// bouton encore enfoncé.
pub fn glisser(png: &[u8], nom: &str) -> Result<(), String> {
    let chemin = poser_un_fichier_temporaire(png, nom)?;
    deposer(&chemin, DROPEFFECT_COPY)
}

/// Écrit `png` dans le dossier temporaire des captures (les vieux fichiers sont purgés au passage) — pour le glisser
/// et pour le partage, dont la cible lit le fichier après coup.
pub fn poser_un_fichier_temporaire(png: &[u8], nom: &str) -> Result<PathBuf, String> {
    let dossier = dossier_temporaire();
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    // Étagère illisible : on ne sait pas quoi épargner, rien n'est purgé.
    if let Some(gardes) = crate::win32::etagere::chemins_enregistres() {
        purger_vieux_fichiers(&dossier, &gardes);
    }
    let chemin = dossier.join(nom);
    std::fs::write(&chemin, png).map_err(|e| e.to_string())?;
    Ok(chemin)
}

/// Glisse un fichier ou un dossier EXISTANT : copie ou raccourci, **jamais de déplacement**,
/// un geste depuis une liste de résultats ne doit pas faire disparaître l'original.
pub fn glisser_chemin(chemin: &Path) -> Result<(), String> {
    deposer(chemin, SANS_DEPLACEMENT)
}

/// Copie ou raccourci. ⛔ `DROPEFFECT_MOVE` n'est jamais PROPOSÉ : la cible ne peut donc pas déplacer, même quand elle le
/// ferait d'elle-même (l'Explorateur, vers un dossier du MÊME disque, copie alors). Maj ne force pas le déplacement :
/// déplacer reste un geste à faire dans l'Explorateur.
const SANS_DEPLACEMENT: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0);

/// Comme `glisser_chemin`, pour plusieurs éléments à la fois, de dossiers différents au besoin.
pub fn glisser_chemins(chemins: &[PathBuf]) -> Result<(), String> {
    // SAFETY : sans effet si OLE est déjà prêt sur ce fil.
    let _ = unsafe { OleInitialize(None) };
    objet_du_shell(chemins).and_then(|donnees| lancer(&donnees, SANS_DEPLACEMENT)).map_err(|e| e.to_string())
}

/// L'objet de données du shell pour ces chemins (`CF_HDROP` compris). Tous doivent exister ; aucun fichier n'est ouvert.
pub(crate) fn objet_du_shell(chemins: &[PathBuf]) -> windows::core::Result<IDataObject> {
    let mut absolus: Vec<*const ITEMIDLIST> = Vec::with_capacity(chemins.len());
    // SAFETY : chaque liste rendue par `SHParseDisplayName` est libérée une fois, après son dernier usage.
    unsafe {
        let analyse = chemins.iter().try_for_each(|chemin| {
            let chemin = HSTRING::from(chemin.as_os_str());
            let mut liste: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(chemin.as_ptr()), None, &mut liste, 0, None)?;
            absolus.push(liste);
            Ok(())
        });
        // ⛔ Pas `SHCreateDataObject` sans dossier parent : des éléments de dossiers différents y donnent un `CF_HDROP` VIDE.
        let objet = analyse
            .and_then(|()| SHCreateShellItemArrayFromIDLists(&absolus))
            .and_then(|elements| elements.BindToHandler(None, &BHID_DataObject));
        for liste in absolus {
            ILFree(Some(liste));
        }
        objet
    }
}

/// La boucle modale du glisser.
fn lancer(donnees: &IDataObject, permis: DROPEFFECT) -> windows::core::Result<()> {
    let source: IDropSource = Source.into();
    let mut effet = DROPEFFECT::default();
    // SAFETY : fil des fenêtres, `effet` vit pendant l'appel.
    unsafe { DoDragDrop(donnees, &source, permis, &mut effet) }.ok()
}

fn deposer(chemin: &Path, permis: DROPEFFECT) -> Result<(), String> {
    let resultat = unsafe {
        // Sans effet si OLE est déjà prêt sur ce fil.
        let _ = OleInitialize(None);
        let chemin = HSTRING::from(chemin.as_os_str());
        (|| {
            let element: IShellItem = SHCreateItemFromParsingName(PCWSTR(chemin.as_ptr()), None)?;
            let donnees: IDataObject = element.BindToHandler(None, &BHID_DataObject)?;
            lancer(&donnees, permis)
        })()
    };
    resultat.map_err(|e: windows::core::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_purge_epargne_les_fichiers_de_l_etagere() {
        let racine = std::env::temp_dir().join(format!("neuradesk-purge-{}", std::process::id()));
        let d = racine.join(DOSSIER_CAPTURES);
        std::fs::create_dir_all(&d).unwrap();
        let avant_hier = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * DUREE_DE_VIE_S);
        for nom in ["gardee.png", "oubliee.png"] {
            let fichier = std::fs::File::create(d.join(nom)).unwrap();
            fichier.set_modified(avant_hier).unwrap();
        }
        purger_vieux_fichiers(&d, &[d.join("GARDEE.png"), racine.join("ailleurs").join("oubliee.png")]);
        assert!(d.join("gardee.png").exists());
        assert!(!d.join("oubliee.png").exists());
        let _ = std::fs::remove_dir_all(&racine);
    }

    #[test]
    fn un_glisser_ne_propose_jamais_de_deplacer() {
        assert_eq!(SANS_DEPLACEMENT.0 & windows::Win32::System::Ole::DROPEFFECT_MOVE.0, 0);
    }
}
