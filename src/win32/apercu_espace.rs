//! **L'APERÇU AVEC ESPACE** dans l'Explorateur et sur le bureau : Espace sur un fichier l'affiche dans la
//! visionneuse, les flèches suivent la sélection, Espace ou Échap referme.
//!
//! Trois acteurs, et l'ordre compte :
//! * un **crochet clavier** sur son fil, qui ne fait que reconnaître Espace, Échap et les flèches dans une
//!   liste de fichiers. ⛔ Aucun appel COM dans le rappel (Windows retirerait un crochet lent), aucune touche
//!   injectée, et une panique laisse passer la touche ;
//! * un **fil de lecture**, qui demande à l'Explorateur le fichier sélectionné (COM, peut prendre du temps) ;
//! * la **boucle principale**, qui prend l'ordre (`prendre`) et ouvre ou ferme la fenêtre
//!   (`cef_visionneuse::suivre_l_apercu`).
//!
//! ⛔ **ESPACE N'EST PRIS QUE DANS UNE LISTE DE FICHIERS** : un nom en cours de modification, la recherche, la
//! barre d'adresse et l'arborescence le gardent, comme un nom qu'on est en train de taper pour le chercher.
//!
//! Porté de `src/preview/{keys,selection}.rs` de `Rover1218/PixelPerch` (MIT), voir `THIRD-PARTY-NOTICES.md`.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RIGHT,
    VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItemArray, IShellWindows, IWebBrowserApp, SID_STopLevelBrowser, ShellWindows, CSIDL_DESKTOP,
    SIGDN_FILESYSPATH, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, FindWindowExW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, GUITHREADINFO, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG,
    WH_KEYBOARD_LL, WM_NULL, WM_QUIT,
};

pub const REGLAGE: &str = "apercu_espace";
/// Un espace si peu après une lettre fait partie du nom qu'on tape pour chercher un fichier.
const DELAI_DE_FRAPPE_MS: u64 = 1200;
/// Le temps que l'Explorateur change sa sélection après une flèche.
const DELAI_DE_SELECTION: Duration = Duration::from_millis(60);

/// Ce que la boucle principale doit faire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ordre {
    Montrer(PathBuf),
    /// Après une flèche : ignoré si l'aperçu n'est plus à l'écran.
    Suivre(PathBuf),
    Fermer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Geste {
    Ouvrir,
    Suivre,
    Fermer,
}

static OUVERT: AtomicBool = AtomicBool::new(false);
static FIL: AtomicU32 = AtomicU32::new(0);
static LETTRE_A: AtomicU64 = AtomicU64::new(0);
static ENFONCEE: AtomicU32 = AtomicU32::new(0);
/// La fenêtre d'aperçu : si on clique dedans, Espace et Échap la referment aussi.
static FENETRE: AtomicIsize = AtomicIsize::new(0);
static ORDRE: Mutex<Option<Ordre>> = Mutex::new(None);
static LECTEUR: OnceLock<Sender<(Geste, isize)>> = OnceLock::new();
/// Le fil de la boucle principale, à réveiller quand un ordre arrive.
static PRINCIPAL: AtomicU32 = AtomicU32::new(0);

/// La boucle principale dit quelle fenêtre d'aperçu est à l'écran, s'il y en a une : Échap n'est pris qu'alors.
pub fn dire_ouvert(fenetre: Option<HWND>) {
    OUVERT.store(fenetre.is_some(), Ordering::Relaxed);
    FENETRE.store(fenetre.map_or(0, |f| f.0 as isize), Ordering::Relaxed);
}

