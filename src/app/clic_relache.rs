//! Le relâchement du clic GAUCHE (`Event::MouseUp`), sorti d'`app::run`.

use super::*;

mod applications;
mod dossiers;
mod panneaux;
mod systeme;
mod fenetres;
mod panneaux_outils;
mod dashs;
mod menus;
mod aiguillage;
mod glisser;
pub(super) use super::index_icones::IndexIcones;

/// Ce que le relâchement du clic lit et modifie dans la boucle de `app::run`.
pub(super) struct ClicRelache<'a> {
    pub(super) index_icones: IndexIcones,
    pub(super) window: &'a Window,
    pub(super) gfx: &'a GfxDevice,
    pub(super) dynamic_notified: &'a mut Vec<Vec<String>>,
    pub(super) dynamic_icon_base: Option<usize>,
    pub(super) tray_entries: &'a mut Vec<crate::win32::tray_icons::TrayIcon>,
    pub(super) tray_icon_base: Option<usize>,
    pub(super) sous_dock_open_for: &'a mut Option<usize>,
    pub(super) clipboard_history: &'a mut Vec<clipboard::ClipboardEntry>,
    pub(super) dates: &'a mut Vec<config::DatePersonnalisee>,
    pub(super) rappels_fetes: &'a mut Vec<config::RappelFete>,
    pub(super) notes: &'a mut Vec<crate::win32::notes::Note>,
    pub(super) dash_screen: &'a mut Option<String>,
    pub(super) clipboard_screen: &'a mut Option<String>,
    pub(super) calendar_screen: &'a mut Option<String>,
    pub(super) minuteur_screen: &'a mut Option<String>,
    pub(super) surveillance_screen: &'a mut Option<String>,
    pub(super) scanner_screen: &'a mut Option<String>,
    pub(super) shaders_screen: &'a mut Option<String>,
    pub(super) lueurs_screen: &'a mut Option<String>,
    pub(super) textures_screen: &'a mut Option<String>,
    pub(super) moniteur_screen: &'a mut Option<String>,
    pub(super) calculatrice_screen: &'a mut Option<String>,
    pub(super) recherche_screen: &'a mut Option<String>,
    pub(super) automatisations_screen: &'a mut Option<String>,
    pub(super) meteo_screen: &'a mut Option<String>,
    pub(super) aide_screen: &'a mut Option<String>,
    pub(super) ssh_screen: &'a mut Option<String>,
    pub(super) ftp_screen: &'a mut Option<String>,
    pub(super) lecteur_screen: &'a mut Option<String>,
    pub(super) ascii_screen: &'a mut Option<String>,
    pub(super) rss_screen: &'a mut Option<String>,
    pub(super) taches_screen: &'a mut Option<String>,
    pub(super) equations_screen: &'a mut Option<String>,
    pub(super) terminal_screen: &'a mut Option<String>,
    pub(super) notes_screen: &'a mut Option<String>,
    pub(super) editeur_screen: &'a mut Option<String>,
    pub(super) settings_screen: &'a mut Option<String>,
    pub(super) pinned_apps: &'a mut Vec<config::PinnedApp>,
    pub(super) pinned_process_names: &'a mut Vec<String>,
    pub(super) winpins: &'a [taskbar_pins::TaskbarPin],
    pub(super) dock: &'a mut Dock,
    pub(super) winpin_icon_base: usize,
    pub(super) elements: &'a mut Vec<config::ElementBarre>,
    pub(super) pinned_notified: &'a mut Vec<Vec<String>>,
    pub(super) winpin_notified: &'a mut Vec<Vec<String>>,
    pub(super) bottom_thickness: f32,
    pub(super) emplacements_dossiers: &'a mut EmplacementsDossiers,
    pub(super) pending_dark_mode: &'a mut Option<bool>,
    pub(super) phase_capture: &'a mut Option<PhaseCapture>,
    pub(super) secondary_screen_overrides: &'a mut SecondaryScreenOverrides,
    pub(super) secondary_screen_scales: &'a mut std::collections::HashMap<String, [f32; config::NB_CHAMPS_ECRAN]>,
    pub(super) secondary_docks: &'a mut Vec<SecondaryDock>,
    pub(super) layout: &'a DockLayout,
}

