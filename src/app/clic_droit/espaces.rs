//! Espaces invisibles posés ou retirés sur une icône.

use super::*;

/// Ctrl + clic droit sur un dossier de la barre du bas.
pub(super) fn separer_un_dossier_du_bas(elements: &mut Vec<config::ElementBarre>, active_dock: &mut Dock, index: usize) {
    // ⛔ **UN DOSSIER DE LA BARRE DU BAS PASSE PAR LE MÊME CHEMIN QUE LE
    // REPLI — et c'est ICI que le geste disparaissait.**
    //
    // `add_spacer_after` place un espace dans une barre **LATÉRALE** : sur
    // celle du BAS il ne fait rien d'utile, **et rien ne le dit**. C'était
    // le seul bras du `Ctrl + clic droit` sans une ligne de journal.
    //
    // **MESURÉ le 2026-10-01** : deux `Ctrl + clic droit` sur un dossier du
    // bas ont imprimé la trace de la rangée du haut, PUIS PLUS RIEN — ni
    // insertion, ni refus, ni la ligne du repli. Défaut signalé : « le
    // séparateur élastique entre les icônes de dossier a disparu » — il
    // n'avait jamais été posé.
    //
    // L'EMPLACEMENT S'ÉCRIT AUTANT QUE LA CASE, exactement comme le repli
    // juste en dessous : la rangée est rebâtie DEPUIS l'arrangement à chaque
    // lancement (voir `config::ElementBarre::Separateur`), donc un
    // séparateur absent de `dossiers.toml` disparaîtrait au redémarrage.
    //
    // Et la POSITION se lit dans l'ordre du DOCK, pas dans `elements` : c'est
    // le rang de l'icône cliquée qui dit où poser le nouveau, plus un
    // `elements.len()` qui l'envoyait toujours en queue.
    let position = active_dock
        .orders()
        .of(Side::Bottom)
        .iter()
        .position(|&candidat| candidat == index)
        .map(|position| position + 1)
        .unwrap_or(elements.len())
        .min(elements.len());
    elements.insert(
        position,
        config::ElementBarre::Separateur(crate::ui::zones::SorteEspace::Rond),
    );
    if config::save_barre_du_bas(&elements) {
        let case = active_dock.ajouter_une_case_de_separateur();
        active_dock.citer_dans_la_barre_du_bas(position, case);
        crate::diag!("Ctrl + clic droit : separateur pose APRÈS l'icone {index}, a la position {position} de la rangee du bas");
    } else {
        elements.remove(position);
        crate::diag!("Ctrl + clic droit : separateur REFUSE, dossiers.toml n'a pas pu etre ecrit");
    }
}

