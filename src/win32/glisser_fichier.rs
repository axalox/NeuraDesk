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
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, BHID_DataObject};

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

fn dossier_temporaire() -> PathBuf {
    std::env::temp_dir().join("NeuraDesk-captures")
}

/// Le fichier n'est pas supprimé après le dépôt : le programme qui l'a reçu peut
/// ne le lire que plus tard.
fn purger_vieux_fichiers(dossier: &Path) {
    let Ok(entrees) = std::fs::read_dir(dossier) else { return };
    for entree in entrees.flatten() {
        let vieux = entree
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age.as_secs() > DUREE_DE_VIE_S);
        if vieux {
            let _ = std::fs::remove_file(entree.path());
        }
    }
}

/// Glisse `png` sous le nom `nom`. À appeler sur le fil qui a reçu l'appui,
/// bouton encore enfoncé.
pub fn glisser(png: &[u8], nom: &str) -> Result<(), String> {
    let dossier = dossier_temporaire();
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    purger_vieux_fichiers(&dossier);
    let chemin = dossier.join(nom);
    std::fs::write(&chemin, png).map_err(|e| e.to_string())?;
    deposer(&chemin, DROPEFFECT_COPY)
}

/// Glisse un fichier ou un dossier EXISTANT : copie ou raccourci, **jamais de déplacement**,
/// un geste depuis une liste de résultats ne doit pas faire disparaître l'original.
pub fn glisser_chemin(chemin: &Path) -> Result<(), String> {
    deposer(chemin, DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0))
}

fn deposer(chemin: &Path, permis: DROPEFFECT) -> Result<(), String> {
    let resultat = unsafe {
        // Sans effet si OLE est déjà prêt sur ce fil.
        let _ = OleInitialize(None);
        let chemin = HSTRING::from(chemin.as_os_str());
        (|| {
            let element: IShellItem = SHCreateItemFromParsingName(PCWSTR(chemin.as_ptr()), None)?;
            let donnees: IDataObject = element.BindToHandler(None, &BHID_DataObject)?;
            let source: IDropSource = Source.into();
            let mut effet = DROPEFFECT::default();
            DoDragDrop(&donnees, &source, permis, &mut effet).ok()
        })()
    };
    resultat.map_err(|e: windows::core::Error| e.to_string())
}
