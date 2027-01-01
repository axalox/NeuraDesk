//! L’appui du clic GAUCHE (`Event::MouseDown`), sorti d’`app::run`.

use super::*;

mod note;
mod cloche;
mod horloge;

/// Ce que l’appui lit et modifie dans la boucle de `app::run`.
pub(super) struct ClicAppui<'a> {
    pub(super) gfx: &'a GfxDevice,
    pub(super) features: Features,
    pub(super) clock_texture: &'a Option<(Texture, f32, f32)>,
    pub(super) topbar_hover: &'a dock::HoverAnimator,
    pub(super) clock_hover: &'a dock::HoverAnimator,
    pub(super) bell_hover: &'a dock::HoverAnimator,
    pub(super) note_hover: &'a dock::HoverAnimator,
    pub(super) minuteur_hover: &'a dock::HoverAnimator,
    pub(super) masque_hover: &'a dock::HoverAnimator,
    pub(super) reglages_hover: &'a dock::HoverAnimator,
    pub(super) rec_hover: &'a dock::HoverAnimator,
    pub(super) dots_hover: &'a dock::HoverAnimator,
    pub(super) dates: &'a [config::DatePersonnalisee],
    pub(super) rappels_fetes: &'a [config::RappelFete],
    pub(super) notes: &'a [crate::win32::notes::Note],
    pub(super) secondary_screen_scales: &'a std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>,
    pub(super) virtual_desktops: &'a mut Option<desktops::VirtualDesktops>,
    pub(super) media_is_playing: &'a mut bool,
    pub(super) settings_screen: &'a mut Option<String>,
    pub(super) minuteur_screen: &'a mut Option<String>,
    pub(super) demande_masquage: &'a mut Option<windows::Win32::Foundation::RECT>,
    pub(super) secondary_docks: &'a mut Vec<SecondaryDock>,
    pub(super) dock: &'a mut Dock,
    pub(super) layout: &'a DockLayout,
}

/// Ce que les gestes LISENT, une fois la barre visée résolue.
pub(super) struct Contexte<'a> {
    pub(super) hwnd: HWND,
    pub(super) active_layout: &'a DockLayout,
    pub(super) gfx: &'a GfxDevice,
    pub(super) dates: &'a [config::DatePersonnalisee],
    pub(super) rappels_fetes: &'a [config::RappelFete],
    pub(super) notes: &'a [crate::win32::notes::Note],
    pub(super) secondary_screen_scales: &'a std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>,
    pub(super) clock_device_name: &'a Option<String>,
    pub(super) clock_size: Option<(f32, f32)>,
}

