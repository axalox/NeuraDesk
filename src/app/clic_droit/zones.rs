//! Séparateurs de zone.

use super::*;

/// Maj + clic droit : les séparateurs de zone.
pub(super) fn basculer_separateur_de_zone(c: &Contexte<'_>, dynamic_icon_base: &mut Option<usize>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock) {
    let Contexte { x, y, target_device_name, active_layout, active_hwnd, .. } = *c;
    // LATERAL seulement, dans les trois cas : un espace de la
    // barre du HAUT n'a pas de hauteur propre (voir
    // `layout_top_side`), donc une cote n'y aurait aucun effet
    // — elle serait un réglage invisible, et persisté quand
    // même. Même restriction que le redimensionnement (voir
    // `IconDrag::resizing`).
    let lateral = |dock: &Dock, index: usize| dock.icon_side(index).is_some_and(Side::is_lateral);
    let mut created = false;
    // VERROU — même règle et même précaution que le Ctrl +
    // clic droit ci-dessous (voir `Dock::is_locked_at`) : un
    // élément figé ne se bascule pas, et le geste ne se
    // rabat PAS sur la barre.
    let zone_target = active_dock.icon_at(x, y, active_layout, active_hwnd);
    let zone_locked = zone_target.is_some_and(|index| active_dock.is_locked_at(index));
    match zone_target.filter(|_| !zone_locked) {
        Some(index) if lateral(active_dock, index) && active_dock.is_spacer(index) => {
            active_dock.toggle_zone_separator(index);
            created = true;
        }
        Some(index) if lateral(active_dock, index) => {
            created = active_dock.add_zone_separator_after(index, DEFAULT_ZONE_HEIGHT).is_some();
        }
        _ if !zone_locked => {
            let side = active_dock
                .side_at(x, y, active_layout)
                .filter(|side| side.is_lateral())
                .filter(|&side| !active_dock.is_bar_locked(side));
            if let Some(side) = side {
                active_dock.add_zone_separator_at_end(side, DEFAULT_ZONE_HEIGHT);
                created = true;
            }
        }
        // Un élément FIGÉ tombe ici, et ne fait rien — voir
        // `zone_locked` ci-dessus.
        _ => {}
    }
    // Persisté seulement si quelque chose a bougé : un geste
    // dans la barre du haut, ou hors de toute barre, ne doit
    // pas réécrire les fichiers de configuration.
    if created {
        // LA PLAGE DYNAMIQUE MONTE D'UN CRAN — l'espace créé
        // s'insère SOUS elle (voir `Dock::insert_spacer`, doc),
        // et `dynamic_icon_base` sert au ROUTAGE DES CLICS
        // (voir son usage à `Event::MouseUp`) et au rendu des
        // icônes d'applications ouvertes : un cran d'écart les
        // décalerait toutes d'une case jusqu'à la prochaine
        // détection. Sans objet sur un dock SECONDAIRE, qui n'a
        // pas d'icônes dynamiques.
        if target_device_name.is_none() {
            *dynamic_icon_base = active_dock.dynamic_icon_base();
        }
        persist_lateral_sizes(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
        // Un séparateur CRÉÉ change l'ordre (il s'insère dans
        // une barre), contrairement à une bascule — même
        // persistance que le Ctrl + clic droit ci-dessous.
        persist_icon_order(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
    }
}
