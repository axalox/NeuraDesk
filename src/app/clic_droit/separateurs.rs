//! Curseurs de taille des espaces.

use super::*;

/// Le curseur de taille d’un espace.
pub(super) fn curseur_d_espace(c: &Contexte<'_>, active_dock: &mut Dock, index: usize, anchor: (i32, i32)) {
    let Contexte { target_device_name, active_layout, content_scale, origin, screen, gfx, .. } = *c;
        // Clic droit SIMPLE (sans Ctrl, voir plus
        // haut) sur un espace invisible — demande
        // explicite : "ajouter une option au clic
        // droit sur un séparateur pour choisir sa
        // taille depuis un curseur". Le popup lit/
        // Phase 2 de docs/plans/cef-web-ui-migration.md
        // — voir `win32::cef_spacer_size`, doc de
        // module : remplace `PopupKind::SpacerSize`.
        // `PopupKind::SpacerSize`/`render_spacer_size`
        // restent dans le code, INUTILISÉS.
        // Les COLONNES ne sont proposées que pour une
        // zone de la barre de DROITE — c'est la seule
        // où la grille existe (voir
        // `effective_zone_columns`, doc). Ailleurs
        // `None`, qui masque la ligne comme le fait
        // déjà la cote d'un espace ordinaire.
        let columns = (active_dock.is_zone_separator(index)
            && active_dock.icon_side(index) == Some(Side::Right))
        .then(|| active_dock.zone_columns(index).unwrap_or(crate::ui::dock::DEFAULT_ZONE_COLUMNS));
        // La HAUTEUR suit le nombre de rangées (voir
        // `popup_height`, doc) : une hauteur fixe
        // laissait la dernière rangée hors de la
        // fenêtre, invisible et sans erreur.
        // Le VERROU de la zone, proposé dans les
        // mêmes conditions que ses colonnes — DEMANDE
        // EXPLICITE : « pour la barre de droite, la
        // possibilité de verrouiller par séparateur ».
        let locked = (active_dock.is_zone_separator(index)
            && active_dock.icon_side(index) == Some(Side::Right))
        .then(|| active_dock.is_zone_locked(index));
        // PREMIÈRE RANGÉE : le BLANC pour un espace
        // ordinaire, la COTE pour un séparateur de zone —
        // jamais les deux, un séparateur n'ayant plus de
        // blanc réglable (voir `ui::dock::bar_layout` et
        // `win32::cef_spacer_size`, doc de module). Le
        // compte reste donc le même qu'avant, mais ce
        // n'est plus la même rangée que la première
        // compte : un séparateur en affiche TROIS, la
        // sonde du harnais de capture comprise.
        let rows = 1
            + usize::from(columns.is_some())
            + usize::from(locked.is_some());
        // Les DEUX grandeurs de la première rangée, par
        // leur définition unique (voir
        // `ui::dock::spacer_popup_values`, et le défaut
        // qu'une inversion a causé).
        let (blanc, cote) = crate::ui::dock::spacer_popup_values(
            active_dock.is_zone_separator(index),
            active_dock.spacer_size(index).unwrap_or(0.0),
            active_dock.zone_height(index).unwrap_or(0.0),
        );
    // VERROU — DEMANDE EXPLICITE : « eux aussi bloqués ». L'appel est ENCADRÉ
    // et non filtré : écarter ce bras ferait tomber le clic droit sur le
    // suivant, qui LANCE une application épinglée — le contraire de ce qu'on
    // veut d'un clic droit sur un espace.
    if !active_dock.is_locked_at(index) {
            // Trace (voir `diag`) : ce que le popup reçoit —
            // c'est la réponse à « il n'y a rien pour régler
            // la taille du séparateur ».
            crate::diag!(
                "clic droit : curseur d'ESPACE index {index}, blanc={:?}, cote={:?}, {rows} rangee(s), barre={:?}",
                active_dock.spacer_size(index),
                active_dock.zone_height(index),
                active_dock.icon_side(index),
            );
            let room = menu_room(origin, active_layout, screen);
            let base_h = crate::win32::cef_spacer_size::popup_height(rows);
            let s = menu_scale_qui_tient(840, base_h, content_scale, room);
            crate::win32::cef_spacer_size::toggle(
                menu_rect(anchor, 840, base_h, s, room),
                &gfx,
                s,
                index,
                // BLANC et COTE — **les deux ensemble, par
                // UNE fonction pure** (voir
                // `ui::dock::spacer_popup_values`) : leurs
                // polarités sont opposées, et les écrire
                // l'une sur le modèle de l'autre les
                // inverse sans que le compilateur bronche
                // (deux `Option<f32>`). C'est ce qui est
                // arrivé : le popup s'ouvrait VIDE, sa
                // seule rangée annulée.
                blanc,
                cote,
                // Plafond du second curseur : la hauteur
                // réellement disponible dans la barre —
                // la MÊME fonction que le geste de
                // redimensionnement, jamais une formule
                // recopiée (voir `zone_cote_max`).
                active_dock.zone_cote_max(active_layout),
                columns,
                // Plafond du curseur de colonnes : ce que la
                // largeur de la barre accorde réellement —
                // la MÊME fonction que la disposition, donc
                // le réglage ne peut pas promettre une
                // colonne que le dessin refuserait.
                Dock::max_zone_columns(active_layout.right_width),
                locked,
                // **LA SORTE DE CET ESPACE, ET SI L'ÉLASTIQUE A
                // UN SENS ICI.** `icon_side` dit la barre :
                // l'élastique n'est proposé QUE sur celle du
                // BAS, la seule dont la largeur soit connue —
                // ailleurs le bouton serait un réglage sans
                // effet, ce que ce popup refuse partout
                // ailleurs (voir `SorteEspace::Elastique`).
                active_dock.spacer_sorte(index),
                active_dock.icon_side(index) == Some(Side::Bottom),
                Some(crate::win32::cef_spacer_size::SpacerTarget::DockSpacer(target_device_name.clone())),
            );
    } else {
        // ⛔ **SONDE — CE BRAS ÉTAIT LE SEUL CHEMIN MUET DU CLIC DROIT.**
        // Un clic droit sur un espace verrouillé ne produisait NI panneau NI
        // journal : l'utilisateur a décrit ce silence (« on ne peut pas
        // cliquer un séparateur ») et aucune trace ne pouvait le lui
        // expliquer. Le journal disait `icone=Some(195), espace=true` puis
        // plus rien — indiscernable d'un clic perdu.
        //
        // ⚠️ **LE REFUS DOIT DIRE POURQUOI, PAS SEULEMENT QU'IL REFUSE.**
        // `barre` est celle que le dock PRÊTE à l'index (voir `icon_side`),
        // `cite_par` celles qui le CITENT réellement : quand les deux
        // diffèrent, le verrou appliqué n'est pas celui de la barre cliquée.
        crate::diag!(
            "clic droit REFUSE sur l'espace index {index} : verrou={}, barre={:?}, cite_par={:?}",
            active_dock.is_locked_at(index),
            active_dock.icon_side(index),
            active_dock.barres_qui_citent(index),
        );
    }
}

