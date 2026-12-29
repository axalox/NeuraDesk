//! **RECEVOIR DES FICHIERS DÉPOSÉS** (`RegisterDragDrop` / `IDropTarget`) — la seule cible de dépôt de NeuraDesk, au
//! service de l'étagère (voir `win32::cef_etagere`).
//!
//! ⛔ **JAMAIS `DROPEFFECT_MOVE`.** L'étagère ne garde que des CHEMINS. Répondre « déplacé » autorise la source à
//! SUPPRIMER l'original : le fichier serait perdu. `effet_permis` est la seule fonction qui choisit une réponse.
//!
//! ⛔ **LES RAPPELS NE TOUCHENT PAS À L'APPLICATION.** Quand le glisser part de NeuraDesk (`glisser_fichier`), la boucle
//! de `DoDragDrop` les appelle AU MILIEU d'un geste de l'application. Ils lisent des cellules `Copy` et poussent dans une
//! file à eux ; la boucle principale la vide (`prendre`).
//!
//! Les pages CEF sont peintes hors écran : elles n'ont aucune fenêtre enfant, donc aucune cible concurrente —
//! `inscrire` le vérifie et le journalise.
//!
//! ⚠️ **EN ADMINISTRATEUR, RIEN N'ARRIVE** : Windows interdit à l'Explorateur (non élevé) de déposer dans une fenêtre
//! élevée, et aucun réglage de NeuraDesk ne le lève. La page le dit.

use std::cell::{Cell, RefCell};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::{implement, Ref, Result as ResultatWin};
use windows::Win32::Foundation::{HWND, LPARAM, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;

/// Où, dans la fenêtre inscrite, un dépôt est accepté.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Toute la fenêtre (celle de l'étagère).
    Fenetre,
    /// La seule case de l'icône, publiée par `publier_case` (la barre).
    Icone,
}

/// Un dépôt reçu, en attente de la boucle principale.
#[derive(Debug, PartialEq, Eq)]
pub struct Depot {
    pub chemins: Vec<PathBuf>,
    pub zone: Zone,
}

thread_local! {
    static INSCRITES: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    static FILE: RefCell<Vec<Depot>> = const { RefCell::new(Vec::new()) };
    /// La case de l'icône, en coordonnées ÉCRAN `[x, y, largeur, hauteur]`.
    static CASE: Cell<Option<[i32; 4]>> = const { Cell::new(None) };
    static SURVOL: Cell<Option<Zone>> = const { Cell::new(None) };
    /// L'étagère est elle-même la source : elle ne se dépose pas sur elle-même.
    static SORTIE: Cell<bool> = const { Cell::new(false) };
}

/// La réponse à une source : LIEN si elle le permet, sinon COPIE, sinon refus. Jamais DÉPLACER.
fn effet_permis(autorises: DROPEFFECT) -> DROPEFFECT {
    if autorises.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else if autorises.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

fn case_contient(case: Option<[i32; 4]>, (x, y): (i32, i32)) -> bool {
    case.is_some_and(|[cx, cy, l, h]| (cx..cx + l).contains(&x) && (cy..cy + h).contains(&y))
}

fn format_hdrop() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn porte_des_fichiers(donnees: &IDataObject) -> bool {
    // SAFETY : `format_hdrop` vit pendant l'appel ; l'objet appartient à l'appelant.
    unsafe { donnees.QueryGetData(&format_hdrop()) }.is_ok()
}

/// Les chemins d'un `CF_HDROP` — sans perte (`from_wide`), et sans ouvrir aucun fichier.
fn lire_les_chemins(donnees: &IDataObject) -> Vec<PathBuf> {
    // SAFETY : le support rendu nous appartient jusqu'à `ReleaseStgMedium` ; `TYMED_HGLOBAL` a été exigé.
    unsafe {
        let Ok(mut support) = donnees.GetData(&format_hdrop()) else { return Vec::new() };
        let hdrop = HDROP(support.u.hGlobal.0);
        let nombre = DragQueryFileW(hdrop, u32::MAX, None);
        let chemins = (0..nombre)
            .filter_map(|rang| {
                let mut tampon = vec![0u16; DragQueryFileW(hdrop, rang, None) as usize + 1];
                let lu = DragQueryFileW(hdrop, rang, Some(&mut tampon)) as usize;
                (lu > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&tampon[..lu])))
            })
            .collect();
        ReleaseStgMedium(&mut support);
        chemins
    }
}

#[implement(IDropTarget)]
struct Cible {
    zone: Zone,
    /// La source en cours porte-t-elle des fichiers ? Répondu une fois, à l'entrée.
    fichiers: AtomicBool,
}

impl Cible_Impl {
    /// Écrit la réponse et le drapeau de survol. Rend `true` si le dépôt est acceptable ici.
    fn repondre(&self, point: &POINTL, effet: *mut DROPEFFECT) -> bool {
        let ici = self.zone == Zone::Fenetre || case_contient(CASE.with(Cell::get), (point.x, point.y));
        let possible = self.fichiers.load(Ordering::Relaxed) && ici && !SORTIE.with(Cell::get);
        // SAFETY : OLE passe un pointeur valide en entrée ET en sortie ; il est tout de même vérifié.
        let Some(effet) = (unsafe { effet.as_mut() }) else { return false };
        *effet = if possible { effet_permis(*effet) } else { DROPEFFECT_NONE };
        let accepte = *effet != DROPEFFECT_NONE;
        SURVOL.with(|s| s.set(accepte.then_some(self.zone)));
        accepte
    }
}

