//! **LE MODE D'ALIMENTATION ET LA LUMINOSITÉ DES ÉCRANS EXTERNES**, pour le
//! menu d'alimentation (`assets/popups/power.html`).
//!
//! D'après `fursonek/smooth` (GPL-3.0), `crates/platform/src/power.rs`.
//!
//! ⚠️ La luminosité passe par le câble (DDC/CI) : une lecture ou une écriture
//! prend jusqu'à une seconde. Tout se fait donc sur un fil.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

use windows::core::{s, w, BOOL, GUID, PCSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Economie,
    Equilibre,
    Performances,
}

impl Mode {
    pub fn code(self) -> &'static str {
        match self {
            Mode::Economie => "eco",
            Mode::Equilibre => "equilibre",
            Mode::Performances => "perf",
        }
    }

    pub fn lire(code: &str) -> Option<Mode> {
        [Mode::Economie, Mode::Equilibre, Mode::Performances].into_iter().find(|m| m.code() == code)
    }

    /// Le « mode » de Windows 11 est une surcouche du plan actif ; l'équilibré
    /// n'en a aucune.
    fn surcouche(self) -> GUID {
        match self {
            Mode::Economie => GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
            Mode::Equilibre => GUID::zeroed(),
            Mode::Performances => GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
        }
    }

    fn depuis_surcouche(g: GUID) -> Mode {
        [Mode::Economie, Mode::Performances].into_iter().find(|m| m.surcouche() == g).unwrap_or(Mode::Equilibre)
    }
}

/// Fonction de `powrprof.dll` absente des en-têtes publics.
fn powrprof(nom: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(LoadLibraryW(w!("powrprof.dll")).ok()?, nom) }
}

/// Cherchée une fois : le menu relit le mode à chaque image.
fn lecteur_de_mode() -> Option<unsafe extern "system" fn() -> isize> {
    static F: OnceLock<Option<unsafe extern "system" fn() -> isize>> = OnceLock::new();
    *F.get_or_init(|| powrprof(s!("PowerGetEffectiveOverlayScheme")))
}

pub fn mode_courant() -> Option<Mode> {
    let brute = lecteur_de_mode()?;
    // SAFETY : signature documentée par Smooth, `DWORD f(GUID*)`.
    let lire: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(brute) };
    let mut g = GUID::zeroed();
    (unsafe { lire(&mut g) } == 0).then(|| Mode::depuis_surcouche(g))
}

pub fn choisir_mode(mode: Mode) {
    let Some(brute) = powrprof(s!("PowerSetActiveOverlayScheme")) else { return };
    // SAFETY : `DWORD f(GUID)` — le GUID passe par valeur.
    let poser: unsafe extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(brute) };
    let code = unsafe { poser(mode.surcouche()) };
    if code != 0 {
        crate::diag!("[alim] mode {} refuse : {code}", mode.code());
    }
}

/// Les écrans qui répondent, en pourcentage, dans l'ordre d'énumération.
static LUMINOSITES: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static REVISION: AtomicU64 = AtomicU64::new(0);

enum Ordre {
    Lire,
    Poser(usize, u32),
}

fn fil() -> Option<&'static Sender<Ordre>> {
    static FIL: OnceLock<Option<Sender<Ordre>>> = OnceLock::new();
    FIL.get_or_init(|| {
        let (envoi, recu) = channel::<Ordre>();
        std::thread::Builder::new()
            .name("luminosite".into())
            .spawn(move || {
                while let Ok(premier) = recu.recv() {
                    // Un curseur qu'on glisse : seul le dernier ordre compte.
                    let mut ordres = vec![premier];
                    ordres.extend(recu.try_iter());
                    executer(&ordres);
                }
            })
            .ok()
            .map(|_| envoi)
    })
    .as_ref()
}