/// Le curseur de taille d’un séparateur de la rangée du haut.
pub(super) fn curseur_de_rangee(c: &Contexte<'_>, active_dock: &mut Dock, slot: topbar::TopSlot, rank: usize) {
    let Contexte { x, y, target_device_name, active_layout, content_scale, origin, screen, gfx, .. } = *c;
    // Le CURSEUR DE TAILLE d'un séparateur de la rangée
    // — DEMANDE EXPLICITE : « le séparateur ne réagit
    // pas au passage du curseur comme les autres
    // séparateurs ». C'est le MÊME popup que pour un
    // espace du dock (`cef_spacer_size`, une seule
    // fenêtre réutilisée) : seule la CIBLE change, et
    // c'est elle qui donne son plafond à la rangée
    // « Taille » et qui route le pas du curseur vers
    // `apply_top_slot_edit` (voir `SpacerTarget`).
    //
    // UNE SEULE RANGÉE : un emplacement n'a ni cote, ni
    // colonnes, ni verrou (voir `apply_top_slot_edit`).
    // L'INDEX est sans objet pour lui — c'est la VARIANTE
    // de la cible qui l'écarte d'un espace de dock,
    // jamais l'index.
    let target = crate::win32::cef_spacer_size::SpacerTarget::TopSlot {
        device: target_device_name.clone(),
        slot,
        rank,
    };
    let anchor = anchor_i32(origin.0 as f32 + x, origin.1 as f32 + y);
    crate::diag!(
        "clic droit : curseur du séparateur « {} » rang {rank}, ecran={:?}, largeur={:?}",
        topbar::slot_name(slot),
        target_device_name.as_deref().unwrap_or("PRIMAIRE"),
        topbar::slot_width_at(active_dock.slot_widths(), slot, rank),
    );
    let room = menu_room(origin, active_layout, screen);
    let base_h = crate::win32::cef_spacer_size::popup_height(1);
    let s = menu_scale_qui_tient(840, base_h, content_scale, room);
    crate::win32::cef_spacer_size::toggle(
        menu_rect(anchor, 840, base_h, s, room),
        &gfx,
        s,
        0,
        topbar::slot_width_at(active_dock.slot_widths(), slot, rank),
        None,
        0.0,
        None,
        0,
        None,
        // Un EMPLACEMENT de la rangée de widgets du haut n'est
        // pas un espace de dock : ni sorte, ni élastique
        // (voir `SpacerTarget::TopSlot`).
        None,
        false,
        Some(target),
    );
}
