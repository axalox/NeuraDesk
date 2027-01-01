//! Le routage d’un clic simple.

use super::*;

/// À chaque icône son geste.
pub(super) fn aiguiller(c: &Contexte<'_>, dynamic_notified: &mut Vec<Vec<String>>, tray_entries: &mut Vec<crate::win32::tray_icons::TrayIcon>, sous_dock_open_for: &mut Option<usize>, clipboard_history: &mut Vec<clipboard::ClipboardEntry>, dates: &mut Vec<config::DatePersonnalisee>, rappels_fetes: &mut Vec<config::RappelFete>, notes: &mut Vec<crate::win32::notes::Note>, dash_screen: &mut Option<String>, clipboard_screen: &mut Option<String>, calendar_screen: &mut Option<String>, minuteur_screen: &mut Option<String>, surveillance_screen: &mut Option<String>, scanner_screen: &mut Option<String>, shaders_screen: &mut Option<String>, lueurs_screen: &mut Option<String>, textures_screen: &mut Option<String>, moniteur_screen: &mut Option<String>, calculatrice_screen: &mut Option<String>, recherche_screen: &mut Option<String>, automatisations_screen: &mut Option<String>, meteo_screen: &mut Option<String>, aide_screen: &mut Option<String>, ssh_screen: &mut Option<String>, ftp_screen: &mut Option<String>, lecteur_screen: &mut Option<String>, ascii_screen: &mut Option<String>, rss_screen: &mut Option<String>, taches_screen: &mut Option<String>, equations_screen: &mut Option<String>, terminal_screen: &mut Option<String>, notes_screen: &mut Option<String>, editeur_screen: &mut Option<String>, settings_screen: &mut Option<String>, pinned_apps: &mut Vec<config::PinnedApp>, pinned_process_names: &mut Vec<String>, elements: &mut Vec<config::ElementBarre>, pinned_notified: &mut Vec<Vec<String>>, winpin_notified: &mut Vec<Vec<String>>, emplacements_dossiers: &mut EmplacementsDossiers, pending_dark_mode: &mut Option<bool>, phase_capture: &mut Option<PhaseCapture>, secondary_screen_scales: &mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>, active_dock: &mut Dock, index: usize) {
    let Contexte { hwnd, primary_dock_clicked, gfx, dynamic_icon_base, tray_icon_base, winpin_icon_base, bottom_thickness, .. } = *c;
    let IndexIcones { power_icon_index, topbar_terminal_icon_index, sound_icon_index, network_icon_index, voicemeeter_icon_index, notes_icon_index, theme_toggle_icon_index, night_light_icon_index, printer_icon_index, calendar_icon_index, image_editor_icon_index, screen_capture_icon_index, minuteur_icon_index, surveillance_icon_index, windows_update_icon_index, device_manager_icon_index, display_settings_icon_index, calculatrice_icon_index, ssh_icon_index, couleurs_icon_index, optional_features_icon_index, notifications_icon_index, recherche_icon_index, automatisations_icon_index, meteo_icon_index, verrouillage_icon_index, caracteres_icon_index, kaomoji_icon_index, aide_icon_index, proprietes_systeme_icon_index, scanner_icon_index, shaders_icon_index, phonetique_icon_index, maths_icon_index, lueurs_icon_index, textures_icon_index, narrateur_icon_index, loupe_icon_index, moniteur_icon_index, observateur_evenements_icon_index, enregistrer_icon_index, clavier_icon_index, jeu2048_icon_index, cinq_ou_plus_icon_index, quadrapassel_icon_index, lightsoff_icon_index, reversi_icon_index, bovo_icon_index, patience_icon_index, mascotte_icon_index, dns_icon_index, agenda_icon_index, batterie_icon_index, lecture_voix_icon_index, remappage_icon_index, ftp_icon_index, lecteur_icon_index, ascii_icon_index, rss_icon_index, taches_icon_index, equations_icon_index, etagere_icon_index, conjugaison_icon_index, .. } = c.icones;
    match index {
    SETTINGS_ICON_INDEX => {
        dashs::reglages(c, settings_screen, secondary_screen_scales);
    }
    CLIPBOARD_VIEWER_ICON_INDEX => {
        dashs::presse_papiers(c, clipboard_history, clipboard_screen, secondary_screen_scales);
    }
    APP_ICON_INDEX => {
        dashs::tableau_de_bord(c, dash_screen, secondary_screen_scales);
    }
    // Cinq icônes autrefois câblées en dur dans la barre du
    // haut (voir `power_icon_index` et consorts, doc
    // détaillée à leur calcul plus haut) — PAS des `const`
    // (leur index dépend de `capacite_epingles`, connu
    // seulement à l'exécution), d'où des gardes de motif
    // (`_ if index == ...`) plutôt que des motifs littéraux
    // comme les icônes intégrées ci-dessus. Chacune ouvre le
    // même popup qu'avant, ancré sous SON PROPRE rectangle
    // COURANT (voir `Dock::icon_rect`, déjà zone-aware — plus
    // besoin de `RightGroupRects`, retirée avec ce système).
    _ if index == power_icon_index => {
        menus::power(c, active_dock);
    }
    _ if index == topbar_terminal_icon_index => {
        panneaux::topbar_terminal(c, terminal_screen, secondary_screen_scales);
    }
    _ if index == sound_icon_index => {
        menus::sound(c, active_dock);
    }
    _ if index == network_icon_index => {
        menus::network(c, active_dock);
    }
    _ if index == voicemeeter_icon_index => {
        menus::voicemeeter(c, active_dock);
    }
    _ if index == notes_icon_index => {
        dashs::notes(c, notes, notes_screen);
    }
    _ if index == theme_toggle_icon_index => {
        systeme::theme_toggle(pending_dark_mode);
    }
    _ if index == night_light_icon_index => {
        systeme::night_light();
    }
    _ if index == printer_icon_index => {
        systeme::printer();
    }
    _ if index == calendar_icon_index => {
        panneaux::calendar(c, dates, rappels_fetes, calendar_screen, secondary_screen_scales);
    }
    _ if index == image_editor_icon_index => {
        panneaux::image_editor(c, editeur_screen);
    }
    _ if index == screen_capture_icon_index => {
        panneaux::screen_capture(c, editeur_screen, phase_capture);
    }
    _ if index == minuteur_icon_index => {
        panneaux::minuteur(c, minuteur_screen, secondary_screen_scales);
    }
    _ if index == ssh_icon_index => {
        panneaux::ssh(c, ssh_screen, secondary_screen_scales);
    }
    _ if index == ftp_icon_index => {
        panneaux::ftp(c, ftp_screen, secondary_screen_scales);
    }
    _ if index == lecteur_icon_index => {
        panneaux::lecteur(c, lecteur_screen, secondary_screen_scales);
    }
    _ if index == ascii_icon_index => {
        panneaux::ascii(c, ascii_screen, secondary_screen_scales);
    }
    _ if index == rss_icon_index => {
        panneaux::rss(c, rss_screen, secondary_screen_scales);
    }
    _ if index == taches_icon_index => {
        panneaux_outils::taches(c, taches_screen, secondary_screen_scales);
    }
    _ if index == equations_icon_index => {
        panneaux_outils::equations(c, equations_screen, secondary_screen_scales);
    }
    _ if index == couleurs_icon_index => {
        fenetres::couleurs(c);
    }
    _ if index == calculatrice_icon_index => {
        panneaux_outils::calculatrice(c, calculatrice_screen, secondary_screen_scales);
    }
    _ if index == recherche_icon_index => {
        panneaux_outils::recherche(c, recherche_screen, secondary_screen_scales);
    }
    _ if index == automatisations_icon_index => {
        panneaux_outils::automatisations(c, automatisations_screen, secondary_screen_scales);
    }
    _ if index == aide_icon_index => {
        panneaux_outils::aide(c, aide_screen, secondary_screen_scales);
    }
    _ if index == meteo_icon_index => {
        panneaux_outils::meteo(c, meteo_screen, secondary_screen_scales);
    }
    _ if index == caracteres_icon_index => {
        fenetres::caracteres(c);
    }
    _ if index == kaomoji_icon_index => {
        fenetres::kaomoji(c);
    }
    _ if index == phonetique_icon_index => {
        fenetres::phonetique(c);
    }
    _ if index == maths_icon_index => {
        fenetres::maths(c);
    }
    _ if index == conjugaison_icon_index => {
        let rect = crate::win32::cef_conjugaison::rect_pour_ecran_primaire();
        crate::win32::cef_conjugaison::toggle(rect, &gfx);
    }
    _ if index == shaders_icon_index => {
        panneaux_outils::shaders(c, shaders_screen, secondary_screen_scales);
    }
    _ if index == lueurs_icon_index => {
        panneaux_outils::lueurs(c, lueurs_screen, secondary_screen_scales);
    }
    _ if index == textures_icon_index => {
        panneaux_outils::textures(c, textures_screen, secondary_screen_scales);
    }
    _ if index == moniteur_icon_index => {
        panneaux_outils::moniteur(c, moniteur_screen, secondary_screen_scales);
    }
    _ if index == verrouillage_icon_index => {
        systeme::verrouillage(c);
    }
    _ if index == notifications_icon_index => {
        // NOTIFICATIONS — une ACTION : ouvrir le centre de
        // notifications de Windows.
        crate::win32::centre_notifications::ouvrir();
    }
    _ if index == optional_features_icon_index => {
        // FONCTIONNALITÉS FACULTATIVES — une ACTION, comme les
        // réglages de l'écran : ouvrir la page des Paramètres.
        crate::win32::fonctionnalites_facultatives::ouvrir();
    }
    _ if index == display_settings_icon_index => {
        // RÉGLAGES DE L'ÉCRAN — une ACTION, comme Windows
        // Update : ouvrir la page des Paramètres.
        crate::win32::reglages_ecran::ouvrir();
    }
    _ if index == device_manager_icon_index => {
        // GESTIONNAIRE DE PÉRIPHÉRIQUES — une ACTION, comme
        // Windows Update : ouvrir la console MMC.
        crate::win32::gestionnaire_peripheriques::ouvrir();
    }
    _ if index == observateur_evenements_icon_index => {
        fenetres::observateur_evenements();
    }
    _ if index == enregistrer_icon_index => {
        fenetres::enregistrer(c);
    }
    _ if index == clavier_icon_index => {
        fenetres::clavier();
    }
    _ if index == jeu2048_icon_index => {
        // 2048 (DEMANDE, 2026-11-07) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_jeu2048::rect_pour_ecran_primaire();
        crate::win32::cef_jeu2048::toggle(rect, &gfx);
    }
    _ if index == cinq_ou_plus_icon_index => {
        // CINQ OU PLUS (DEMANDE, 2026-11-07) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_cinq_ou_plus::rect_pour_ecran_primaire();
        crate::win32::cef_cinq_ou_plus::toggle(rect, &gfx);
    }
    _ if index == quadrapassel_icon_index => {
        // QUADRAPASSEL (DEMANDE, 2026-11-07) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_quadrapassel::rect_pour_ecran_primaire();
        crate::win32::cef_quadrapassel::toggle(rect, &gfx);
    }
    _ if index == lightsoff_icon_index => {
        // LIGHTSOFF (DEMANDE, 2026-11-08) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_lightsoff::rect_pour_ecran_primaire();
        crate::win32::cef_lightsoff::toggle(rect, &gfx);
    }
    _ if index == reversi_icon_index => {
        // REVERSI (DEMANDE, 2026-11-10) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_reversi::rect_pour_ecran_primaire();
        crate::win32::cef_reversi::toggle(rect, &gfx);
    }
    _ if index == bovo_icon_index => {
        // BOVO (DEMANDE, 2026-11-10) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_bovo::rect_pour_ecran_primaire();
        crate::win32::cef_bovo::toggle(rect, &gfx);
    }
    _ if index == patience_icon_index => {
        // PATIENCE (DEMANDE, 2026-11-10) — une FENÊTRE de jeu.
        let rect = crate::win32::cef_patience::rect_pour_ecran_primaire();
        crate::win32::cef_patience::toggle(rect, &gfx);
    }
    _ if index == mascotte_icon_index => {
        // MASCOTTE (DEMANDE, 2026-11-14) — une BASCULE :
        // la fenêtre en couches apparaît ou disparaît.
        crate::win32::mascotte::basculer();
    }
    _ if index == etagere_icon_index => crate::win32::cef_etagere::toggle(&gfx),
    _ if index == dns_icon_index => {
        // DNS (DEMANDE, 2026-11-22) — une FENÊTRE.
        let rect = crate::win32::cef_dns::rect_pour_ecran_primaire();
        crate::win32::cef_dns::toggle(rect, &gfx);
    }
    _ if index == agenda_icon_index => {
        // AGENDA PARTAGÉ (DEMANDE, 2026-11-30) — une FENÊTRE.
        let rect = crate::win32::cef_agenda::rect_pour_ecran_primaire();
        crate::win32::cef_agenda::toggle(rect, &gfx);
    }
    _ if index == batterie_icon_index => {
        // BATTERIE DES PÉRIPHÉRIQUES (DEMANDE, 2026-12-03) — une ACTION :
        // relire les niveaux tout de suite (le détail est dans l'infobulle).
        crate::win32::batterie_peripheriques::actualiser();
    }
    _ if index == lecture_voix_icon_index => {
        systeme::lecture_voix(c, settings_screen, secondary_screen_scales);
    }
    _ if index == remappage_icon_index => {
        systeme::remappage(c, settings_screen, secondary_screen_scales);
    }
    _ if index == windows_update_icon_index => {
        // WINDOWS UPDATE — une ACTION, comme la file
        // d'impression : ouvrir la page des Paramètres.
        crate::win32::windows_update::ouvrir();
    }
    _ if index == proprietes_systeme_icon_index => {
        // PROPRIÉTÉS SYSTÈME — une ACTION, comme les
        // réglages de l'écran : ouvrir `sysdm.cpl`.
        crate::win32::proprietes_systeme::ouvrir();
    }
    _ if index == narrateur_icon_index => {
        // LE NARRATEUR — une ACTION : le démarrer s'il est
        // arrêté, l'arrêter s'il tourne.
        crate::win32::narrateur::basculer();
    }
    _ if index == loupe_icon_index => {
        // LA LOUPE — une ACTION : ouvrir `Magnify.exe`.
        crate::win32::loupe_windows::ouvrir();
    }
    _ if index == surveillance_icon_index => {
        panneaux::surveillance(c, surveillance_screen, secondary_screen_scales);
    }
    // ⭐ **L'APPLET SCANNER** (voir `win32::scanner`) — un
    // PANNEAU, comme la surveillance juste au-dessus : le
    // même chemin de placement, la même échelle d'écran.
    _ if index == scanner_icon_index => {
        panneaux::scanner(c, scanner_screen, secondary_screen_scales);
    }
    _ if primary_dock_clicked && index >= PINNED_ICON_BASE && index < power_icon_index => {
        applications::epingle(pinned_apps, pinned_process_names, pinned_notified, index);
    }
    // LE BOUTON « + » DE LA BARRE DU BAS — testé AVANT la
    // plage des dossiers : il est à `base + count`, donc
    // `dossier_slot` le refuse, mais le nommer ici dit
    // l'intention plutôt que de compter sur un `None`.
    _ if primary_dock_clicked && active_dock.is_plus_dossier(index) => {
        ajouter_un_dossier(&mut *elements, &mut vivants_dossiers(&mut *active_dock, &mut *emplacements_dossiers, &gfx, bottom_thickness), hwnd);
    }
    // UN RACCOURCI DE DOSSIER : OUVRE LE DASH DOSSIER.
    //
    // DEMANDE (2026-11-14) : « je voudrais que les dossiers
    // de la barre du bas ouvrent le dash depuis le clic
    // gauche et non pas en survolant les icones ». Le clic
    // ouvrait l'Explorateur ; le panneau a son bouton pour
    // ça. La décision est dans `cef_sous_dock::geste_du_clic`.
    _ if primary_dock_clicked && active_dock.dossier_slot(index).is_some() => {
        dossiers::raccourci(c, sous_dock_open_for, elements, active_dock, index);
    }
    // **CLIC GAUCHE SUR UNE ICÔNE DE NOTIFICATION → LA
    // VRAIE ICÔNE DE LA BARRE DES TÂCHES EST DÉCLENCHÉE** —
    // DEMANDE EXPLICITE (2026-10-06) : « lorsque je fais un
    // clic gauche sur une icône de la zone de notification de
    // l'app, l'icône de la zone de notification de la barre
    // des tâches de Windows reçoive un double clic gauche ».
    //
    // ⛔ **CE BRAS N'EXISTAIT PAS** : un clic gauche sur une
    // icône de notification tombait sur le `_` final
    // (« icône #N cliquée ») et ne faisait RIEN. Le clic droit
    // avait le sien depuis le 2026-09-25.
    //
    // **LE MÊME CHEMIN QUE LE CLIC DROIT** — UI Automation,
    // jamais une souris simulée (voir
    // `tray_icons::invoke_icon`, qui porte la mesure : les
    // 37 icônes de cette machine sont invocables).
    //
    // ⚠️ **LA BORNE HAUTE `dynamic_icon_base` EST OBLIGATOIRE**,
    // exactement comme au clic droit : la plage de
    // notification est créée SOUS la plage dynamique (voir
    // `Dock::set_tray_count`), donc tout index ≥
    // `dynamic_icon_base` est AUSSI ≥ sa base. Sans elle, ce
    // bras avalerait le clic gauche de TOUTE application
    // ouverte — c'est le défaut RÉEL du 2026-09-25, au clic
    // droit, et il se reproduirait ici à l'identique.
    _ if primary_dock_clicked
        && tray_icon_base.is_some_and(|base| index >= base)
        && dynamic_icon_base.is_none_or(|base| index < base) =>
    {
        applications::notification(c, tray_entries, index);
    }
    // Épingles de la VRAIE barre des tâches Windows
    // (voir `win32::taskbar_pins`) — même geste que les
    // épinglés NeuraDesk ci-dessus : basculer si c'est
    // ouvert, lancer sinon.
    // Applications OUVERTES non épinglées (voir
    // `unlisted_open_apps`) — rejointes par leur nom
    // d'exécutable, exactement comme une épingle de
    // bureau : `focus_or` bascule, ou cycle entre les
    // fenêtres s'il y en a plusieurs.
    _ if primary_dock_clicked && dynamic_icon_base.is_some_and(|base| index >= base) => {
        applications::ouverte(c, dynamic_notified, active_dock, index);
    }
    _ if primary_dock_clicked && index >= winpin_icon_base => {
        applications::barre_des_taches(c, winpin_notified, index);
    }
    _ => println!("[neuradesk] icône #{index} cliquée"),
    }
}
