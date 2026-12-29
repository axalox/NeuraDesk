//! Les tests de `win32::depot_fichiers`. Aucun n'envoie de souris ni de clavier.

use super::*;

use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{w, HRESULT};
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, POINT, S_OK};
use windows::Win32::System::Ole::{DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT_MOVE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetCursorPos, WindowFromPoint, WINDOW_STYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::win32::glisser_fichier::objet_du_shell;

const TOUT: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);

fn bac(nom: &str) -> PathBuf {
    let bac = std::env::temp_dir().join(format!("neuradesk-depot-{nom}-{}", std::process::id()));
    std::fs::create_dir_all(bac.join("autre")).expect("bac");
    bac
}

/// Deux fichiers de dossiers DIFFÉRENTS, dont un nom accentué.
fn deux_fichiers(bac: &Path) -> Vec<PathBuf> {
    let fichiers = vec![bac.join("été.txt"), bac.join("autre").join("b.txt")];
    for f in &fichiers {
        std::fs::write(f, "contenu").expect("fichier");
    }
    fichiers
}

/// OLE veut un fil à lui, en STA : ceux des tests ne sont pas garantis.
fn sur_un_fil_ole<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::spawn(move || {
        unsafe { OleInitialize(None) }.expect("OLE");
        f()
    })
    .join()
    .expect("le fil OLE")
}

fn cible(zone: Zone) -> IDropTarget {
    Cible { zone, fichiers: AtomicBool::new(false) }.into()
}

/// Entrée, survol puis dépôt au point donné ; rend les trois réponses.
fn deposer(cible: &IDropTarget, donnees: &IDataObject, (x, y): (i32, i32), autorises: DROPEFFECT) -> [DROPEFFECT; 3] {
    let point = POINTL { x, y };
    let touches = MODIFIERKEYS_FLAGS(0);
    let mut effets = [autorises; 3];
    unsafe {
        cible.DragEnter(donnees, touches, point, &mut effets[0]).unwrap();
        cible.DragOver(touches, point, &mut effets[1]).unwrap();
        cible.Drop(donnees, touches, point, &mut effets[2]).unwrap();
    }
    effets
}

#[test]
fn aucune_combinaison_ne_repond_deplacer() {
    for bits in 0..8 {
        let reponse = effet_permis(DROPEFFECT(bits));
        assert_eq!(reponse.0 & DROPEFFECT_MOVE.0, 0, "{bits}");
        assert_eq!(reponse.0 & !bits, 0, "{bits} : un effet que la source n'autorise pas");
    }
    assert_eq!(effet_permis(TOUT), DROPEFFECT_LINK);
    assert_eq!(effet_permis(DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0)), DROPEFFECT_COPY);
    assert_eq!(effet_permis(DROPEFFECT_MOVE), DROPEFFECT_NONE);
}

#[test]
fn un_depot_rend_les_chemins_et_laisse_les_fichiers() {
    sur_un_fil_ole(|| {
        let bac = bac("direct");
        let fichiers = deux_fichiers(&bac);
        let donnees = objet_du_shell(&fichiers).expect("objet de données");
        assert_eq!(deposer(&cible(Zone::Fenetre), &donnees, (0, 0), TOUT), [DROPEFFECT_LINK; 3]);
        assert_eq!(prendre(), vec![Depot { chemins: fichiers.clone(), zone: Zone::Fenetre }]);
        assert!(fichiers.iter().all(|f| f.exists()));
        assert_eq!(survol(), None, "le survol s'éteint au dépôt");
        let _ = std::fs::remove_dir_all(bac);
    });
}

#[test]
fn une_source_qui_ne_permet_que_deplacer_est_refusee() {
    sur_un_fil_ole(|| {
        let bac = bac("deplacer");
        let donnees = objet_du_shell(&deux_fichiers(&bac)).expect("objet de données");
        assert_eq!(deposer(&cible(Zone::Fenetre), &donnees, (0, 0), DROPEFFECT_MOVE), [DROPEFFECT_NONE; 3]);
        assert!(prendre().is_empty());
        let _ = std::fs::remove_dir_all(bac);
    });
}

