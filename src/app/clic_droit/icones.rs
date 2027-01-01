//! Aiguillage du clic droit sur les icônes.

use super::*;

/// Le menu du logo NeuraDesk.
pub(super) fn menu_neuradesk(c: &Contexte<'_>, anchor: (i32, i32)) {
    let Contexte { active_layout, content_scale, origin, screen, gfx, .. } = *c;
    // "Fermer NeuraDesk" + la liste des
    // fréquences de rafraîchissement (voir
    // `win32::cef_context`, doc de module —
    // DEMANDE EXPLICITE, "une option... qui
    // permette de choisir la fréquence de
    // rafraîchissement de l'app pour les
    // fréquences les plus courantes") :
    // couleurs/transparence ont déménagé dans le
    // panneau de réglages (voir `settings_dash::
    // toggle`, `Event::MouseUp` plus haut).
    // Phase 1 de docs/plans/cef-web-ui-migration.md
    // — voir `win32::cef_context`, doc de module :
    // remplace `PopupKind::Context` pour cette
    // icône (son action, "Fermer NeuraDesk",
    // rejoint le dispatch `drain_actions` plus
    // haut dans cette boucle). `PopupKind::
    // Context`/`render_context` restent dans le
    // code, INUTILISÉS pour cette icône. Hauteur : la
    // même estimation qu'au harnais de capture plus haut.
    let room = menu_room(origin, active_layout, screen);
    let base_h = crate::win32::cef_popup::button_list_height(
        crate::win32::cef_context::COLLAPSED_BUTTON_COUNT,
        0,
        0,
    );
    let s = menu_scale_qui_tient(960, base_h, content_scale, room);
    crate::win32::cef_context::toggle(
        menu_rect(anchor, 960, base_h, s, room),
        &gfx,
        s,
    );
}

