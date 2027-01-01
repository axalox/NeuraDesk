//! Applets dont le clic droit ouvre une autre fenêtre.

use super::*;

/// Les Réglages ouverts sur le remappage de touches.
pub(super) fn remappage(c: &Contexte<'_>, settings_screen: &mut Option<String>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, secondary_screen_scales, .. } = *c;
    // Clic droit sur l'applet Remappage de touches : les Réglages, ouverts
    // sur sa rubrique (DEMANDE du 2026-12-04). Même geste que la Mascotte.
    *settings_screen = target_device_name.clone();
    crate::win32::cef_settings::set_screen_scale_override(
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    crate::win32::cef_settings::ouvrir_sur_rubrique(
        crate::win32::remappage::RUBRIQUE,
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
    );
}

/// Les Réglages ouverts sur la lecture à voix haute.
pub(super) fn lecture_a_voix_haute(c: &Contexte<'_>, settings_screen: &mut Option<String>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, secondary_screen_scales, .. } = *c;
    // Clic droit sur l'applet Lecture à voix haute : les Réglages, ouverts
    // sur sa rubrique (DEMANDE du 2026-12-03). Même geste que la Mascotte.
    *settings_screen = target_device_name.clone();
    crate::win32::cef_settings::set_screen_scale_override(
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    crate::win32::cef_settings::ouvrir_sur_rubrique(
        crate::win32::lecture_voix::RUBRIQUE,
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
    );
}

/// Les Réglages ouverts sur la Mascotte.
pub(super) fn mascotte(c: &Contexte<'_>, settings_screen: &mut Option<String>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, secondary_screen_scales, .. } = *c;
    // Clic droit sur l'applet Mascotte : les Réglages,
    // ouverts sur le choix du personnage — DEMANDE du
    // 2026-11-21. Le clic gauche garde la bascule
    // (afficher/masquer). Même ancrage et même échelle
    // que le clic gauche sur l'icône des Réglages.
    *settings_screen = target_device_name.clone();
    crate::win32::cef_settings::set_screen_scale_override(
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
        crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
    );
    crate::win32::cef_settings::ouvrir_sur_rubrique(
        "Mascotte",
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
    );
}

/// La fenêtre de capture, sans cacher NeuraDesk.
pub(super) fn capture_en_gardant_l_interface(c: &Contexte<'_>, editeur_screen: &mut Option<String>) {
    let Contexte { target_device_name, gfx, .. } = *c;
    // Clic droit sur la capture d'écran : la MÊME
    // fenêtre que le clic gauche, en GARDANT
    // l'interface — DEMANDE EXPLICITE (« un clic droit
    // permette de prendre une capture en gardant
    // l'interface de Neuradesk »), et le partage que
    // l'enregistreur applique déjà.
    //
    // ⛔ **CE BRAS NE FIGE PLUS L'ÉCRAN** (corrigé le
    // 2026-11-04 : « je ne vois pas la fenêtre
    // proposant les choix »). Il armait autrefois
    // `attente_du_clic_droit` d'emblée, donc le clic
    // droit sautait la fenêtre et ouvrait directement le
    // sélecteur. C'est désormais son bouton « Capturer »
    // qui arme la phase — et `garde_l_interface`, lu plus
    // bas dans la boucle, qui choisit l'attente.
    //
    //
    // ⚠️ **Ctrl + clic droit ne vient PAS ici** : il est
    // traité PLUS HAUT, par `ctrl_sur_la_capture` — le
    // bras « espace invisible » de Ctrl avale sinon tous
    // les clics droits de la barre.
    *editeur_screen = target_device_name.clone();
    let rect = crate::win32::cef_capture::rect_pour_ecran_primaire();
    crate::win32::cef_capture::toggle_en_gardant_l_interface(rect, &gfx);
}
