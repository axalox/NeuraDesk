//! **LA CORBEILLE, ET JAMAIS L'EFFACEMENT DÉFINITIF** — pour le détecteur de doublons.
//!
//! `actions_fichiers::supprimer_vers_la_corbeille` laisse Windows PROPOSER une destruction définitive quand la corbeille
//! ne peut pas prendre le fichier ; ici on la refuse : `IFileOperation` annonce avant chaque suppression s'il recyclera
//! (`TSF_DELETE_RECYCLE_IF_POSSIBLE`), et sans cette annonce l'opération est interrompue.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::core::{implement, w, Ref, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, E_NOTIMPL, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    SHCreateItemFromParsingName, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_SILENT, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

#[implement(IFileOperationProgressSink)]
struct Garde {
    recycle: Arc<AtomicBool>,
}

impl IFileOperationProgressSink_Impl for Garde_Impl {
    fn PreDeleteItem(&self, drapeaux: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if drapeaux & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        resultat: HRESULT,
        dans_la_corbeille: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.recycle.store(resultat.is_ok() && dans_la_corbeille.is_some(), Ordering::SeqCst);
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Pourquoi un fichier n'est pas parti à la corbeille.
#[derive(Debug, PartialEq, Eq)]
pub enum Echec {
    /// Il est resté en place : on peut passer au suivant.
    Refuse(String),
    /// Il n'est plus là et la corbeille ne l'a pas confirmé : l'appelant s'ARRÊTE.
    Disparu,
}

/// Ce que la corbeille du volume fait d'un fichier de `taille` octets : `Some` = elle le détruirait.
/// Une valeur absente ne refuse rien (`PreDeleteItem` reste le garde-fou).
fn motif_de_refus(sans_corbeille: Option<u32>, capacite_mo: Option<u32>, taille: u64) -> Option<&'static str> {
    if sans_corbeille.is_some_and(|v| v != 0) {
        return Some("la corbeille de ce disque est désactivée");
    }
    capacite_mo
        .is_some_and(|mo| taille > u64::from(mo) * 1024 * 1024)
        .then_some("ce fichier dépasse la taille de la corbeille")
}

/// `{GUID}` du volume qui porte `chemin`.
fn guid_du_volume(chemin: &Path) -> Option<String> {
    let chemin = HSTRING::from(chemin.as_os_str());
    let mut montage = [0u16; 512];
    let mut volume = [0u16; 64];
    // SAFETY : les tampons vivent pendant les appels, et leur taille est transmise.
    unsafe {
        GetVolumePathNameW(&chemin, &mut montage).ok()?;
        GetVolumeNameForVolumeMountPointW(PCWSTR(montage.as_ptr()), &mut volume).ok()?;
    }
    let volume = String::from_utf16_lossy(&volume);
    let debut = volume.find('{')?;
    let fin = volume.find('}')?;
    volume.get(debut..=fin).map(str::to_string)
}

fn reglage_de_la_corbeille(guid: &str, nom: PCWSTR) -> Option<u32> {
    let cle = HSTRING::from(format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{guid}"
    ));
    let mut valeur = 0u32;
    let mut taille = std::mem::size_of::<u32>() as u32;
    // SAFETY : `valeur` a la taille annoncée.
    let code = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &cle, nom, RRF_RT_REG_DWORD, None, Some((&raw mut valeur).cast()), Some(&mut taille))
    };
    (code == ERROR_SUCCESS).then_some(valeur)
}

/// Refus annoncé AVANT l'envoi, d'après les réglages de la corbeille du volume.
fn refus_annonce(chemin: &Path) -> Option<&'static str> {
    let taille = std::fs::metadata(chemin).ok()?.len();
    let guid = guid_du_volume(chemin)?;
    motif_de_refus(
        reglage_de_la_corbeille(&guid, w!("NukeOnDelete")),
        reglage_de_la_corbeille(&guid, w!("MaxCapacity")),
        taille,
    )
}

