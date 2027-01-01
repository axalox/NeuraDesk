//! Raccourcis de dossier.

use super::*;

/// Le menu d’un raccourci de dossier.
pub(super) fn menu_contextuel(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, active_dock: &mut Dock, index: usize, anchor: (i32, i32)) {
    let Contexte { active_layout, content_scale, origin, screen, gfx, .. } = *c;
    // **CLIC DROIT SUR UN RACCOURCI DE DOSSIER → SON
    // MENU CONTEXTUEL** (voir `win32::cef_dossier_menu`) :
    // changer la vignette, renommer, retirer.
    //
    // ⛔ **IL OUURAIT LE DOSSIER, EXACTEMENT COMME LE
    // CLIC GAUCHE** — un geste redondant, là même où
    // l'utilisateur cherchait les trois réglages. C'est
    // une DÉCISION UTILISATEUR de le remplacer : ouvrir
    // reste au clic gauche, qui le fait déjà, et un clic
    // droit qui ouvre un menu est la convention de TOUT
    // le reste du dock.
    //
    // L'ancre et `icon_rect` sont calculés une fois pour
    // toute la chaîne, juste au-dessus — on les reprend
    // tels quels plutôt que de les refaire, et le
    // placement passe par le MÊME `menu_rect` que tous
    // les autres menus (voir sa doc : c'est le seul
    // chemin de placement).
    if let Some(rang) = active_dock.dossier_slot(index) {
        if let Some(dossier) = dossier_au_rang(&elements, rang) {
            let room = menu_room(origin, active_layout, screen);
            let base_h = crate::win32::cef_dossier_menu::HAUTEUR_ESTIMEE;
            let s = menu_scale_qui_tient(960, base_h, content_scale, room);
            crate::win32::cef_dossier_menu::toggle(
                menu_rect(anchor, 960, base_h, s, room),
                &gfx,
                s,
                &dossier.chemin,
                dossier.nom_affiche(),
            );
        }
    }
    hide_overlay_windows();
}