fn executer(ordres: &[Ordre]) {
    for (ecran, pct) in derniers_par_ecran(ordres) {
        parcourir(Some((ecran, pct)));
    }
    if ordres.iter().any(|o| matches!(o, Ordre::Lire)) {
        let lues = parcourir(None);
        if let Ok(mut l) = LUMINOSITES.lock() {
            *l = lues;
        }
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

fn derniers_par_ecran(ordres: &[Ordre]) -> std::collections::BTreeMap<usize, u32> {
    ordres
        .iter()
        .filter_map(|o| match o {
            Ordre::Poser(ecran, pct) => Some((*ecran, *pct)),
            Ordre::Lire => None,
        })
        .collect()
}

/// Le nombre d'écrans réglables à la dernière lecture : le menu en tire sa hauteur.
pub fn nombre_d_ecrans() -> usize {
    LUMINOSITES.lock().map(|l| l.len()).unwrap_or(0)
}

unsafe extern "system" fn retenir(m: HMONITOR, _: HDC, _: *mut RECT, liste: LPARAM) -> BOOL {
    // SAFETY : `liste` est le vecteur de `parcourir`, vivant pendant l'énumération.
    unsafe { (*(liste.0 as *mut Vec<HMONITOR>)).push(m) };
    true.into()
}

/// Rend les luminosités lues ; pose `consigne` sur l'écran de ce rang.
fn parcourir(consigne: Option<(usize, u32)>) -> Vec<u32> {
    let mut ecrans: Vec<HMONITOR> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(retenir), LPARAM(&mut ecrans as *mut _ as isize)) };
    let mut lues = Vec::new();
    for ecran in ecrans {
        let mut n = 0u32;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(ecran, &mut n) }.is_err() || n == 0 {
            continue;
        }
        let mut physiques = vec![PHYSICAL_MONITOR::default(); n as usize];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(ecran, &mut physiques) }.is_err() {
            continue;
        }
        for p in &physiques {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            let h = p.hPhysicalMonitor;
            if unsafe { GetMonitorBrightness(h, &mut min, &mut cur, &mut max) } == 0 || max <= min {
                continue;
            }
            if let Some((rang, pct)) = consigne {
                if rang == lues.len() {
                    let _ = unsafe { SetMonitorBrightness(h, valeur(pct, min, max)) };
                }
            }
            lues.push(pourcentage(cur, min, max));
        }
        let _ = unsafe { DestroyPhysicalMonitors(&physiques) };
    }
    lues
}

fn pourcentage(cur: u32, min: u32, max: u32) -> u32 {
    (cur.clamp(min, max) - min) * 100 / (max - min).max(1)
}

fn valeur(pct: u32, min: u32, max: u32) -> u32 {
    min + (max - min) * pct.min(100) / 100
}

/// À l'ouverture du menu.
pub fn relire() {
    if let Some(f) = fil() {
        let _ = f.send(Ordre::Lire);
    }
}

pub fn poser_luminosite(ecran: usize, pct: u32) {
    if let Some(f) = fil() {
        let _ = f.send(Ordre::Poser(ecran, pct.min(100)));
    }
}

pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

pub fn etat() -> serde_json::Value {
    serde_json::json!({
        "mode": mode_courant().map(Mode::code),
        "ecrans": LUMINOSITES.lock().map(|l| l.clone()).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_mode_se_relit_par_son_code_et_par_sa_surcouche() {
        for m in [Mode::Economie, Mode::Equilibre, Mode::Performances] {
            assert_eq!(Mode::lire(m.code()), Some(m));
            assert_eq!(Mode::depuis_surcouche(m.surcouche()), m);
        }
        assert_eq!(Mode::lire("turbo"), None);
    }

    #[test]
    fn garde_le_dernier_ordre_de_chaque_ecran() {
        let ordres = [Ordre::Poser(0, 10), Ordre::Poser(1, 20), Ordre::Lire, Ordre::Poser(0, 30)];
        assert_eq!(derniers_par_ecran(&ordres).into_iter().collect::<Vec<_>>(), [(0, 30), (1, 20)]);
    }

    #[test]
    fn les_pourcentages_suivent_la_plage_de_l_ecran() {
        assert_eq!((pourcentage(50, 0, 100), valeur(50, 0, 100)), (50, 50));
        assert_eq!((pourcentage(60, 20, 100), valeur(50, 20, 100)), (50, 60));
        assert_eq!(valeur(250, 0, 80), 80, "jamais au-delà de ce que l'écran accepte");
    }
}