/// Ctrl + clic droit sur un espace : le retirer, avec ou sans confirmation.
pub(super) fn retirer_un_espace(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock, index: usize) {
    let Contexte { x, y, target_device_name, active_layout, content_scale, origin, screen, shift_held, gfx, .. } = *c;
    // SUPPRESSION — DEMANDE EXPLICITE : « la
    // suppression demande une confirmation, sauf si
    // le raccourci Maj + Ctrl + clic droit est
    // utilisé ». Le geste d'origine supprimait du
    // premier coup, et comme un espace NEUF se pose
    // exactement sous le curseur (voir
    // `Dock::add_spacer_at_end`, doc), le clic
    // suivant détruisait ce qu'on venait de créer —
    // deux espaces ne pouvaient pas se poser côte à
    // côte, et chaque aller-retour laissait une
    // entrée orpheline derrière lui.
    if shift_held {
        // BARRE DU BAS : on retire l'EMPLACEMENT autant que la case —
        // sinon le separateur reviendrait au lancement suivant.
        if !retirer_un_separateur_du_bas(active_dock, &mut *elements, index) {
            active_dock.remove_spacer(index);
        }
        persist_icon_order(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
    } else {
        let icon_rect =
            active_dock.presented_rect(index, active_layout).unwrap_or([x, y, 0.0, 0.0]);
        let anchor = clear_of_top_bar(
            anchor_i32(
                origin.0 as f32 + icon_rect[0] + icon_rect[2] + MENU_GAP,
                origin.1 as f32 + icon_rect[1],
            ),
            origin,
            active_layout,
        );
        let room = menu_room(origin, active_layout, screen);
        let base_h = crate::win32::cef_popup::button_list_height(2, 0, 1);
        let s = menu_scale_qui_tient(840, base_h, content_scale, room);
        crate::win32::cef_confirm::ask(
            menu_rect(anchor, 840, base_h, s, room),
            &gfx,
            s,
            "Supprimer cet espace ?",
            crate::win32::cef_confirm::Confirmed::RemoveSpacer {
                index,
                target: target_device_name.clone(),
            },
        );
    }
}

/// Ctrl + clic droit : les espaces invisibles.
pub(super) fn ajouter_ou_retirer(c: &Contexte<'_>, dynamic_icon_base: &mut Option<usize>, elements: &mut Vec<config::ElementBarre>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock) {
    let Contexte { x, y, target_device_name, active_layout, active_hwnd, active_features, target_media_dims, ctrl_held, shift_held, .. } = *c;
    // `persist_icon_order` persiste l'ordre des icônes
    // de la barre PRIMAIRE ou, sur un dock SECONDAIRE,
    // vers `SecondaryScreenOverrides::icon_orders` (voir
    // sa doc, BUG RÉEL CORRIGÉ : "l'ordre des icones de
    // la barre secondaire ne semble pas être
    // sauvegarder").
    // VERROU — voir `Dock::is_locked_at`, doc. Et surtout
    // AUCUN REPLI sur la barre quand l'élément visé est figé :
    // sans ça, cliquer un espace figé créerait un nouvel
    // espace en fin de barre, exactement le contraire du
    // verrou.
    // Trace (voir `diag`, inerte sans `NEURADESK_DIAG`) : les
    // MODIFICATEURS réellement lus, et les milieux d'intervalle
    // réellement calculés — c'est ce qui manque pour distinguer
    // « le Ctrl n'est pas vu » de « le clic est à côté de la
    // bande ».
    let diag_top_left_offset = active_dock.top_zone_widths(active_layout).0;
    let diag_slots = active_dock.slot_widths();
    // LES BANDES ET LES MARQUEURS, PUIS LE VERDICT — c'est ce
    // qui distingue « le geste n'a pas atteint l'intervalle »
    // de « j'ai raté le disque », les deux causes qui se
    // ressemblent à l'écran et que rien d'autre ne sépare.
    crate::diag!(
        "clic droit en ({x:.0},{y:.0}) ecran={:?} ctrl={ctrl_held} shift={shift_held} — bandes {:?} — marqueurs {:?}",
        target_device_name.as_deref().unwrap_or("PRIMAIRE"),
        topbar::TOP_SLOTS
            .iter()
            .map(|&slot| (slot, interval_band(slot, diag_slots, active_layout, &active_features, diag_top_left_offset, target_media_dims)))
            .collect::<Vec<_>>(),
        topbar::TOP_SLOTS
            .iter()
            .flat_map(|&slot| {
                (0..topbar::slot_count(diag_slots, slot)).map(move |rank| {
                    (
                        slot,
                        rank,
                        top_slot_mid(slot, rank, diag_slots, active_layout, &active_features, diag_top_left_offset, target_media_dims),
                        topbar::slot_width_at(diag_slots, slot, rank),
                    )
                })
            })
            .collect::<Vec<_>>()
    );
    // **UN EMPLACEMENT DE LA RANGÉE DE WIDGETS PASSE AVANT
    // TOUT** — DÉFAUT RÉEL SIGNALÉ : « je n'arrive pas à
    // insérer un séparateur entre le sélecteur de bureau et les
    // controles multimédia, les icones s'agrandissent et
    // m'empêche de cliquer à l'emplacement du séparateur ». La
    // boîte MAGNIFIÉE d'une icône recouvre l'intervalle, donc la
    // recherche d'icône ci-dessous la trouvait, et le geste
    // d'emplacement — plus bas — n'était jamais atteint.
    //
    // La cible est BORNÉE (± `TOP_SLOT_GRAB_PX` autour du
    // milieu) : sans cette borne, la quasi-totalité de la bande
    // du haut deviendrait une cible d'emplacement, et le geste
    // existant — un espace en fin de groupe d'icônes — serait
    // inatteignable.
    //
    // **SUR CHAQUE ÉCRAN depuis le 2026-09-19** — DEMANDE
    // EXPLICITE : « chaque interface doit avoir ses propres
    // réglages sur chaque écran ». Ce bras était réservé à la
    // PRIMAIRE au motif que la géométrie des widgets (nombre de
    // bureaux, session média) n'était connue que là — ce qui
    // n'est plus vrai : `target_media_dims` et
    // `active_features` sont relevés plus haut POUR L'ÉCRAN
    // VISÉ, et `active_dock` porte SES largeurs. Le geste suit
    // donc la barre où il tombe, comme tous les autres gestes
    // du clic droit (molette, glisser, espace, zone).
    // VERROU DE LA BARRE DU HAUT — les séparateurs de rangée y
    // sont soumis comme le reste : « verrouiller les barres
    // contre TOUT changement ». Sans cette garde ils étaient le
    // SEUL élément de mise en page de cette barre à passer
    // outre, alors que créer un espace y était déjà refusé deux
    // lignes plus bas — le trou que la doc d'`is_locked_at`
    // décrit (voir `Dock::is_top_row_locked`).
    //
    // Écartés de la VISÉE plutôt que refusés après coup : sur une
    // barre verrouillée l'intervalle n'est pas une cible du tout,
    // donc le clic retombe sur ce qu'il visait, avec le verrou
    // que CE chemin-là applique déjà.
    let slot_hit = (!active_dock.is_top_row_locked())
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
        .flatten();
    let ctrl_target =
        slot_hit.is_none().then(|| active_dock.icon_at(x, y, active_layout, active_hwnd)).flatten();
    let ctrl_locked = ctrl_target.is_some_and(|index| active_dock.is_locked_at(index));
    if let Some(index) = ctrl_target.filter(|_| !ctrl_locked) {
        if active_dock.is_spacer(index) {
            espaces::retirer_un_espace(c, elements, secondary_screen_overrides, active_dock, index);
        } else if active_dock.icon_side(index) == Some(Side::Bottom) {
            espaces::separer_un_dossier_du_bas(elements, active_dock, index);
        } else {
            active_dock.add_spacer_after(index);
            persist_icon_order(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
        }
    } else if !ctrl_locked {
        espaces_vide::repli(c, elements, secondary_screen_overrides, active_dock, slot_hit, ctrl_locked);
    }
    // Même raison que pour la création d'un séparateur de
    // zone ci-dessus : l'espace créé s'insère SOUS la plage
    // dynamique, qui monte donc d'un cran (voir
    // `Dock::insert_spacer`). Sans effet sur un dock
    // SECONDAIRE.
    if target_device_name.is_none() {
        *dynamic_icon_base = active_dock.dynamic_icon_base();
    }
}