pub fn prendre() -> Option<Ordre> {
    ORDRE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn donner(ordre: Ordre) {
    *ORDRE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ordre);
    let principal = PRINCIPAL.load(Ordering::Relaxed);
    if principal != 0 {
        // SAFETY : message vide ; il ne sert qu'à sortir la boucle de son attente.
        let _ = unsafe { PostThreadMessageW(principal, WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

/// Plusieurs gestes en attente (flèche tenue) n'en font qu'un : le dernier, sauf qu'une flèche
/// n'efface pas l'ouverture qu'elle suit.
fn fondre(ancien: (Geste, isize), nouveau: (Geste, isize)) -> (Geste, isize) {
    match (ancien.0, nouveau.0) {
        (Geste::Ouvrir, Geste::Suivre) => ancien,
        _ => nouveau,
    }
}

/// Installe ou retire le crochet selon le réglage. Idempotent. À appeler depuis la boucle principale.
pub fn regler(actif: bool) {
    // SAFETY : simple lecture.
    PRINCIPAL.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    if !actif {
        let fil = FIL.swap(0, Ordering::SeqCst);
        if fil != 0 {
            // SAFETY : message sans pointeur vers notre fil.
            let _ = unsafe { PostThreadMessageW(fil, WM_QUIT, WPARAM(0), LPARAM(0)) };
            donner(Ordre::Fermer);
        }
        return;
    }
    if FIL.load(Ordering::SeqCst) != 0 {
        return;
    }
    demarrer_le_lecteur();
    let (pret, attendre) = sync_channel(1);
    let fil = std::thread::Builder::new().name("apercu-touches".into()).spawn(move || {
        // SAFETY : crochet posé et retiré sur ce fil, qui pompe ses messages entre les deux.
        unsafe {
            let identifiant = GetCurrentThreadId();
            let crochet = SetWindowsHookExW(WH_KEYBOARD_LL, Some(rappel), None, 0);
            let mut msg = MSG::default();
            // La file de messages existe avant qu'on publie le fil, sinon `WM_QUIT` se perdrait.
            let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut msg, None, 0, 0, Default::default());
            let _ = pret.send(crochet.is_ok().then_some(identifiant));
            let Ok(crochet) = crochet else { return };
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(crochet);
        }
    });
    match fil.ok().and_then(|_| attendre.recv().ok().flatten()) {
        Some(identifiant) => FIL.store(identifiant, Ordering::SeqCst),
        None => crate::diag!("[apercu] crochet clavier impossible"),
    }
}

fn demarrer_le_lecteur() {
    LECTEUR.get_or_init(|| {
        let (envoyer, recevoir) = channel::<(Geste, isize)>();
        let fil = std::thread::Builder::new().name("apercu-selection".into()).spawn(move || {
            // SAFETY : initialisation COM de ce fil, gardée tant qu'il vit.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            while let Ok(mut recu) = recevoir.recv() {
                if recu.0 != Geste::Fermer {
                    // L'Explorateur reçoit la touche après nous : le temps que sa sélection change.
                    std::thread::sleep(DELAI_DE_SELECTION);
                }
                recu = recevoir.try_iter().fold(recu, fondre);
                let (geste, fenetre) = recu;
                if geste == Geste::Fermer {
                    donner(Ordre::Fermer);
                    continue;
                }
                let choisi = selection(HWND(fenetre as *mut _));
                match choisi {
                    Ok(Some(chemin)) if lisible_ici(&chemin) => donner(match geste {
                        Geste::Suivre => Ordre::Suivre(chemin),
                        _ => Ordre::Montrer(chemin),
                    }),
                    Ok(_) => {}
                    Err(e) => crate::diag!("[apercu] sélection illisible : {e}"),
                }
            }
        });
        if let Err(e) = fil {
            crate::diag!("[apercu] fil de lecture impossible : {e}");
        }
        envoyer
    });
}

/// Un fichier, et présent sur ce PC : lire un fichier « en ligne seulement » le téléchargerait.
fn lisible_ici(chemin: &std::path::Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const EN_LIGNE: u32 = 0x0000_1000 | 0x0040_0000;
    std::fs::metadata(chemin).is_ok_and(|m| m.is_file() && m.file_attributes() & EN_LIGNE == 0)
}

/// Ce que demande une touche enfoncée dans une liste de fichiers, et faut-il la garder pour nous ?
fn sens(touche: u16, modifie: bool, ouvert: bool, depuis_la_frappe_ms: u64) -> Option<(Geste, bool)> {
    if modifie {
        return None;
    }
    if touche == VK_SPACE.0 {
        return match (ouvert, depuis_la_frappe_ms < DELAI_DE_FRAPPE_MS) {
            (true, _) => Some((Geste::Fermer, true)),
            // L'Explorateur la reçoit aussi : elle sélectionne le fichier qui n'avait que le focus.
            (false, false) => Some((Geste::Ouvrir, false)),
            (false, true) => None,
        };
    }
    if touche == VK_ESCAPE.0 {
        return ouvert.then_some((Geste::Fermer, true));
    }
    let deplace = [VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT].iter().any(|k| k.0 == touche);
    // La flèche reste à l'Explorateur : c'est lui qui change la sélection.
    (ouvert && deplace).then_some((Geste::Suivre, false))
}

fn classe(fenetre: HWND) -> String {
    let mut tampon = [0u16; 64];
    // SAFETY : tampon local ; une fenêtre disparue rend 0.
    let n = unsafe { GetClassNameW(fenetre, &mut tampon) }.max(0) as usize;
    String::from_utf16_lossy(&tampon[..n])
}

fn est_fenetre_de_fichiers(classe: &str) -> bool {
    matches!(classe, "CabinetWClass" | "Progman" | "WorkerW")
}

/// La LISTE de fichiers elle-même ; ni l'adresse, ni la recherche, ni un nom qu'on modifie (« Edit »).
fn est_liste_de_fichiers(classe: &str) -> bool {
    matches!(classe, "DirectUIHWND" | "SysListView32" | "SHELLDLL_DefView")
}

/// La fenêtre au premier plan, si le clavier y est dans une liste de fichiers.
fn liste_au_premier_plan() -> Option<HWND> {
    // SAFETY : la structure vit pendant l'appel et porte sa taille.
    unsafe {
        let devant = GetForegroundWindow();
        if !est_fenetre_de_fichiers(&classe(devant)) {
            return None;
        }
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(GetWindowThreadProcessId(devant, None), &mut info).ok()?;
        (info.hwndCaret.is_invalid() && est_liste_de_fichiers(&classe(info.hwndFocus))).then_some(devant)
    }
}

fn modificateur_tenu() -> bool {
    // SAFETY : lecture de l'état du clavier.
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0)
}

/// Une touche s'enfonce. `true` : elle est pour nous, l'Explorateur ne doit pas la voir.
fn appui(touche: u16) -> bool {
    let lettre = (0x30..=0x5A).contains(&touche);
    let ouvert = OUVERT.load(Ordering::Relaxed);
    let la_notre = touche == VK_SPACE.0 || (ouvert && sens(touche, false, true, u64::MAX).is_some());
    if !lettre && !la_notre {
        return false;
    }
    // SAFETY : simple lecture.
    let devant = unsafe { GetForegroundWindow() };
    let dans_l_apercu = ouvert && devant.0 as isize == FENETRE.load(Ordering::Relaxed);
    if dans_l_apercu && (touche == VK_SPACE.0 || touche == VK_ESCAPE.0) && !modificateur_tenu() {
        return LECTEUR.get().is_some_and(|l| l.send((Geste::Fermer, 0)).is_ok());
    }
    let Some(fenetre) = liste_au_premier_plan() else { return false };
    // SAFETY : lecture d'un compteur.
    let maintenant = unsafe { GetTickCount64() };
    if lettre {
        LETTRE_A.store(maintenant, Ordering::Relaxed);
        return false;
    }
    let depuis = maintenant.saturating_sub(LETTRE_A.load(Ordering::Relaxed));
    let Some((geste, garder)) = sens(touche, modificateur_tenu(), ouvert, depuis) else { return false };
    let envoye = LECTEUR.get().is_some_and(|l| l.send((geste, fenetre.0 as isize)).is_ok());
    envoye && garder
}

unsafe extern "system" fn rappel(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY : pour `code >= 0`, `lparam` pointe la structure de la touche.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if k.flags.0 & LLKHF_INJECTED.0 == 0 {
            if k.flags.0 & LLKHF_UP.0 != 0 {
                ENFONCEE.store(0, Ordering::Relaxed);
            } else {
                let repetee = ENFONCEE.swap(k.vkCode, Ordering::Relaxed) == k.vkCode;
                // Une touche tenue ne rouvre pas en boucle ; les flèches tenues, elles, suivent.
                if !(repetee && k.vkCode == u32::from(VK_SPACE.0))
                    && catch_unwind(AssertUnwindSafe(|| appui(k.vkCode as u16))).unwrap_or(false)
                {
                    return LRESULT(1);
                }
            }
        }
    }
    // SAFETY : on passe l'événement au suivant tel quel.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn navigateur_principal(fenetre: &IDispatch) -> windows::core::Result<IShellBrowser> {
    // SAFETY : objet COM vivant.
    unsafe { fenetre.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser) }
}

