//! **LA FENÊTRE « ÉTAGÈRE DE FICHIERS »** — on y dépose des fichiers et des dossiers depuis l'Explorateur, on les ressort
//! par un glisser. Le modèle est dans `win32::etagere`, la réception dans `win32::depot_fichiers`, la sortie dans
//! `win32::glisser_fichier`.
//!
//! ⚠️ Une FENÊTRE, pas un panneau : un panneau se ferme dès qu'on clique dans l'Explorateur, donc avant le dépôt. Elle
//! reste au premier plan d'office (punaise), sinon l'Explorateur la recouvrirait.
//!
//! ⛔ **LA PAGE N'ENVOIE JAMAIS DE CHEMIN**, seulement des numéros. ⛔ Aucun verbe ne copie, n'ouvre ni ne supprime un
//! fichier. Sortir un élément le LAISSE sur l'étagère, et la cible ne reçoit que « copie » ou « raccourci » : pour
//! déplacer, il faut passer par l'Explorateur (« Afficher »).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowLongW, GetWindowRect, PostMessageW, SetWindowPos, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, GWL_EXSTYLE, WM_CLOSE, WM_LBUTTONUP, WM_NCHITTEST, WS_EX_TOPMOST,
};

use crate::gfx::device::GfxDevice;
use crate::win32::conversion_ffmpeg;
use crate::win32::conversion_fichiers;
use crate::win32::envoi_telephone;
use crate::win32::secousse;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::depot_fichiers::{self, Zone};
use crate::win32::etagere::{self, Bilan, Etagere, Etat};
use crate::win32::glisser_fichier;

const PREMIER_PLAN: &str = "etagere_premier_plan";

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskEtagereWindow"),
    window_title: w!("NeuraDesk — Étagère de fichiers"),
    html_file: "etagere.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: true,
};

/// En unités de page ; une unité vaut trois pixels physiques (zoom des fenêtres).
const LARGEUR: i32 = 300;
const HAUTEUR: i32 = 340;
const PX_PAR_UNITE: i32 = 3;
const PART_ECRAN: i32 = 85;
/// L'écart au bord droit de l'écran, en pixels physiques.
const MARGE: i32 = 24;
/// La relecture des états tant que la fenêtre est visible.
const PERIODE_EXAMEN: Duration = Duration::from_secs(3);

struct Contenu {
    etagere: Etagere,
    /// `false` : le fichier enregistré n'a pas pu être lu ni mis de côté, on ne l'écrase pas.
    enregistrable: bool,
}

/// Ce que la page affiche en plus de la liste ; tout écart la fait repeindre.
#[derive(Clone, Copy, Default, PartialEq)]
struct Affiche {
    revision: u64,
    survol: bool,
    epingle: bool,
    /// Installé en cours de route, le bouton « Installer FFmpeg » doit disparaître.
    ffmpeg: bool,
}

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENU: RefCell<Option<Contenu>> = const { RefCell::new(None) };
    static MESSAGE: RefCell<String> = const { RefCell::new(String::new()) };
    static AFFICHE: Cell<Option<Affiche>> = const { Cell::new(None) };
    /// Quelques images à pousser sans condition après l'ouverture (la page charge encore).
    static RAFALE: Cell<u32> = const { Cell::new(0) };
    static DERNIER_EXAMEN: Cell<Option<Instant>> = const { Cell::new(None) };
    static EPINGLE: Cell<Option<bool>> = const { Cell::new(None) };
    static ADMINISTRATEUR: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Change dès que la page doit être repeinte — le fil d'examen y touche aussi.
static REVISION: AtomicU64 = AtomicU64::new(0);
static ETATS: Mutex<Option<HashMap<PathBuf, Etat>>> = Mutex::new(None);
static EXAMEN_EN_COURS: AtomicBool = AtomicBool::new(false);

fn changer() {
    REVISION.fetch_add(1, Ordering::Relaxed);
}

