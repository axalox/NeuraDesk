//! Espaces posés dans le vide des barres.

use super::*;

/// Ctrl + clic droit dans le vide de la barre du bas.
pub(super) fn poser_separateur_du_bas(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, active_dock: &mut Dock, avant_le_premier: Option<usize>) {
    let Contexte { x, y, active_layout, active_hwnd, .. } = *c;
    // ⛔ **APRÈS L'ICÔNE VISÉE, PAS À LA FIN — ET C'EST CE QUE
    // LA DOC PROMETTAIT DÉJÀ.** `Ctrl + clic droit` « pose
    // l'espace APRÈS l'icône visée » : c'était vrai sur les
    // barres LATÉRALES, et JAMAIS sur celle du bas, dont ce
    // bras ne regardait que le cas « à gauche du premier » et
    // jetait tout le reste à la fin.
    //
    // ⇒ **MESURÉ, ET C'EST LE DÉFAUT SIGNALÉ** : « le séparateur
    // élastique entre les icônes de dossier a disparu ».
    // L'utilisateur cliquait ENTRE deux dossiers ; le
    // séparateur partait en queue de rangée, où — ÉLASTIQUE,
    // donc invisible par conception (voir
    // `Dock::spacer_instances`) — il ne se voyait pas. **Il
    // n'avait pas disparu : il n'avait jamais été posé là.**
    //
    // La position d'une icône dans `bottom_order` est celle de
    // son élément dans `elements` : `set_dossiers` les pousse
    // dans le même ordre, et le « + » ferme la liste APRÈS eux.
    // Elle est BORNÉE à `elements.len()` parce qu'un clic sur
    // le « + » donnerait `len + 1`, et `insert` paniquerait —
    // mieux vaut borner qu'un plantage au clic.
    let apres_l_icone = active_dock
        .icon_at(x, y, active_layout, active_hwnd)
        .and_then(|index| {
            active_dock
                .orders()
                .of(Side::Bottom)
                .iter()
                .position(|&candidat| candidat == index)
        })
        .map(|position| position + 1);
    let position = match avant_le_premier {
        Some(_) => 0,
        None => apres_l_icone.unwrap_or(elements.len()).min(elements.len()),
    };
    elements.insert(
        position,
        config::ElementBarre::Separateur(crate::ui::zones::SorteEspace::Rond),
    );
    if config::save_barre_du_bas(&elements) {
        let case = active_dock.ajouter_une_case_de_separateur();
        active_dock.citer_dans_la_barre_du_bas(position, case);
        crate::diag!("Ctrl + clic droit : separateur pose a la position {position} de la rangee du bas");
        // ⚠️ **LA POSITION SE LIT DANS `elements`, LA CITATION SE POSE DANS
        // `bottom_order`** — deux listes, un seul nombre. La sonde ci-dessous
        // dit si les deux s'accordent : c'est là que se voit un séparateur
        // atterri APRÈS le « + », que `set_dossiers` ramènera avant lui au
        // prochain lancement (il force le « + » en dernier, et un test le fige).
        active_dock.journaliser_la_rangee_du_bas("apres Ctrl + clic droit");
    } else {
        elements.remove(position);
        crate::diag!("Ctrl + clic droit : separateur REFUSE, dossiers.toml n'a pas pu etre ecrit");
    }
}