#[test]
fn la_barre_n_accepte_que_sur_la_case_de_l_icone() {
    sur_un_fil_ole(|| {
        let bac = bac("icone");
        let donnees = objet_du_shell(&deux_fichiers(&bac)).expect("objet de données");
        let barre = cible(Zone::Icone);
        assert_eq!(deposer(&barre, &donnees, (110, 110), TOUT), [DROPEFFECT_NONE; 3], "aucune case publiée");
        publier_case(Some([100, 100, 40, 40]));
        assert_eq!(deposer(&barre, &donnees, (140, 110), TOUT), [DROPEFFECT_NONE; 3], "bord exclu");
        assert_eq!(deposer(&barre, &donnees, (110, 110), TOUT), [DROPEFFECT_LINK; 3]);
        assert_eq!(prendre().len(), 1);
        let _ = std::fs::remove_dir_all(bac);
    });
}

#[test]
fn l_etagere_ne_se_depose_pas_sur_elle_meme() {
    sur_un_fil_ole(|| {
        let bac = bac("soi");
        let donnees = objet_du_shell(&deux_fichiers(&bac)).expect("objet de données");
        let refus = pendant_une_sortie(|| deposer(&cible(Zone::Fenetre), &donnees, (0, 0), TOUT));
        assert_eq!(refus, [DROPEFFECT_NONE; 3]);
        assert_eq!(deposer(&cible(Zone::Fenetre), &donnees, (0, 0), TOUT), [DROPEFFECT_LINK; 3], "de nouveau ouverte après");
        let _ = std::fs::remove_dir_all(bac);
    });
}

/// Une source qui « relâche le bouton » dès qu'une cible a répondu — aucun clic réel.
#[implement(IDropSource)]
struct SourceDEssai {
    fin: Instant,
    /// La cible a répondu autre chose que « refusé » — vu d'ici, donc valable aussi pour une cible d'un AUTRE processus.
    acceptee: AtomicBool,
}

fn source_d_essai() -> IDropSource {
    SourceDEssai { fin: Instant::now() + Duration::from_secs(2), acceptee: AtomicBool::new(false) }.into()
}

