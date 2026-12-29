//! **LA FENÊTRE DU DÉTECTEUR DE DOUBLONS** — ouverte depuis le menu d'un panneau de dossier (« Chercher les
//! doublons… »). Le moteur et ses règles de sécurité sont dans `win32::doublons` ; ici, la page et les fils de travail.
//!
//! ⛔ **LA PAGE N'ENVOIE JAMAIS DE CHEMIN À SUPPRIMER**, seulement des numéros `groupe.fichier` accompagnés du numéro
//! de la liste affichée : un résultat remplacé entre-temps refuse le geste.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, WM_CLOSE, WM_NCHITTEST,
};

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::corbeille::Echec;
use crate::win32::doublons::{self, Avancement, Bilan};

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static DERNIERE_CLE: RefCell<String> = const { RefCell::new(String::new()) };
    /// Quelques images à pousser sans condition après l'ouverture (la page charge encore).
    static RAFALE: Cell<u32> = const { Cell::new(0) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskDoublonsWindow"),
    window_title: w!("NeuraDesk — Doublons"),
    html_file: "doublons.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: true,
};

/// En unités de page ; une unité vaut trois pixels physiques (zoom des fenêtres).
const LARGEUR_PAGE: i32 = 560;
const HAUTEUR_PAGE: i32 = 520;
const PX_PAR_UNITE: i32 = 3;
const PART_ECRAN: i32 = 85;
/// La page n'en montre pas plus : au-delà, on supprime d'abord ceux-là, les suivants remontent.
const GROUPES_MONTRES: usize = 200;
const FICHIERS_MONTRES: usize = 100;

#[derive(Default)]
struct Etat {
    racine: Option<PathBuf>,
    /// Le travail en cours (recherche ou suppression) et son avancement.
    avancement: Option<Arc<Avancement>>,
    suppression: bool,
    bilan: Option<Bilan>,
    message: String,
    /// Change à chaque nouvelle liste : la page le renvoie avec ses coches.
    liste: u64,
    /// Change à chaque nouveau travail : un fil dépassé jette son résultat.
    travail: u64,
}

static ETAT: Mutex<Option<Etat>> = Mutex::new(None);

fn avec_etat<R>(f: impl FnOnce(&mut Etat) -> R) -> R {
    let mut garde = ETAT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(garde.get_or_insert_with(Etat::default))
}

pub fn recaler_si_il_ne_tient_plus() {
    cef_popup::recaler_si_il_ne_tient_plus(&SLOT);
}

