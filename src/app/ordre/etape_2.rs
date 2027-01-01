//! Applets nouvelles placées dans un ordre d’icônes déjà enregistré, étape 2.

use super::*;
use super::{separateur};

pub(in crate::app) fn poser(dock: &mut Dock, left: &mut Vec<usize>, right: &mut Vec<usize>, top_left: &mut Vec<usize>, top_right: &mut Vec<usize>, icones: IndexIcones) {
    let IndexIcones { topbar_terminal_icon_index, minuteur_icon_index, display_settings_icon_index, calculatrice_icon_index, ssh_icon_index, couleurs_icon_index, optional_features_icon_index, notifications_icon_index, recherche_icon_index, automatisations_icon_index, meteo_icon_index, verrouillage_icon_index, caracteres_icon_index, kaomoji_icon_index, aide_icon_index, proprietes_systeme_icon_index, scanner_icon_index, shaders_icon_index, phonetique_icon_index, maths_icon_index, lueurs_icon_index, textures_icon_index, narrateur_icon_index, loupe_icon_index, moniteur_icon_index, clavier_icon_index, jeu2048_icon_index, cinq_ou_plus_icon_index, quadrapassel_icon_index, conjugaison_icon_index, .. } = icones;

    // **LA CALCULATRICE VA DANS LA ZONE INTÉGRÉS, JUSTE APRÈS LE
    // MINUTEUR** — DEMANDE EXPLICITE : « une nouvelle applet dans
    // Intégrés ». Le minuteur y est posé par défaut (bloc plus haut) ; on
    // se pose après lui, dans la barre où il est. À défaut, en fin
    // d'Intégrés — le SECOND séparateur de `right`, même calcul que
    // l'éditeur d'image.
    let deja_pose = left.contains(&calculatrice_icon_index)
        || right.contains(&calculatrice_icon_index)
        || top_left.contains(&calculatrice_icon_index)
        || top_right.contains(&calculatrice_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == minuteur_icon_index) {
                liste.insert(place + 1, calculatrice_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            let fin_integres = right
                .iter()
                .enumerate()
                .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
                .map(|(position, _)| position)
                .nth(1)
                .unwrap_or(right.len());
            right.insert(fin_integres, calculatrice_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LES SERVEURS SSH VONT DANS LA ZONE INTÉGRÉS, JUSTE APRÈS LA
    // CALCULATRICE** — même raisonnement : après elle dans la barre où
    // elle est, à défaut en fin d'Intégrés.
    let deja_pose = left.contains(&ssh_icon_index)
        || right.contains(&ssh_icon_index)
        || top_left.contains(&ssh_icon_index)
        || top_right.contains(&ssh_icon_index);
    if !deja_pose {
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == calculatrice_icon_index) {
                liste.insert(place + 1, ssh_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            let fin_integres = right
                .iter()
                .enumerate()
                .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
                .map(|(position, _)| position)
                .nth(1)
                .unwrap_or(right.len());
            right.insert(fin_integres, ssh_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
    }

    // **LE TERMINAL PASSE DANS LA ZONE INTÉGRÉS, JUSTE APRÈS LES
    // SERVEURS SSH** — DEMANDE EXPLICITE (2026-09-27) : « déplacer
    // l'applet terminal dans la zone Intégrés ». UNE SEULE FOIS
    // (`config::TERMINAL_INTEGRES`) : il était déjà placé ailleurs, donc
    // sans ce drapeau il y reviendrait à chaque lancement et ne pourrait
    // plus jamais être déplacé.
    if !config::load_bool_setting(config::TERMINAL_INTEGRES) {
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            liste.retain(|&index| index != topbar_terminal_icon_index);
        }
        let mut posee = false;
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            if let Some(place) = liste.iter().position(|&index| index == ssh_icon_index) {
                liste.insert(place + 1, topbar_terminal_icon_index);
                posee = true;
                break;
            }
        }
        if !posee {
            let fin_integres = right
                .iter()
                .enumerate()
                .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
                .map(|(position, _)| position)
                .nth(1)
                .unwrap_or(right.len());
            right.insert(fin_integres, topbar_terminal_icon_index);
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::TERMINAL_INTEGRES, true);
    }

    // **LE SÉLECTEUR DE COULEURS EST RAMENÉ DANS LA ZONE INTÉGRÉS DE LA
    // BARRE DE DROITE** — DEMANDE EXPLICITE : « sur l'applet color
    // picker dans la zone Intégrés de la barre de droite ».
    //
    // ⛔ **UNE MIGRATION, PAS UN TEST « DÉJÀ CITÉ ? » — DÉFAUT MESURÉ.**
    // La première version posait l'applet si son index n'était cité par
    // AUCUNE des quatre listes. Or un index tout neuf y est presque
    // TOUJOURS cité, comme **remplisseur** : `icon_order.txt` citait
    // déjà `22` — le premier emplacement que `ensure_spacer_capacity`
    // garnit avant les épingles de la barre des tâches. Le test
    // répondait donc « déjà posée », la migration ne tournait JAMAIS, et
    // l'applet restait là où le remplisseur était : **dans une autre
    // barre que celle demandée**. C'est la classe de défaut que
    // `insert_spacer` documente (« elles désignent l'icône VOISINE »),
    // et elle ne se voit qu'à l'usage.
    //
    // On RETIRE donc l'index des quatre listes avant de le replacer —
    // même geste que la migration du terminal juste au-dessus — et un
    // DRAPEAU dit que c'est fait. Sans le drapeau, l'applet reviendrait
    // à cette place à chaque lancement et l'utilisateur ne pourrait plus
    // jamais la déplacer (c'est exactement pourquoi `TERMINAL_INTEGRES`
    // existe).
    //
    // ⚠️ **ON NE CHERCHE QUE DANS `right`**, contrairement au bloc du
    // terminal qui balaie les quatre listes : ici la barre est DONNÉE
    // par la demande. Chercher partout, c'est risquer de trouver le
    // terminal ailleurs et de reposer l'applet dans la barre du haut —
    // le défaut même qu'on répare.
    if !config::load_bool_setting(config::COULEURS_INTEGRES) {
        for liste in [&mut *left, &mut *right, &mut *top_left, &mut *top_right] {
            liste.retain(|&index| index != couleurs_icon_index);
        }
        match right.iter().position(|&index| index == topbar_terminal_icon_index) {
            Some(place) => right.insert(place + 1, couleurs_icon_index),
            // Le terminal n'est pas dans cette barre : on retombe sur la
            // fin d'Intégrés, même calcul que les blocs ci-dessus.
            None => {
                let fin_integres = right
                    .iter()
                    .enumerate()
                    .filter(|(_, &index)| dock.icons.get(index).is_some_and(|icone| icone.is_spacer))
                    .map(|(position, _)| position)
                    .nth(1)
                    .unwrap_or(right.len());
                right.insert(fin_integres, couleurs_icon_index);
            }
        }
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::COULEURS_INTEGRES, true);
    }

    // **LES FONCTIONNALITÉS FACULTATIVES DANS LA ZONE RÉGLAGES, LES
    // NOTIFICATIONS DANS LA ZONE INTÉGRÉS** — DEMANDE EXPLICITE
    // (2026-10-04) : « l'applet des notifications doit aller dans la zone
    // de la barre de droite nommée Intégrés et celle des fonctionnalités
    // facultatives dans la zone de droite nommée Réglages ».
    //
    // ⛔ **LE DÉFAUT DU SÉLECTEUR DE COULEURS, REFAIT PUIS RÉPARÉ** : la
    // première version les posait derrière un `deja_pose`. Leurs index (37
    // et 38 sur la machine réelle) étaient DÉJÀ cités par la barre du haut
    // — comme REMPLISSEURS, c'est-à-dire comme deux de ses huit espaces :
    // les applets s'y sont retrouvées et la pose n'a jamais tourné. D'où
    // une migration à DRAPEAU, comme `COULEURS_INTEGRES`, et
    // `ceder_la_place` (voir sa doc) pour rendre l'espace hérité.
    //
    // ⚠️ **ON NE POSE QUE DANS `right`** (la barre est DONNÉE par la
    // demande), même raison que pour le sélecteur de couleurs.
    let nouvelles = [
        optional_features_icon_index,
        notifications_icon_index,
        recherche_icon_index,
        automatisations_icon_index,
        meteo_icon_index,
        verrouillage_icon_index,
        caracteres_icon_index,
        kaomoji_icon_index,
        proprietes_systeme_icon_index,
        scanner_icon_index,
        shaders_icon_index,
        phonetique_icon_index,
        maths_icon_index,
        conjugaison_icon_index,
        lueurs_icon_index,
        textures_icon_index,
        narrateur_icon_index,
        loupe_icon_index,
        moniteur_icon_index,
    ];
    // ⚠️ **`aide_icon_index` N'EST PAS DANS CETTE LISTE, ET C'EST UNE
    // OMISSION PRÉEXISTANTE** : la doc de `ceder_la_place` dit que
    // `reservees` porte « les autres applets neuves, encore à placer », et
    // l'aide l'était quand les blocs des caractères et des kaomojis
    // tournaient. **Non corrigée ici** (hors du périmètre de ce lot) —
    // signalée, pas réparée.
    if !config::load_bool_setting(config::FONCTIONNALITES_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], optional_features_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après les réglages de l'écran s'ils sont dans cette barre ; sinon
        // en fin de Réglages — la TROISIÈME zone, close par le quatrième
        // séparateur.
        let place = match right.iter().position(|&index| index == display_settings_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, optional_features_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::FONCTIONNALITES_REGLAGES, true);
    }
    if !config::load_bool_setting(config::NOTIFICATIONS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], notifications_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après le sélecteur de couleurs (la dernière applet posée dans
        // Intégrés) s'il est dans cette barre ; sinon en fin d'Intégrés.
        let place = match right.iter().position(|&index| index == couleurs_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, notifications_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::NOTIFICATIONS_INTEGRES, true);
    }
    // LA RECHERCHE, dans Intégrés juste après les notifications — même
    // migration à drapeau, même place rendue.
    if !config::load_bool_setting(config::RECHERCHE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], recherche_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == notifications_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, recherche_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::RECHERCHE_INTEGRES, true);
    }
    // LA MÉTÉO, dans la zone Intégrés de la barre de DROITE — DEMANDE
    // EXPLICITE : « une nouvelle applet dans la barre de droite dans la
    // zone Intégrés ». Même migration à drapeau, même place rendue.
    //
    // ⚠️ **LE RANG, JAMAIS LE NOM.** L'utilisateur renomme ses zones
    // (`zones.toml`) ; « Intégrés » n'existe nulle part dans le code. Le
    // 2ᵉ séparateur FERME la 1ʳᵉ zone — c'est tout ce qu'on sait d'elle.
    if !config::load_bool_setting(config::METEO_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], meteo_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après la recherche (la dernière applet posée dans Intégrés) si
        // elle est dans cette barre ; sinon en fin d'Intégrés.
        let place = match right.iter().position(|&index| index == recherche_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, meteo_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::METEO_INTEGRES, true);
    }
    // ⭐ **L'AIDE, dans la zone « Intégrés »** — DEMANDE EXPLICITE
    // (2026-10-07) : « une applet d'aide dans la zone Intégrés qui affiche
    // un dash avec les explications sur l'utilisation de l'app ».
    //
    // ⚠️ **LE RANG, JAMAIS LE NOM** (voir juste au-dessus) : « Intégrés »
    // est le nom que l'UTILISATEUR a donné à sa zone, et il n'existe nulle
    // part dans le code. Le 2ᵉ séparateur FERME la 1ʳᵉ zone — c'est tout ce
    // qu'on sait d'elle.
    if !config::load_bool_setting(config::AIDE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], aide_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après la MÉTÉO (la dernière applet posée dans Intégrés) si elle
        // est dans cette barre ; sinon en fin d'Intégrés.
        let place = match right.iter().position(|&index| index == meteo_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, aide_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::AIDE_INTEGRES, true);
    }
    // LES PROPRIÉTÉS SYSTÈME, dans la zone « Réglages » — DEMANDE
    // EXPLICITE (2026-10-08) : « une nouvelle applet dans Intégrés pour
    // ouvrir sysdm.cpl », **la zone corrigée ensuite par l'utilisateur
    // (« en fait déplace la nouvelle applet dans Réglages »)**. Même
    // migration à drapeau, même place rendue.
    //
    // ⚠️ **LE RANG, JAMAIS LE NOM** (voir juste au-dessus) : « Réglages »
    // est le nom que l'UTILISATEUR a donné à sa zone, et il n'existe nulle
    // part dans le code. Le 4ᵉ séparateur FERME la 3ᵉ zone — c'est tout ce
    // qu'on sait d'elle.
    if !config::load_bool_setting(config::PROPRIETES_SYSTEME_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], proprietes_systeme_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après les FONCTIONNALITÉS FACULTATIVES — demandé explicitement, et
        // c'est la dernière applet du groupe SYSTÈME de Windows (Windows
        // Update, Gestionnaire de périphériques, Réglages de l'écran,
        // Fonctionnalités facultatives) : celle-ci les rejoint. Si elles ne
        // sont pas dans cette barre, en fin de Réglages.
        let place = match right.iter().position(|&index| index == optional_features_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, proprietes_systeme_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::PROPRIETES_SYSTEME_REGLAGES, true);
    }
    // ⭐ **LE NARRATEUR** (voir `win32::narrateur`) — DEMANDE EXPLICITE
    // (2026-10-15) : « dans la zone réglages de la barre de droite ». Même
    // migration à drapeau, ANCRÉE SUR LES PROPRIÉTÉS SYSTÈME ; sinon en fin
    // de Réglages (le 4ᵉ séparateur, voir juste au-dessus).
    if !config::load_bool_setting(config::NARRATEUR_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], narrateur_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == proprietes_systeme_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, narrateur_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::NARRATEUR_REGLAGES, true);
    }
    // ⭐ **LA LOUPE** (voir `win32::loupe_windows`) — DEMANDE EXPLICITE (2026-10-19) :
    // « dans la zone réglages ». Même migration à drapeau, ANCRÉE SUR LE
    // NARRATEUR ; sinon en fin de Réglages (le 4ᵉ séparateur, voir au-dessus).
    if !config::load_bool_setting(config::LOUPE_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], loupe_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == narrateur_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, loupe_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::LOUPE_REGLAGES, true);
    }
    // ⭐ **LE CLAVIER VISUEL** (voir `win32::clavier_visuel`) — DEMANDE
    // (2026-11-07) : « une applet pour faire apparaître et disparaître le
    // clavier visuel ». Même migration à drapeau, ANCRÉE SUR LA LOUPE ;
    // sinon en fin de Réglages (le 4ᵉ séparateur, voir au-dessus).
    if !config::load_bool_setting(config::CLAVIER_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], clavier_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == loupe_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, clavier_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::CLAVIER_REGLAGES, true);
    }
    // ⭐ **LE MONITEUR SYSTÈME** (voir `win32::cef_moniteur`) — DEMANDE
    // EXPLICITE (2026-10-20) : « dans Intégrés ». Même migration à drapeau,
    // ANCRÉE SUR L'ÉDITEUR DES TEXTURES ; sinon en fin d'Intégrés (le 2ᵉ
    // séparateur).
    if !config::load_bool_setting(config::MONITEUR_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], moniteur_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == textures_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, moniteur_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::MONITEUR_INTEGRES, true);
    }
    // ⭐ **2048** (voir `win32::cef_jeu2048`) — DEMANDE (2026-11-07) : « dans
    // Intégrés ». Même migration à drapeau, ANCRÉE SUR LE MONITEUR ; sinon en
    // fin d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::JEU2048_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], jeu2048_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == moniteur_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, jeu2048_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::JEU2048_INTEGRES, true);
    }
    // ⭐ **CINQ OU PLUS** (voir `win32::cef_cinq_ou_plus`) — DEMANDE
    // (2026-11-07) : « dans Intégrés ». Même migration à drapeau, ANCRÉE SUR
    // 2048 ; sinon en fin d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::CINQ_OU_PLUS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], cinq_ou_plus_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == jeu2048_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, cinq_ou_plus_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::CINQ_OU_PLUS_INTEGRES, true);
    }
    // ⭐ **QUADRAPASSEL** (voir `win32::cef_quadrapassel`) — DEMANDE
    // (2026-11-07) : « dans Intégrés ». Même migration à drapeau, ANCRÉE SUR
    // « Cinq ou plus » ; sinon en fin d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::QUADRAPASSEL_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], quadrapassel_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == cinq_ou_plus_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, quadrapassel_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::QUADRAPASSEL_INTEGRES, true);
    }
}
