//! **OUVRIR L'ÉTAGÈRE EN SECOUANT UN FICHIER GLISSÉ** (idée de `InukaAsith/TwinDesk`).
//!
//! Un fil regarde la souris, sans crochet (rien ne s'interpose dans la saisie) : bouton principal tenu,
//! quelques allers-retours rapides, ET une image de glisser de Windows à l'écran (`SysDragImage`), sans quoi
//! déplacer une fenêtre ou sélectionner du texte ouvrirait l'étagère. Un glisser d'une application qui ne
//! dessine pas cette image n'est pas reconnu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetCursorPos, GetSystemMetrics, IsWindowVisible, SM_SWAPBUTTON};

const REGLAGE: &str = "etagere-secouer";
/// Un aller ou un retour compte à partir de cette course.
const COURSE_PX: i32 = 40;
/// Quatre demi-tours en moins de `FENETRE` : une secousse, pas une hésitation.
const DEMI_TOURS: usize = 4;
const FENETRE: Duration = Duration::from_millis(900);
const PAS: Duration = Duration::from_millis(30);

/// Le détecteur, sans Windows : on lui donne l'abscisse du curseur, il dit quand elle a été secouée.
#[derive(Default)]
pub struct Secousse {
    /// Le point le plus loin atteint dans le sens en cours.
    bout: Option<i32>,
    /// -1, 1, ou 0 tant qu'aucune course n'est faite.
    sens: i32,
    demi_tours: Vec<Instant>,
}

impl Secousse {
    pub fn ajouter(&mut self, x: i32, quand: Instant) -> bool {
        let Some(bout) = self.bout else {
            self.bout = Some(x);
            return false;
        };
        let ecart = x - bout;
        if self.sens != 0 && ecart.signum() == self.sens {
            self.bout = Some(x);
        } else if ecart.abs() >= COURSE_PX {
            if self.sens != 0 {
                self.demi_tours.push(quand);
            }
            self.sens = ecart.signum();
            self.bout = Some(x);
        }
        self.demi_tours.retain(|t| quand.duration_since(*t) <= FENETRE);
        self.demi_tours.len() >= DEMI_TOURS
    }
}

static ACTIF: AtomicBool = AtomicBool::new(true);
static DEMANDE: AtomicBool = AtomicBool::new(false);

pub fn actif() -> bool {
    ACTIF.load(Ordering::Relaxed)
}

pub fn basculer() {
    let nouveau = !actif();
    ACTIF.store(nouveau, Ordering::Relaxed);
    crate::config::save_bool_setting(REGLAGE, nouveau);
}

/// Une secousse depuis le dernier appel ?
pub fn prendre() -> bool {
    // Bouton relâché : le glisser est fini, ouvrir n'aurait plus de sens.
    DEMANDE.swap(false, Ordering::Relaxed) && bouton_tenu()
}

/// Lance le fil, une fois. À appeler à volonté.
pub fn demarrer() {
    static FAIT: std::sync::Once = std::sync::Once::new();
    FAIT.call_once(|| {
        ACTIF.store(crate::config::load_bool_setting_or(REGLAGE, true), Ordering::Relaxed);
        if let Err(e) = std::thread::Builder::new().name("secousse".into()).spawn(boucle) {
            crate::diag!("[etagere] secousse non surveillée : {e}");
        }
    });
}

fn bouton_tenu() -> bool {
    // SAFETY : lectures d'état, sans pointeur.
    unsafe {
        let principal = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(principal.0)) < 0
    }
}

fn image_de_glisser() -> bool {
    let mut apres: Option<HWND> = None;
    loop {
        // SAFETY : la classe est une chaîne statique ; la fenêtre rendue n'est que consultée.
        let Ok(fenetre) = (unsafe { FindWindowExW(None, apres, w!("SysDragImage"), None) }) else { return false };
        // SAFETY : idem.
        if unsafe { IsWindowVisible(fenetre) }.as_bool() {
            return true;
        }
        apres = Some(fenetre);
    }
}

fn boucle() {
    let mut secousse = Secousse::default();
    // Une secousse par appui : sinon continuer à secouer redemanderait sans fin.
    let mut servie = false;
    loop {
        if !actif() || !bouton_tenu() {
            secousse = Secousse::default();
            servie = false;
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let mut curseur = POINT::default();
        // SAFETY : `curseur` est un tampon local.
        if unsafe { GetCursorPos(&mut curseur) }.is_ok() && secousse.ajouter(curseur.x, Instant::now()) && !servie && image_de_glisser() {
            servie = true;
            DEMANDE.store(true, Ordering::Relaxed);
        }
        std::thread::sleep(PAS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les positions, à `ms` millisecondes d'écart ; vrai si l'une d'elles déclenche.
    fn jouer(positions: &[i32], ms: u64) -> bool {
        let (mut s, debut) = (Secousse::default(), Instant::now());
        positions.iter().enumerate().fold(false, |vu, (i, x)| s.ajouter(*x, debut + Duration::from_millis(ms * i as u64)) | vu)
    }

    #[test]
    fn des_allers_retours_rapides_sont_une_secousse() {
        assert!(jouer(&[500, 600, 500, 600, 500, 600, 500], 90));
    }

    #[test]
    fn un_trajet_un_tremblement_ou_des_allers_lents_n_en_sont_pas() {
        assert!(!jouer(&[0, 100, 200, 300, 400, 500, 600, 700], 90));
        assert!(!jouer(&[500, 520, 500, 520, 500, 520, 500, 520, 500], 90));
        assert!(!jouer(&[500, 600, 500, 600, 500, 600, 500], 500));
        assert!(!jouer(&[500, 600, 500, 600], 90), "deux demi-tours ne suffisent pas");
    }
}
