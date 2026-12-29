//! **PARTAGE WINDOWS** — la feuille « Partager » du système (Courrier, appareils à proximité, applications) pour les
//! fichiers d'un panneau de dossier, une capture ou un scan.
//!
//! Deux temps, et ils ne sont pas sur le même fil :
//! 1. **Un fil à part (MTA)** transforme les chemins en `StorageFile` : un appel asynchrone qui peut traîner sur un
//!    disque lent, donc jamais sur le fil d'interface.
//! 2. **Le fil d'interface** (`releve`, chaque frame) ouvre la feuille : `ShowShareUIForWindow` exige une fenêtre de CE
//!    fil, **au premier plan et appartenant au processus**. Nos panneaux ne conviennent pas (ils se ferment à la perte
//!    du focus, ou passent devant la feuille) : une petite fenêtre dédiée sert de propriétaire.
//!
//! ⚠️ Un échec n'est jamais silencieux : il revient à l'origine de la demande (`Origine`), qui l'affiche.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use windows::core::{factory, implement, w, HSTRING};
use windows_collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::{E_BOUNDS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
    RegisterClassExW, SetWindowPos, ShowWindow, HWND_TOP, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::win32::sous_dock::Cote;

/// Au-delà, la feuille de partage devient inutilisable (et les cibles refusent).
const MAXIMUM_DE_FICHIERS: usize = 100;

/// D'où vient la demande — là où un échec doit être dit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origine {
    Dossier(Cote),
    Capture,
    Scanner,
}

/// Un objet WinRT « agile » (utilisable depuis n'importe quel appartement) que `windows` ne marque pas `Send`.
struct Agile<T>(Vec<T>);
// SAFETY : employé seulement avec `StorageFile` et `IStorageItem`, agiles par contrat de Windows Runtime.
unsafe impl<T> Send for Agile<T> {}
unsafe impl<T> Sync for Agile<T> {}

type Prepares = Result<Agile<StorageFile>, String>;

/// Les fichiers ouverts par le fil à part, en attente du fil d'interface.
static PRETS: Mutex<Vec<(Origine, Prepares)>> = Mutex::new(Vec::new());

