//! Les raccourcis de dossier.

use super::*;

/// Clic sur l’icône : raccourci.
pub(super) fn raccourci(c: &Contexte<'_>, sous_dock_open_for: &mut Option<usize>, elements: &mut Vec<config::ElementBarre>, active_dock: &mut Dock, index: usize) {
    let Contexte { active_layout, active_hwnd, gfx, .. } = *c;
    hide_overlay_windows();
    let visible = crate::win32::cef_sous_dock::is_visible();
    match crate::win32::cef_sous_dock::geste_du_clic(visible, *sous_dock_open_for == Some(index)) {
        crate::win32::cef_sous_dock::GesteDuClic::Fermer => {
            crate::win32::cef_sous_dock::hide_if_visible();
            *sous_dock_open_for = None;
        }
        crate::win32::cef_sous_dock::GesteDuClic::Ouvrir => {
            if let Some(dossier) = active_dock.dossier_slot(index).and_then(|rang| dossier_au_rang(&elements, rang)) {
                // ⚠️ **UN PANNEAU DÉJÀ OUVERT EST REFERMÉ PUIS
                // ROUVERT** plutôt que rempli sur place : le
                // clic a donné le premier plan à la barre, et
                // un panneau resté visible sans l'avoir
                // repris serait refermé 150 ms plus tard par
                // `hide_if_focus_elsewhere`. La réouverture
                // (`toggle`) le lui rend.
                if visible {
                    crate::win32::cef_sous_dock::hide_if_visible();
                }
                // ⚠️ **LA MOITIÉ DROITE REÇOIT SON DÉFAUT, PAS
                // SA DESTINATION** — voir
                // `cef_sous_dock::dossier_de_droite` ; et
                // `dossier_personnel` le résout UNE fois (un
                // `is_dir()` sur un partage réseau attendrait
                // le délai SMB).
                crate::win32::cef_sous_dock::ouvrir(
                    dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
                    &gfx,
                    Some(&dossier.chemin),
                    &crate::win32::cef_sous_dock::dossier_personnel().actif,
                );
                *sous_dock_open_for = Some(index);
            }
        }
    }
}