/// Clic droit sur une icône : à chaque famille son menu.
pub(super) fn clic_sur_icone(c: &Contexte<'_>, dynamic_icon_base: &mut Option<usize>, editeur_screen: &mut Option<String>, settings_screen: &mut Option<String>, elements: &mut Vec<config::ElementBarre>, emplacements_dossiers: &mut EmplacementsDossiers, active_dock: &mut Dock, index: usize) {
    let Contexte { hwnd, x, y, primary_dock_clicked, active_layout, origin, gfx, tray_icon_base, power_icon_index, sound_icon_index, network_icon_index, screen_capture_icon_index, enregistrer_icon_index, mascotte_icon_index, lecture_voix_icon_index, remappage_icon_index, conjugaison_icon_index, winpin_icon_base, bottom_thickness, .. } = *c;
    let icon_rect = active_dock.presented_rect(index, active_layout).unwrap_or([x, y, 0.0, 0.0]);
    // **L'ANCRE DÉPEND DE LA BARRE, ET C'EST UNE MESURE QUI
    // L'A DÉCIDÉ.**
    //
    // Pour les quatre barres VERTICALES : décalée à DROITE de
    // l'icône plutôt qu'au point de clic exact, et écartée de
    // la barre du haut (voir `clear_of_top_bar`). C'est
    // l'usage, et ces barres ont la place à droite.
    //
    // ⛔ **POUR CELLE DU BAS : AU-DESSUS.** Défaut signalé —
    // « le menu des séparateurs ne se place pas toujours au
    // bon endroit et parfois va trop près de la barre de
    // droite, ce qui empêche la fenêtre de prendre sa bonne
    // taille ». La cause est que `menu_room` est la ZONE LIBRE
    // (`dash_rect`), qui **s'arrête AU-DESSUS de la barre du
    // bas** (`total_height - top_thickness - bottom_thickness`) :
    // une ancre posée dans la bande du bas est donc HORS de la
    // zone, et `menu_rect` la REMONTE puis la plaque contre le
    // bord droit de cette zone — c'est-à-dire à quelques pixels
    // de la barre de droite, où le menu n'a plus la place de
    // s'étendre.
    //
    // ⇒ On l'ancre au bord GAUCHE de l'élément et au SOMMET de
    // la bande : le menu s'ouvre juste au-dessus de lui, dans
    // la zone libre, et il s'étend vers la droite depuis là.
    // `clear_of_top_bar` est sans objet ici — le bas de l'écran
    // est à l'opposé de la barre du haut.
    let anchor = if active_dock.icon_side(index) == Some(Side::Bottom) {
        anchor_i32(
            origin.0 as f32 + icon_rect[0],
            origin.1 as f32 + active_layout.total_height - active_layout.bottom_thickness,
        )
    } else {
        clear_of_top_bar(
            anchor_i32(
                origin.0 as f32 + icon_rect[0] + icon_rect[2] + MENU_GAP,
                origin.1 as f32 + icon_rect[1],
            ),
            origin,
            active_layout,
        )
    };
    if index == conjugaison_icon_index {
        // Clic droit : le choix des temps affichés.
        let rect = crate::win32::cef_conjugaison::rect_pour_ecran_primaire();
        crate::win32::cef_conjugaison::ouvrir_les_temps(rect, &gfx);
    } else if index == APP_ICON_INDEX {
        icones::menu_neuradesk(c, anchor);
    } else if active_dock.is_spacer(index) {
        separateurs::curseur_d_espace(c, active_dock, index, anchor);
    } else if index == enregistrer_icon_index {
        // Clic droit sur Enregistrer : la même fenêtre, en
        // GARDANT l'interface — DEMANDE EXPLICITE (« qu'un
        // clic droit dessus permette de lancer l'applet sans
        // cacher l'interface »). Voir `cef_enregistrer::
        // GARDER_INTERFACE`.
        let rect = crate::win32::cef_enregistrer::rect_pour_ecran_primaire();
        crate::win32::cef_enregistrer::toggle_en_gardant_l_interface(rect, &gfx);
    } else if index == screen_capture_icon_index {
        rubriques::capture_en_gardant_l_interface(c, editeur_screen);
    } else if primary_dock_clicked && index == mascotte_icon_index {
        rubriques::mascotte(c, settings_screen);
    } else if primary_dock_clicked && index == lecture_voix_icon_index {
        rubriques::lecture_a_voix_haute(c, settings_screen);
    } else if primary_dock_clicked && index == remappage_icon_index {
        rubriques::remappage(c, settings_screen);
    } else if index == network_icon_index {
        // Clic droit sur l'applet réseau : les paramètres
        // réseau de Windows (DEMANDE EXPLICITE) — le clic
        // gauche garde le panneau WiFi/Bluetooth.
        crate::win32::network::ouvrir_parametres();
    } else if index == sound_icon_index {
        // Même geste pour l'applet son : les paramètres de
        // son de Windows (DEMANDE EXPLICITE).
        crate::win32::audio::ouvrir_parametres();
    } else if primary_dock_clicked && index >= PINNED_ICON_BASE && index < power_icon_index {
        applications::nouvelle_instance_epinglee(c, index);
    } else if primary_dock_clicked && active_dock.is_plus_dossier(index) {
        // Clic droit sur le « + » : même geste que le clic
        // gauche — il n'y a rien d'autre à en faire, et
        // sans ce bras le clic DROIT retomberait sur le
        // curseur de taille de barre (voir le `else` final
        // de cette chaîne), ce qui n'a aucun rapport.
        ajouter_un_dossier(&mut *elements, &mut vivants_dossiers(active_dock, &mut *emplacements_dossiers, &gfx, bottom_thickness), hwnd);
    } else if primary_dock_clicked && active_dock.dossier_slot(index).is_some() {
        dossiers::menu_contextuel(c, elements, active_dock, index, anchor);
    } else if primary_dock_clicked
        && tray_icon_base.is_some_and(|base| index >= base)
        && dynamic_icon_base.is_none_or(|base| index < base)
    {
        zone_notification::menu(c, active_dock, index);
    } else if primary_dock_clicked && dynamic_icon_base.is_some_and(|base| index >= base) {
        applications::nouvelle_instance_ouverte(c, dynamic_icon_base, active_dock, index);
    } else if primary_dock_clicked && index >= winpin_icon_base {
        applications::nouvelle_instance_barre_des_taches(c, index);
    }
}