fn taille(largeur_ecran: i32, hauteur_ecran: i32) -> [i32; 2] {
    let plafond_l = (largeur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE;
    let plafond_h = (hauteur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE;
    [LARGEUR_PAGE.min(plafond_l) * PX_PAR_UNITE, HAUTEUR_PAGE.min(plafond_h) * PX_PAR_UNITE]
}

/// Au centre de l'écran du curseur.
fn rectangle() -> [i32; 4] {
    let mut curseur = POINT::default();
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetCursorPos(&mut curseur);
        let _ = GetMonitorInfoW(MonitorFromPoint(curseur, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    let r = info.rcWork;
    let [l, h] = cef_popup::taille_aux_textes(r.right - r.left, r.bottom - r.top, taille);
    [r.left + ((r.right - r.left - l) / 2).max(0), r.top + ((r.bottom - r.top - h) / 2).max(0), l, h]
}

/// Ouvre la fenêtre et, si un dossier est donné, lance la recherche.
pub fn ouvrir(dossier: Option<PathBuf>, gfx: &GfxDevice) {
    let rect = rectangle();
    cef_popup::regler_zoom_textes(&SLOT, crate::win32::taille_panneaux::global(crate::win32::taille_panneaux::TEXTES), rect);
    cef_popup::montrer_fenetre(&SLOT, &SPEC, rect, gfx);
    RAFALE.with(|r| r.set(6));
    if let Some(dossier) = dossier {
        // Une suppression en cours n'est jamais interrompue par une nouvelle recherche.
        if !avec_etat(|e| e.suppression) {
            lancer_la_recherche(dossier);
        }
    }
    push_state();
}

/// Arrête la recherche en cours (une suppression, elle, va au bout du fichier en cours puis s'arrête).
fn annuler() {
    avec_etat(|e| {
        if let Some(a) = &e.avancement {
            a.annule.store(true, Ordering::Relaxed);
        }
    });
}

fn lancer_la_recherche(racine: PathBuf) {
    annuler();
    let (racine, refus) = match doublons::racine_analysable(&racine, &doublons::dossiers_proteges()) {
        Ok(reelle) => (reelle, None),
        Err(refus) => (racine, Some(refus)),
    };
    let avancement = Arc::new(Avancement::default());
    let travail = avec_etat(|e| {
        e.racine = Some(racine.clone());
        e.bilan = None;
        e.liste += 1;
        e.travail += 1;
        e.message = refus.unwrap_or_default().to_string();
        e.avancement = refus.is_none().then(|| avancement.clone());
        e.travail
    });
    if refus.is_some() {
        return;
    }
    std::thread::spawn(move || {
        let bilan = doublons::chercher(&racine, &doublons::dossiers_proteges(), &avancement);
        avec_etat(|e| {
            if e.travail != travail {
                return;
            }
            e.avancement = None;
            e.liste += 1;
            e.message = resume(&bilan);
            e.bilan = Some(bilan);
        });
    });
}

fn resume(bilan: &Bilan) -> String {
    let mut morceaux = Vec::new();
    if bilan.annule {
        morceaux.push("Recherche annulée".to_string());
    } else if bilan.groupes.is_empty() {
        morceaux.push("Aucun doublon trouvé".to_string());
    }
    if bilan.tronque {
        morceaux.push("Dossier trop grand : recherche partielle".to_string());
    }
    if bilan.ignores_nuage > 0 {
        morceaux.push(format!("{} fichiers en ligne seulement ignorés", bilan.ignores_nuage));
    }
    if bilan.ignores_liens > 0 {
        morceaux.push(format!("{} liens ignorés", bilan.ignores_liens));
    }
    if bilan.illisibles > 0 {
        morceaux.push(format!("{} éléments illisibles ignorés", bilan.illisibles));
    }
    morceaux.join(" · ")
}

/// La lettre de lecteur d'un chemin (`C:\`), `None` pour un partage réseau ou un chemin relatif.
fn racine_de_lecteur(chemin: &Path) -> Option<String> {
    let texte = chemin.to_string_lossy();
    let mut lettres = texte.chars();
    let (lettre, deux_points) = (lettres.next()?, lettres.next()?);
    (lettre.is_ascii_alphabetic() && deux_points == ':').then(|| format!("{lettre}:\\"))
}

/// Seuls les disques internes ont à coup sûr une corbeille : ailleurs, Windows détruirait.
fn a_une_corbeille(chemin: &Path) -> bool {
    const DISQUE_FIXE: u32 = 3;
    racine_de_lecteur(chemin).is_some_and(|racine| {
        let large: Vec<u16> = racine.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { GetDriveTypeW(PCWSTR(large.as_ptr())) == DISQUE_FIXE }
    })
}

/// `"0.1,0.2"` → `[(0, 1), (0, 2)]`. Un seul morceau illisible refuse tout.
fn lire_selection(texte: &str) -> Option<Vec<(usize, usize)>> {
    texte
        .split(',')
        .map(|paire| {
            let (g, f) = paire.split_once('.')?;
            Some((g.parse().ok()?, f.parse().ok()?))
        })
        .collect()
}

fn supprimer(liste: u64, selection: Vec<(usize, usize)>) {
    let avancement = Arc::new(Avancement::default());
    // Les groupes partent sur le fil ; la liste reste affichée pendant ce temps.
    let pret = avec_etat(|e| {
        if e.avancement.is_some() {
            return None;
        }
        let bilan = e.bilan.as_ref()?;
        if e.liste != liste {
            e.message = "La liste a changé : relancez la recherche".to_string();
            return None;
        }
        if let Err(raison) = doublons::verifier_selection(&bilan.groupes, &selection) {
            e.message = raison;
            return None;
        }
        e.avancement = Some(avancement.clone());
        e.suppression = true;
        e.travail += 1;
        Some(bilan.groupes.clone())
    });
    let Some(groupes) = pret else { return };
    std::thread::spawn(move || {
        // SAFETY : initialisation et libération appariées sur ce fil (le shell l'exige).
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        avancement.a_comparer.store(selection.len(), Ordering::Relaxed);
        let resultat = doublons::supprimer(&groupes, &selection, &avancement.annule, |chemin| {
            if !a_une_corbeille(chemin) {
                return Err(Echec::Refuse("ce disque n'a pas de corbeille".to_string()));
            }
            avancement.compares.fetch_add(1, Ordering::Relaxed);
            crate::win32::corbeille::recycler(chemin)
        });
        avec_etat(|e| {
            e.avancement = None;
            e.suppression = false;
            e.liste += 1;
            match resultat {
                Ok(fait) => {
                    if let Some(bilan) = e.bilan.as_mut() {
                        // Le disparu sort aussi de la liste : il n'est plus là.
                        let partis: Vec<_> = fait.faits.iter().copied().chain(fait.disparu.as_ref().map(|d| d.0)).collect();
                        bilan.groupes = doublons::retirer(&bilan.groupes, &partis);
                    }
                    e.message = format!("{} fichiers envoyés à la corbeille", fait.faits.len());
                    if let Some((_, nom)) = &fait.disparu {
                        e.message = format!("{} · 1 disparu sans confirmation de la corbeille : « {nom} »", e.message);
                    }
                    if let Some(raison) = fait.raison.filter(|_| fait.laisses > 0) {
                        e.message = format!("{} · {} laissés en place — {raison}", e.message, fait.laisses);
                    }
                }
                Err(raison) => e.message = raison,
            }
        });
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
    });
}

fn choisir() {
    let Some(hwnd) = cef_popup::hwnd(&SLOT) else { return };
    if avec_etat(|e| e.suppression) {
        return;
    }
    if let Some(dossier) = crate::win32::file_dialog::choisir_dossier(hwnd, "Chercher les doublons dans…") {
        lancer_la_recherche(dossier);
    }
}

fn montrer_dans_l_explorateur(g: usize, f: usize) {
    let chemin = avec_etat(|e| Some(e.bilan.as_ref()?.groupes.get(g)?.fichiers.get(f)?.chemin.clone()));
    let Some(chemin) = chemin else { return };
    use std::os::windows::process::CommandExt;
    // `raw_arg` : l'Explorateur veut les guillemets autour du seul chemin, pas de tout l'argument.
    if let Err(erreur) = std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", chemin.display()))
        .spawn()
    {
        avec_etat(|e| e.message = format!("L'Explorateur ne s'est pas ouvert : {erreur}"));
    }
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("doublons/") else { continue };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["ready"] => {
                DERNIERE_CLE.with(|c| c.borrow_mut().clear());
                RAFALE.with(|r| r.set(3));
            }
            ["deplacer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::deplacer_par_le_systeme(hwnd, "doublons");
                }
            }
            ["fermer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::cacher_fenetre(hwnd);
                }
            }
            ["choisir"] => choisir(),
            ["relancer"] => {
                let racine = avec_etat(|e| if e.suppression { None } else { e.racine.clone() });
                if let Some(racine) = racine {
                    lancer_la_recherche(racine);
                }
            }
            ["annuler"] => annuler(),
            ["montrer", g, f] => {
                if let (Ok(g), Ok(f)) = (g.parse(), f.parse()) {
                    montrer_dans_l_explorateur(g, f);
                }
            }
            ["supprimer", liste, coches] => match (liste.parse(), lire_selection(coches)) {
                (Ok(liste), Some(selection)) => supprimer(liste, selection),
                _ => crate::diag!("[doublons] selection illisible"),
            },
            _ => crate::diag!("[doublons] action inconnue : {action:?}"),
        }
    }
}