/// Ce que les gestes LISENT, une fois la barre visée résolue.
pub(super) struct Contexte<'a> {
    pub(super) hwnd: HWND,
    pub(super) x: f32,
    pub(super) target_device_name: &'a Option<String>,
    pub(super) primary_dock_clicked: bool,
    pub(super) active_layout: &'a DockLayout,
    pub(super) active_hwnd: HWND,
    pub(super) content_scale: f32,
    pub(super) ctrl_held: bool,
    pub(super) gfx: &'a GfxDevice,
    pub(super) dynamic_icon_base: Option<usize>,
    pub(super) tray_icon_base: Option<usize>,
    pub(super) winpins: &'a [taskbar_pins::TaskbarPin],
    pub(super) winpin_icon_base: usize,
    pub(super) bottom_thickness: f32,
    pub(super) icones: IndexIcones,
}

pub(super) fn traiter(x: f32, y: f32, hwnd: HWND, etat: ClicRelache<'_>) {
    let ClicRelache {
        index_icones,
        window,
        gfx,
        dynamic_notified,
        dynamic_icon_base,
        tray_entries,
        tray_icon_base,
        sous_dock_open_for,
        clipboard_history,
        dates,
        rappels_fetes,
        notes,
        dash_screen,
        clipboard_screen,
        calendar_screen,
        minuteur_screen,
        surveillance_screen,
        scanner_screen,
        shaders_screen,
        lueurs_screen,
        textures_screen,
        moniteur_screen,
        calculatrice_screen,
        recherche_screen,
        automatisations_screen,
        meteo_screen,
        aide_screen,
        ssh_screen,
        ftp_screen,
        lecteur_screen,
        ascii_screen,
        rss_screen,
        taches_screen,
        equations_screen,
        terminal_screen,
        notes_screen,
        editeur_screen,
        settings_screen,
        pinned_apps,
        pinned_process_names,
        winpins,
        dock,
        winpin_icon_base,
        elements,
        pinned_notified,
        winpin_notified,
        bottom_thickness,
        emplacements_dossiers,
        pending_dark_mode,
        phase_capture,
        secondary_screen_overrides,
        secondary_screen_scales,
        secondary_docks,
        layout,
    } = etat;
    // Voir la doc de `Event::MouseMove` ci-dessus — remet à
    // jour la position/Ctrl une dernière fois avant de
    // trancher (voir `Dock::end_drag`) : `Event::MouseMove`
    // et `Event::MouseUp` peuvent arriver à des coordonnées
    // légèrement différentes si le pompage des messages en a
    // regroupé plusieurs dans la misma frame.
    // Même résolution primaire/secondaire qu'`Event::
    // MouseDown` juste au-dessus (voir sa doc) : les trois
    // dashs "zone libre" (`APP_ICON_INDEX`/
    // `CLIPBOARD_VIEWER_ICON_INDEX`/`notes_icon_index` plus
    // bas) s'ouvrent désormais ANCRÉS sur l'écran réellement
    // cliqué (voir `dash_screen`/`dash_screen_origin_layout`)
    // — DEMANDE EXPLICITE ("je veux pouvoir afficher les
    // dashs sur les interfaces secondaires également"). Les
    // autres icônes (Réglages, popups "menu", applis
    // épinglées...) restent volontairement câblées sur la
    // barre PRIMAIRE (`dock`/`window`/`layout`, inchangés
    // ci-dessous) : hors du périmètre de cette demande, et
    // leurs popups "menu" ne se redimensionnent/repositionnent
    // pas frame par frame comme les dashs (voir `dash_rect`,
    // seul rect recalculé chaque frame plus bas).
    let secondary_index = secondary_docks.iter().position(|m| m.window.hwnd == hwnd);
    let target_device_name = secondary_index.map(|i| secondary_docks[i].window.device_name.clone());
    // Les identifiants de notification ne concernent QUE le dock
    // primaire (voir leurs vecteurs, déclarés à côté de
    // `pinned_running`) : sur un écran SECONDAIRE, les icônes
    // intégrées occupent les indices 3..8, donc la garde
    // `index >= winpin_icon_base` y est VRAIE pour elles et les
    // branches ci-dessous acquitteraient l'icône de quelqu'un
    // d'autre. Même drapeau que `Event::RightClick` plus bas.
    let primary_dock_clicked = secondary_index.is_none();
    let (active_dock, active_layout, active_hwnd) = match secondary_index {
        Some(i) => {
            let m = &mut secondary_docks[i];
            (&mut m.dock_instance.dock, &m.dock_instance.layout, m.window.hwnd)
        }
        None => (&mut *dock, layout, window.hwnd),
    };
    // Voir `content_scale_pour`, doc de fonction — DEMANDE
    // EXPLICITE ("il faudrait que sur les écrans secondaires
    // les menus et dash adaptent leurs tailles et contenus à
    // la résolution de l'écran sur lequel ils s'affichent"),
    // que ce lot-ci honore par le RATIO DE DPI : `1.0` sur la
    // PRIMAIRE, le rapport des densités ailleurs — pour que la
    // taille PERÇUE soit la même partout, ce qu'un écart de
    // résolution ne donnait pas. Calculé UNE FOIS ici, réutilisé
    // par toutes les branches `menu_popup_rect` ci-dessous.
    let content_scale = content_scale_pour(
        hwnd,
        target_device_name.as_deref(),
        &secondary_screen_scales,
        secondary_screen_scale_override(&secondary_screen_scales, target_device_name.as_deref(), crate::config::CHAMP_MENU),
    );
    let ctrl_held = unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16) & 0x8000 != 0 };
    let shift_held = unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16) & 0x8000 != 0 };
    active_dock.update_drag(x, y, ctrl_held, shift_held, active_layout);
    let c = &Contexte {
        hwnd,
        x,
        target_device_name: &target_device_name,
        primary_dock_clicked,
        active_layout,
        active_hwnd,
        content_scale,
        ctrl_held,
        gfx,
        dynamic_icon_base,
        tray_icon_base,
        winpins,
        winpin_icon_base,
        bottom_thickness,
        icones: index_icones,
    };
    let fin_du_geste = active_dock.end_drag(active_layout, hwnd);
    match fin_du_geste {
        DragOutcome::None => {}
        // LE LÂCHER N'A PAS EU LIEU — ordre intact, donc rien à
        // persister ni à router. Deux causes le produisent, et
        // elles se disent maintenant de la même façon (voir
        // `DragOutcome::Refused`) : une icône lâchée HORS de
        // toute zone dans une barre qui en a, et un dépôt dans
        // une zone VERROUILLÉE.
        DragOutcome::Refused => {}
        // Maj + glisser sur un espace latéral : la taille est DÉJÀ
        // appliquée (voir `update_drag`, rappelé juste au-dessus),
        // et aucun ordre n'a bougé — il ne reste que la taille à
        // persister, exactement ce que fait le curseur du clic
        // droit (`win32::cef_spacer_size`).
        DragOutcome::Resized => {
            // Un espace d'un dock SECONDAIRE n'est pas persisté,
            // même règle que le curseur du clic droit (voir
            // `cef_spacer_size`, doc de module) — et de toute façon
            // un redimensionnement ne peut viser qu'une barre
            // LATÉRALE, que les écrans secondaires n'ont pas.
            persist_lateral_sizes(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
        }
        DragOutcome::Moved => {
            glisser::persister_le_deplacement(c, elements, emplacements_dossiers, secondary_screen_overrides, active_dock);
        }
        // Un simple clic (jamais dépassé `DRAG_THRESHOLD`,
        // voir `ui::dock::IconDrag`) — EXACTEMENT le même
        // routage qu'avant ce système (voir la doc de
        // `Event::MouseDown`), juste déplacé ici.
        DragOutcome::Clicked(index) if active_dock.is_spacer(index) => {
            // Un espace invisible (voir `ui::dock::Icon::
            // is_spacer`) ne lance rien au clic gauche — se
            // gère uniquement via Ctrl + clic droit (voir
            // `Event::RightClick`).
        }
        DragOutcome::Clicked(index) => {
            aiguillage::aiguiller(c, dynamic_notified, tray_entries, sous_dock_open_for, clipboard_history, dates, rappels_fetes, notes, dash_screen, clipboard_screen, calendar_screen, minuteur_screen, surveillance_screen, scanner_screen, shaders_screen, lueurs_screen, textures_screen, moniteur_screen, calculatrice_screen, recherche_screen, automatisations_screen, meteo_screen, aide_screen, ssh_screen, ftp_screen, lecteur_screen, ascii_screen, rss_screen, taches_screen, equations_screen, terminal_screen, notes_screen, editeur_screen, settings_screen, pinned_apps, pinned_process_names, elements, pinned_notified, winpin_notified, emplacements_dossiers, pending_dark_mode, phase_capture, secondary_screen_scales, active_dock, index);
        }
    }
}