/// Le clic droit sans touche : curseur, menu d’icône ou barre du haut.
pub(super) fn sans_modificateur(c: &Contexte<'_>, dynamic_icon_base: &mut Option<usize>, editeur_screen: &mut Option<String>, settings_screen: &mut Option<String>, elements: &mut Vec<config::ElementBarre>, emplacements_dossiers: &mut EmplacementsDossiers, active_dock: &mut Dock) {
    let Contexte { x, y, secondary_index, active_layout, active_hwnd, active_features, target_media_dims, tooltip_hovered_widget, .. } = *c;
    // Trace (voir `diag`, inerte sans `NEURADESK_DIAG`) : QUELLE
    // branche ce clic droit a prise — une icône (et laquelle), un
    // espace, ou le vide (curseur de TAILLE DE BARRE). Sans elle,
    // « le menu n'a rien pour régler la taille du séparateur » ne
    // dit pas si le clic a seulement ATTEINT le séparateur — un
    // espace fin se manque facilement, et le menu qu'on obtient
    // alors parle de la BARRE, pas de lui.
    // UN EMPLACEMENT DE LA RANGÉE DE WIDGETS PASSE AVANT
    // TOUT, comme au Ctrl + clic droit ci-dessus et pour la
    // même raison MESURÉE : la boîte MAGNIFIÉE d'une icône
    // voisine recouvre l'intervalle, donc la recherche
    // d'icône ci-dessous la trouverait et le curseur de
    // l'emplacement serait inatteignable. Occupé SEULEMENT :
    // sur un emplacement libre il n'y a rien à régler, et le
    // clic doit retomber sur ce qu'il visait (le curseur de
    // taille de la barre, ou le menu de l'icône).
    //
    // **SUR CHAQUE ÉCRAN**, comme le Ctrl + clic droit
    // ci-dessus et pour la même raison : la géométrie de
    // l'écran visé est relevée plus haut.
    // Le curseur de taille s'ouvre sur un MARQUEUR, et sur lui
    // seul : il lui faut un RANG à régler, qu'une bande ne
    // donne pas. Un clic dans la bande hors de tout disque
    // retombe donc sur ce qu'il visait (le curseur de taille
    // de BARRE, ou le menu de l'icône).
    // Même verrou qu'au Ctrl + clic droit ci-dessus : le curseur
    // de taille d'un séparateur de rangée est une MODIFICATION,
    // et une barre verrouillée refuse déjà celui d'un espace du
    // dock (voir `is_locked_at`, qui encadre ce bras-là).
    let slot_clicked = (!active_dock.is_top_row_locked())
        .then(|| {
            let top_left_offset = active_dock.top_zone_widths(active_layout).0;
            top_slot_at(
                x,
                y,
                active_dock.slot_widths(),
                active_layout,
                &active_features,
                top_left_offset,
                target_media_dims,
                active_dock.separator_size(),
            )
        })
        .flatten()
        .and_then(|hit| match hit {
            TopSlotHit::Marker { slot, rank, .. } => Some((slot, rank)),
            TopSlotHit::Band { .. } => None,
        });
    let right_clicked = active_dock.icon_at(x, y, active_layout, active_hwnd);
    crate::diag!(
        "clic droit en ({x:.0},{y:.0}) : icone={right_clicked:?}, emplacement={slot_clicked:?} | ecran_secondaire={secondary_index:?} bas={} total_h={} dossiers={:?}{}",
        active_layout.bottom_thickness,
        active_layout.total_height,
        active_dock.dossiers_base(),
        right_clicked.map_or(String::new(), |index| format!(
            // ⚠️ **`barre`, `verrouille` ET `cite_par` SONT LA MESURE, PAS DU
            // CONFORT.** Le clic droit nommait l'index atteint mais pas la
            // barre que le dock lui prête — or c'est `icon_side` qui décide du
            // VERROU consulté (`is_locked_at`). Un index cité par deux barres
            // se fait donc juger par le verrou d'une barre où l'utilisateur
            // n'a pas cliqué. `cite_par` rend la double citation visible :
            // plus d'une lettre ici = le défaut, pas un cas prévu.
            ", espace={}, cote={:?}, blanc={:?}, cote_de_zone={}, barre={:?}, verrouille={}, cite_par={:?}",
            active_dock.is_spacer(index),
            active_dock.zone_height(index),
            active_dock.spacer_size(index),
            active_dock.is_zone_separator(index),
            active_dock.icon_side(index),
            active_dock.is_locked_at(index),
            active_dock.barres_qui_citent(index),
        ))
    );
    if let Some((slot, rank)) = slot_clicked {
        separateurs::curseur_de_rangee(c, active_dock, slot, rank);
    } else if let Some(index) = right_clicked {
        icones::clic_sur_icone(c, dynamic_icon_base, editeur_screen, settings_screen, elements, emplacements_dossiers, active_dock, index);
    } else if let Some(geste) =
        topbar_right_click_target(tooltip_hovered_widget, secondary_index.is_none())
    {
        barre_haut::geste(c, geste);
    } else {
        // Clic droit dans une zone LIBRE d'une barre : RIEN.
        //
        // ⛔ **LE CURSEUR DE TAILLE DE BARRE N'Y EST PLUS** — DEMANDE
        // EXPLICITE (2026-11-09) : « retirer la possibilité de redimensionner
        // les barres depuis un clic droit sur les barres ». L'épaisseur se
        // règle dans le panneau Réglages (actions `bar-size` de
        // `cef_settings`, inchangées). `cef_bar_size` reste ouvrable par le
        // harnais (`NEURADESK_DEBUG_OPEN=cef-bar-size`).
        crate::diag!("clic droit dans une zone libre d'une barre : sans effet");
    }
}
