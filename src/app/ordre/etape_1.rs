//! Applets nouvelles placées dans un ordre d’icônes déjà enregistré, étape 1.

use super::*;

pub(in crate::app) fn poser(dock: &mut Dock, left: &mut Vec<usize>, right: &mut Vec<usize>, top_left: &mut Vec<usize>, top_right: &mut Vec<usize>, icones: IndexIcones) {
    let IndexIcones { notes_icon_index, night_light_icon_index, printer_icon_index, calendar_icon_index, image_editor_icon_index, screen_capture_icon_index, minuteur_icon_index, surveillance_icon_index, windows_update_icon_index, device_manager_icon_index, display_settings_icon_index, observateur_evenements_icon_index, enregistrer_icon_index, .. } = icones;
    // **LA FILE D'IMPRESSION VA DANS LA ZONE RÉGLAGES DE LA BARRE DE DROITE**,
    // à la suite de l'éclairage nocturne.
    //
    // ⚠️ **DEMANDE EXPLICITE, ET JE M'Y SUIS TROMPÉ DEUX FOIS** : « tu n'as pas
    // mis l'applet d'impression dans la zone réglages de la barre de droite ».
    // Première erreur, laissée à son ordre par défaut, elle atterrissait dans la
    // barre de GAUCHE ; seconde erreur, je l'ai posée avec les applets de la barre
    // du HAUT. Or la zone Réglages de la barre de DROITE est celle des RÉGLAGES
    // SYSTÈME — c'est là que vivent déjà la bascule de thème et l'éclairage
    // nocturne, ses deux vraies voisines. Ouvrir le gestionnaire de file
    // d'impression est de la même famille.
    let already_placed = left.contains(&printer_icon_index)
        || right.contains(&printer_icon_index)
        || top_left.contains(&printer_icon_index)
        || top_right.contains(&printer_icon_index);
    if !already_placed {
        let apres = right
            .iter()
            .position(|&index| index == night_light_icon_index)
            .map_or(right.len(), |position| position + 1);
        right.insert(apres.min(right.len()), printer_icon_index);
        // ⚠️ **ON ÉCRIT L'ORDRE**, pour la raison exacte que porte le bloc de
        // l'éclairage nocturne juste au-dessus : sans cette écriture, la pose est
        // ÉCRASÉE par le `set_icon_order` qui suit — `set_icon_order` reverse en
        // fin de liste toute icône qu'aucun ordre ne cite, et l'applet repartirait
        // dans la barre de gauche au lancement suivant.
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LE CALENDRIER VA DANS LA ZONE *INTÉGRÉS* DE LA BARRE DE DROITE**,
    // en FIN de cette zone.
    //
    // DEMANDE EXPLICITE : « une applet calendrier dans la zone Intégrés de la
    // barre de droite ». C'est la PREMIÈRE zone de cette barre, et elle n'est
    // pas la même que la zone Réglages où vient d'aller l'imprimante — d'où
    // deux blocs et non un seul.
    //
    // ⚠️ **UN SÉPARATEUR *OUVRE* UNE ZONE, IL NE LA FERME PAS** — et s'être
    // trompé là-dessus place l'icône HORS de la zone visée. Vérifié sur
    // `a_hidden_zone_takes_its_whole_span_away` : la disposition est
    // « séparateur, contenu, séparateur », et cacher une zone emporte « son
    // séparateur ET son contenu » — donc le premier séparateur de la barre
    // OUVRE Intégrés, et c'est le SUIVANT qui la ferme.
    //
    // Poser l'icône en fin de `right` l'aurait mise dans la DERNIÈRE zone
    // (« Notifications » ici), et la poser avant le PREMIER séparateur l'aurait
    // mise hors zone : entre les deux, il n'y a que la bonne place.
    let deja_pose = left.contains(&calendar_icon_index)
        || right.contains(&calendar_icon_index)
        || top_left.contains(&calendar_icon_index)
        || top_right.contains(&calendar_icon_index);
    if !deja_pose {
        let mut separateurs = right
            .iter()
            .enumerate()
            .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
            .map(|(position, _)| position);
        let _ouvre_integres = separateurs.next();
        // Le séparateur qui la FERME — absent, la zone court jusqu'au bout de
        // la barre, et c'est donc la fin de la barre qui est la bonne place.
        let fin_integres = separateurs.next().unwrap_or(right.len());
        right.insert(fin_integres, calendar_icon_index);
        // Même raison d'écrire l'ordre que dans le bloc de l'imprimante
        // ci-dessus : sans cette écriture, `set_icon_order` reverse en fin de
        // liste toute icône qu'aucun ordre ne cite.
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **L'ÉDITEUR D'IMAGE VA JUSTE APRÈS LE CALENDRIER** — DEMANDE
    // EXPLICITE : « une applet dans la zone Intégrés de la barre de
    // droite ». Le calendrier y est déjà (bloc ci-dessus) : sa voisine
    // de droite est donc dans la même zone. S'il a été déplacé AILLEURS
    // que dans `right`, on retombe sur la fin d'Intégrés, même calcul
    // que ci-dessus.
    let deja_pose = left.contains(&image_editor_icon_index)
        || right.contains(&image_editor_icon_index)
        || top_left.contains(&image_editor_icon_index)
        || top_right.contains(&image_editor_icon_index);
    if !deja_pose {
        let apres_calendrier = right.iter().position(|&index| index == calendar_icon_index).map(|p| p + 1);
        let place = apres_calendrier.unwrap_or_else(|| {
            right
                .iter()
                .enumerate()
                .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
                .map(|(position, _)| position)
                .nth(1)
                .unwrap_or(right.len())
        });
        right.insert(place, image_editor_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LA CAPTURE D'ÉCRAN VA JUSTE APRÈS L'ÉDITEUR D'IMAGE**, qui reçoit
    // ce qu'elle capture — même calcul que ci-dessus, décalé d'un voisin.
    let deja_pose = left.contains(&screen_capture_icon_index)
        || right.contains(&screen_capture_icon_index)
        || top_left.contains(&screen_capture_icon_index)
        || top_right.contains(&screen_capture_icon_index);
    if !deja_pose {
        let apres_editeur = right.iter().position(|&index| index == image_editor_icon_index).map(|p| p + 1);
        let place = apres_editeur.unwrap_or(right.len());
        right.insert(place, screen_capture_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LE MINUTEUR VA JUSTE APRÈS LA CAPTURE D'ÉCRAN** — même calcul.
    let deja_pose = left.contains(&minuteur_icon_index)
        || right.contains(&minuteur_icon_index)
        || top_left.contains(&minuteur_icon_index)
        || top_right.contains(&minuteur_icon_index);
    if !deja_pose {
        let apres_capture = right.iter().position(|&index| index == screen_capture_icon_index).map(|p| p + 1);
        let place = apres_capture.unwrap_or(right.len());
        right.insert(place, minuteur_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LA SURVEILLANCE VA JUSTE À GAUCHE DES NOTES** (DEMANDE EXPLICITE :
    // « à gauche de l'icône notes »), dans la liste — la barre — où les
    // Notes se trouvent ; à défaut, en fin de barre de droite.
    let deja_pose = left.contains(&surveillance_icon_index)
        || right.contains(&surveillance_icon_index)
        || top_left.contains(&surveillance_icon_index)
        || top_right.contains(&surveillance_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == notes_icon_index) {
                liste.insert(place, surveillance_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(surveillance_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **WINDOWS UPDATE VA DANS LA ZONE RÉGLAGES, JUSTE APRÈS LA FILE
    // D'IMPRESSION** — DEMANDE EXPLICITE : « dans la zone réglages ». C'est
    // la zone des RÉGLAGES SYSTÈME (thème, éclairage nocturne, impression —
    // voir le bloc de l'imprimante), et la file d'impression en est la
    // dernière voisine : on se pose après elle, dans la barre où elle est.
    // À défaut, en fin de barre de droite.
    let deja_pose = left.contains(&windows_update_icon_index)
        || right.contains(&windows_update_icon_index)
        || top_left.contains(&windows_update_icon_index)
        || top_right.contains(&windows_update_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == printer_icon_index) {
                liste.insert(place + 1, windows_update_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(windows_update_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LE GESTIONNAIRE DE PÉRIPHÉRIQUES VA DANS LA ZONE RÉGLAGES, JUSTE
    // APRÈS WINDOWS UPDATE** — DEMANDE EXPLICITE : « dans la zone
    // réglages ». Même raisonnement que Windows Update ci-dessus : on se
    // pose après lui, dans la barre où il est. À défaut, en fin de barre
    // de droite.
    let deja_pose = left.contains(&device_manager_icon_index)
        || right.contains(&device_manager_icon_index)
        || top_left.contains(&device_manager_icon_index)
        || top_right.contains(&device_manager_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == windows_update_icon_index) {
                liste.insert(place + 1, device_manager_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(device_manager_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LES RÉGLAGES DE L'ÉCRAN VONT DANS LA ZONE RÉGLAGES, JUSTE APRÈS
    // LE GESTIONNAIRE DE PÉRIPHÉRIQUES** — DEMANDE EXPLICITE : « dans la
    // zone réglages ». Même raisonnement que ci-dessus : on se pose après
    // lui, dans la barre où il est. À défaut, en fin de barre de droite.
    let deja_pose = left.contains(&display_settings_icon_index)
        || right.contains(&display_settings_icon_index)
        || top_left.contains(&display_settings_icon_index)
        || top_right.contains(&display_settings_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == device_manager_icon_index) {
                liste.insert(place + 1, display_settings_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(display_settings_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **L'OBSERVATEUR D'ÉVÉNEMENTS VA DANS LA ZONE RÉGLAGES, JUSTE APRÈS LES
    // RÉGLAGES DE L'ÉCRAN** — DEMANDE EXPLICITE (2026-10-30) : « une applet dans
    // la zone réglages de la barre de droite pour lancer l'observateur d'évènements
    // de windows ». Même raisonnement que les cinq au-dessus : on se pose après le
    // dernier outil de diagnostic de la zone, dans la barre où il est ; à défaut, en
    // fin de barre de droite.
    let deja_pose = left.contains(&observateur_evenements_icon_index)
        || right.contains(&observateur_evenements_icon_index)
        || top_left.contains(&observateur_evenements_icon_index)
        || top_right.contains(&observateur_evenements_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == display_settings_icon_index) {
                liste.insert(place + 1, observateur_evenements_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(observateur_evenements_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **ENREGISTRER VA JUSTE APRÈS LA CAPTURE D'ÉCRAN**, sa sœur : l'une
    // photographie, l'autre filme. Dans la barre où est la capture ; à défaut,
    // en fin de barre de droite.
    let deja_pose = left.contains(&enregistrer_icon_index)
        || right.contains(&enregistrer_icon_index)
        || top_left.contains(&enregistrer_icon_index)
        || top_right.contains(&enregistrer_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == screen_capture_icon_index) {
                liste.insert(place + 1, enregistrer_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            right.push(enregistrer_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }
}
