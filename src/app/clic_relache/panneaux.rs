//! Les panneaux (première moitié).

use super::*;

/// Clic sur l’icône : scanner.
pub(super) fn scanner(c: &Contexte<'_>, scanner_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    *scanner_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_scanner::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : surveillance.
pub(super) fn surveillance(c: &Contexte<'_>, surveillance_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // SURVEILLANCE — un PANNEAU, comme le minuteur.
    *surveillance_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_surveillance::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : rss.
pub(super) fn rss(c: &Contexte<'_>, rss_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    *rss_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_rss::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : ascii.
pub(super) fn ascii(c: &Contexte<'_>, ascii_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    *ascii_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_ascii::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : lecteur.
pub(super) fn lecteur(c: &Contexte<'_>, lecteur_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // LECTEUR DE LIVRES — un PANNEAU, comme le client FTP.
    *lecteur_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_lecteur::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : ftp.
pub(super) fn ftp(c: &Contexte<'_>, ftp_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // CLIENT FTP — un PANNEAU, comme les serveurs SSH.
    *ftp_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_ftp::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : ssh.
pub(super) fn ssh(c: &Contexte<'_>, ssh_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // SERVEURS SSH — un PANNEAU, comme la calculatrice.
    *ssh_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_ssh::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : minuteur.
pub(super) fn minuteur(c: &Contexte<'_>, minuteur_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // MINUTEUR — un PANNEAU, comme le calendrier : même
    // rectangle, même écran mémorisé.
    *minuteur_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_minuteur::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}

/// Clic sur l’icône : screen capture.
pub(super) fn screen_capture(c: &Contexte<'_>, editeur_screen: &mut Option<String>, phase_capture: &mut Option<PhaseCapture>) {
    let Contexte { target_device_name, ctrl_held, gfx, .. } = *c;
    // CAPTURE D'ÉCRAN — une FENÊTRE, comme « Enregistrer »
    // (demande du 2026-11-04 : « même présentation que
    // capture vidéo, proposer capture webcam aussi »).
    // C'est SON bouton « Capturer » qui fige l'écran ou
    // prend la photo (voir `win32::cef_capture`), donc le
    // clic ici n'arme plus aucune phase.
    //
    // ⭐ **Ctrl + clic GAUCHE : L'ANCIEN MÉCANISME**
    // (DEMANDE du 2026-11-04) — la sélection directe, sans
    // passer par la fenêtre : les panneaux s'effacent, le
    // bureau gèle, le sélecteur s'ouvre.
    *editeur_screen = target_device_name.clone();
    if ctrl_held {
        if phase_capture.is_none() {
            crate::win32::cef_capture::hide_if_visible();
            *phase_capture = Some(PhaseCapture::Demandee);
        }
    } else {
        let rect = crate::win32::cef_capture::rect_pour_ecran_primaire();
        crate::win32::cef_capture::toggle(rect, &gfx);
    }
}

/// Clic sur l’icône : image editor.
pub(super) fn image_editor(c: &Contexte<'_>, editeur_screen: &mut Option<String>) {
    let Contexte { target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // ÉDITEUR D'IMAGE — un PANNEAU, comme le calendrier
    // juste au-dessus : même rectangle, même écran mémorisé.
    *editeur_screen = target_device_name.clone();
    crate::win32::cef_image_editor::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
    );
}

/// Clic sur l’icône : calendar.
pub(super) fn calendar(c: &Contexte<'_>, dates: &mut Vec<config::DatePersonnalisee>, rappels_fetes: &mut Vec<config::RappelFete>, calendar_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // CALENDRIER — un PANNEAU, pas un menu : il remplit la
    // zone libre du dock comme le Dash et la visionneuse du
    // presse-papiers (voir `win32::cef_calendar_applet`, doc
    // de module), d'où `dash_rect_for_hwnd` et non une ancre
    // sous l'icône. L'écran cliqué est mémorisé de la même
    // façon, et pour la même raison.
    *calendar_screen = target_device_name.clone();
    let origin = hwnd_screen_origin(active_hwnd);
    // Le rect et l'échelle du PANNEAU — mêmes deux
    // valeurs que le Dash et la visionneuse, prises sur
    // l'écran où le clic a eu lieu.
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_calendar_applet::toggle(
        dash_rect_for_hwnd(origin, active_layout, active_hwnd),
        &gfx,
        scale,
        &dates,
        &rappels_fetes,
    );
}

/// Clic sur l’icône : topbar terminal.
pub(super) fn topbar_terminal(c: &Contexte<'_>, terminal_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // TERMINAL — un PANNEAU, comme les serveurs SSH
    // (voir `win32::cef_terminal`).
    *terminal_screen = target_device_name.clone();
    let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
    crate::win32::cef_terminal::toggle(
        dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
        &gfx,
        scale,
    );
}