/// L'onglet devant d'une fenêtre de l'Explorateur, ou le bureau. ⛔ Jamais le bureau à la place d'une
/// fenêtre introuvable : on montrerait un fichier sans rapport.
fn navigateur_de(explorateur: HWND) -> windows::core::Result<IShellBrowser> {
    // SAFETY : objets COM locaux, appelés sur le fil qui les a créés.
    unsafe {
        let toutes: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        // Une entrée par onglet ; l'onglet devant est le premier de ses enfants.
        let onglet = FindWindowExW(Some(explorateur), None, w!("ShellTabWindowClass"), None).ok();
        for i in 0..toutes.Count()? {
            let Ok(fenetre) = toutes.Item(&VARIANT::from(i)) else { continue };
            let la_meme = fenetre.cast::<IWebBrowserApp>().and_then(|b| b.HWND()).is_ok_and(|h| h.0 == explorateur.0 as isize);
            if !la_meme {
                continue;
            }
            let navigateur = navigateur_principal(&fenetre)?;
            if onglet.is_none() || navigateur.GetWindow().ok() == onglet {
                return Ok(navigateur);
            }
        }
        if !matches!(classe(explorateur).as_str(), "Progman" | "WorkerW") {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let mut hwnd = 0;
        let bureau = toutes.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut hwnd,
            SWFO_NEEDDISPATCH,
        )?;
        navigateur_principal(&bureau)
    }
}

