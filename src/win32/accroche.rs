//! **ACCROCHER LA SÉLECTION D'UNE CAPTURE AUX CONTRÔLES** (boutons, panneaux, listes…) — par UI Automation.
//!
//! ⛔ **HORS DU FIL D'INTERFACE, AVEC UN DÉLAI** : UI Automation interroge l'AUTRE application, qui peut être lente ou
//! figée. Un fil à part répond ; la sélection ne l'attend jamais et garde la fenêtre entière tant qu'il se tait.
//!
//! ⛔ **PAS `ElementFromPoint`** : sous le curseur il y a notre fenêtre de capture. On part de la fenêtre située
//! dessous (`ElementFromHandle`) et on descend d'enfant en enfant vers le point.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationCondition,
    IUIAutomationElement, TreeScope_Children, UIA_BoundingRectanglePropertyId, UIA_IsOffscreenPropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Envoyé à la fenêtre de sélection quand une réponse attend (voir `prendre`).
pub const WM_ACCROCHE: u32 = WM_APP + 41;

/// Le temps total accordé à une descente.
const DELAI: Duration = Duration::from_millis(300);
/// Le temps accordé à chaque appel à l'application interrogée, en millisecondes.
const DELAI_PAR_APPEL_MS: u32 = 200;
const PROFONDEUR_MAXIMALE: usize = 24;

struct Demande {
    fenetre: isize,
    point: POINT,
    numero: u64,
}

/// Les rectangles (pixels d'écran) des contrôles sous le point, du plus grand au plus petit.
pub struct Reponse {
    pub numero: u64,
    pub fenetre: isize,
    pub chaine: Vec<RECT>,
}

static REPONSE: Mutex<Option<Reponse>> = Mutex::new(None);

/// Le fil de recherche d'une capture. Il s'arrête quand cet objet est lâché.
pub struct Chercheur {
    envoi: Sender<Demande>,
}