/// Ce qui change quand l'affichage doit changer — bien moins coûteux que de resérialiser la liste à chaque image.
fn cle() -> String {
    avec_etat(|e| {
        let (examines, compares, phase) = e.avancement.as_ref().map_or((0, 0, 0), |a| {
            (
                a.examines.load(Ordering::Relaxed),
                a.compares.load(Ordering::Relaxed),
                a.phase.load(Ordering::Relaxed),
            )
        });
        format!("{}/{}/{examines}/{compares}/{phase}/{}", e.liste, e.travail, e.message)
    })
}

fn etat_json() -> String {
    avec_etat(|e| {
        let racine = e.racine.clone().unwrap_or_default();
        let court = |c: &Path| c.strip_prefix(&racine).unwrap_or(c).display().to_string();
        let groupes = e.bilan.as_ref().map_or(&[][..], |b| &b.groupes[..]);
        serde_json::json!({
            "racine": racine.display().to_string(),
            "liste": e.liste,
            "travail": e.avancement.as_ref().map(|a| serde_json::json!({
                "suppression": e.suppression,
                "phase": a.phase.load(Ordering::Relaxed),
                "examines": a.examines.load(Ordering::Relaxed),
                "compares": a.compares.load(Ordering::Relaxed),
                "aComparer": a.a_comparer.load(Ordering::Relaxed),
            })),
            "message": e.message,
            "total": groupes.len(),
            "gain": groupes.iter().map(|g| g.taille * (g.fichiers.len() as u64 - 1)).sum::<u64>(),
            "groupes": groupes.iter().take(GROUPES_MONTRES).map(|g| serde_json::json!({
                "taille": g.taille,
                "nombre": g.fichiers.len(),
                "fichiers": g.fichiers.iter().take(FICHIERS_MONTRES).map(|f| court(&f.chemin)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
        .to_string()
    })
}

fn push_state() {
    let cle = cle();
    let change = DERNIERE_CLE.with(|d| {
        let change = *d.borrow() != cle;
        *d.borrow_mut() = cle;
        change
    });
    let rafale = RAFALE.with(|r| {
        let n = r.get();
        r.set(n.saturating_sub(1));
        n > 0
    });
    if change || rafale {
        cef_popup::execute_js(&SLOT, &format!("if (window.setState) window.setState({})", etat_json()));
    }
}

pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
    }
}

pub fn render_if_visible(tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::render_if_visible(
        &SLOT,
        tint_rgba,
        cef_popup::rayon_d_applet(),
        cef_popup::PopupPalette::Window { accent_rgb, dark_mode },
    );
}

pub fn debug_dump_backbuffer(path: &Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut cadre = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut cadre) }.is_ok() {
            let rect = [cadre.left, cadre.top, cadre.right - cadre.left, cadre.bottom - cadre.top];
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            return LRESULT(code_pour_point(rect, (x, y)) as isize);
        }
    }
    if msg == WM_CLOSE {
        cef_popup::cacher_fenetre(hwnd);
        return LRESULT(0);
    }
    if let Some(resultat) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return resultat;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Les huit bords et coins, sinon le client.
fn code_pour_point(rect: [i32; 4], (x, y): (i32, i32)) -> u32 {
    const BORD: i32 = 12;
    let [gauche, haut, largeur, hauteur] = rect;
    let (a_gauche, a_droite) = (x < gauche + BORD, x >= gauche + largeur - BORD);
    let (en_haut, en_bas) = (y < haut + BORD, y >= haut + hauteur - BORD);
    match (a_gauche, a_droite, en_haut, en_bas) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../../assets/popups/doublons.html");

    #[test]
    fn la_selection_se_lit_entiere_ou_pas_du_tout() {
        assert_eq!(lire_selection("0.1,2.0"), Some(vec![(0, 1), (2, 0)]));
        assert_eq!(lire_selection("0.1,x"), None);
        assert_eq!(lire_selection(""), None);
    }

    #[test]
    fn un_partage_reseau_n_a_pas_de_corbeille() {
        assert_eq!(racine_de_lecteur(Path::new("d:\\photos\\a.jpg")).as_deref(), Some("d:\\"));
        assert_eq!(racine_de_lecteur(Path::new("\\\\serveur\\partage\\a.jpg")), None);
    }

    /// Chaque verbe envoyé par la page est écrit en toutes lettres et traité ici.
    #[test]
    fn la_page_et_le_dispatch_ont_les_memes_verbes() {
        let code = include_str!("cef_doublons.rs").split("#[cfg(test)]").next().unwrap_or_default();
        let envoyes: std::collections::BTreeSet<&str> =
            PAGE.split("go(\"").skip(1).filter_map(|r| r.split('"').next()).collect();
        let traites: std::collections::BTreeSet<&str> = code
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("[\"")?.split('"').next())
            .collect();
        assert_eq!(envoyes, traites);
    }
}
