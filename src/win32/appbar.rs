//! Réservation d'espace écran façon barre des tâches, via l'API "AppBar" de
//! l'explorateur Windows (`SHAppBarMessage`). Une fois enregistré, le shell
//! réduit la zone de travail (`SPI_GETWORKAREA`) en conséquence : les
//! fenêtres maximisées et la disposition des icônes du bureau respectent
//! alors l'espace du dock, exactement comme elles respectent la vraie
//! barre des tâches.
//!
//! Limite de l'API (pas de notre fait) : la zone de travail réservée reste
//! toujours un rectangle. La forme en "L" du dock (voir `win32::window`)
//! occupe deux bords distincts de l'écran, ce qui nécessite DEUX
//! enregistrements — un par bord, le shell n'en acceptant qu'un seul par
//! HWND — d'où le second HWND (invisible) créé dans `Window::create_dock`.
//! Conséquence visible : le petit carré du coin (bar_thickness ×
//! bar_thickness), bien que non recouvert par le rendu du dock, reste lui
//! aussi exclu de la zone de travail.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_NEW, ABM_REMOVE, ABM_SETPOS, APPBARDATA};

/// Un enregistrement AppBar actif : réserve `rect` sur un bord de l'écran
/// tant que cette valeur vit ; la réservation est levée à son `Drop` (ce
/// qui redonne l'espace aux fenêtres maximisées / icônes du bureau).
pub struct AppBar {
    hwnd: HWND,
    /// Bord d'origine (`ABE_TOP`/`ABE_LEFT`/`ABE_RIGHT`...) — RE-envoyé à
    /// chaque `update` (voir sa doc) : `APPBARDATA.uEdge` fait partie du
    /// message `ABM_SETPOS`, pas seulement de l'enregistrement initial
    /// (`ABM_NEW`).
    edge: u32,
    /// `false` si `NEURADESK_NO_APPBAR` était positionnée au moment du
    /// `register` (voir sa doc) — aucun `SHAppBarMessage` n'a alors jamais
    /// été envoyé, `update`/`Drop` deviennent des no-op. Réservé au harnais
    /// de vérification (`app::run`, doc de `register`) : SANS ce
    /// débranchement, lancer une seconde instance de NeuraDesk pour tester
    /// une capture rétrécirait la zone de travail (`SPI_GETWORKAREA`) de la
    /// VRAIE session en cours — un effet de bord live non voulu.
    active: bool,
}

impl AppBar {
    /// Enregistre `hwnd` comme AppBar sur le bord `edge` (`ABE_TOP`,
    /// `ABE_LEFT`, ...), réservant `rect` (coordonnées écran absolues,
    /// pixels physiques). `hwnd` doit rester valide tant que l'AppBar
    /// existe (jusqu'à son `Drop`).
    ///
    /// Si la variable d'environnement `NEURADESK_NO_APPBAR` est positionnée
    /// (à n'importe quelle valeur), AUCUN message `SHAppBarMessage` n'est
    /// envoyé — l'AppBar renvoyée ne réserve rien et son `Drop` ne libère
    /// rien. Existe uniquement pour le harnais de capture du back buffer
    /// (voir `gfx::capture`, `app::run`) : une instance de NeuraDesk lancée
    /// pour un test ne doit JAMAIS toucher la zone de travail d'une session
    /// réelle déjà en cours.
    pub fn register(hwnd: HWND, edge: u32, rect: RECT) -> Self {
        if std::env::var_os("NEURADESK_NO_APPBAR").is_some() {
            return Self { hwnd, edge, active: false };
        }
        unsafe {
            let mut data = base_data(hwnd);
            SHAppBarMessage(ABM_NEW, &mut data);

            // On ne passe pas par ABM_QUERYPOS avant de committer : on a
            // déjà calculé `rect` pour éviter la vraie barre des tâches
            // (voir `win32::window::detect_taskbar`), donc pas besoin de
            // laisser le shell l'ajuster. Limite acceptée : pas de
            // cohabitation automatique avec un AUTRE AppBar tiers sur le
            // même bord (cas rare, hors scope de ce prototype).
            //
            // ATTENTION (diagnostiqué en pratique, voir `app::
            // rebuild_secondary_docks`) : si DEUX AppBars distinctes de CE
            // PROCESS revendiquent un rect qui se chevauche (même bord, même
            // écran) au moment de cet appel — p.ex. une ancienne instance
            // encore vivante pendant qu'une nouvelle vient d'être créée pour
            // le même écran — le shell RÉAJUSTE `data.rc` en un rectangle
            // DÉGÉNÉRÉ (épaisseur nulle) plutôt que d'accorder la
            // réservation demandée, sans jamais signaler d'échec explicite.
            // `rebuild_secondary_docks` évite ce chevauchement en réutilisant
            // les instances déjà à jour au lieu de toutes les recréer.
                        poser(Demande { hwnd: hwnd.0 as isize, edge, rect });
        }
        Self { hwnd, edge, active: true }
    }

