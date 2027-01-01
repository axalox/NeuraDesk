//! Applets nouvelles placées dans un ordre d’icônes déjà enregistré, étape 3.

use super::*;
use super::{nouvelles, separateur};

pub(in crate::app) fn poser(dock: &mut Dock, left: &mut Vec<usize>, right: &mut Vec<usize>, top_left: &mut Vec<usize>, top_right: &mut Vec<usize>, icones: IndexIcones) {
    let IndexIcones { automatisations_icon_index, meteo_icon_index, verrouillage_icon_index, caracteres_icon_index, kaomoji_icon_index, proprietes_systeme_icon_index, scanner_icon_index, shaders_icon_index, phonetique_icon_index, maths_icon_index, lueurs_icon_index, textures_icon_index, quadrapassel_icon_index, lightsoff_icon_index, reversi_icon_index, bovo_icon_index, patience_icon_index, mascotte_icon_index, dns_icon_index, agenda_icon_index, batterie_icon_index, lecture_voix_icon_index, remappage_icon_index, ftp_icon_index, lecteur_icon_index, ascii_icon_index, rss_icon_index, taches_icon_index, equations_icon_index, etagere_icon_index, conjugaison_icon_index, .. } = icones;
    let nouvelles = nouvelles(icones);
    // ⭐ **LIGHTSOFF** (voir `win32::cef_lightsoff`) — DEMANDE
    // (2026-11-08) : « dans Intégrés ». Même migration à drapeau, ANCRÉE SUR
    // « Quadrapassel » ; sinon en fin d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::LIGHTSOFF_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], lightsoff_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == quadrapassel_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, lightsoff_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::LIGHTSOFF_INTEGRES, true);
    }
    // ⭐ **REVERSI** (voir `win32::cef_reversi`) — DEMANDE
    // (2026-11-10) : « lagno ». Même migration à drapeau, ANCRÉE SUR
    // « Lights Off » ; sinon en fin d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::REVERSI_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], reversi_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == lightsoff_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, reversi_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::REVERSI_INTEGRES, true);
    }
    // ⭐ **BOVO** (voir `win32::cef_bovo`) — DEMANDE
    // (2026-11-10) : « une applet pour le jeu bovo de kde ». Même
    // migration à drapeau, ANCRÉE SUR « Reversi » ; sinon en fin
    // d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::BOVO_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], bovo_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == reversi_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, bovo_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::BOVO_INTEGRES, true);
    }
    // ⭐ **PATIENCE** (voir `win32::cef_patience`) — DEMANDE
    // (2026-11-10) : « une applet pour kpatience de kde ». Même
    // migration à drapeau, ANCRÉE SUR « Bovo » ; sinon en fin
    // d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::PATIENCE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], patience_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == bovo_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, patience_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::PATIENCE_INTEGRES, true);
    }
    // ⭐ **MASCOTTE** (voir `win32::mascotte`) — DEMANDE (2026-11-14).
    // Même migration à drapeau, ANCRÉE SUR « Patience » ; sinon en fin
    // d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::MASCOTTE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], mascotte_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == patience_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, mascotte_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::MASCOTTE_INTEGRES, true);
    }
    // ⭐ **DNS** (voir `win32::cef_dns`) — DEMANDE (2026-11-22). Même
    // migration à drapeau, ANCRÉE SUR « Mascotte » ; sinon en fin
    // d'Intégrés (le 2ᵉ séparateur).
    if !config::load_bool_setting(config::DNS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], dns_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == mascotte_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, dns_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::DNS_INTEGRES, true);
    }
    // ⭐ **AGENDA PARTAGÉ** (voir `win32::cef_agenda`) — DEMANDE (2026-11-30). Même
    // migration à drapeau, ANCRÉE SUR « DNS » ; sinon en fin d'Intégrés.
    if !config::load_bool_setting(config::AGENDA_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], agenda_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == dns_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, agenda_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::AGENDA_INTEGRES, true);
    }
    // ⭐ **BATTERIE DES PÉRIPHÉRIQUES** (voir `win32::batterie_peripheriques`) — DEMANDE
    // (2026-12-03) : « à droite dans la barre du bas ». Même migration à drapeau,
    // ANCRÉE SUR « Agenda partagé » ; sinon en fin d'Intégrés.
    if !config::load_bool_setting(config::BATTERIE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], batterie_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == agenda_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, batterie_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::BATTERIE_INTEGRES, true);
    }
    // ⭐ **LECTURE À VOIX HAUTE** (voir `win32::lecture_voix`) — DEMANDE (2026-12-03). Même
    // migration à drapeau, ANCRÉE SUR LA BATTERIE (la dernière applet d'Intégrés, même
    // masquée) ; sinon en fin d'Intégrés.
    if !config::load_bool_setting(config::LECTURE_VOIX_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], lecture_voix_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == batterie_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, lecture_voix_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::LECTURE_VOIX_INTEGRES, true);
    }
    // ⭐ **REMAPPAGE DE TOUCHES** (voir `win32::remappage`) — DEMANDE (2026-12-04). Même
    // migration à drapeau, ANCRÉE SUR LA LECTURE À VOIX HAUTE ; sinon en fin d'Intégrés.
    if !config::load_bool_setting(config::REMAPPAGE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], remappage_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == lecture_voix_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, remappage_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::REMAPPAGE_INTEGRES, true);
    }
    // ⭐ **LE CLIENT FTP** (voir `win32::cef_ftp`, `win32::ftp`) — DEMANDE
    // EXPLICITE (2026-12-10) : « j'aimerais maintenant avoir une applet client
    // ftp ». Même migration à drapeau, ANCRÉE SUR LE REMAPPAGE DE TOUCHES (la
    // dernière applet posée dans Intégrés) ; sinon en fin d'Intégrés (le 2ᵉ
    // séparateur). ⚠️ LE RANG, JAMAIS LE NOM (voir la météo) : « Intégrés » est
    // le nom que l'UTILISATEUR a donné à sa zone.
    if !config::load_bool_setting(config::FTP_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], ftp_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == remappage_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, ftp_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::FTP_INTEGRES, true);
    }
    // ⭐ **LE LECTEUR DE LIVRES** (voir `win32::cef_lecteur`, `win32::lecteur`).
    // Même migration à drapeau, ANCRÉE SUR LE CLIENT FTP (la dernière applet
    // posée dans Intégrés) ; sinon en fin d'Intégrés (le 2ᵉ séparateur).
    // ⚠️ LE RANG, JAMAIS LE NOM : « Intégrés » est le nom que l'UTILISATEUR a
    // donné à sa zone.
    if !config::load_bool_setting(config::LECTEUR_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], lecteur_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == ftp_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, lecteur_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::LECTEUR_INTEGRES, true);
    }
    // ⭐ **L'APPLET « ASCII ART »** (voir `win32::cef_ascii`) : migration à drapeau, ANCRÉE SUR LE LECTEUR (la dernière
    // applet posée dans Intégrés) ; sinon en fin d'Intégrés. ⚠️ LE RANG, JAMAIS LE NOM.
    if !config::load_bool_setting(config::ASCII_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], ascii_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == lecteur_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, ascii_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::ASCII_INTEGRES, true);
    }
    // ⭐ **L'APPLET « FLUX RSS »** (voir `win32::cef_rss`) : migration à drapeau, ANCRÉE SUR LE ASCII (la dernière
    // applet posée dans Intégrés) ; sinon en fin d'Intégrés. ⚠️ LE RANG, JAMAIS LE NOM.
    if !config::load_bool_setting(config::RSS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], rss_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == ascii_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, rss_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::RSS_INTEGRES, true);
    }
    if !config::load_bool_setting(config::TACHES_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], taches_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == rss_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, taches_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::TACHES_INTEGRES, true);
    }
    if !config::load_bool_setting(config::EQUATIONS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], equations_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == taches_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, equations_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::EQUATIONS_INTEGRES, true);
    }
    if !config::load_bool_setting(config::ETAGERE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], etagere_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == equations_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, etagere_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::ETAGERE_INTEGRES, true);
    }
    if !config::load_bool_setting(config::CONJUGAISON_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], conjugaison_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == maths_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, conjugaison_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::CONJUGAISON_INTEGRES, true);
    }
    // VERROUILLER LA SESSION, dans la zone « Réglages » — DEMANDE EXPLICITE
    // (2026-10-05) : « une applet dans Réglages pour verrouiller la
    // session ». Même migration à drapeau, même place rendue.
    //
    // ⚠️ **LE RANG, JAMAIS LE NOM** : « Réglages » est le nom que
    // l'UTILISATEUR a donné à sa zone, et il n'existe nulle part dans le
    // code. Le 4ᵉ séparateur FERME la 3ᵉ zone — c'est tout ce qu'on sait
    // d'elle (voir `separateur`).
    if !config::load_bool_setting(config::VERROUILLAGE_REGLAGES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], verrouillage_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après les propriétés système (la dernière applet posée dans
        // Réglages) si elles sont dans cette barre ; sinon en fin de
        // Réglages.
        let place = match right.iter().position(|&index| index == proprietes_systeme_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 3),
        };
        right.insert(place, verrouillage_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::VERROUILLAGE_REGLAGES, true);
    }
    // LES CARACTÈRES, dans la zone « Intégrés » — DEMANDE EXPLICITE
    // (2026-10-06) : « dans les intégrés j'aimerais avoir une applet qui
    // permette de faire apparaître une fenêtre flottante […] ». Même
    // migration à drapeau, même place rendue.
    //
    // ⚠️ **LE RANG, JAMAIS LE NOM** (voir juste au-dessus) : « Intégrés » est
    // le nom que l'UTILISATEUR a donné à sa zone, et il n'existe nulle part
    // dans le code. Le 2ᵉ séparateur FERME la 1ʳᵉ zone.
    if !config::load_bool_setting(config::CARACTERES_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], caracteres_icon_index, &|index| est_espace(dock, index), &nouvelles);
        // Après la météo (la dernière applet posée dans Intégrés) si elle est
        // dans cette barre ; sinon en fin d'Intégrés.
        let place = match right.iter().position(|&index| index == meteo_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, caracteres_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::CARACTERES_INTEGRES, true);
    }
    // Kaomojis (voir `win32::kaomoji`) — MEME MIGRATION A DRAPEAU, meme
    // place rendue, et ANCRE SUR LES CARACTERES : c'est la dernière applet
    // posée dans Intégrés, donc la nouvelle se range juste après elle.
    if !config::load_bool_setting(config::KAOMOJI_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], kaomoji_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == caracteres_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, kaomoji_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::KAOMOJI_INTEGRES, true);
    }
    // ⭐ **L'APPLET SCANNER** (voir `win32::scanner`) — DEMANDE EXPLICITE
    // (2026-10-09) : « fais une applet Scanner avec NAPS2 », **dans la zone
    // Intégrés** (choix de l'utilisateur). MÊME MIGRATION À DRAPEAU, même
    // place rendue, et ANCRÉE SUR LES KAOMOJIS : c'est la dernière applet
    // posée dans Intégrés, donc la nouvelle se range juste après elle.
    //
    // ⛔ **VÉRIFIER QUE LE DRAPEAU N'A PAS DÉJÀ TOURNÉ AVANT DE DÉPLACER
    // L'ANCRAGE** : s'il existe, l'applet est déjà posée, et un drapeau
    // NEUF la poserait une SECONDE fois.
    if !config::load_bool_setting(config::SCANNER_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], scanner_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == kaomoji_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, scanner_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::SCANNER_INTEGRES, true);
    }
    // ⭐ **L'ÉDITEUR DE SHADERS** (voir `win32::cef_shaders`) — DEMANDE
    // EXPLICITE (2026-10-10). Même migration à drapeau, même place rendue, et
    // ANCRÉE SUR LE SCANNER : c'est la dernière applet posée dans Intégrés.
    if !config::load_bool_setting(config::SHADERS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], shaders_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == scanner_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, shaders_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::SHADERS_INTEGRES, true);
    }
    // ⭐ **LES SYMBOLES PHONÉTIQUES** (voir `win32::cef_phonetique`) — DEMANDE
    // EXPLICITE (2026-10-11). Même migration à drapeau, ANCRÉE SUR L'ÉDITEUR
    // DE SHADERS : c'est la dernière applet posée dans Intégrés.
    if !config::load_bool_setting(config::PHONETIQUE_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], phonetique_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == shaders_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, phonetique_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::PHONETIQUE_INTEGRES, true);
    }
    // ⭐ **LES SYMBOLES MATHÉMATIQUES** (voir `win32::cef_maths`) — DEMANDE
    // EXPLICITE (2026-10-12) : « dans la zone intégrés ». Même migration à
    // drapeau, ANCRÉE SUR LES SYMBOLES PHONÉTIQUES, ses jumeaux.
    if !config::load_bool_setting(config::MATHS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], maths_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == phonetique_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, maths_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::MATHS_INTEGRES, true);
    }
    // ⭐ **L'ÉDITEUR DES LUEURS** (voir `win32::cef_lueurs`) — DEMANDE
    // EXPLICITE (2026-10-14) : « une applet dans la zone intégrée ». Même
    // migration à drapeau, ANCRÉE SUR LES SYMBOLES MATHÉMATIQUES.
    if !config::load_bool_setting(config::LUEURS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], lueurs_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == maths_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, lueurs_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::LUEURS_INTEGRES, true);
    }
    // ⭐ **L'ÉDITEUR DES TEXTURES** (voir `win32::cef_textures`) — DEMANDE
    // EXPLICITE (2026-10-15) : « une applet pour un dash ». Même migration à
    // drapeau, ANCRÉE SUR L'ÉDITEUR DES LUEURS.
    if !config::load_bool_setting(config::TEXTURES_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], textures_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = match right.iter().position(|&index| index == lueurs_icon_index) {
            Some(position) => position + 1,
            None => separateur(dock, &right, 1),
        };
        right.insert(place, textures_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::TEXTURES_INTEGRES, true);
    }
    // LES AUTOMATISATIONS, dans la zone « Intégrés » — DÉFAUT SIGNALÉ
    // (2026-10-16) : posées d'abord dans Réglages, « elle devrait être dans
    // la zone intégrés de la barre de droite, c'est sa place par défaut ».
    // Même migration à drapeau, même place rendue ; en fin d'Intégrés (le
    // 2ᵉ séparateur, voir la météo).
    if !config::load_bool_setting(config::AUTOMATISATIONS_INTEGRES) {
        ceder_la_place([&mut *left, &mut *right, &mut *top_left, &mut *top_right], automatisations_icon_index, &|index| est_espace(dock, index), &nouvelles);
        let place = separateur(dock, &right, 1);
        right.insert(place, automatisations_icon_index);
        config::save_icon_order(&left, &right, &top_left, &top_right);
        config::save_bool_setting(config::AUTOMATISATIONS_INTEGRES, true);
    }
}
