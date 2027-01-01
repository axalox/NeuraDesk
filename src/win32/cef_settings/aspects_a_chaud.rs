//! Repose en mémoire les couleurs d'un aspect dont les fichiers viennent d'être
//! écrits (voir `crate::aspects::Issue::AChaud`) — sans redémarrer.
//!
//! ⛔ Ni `apply_theme`, ni `apply_famille`, ni `poser_barres` : ils RECALCULENT
//! les couleurs et les réécrivent. Ici on relit les valeurs et on les pose telles
//! quelles, comme le lancement (`app::run`).

use super::*;
use crate::win32::harmonie_barres;

pub(super) fn recharger(refs: &mut SettingsRefs) {
    color::set_mode_clair(config::load_bool_setting(color::CLE_MODE_CLAIR));
    let actif = config::load_bool_setting(WINDOWS_THEME_ACTIVE_KEY);
    WINDOWS_THEME_ACTIVE.with(|a| a.set(actif));
    color::set_accent_du_theme(actif.then(|| famille_par_id(&famille_choisie()).map(|f| accent_de(&f))).flatten());

    let harmonie = config::load_harmonie_barres().map_or(harmonie_barres::Reglages::DEFAUT, |c| harmonie_barres::Reglages::charger(&c));
    harmonie_barres::modifier(|r| *r = harmonie);

    with_data(|d| {
        if let Some(base) = config::load_theme_base_color() {
            d.theme_base_color = base;
        }
        d.theme_force_saturation = config::load_theme_force_saturation().unwrap_or(color::FORCE_NEUTRE).clamp(0.0, color::FORCE_SATURATION_MAX);
        d.theme_force_luminosite = config::load_theme_force_luminosite().unwrap_or(color::FORCE_NEUTRE);
        // Les curseurs recaptureront les bases depuis ce qui est posé.
        d.theme_bases.clear();
    });

    for (window, target) in accents_du_panneau(refs) {
        if let Some((fond, icone)) = config::load_window_accent(window) {
            target.background = fond;
            target.icon_bg = icone;
        }
        target.palette = config::load_window_palette_accent(window);
    }
    menu::recharger_menu_colors();
    let popup = config::load_window_accent("popup").map_or_else(
        || {
            let [r, g, b, _] = crate::win32::theme::detect_accent_color();
            [r, g, b]
        },
        |(couleur, _)| couleur,
    );
    menu::set_menu_accent_rgb(popup);

    refs.dock.set_bar_colors(config::load_bar_colors().unwrap_or([None; 4]));
    refs.dock.set_separator_color(config::load_separator_color());
    refs.dock.set_running_dot_color(config::load_running_dot_color());
    if let Some(contenu) = config::load_ombre_centre_haut() {
        let centre = crate::win32::centre_haut::ReglagesCentre::charger(&contenu);
        crate::win32::centre_haut::modifier(|r| *r = centre);
    }
    if let Some(teinte) = config::load_bar_tint() {
        *refs.bar_tint = teinte;
    }
    *refs.topbar_text_color = config::load_topbar_text_color().unwrap_or([1.0, 1.0, 1.0]);
    *refs.auto_color_scheme = config::load_auto_color_scheme();
}
