//! Le clic DROIT sur les barres (`Event::RightClick`), sorti d'`app::run`.

use super::*;

mod barre_haut;
mod applications;
mod zone_notification;
mod dossiers;
mod rubriques;
mod separateurs;
mod icones;
mod espaces_vide;
mod espaces;
mod zones;

/// Ce que le clic droit lit et modifie dans la boucle de `app::run`.
pub(super) struct ClicDroit<'a> {
    pub(super) window: &'a Window,
    pub(super) gfx: &'a GfxDevice,
    pub(super) features: Features,
    pub(super) open_windows: &'a [app_identity::OpenWindow],
    pub(super) dynamic_notified: &'a [Vec<String>],
    pub(super) dynamic_icon_base: &'a mut Option<usize>,
    pub(super) tray_entries: &'a [crate::win32::tray_icons::TrayIcon],
    pub(super) tray_icon_base: Option<usize>,
    pub(super) media_title_texture: &'a Option<(Texture, f32, f32)>,
    pub(super) tooltip_hovered_widget: Option<TopbarWidget>,
    pub(super) editeur_screen: &'a mut Option<String>,
    pub(super) settings_screen: &'a mut Option<String>,
    pub(super) pinned_apps: &'a [config::PinnedApp],
    pub(super) power_icon_index: usize,
    pub(super) sound_icon_index: usize,
    pub(super) network_icon_index: usize,
    pub(super) screen_capture_icon_index: usize,
    pub(super) enregistrer_icon_index: usize,
    pub(super) mascotte_icon_index: usize,
    pub(super) lecture_voix_icon_index: usize,
    pub(super) remappage_icon_index: usize,
    pub(super) conjugaison_icon_index: usize,
    pub(super) winpins: &'a [taskbar_pins::TaskbarPin],
    pub(super) dock: &'a mut Dock,
    pub(super) winpin_icon_base: usize,
    pub(super) elements: &'a mut Vec<config::ElementBarre>,
    pub(super) pinned_notified: &'a [Vec<String>],
    pub(super) winpin_notified: &'a [Vec<String>],
    pub(super) bottom_thickness: f32,
    pub(super) emplacements_dossiers: &'a mut EmplacementsDossiers,
    pub(super) phase_capture: &'a mut Option<PhaseCapture>,
    pub(super) secondary_screen_overrides: &'a mut SecondaryScreenOverrides,
    pub(super) secondary_screen_scales: &'a std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>,
    pub(super) secondary_docks: &'a mut Vec<SecondaryDock>,
    pub(super) layout: &'a DockLayout,
}

/// Ce que les gestes LISENT, une fois la barre visée résolue.
pub(super) struct Contexte<'a> {
    pub(super) hwnd: HWND,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) secondary_index: Option<usize>,
    pub(super) target_device_name: &'a Option<String>,
    pub(super) primary_dock_clicked: bool,
    pub(super) active_layout: &'a DockLayout,
    pub(super) active_hwnd: HWND,
    pub(super) content_scale: f32,
    pub(super) origin: (i32, i32),
    pub(super) screen: [i32; 4],
    pub(super) active_features: Features,
    pub(super) target_media_dims: Option<(f32, f32)>,
    pub(super) ctrl_held: bool,
    pub(super) shift_held: bool,
    pub(super) gfx: &'a GfxDevice,
    pub(super) open_windows: &'a [app_identity::OpenWindow],
    pub(super) dynamic_notified: &'a [Vec<String>],
    pub(super) tray_entries: &'a [crate::win32::tray_icons::TrayIcon],
    pub(super) tray_icon_base: Option<usize>,
    pub(super) tooltip_hovered_widget: Option<TopbarWidget>,
    pub(super) pinned_apps: &'a [config::PinnedApp],
    pub(super) power_icon_index: usize,
    pub(super) sound_icon_index: usize,
    pub(super) network_icon_index: usize,
    pub(super) screen_capture_icon_index: usize,
    pub(super) enregistrer_icon_index: usize,
    pub(super) mascotte_icon_index: usize,
    pub(super) lecture_voix_icon_index: usize,
    pub(super) remappage_icon_index: usize,
    pub(super) conjugaison_icon_index: usize,
    pub(super) winpins: &'a [taskbar_pins::TaskbarPin],
    pub(super) winpin_icon_base: usize,
    pub(super) pinned_notified: &'a [Vec<String>],
    pub(super) winpin_notified: &'a [Vec<String>],
    pub(super) bottom_thickness: f32,
    pub(super) secondary_screen_scales: &'a std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>,
    pub(super) layout: &'a DockLayout,
}