fn avec_etats<R>(f: impl FnOnce(&mut HashMap<PathBuf, Etat>) -> R) -> R {
    f(ETATS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new))
}

fn dire(message: impl Into<String>) {
    MESSAGE.with(|m| *m.borrow_mut() = message.into());
    changer();
}

// ───────────────────────────── la liste ─────────────────────────────

fn lire() -> Etagere {
    let (etagere, echec) = CONTENU.with(|c| {
        let mut c = c.borrow_mut();
        let mut echec = None;
        let contenu = c.get_or_insert_with(|| match etagere::charger() {
            Ok(etagere) => Contenu { etagere, enregistrable: true },
            Err(raison) => {
                echec = Some(raison);
                Contenu { etagere: Etagere::default(), enregistrable: false }
            }
        });
        (contenu.etagere.clone(), echec)
    });
    if let Some(raison) = echec {
        crate::diag!("[etagere] lecture impossible : {raison}");
        dire("L'étagère enregistrée est illisible : les changements ne seront pas gardés");
    }
    etagere
}

/// Remplace la liste et l'enregistre. Rend `false` si elle n'a pas pu l'être (un message le dit).
fn remplacer(nouvelle: Etagere) -> bool {
    let enregistrable = CONTENU.with(|c| {
        let mut c = c.borrow_mut();
        let enregistrable = c.as_ref().is_none_or(|c| c.enregistrable);
        *c = Some(Contenu { etagere: nouvelle.clone(), enregistrable });
        enregistrable
    });
    DERNIER_EXAMEN.with(|d| d.set(None));
    changer();
    if enregistrable && etagere::enregistrer(&nouvelle) {
        return true;
    }
    dire("L'étagère n'a pas pu être enregistrée : elle sera perdue à la fermeture de NeuraDesk");
    false
}

fn message_d_ajout(bilan: Bilan) -> String {
    match bilan {
        Bilan { refuses: refuses @ 1.., ajoutes, .. } => format!("{ajoutes} ajoutés, {refuses} refusés : étagère pleine ou chemin inutilisable"),
        Bilan { ajoutes: 0, .. } => "Déjà sur l'étagère".to_string(),
        Bilan { ajoutes: 1, .. } => "1 élément ajouté".to_string(),
        Bilan { ajoutes, .. } => format!("{ajoutes} éléments ajoutés"),
    }
}

/// Suit la conversion en cours, et range le fichier créé sur l'étagère.
fn suivre_la_conversion() {
    thread_local! {
        static VUE: std::cell::RefCell<Option<conversion_fichiers::EnCours>> = const { std::cell::RefCell::new(None) };
    }
    let en_cours = conversion_fichiers::en_cours();
    if VUE.with(|v| *v.borrow() != en_cours) {
        VUE.with(|v| *v.borrow_mut() = en_cours);
        changer();
    }
    match conversion_fichiers::prendre_resultat() {
        Some(Ok(cree)) => {
            let nom = cree.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (nouvelle, _) = lire().avec(&[cree]);
            if remplacer(nouvelle) {
                dire(format!("Fichier créé : {nom}"));
            }
        }
        Some(Err(raison)) => dire(raison),
        None => {}
    }
}

/// La page doit montrer le partage qui commence, finit, compte un envoi ou perd une minute.
fn suivre_le_partage() {
    thread_local! {
        static VU: std::cell::RefCell<Option<(String, u32, u64)>> = const { std::cell::RefCell::new(None) };
    }
    let maintenant = envoi_telephone::actif().map(|p| (p.url.clone(), p.envois(), p.minutes()));
    if VU.with(|v| *v.borrow() != maintenant) {
        VU.with(|v| *v.borrow_mut() = maintenant);
        changer();
    }
}

