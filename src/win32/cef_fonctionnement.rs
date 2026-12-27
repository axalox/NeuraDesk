//! LE PANNEAU « FONCTIONNEMENT » — la page `assets/popups/fonctionnement.html`.
//!
//! DEMANDE (2026-12-27) : un document qui explique en détail le fonctionnement de NeuraDesk,
//! lisible dans un dash ouvert par le clic droit sur le logo, entrée « Fonctionnement ».
//!
//! Même famille que `cef_aide` : un panneau de la zone libre dont le texte vit dans la page.
//! L'Aide dit comment FAIRE ; ce panneau dit comment ça MARCHE. Il emprunte sa place, sa
//! teinte et son accent (voir `app::run`), pour n'ajouter aucun réglage.

use std::cell::{Cell, RefCell};

use serde_json::json;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Posé par le menu du logo, pris par `app::run`, seul à savoir où poser un panneau.
    static DEMANDE: Cell<bool> = const { Cell::new(false) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefFonctionnementWindow"),
    window_title: w!("NeuraDesk — Fonctionnement"),
    html_file: "fonctionnement.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

pub fn demander() {
    DEMANDE.with(|d| d.set(true));
}

pub fn take_demande() -> bool {
    DEMANDE.with(|d| d.replace(false))
}

/// Les mêmes voisins que l'Aide, plus l'Aide elle-même.
fn masquer_les_voisins() {
    crate::win32::cef_aide::hide_if_visible();
    crate::win32::cef_dash::hide_if_visible();
    crate::win32::cef_settings::hide_if_visible();
    crate::win32::cef_notes::hide_if_visible();
    crate::win32::cef_image_editor::hide_if_visible();
    crate::win32::cef_calendar_applet::hide_if_visible();
    crate::win32::cef_clipboard::hide_if_visible();
    crate::win32::cef_surveillance::hide_if_visible();
    crate::win32::cef_scanner::hide_if_visible();
    crate::win32::cef_shaders::hide_if_visible();
    crate::win32::cef_lueurs::hide_if_visible();
    crate::win32::cef_textures::hide_if_visible();
    crate::win32::cef_moniteur::hide_if_visible();
    crate::win32::cef_ssh::hide_if_visible();
    crate::win32::cef_terminal::hide_if_visible();
    crate::win32::cef_minuteur::hide_if_visible();
    crate::win32::cef_calculatrice::hide_if_visible();
    crate::win32::cef_recherche::hide_if_visible();
    crate::win32::cef_automatisations::hide_if_visible();
    crate::win32::cef_meteo::hide_if_visible();
    crate::win32::bandeau::hide_if_visible();
    crate::win32::cef_ftp::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("aide")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
}

/// Ouvre sans jamais refermer : l'entrée du menu ne doit pas faire disparaître ce qu'on lit.
pub fn ouvrir(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    if !cef_popup::is_visible(&SLOT) {
        toggle(rect, gfx, content_scale);
    }
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        match action.as_str() {
            "fonctionnement/close" => cef_popup::fermer_par_geste(&SLOT),
            "fonctionnement/aide" => crate::win32::cef_aide::demander(""),
            // La page n'était pas prête à la première poussée : on repousse.
            "fonctionnement/ready" => PAYLOAD.with(|c| *c.borrow_mut() = None),
            _ => crate::diag!("[fonctionnement] action inconnue : {action:?}"),
        }
    }
}

pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
    }
}

fn push_state() {
    let texte = json!({ "contentScale": CONTENT_SCALE.with(Cell::get) }).to_string();
    let inchange = PAYLOAD.with(|p| {
        let mut p = p.borrow_mut();
        let inchange = p.as_deref() == Some(texte.as_str());
        *p = Some(texte.clone());
        inchange
    });
    if !inchange {
        cef_popup::execute_js(&SLOT, &format!("if (window.setState) window.setState({texte})"));
    }
}

pub fn hide_if_focus_elsewhere() {
    cef_popup::hide_if_focus_elsewhere(&SLOT);
}

pub fn hide_if_visible() {
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, 0.0, cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    const PAGES: [&str; 2] = [
        include_str!("../../assets/popups/fonctionnement.html"),
        include_str!("../../assets/popups/fonctionnement.en.html"),
    ];
    const MENU: &str = include_str!("../../assets/popups/context.html");

    #[test]
    fn les_pages_et_rust_parlent_le_meme_langage() {
        for page in PAGES {
            assert!(page.contains("window.setState"));
            for verbe in ["close", "aide", "ready"] {
                assert!(page.contains(&format!("go('{verbe}')")), "la page n'émet pas {verbe}");
            }
        }
    }

    #[test]
    fn chaque_entree_du_sommaire_vise_un_titre() {
        for page in PAGES {
            let cibles: Vec<&str> = page.split("data-vers=\"").skip(1).filter_map(|m| m.split('"').next()).collect();
            assert!(cibles.len() >= 10);
            for cible in cibles {
                assert!(page.contains(&format!("<h2 id=\"{cible}\"")), "titre absent : {cible}");
            }
        }
    }

    #[test]
    fn chaque_image_citee_existe() {
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/popups");
        for page in PAGES {
            for image in page.split("src=\"").skip(1).filter_map(|m| m.split('"').next()) {
                assert!(dossier.join(image).is_file(), "fichier absent : {image}");
            }
        }
    }

    /// Le menu du logo a autant de boutons que la fenêtre en prévoit, dont le nôtre.
    #[test]
    fn le_menu_du_logo_compte_le_bouton() {
        assert!(MENU.contains("neuradesk://app/fonctionnement"));
        let boutons = MENU.matches("<button onclick=\"location.href='neuradesk://app/").count();
        assert_eq!(boutons, crate::win32::cef_context::COLLAPSED_BUTTON_COUNT);
    }
}