impl Chercheur {
    pub fn demarrer(retour: HWND) -> Option<Chercheur> {
        let (envoi, reception) = std::sync::mpsc::channel();
        let retour = retour.0 as isize;
        std::thread::Builder::new()
            .name("accroche".into())
            .spawn(move || {
                // SAFETY : initialisation et libération appariées sur ce fil.
                let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                servir(&reception, HWND(retour as *mut _));
                if com.is_ok() {
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;
        Some(Chercheur { envoi })
    }

    /// Demande les contrôles de `fenetre` sous `point` (pixels d'écran). Seule la dernière demande est servie.
    pub fn demander(&self, fenetre: isize, point: POINT, numero: u64) {
        let _ = self.envoi.send(Demande { fenetre, point, numero });
    }
}

pub fn prendre() -> Option<Reponse> {
    REPONSE.lock().ok()?.take()
}

struct Uia {
    automation: IUIAutomation,
    tout: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
}

impl Uia {
    fn nouvelle() -> windows::core::Result<Uia> {
        unsafe {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(deux) = automation.cast::<IUIAutomation2>() {
                let _ = deux.SetConnectionTimeout(DELAI_PAR_APPEL_MS);
                let _ = deux.SetTransactionTimeout(DELAI_PAR_APPEL_MS);
            }
            let tout = automation.CreateTrueCondition()?;
            let cache = automation.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.AddProperty(UIA_IsOffscreenPropertyId)?;
            Ok(Uia { automation, tout, cache })
        }
    }

    fn chaine(&self, fenetre: HWND, point: POINT) -> Vec<RECT> {
        let debut = Instant::now();
        let mut chaine = Vec::new();
        let mut courant: IUIAutomationElement =
            match unsafe { self.automation.ElementFromHandleBuildCache(fenetre, &self.cache) } {
                Ok(element) => element,
                Err(_) => return chaine,
            };
        for _ in 0..PROFONDEUR_MAXIMALE {
            if debut.elapsed() >= DELAI {
                break;
            }
            let Ok((rects, enfants)) = self.enfants(&courant) else { break };
            let Some(choisi) = choisir_enfant(&rects, point) else { break };
            chaine.push(rects[choisi]);
            courant = enfants[choisi].clone();
        }
        chaine
    }

    /// Les enfants visibles et leur rectangle (vide s'il est hors écran).
    fn enfants(&self, parent: &IUIAutomationElement) -> windows::core::Result<(Vec<RECT>, Vec<IUIAutomationElement>)> {
        unsafe {
            let liste = parent.FindAllBuildCache(TreeScope_Children, &self.tout, &self.cache)?;
            let mut rects = Vec::new();
            let mut elements = Vec::new();
            for i in 0..liste.Length()? {
                let element = liste.GetElement(i)?;
                let cache = element.CachedIsOffscreen().is_ok_and(|b| b.as_bool());
                let rect = if cache { RECT::default() } else { element.CachedBoundingRectangle().unwrap_or_default() };
                rects.push(rect);
                elements.push(element);
            }
            Ok((rects, elements))
        }
    }
}

fn servir(reception: &Receiver<Demande>, retour: HWND) {
    let uia = match Uia::nouvelle() {
        Ok(uia) => uia,
        Err(erreur) => {
            crate::diag!("[capture] accroche indisponible : {erreur}");
            return;
        }
    };
    while let Ok(mut demande) = reception.recv() {
        // Le curseur a avancé pendant qu'on cherchait : seule la dernière position compte.
        while let Ok(suivante) = reception.try_recv() {
            demande = suivante;
        }
        let chaine = uia.chaine(HWND(demande.fenetre as *mut _), demande.point);
        if let Ok(mut reponse) = REPONSE.lock() {
            *reponse = Some(Reponse { numero: demande.numero, fenetre: demande.fenetre, chaine });
        }
        // Échoue sans conséquence si la sélection est déjà fermée.
        let _ = unsafe { PostMessageW(Some(retour), WM_ACCROCHE, WPARAM(0), LPARAM(0)) };
    }
}

fn contient(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

fn surface(r: RECT) -> i64 {
    i64::from(r.right - r.left) * i64::from(r.bottom - r.top)
}

/// Parmi des frères, le plus petit qui contient le point.
pub fn choisir_enfant(rects: &[RECT], point: POINT) -> Option<usize> {
    rects
        .iter()
        .enumerate()
        .filter(|(_, r)| contient(**r, point))
        .min_by_key(|(_, r)| surface(**r))
        .map(|(i, _)| i)
}

/// **CE QU'UN CLIC PRENDRAIT** : le contrôle le plus profond sous le point, remonté de `niveau` crans (molette), borné à
/// la fenêtre et jamais plus petit que `minimum` de côté. Faute de mieux : la fenêtre.
pub fn cible(fenetre: RECT, chaine: &[RECT], point: POINT, niveau: usize, minimum: i32) -> RECT {
    let utiles: Vec<RECT> = chaine
        .iter()
        .map(|r| RECT {
            left: r.left.max(fenetre.left),
            top: r.top.max(fenetre.top),
            right: r.right.min(fenetre.right),
            bottom: r.bottom.min(fenetre.bottom),
        })
        .filter(|r| r.right - r.left >= minimum && r.bottom - r.top >= minimum && contient(*r, point))
        // Des enveloppes de même taille ne font pas un cran de molette.
        .fold(vec![fenetre], |mut pile, r| {
            if pile.last() != Some(&r) {
                pile.push(r);
            }
            pile
        });
    utiles[utiles.len() - 1 - niveau.min(utiles.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    /// Manuel (`--ignored --nocapture`) : interroge la fenêtre au premier plan, en lecture seule.
    #[test]
    #[ignore]
    fn uia_descend_dans_la_fenetre_active() {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};
        // SAFETY : initialisation COM du fil de test.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let fenetre = unsafe { GetForegroundWindow() };
        let mut cadre = RECT::default();
        unsafe { GetWindowRect(fenetre, &mut cadre) }.expect("cadre");
        let point = POINT { x: (cadre.left + cadre.right) / 2, y: (cadre.top + cadre.bottom) / 2 };
        let uia = Uia::nouvelle().expect("UI Automation");
        let chaine = uia.chaine(fenetre, point);
        println!("cadre {cadre:?} : {} niveaux {:?}", chaine.len(), chaine);
        assert!(!chaine.is_empty());
    }

    #[test]
    fn parmi_des_freres_le_plus_petit_sous_le_point() {
        let freres = [r(0, 0, 100, 100), r(10, 10, 30, 30), r(50, 50, 60, 60)];
        assert_eq!(choisir_enfant(&freres, POINT { x: 15, y: 15 }), Some(1));
        assert_eq!(choisir_enfant(&freres, POINT { x: 90, y: 5 }), Some(0));
        assert_eq!(choisir_enfant(&freres, POINT { x: 200, y: 5 }), None);
    }

    #[test]
    fn la_cible_descend_au_controle_et_la_molette_remonte() {
        let fenetre = r(0, 0, 400, 300);
        let chaine = [r(0, 0, 400, 300), r(0, 0, 200, 300), r(10, 10, 90, 40), r(12, 12, 14, 14)];
        let p = POINT { x: 13, y: 13 };
        // Le minuscule est écarté, l'enveloppe de la taille de la fenêtre aussi.
        assert_eq!(cible(fenetre, &chaine, p, 0, 8), r(10, 10, 90, 40));
        assert_eq!(cible(fenetre, &chaine, p, 1, 8), r(0, 0, 200, 300));
        assert_eq!(cible(fenetre, &chaine, p, 9, 8), fenetre);
    }

    #[test]
    fn sans_controle_sous_le_point_c_est_la_fenetre_et_rien_ne_deborde() {
        let fenetre = r(100, 100, 200, 200);
        assert_eq!(cible(fenetre, &[], POINT { x: 150, y: 150 }, 0, 8), fenetre);
        let chaine = [r(150, 150, 400, 400)];
        assert_eq!(cible(fenetre, &chaine, POINT { x: 120, y: 120 }, 0, 8), fenetre);
        assert_eq!(cible(fenetre, &chaine, POINT { x: 160, y: 160 }, 0, 8), r(150, 150, 200, 200));
    }
}