pub(super) fn traiter(x: f32, y: f32, hwnd: HWND, etat: ClicDroit<'_>) {
    let ClicDroit {
        window,
        gfx,
        features,
        open_windows,
        dynamic_notified,
        dynamic_icon_base,
        tray_entries,
        tray_icon_base,
        media_title_texture,
        tooltip_hovered_widget,
        editeur_screen,
        settings_screen,
        pinned_apps,
        power_icon_index,
        sound_icon_index,
        network_icon_index,
        screen_capture_icon_index,
        enregistrer_icon_index,
        mascotte_icon_index,
        lecture_voix_icon_index,
        remappage_icon_index,
        conjugaison_icon_index,
        winpins,
        dock,
        winpin_icon_base,
        elements,
        pinned_notified,
        winpin_notified,
        bottom_thickness,
        emplacements_dossiers,
        phase_capture,
        secondary_screen_overrides,
        secondary_screen_scales,
        secondary_docks,
        layout,
    } = etat;
    // Résout QUELLE instance de dock a reçu ce clic (barre
    // PRIMAIRE ou copie sur un écran secondaire, voir
    // `SecondaryDock`) à partir du HWND porté par
    // l'évènement (voir `secondary_wndproc`, qui pousse le
    // HWND de SA PROPRE fenêtre) — BUG RÉEL SIGNALÉ ("clic
    // droit sur la barre supérieure de l'écran secondaire
    // fait apparaître le popup de la barre sur l'écran
    // principal") : tout ce bloc travaillait jusqu'ici
    // INCONDITIONNELLEMENT sur `dock`/`layout`/`window`,
    // quel que soit le HWND réel de l'évènement. `origin`
    // (voir `hwnd_screen_origin`, sa doc) convertit les
    // coordonnées FENÊTRE de `x`/`y` (et de `icon_rect`,
    // toujours calculées par `active_dock`/`active_layout`
    // du bon écran) en coordonnées écran ABSOLUES avant de
    // les passer à `anchor_i32`/`screen`, seule façon
    // correcte de positionner un popup CEF (fenêtre
    // top-level indépendante, voir `win32::cef_popup::
    // create_window`).
    let secondary_index = secondary_docks.iter().position(|m| m.window.hwnd == hwnd);
    let target_device_name = secondary_index.map(|i| secondary_docks[i].window.device_name.clone());
    // LES DEUX VALEURS PROPRES À L'ÉCRAN VISÉ SONT RELEVÉES ICI,
    // AVANT l'emprunt MUTABLE ci-dessous — même discipline que
    // `target_device_name` juste au-dessus, et ce n'est pas un
    // choix de style : `media_title` est un champ PRIVÉ de
    // `DockInstance`, donc l'accesseur emprunte l'instance
    // ENTIÈRE et entrerait en conflit avec le `&mut
    // m.dock_instance.dock` vivant.
    //
    // `active_features` n'est PAS la primaire : le décalage des
    // pastilles branche sur `features.show_desktop` (voir
    // `dots_left_offset`), donc les mélanger placerait le
    // marqueur d'un écran là où celui de l'autre est dessiné —
    // dès que les deux écrans n'ont pas les mêmes widgets.
    // Précédent identique pour les clics de la barre du haut :
    // `active_features` au bras `MouseDown`.
    let active_features = match secondary_index {
        Some(i) => secondary_docks[i].dock_instance.features,
        None => features,
    };
    let target_media_dims: Option<(f32, f32)> = match secondary_index {
        Some(i) => secondary_docks[i].dock_instance.media_block_dims(),
        None => media_title_texture.as_ref().map(|(_, w, h)| (*w, *h)),
    };
    let (active_dock, active_layout, active_hwnd) = match secondary_index {
        Some(i) => {
            let m = &mut secondary_docks[i];
            (&mut m.dock_instance.dock, &m.dock_instance.layout, m.window.hwnd)
        }
        None => (&mut *dock, layout, window.hwnd),
    };
    let origin = hwnd_screen_origin(active_hwnd);
    let screen = hwnd_monitor_bounds(active_hwnd);
    // Les trois familles d'icônes qui ont une ACTION au clic
    // droit (voir les branches plus bas, dans le bloc
    // « clic sur une icône ») n'existent QUE sur le dock
    // PRIMAIRE : `DockInstance::new` crée le sien avec
    // `pinned_count = 0` (« TODO: load from config », voir
    // sa doc) et ne réplique ni `ensure_winpin_capacity` ni
    // `set_dynamic_apps`. Or les gardes d'index de ces
    // branches (`power_icon_index`, `dynamic_icon_base`,
    // `winpin_icon_base`) sont toutes calculées depuis le dock
    // PRIMAIRE : sur un écran SECONDAIRE, dont les icônes
    // intégrées occupent les indices `3..8` au lieu de
    // `3+N..8+N`, la garde `index < power_icon_index` serait
    // vraie pour l'icône d'alimentation, et le clic droit
    // lancerait l'application épinglée n° `index -
    // PINNED_ICON_BASE`. D'où ce drapeau, qui rend ces trois
    // branches inertes là où leurs icônes n'existent pas.
    let primary_dock_clicked = secondary_index.is_none();
    // Voir `content_scale_pour`, doc de fonction — DEMANDE
    // EXPLICITE ("il faudrait que sur les écrans secondaires
    // les menus et dash adaptent leurs tailles et contenus à
    // la résolution de l'écran sur lequel ils s'affichent"),
    // honorée par le RATIO DE DPI. Le réglage manuel de CET
    // écran (champ `0`, "menu") MULTIPLIE ce ratio.
    let content_scale = content_scale_pour(
        hwnd,
        target_device_name.as_deref(),
        &secondary_screen_scales,
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_MENU),
    );
    // Note : `APP_ICON_INDEX` (logo, testé plus bas) est un
    // index FIXE, valable identiquement pour toute instance
    // de dock — seules les icônes "intégrées" en fin de
    // barre du haut (Alimentation, Terminal...) dépendent du
    // nombre d'applications épinglées. C'est précisément
    // pourquoi les branches de clic droit qui distinguent
    // désormais les icônes d'APPLICATION par index sont
    // limitées au dock PRIMAIRE (`primary_dock_clicked`
    // ci-dessus) : ces indices-là ne valent que pour lui.
    // Ctrl + clic droit : gère les espaces invisibles (voir
    // `ui::dock::Icon::is_spacer`, demande explicite :
    // "ajouter la possibilité d'ajouter ou retirer des
    // espaces invisibles... en utilisant le raccourci ctrl +
    // clic droit pour les gérer"). Sur un espace déjà
    // présent : le retire. Sur une icône NORMALE : ajoute un
    // nouvel espace juste après elle. Dans la zone vide
    // d'une barre (sous sa dernière icône, voir
    // `Dock::side_at`) : ajoute un espace en fin de cette
    // barre. Prioritaire sur le menu contextuel de l'icône
    // NeuraDesk ci-dessous (Ctrl change le SENS du geste,
    // pas seulement un ajout dessus).
    // Maj + clic droit : gère les SÉPARATEURS DE ZONE (voir
    // `ui::dock::Icon::zone_height`), en miroir du Ctrl + clic
    // droit juste en dessous qui gère les espaces ordinaires.
    // DEMANDE EXPLICITE, c'est le SEUL moyen d'en créer un.
    //
    //   - sur un ESPACE déjà là : le bascule, et le refaire
    //     l'annule (voir `Dock::toggle_zone_separator`) ;
    //   - sur une ICÔNE normale : en crée un juste après elle ;
    //   - dans le VIDE d'une barre : en crée un en fin de barre.
    //
    // Les deux derniers cas ne sont pas un confort : sans eux le
    // geste ne fait RIEN dans une barre VIDE — le cas de la barre
    // de droite par défaut, celui-là même où il a été essayé pour
    // la première fois, et sans effet visible.
    //
    // Ctrl l'emporte si les deux touches sont tenues : c'est le
    // geste qui a le plus d'antécédents.
    let shift_held = unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16) & 0x8000 != 0 };
    let ctrl_held = unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16) & 0x8000 != 0 };
    let c = &Contexte {
        hwnd,
        x,
        y,
        secondary_index,
        target_device_name: &target_device_name,
        primary_dock_clicked,
        active_layout,
        active_hwnd,
        content_scale,
        origin,
        screen,
        active_features,
        target_media_dims,
        ctrl_held,
        shift_held,
        gfx,
        open_windows,
        dynamic_notified,
        tray_entries,
        tray_icon_base,
        tooltip_hovered_widget,
        pinned_apps,
        power_icon_index,
        sound_icon_index,
        network_icon_index,
        screen_capture_icon_index,
        enregistrer_icon_index,
        mascotte_icon_index,
        lecture_voix_icon_index,
        remappage_icon_index,
        conjugaison_icon_index,
        winpins,
        winpin_icon_base,
        pinned_notified,
        winpin_notified,
        bottom_thickness,
        secondary_screen_scales,
        layout,
    };
    // ⭐ **LA SEULE EXCEPTION À « Ctrl + clic droit = espace
    // invisible » : L'ICÔNE DE CAPTURE** (DEMANDE du 2026-11-04 :
    // « ctrl + clic droit » pour l'ancien mécanisme de capture).
    // ⛔ SANS ELLE, LE GESTE NE POUVAIT PAS MARCHER : la branche
    // `else if ctrl_held` ci-dessous avale TOUS les clics droits
    // avec Ctrl, donc les bras par icône — dont celui de la
    // capture, plus bas — ne sont jamais atteints. Mesuré : le
    // journal disait `clic droit … ctrl=true` puis la trace des
    // espaces, et aucune capture.
    let ctrl_sur_la_capture = ctrl_held
        && primary_dock_clicked
        && active_dock.icon_at(x, y, active_layout, active_hwnd) == Some(screen_capture_icon_index);
    if shift_held && !ctrl_held {
        zones::basculer_separateur_de_zone(c, dynamic_icon_base, secondary_screen_overrides, active_dock);
    } else if ctrl_sur_la_capture {
        // ⭐ **Ctrl + clic DROIT SUR LA CAPTURE : L'ANCIEN MÉCANISME**
        // (DEMANDE du 2026-11-04) — la sélection directe, EN GARDANT
        // l'interface, sans passer par la fenêtre de l'applet.
        crate::diag!("[capture-applet] ctrl + clic droit : ancien mecanisme");
        *editeur_screen = target_device_name.clone();
        if phase_capture.is_none() {
            // La fenêtre est l'OUTIL : elle sort de l'image.
            crate::win32::cef_capture::hide_if_visible();
            *phase_capture = Some(attente_du_clic_droit(Instant::now()));
        }
    } else if ctrl_held {
        espaces::ajouter_ou_retirer(c, dynamic_icon_base, elements, secondary_screen_overrides, active_dock);
    } else if !active_dock.is_dragging() {
        icones::sans_modificateur(c, dynamic_icon_base, editeur_screen, settings_screen, elements, emplacements_dossiers, active_dock);
    }
}