impl IDropSource_Impl for SourceDEssai_Impl {
    fn QueryContinueDrag(&self, _echap: windows::core::BOOL, _touches: MODIFIERKEYS_FLAGS) -> HRESULT {
        if Instant::now() > self.fin {
            DRAGDROP_S_CANCEL
        } else if self.acceptee.load(Ordering::Relaxed) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, effet: DROPEFFECT) -> HRESULT {
        self.acceptee.fetch_or(effet.0 & TOUT.0 != 0, Ordering::Relaxed);
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// `DoDragDrop`, réveillé toutes les 50 ms : souris immobile, sa boucle attendrait un message sans fin (vécu). Les messages
/// ne vont qu'à la fenêtre de capture de CE fil — aucune entrée n'est injectée dans Windows.
fn glisser_sans_souris(donnees: &IDataObject) -> (HRESULT, DROPEFFECT) {
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, PostMessageW, GUITHREADINFO, WM_MOUSEMOVE};
    let fil = unsafe { GetCurrentThreadId() };
    let fini = std::sync::Arc::new(AtomicBool::new(false));
    let vu = fini.clone();
    let reveil = std::thread::spawn(move || {
        while !vu.load(Ordering::Relaxed) {
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            unsafe {
                if GetGUIThreadInfo(fil, &mut info).is_ok() && !info.hwndCapture.is_invalid() {
                    // La VRAIE position, en coordonnées client : OLE y cherche la fenêtre visée.
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let _ = ScreenToClient(info.hwndCapture, &mut p);
                    let place = LPARAM(((p.y as u16 as isize) << 16) | p.x as u16 as isize);
                    let _ = PostMessageW(Some(info.hwndCapture), WM_MOUSEMOVE, Default::default(), place);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let mut effet = DROPEFFECT_NONE;
    let issue = unsafe { DoDragDrop(donnees, &source_d_essai(), TOUT, &mut effet) };
    fini.store(true, Ordering::Relaxed);
    let _ = reveil.join();
    (issue, effet)
}

/// **LA PREUVE DU ROUTAGE** : `DoDragDrop` trouve la fenêtre inscrite sous le curseur, lui parle et y dépose. Montre une
/// petite fenêtre sous le curseur pendant un instant, donc lancé à la main :
/// `cargo test --bin neuradesk ole_livre -- --ignored --nocapture`
#[test]
#[ignore = "montre une fenêtre sous le curseur"]
fn ole_livre_le_depot_a_la_fenetre_inscrite() {
    sur_un_fil_ole(|| {
        const COTE: i32 = 40;
        const SS_NOTIFY: u32 = 0x100;
        let bac = bac("ole");
        let fichiers = deux_fichiers(&bac);
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.expect("curseur");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_VISIBLE | WINDOW_STYLE(SS_NOTIFY),
                p.x - COTE / 2,
                p.y - COTE / 2,
                COTE,
                COTE,
                None,
                None,
                None,
                None,
            )
        }
        .expect("fenêtre");
        inscrire(hwnd, Zone::Fenetre);
        println!("sous le curseur : {:?} (attendu {hwnd:?})", unsafe { WindowFromPoint(p) });
        let donnees = objet_du_shell(&fichiers).expect("objet de données");
        let (issue, effet) = glisser_sans_souris(&donnees);
        tout_retirer();
        let _ = unsafe { DestroyWindow(hwnd) };
        println!("issue {issue:?}, effet {effet:?}");
        assert_eq!(issue, DRAGDROP_S_DROP);
        assert_eq!(effet, DROPEFFECT_LINK);
        assert_eq!(prendre(), vec![Depot { chemins: fichiers.clone(), zone: Zone::Fenetre }]);
        assert!(fichiers.iter().all(|f| f.exists()), "les fichiers sont restés à leur place");
        let _ = std::fs::remove_dir_all(bac);
    });
}

/// **LA MÊME PREUVE SUR LA VRAIE FENÊTRE CEF**, dans un autre processus — comme l'Explorateur. Demande une instance d'essai
/// (profil redirigé) lancée avec `NEURADESK_DEBUG_OPEN=etagere` ; déplace SA fenêtre sous le curseur. Le fichier déposé est
/// laissé en place : l'appelant vérifie `etagere.json`.
#[test]
#[ignore = "demande une instance d'essai ouverte"]
fn ole_livre_a_l_etagere_d_une_instance_d_essai() {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE};
    sur_un_fil_ole(|| {
        let hwnd = unsafe { FindWindowW(w!("NeuraDeskEtagereWindow"), None) }.expect("l'étagère d'essai n'est pas ouverte");
        println!("fenêtres enfants : {}", fenetres_enfants(hwnd));
        let (mut p, mut cadre) = (POINT::default(), windows::Win32::Foundation::RECT::default());
        unsafe {
            GetCursorPos(&mut p).expect("curseur");
            GetWindowRect(hwnd, &mut cadre).expect("cadre");
            let (l, h) = (cadre.right - cadre.left, cadre.bottom - cadre.top);
            SetWindowPos(hwnd, Some(HWND_TOPMOST), p.x - l / 2, p.y - h / 2, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE).expect("déplacement");
        }
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(unsafe { WindowFromPoint(p) }, hwnd, "autre chose est sous le curseur");
        let fichiers = deux_fichiers(&bac("instance"));
        let donnees = objet_du_shell(&fichiers).expect("objet de données");
        let (issue, effet) = glisser_sans_souris(&donnees);
        println!("issue {issue:?}, effet {effet:?}, déposés {fichiers:?}");
        assert_eq!((issue, effet), (DRAGDROP_S_DROP, DROPEFFECT_LINK));
        assert!(fichiers.iter().all(|f| f.exists()));
    });
}
