//! L’horloge de la barre du haut.

use super::*;

/// Le clic sur l’horloge : le mini calendrier.
pub(super) fn mini_calendrier(c: &Contexte<'_>) {
    let Contexte { hwnd, active_layout, gfx, dates, rappels_fetes, notes, secondary_screen_scales, clock_device_name, clock_size, .. } = *c;
    // Mini calendrier du mois en cours, décalé sous l'horloge
    // plutôt qu'au point de clic exact — façon menu date GNOME.
    // DEMANDE EXPLICITE ("les icones et l'horloge de
    // l'interface secondaire ne sont pas cliquable") :
    // ancré sur l'écran RÉELLEMENT cliqué (voir `origin`/
    // `screen` ci-dessous, `hwnd_screen_origin`, même
    // principe que `Event::RightClick`/les dashs "zone
    // libre" plus bas) — PLUS restreint à la barre
    // primaire comme avant (`secondary_index.is_none()`
    // retiré, `clock_size` vient déjà de LA BONNE
    // instance, voir `DockInstance::clock_size`).
    let (w, h) = clock_size.unwrap();
    // Case AU REPOS, comme `Dock::icon_rect` : l'ancre ne
    // suit PAS la magnification, sinon le calendrier
    // sauterait sous le curseur pendant l'animation.
    let rect = topbar::clock_rect(active_layout, w, h);
    let origin = hwnd_screen_origin(hwnd);
    let screen = hwnd_monitor_bounds(hwnd);
    // ⚠️ **SEULE L'ORDONNÉE SERT** : le panneau est désormais
    // CENTRÉ HORIZONTALEMENT (DEMANDE EXPLICITE, voir
    // `menu_rect_centre`), donc l'abscisse de la case de
    // l'horloge n'entre plus dans le placement. Il reste ancré
    // SOUS elle — `rect` ne sert plus que par son ordonnée.
    let ancre_y = (origin.1 as f32 + rect[1] + rect[3] + MENU_GAP).round() as i32;
    // DEMANDE EXPLICITE ("il faudrait que sur les écrans
    // secondaires les menus et dash adaptent leurs
    // tailles et contenus à la résolution de l'écran sur
    // lequel ils s'affichent") : voir `content_scale_pour`,
    // doc de fonction — `1.0` sur la barre PRIMAIRE, le
    // RATIO DE DPI ailleurs, et le réglage manuel de CET
    // écran (champ `0`, "menu") le MULTIPLIE.
    //
    // ⚠️ Ce bloc décrivait encore `screen_content_scale`
    // (supprimé), un écart de RÉSOLUTION, et un réglage
    // manuel qui « prend le pas » — trois choses fausses.
    // Ses deux jumeaux plus bas avaient été corrigés, pas
    // lui.
    let content_scale = content_scale_pour(
        hwnd,
        clock_device_name.as_deref(),
        &secondary_screen_scales,
        secondary_screen_scale_override(&secondary_screen_scales, clock_device_name.as_deref(), crate::config::CHAMP_MENU),
    );
    // Phase 1 de docs/plans/cef-web-ui-migration.md —
    // remplace popup_menu::toggle(PopupKind::Calendar,
    // ...) pour cette icône, même principe que
    // l'icône Alimentation (voir
    // win32::cef_calendar, doc de module). 960×900 :
    // taille directe en pixels physiques ×3 (voir
    // `win32::cef_popup::CONTENT_ZOOM_FACTOR` —
    // DEMANDE EXPLICITE : "multiplie par 3 la taille des
    // menus et des dashs" — palie l'absence de mise à
    // l'échelle DPI de CEF en OSR). Hauteur RÉDUITE de
    // 1440 à 900 — BUG RÉEL SIGNALÉ ("le menu horloge ne
    // semble pas se redimensionner automatiquement en
    // hauteur") : `assets/popups/calendar.html` a un
    // contenu à hauteur FIXE et connue d'avance (titre +
    // grille 7 colonnes × 4 à 6 semaines, jamais plus,
    // voir sa doc de module — pas un vrai besoin de
    // redimensionnement dynamique), mais 1440 était très
    // surdimensionné : mesuré par capture, le contenu
    // réel (mois à 5 semaines) s'arrêtait vers 53% de
    // la hauteur allouée, laissant presque la moitié de
    // la fenêtre en transparence vide en dessous —
    // perçu par l'utilisateur comme "ne se redimensionne
    // pas". 900 couvre le pire cas (6 semaines) avec une
    // marge confortable.
    let room = menu_room(origin, active_layout, screen);
    let s = menu_scale_qui_tient(1400, 900, content_scale, room);
    crate::win32::cef_calendar::toggle(menu_rect_centre(ancre_y, 1400, 900, s, room), &gfx, s, &dates, &rappels_fetes, &notes);
}