pub(super) fn traiter(x: f32, y: f32, hwnd: HWND, etat: ClicAppui<'_>) {
    let ClicAppui {
        gfx,
        features,
        clock_texture,
        topbar_hover,
        clock_hover,
        bell_hover,
        note_hover,
        minuteur_hover,
        masque_hover,
        reglages_hover,
        rec_hover,
        dots_hover,
        dates,
        rappels_fetes,
        notes,
        secondary_screen_scales,
        virtual_desktops,
        media_is_playing,
        settings_screen,
        minuteur_screen,
        demande_masquage,
        secondary_docks,
        dock,
        layout,
    } = etat;
    // Résout l'instance de dock ayant reçu CE clic (barre
    // PRIMAIRE ou copie sur un écran secondaire, voir
    // `SecondaryDock`) d'après le HWND réel de l'évènement —
    // même principe que `Event::RightClick` plus bas (déjà en
    // place) : sans ça, `Dock::icon_at` (toujours appelé sur
    // LE dock primaire jusqu'ici) ne reconnaissait jamais un
    // HWND secondaire, donc aucune icône n'y était cliquable
    // — BUG RÉEL SIGNALÉ ("je veux pouvoir afficher les
    // dashs sur les interfaces secondaires également"). Les
    // widgets de la barre du haut qui suivent (média,
    // horloge, pastilles de bureaux virtuels) sont
    // désormais AUSSI cliquables sur un écran SECONDAIRE
    // (DEMANDE EXPLICITE : "je voudrais que soit présents
    // les pastilles de bureaux virtuels, le controle
    // medias... dans l'interface secondaire") — l'état
    // (bureau virtuel actif, lecture en cours) reste
    // GLOBAL, partagé par toutes les instances (voir
    // `virtual_desktops`/`media::*`, pas de notion
    // "par écran" côté Windows), seuls `active_layout`/
    // l'activation de la fonctionnalité suivent, eux, LA
    // BONNE instance (voir `media_enabled`/`desktop_dots_
    // enabled` ci-dessous, même principe que `clock_enabled`).
    let secondary_index = secondary_docks.iter().position(|m| m.window.hwnd == hwnd);
    // Capturé AVANT `active_dock`/`active_layout` ci-dessous
    // (voir leur doc) : une fois vivants, ils empruntent
    // `secondary_docks[i]` pour toute la durée de leur usage
    // (dont l'appel à `content_scale_pour` dans la branche
    // horloge plus bas), un second emprunt — même immuable —
    // de `secondary_docks[i]` ne compile alors plus (`Index`
    // empruntant tout le `Vec`, voir le commentaire suivant).
    let clock_device_name = secondary_index.map(|i| secondary_docks[i].window.device_name.clone());
    // Horloge : `clock_enabled`/`clock_size` résolus ICI,
    // AVANT `active_dock`/`active_layout` (voir leur doc
    // plus bas) — emprunter `secondary_docks[i]` une seconde
    // fois une fois `active_dock`/`active_layout` en vie
    // (un emprunt MUTABLE sur `secondary_docks[i].
    // dock_instance.dock`) ne compile pas, `Index`/
    // `IndexMut` empruntant tout le `Vec`, pas juste
    // l'élément `i` (voir `DockInstance::clock_size`, doc de
    // fonction, pour le pourquoi de cet accesseur dédié).
    let (clock_enabled, clock_size) = match secondary_index {
        Some(i) => (secondary_docks[i].dock_instance.features.clock, secondary_docks[i].dock_instance.clock_size()),
        None => (features.clock, clock_texture.as_ref().map(|(_, w, h)| (*w, *h))),
    };
    // LA CLOCHE DE RAPPEL : résolue ICI, pour la MÊME raison
    // d'emprunt que l'horloge juste au-dessus. Elle n'a pas de
    // « taille » propre — elle s'ancre sur l'horloge, donc
    // `clock_size` la sert aussi.
    //
    // ⚠️ **SON CLIC N'EST PAS GARDÉ PAR `clock_enabled`** : éteindre
    // l'horloge n'emporte pas la cloche (la texture du texte est
    // régénérée sans condition de fonctionnalité, donc la cloche garde
    // sa place à droite d'une horloge invisible — voir `bell_rect`).
    // La garder sous `clock_enabled` l'aurait fait disparaître avec
    // l'horloge, ce que rien n'annonce.
    let bell_enabled = match secondary_index {
        Some(i) => secondary_docks[i].dock_instance.features.bell,
        None => features.bell,
    };
    // L'ICÔNE DE NOTE : même résolution par écran, même raison
    // d'emprunt, et **pas gardée par `clock_enabled` non plus** —
    // elle s'ancre sur l'horloge, donc elle garde sa place à
    // gauche d'une horloge éteinte, comme la cloche à droite.
    let note_enabled = match secondary_index {
        Some(i) => secondary_docks[i].dock_instance.features.rappel_notes,
        None => features.rappel_notes,
    };
    // Même principe que `clock_enabled` juste au-dessus —
    // résolus AVANT `active_dock`/`active_layout` pour la
    // même raison d'emprunt.
    // `active_features` EN PLUS des deux drapeaux : l'icône
    // « afficher le bureau » et le décalage qu'elle impose aux
    // pastilles (voir `dots_left_offset`) ont besoin des
    // `Features` de l'écran RÉELLEMENT cliqué, comme
    // `active_dock`/`active_layout` juste au-dessus.
    let (media_enabled, desktop_dots_enabled, active_features) = match secondary_index {
        Some(i) => {
            let f = secondary_docks[i].dock_instance.features;
            (f.media, f.desktop_dots, f)
        }
        None => (features.media, features.desktop_dots, features),
    };
    let (active_dock, active_layout) = match secondary_index {
        Some(i) => {
            let m = &mut secondary_docks[i];
            (&mut m.dock_instance.dock, &m.dock_instance.layout)
        }
        None => (&mut *dock, layout),
    };
    // Décalage de la moitié GAUCHE de LA BONNE barre du haut
    // (voir `ui::dock::Dock::top_zone_widths`) — calculé sur la
    // barre CLIQUÉE, pour ancrer correctement média/pastilles sur un écran
    // SECONDAIRE, dont les icônes déposées dans sa propre
    // barre du haut peuvent occuper une largeur différente.
    let active_top_left_offset = active_dock.top_zone_widths(active_layout).0;
    // Échelles de survol des trois boutons média, pour les tests
    // de CLIC ci-dessous : elles doivent être celles avec
    // lesquelles les boutons sont DESSINÉS, sans quoi on
    // cliquerait sur un rectangle que personne ne voit.
    let topbar_scales =
        topbar_hit_scales(&topbar_hover, &clock_hover, &bell_hover, &note_hover, &minuteur_hover, &masque_hover, &reglages_hover, &rec_hover, secondary_index.is_none());
    let c = &Contexte {
        hwnd,
        active_layout,
        gfx,
        dates,
        rappels_fetes,
        notes,
        secondary_screen_scales,
        clock_device_name: &clock_device_name,
        clock_size,
    };
    if let Some(index) = active_dock.icon_at(x, y, active_layout, hwnd) {
        // Différé au relâchement (voir `Event::MouseUp`,
        // `ui::dock::IconDrag`) — le temps de savoir si ce
        // clic-maintenu deviendra un glisser (réordonnancement/
        // changement de barre, demande explicite) ou restera
        // un simple clic (lance l'application visée, voir
        // `DragOutcome::Clicked` plus bas — EXACTEMENT le même
        // routage qu'avant ce système, juste déplacé du
        // `MouseDown` immédiat à un `MouseUp` confirmé).
        active_dock.begin_potential_drag(index, x, y, hwnd);
    } else if media_enabled && topbar::media_previous_hit(x, y, active_layout, media_left_offset(active_dock.slot_widths(), active_top_left_offset), topbar_scales[0]) {
        media::previous();
    } else if media_enabled && topbar::media_play_pause_hit(x, y, active_layout, media_left_offset(active_dock.slot_widths(), active_top_left_offset), topbar_scales[1]) {
        media::play_pause();
        // Relecture immédiate : le prochain cycle périodique
        // (voir `SYS_MONITOR_REFRESH_INTERVAL`) mettrait à
        // jour l'icône avec jusqu'à 1s de retard sinon.
        *media_is_playing = media::now_playing().map(|n| n.is_playing).unwrap_or(*media_is_playing);
    } else if media_enabled && topbar::media_next_hit(x, y, active_layout, media_left_offset(active_dock.slot_widths(), active_top_left_offset), topbar_scales[2]) {
        media::next();
    } else if clock_enabled
        && clock_size.is_some_and(|(w, h)| {
            topbar::clock_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_CLOCK_INDEX])
        })
    {
        horloge::mini_calendrier(c);
    } else if bell_enabled
        // ⚠️ **UNE CLOCHE NON DESSINÉE N'EST PAS CLIQUABLE.** Sans
        // cette garde, une zone invisible resterait sensible : le
        // clic ouvrirait le panneau et acquitterait des rappels
        // que l'utilisateur ne voit pas — il aurait cliqué « dans
        // le vide » sur la barre. La même condition que le dessin
        // (voir `bell_render_instance`), et c'est la règle que
        // `rappels_du_jour` fixe pour TOUTE la cloche.
        && crate::win32::fetes::cloche_visible()
        && clock_size.is_some_and(|(w, h)| {
            topbar::bell_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_BELL_INDEX])
        })
    {
        cloche::ouvrir_et_acquitter(c);
    } else if note_enabled
        // ⚠️ **UNE ICÔNE NON DESSINÉE N'EST PAS CLIQUABLE** — même
        // règle que la cloche juste au-dessus, et même conséquence si
        // on l'oublie : une zone invisible resterait sensible et
        // ouvrirait le panneau Notes « dans le vide ».
        && crate::win32::fetes::note_visible()
        && clock_size.is_some_and(|(w, h)| {
            topbar::note_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_NOTE_INDEX])
        })
    {
        note::ouvrir_et_acquitter(c);
    } else if active_features.reglages_secours
        && clock_size.is_some_and(|(w, h)| {
            topbar::reglages_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_REGLAGES_INDEX])
        })
    {
        // **LE MÊME GESTE QUE L'ICÔNE RÉGLAGES** de la barre de
        // droite (voir `SETTINGS_ICON_INDEX`).
        //
        // ⛔ **« BARRE PRIMAIRE SEULEMENT » ÉTAIT FAUX — TROUVÉ EN
        // REVUE.** `features.reglages_secours` est posé pour CHAQUE
        // instance de dock, et l'icône est dessinée puis testée par
        // instance : cette branche s'atteint depuis un SECONDAIRE.
        // Or `settings_screen = None` fait retomber
        // `dash_screen_origin_layout` sur la PRIMAIRE à chaque frame
        // : **le panneau s'ouvre là où il va vivre**, et le ratio
        // qu'il lui faut est donc celui de la PRIMAIRE — 1.0.
        // Lui donner celui de l'écran CLIQUÉ (ce que je faisais)
        // ouvrait un panneau mal dimensionné sur la primaire.
        *settings_screen = None;
        crate::win32::cef_settings::set_screen_scale_override(None, 1.0);
        crate::win32::cef_settings::toggle(dash_rect_for_hwnd(hwnd_screen_origin(hwnd), active_layout, hwnd), &gfx);
    } else if let Some([ax, ay, aw, ah]) = clock_size
        .filter(|_| active_features.masque)
        .filter(|(w, h)| topbar::masque_hit(x, y, active_layout, *w, *h, topbar_scales[topbar::HOVER_MASQUE_INDEX]))
        .map(|(w, h)| topbar::masque_rect(active_layout, w, h))
    {
        // **L'APPLET DE MASQUAGE** : l'onglet reprendra la case AU
        // REPOS (pas la case grossie sous le curseur), en
        // coordonnées ÉCRAN — c'est elle que l'œil retrouve.
        let (ox, oy) = hwnd_screen_origin(hwnd);
        *demande_masquage = Some(windows::Win32::Foundation::RECT {
            left: ox + ax.round() as i32,
            top: oy + ay.round() as i32,
            right: ox + (ax + aw).round() as i32,
            bottom: oy + (ay + ah).round() as i32,
        });
    } else if crate::win32::enregistreur::en_cours()
        && clock_size.is_some_and(|(w, h)| {
            topbar::rec_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_REC_INDEX])
        })
    {
        // **LE CLIC SUR LE VOYANT ARRÊTE L'ENREGISTREMENT** — sans
        // rouvrir le panneau : la fin (fichier écrit ou erreur) s'y
        // lira à la prochaine ouverture, et le voyant le dit déjà en
        // cessant de clignoter. Pendant la fermeture, `arreter` ne
        // fait rien (rien à arrêter deux fois).
        crate::win32::enregistreur::arreter();
    } else if crate::win32::minuteur::sonne()
        // ⚠️ **UNE ICÔNE NON DESSINÉE N'EST PAS CLIQUABLE** — même
        // règle que la cloche et l'icône de note : elle n'existe que
        // tant que quelque chose sonne.
        && clock_size.is_some_and(|(w, h)| {
            topbar::minuteur_hit(x, y, active_layout, w, h, topbar_scales[topbar::HOVER_MINUTEUR_INDEX])
        })
    {
        // **LE CLIC ARRÊTE LA SONNERIE ET OUVRE LE PANNEAU** — la
        // leçon de l'icône de note : « un rappel qui sonne doit se
        // taire au geste le plus évident ». `ouvrir` et non `toggle` :
        // si le panneau est déjà ouvert à la main, le refermer ici
        // serait l'inverse du geste.
        crate::win32::minuteur::modifier(|m| m.arreter());
        *minuteur_screen = clock_device_name.clone();
        let origin = hwnd_screen_origin(hwnd);
        crate::win32::cef_minuteur::ouvrir(
            dash_rect_for_hwnd(origin, active_layout, hwnd),
            &gfx,
            content_scale_pour(hwnd, None, &secondary_screen_scales, None),
        );
    } else if let Some(index) = virtual_desktops
        .as_ref()
        .filter(|_| desktop_dots_enabled)
        .and_then(|vd| {
            topbar::desktop_dot_at(
                x,
                y,
                active_layout,
                vd.count,
                dots_left_offset(active_dock.slot_widths(), active_layout, &active_features, active_top_left_offset),
                active_dock.desktop_dot_size(),
                &dot_hover_scales(&dots_hover, &active_features, &virtual_desktops),
            )
        })
    {
        // Bascule immédiate (voir `win32::desktops::switch_to`) puis
        // relecture du nouvel état pour rafraîchir la pastille active
        // sans attendre le prochain cycle périodique.
        if let Some(vd) = &virtual_desktops {
            desktops::switch_to(vd.active_index, index);
        }
        *virtual_desktops = desktops::current();
    } else if active_features.show_desktop
        && topbar::show_desktop_hit(x, y, active_layout, active_top_left_offset, topbar_scales[topbar::HOVER_SHOW_DESKTOP_INDEX])
    {
        // Bascule « afficher le bureau » : cache toutes les fenêtres
        // ouvertes, ou les rétablit — même action que Win+D et que le
        // bouton du bord droit de la barre des tâches (voir
        // `win32::show_desktop`, doc de module, pour le choix d'API).
        crate::win32::show_desktop::toggle();
    }
}