thread_local! {
    /// La fenêtre propriétaire de la feuille, créée au premier partage.
    static FENETRE: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// La feuille a pris le focus à notre fenêtre : sa prochaine réactivation la cache.
    static A_PERDU_LE_FOCUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Le gestionnaire du partage précédent : retiré avant d'en poser un autre, sinon il enverrait les anciens fichiers.
    static ABONNEMENT: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

/// Ce qu'on refuse avant même de lancer le fil. `est_fichier` est injecté pour être testable sans disque.
pub fn verifier(chemins: &[PathBuf], est_fichier: impl Fn(&Path) -> bool) -> Result<(), String> {
    if chemins.is_empty() {
        return Err("Rien à partager".to_string());
    }
    if chemins.len() > MAXIMUM_DE_FICHIERS {
        return Err(format!("Trop de fichiers à partager ({} au maximum)", MAXIMUM_DE_FICHIERS));
    }
    if chemins.iter().any(|c| !est_fichier(c)) {
        return Err("Le partage Windows ne prend que des fichiers, pas des dossiers".to_string());
    }
    Ok(())
}

/// Lance le partage de `chemins`. Un refus immédiat revient tout de suite ; le reste arrive par `releve`.
pub fn demander(origine: Origine, chemins: Vec<PathBuf>) -> Result<(), String> {
    verifier(&chemins, |c| c.is_file())?;
    std::thread::Builder::new()
        .name("partage".into())
        .spawn(move || {
            // SAFETY : initialisation et libération appariées sur ce fil.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let prepares = ouvrir_les_fichiers(&chemins);
            if let Ok(mut prets) = PRETS.lock() {
                prets.push((origine, prepares));
            }
            if com.is_ok() {
                unsafe { CoUninitialize() };
            }
        })
        .map(|_| ())
        .map_err(|e| format!("Partage impossible : {e}"))
}

fn ouvrir_les_fichiers(chemins: &[PathBuf]) -> Prepares {
    chemins
        .iter()
        .map(|c| {
            StorageFile::GetFileFromPathAsync(&HSTRING::from(c.as_os_str()))
                .and_then(|operation| operation.join())
                .map_err(|e| {
                    let nom = c.file_name().unwrap_or(c.as_os_str()).to_string_lossy();
                    format!("Windows n'a pas pu ouvrir « {nom} » pour le partage : {e}")
                })
        })
        .collect::<Result<_, _>>()
        .map(Agile)
}

/// **FIL D'INTERFACE, À CHAQUE FRAME** — ouvre la feuille pour ce qui est prêt et rend le résultat de chaque demande.
pub fn releve() -> Vec<(Origine, Result<(), String>)> {
    let prets = PRETS.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    prets
        .into_iter()
        .map(|(origine, prepares)| (origine, prepares.and_then(montrer)))
        .collect()
}

/// Le titre de la feuille : sans lui, Windows refuse le partage.
pub fn titre(noms: &[String]) -> String {
    match noms {
        [seul] => seul.clone(),
        _ => format!("{} fichiers", noms.len()),
    }
}

fn montrer(fichiers: Agile<StorageFile>) -> Result<(), String> {
    let noms: Vec<String> = fichiers.0.iter().filter_map(|f| f.Name().ok()).map(|n| n.to_string_lossy()).collect();
    let titre = titre(&noms);
    let fenetre = fenetre_au_premier_plan()?;
    let ouvert = ouvrir_la_feuille(fenetre, titre, fichiers);
    if ouvert.is_err() {
        // La fenêtre propriétaire ne doit pas rester là, avec le clavier.
        let _ = unsafe { ShowWindow(fenetre, SW_HIDE) };
    }
    ouvert
}

fn ouvrir_la_feuille(fenetre: HWND, titre: String, fichiers: Agile<StorageFile>) -> Result<(), String> {
    let echec = |e: windows::core::Error| {
        format!("Windows n'a pas ouvert le partage (NeuraDesk lancé en administrateur ?) : {e}")
    };
    let interop: IDataTransferManagerInterop =
        factory::<DataTransferManager, IDataTransferManagerInterop>().map_err(echec)?;
    ABONNEMENT.with(|a| {
        if let Some((gestionnaire, jeton)) = a.borrow_mut().take() {
            let _ = gestionnaire.RemoveDataRequested(jeton);
        }
    });
    let gestionnaire: DataTransferManager = unsafe { interop.GetForWindow(fenetre) }.map_err(echec)?;
    let jeton = gestionnaire
        .DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let Some(args) = args.as_ref() else { return Ok(()) };
            let demande = args.Request()?;
            let donnees = demande.Data()?;
            donnees.Properties()?.SetTitle(&HSTRING::from(titre.as_str()))?;
            // La fermeture doit prendre `Agile` entier (`Send`), pas son champ.
            let fichiers: &Agile<StorageFile> = &fichiers;
            let elements: Vec<Option<IStorageItem>> = fichiers
                .0
                .iter()
                .map(|f| windows::core::Interface::cast::<IStorageItem>(f).map(Some))
                .collect::<windows::core::Result<_>>()?;
            let elements: IIterable<IStorageItem> = Liste(Agile(elements.into_iter().flatten().collect())).into();
            if let Err(erreur) = donnees.SetStorageItemsReadOnly(&elements) {
                demande.FailWithDisplayText(&HSTRING::from("NeuraDesk n'a pas pu joindre les fichiers"))?;
                return Err(erreur);
            }
            Ok(())
        }))
        .map_err(echec)?;
    ABONNEMENT.with(|a| *a.borrow_mut() = Some((gestionnaire, jeton)));
    unsafe { interop.ShowShareUIForWindow(fenetre) }.map_err(echec)
}

// La collection que `DataPackage` réclame : `windows_collections` n'en construit une que depuis des éléments `Send`,
// ce que `windows` ne déclare pas pour les fichiers.
#[implement(IIterable<IStorageItem>)]
struct Liste(Agile<IStorageItem>);

impl IIterable_Impl<IStorageItem> for Liste_Impl {
    fn First(&self) -> windows::core::Result<IIterator<IStorageItem>> {
        Ok(Curseur { elements: Agile(self.0 .0.clone()), rang: AtomicUsize::new(0) }.into())
    }
}

#[implement(IIterator<IStorageItem>)]
struct Curseur {
    elements: Agile<IStorageItem>,
    rang: AtomicUsize,
}