    /// Met à jour la réservation d'un AppBar déjà enregistré avec un
    /// nouveau `rect` — voir `win32::window::Window::set_dock_thicknesses`
    /// (curseurs "Largeur barre gauche/droite"/"Épaisseur barre du haut" du
    /// panneau de réglages, demande explicite). PAS de nouveau `ABM_NEW` :
    /// l'AppBar reste le même enregistrement (même `hwnd`), seul `ABM_SETPOS`
    /// suffit à faire bouger sa réservation — `ABM_NEW` créerait un second
    /// enregistrement en double pour le même HWND plutôt que de déplacer le
    /// premier.
    pub fn update(&self, rect: RECT) {
        if !self.active {
            return;
        }
        poser(Demande { hwnd: self.hwnd.0 as isize, edge: self.edge, rect });
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        unsafe {
            let mut data = base_data(self.hwnd);
            SHAppBarMessage(ABM_REMOVE, &mut data);
        }
    }
}

/// Le mode « pose une réservation et sort » — voir [`poser`].
const DRAPEAU: &str = "--appbar-setpos";
/// Au-delà, le second processus est abandonné : si Explorer ne répond plus,
/// quiconque lui demande quelque chose attend avec lui.
const DELAI_DU_POSEUR: Duration = Duration::from_secs(3);

/// Un `ABM_SETPOS` à faire.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Demande {
    hwnd: isize,
    edge: u32,
    rect: RECT,
}

/// **`ABM_SETPOS`, PAR LE BON PROCESSUS.**
///
/// Le rectangle voyage en mémoire partagée, que Windows ne transmet qu'ENTRE
/// DEUX processus. Quand le flux de notification est demandé, la première
/// `Shell_TrayWnd` est la NÔTRE : demandé d'ici, le message relayé à Explorer
/// porte une simple adresse, Explorer répond « oui » et n'applique rien — la
/// zone de travail reste fausse et les fenêtres agrandies débordent sous les
/// barres. Un second processus est, lui, servi normalement (mesuré le
/// 2026-12-26 ; technique de `fursonek/smooth`, GPL-3.0).
///
/// La demande part alors en différé ; `nudge_maximized_windows_retrying`
/// insiste assez longtemps pour le couvrir. Sans flux, rien ne change.
fn poser(demande: Demande) {
    if !crate::win32::tray_flux::est_demande() {
        appliquer(demande);
        return;
    }
    static FIL: OnceLock<Option<Sender<Demande>>> = OnceLock::new();
    let fil = FIL.get_or_init(|| {
        let (envoi, recu) = channel::<Demande>();
        std::thread::Builder::new()
            .name("appbar-poseur".into())
            .spawn(move || {
                while let Ok(premiere) = recu.recv() {
                    // Un curseur qu'on fait glisser en produit des dizaines.
                    std::thread::sleep(Duration::from_millis(30));
                    let mut lot = vec![premiere];
                    lot.extend(recu.try_iter());
                    lancer_le_poseur(&regrouper(lot));
                }
            })
            .ok()
            .map(|_| envoi)
    });
    if fil.as_ref().is_none_or(|f| f.send(demande).is_err()) {
        crate::diag!("[appbar] fil de pose indisponible : reservation non transmise");
    }
}

