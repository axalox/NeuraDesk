//! Les panneaux d’outils.

use super::*;

/// Clic sur l’icône : moniteur.
pub(super) fn moniteur(c: &Contexte<'_>, moniteur_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // LE MONITEUR SYSTÈME (DEMANDE EXPLICITE, 2026-10-20)
    // — un PANNEAU, comme l'éditeur des textures.
    *moniteur_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_moniteur::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : textures.
pub(super) fn textures(c: &Contexte<'_>, textures_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // L'ÉDITEUR DES TEXTURES (DEMANDE EXPLICITE, 2026-10-15)
    // — un PANNEAU, comme l'éditeur des lueurs.
    *textures_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_textures::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : lueurs.
pub(super) fn lueurs(c: &Contexte<'_>, lueurs_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // L'ÉDITEUR DES LUEURS (DEMANDE EXPLICITE, 2026-10-14)
    // — un PANNEAU, comme l'éditeur de shaders.
    *lueurs_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_lueurs::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : shaders.
pub(super) fn shaders(c: &Contexte<'_>, shaders_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // L'ÉDITEUR DE SHADERS (DEMANDE EXPLICITE, 2026-10-10 :
    // « je voudrais que l'éditeur de shaders soit dans un
    // dash ») — un PANNEAU, comme le scanner : le même
    // chemin de placement, la même échelle d'écran.
    *shaders_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_shaders::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : meteo.
pub(super) fn meteo(c: &Contexte<'_>, meteo_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // MÉTÉO — un PANNEAU, comme la recherche.
    *meteo_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_meteo::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : aide.
pub(super) fn aide(c: &Contexte<'_>, aide_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // ⭐ **L'AIDE** (DEMANDE EXPLICITE, 2026-10-07) — un
    // PANNEAU, comme la météo. Elle n'émet RIEN : c'est
    // du texte, et c'est la seule du dépôt dans ce cas.
    *aide_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_aide::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : automatisations.
pub(super) fn automatisations(c: &Contexte<'_>, automatisations_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // AUTOMATISATIONS — un PANNEAU, comme la recherche.
    *automatisations_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_automatisations::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : recherche.
pub(super) fn recherche(c: &Contexte<'_>, recherche_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // RECHERCHE — un PANNEAU, comme la calculatrice.
    *recherche_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_recherche::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : calculatrice.
pub(super) fn calculatrice(c: &Contexte<'_>, calculatrice_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // CALCULATRICE — un PANNEAU, comme le minuteur.
    *calculatrice_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_calculatrice::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : equations.
pub(super) fn equations(c: &Contexte<'_>, equations_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    *equations_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_equations::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : taches.
pub(super) fn taches(c: &Contexte<'_>, taches_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    *taches_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_taches::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}