/// Range ce qui a été déposé. À CHAQUE tour de boucle, fenêtre cachée comprise : la barre reçoit aussi.
pub fn recevoir(gfx: &GfxDevice) {
    suivre_la_conversion();
    suivre_le_partage();
    for depot in depot_fichiers::prendre() {
        let (nouvelle, bilan) = lire().avec(&depot.chemins);
        crate::diag!("[etagere] dépôt {:?} : {bilan:?}", depot.zone);
        if bilan.ajoutes == 0 || remplacer(nouvelle) {
            dire(message_d_ajout(bilan));
        }
        // Déposé sur l'icône : montrer où c'est allé.
        if depot.zone == Zone::Icone && !cef_popup::is_visible(&SLOT) {
            toggle(gfx);
        }
    }
}

// ───────────────────────────── l'état des fichiers ─────────────────────────────

/// Relit les états sur un fil : un partage réseau absent bloque plusieurs secondes. Un seul examen à la fois.
fn examiner_si_besoin() {
    let echu = DERNIER_EXAMEN.with(|d| d.get().is_none_or(|t| t.elapsed() >= PERIODE_EXAMEN));
    if !echu || EXAMEN_EN_COURS.swap(true, Ordering::SeqCst) {
        return;
    }
    DERNIER_EXAMEN.with(|d| d.set(Some(Instant::now())));
    let chemins: Vec<PathBuf> = lire().elements().iter().map(|e| e.chemin.clone()).collect();
    std::thread::spawn(move || {
        avec_etats(|etats| etats.retain(|chemin, _| chemins.contains(chemin)));
        for chemin in chemins {
            let etat = etagere::examiner(&chemin);
            if avec_etats(|etats| etats.insert(chemin, etat)) != Some(etat) {
                changer();
            }
        }
        EXAMEN_EN_COURS.store(false, Ordering::SeqCst);
    });
}

/// `(nom pour la page, est un dossier)`
fn etat_pour_la_page(etat: Option<Etat>) -> (&'static str, bool) {
    match etat {
        None => ("inconnu", false),
        Some(Etat::Present { dossier, en_ligne: false }) => ("present", dossier),
        Some(Etat::Present { dossier, en_ligne: true }) => ("en-ligne", dossier),
        Some(Etat::Disparu) => ("disparu", false),
        Some(Etat::Injoignable) => ("injoignable", false),
    }
}

fn est_absent(chemin: &PathBuf) -> bool {
    matches!(avec_etats(|e| e.get(chemin).copied()), Some(Etat::Disparu | Etat::Injoignable))
}

// ───────────────────────────── la fenêtre ─────────────────────────────

pub fn recaler_si_il_ne_tient_plus() {
    cef_popup::recaler_si_il_ne_tient_plus(&SLOT);
}

fn taille(largeur_ecran: i32, hauteur_ecran: i32) -> [i32; 2] {
    let plafond = |cote: i32| (cote * PART_ECRAN / 100) / PX_PAR_UNITE;
    [LARGEUR.min(plafond(largeur_ecran)) * PX_PAR_UNITE, HAUTEUR.min(plafond(hauteur_ecran)) * PX_PAR_UNITE]
}

