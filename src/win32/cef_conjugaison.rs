//! La fenêtre « Conjugaison » : un verbe saisi, tous ses temps (`win32::conjugaison`).
//!
//! La sœur de `cef_maths` (`fenetre: true`) : sans `render_if_visible`, elle serait invisible.

use std::cell::{Cell, RefCell};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetSystemMetrics, GetWindowRect, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE, WM_NCHITTEST,
};

use crate::gfx::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec, PART_ECRAN};
use crate::win32::conjugaison::{self, Conjugaison};

const LARGEUR: i32 = 640;
const HAUTEUR: i32 = 720;
const PX_PAR_UNITE: i32 = 3;
const SUGGESTIONS: usize = 12;

#[derive(Default, Clone)]
struct Recherche {
    saisie: String,
    /// Le verbe affiché.
    verbe: Option<String>,
    inconnu: bool,
}

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static RECHERCHE: RefCell<Recherche> = RefCell::new(Recherche::default());
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    static RAFALE: Cell<u32> = const { Cell::new(0) };
    /// Le choix des temps est à l'écran.
    static CHOIX: Cell<bool> = const { Cell::new(false) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskConjugaisonWindow"),
    window_title: w!("NeuraDesk — Conjugaison"),
    html_file: "conjugaison.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: true,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

pub fn recaler_si_il_ne_tient_plus() {
    cef_popup::recaler_si_il_ne_tient_plus(&SLOT);
}

fn taille(largeur_ecran: i32, hauteur_ecran: i32) -> [i32; 2] {
    let borne = |voulu: i32, ecran: i32| (voulu * PX_PAR_UNITE).min(ecran * PART_ECRAN / 100);
    [borne(LARGEUR, largeur_ecran), borne(HAUTEUR, hauteur_ecran)]
}

pub fn rect_pour_ecran_primaire() -> [i32; 4] {
    // SAFETY : lecture de métriques, sans pointeur.
    let (largeur, hauteur) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let [l, h] = cef_popup::taille_aux_textes(largeur, hauteur, taille);
    [((largeur - l) / 2).max(0), ((hauteur - h) / 2).max(0), l, h]
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice) {
    if cef_popup::basculer_ou_cacher_si_ouvert(&SLOT) {
        return;
    }
    crate::diag!("[conjugaison] ouverture : rect {rect:?}");
    CHOIX.with(|c| c.set(false));
    PAYLOAD.with(|p| *p.borrow_mut() = None);
    cef_popup::regler_zoom_textes(&SLOT, crate::win32::taille_panneaux::global(crate::win32::taille_panneaux::TEXTES), rect);
    cef_popup::montrer_fenetre(&SLOT, &SPEC, rect, gfx);
    RAFALE.with(|r| r.set(6));
    push_state();
}

/// Le clic droit sur l'icône : la fenêtre, ouverte sur le choix des temps.
pub fn ouvrir_les_temps(rect: [i32; 4], gfx: &GfxDevice) {
    if !cef_popup::is_visible(&SLOT) {
        toggle(rect, gfx);
    }
    CHOIX.with(|c| c.set(true));
    push_state();
}

pub fn render_if_visible(tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

fn cle(mode: &str, temps: &str) -> String {
    format!("{mode}/{temps}")
}

/// Affiche ou masque le temps de rang `rang` (tous modes à la suite).
fn basculer(masques: &[String], rang: usize) -> Vec<String> {
    let Some(voulu) = conjugaison::TEMPS.iter().flat_map(|(m, t)| t.iter().map(move |t| cle(m, t))).nth(rang) else {
        return masques.to_vec();
    };
    if masques.contains(&voulu) {
        masques.iter().filter(|m| **m != voulu).cloned().collect()
    } else {
        masques.iter().cloned().chain([voulu]).collect()
    }
}

fn choix_json(masques: &[String]) -> Vec<serde_json::Value> {
    let mut rang = 0;
    conjugaison::TEMPS
        .iter()
        .map(|(mode, noms)| {
            let temps: Vec<serde_json::Value> = noms
                .iter()
                .map(|nom| {
                    let t = serde_json::json!({ "nom": nom, "rang": rang, "visible": !masques.contains(&cle(mode, nom)) });
                    rang += 1;
                    t
                })
                .collect();
            serde_json::json!({ "nom": mode, "temps": temps })
        })
        .collect()
}

fn en_json(c: &Conjugaison, masques: &[String]) -> serde_json::Value {
    let modes: Vec<serde_json::Value> = c
        .modes
        .iter()
        .filter_map(|m| {
            let temps: Vec<serde_json::Value> = m
                .temps
                .iter()
                .filter(|t| !masques.contains(&cle(m.nom, t.nom)))
                .map(|t| serde_json::json!({ "nom": t.nom, "lignes": t.lignes }))
                .collect();
            (!temps.is_empty()).then(|| serde_json::json!({ "nom": m.nom, "temps": temps }))
        })
        .collect();
    serde_json::json!({ "infinitif": c.infinitif, "auxiliaire": c.auxiliaire, "modes": modes })
}

fn etat_json(recherche: &Recherche, epingle: bool, masques: &[String], choix: bool) -> String {
    let resultat = recherche.verbe.as_deref().and_then(conjugaison::conjuguer);
    serde_json::json!({
        "suggestions": conjugaison::suggestions(&recherche.saisie, SUGGESTIONS),
        "inconnu": recherche.inconnu,
        "resultat": resultat.as_ref().map(|c| en_json(c, masques)),
        "choix": choix.then(|| choix_json(masques)),
        "epingle": epingle,
    })
    .to_string()
}

pub fn push_state() {
    let recherche = RECHERCHE.with(|r| r.borrow().clone());
    let masques = crate::config::load_conjugaison_temps_masques();
    let json = etat_json(&recherche, crate::config::load_conjugaison_premier_plan(), &masques, CHOIX.with(Cell::get));
    let change = PAYLOAD.with(|p| {
        let mut p = p.borrow_mut();
        if p.as_deref() == Some(json.as_str()) {
            false
        } else {
            *p = Some(json.clone());
            true
        }
    });
    if change {
        cef_popup::execute_js(&SLOT, &format!("if (window.setState) window.setState({json})"));
    }
}

/// À appeler à chaque image : la rafale qui suit l'ouverture (la page n'écoute peut-être pas encore).
pub fn refresh_if_visible() {
    if !cef_popup::is_visible(&SLOT) {
        return;
    }
    let restante = RAFALE.with(Cell::get);
    if restante > 0 {
        RAFALE.with(|r| r.set(restante - 1));
        appliquer_le_premier_plan();
        // La page a pu manquer les envois précédents.
        PAYLOAD.with(|p| *p.borrow_mut() = None);
        push_state();
    }
}

fn appliquer_le_premier_plan() {
    let Some(hwnd) = cef_popup::hwnd(&SLOT) else { return };
    let rang = if crate::config::load_conjugaison_premier_plan() { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY : fenêtre à nous, sur son fil.
    unsafe {
        let _ = SetWindowPos(hwnd, Some(rang), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("conjugaison/") else { continue };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["ready"] => {
                PAYLOAD.with(|p| *p.borrow_mut() = None);
                push_state();
            }
            ["deplacer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::deplacer_par_le_systeme(hwnd, "conjugaison");
                }
            }
            ["fermer"] => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::cacher_fenetre(hwnd);
                }
            }
            ["epingler"] => {
                crate::config::save_conjugaison_premier_plan(!crate::config::load_conjugaison_premier_plan());
                appliquer_le_premier_plan();
                push_state();
            }
            ["chercher", saisie @ ..] => {
                RECHERCHE.with(|r| {
                    let mut r = r.borrow_mut();
                    r.saisie = saisie.join("/");
                    r.inconnu = false;
                });
                push_state();
            }
            ["conjuguer", verbe] => {
                let trouve = conjugaison::conjuguer(verbe).is_some();
                CHOIX.with(|c| c.set(false));
                RECHERCHE.with(|r| {
                    *r.borrow_mut() = Recherche {
                        saisie: String::new(),
                        verbe: trouve.then(|| verbe.to_string()),
                        inconnu: !trouve,
                    };
                });
                push_state();
            }
            ["temps"] => {
                CHOIX.with(|c| c.set(!c.get()));
                push_state();
            }
            ["montrer", rang] => {
                if let Ok(rang) = rang.parse() {
                    let masques = crate::config::load_conjugaison_temps_masques();
                    crate::config::save_conjugaison_temps_masques(&basculer(&masques, rang));
                    push_state();
                }
            }
            ["tout"] => {
                crate::config::save_conjugaison_temps_masques(&[]);
                push_state();
            }
            ["copier", forme] => {
                crate::win32::clipboard::write_text(forme);
            }
            _ => crate::diag!("[conjugaison] action inconnue : {action:?}"),
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut cadre = RECT::default();
        // SAFETY : `cadre` vit pendant l'appel.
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
    // SAFETY : messages d'une fenêtre à nous.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Le code de `WM_NCHITTEST` : les huit bords et coins, sinon le client.
fn code_pour_point(rect: [i32; 4], (x, y): (i32, i32)) -> i32 {
    const BORD: i32 = 12;
    let (gauche, haut) = (x < rect[0] + BORD, y < rect[1] + BORD);
    let (droite, bas) = (x >= rect[0] + rect[2] - BORD, y >= rect[1] + rect[3] - BORD);
    match (gauche, droite, haut, bas) {
        (true, _, true, _) => 13,
        (_, true, true, _) => 14,
        (true, _, _, true) => 16,
        (_, true, _, true) => 17,
        (true, _, _, _) => 10,
        (_, true, _, _) => 11,
        (_, _, true, _) => 12,
        (_, _, _, true) => 15,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_verbes_de_la_page_sont_ceux_du_dispatch() {
        let page = include_str!("../../assets/popups/conjugaison.html");
        const CONNUS: [&str; 10] =
            ["ready", "deplacer", "fermer", "epingler", "chercher", "conjuguer", "copier", "temps", "montrer", "tout"];
        let mut vus: Vec<&str> = Vec::new();
        for morceau in page.split("go(\"").skip(1) {
            let verbe = morceau.split(['"', '/']).next().unwrap_or("");
            assert!(CONNUS.contains(&verbe), "verbe inconnu passé à `go` : {verbe:?}");
            vus.push(verbe);
        }
        assert!(CONNUS.iter().all(|v| vus.contains(v)), "{vus:?}");
    }

    #[test]
    fn l_etat_porte_le_verbe_et_les_suggestions() {
        let r = Recherche { saisie: "chant".into(), verbe: Some("être".into()), inconnu: false };
        let json: serde_json::Value = serde_json::from_str(&etat_json(&r, false, &[], false)).expect("JSON");
        assert_eq!(json["resultat"]["infinitif"], "être");
        assert_eq!(json["suggestions"][0], "chanter");
    }

    #[test]
    fn un_temps_masque_disparait_et_revient() {
        // Rang 1 : Indicatif, passé composé.
        let masques = basculer(&[], 1);
        assert_eq!(masques, ["Indicatif/Passé composé"]);
        let r = Recherche { saisie: String::new(), verbe: Some("aimer".into()), inconnu: false };
        let json: serde_json::Value = serde_json::from_str(&etat_json(&r, false, &masques, true)).expect("JSON");
        assert_eq!(json["resultat"]["modes"][0]["temps"][1]["nom"], "Imparfait");
        assert_eq!(json["choix"][0]["temps"][1]["visible"], false);
        assert!(basculer(&masques, 1).is_empty());
        assert_eq!(basculer(&masques, 999), masques);
    }

    #[test]
    fn un_mode_entierement_masque_n_a_plus_de_titre() {
        let c = conjugaison::conjuguer("aimer").expect("aimer");
        let masques = [cle("Conditionnel", "Présent"), cle("Conditionnel", "Passé")];
        let json = en_json(&c, &masques);
        assert!(json["modes"].as_array().expect("modes").iter().all(|m| m["nom"] != "Conditionnel"));
    }

    #[test]
    fn la_fenetre_tient_sur_l_ecran() {
        for (l, h) in [(3840, 2160), (1920, 1080), (1366, 768)] {
            let [largeur, hauteur] = taille(l, h);
            assert!(largeur <= l * PART_ECRAN / 100 && hauteur <= h * PART_ECRAN / 100);
        }
    }
}
