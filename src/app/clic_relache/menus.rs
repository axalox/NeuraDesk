//! Les menus ancrés sous leur icône.

use super::*;

/// Clic sur l’icône : voicemeeter.
pub(super) fn voicemeeter(c: &Contexte<'_>, active_dock: &mut Dock) {
    let Contexte { active_layout, active_hwnd, content_scale, gfx, .. } = *c;
    let IndexIcones { voicemeeter_icon_index, .. } = c.icones;
    // Ancré sur l'écran RÉELLEMENT cliqué — voir
    // la doc de la branche `power_icon_index`
    // plus haut (même correctif, même BUG RÉEL
    // SIGNALÉ).
    let origin = hwnd_screen_origin(active_hwnd);
    let screen = hwnd_monitor_bounds(active_hwnd);
    let rect = active_dock.presented_rect(voicemeeter_icon_index, active_layout).unwrap_or_default();
    let anchor = anchor_i32(origin.0 as f32 + rect[0], origin.1 as f32 + rect[1] + rect[3] + MENU_GAP);
    // Phase 3 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_voicemeeter`, doc de
    // module : remplace `PopupKind::Voicemeeter`.
    // `PopupKind::Voicemeeter`/`render_voicemeeter`
    // restent dans le code, INUTILISÉS.
    // ⛔ **LE PLUS GRAND PANNEAU DE L'APPLICATION**
    // (2460×1440) : c'est lui qui, le premier, ne
    // tient pas dans la zone libre d'un écran plus
    // petit — et que `menu_rect` ROGNAIT au lieu de
    // le réduire (voir `menu_scale_qui_tient`).
    let room = menu_room(origin, active_layout, screen);
    let s = menu_scale_qui_tient(2460, 1440, content_scale, room);
    crate::win32::cef_voicemeeter::toggle(menu_rect(anchor, 2460, 1440, s, room), &gfx, s);
}

/// Clic sur l’icône : network.
pub(super) fn network(c: &Contexte<'_>, active_dock: &mut Dock) {
    let Contexte { active_layout, active_hwnd, content_scale, gfx, .. } = *c;
    let IndexIcones { network_icon_index, .. } = c.icones;
    // Ancré sur l'écran RÉELLEMENT cliqué — voir
    // la doc de la branche `power_icon_index`
    // plus haut (même correctif, même BUG RÉEL
    // SIGNALÉ).
    let origin = hwnd_screen_origin(active_hwnd);
    let screen = hwnd_monitor_bounds(active_hwnd);
    let rect = active_dock.presented_rect(network_icon_index, active_layout).unwrap_or_default();
    let anchor = anchor_i32(origin.0 as f32 + rect[0], origin.1 as f32 + rect[1] + rect[3] + MENU_GAP);
    // Phase 1 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_network`, doc de module :
    // remplace `PopupKind::Network` pour cette
    // icône. `PopupKind::Network`/`render_network`
    // restent dans le code, INUTILISÉS pour cette
    // icône (même politique que Power/Calendar).
    // Hauteur : `button_list_height(2, 0)` (Wi-Fi +
    // Bluetooth, toujours exactement ces deux
    // boutons — voir `win32::cef_popup::
    // button_list_height`, doc de fonction) — BUG
    // RÉEL SIGNALÉ ("le menu du bluetooth est trop
    // grand") : une PREMIÈRE fois corrigé avec une
    // constante mesurée à la main (510→330px),
    // repérée fautive dès que `assets/popups/
    // menu.css` a changé la taille de police
    // commune — remplacée par cette formule
    // partagée, qui suit désormais ce genre de
    // changement automatiquement.
    let room = menu_room(origin, active_layout, screen);
    let base_h = crate::win32::cef_popup::button_list_height(2, 0, 0);
    let s = menu_scale_qui_tient(1380, base_h, content_scale, room);
    crate::win32::cef_network::toggle(
        menu_rect(anchor, 1380, base_h, s, room),
        &gfx,
        s,
    );
}