/// Envoie un FICHIER à la corbeille. COM doit être initialisé (STA) sur le fil appelant.
///
/// `FOF_NO_CONNECTED_ELEMENTS` : sans lui, recycler `page.html` emporterait aussi le dossier `page_files`.
pub fn recycler(chemin: &Path) -> Result<(), Echec> {
    if let Some(motif) = refus_annonce(chemin) {
        return Err(Echec::Refuse(motif.to_string()));
    }
    let recycle = Arc::new(AtomicBool::new(false));
    let resultat: windows::core::Result<()> = (|| unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOF_ALLOWUNDO
                | FOF_NOCONFIRMATION
                | FOF_SILENT
                | FOF_NOERRORUI
                | FOF_NO_CONNECTED_ELEMENTS
                | FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE,
        )?;
        let element: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(chemin.as_os_str()), None)?;
        let garde: IFileOperationProgressSink = Garde { recycle: recycle.clone() }.into();
        operation.DeleteItem(&element, &garde)?;
        operation.PerformOperations()
    })();
    if recycle.load(Ordering::SeqCst) {
        return Ok(());
    }
    // Ni confirmation ni certitude qu'il est resté : on le tient pour disparu.
    if !matches!(chemin.try_exists(), Ok(true)) {
        return Err(Echec::Disparu);
    }
    Err(Echec::Refuse(match resultat {
        Err(e) => format!("Windows a refusé la mise à la corbeille : {e}"),
        Ok(()) => "la corbeille n'a pas pris ce fichier : il est resté en place".to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Manuel (`--ignored`) : envoie à la VRAIE corbeille un petit fichier que le test vient de créer.
    #[test]
    #[ignore]
    fn un_fichier_du_bac_part_a_la_corbeille() {
        // SAFETY : initialisation COM du fil de test.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED)
        };
        let dossier = std::env::temp_dir().join(format!("neuradesk-corbeille-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).expect("dossier de test");
        let fichier = dossier.join("essai-neuradesk.txt");
        std::fs::write(&fichier, b"essai").expect("fichier de test");
        assert_eq!(recycler(&fichier), Ok(()));
        assert!(!fichier.exists());
        let _ = std::fs::remove_dir(&dossier);
    }

    /// Manuel (`--ignored`), pour la même raison : il remplit la VRAIE corbeille. Recycler `page.html` ne doit
    /// PAS emporter son dossier compagnon `page_files` (`FOF_NO_CONNECTED_ELEMENTS`).
    #[test]
    #[ignore]
    fn recycler_une_page_laisse_son_dossier_compagnon() {
        // SAFETY : initialisation COM du fil de test.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED)
        };
        let dossier = std::env::temp_dir().join(format!("neuradesk-corbeille-lie-{}", std::process::id()));
        std::fs::create_dir_all(dossier.join("page_files")).expect("dossier de test");
        let page = dossier.join("page.html");
        let image = dossier.join("page_files").join("image.txt");
        std::fs::write(&page, b"<html></html>").expect("page de test");
        std::fs::write(&image, b"image").expect("fichier lié");
        assert_eq!(recycler(&page), Ok(()));
        assert!(image.exists());
        let _ = std::fs::remove_dir_all(&dossier);
    }

    /// En lecture seule : sans GUID, le contrôle d'avance ne ferait rien, en silence.
    #[test]
    fn le_volume_du_dossier_temporaire_a_un_guid() {
        let guid = guid_du_volume(&std::env::temp_dir()).expect("GUID du volume");
        assert!(guid.starts_with('{') && guid.ends_with('}') && guid.len() == 38, "{guid}");
    }

    #[test]
    fn une_corbeille_desactivee_ou_trop_petite_refuse_d_avance() {
        const MO: u64 = 1024 * 1024;
        assert!(motif_de_refus(Some(1), None, 1).is_some());
        assert!(motif_de_refus(Some(0), Some(10), 10 * MO).is_none());
        assert!(motif_de_refus(Some(0), Some(10), 10 * MO + 1).is_some());
        assert!(motif_de_refus(None, None, u64::MAX).is_none());
        // Plus de 4096 Mo : le calcul se fait sur 64 bits.
        assert!(motif_de_refus(None, Some(5000), 4999 * MO).is_none());
    }
}
