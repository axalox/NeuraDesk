//! Les bascules et réglages du système.

use super::*;

/// Clic sur l’icône : remappage.
pub(super) fn remappage(c: &Contexte<'_>, settings_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // REMAPPAGE DE TOUCHES (DEMANDE, 2026-12-04) — une BASCULE. Sans règle
    // rien ne s'allume : les Réglages s'ouvrent sur la rubrique.
    if !crate::win32::remappage::basculer() {
        *settings_screen = target_device_name.clone();
        crate::win32::cef_settings::set_screen_scale_override(
            secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
            crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
        );
        crate::win32::cef_settings::ouvrir_sur_rubrique(
            crate::win32::remappage::RUBRIQUE,
            dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
            &gfx,
        );
    }
}

/// Clic sur l’icône : lecture voix.
pub(super) fn lecture_voix(c: &Contexte<'_>, settings_screen: &mut Option<String>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>) {
    let Contexte { hwnd, target_device_name, active_layout, active_hwnd, gfx, .. } = *c;
    // LECTURE À VOIX HAUTE (DEMANDE, 2026-12-03) — une BASCULE. Sans
    // moteur installé elle n'allume rien en silence : les Réglages
    // s'ouvrent sur la rubrique d'installation.
    if crate::win32::lecture_voix::basculer() == crate::win32::lecture_voix::Bascule::NonInstalle {
        *settings_screen = target_device_name.clone();
        crate::win32::cef_settings::set_screen_scale_override(
            secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_REGLAGES_CONTENU),
            crate::win32::dpi::ratio_dpi_de_l_ecran(hwnd),
        );
        crate::win32::cef_settings::ouvrir_sur_rubrique(
            crate::win32::lecture_voix::RUBRIQUE,
            dash_rect_for_hwnd(hwnd_screen_origin(active_hwnd), active_layout, active_hwnd),
            &gfx,
        );
    }
}

/// Clic sur l’icône : verrouillage.
pub(super) fn verrouillage(c: &Contexte<'_>) {
    let Contexte { active_hwnd, .. } = *c;
    // VERROUILLER LA SESSION (DEMANDE EXPLICITE, 2026-10-05)
    // — une ACTION, et de la famille des APPELS WIN32
    // DIRECTS comme le thème et l'éclairage nocturne :
    // ni popup, ni dash, ni `explorer.exe`.
    //
    // ⚠️ **ELLE DEMANDE CONFIRMATION, LE MENU ALIMENTATION
    // NON** — choix de l'utilisateur, daté dans
    // `win32::power::verrouiller_avec_confirmation`. Le
    // `hwnd` ne sert QU'À la boîte de dialogue : ni
    // confirmation ni privilège ne sont nécessaires pour
    // verrouiller.
    //
    // Le journal dit laquelle des deux issues a eu lieu —
    // c'est la seule trace de ce geste, et c'est ce qui
    // permet de vérifier la confirmation sans verrouiller
    // la session de quelqu'un pour de vrai.
    if crate::win32::power::verrouiller_avec_confirmation(active_hwnd) {
        crate::diag!("applet verrouillage : confirme, session verrouillee");
    } else {
        crate::diag!("applet verrouillage : confirmation refusee, rien fait");
    }
}

/// Clic sur l’icône : printer.
pub(super) fn printer() {
    // FILE D'IMPRESSION — une ACTION, pas un état : rien à
    // relire et rien à repeindre, contrairement aux deux
    // bascules ci-dessus. On journalise AVANT de lancer, pour
    // que le journal dise le clic même si la commande échoue :
    // elle est best-effort (voir `win32::printer`).
    crate::diag!("file d'impression : ouverture demandee");
    crate::win32::printer::open_queue();
}

/// Clic sur l’icône : night light.
pub(super) fn night_light() {
    // ÉCLAIRAGE NOCTURNE — même forme que la bascule de thème
    // ci-dessus, à une différence près : **RIEN À REPEINDRE
    // CHEZ NOUS**. Le filtre bleu ne change aucune de nos
    // couleurs, donc pas de `pending_dark_mode` ici.
    //
    // **EN CAS DE REFUS, ON NE TOUCHE À RIEN** : blob
    // illisible, forme inattendue ou écriture refusée (voir
    // `win32::night_light::toggle`) — le journal le dit, et
    // l'écran de l'utilisateur n'a pas bougé.
    match crate::win32::night_light::toggle() {
        Some(allume) => crate::diag!(
            "eclairage nocturne bascule : allume = {allume}"
        ),
        None => crate::diag!(
            "bascule de l'eclairage nocturne REFUSEE (blob illisible ou registre non ecrit) — rien n'a ete change"
        ),
    }
}

/// Clic sur l’icône : theme toggle.
pub(super) fn theme_toggle(pending_dark_mode: &mut Option<bool>) {
    // BASCULE DU THÈME CLAIR/SOMBRE DE WINDOWS —
    // DEMANDE EXPLICITE : « une icône dans la zone
    // réglage de la barre de droite qui permette de
    // basculer entre les thèmes sombre et clair de
    // Windows en un clic ».
    //
    // **LE SEUL BRAS DE CE `match` QUI N'OUVRE NI
    // POPUP NI DASH** : il n'y a rien à afficher,
    // seulement un réglage système à écrire.
    //
    // **EN CAS DE REFUS, ON NE TOUCHE À RIEN**
    // (stratégie de groupe, voir
    // `theme::toggle_dark_mode`) : repeindre le dock
    // sur un thème que Windows n'a pas pris
    // afficherait un état qui n'existe pas.
    match crate::win32::theme::toggle_dark_mode() {
        Some(dark) => {
            // Le rendez-vous avec l'application
            // réelle, plus bas — ici, `active_dock`
            // emprunte `dock` et `secondary_docks`
            // pour toute la durée de son usage, donc
            // y écrire le mode sombre des instances
            // ne compile pas.
            *pending_dark_mode = Some(dark);
            crate::diag!("thème Windows basculé : mode sombre = {dark}");
        }
        None => crate::diag!(
            "bascule du thème REFUSÉE (registre non écrit) — rien n'a été changé"
        ),
    }
}