/// Clic sur l’icône : sound.
pub(super) fn sound(c: &Contexte<'_>, active_dock: &mut Dock) {
    let Contexte { active_layout, active_hwnd, content_scale, gfx, .. } = *c;
    let IndexIcones { sound_icon_index, .. } = c.icones;
    // Ancré sur l'écran RÉELLEMENT cliqué — voir
    // la doc de la branche `power_icon_index`
    // plus haut (même correctif, même BUG RÉEL
    // SIGNALÉ).
    let origin = hwnd_screen_origin(active_hwnd);
    let screen = hwnd_monitor_bounds(active_hwnd);
    let rect = active_dock.presented_rect(sound_icon_index, active_layout).unwrap_or_default();
    let anchor = anchor_i32(origin.0 as f32 + rect[0], origin.1 as f32 + rect[1] + rect[3] + MENU_GAP);
    // Phase 1 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_sound`, doc de module :
    // remplace `PopupKind::Sound` pour cette
    // icône. `PopupKind::Sound`/`render_sound`
    // restent dans le code, INUTILISÉS pour cette
    // icône (même politique que Power/Calendar/
    // Contexte/Réseau).
    let room = menu_room(origin, active_layout, screen);
    let s = menu_scale_qui_tient(1380, 1680, content_scale, room);
    crate::win32::cef_sound::toggle(menu_rect(anchor, 1380, 1680, s, room), &gfx, s);
}

/// Clic sur l’icône : power.
pub(super) fn power(c: &Contexte<'_>, active_dock: &mut Dock) {
    let Contexte { active_layout, active_hwnd, content_scale, gfx, .. } = *c;
    let IndexIcones { power_icon_index, .. } = c.icones;
    // Ancré sur l'écran RÉELLEMENT cliqué (voir
    // `active_dock`/`active_layout`/`active_hwnd`)
    // — BUG RÉEL SIGNALÉ ("le clic sur les
    // icones... de l'écran secondaire fait
    // s'ouvrir les menus... sur mon écran
    // principal") : prenait auparavant `dock`/
    // `&layout`/`&window` (barre PRIMAIRE) sans
    // condition, même limite déjà corrigée pour
    // `Event::RightClick`/les dashs "zone libre"
    // (voir `hwnd_screen_origin`, doc de
    // fonction).
    let origin = hwnd_screen_origin(active_hwnd);
    let screen = hwnd_monitor_bounds(active_hwnd);
    let rect = active_dock.presented_rect(power_icon_index, active_layout).unwrap_or_default();
    let anchor = anchor_i32(origin.0 as f32 + rect[0], origin.1 as f32 + rect[1] + rect[3] + MENU_GAP);
    // Phase 0 de docs/plans/cef-web-ui-migration.md
    // — remplace le popup_menu::toggle(PopupKind::
    // Power, ...) egui d'origine pour CETTE icône
    // précise (voir la doc de
    // `win32::cef_test_window::toggle` pour
    // pourquoi l'ancien chemin reste dans le code,
    // inutilisé). Largeur 660 : DÉJÀ ×3 (voir
    // `win32::cef_popup::CONTENT_ZOOM_FACTOR`),
    // comme tous les autres appels à
    // `menu_rect`. Hauteur :
    // `button_list_height` (10 boutons, 2
    // séparateurs + la ligne d'état de « Garder
    // éveillé », comptée comme un titre de section,
    // voir `assets/popups/power.html` — les trois
    // durées et l'arrêt de « Garder éveillé » sont
    // toujours présents)
    // — DEMANDE EXPLICITE ("le menu d'alimentation
    // est trop grand, ne peux-tu pas utiliser un
    // backend en rust pour gérer ça ?") : plus de
    // constante en dur mesurée à la main pour CE
    // popup précis (déjà fautive deux fois de
    // suite — voir `win32::cef_popup::
    // button_list_height`, doc de fonction, pour
    // l'historique complet), une formule calibrée
    // UNE FOIS et partagée avec Contexte/Réseau,
    // qui ne se périme plus si `assets/popups/
    // menu.css` change encore.
    // ⭐ La zone libre est hissée dans un `let` : elle
    // sert DEUX fois — à l'échelle effective et au
    // rectangle (voir `menu_scale_qui_tient`).
    let room = menu_room(origin, active_layout, screen);
    let base_h = crate::win32::cef_test_window::hauteur();
    let s = menu_scale_qui_tient(660, base_h, content_scale, room);
    crate::win32::cef_test_window::toggle(
        menu_rect(anchor, 660, base_h, s, room),
        &gfx,
        s,
    );
}