/// Au bord droit de l'écran du curseur : au centre, elle couvrirait l'Explorateur d'où viennent les fichiers.
fn rectangle() -> [i32; 4] {
    let mut curseur = POINT::default();
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY : les deux structures vivent pendant les appels.
    unsafe {
        let _ = GetCursorPos(&mut curseur);
        let _ = GetMonitorInfoW(MonitorFromPoint(curseur, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    let r = info.rcWork;
    let [l, h] = cef_popup::taille_aux_textes(r.right - r.left, r.bottom - r.top, taille);
    [(r.right - l - MARGE).max(r.left), r.top + ((r.bottom - r.top - h) / 2).max(0), l, h]
}

/// Ouvre ou referme la fenêtre.
pub fn toggle(gfx: &GfxDevice) {
    if !cef_popup::basculer_ou_cacher_si_ouvert(&SLOT) {
        montrer(gfx);
    }
}

/// Pendant un glisser secoué : ouvre sans jamais refermer, ni prendre le focus, et passe devant la fenêtre
/// d'où vient le fichier.
pub fn ouvrir(gfx: &GfxDevice) {
    if !cef_popup::is_visible(&SLOT) {
        cef_popup::set_ouverture_sans_focus(true);
        montrer(gfx);
    }
    if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
        // Sans épingle, `appliquer_le_premier_plan` retire ensuite « toujours devant » : elle reste au-dessus.
        // SAFETY : fenêtre à nous, sur son fil.
        let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

fn montrer(gfx: &GfxDevice) {
    let rect = rectangle();
    ADMINISTRATEUR.with(|a| a.set(crate::win32::app_identity::process_is_elevated(std::process::id())));
    cef_popup::regler_zoom_textes(&SLOT, crate::win32::taille_panneaux::global(crate::win32::taille_panneaux::TEXTES), rect);
    cef_popup::montrer_fenetre(&SLOT, &SPEC, rect, gfx);
    if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
        depot_fichiers::inscrire(hwnd, Zone::Fenetre);
    }
    DERNIER_EXAMEN.with(|d| d.set(None));
    RAFALE.with(|r| r.set(6));
}

/// Lu UNE fois sur le disque : `refresh_if_visible` le demande à chaque image.
fn premier_plan() -> bool {
    EPINGLE.with(|e| {
        let actif = e.get().unwrap_or_else(|| crate::config::load_bool_setting_or(PREMIER_PLAN, true));
        e.set(Some(actif));
        actif
    })
}

fn basculer_le_premier_plan() {
    let actif = !premier_plan();
    EPINGLE.with(|e| e.set(Some(actif)));
    crate::config::save_bool_setting(PREMIER_PLAN, actif);
}

fn appliquer_le_premier_plan() {
    let Some(hwnd) = cef_popup::hwnd(&SLOT) else { return };
    let voulu = premier_plan();
    // ⛔ Seulement s'il y a un écart : reposer `HWND_TOPMOST` à chaque image ferait repasser l'étagère devant les menus.
    if (unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0) == voulu {
        return;
    }
    let rang = if voulu { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY : fenêtre à nous, sur son fil ; aucun emprunt de cellule n'est tenu ici.
    unsafe {
        let _ = SetWindowPos(hwnd, Some(rang), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn etat_json(affiche: Affiche) -> String {
    let elements: Vec<_> = lire()
        .elements()
        .iter()
        .map(|e| {
            let (etat, dossier) = etat_pour_la_page(avec_etats(|etats| etats.get(&e.chemin).copied()));
            // Une racine (`D:\`) n'a pas de nom : son chemin en tient lieu.
            let nom = e.chemin.file_name().map_or_else(|| e.chemin.display().to_string(), |n| n.to_string_lossy().into_owned());
            let formats = if dossier { Vec::new() } else { conversion_fichiers::formats(&e.chemin) };
            serde_json::json!({ "id": e.id, "nom": nom, "chemin": e.chemin.display().to_string(), "etat": etat, "dossier": dossier, "formats": formats, "installerFfmpeg": !dossier && conversion_fichiers::proposer_ffmpeg(&e.chemin) })
        })
        .collect();
    serde_json::json!({
        "elements": elements,
        "message": MESSAGE.with(|m| m.borrow().clone()),
        "conversion": conversion_fichiers::en_cours().map(|c| serde_json::json!({ "nom": c.nom, "pourcent": c.pourcent })),
        "partage": envoi_telephone::actif().map(|p| serde_json::json!({ "nom": p.nom, "url": p.url, "svg": p.svg, "envois": p.envois(), "minutes": p.minutes() })),
        "survol": affiche.survol,
        "secouer": secousse::actif(),
        "epingle": affiche.epingle,
        "administrateur": ADMINISTRATEUR.with(Cell::get) == Some(true),
    })
    .to_string()
}

pub fn refresh_if_visible() {
    if !cef_popup::is_visible(&SLOT) {
        return;
    }
    appliquer_le_premier_plan();
    examiner_si_besoin();
    let affiche = Affiche {
        revision: REVISION.load(Ordering::Relaxed),
        survol: depot_fichiers::survol() == Some(Zone::Fenetre),
        epingle: premier_plan(),
        ffmpeg: conversion_ffmpeg::chemin().is_some(),
    };
    let rafale = RAFALE.with(|r| r.replace(r.get().saturating_sub(1))) > 0;
    if rafale || AFFICHE.with(Cell::get) != Some(affiche) {
        cef_popup::execute_js(&SLOT, &format!("if (window.setState) window.setState({})", etat_json(affiche)));
        AFFICHE.with(|a| a.set(Some(affiche)));
    }
}

pub fn render_if_visible(tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

// ───────────────────────────── les gestes ─────────────────────────────

/// Le glisser vers une autre application. Boucle modale : aucun emprunt tenu ici.
fn sortir(chemins: Vec<PathBuf>) {
    let demandes = chemins.len();
    let presents: Vec<PathBuf> = chemins.into_iter().filter(|c| !est_absent(c)).collect();
    if presents.is_empty() {
        dire("Rien à glisser : les fichiers sont introuvables");
    } else {
        if presents.len() < demandes {
            dire("Les fichiers introuvables ont été laissés de côté");
        }
        if let Err(raison) = depot_fichiers::pendant_une_sortie(|| glisser_fichier::glisser_chemins(&presents)) {
            crate::diag!("[etagere] glisser impossible : {raison}");
            dire("Le glisser a échoué : un des fichiers est introuvable ou inaccessible");
        }
    }
    // La boucle du glisser a gardé le relâchement : le rendre à la page.
    if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
        // SAFETY : message posté à une fenêtre à nous.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), LPARAM(-1)) };
    }
}

fn chemin_de(id: &str) -> Option<PathBuf> {
    lire().chemin(id.parse().ok()?).map(PathBuf::from)
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("etagere/") else { continue };
        match reste.split('/').collect::<Vec<_>>().as_slice() {
            ["ready"] => RAFALE.with(|r| r.set(3)),
            ["deplacer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::deplacer_par_le_systeme(hwnd, "etagere");
                }
            }
            ["fermer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::cacher_fenetre(hwnd);
                }
            }
            ["epingler"] => basculer_le_premier_plan(),
            ["secouer"] => {
                secousse::basculer();
                changer();
            }
            ["glisser", id] => {
                if let Some(chemin) = chemin_de(id) {
                    sortir(vec![chemin]);
                }
            }
            ["glisser-tout"] => sortir(lire().elements().iter().map(|e| e.chemin.clone()).collect()),
            ["montrer", id] => {
                if let Some(chemin) = chemin_de(id) {
                    crate::win32::everything::ouvrir_l_emplacement(&chemin);
                }
            }
            ["retirer", id] => {
                if let Ok(id) = id.parse() {
                    // Retiré de l'étagère : il n'est plus proposé au téléphone non plus.
                    if envoi_telephone::actif().is_some_and(|p| lire().chemin(id) == Some(p.chemin.as_path())) {
                        envoi_telephone::arreter();
                    }
                    if remplacer(lire().sans(id)) {
                        dire("");
                    }
                }
            }
            ["convertir", id, format] => {
                if let Some(chemin) = chemin_de(id) {
                    if conversion_fichiers::lancer(chemin, format.to_string()) {
                        dire("");
                    } else {
                        dire("Une conversion est déjà en cours");
                    }
                }
            }

            ["annuler-conversion"] => conversion_fichiers::annuler(),
            // Sans winget, l'aide dit comment l'installer à la main.
            ["installer-ffmpeg"] => match crate::win32::capteurs_cpu::lancer_winget("install --id Gyan.FFmpeg --exact") {
                Ok(()) => dire("Installation de FFmpeg lancée dans une fenêtre"),
                Err(e) => {
                    crate::diag!("[etagere] {e}");
                    crate::win32::cef_aide::demander("ffmpeg");
                }
            },
            ["telephone", id] => {
                if let Some(chemin) = chemin_de(id) {
                    match envoi_telephone::demarrer(&chemin) {
                        Ok(()) => dire(""),
                        Err(raison) => dire(raison),
                    }
                }
            }
            ["arreter-partage"] => envoi_telephone::arreter(),

            ["vider"] => {
                envoi_telephone::arreter();
                if remplacer(lire().videe()) {
                    dire("Étagère vidée : vos fichiers n'ont pas bougé");
                }
            }
            _ => crate::diag!("[etagere] action inconnue : {action:?}"),
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut cadre = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut cadre) }.is_ok() {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            return LRESULT(code_pour_point(cadre, (x, y)) as isize);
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

/// Les huit bords et coins redimensionnent, le reste est à la page.
fn code_pour_point(cadre: RECT, (x, y): (i32, i32)) -> u32 {
    const BORD: i32 = 12;
    let (gauche, droite) = (x < cadre.left + BORD, x >= cadre.right - BORD);
    let (haut, bas) = (y < cadre.top + BORD, y >= cadre.bottom - BORD);
    match (gauche, droite, haut, bas) {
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

    const PAGE: &str = include_str!("../../assets/popups/etagere.html");

    /// Le code de production seul : les tests citent eux-mêmes des noms interdits.
    fn code(source: &'static str) -> &'static str {
        source.split("#[cfg(test)]").next().unwrap_or_default()
    }

    /// Chaque verbe envoyé par la page est écrit en toutes lettres et traité ici.
    #[test]
    fn la_page_et_le_dispatch_ont_les_memes_verbes() {
        let envoyes: std::collections::BTreeSet<&str> = PAGE.split("go(\"").skip(1).filter_map(|r| r.split('"').next()).collect();
        let traites: std::collections::BTreeSet<&str> =
            code(include_str!("cef_etagere.rs")).lines().map(str::trim).filter_map(|l| l.strip_prefix("[\"")?.split('"').next()).collect();
        assert_eq!(envoyes, traites);
    }

    /// Rien, dans les trois modules de l'étagère, ne sait modifier un fichier de l'utilisateur. Le seul `rename` met de
    /// côté SA propre liste illisible.
    #[test]
    fn aucun_module_de_l_etagere_ne_touche_aux_fichiers() {
        let modules = [include_str!("cef_etagere.rs"), include_str!("etagere.rs"), include_str!("depot_fichiers.rs")];
        for interdit in ["remove_file", "remove_dir", "fs::copy", "fs::write", "File::open", "corbeille", "SHFileOperation"] {
            assert!(modules.iter().all(|m| !code(m).contains(interdit)), "{interdit}");
        }
        assert_eq!(modules.iter().map(|m| code(m).matches("fs::rename").count()).sum::<usize>(), 1);
    }

    #[test]
    fn le_message_dit_ce_qui_a_ete_fait() {
        assert_eq!(message_d_ajout(Bilan { ajoutes: 1, deja_la: 2, refuses: 0 }), "1 élément ajouté");
        assert_eq!(message_d_ajout(Bilan { ajoutes: 0, deja_la: 2, refuses: 0 }), "Déjà sur l'étagère");
        assert!(message_d_ajout(Bilan { ajoutes: 3, deja_la: 0, refuses: 1 }).starts_with("3 ajoutés, 1 refusés"));
    }

    #[test]
    fn la_fenetre_tient_sur_l_ecran() {
        for (l, h) in [(1366, 768), (1920, 1080), (3840, 2160)] {
            let [fl, fh] = taille(l, h);
            assert!(fl > 0 && fh > 0 && fl < l && fh < h, "{l}x{h}");
        }
    }
}
