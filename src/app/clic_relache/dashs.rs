//! Les tableaux de bord et les notes.

use super::*;

/// Clic sur l’icône : notes.
pub(super) fn notes(c: &Contexte<'_>, notes: &mut Vec<crate::win32::notes::Note>, notes_screen: &mut Option<String>) {
    let Contexte { target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // Dash "Notes" (voir `win32::cef_notes`, doc de
    // module) — même "zone libre" que le Dash/la
    // visionneuse de presse-papiers, PAS ancrée
    // sous l'icône comme les popups "menu"
    // ci-dessus. Voir `notes_screen` pour le
    // suivi d'écran.
    *notes_screen = target_device_name.clone();
    let origin = hwnd_screen_origin(active_hwnd);
    crate::win32::cef_notes::toggle(dash_rect_for_hwnd(origin, active_layout, active_hwnd), &gfx, &notes);
}

/// Clic sur l’icône : tableau de bord.
pub(super) fn tableau_de_bord(c: &Contexte<'_>, dash_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // Phase 5 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_dash`, doc de module :
    // remplace `win32::dash`, qui reste dans le
    // code, INUTILISÉ pour cette icône. Voir
    // `dash_screen` pour le suivi d'écran.
    *dash_screen = target_device_name.clone();
    // Voir `win32::cef_dash::SCREEN_SCALE_OVERRIDE`,
    // doc de champ — DEMANDE EXPLICITE ("régler
    // les tailles du dash et des menus et de
    // leurs éléments pour les différentes
    // interfaces secondaires").
    let icon = secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_DASH_ICONE);
    let label = secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_DASH_ETIQUETTE);
    let category = secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_DASH_CATEGORIE);
    // ⛔ Le RATIO BRUT — voir le commentaire du site
    // Réglages : `content_scale_pour` plancher, et ce
    // plancher n'a pas lieu d'être ici.
    crate::win32::cef_dash::set_screen_scale_override(
        icon.zip(label).zip(category).map(|((i, l), c)| [i, l, c]),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    let origin = hwnd_screen_origin(active_hwnd);
    crate::win32::cef_dash::toggle(dash_rect_for_hwnd(origin, active_layout, active_hwnd), &gfx);
}

/// Clic sur l’icône : presse papiers.
pub(super) fn presse_papiers(c: &Contexte<'_>, clipboard_history: &mut Vec<clipboard::ClipboardEntry>, clipboard_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // Phase 4 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_clipboard`, doc de
    // module : remplace `win32::
    // clipboard_viewer`, même "zone libre" que
    // le Dash (voir `APP_ICON_INDEX` ci-dessous).
    // `win32::clipboard_viewer` reste dans le
    // code, INUTILISÉ pour cette icône. Mémorise
    // l'écran cliqué (voir `clipboard_screen`,
    // doc de variable) pour que le
    // repositionnement chaque frame plus bas le
    // suive tant qu'il reste ouvert.
    *clipboard_screen = target_device_name.clone();
    // Voir `win32::cef_clipboard::SCREEN_SCALE_OVERRIDE`,
    // doc de champ — DEMANDE EXPLICITE ("régler
    // les tailles du dash et des menus et de
    // leurs éléments pour les différentes
    // interfaces secondaires").
    let thumb = secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_PRESSE_MINIATURE);
    let text = secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_PRESSE_TEXTE);
    // ⛔ Le RATIO BRUT — voir le commentaire du site
    // Réglages : `content_scale_pour` plancher, et ce
    // plancher n'a pas lieu d'être ici.
    crate::win32::cef_clipboard::set_screen_scale_override(
        thumb.zip(text).map(|(t, x)| [t, x]),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    let origin = hwnd_screen_origin(active_hwnd);
    crate::win32::cef_clipboard::toggle(dash_rect_for_hwnd(origin, active_layout, active_hwnd), &gfx, &clipboard_history);
}

/// Clic sur l’icône : reglages.
pub(super) fn reglages(c: &Contexte<'_>, settings_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // Phase 6 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_settings`, doc de
    // module : remplace `win32::settings_dash`,
    // qui reste dans le code, INUTILISÉ. Ancré
    // sur l'écran RÉELLEMENT cliqué (voir
    // `active_hwnd`/`active_layout`) — BUG RÉEL
    // SIGNALÉ ("le clic sur les icones... de
    // l'écran secondaire fait s'ouvrir les
    // menus... sur mon écran principal") :
    // prenait auparavant `window.screen_origin()`/
    // `&layout` (barre PRIMAIRE) sans condition.
    // `settings_screen` mémorise CET écran pour
    // que le recalcul fait chaque frame plus bas
    // (voir sa doc de variable) continue de le
    // suivre au lieu de retomber sur la
    // PRIMAIRE dès la frame suivante — second
    // BUG RÉEL SIGNALÉ ("ça devrait s'ouvrir sur
    // l'écran où a lieu le clic").
    *settings_screen = target_device_name.clone();
    // Voir `win32::cef_settings::SCREEN_SCALE_OVERRIDE`,
    // doc de champ — DEMANDE EXPLICITE ("régler
    // les tailles du dash et des menus et de
    // leurs éléments pour les différentes
    // interfaces secondaires").
    // ⛔ **LE RATIO BRUT, PAS `content_scale_pour`** : celle-ci
    // PLANCHER à `MIN_SCREEN_CONTENT_SCALE`, et ce plancher
    // protège la lisibilité d'un MENU, pas la constance d'un
    // panneau. Sur une primaire à 300 %, le ratio vaut 0.333
    // et le plancher le ramènerait à 0.5 : la correction serait
    // à moitié annulée, en silence (trouvé en revue).
    crate::win32::cef_settings::set_screen_scale_override(
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    crate::win32::cef_settings::toggle(dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd), &gfx);
}