/// Ctrl + clic droit dans le vide d’une barre.
pub(super) fn poser_un_espace_de_barre(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock) {
    let Contexte { x, y, target_device_name, active_layout, .. } = *c;
    let side = active_dock
        .side_at(x, y, active_layout)
        .or_else(|| {
            (y < active_layout.top_thickness).then(|| {
                // La MOITIÉ où le clic tombe : les deux
                // groupes de la barre du haut poussent
                // chacun depuis LEUR bord (voir
                // `layout_top_side`), donc un espace
                // ajouté « à la fin » se pose du côté
                // d'où l'on vient.
                if x < active_layout.total_width * 0.5 {
                    Side::TopLeft
                } else {
                    Side::TopRight
                }
            })
        })
        .filter(|&side| !active_dock.is_bar_locked(side));
    if let Some(side) = side {
        // **POUR LA BARRE DU BAS, LE CÔTÉ OÙ L'ON CLIQUE
        // DÉCIDE** : à GAUCHE du premier emplacement,
        // l'espace se pose EN TÊTE ; ailleurs, il
        // s'ajoute à la fin — le geste d'origine,
        // inchangé.
        //
        // DEMANDE EXPLICITE (2026-09-30) : « je ne peux
        // pas mettre de séparateur avant le premier
        // dossier ». `Ctrl + clic droit` pose l'espace
        // APRÈS l'icône visée, et la bande vide
        // l'ajoutait à la fin : la première icône d'une
        // barre n'avait donc aucun moyen d'être
        // précédée. Sur les barres LATÉRALES le
        // glisser-déposer rattrape ça ; sur celle du
        // bas, `drag_insert_index` rend `None` (voir sa
        // doc), donc rien ne le rattrapait.
        //
        // ⚠️ **L'ANCRE EST LE PREMIER EMPLACEMENT RÉEL**,
        // pas le bord de la bande : la rangée commence
        // après la colonne de gauche (voir
        // `layout_bottom_side`), et comparer au bord
        // ferait basculer le geste dans une zone vide
        // qui n'appartient à personne.
        let avant_le_premier = (side == Side::Bottom)
            .then(|| active_dock.orders().of(Side::Bottom).first().copied())
            .flatten()
            .filter(|&premier| {
                active_dock.icon_rect(premier, active_layout).is_some_and(|rect| x < rect[0])
            });
        // **POUR LA BARRE DU BAS, ON ÉCRIT L'EMPLACEMENT
        // AUTANT QUE LA CASE.** Citer un index ne suffisait
        // pas : la rangée est rebâtie DEPUIS l'arrangement à
        // chaque lancement, donc un séparateur absent de
        // `dossiers.toml` disparaissait au redémarrage
        // suivant — le défaut que cette étape répare.
        //
        // ⚠️ **L'INDEX DE LA CASE N'IMPORTE PAS** : c'est
        // l'ORDRE qui décide de la position. La case neuve se
        // pose donc à la FIN du bloc, et c'est la CITATION qui
        // la met à sa place — la même que celle qu'on écrit
        // dans le fichier.
        if side == Side::Bottom {
            espaces_vide::poser_separateur_du_bas(c, elements, active_dock, avant_le_premier);
        } else {
            match avant_le_premier {
                Some(premier) => {
                    let pose = active_dock.add_spacer_avant(premier).is_some();
                    crate::diag!("Ctrl + clic droit : espace EN TETE de la barre, avant l'emplacement {premier} — pose={pose}");
                }
                None => {
                    active_dock.add_spacer_at_end(side);
                }
            }
        }
        persist_icon_order(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
    }
}

/// Ctrl + clic droit dans la rangée de widgets du haut.
pub(super) fn basculer_separateur_de_rangee(c: &Contexte<'_>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock, hit: TopSlotHit) {
    let Contexte { target_device_name, .. } = *c;
    // **DEUX GESTES, ET ILS NE SE RESSEMBLENT PLUS.**
    // Un disque de marqueur → on RETIRE celui-là
    // (« on retire ce qu'on voit »). Partout ailleurs
    // dans la bande → on AJOUTE, au rang que la
    // position du clic désigne (voir
    // `topbar::insert_rank`).
    //
    // ⚠️ **TROIS CONSÉQUENCES ASSUMÉES, mesurées :**
    // 1. un SECOND clic au même endroit RETIRE ce
    //    qu'on vient de poser — le disque neuf couvre
    //    le point de clic ;
    // 2. retirer puis re-cliquer repose à
    //    `DEFAULT_SLOT_WIDTH` : une largeur réglée à
    //    45 ou 71 est PERDUE (pas d'état caché « la
    //    dernière largeur » — elle est à un glisser de
    //    curseur) ;
    // 3. la cible de retrait fait 16 px et NE PEUT PAS
    //    ÊTRE AGRANDIE (`MAX_SEPARATOR_SIZE` vaut 18),
    //    d'où « le marqueur le plus proche gagne ».
    let slots = active_dock.slot_widths();
    let action = match hit {
        TopSlotHit::Marker { slot, rank, .. } => {
            ("RETIRÉ", slot, rank, topbar::remove_slot_width(slots, slot, rank))
        }
        TopSlotHit::Band { slot, rank } => (
            "AJOUTÉ",
            slot,
            rank,
            topbar::insert_slot_width(slots, slot, rank, topbar::DEFAULT_SLOT_WIDTH),
        ),
    };
    let (what, slot, rank, next) = action;
    // Trace (voir `diag`) : L'ÉCRAN VISÉ **et le
    // RANG** — depuis que le geste ajoute ET retire,
    // « ajouté » et « retiré » se ressemblent à
    // l'écran, et le rang est ce qui les distingue.
    crate::diag!(
        "clic droit : séparateur {what} — « {} » rang {rank} sur {}, {:.0} px",
        topbar::slot_name(slot),
        target_device_name.as_deref().unwrap_or("PRIMAIRE"),
        topbar::slot_width_at(slots, slot, rank).unwrap_or(0.0),
    );
    match next {
        Some(next) => {
            active_dock.set_slot_widths(next);
            // L'ÉCRAN VISÉ, celui du clic — c'est la
            // barre où le séparateur vient de
            // changer qu'il faut persister, pas la
            // primaire (voir `persist_top_slots`).
            persist_top_slots(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
        }
        // PLEIN : l'intervalle a atteint son plafond
        // (voir `topbar::MAX_SLOTS_PER_INTERVAL`). Le
        // dire — un geste qui rate doit rater, jamais
        // ne rien faire en silence.
        None => eprintln!(
            "[neuradesk][cef] intervalle « {} » PLEIN ({} séparateurs au maximum)",
            topbar::slot_name(slot),
            topbar::MAX_SLOTS_PER_INTERVAL,
        ),
    }
}

/// Ctrl + clic droit à côté de toute icône.
pub(super) fn repli(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock, slot_hit: Option<TopSlotHit>, ctrl_locked: bool) {
    let Contexte { x, y, active_layout, .. } = *c;
    // **SONDE — CE BRAS EST LE REPLI DU `Ctrl + clic droit`, ET IL ÉTAIT MUET.**
    //
    // Défaut signalé : « `Ctrl + clic droit` entre deux dossiers ne pose
    // rien ». Le journal montrait le clic reçu, PUIS PLUS RIEN — ni
    // insertion, ni refus, ni message. Quatre causes se ressemblent ici et
    // rien ne les séparait : `side_at` qui ne voit pas la bande, une barre
    // verrouillée, un dock SECONDAIRE (dont `bottom_thickness` est nul), ou
    // un `ctrl_locked` vrai. Cette ligne les distingue toutes.
    //
    // ⚠️ **C'EST AUSSI CE QUE CE GESTE FAIT QUAND IL TOMBE DANS UN
    // INTERSTICE** : entre deux éléments il y a le `gap` — douze pixels
    // SANS rectangle — donc `icon_at` ne trouve rien, et « cliquer entre
    // deux dossiers » y tombe très souvent.
    crate::diag!(
        "Ctrl + clic droit (repli) en ({x:.0},{y:.0}) : side={:?}, ctrl_locked={ctrl_locked}, haut_de_la_bande_du_bas={:.0}",
        active_dock.side_at(x, y, active_layout),
        active_layout.total_height - active_layout.bottom_thickness,
    );
    // ...et la barre elle-même peut être verrouillée :
    // créer un espace dans le vide y est alors refusé.
    //
    // **LA BARRE DU HAUT AUSSI** — DÉFAUT RÉEL SIGNALÉ :
    // « dans la partie gauche des barres supérieures je
    // n'arrive pas à ajouter de séparateur ». `side_at`
    // ne rend QUE les deux barres LATÉRALES (voir sa doc :
    // la barre du haut n'a pas de « côté »), donc un clic
    // dans son VIDE ne trouvait aucune barre et ne faisait
    // rien. Sa partie DROITE, elle, marchait : le clic y
    // tombait sur une icône et suivait `add_spacer_after`
    // — d'où l'asymétrie observée.
    //
    // Ce qui n'est ni latéral ni hors barre, et tombe dans
    // la BANDE du haut, est donc la barre du haut. Le test
    // est la bande seule, sans exclure les widgets :
    // eux aussi sont posés SUR la
    // barre, et un clic droit n'y ouvre rien d'autre — les
    // exclure rendrait muettes les zones qu'ils occupent,
    // y compris celle des boutons média quand aucune
    // session multimédia n'est active et qu'ils ne sont
    // pas dessinés.
    // UN EMPLACEMENT DE LA RANGÉE DE WIDGETS, d'abord —
    // DEMANDE EXPLICITE : « je n'arrive pas à placer de
    // séparateur entre le widget pour afficher le bureau et
    // le widget de changement de bureau, ni entre celui-ci
    // et le widget multimédia ». Ctrl + clic droit près du
    // MILIEU d'un intervalle le pose, et l'y refaire le
    // retire — la bascule du Ctrl + clic droit sur un
    // espace, pour la même raison.
    //
    // La cible est BORNÉE (± `TOP_SLOT_GRAB_PX` autour du
    // milieu) : sans cette borne, la quasi-totalité de la
    // bande du haut deviendrait une cible d'emplacement, et
    // le geste existant — un espace en fin de groupe
    // d'icônes — deviendrait inatteignable.
    // **la cible est bornée** : sans cette borne, la quasi-
    // totalité de la bande du haut deviendrait une cible
    // d'emplacement, et le geste existant — un espace en fin
    // de groupe d'icônes — deviendrait inatteignable.
    //
    // Les deux emplacements de GAUCHE seulement : le
    // troisième (après le bloc média) demanderait la largeur
    // de son TITRE, qui n'est pas la même texture sur un
    // écran secondaire — sa position n'est donc connue que
    // du dessin, et un geste qui viserait à côté serait pire
    // que pas de geste. Il se règle en déplaçant le
    // séparateur de l'intervalle voisin.
    if let Some(hit) = slot_hit {
        espaces_vide::basculer_separateur_de_rangee(c, secondary_screen_overrides, active_dock, hit);
    } else {
        espaces_vide::poser_un_espace_de_barre(c, elements, secondary_screen_overrides, active_dock);
    }
}