/// Le premier élément sélectionné dans `explorateur`, s'il a un chemin.
fn selection(explorateur: HWND) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY : objets COM locaux ; la chaîne rendue par `GetDisplayName` est libérée ici.
    unsafe {
        let vue: IFolderView = navigateur_de(explorateur)?.QueryActiveShellView()?.cast()?;
        // Échoue quand rien n'est sélectionné.
        let Ok(elements) = vue.Items::<IShellItemArray>(SVGIO_SELECTION) else { return Ok(None) };
        let nom = elements.GetItemAt(0)?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chemin = nom.to_string().ok();
        CoTaskMemFree(Some(nom.0 as *const _));
        Ok(chemin.filter(|c| !c.is_empty()).map(PathBuf::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOIN: u64 = DELAI_DE_FRAPPE_MS;

    #[test]
    fn espace_ouvre_puis_referme() {
        // La première reste aussi à l'Explorateur.
        assert_eq!(sens(VK_SPACE.0, false, false, LOIN), Some((Geste::Ouvrir, false)));
        assert_eq!(sens(VK_SPACE.0, false, true, LOIN), Some((Geste::Fermer, true)));
    }

    #[test]
    fn un_espace_dans_un_nom_qu_on_tape_passe() {
        assert_eq!(sens(VK_SPACE.0, false, false, 300), None);
    }

    #[test]
    fn avec_un_modificateur_rien_n_est_pris() {
        for touche in [VK_SPACE.0, VK_ESCAPE.0, VK_DOWN.0] {
            assert_eq!(sens(touche, true, true, LOIN), None);
        }
    }

    #[test]
    fn echap_et_les_fleches_ne_comptent_que_fenetre_ouverte() {
        assert_eq!(sens(VK_ESCAPE.0, false, false, LOIN), None);
        assert_eq!(sens(VK_DOWN.0, false, false, LOIN), None);
        assert_eq!(sens(VK_ESCAPE.0, false, true, LOIN), Some((Geste::Fermer, true)));
        assert_eq!(sens(VK_DOWN.0, false, true, LOIN), Some((Geste::Suivre, false)));
    }

    #[test]
    fn des_gestes_en_attente_se_fondent() {
        assert_eq!(fondre((Geste::Ouvrir, 1), (Geste::Suivre, 1)).0, Geste::Ouvrir);
        assert_eq!(fondre((Geste::Suivre, 1), (Geste::Fermer, 0)).0, Geste::Fermer);
        assert_eq!(fondre((Geste::Fermer, 0), (Geste::Ouvrir, 1)).0, Geste::Ouvrir);
    }

    /// Lecture seule, aucune saisie : interroge le bureau et, s'il y en a une, la fenêtre de
    /// l'Explorateur ouverte.
    #[test]
    #[ignore]
    fn essai_reel_lire_la_selection() {
        // SAFETY : initialisation COM du fil d'essai et recherche de fenêtres.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let bureau = windows::Win32::UI::WindowsAndMessaging::FindWindowW(w!("Progman"), None).expect("bureau");
            println!("bureau : {:?}", selection(bureau).expect("lecture du bureau").is_some());
            match windows::Win32::UI::WindowsAndMessaging::FindWindowW(w!("CabinetWClass"), None) {
                Ok(f) => println!("explorateur : {:?}", selection(f).expect("lecture de la fenêtre")),
                Err(_) => println!("explorateur : aucune fenêtre ouverte"),
            }
        }
    }

    #[test]
    fn seule_la_liste_de_fichiers_est_concernee() {
        assert!(est_fenetre_de_fichiers("CabinetWClass") && est_fenetre_de_fichiers("Progman"));
        assert!(!est_fenetre_de_fichiers("#32770") && !est_fenetre_de_fichiers("Chrome_WidgetWin_1"));
        assert!(est_liste_de_fichiers("DirectUIHWND") && est_liste_de_fichiers("SysListView32"));
        for autre in ["Edit", "SysTreeView32", "Microsoft.UI.Content.DesktopChildSiteBridge"] {
            assert!(!est_liste_de_fichiers(autre), "{autre}");
        }
    }
}