impl IDropTarget_Impl for Cible_Impl {
    fn DragEnter(&self, donnees: Ref<IDataObject>, _touches: MODIFIERKEYS_FLAGS, point: &POINTL, effet: *mut DROPEFFECT) -> ResultatWin<()> {
        self.fichiers.store(donnees.as_ref().is_some_and(porte_des_fichiers), Ordering::Relaxed);
        self.repondre(point, effet);
        Ok(())
    }

    fn DragOver(&self, _touches: MODIFIERKEYS_FLAGS, point: &POINTL, effet: *mut DROPEFFECT) -> ResultatWin<()> {
        self.repondre(point, effet);
        Ok(())
    }

    fn DragLeave(&self) -> ResultatWin<()> {
        SURVOL.with(|s| s.set(None));
        Ok(())
    }

    fn Drop(&self, donnees: Ref<IDataObject>, _touches: MODIFIERKEYS_FLAGS, point: &POINTL, effet: *mut DROPEFFECT) -> ResultatWin<()> {
        let accepte = self.repondre(point, effet);
        SURVOL.with(|s| s.set(None));
        if !accepte {
            return Ok(());
        }
        // MAINTENANT : l'objet de données n'est plus garanti une fois ce rappel terminé.
        let chemins = donnees.as_ref().map(lire_les_chemins).unwrap_or_default();
        let depose = !chemins.is_empty()
            && FILE.with(|f| f.try_borrow_mut().map(|mut f| f.push(Depot { chemins, zone: self.zone })).is_ok());
        if !depose {
            // SAFETY : `repondre` vient d'écrire à travers ce pointeur.
            unsafe { *effet = DROPEFFECT_NONE };
        }
        Ok(())
    }
}

unsafe extern "system" fn compter_enfant(_: HWND, compte: LPARAM) -> windows::core::BOOL {
    // SAFETY : `compte` est l'adresse d'un `u32` vivant pendant `EnumChildWindows` (appel synchrone).
    unsafe { *(compte.0 as *mut u32) += 1 };
    true.into()
}

/// Le nombre de fenêtres enfants — une page CEF fenêtrée en aurait, et la plus profonde recevrait le dépôt.
fn fenetres_enfants(hwnd: HWND) -> u32 {
    let mut compte = 0u32;
    // SAFETY : `compter_enfant` ne garde pas l'adresse au-delà de l'appel.
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(compter_enfant), LPARAM(&mut compte as *mut u32 as isize));
    }
    compte
}

/// Fait de `hwnd` une cible de dépôt. Sans effet si elle l'est déjà ; un échec est journalisé et n'est pas réessayé.
pub fn inscrire(hwnd: HWND, zone: Zone) {
    let cle = hwnd.0 as isize;
    if INSCRITES.with(|i| i.borrow().contains(&cle)) {
        return;
    }
    INSCRITES.with(|i| i.borrow_mut().push(cle));
    let cible: IDropTarget = Cible { zone, fichiers: AtomicBool::new(false) }.into();
    // SAFETY : fil des fenêtres (STA) ; `RegisterDragDrop` exige OLE, pas seulement COM.
    let resultat = unsafe {
        let _ = OleInitialize(None);
        RegisterDragDrop(hwnd, &cible)
    };
    crate::diag!("[depot] {cle:#x} {zone:?} : {resultat:?}, {} fenêtre(s) enfant(s)", fenetres_enfants(hwnd));
}

/// Retire toutes les cibles — à appeler AVANT de détruire les fenêtres.
pub fn tout_retirer() {
    for cle in INSCRITES.with(|i| i.borrow_mut().drain(..).collect::<Vec<_>>()) {
        // SAFETY : un handle périmé rend une erreur, sans autre effet.
        unsafe {
            let _ = RevokeDragDrop(HWND(cle as *mut _));
        }
    }
}

/// La case de l'icône à l'écran, `None` si elle n'est pas affichée. À chaque image dessinée.
pub fn publier_case(case: Option<[i32; 4]>) {
    CASE.with(|c| c.set(case));
}

/// Ce qui est survolé en ce moment par un dépôt acceptable.
pub fn survol() -> Option<Zone> {
    SURVOL.with(Cell::get)
}

/// Les dépôts reçus depuis le dernier appel.
pub fn prendre() -> Vec<Depot> {
    FILE.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

/// Exécute un glisser SORTANT de l'étagère, pendant lequel elle se refuse comme cible.
pub fn pendant_une_sortie<R>(glisser: impl FnOnce() -> R) -> R {
    SORTIE.with(|s| s.set(true));
    let resultat = glisser();
    SORTIE.with(|s| s.set(false));
    resultat
}

#[cfg(test)]
#[path = "depot_fichiers_tests.rs"]
mod tests;