fn appliquer(demande: Demande) {
    let mut data = base_data(HWND(demande.hwnd as *mut _));
    data.uEdge = demande.edge;
    data.rc = demande.rect;
    unsafe {
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
}

fn lancer_le_poseur(lot: &[Demande]) {
    let lance = std::env::current_exe()
        .and_then(|exe| Command::new(exe).arg(DRAPEAU).args(encoder(lot)).creation_flags(CREATE_NO_WINDOW.0).spawn());
    let mut enfant = match lance {
        Ok(enfant) => enfant,
        Err(e) => {
            crate::diag!("[appbar] poseur non lance : {e}");
            return;
        }
    };
    let debut = Instant::now();
    while matches!(enfant.try_wait(), Ok(None)) {
        if debut.elapsed() > DELAI_DU_POSEUR {
            crate::diag!("[appbar] poseur sans reponse : abandonne");
            let _ = enfant.kill();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Garde la dernière demande de chaque barre, dans l'ordre d'arrivée.
fn regrouper(lot: Vec<Demande>) -> Vec<Demande> {
    lot.iter()
        .enumerate()
        .filter(|(i, d)| !lot[i + 1..].iter().any(|suivante| suivante.hwnd == d.hwnd))
        .map(|(_, d)| *d)
        .collect()
}

/// Six nombres par demande.
fn encoder(lot: &[Demande]) -> Vec<String> {
    lot.iter()
        .flat_map(|d| [d.hwnd as i64, i64::from(d.edge), d.rect.left.into(), d.rect.top.into(), d.rect.right.into(), d.rect.bottom.into()])
        .map(|n| n.to_string())
        .collect()
}

fn decoder(args: &[String]) -> Vec<Demande> {
    let nombres: Vec<i64> = args.iter().map_while(|a| a.parse().ok()).collect();
    nombres
        .chunks_exact(6)
        .map(|n| Demande {
            hwnd: n[0] as isize,
            edge: n[1] as u32,
            rect: RECT { left: n[2] as i32, top: n[3] as i32, right: n[4] as i32, bottom: n[5] as i32 },
        })
        .collect()
}

/// Appelé en tête de `main` : dans le second processus, pose et SORT.
pub fn executer_si_demande() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(DRAPEAU) {
        return;
    }
    // Avant tout : sans cela les coordonnées seraient mises à l'échelle.
    crate::win32::dpi::make_process_dpi_aware();
    decoder(&args[2..]).into_iter().for_each(appliquer);
    std::process::exit(0);
}

fn base_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demande(hwnd: isize, bas: i32) -> Demande {
        Demande { hwnd, edge: 3, rect: RECT { left: -1920, top: 0, right: 3840, bottom: bas } }
    }

    #[test]
    fn les_demandes_survivent_au_passage_en_ligne_de_commande() {
        let lot = vec![demande(0x1234, 2100), demande(0x5678, -40)];
        let relu = decoder(&encoder(&lot));
        assert_eq!(relu, lot, "coordonnées négatives comprises (écran à gauche du principal)");
    }

    #[test]
    fn une_demande_tronquee_ou_illisible_est_ignoree() {
        let mut args = encoder(&[demande(1, 10), demande(2, 20)]);
        args.pop();
        assert_eq!(decoder(&args), vec![demande(1, 10)]);
        args[0] = "x".into();
        assert!(decoder(&args).is_empty());
    }

    #[test]
    fn seule_la_derniere_demande_de_chaque_barre_part() {
        let lot = regrouper(vec![demande(1, 10), demande(2, 20), demande(1, 30)]);
        assert_eq!(lot, vec![demande(2, 20), demande(1, 30)]);
    }
}