impl IIterator_Impl<IStorageItem> for Curseur_Impl {
    fn Current(&self) -> windows::core::Result<IStorageItem> {
        self.elements.0.get(self.rang.load(Ordering::SeqCst)).cloned().ok_or_else(|| E_BOUNDS.into())
    }

    fn HasCurrent(&self) -> windows::core::Result<bool> {
        Ok(self.rang.load(Ordering::SeqCst) < self.elements.0.len())
    }

    fn MoveNext(&self) -> windows::core::Result<bool> {
        let suivant = (self.rang.load(Ordering::SeqCst) + 1).min(self.elements.0.len());
        self.rang.store(suivant, Ordering::SeqCst);
        self.HasCurrent()
    }

    fn GetMany(&self, sortie: &mut [Option<IStorageItem>]) -> windows::core::Result<u32> {
        let rang = self.rang.load(Ordering::SeqCst);
        let restants = &self.elements.0[rang..];
        let n = restants.len().min(sortie.len());
        for (place, element) in sortie.iter_mut().zip(restants) {
            *place = Some(element.clone());
        }
        self.rang.store(rang + n, Ordering::SeqCst);
        Ok(n as u32)
    }
}

/// Notre fenêtre propriétaire, placée au centre de l'écran du curseur et amenée au premier plan — vérifié, car Windows
/// peut le refuser en silence.
fn fenetre_au_premier_plan() -> Result<HWND, String> {
    let fenetre = fenetre_proprietaire()?;
    let mut curseur = POINT::default();
    let mut ecran = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    A_PERDU_LE_FOCUS.with(|p| p.set(false));
    unsafe {
        let _ = GetCursorPos(&mut curseur);
        let _ = GetMonitorInfoW(MonitorFromPoint(curseur, MONITOR_DEFAULTTONEAREST), &mut ecran);
        let r = ecran.rcWork;
        let _ = SetWindowPos(fenetre, Some(HWND_TOP), (r.left + r.right) / 2, (r.top + r.bottom) / 2, 1, 1, SWP_SHOWWINDOW);
        let _ = ShowWindow(fenetre, SW_SHOW);
    }
    crate::win32::cef_popup::force_foreground(fenetre);
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    if pid != unsafe { GetCurrentProcessId() } {
        unsafe {
            let _ = ShowWindow(fenetre, SW_HIDE);
        }
        return Err("Windows n'a pas laissé NeuraDesk passer au premier plan : recliquez sur « Partager »".to_string());
    }
    Ok(fenetre)
}

fn fenetre_proprietaire() -> Result<HWND, String> {
    let existante = HWND(FENETRE.with(std::cell::Cell::get) as *mut _);
    if !existante.is_invalid() && unsafe { IsWindow(Some(existante)) }.as_bool() {
        return Ok(existante);
    }
    let echec = |e: windows::core::Error| format!("Partage impossible : {e}");
    let instance = unsafe { GetModuleHandleW(None) }.map_err(echec)?;
    let classe = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: w!("NeuraDeskPartage"),
        ..Default::default()
    };
    // Une seconde inscription échoue sans conséquence : la classe existe déjà.
    unsafe { RegisterClassExW(&classe) };
    let fenetre = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            classe.lpszClassName,
            w!("NeuraDesk — Partager"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map_err(echec)?;
    FENETRE.with(|f| f.set(fenetre.0 as isize));
    Ok(fenetre)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ACTIVATE {
        if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
            A_PERDU_LE_FOCUS.with(|p| p.set(true));
        } else if A_PERDU_LE_FOCUS.with(|p| p.replace(false)) {
            // La feuille est fermée : on rend le clavier à la fenêtre suivante.
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuse_une_liste_vide_un_dossier_ou_trop_de_fichiers() {
        let fichier = PathBuf::from("a.txt");
        assert!(verifier(&[], |_| true).is_err());
        assert!(verifier(&[fichier.clone()], |_| false).is_err());
        assert!(verifier(&vec![fichier.clone(); MAXIMUM_DE_FICHIERS + 1], |_| true).is_err());
        assert!(verifier(&[fichier.clone(), fichier.clone()], |c| c == Path::new("a.txt")).is_ok());
    }

    #[test]
    fn le_titre_nomme_le_fichier_seul_et_compte_les_autres() {
        assert_eq!(titre(&["photo.png".to_string()]), "photo.png");
        assert_eq!(titre(&["a".to_string(), "b".to_string()]), "2 fichiers");
    }
}
