//! Rafraîchissement périodique : capteurs.

use super::*;

pub(in crate::app) fn rafraichir(
    window: &Window,
    gfx: &GfxDevice,
    tray_worker: &crate::win32::tray_worker::TrayWorker,
    open_windows: &mut Vec<app_identity::OpenWindow>,
    desktop_windows: &mut Vec<Vec<desktops::DesktopWindow>>,
    cpu_sampler: &mut sysinfo::CpuSampler,
    sys_monitor_text: &mut String,
    sys_monitor_texture: &mut Option<(Texture, f32, f32)>,
    sys_monitor_font_px: &mut i32,
    refresh_rate_text: &mut String,
    refresh_rate_texture: &mut Option<(Texture, f32, f32)>,
    debit_echantillonneur: &mut crate::win32::debit_reseau::Echantillonneur,
    refresh_rate_font_px: &mut i32,
    virtual_desktops: &mut Option<desktops::VirtualDesktops>,
    dernier_bureau: &mut Option<Vec<u8>>,
    voicemeeter_running: &mut bool,
    pinned_process_names: &mut Vec<String>,
    winpins: &[taskbar_pins::TaskbarPin],
    dock: &mut Dock,
    pinned_running: &mut Vec<bool>,
    winpin_running: &mut Vec<bool>,
    secondary_docks: &mut Vec<SecondaryDock>,
    layout: &DockLayout,
) -> Result<(), Box<dyn Error>> {
    // Le débit réseau, à la même cadence (voir `win32::debit_reseau`).
    if let Some(debits) = debit_echantillonneur.echantillonner() {
        crate::ui::debit::publier(crate::win32::debit_reseau::texte(debits));
    }
    if let (Some(cpu), Some(ram)) = (cpu_sampler.sample(), sysinfo::ram_usage_percent()) {
        // Les scripts lisent CE relevé (un second échantillonneur fausserait les deux).
        crate::win32::widgets_scripts::publier_systeme(cpu, ram);
        let text = format!("CPU {cpu:.0}% · RAM {ram:.0}%");
        let now_font_px = topbar::sys_monitor_font_px(&layout, dock.topbar_text_size());
        if text != *sys_monitor_text || now_font_px != *sys_monitor_font_px {
            *sys_monitor_text = text;
            *sys_monitor_font_px = now_font_px;
            let (texture, w, h) =
                text::render_text(&gfx.device, &sys_monitor_text, *sys_monitor_font_px, topbar::SYS_MONITOR_FONT_NAME, false)?;
            *sys_monitor_texture = Some((texture, w as f32, h as f32));
        }
    }

    // Fréquence d'affichage (voir `Features::refresh_rate`, doc de
    // sa déclaration) : relevée à la même cadence que le CPU/RAM
    // ci-dessus QUE le drapeau soit actif ou non (même invariant que
    // le reste de `Features`) ; `None` (appel Win32 en échec) laisse
    // simplement le dernier texte connu affiché plutôt que de le
    // faire disparaître pour une panne transitoire.
    if let Some(hz) = display::refresh_rate_hz(window.hwnd) {
        let text = format!("{hz} Hz");
        let now_font_px = topbar::refresh_rate_font_px(&layout, dock.topbar_text_size());
        if text != *refresh_rate_text || now_font_px != *refresh_rate_font_px {
            *refresh_rate_text = text;
            *refresh_rate_font_px = now_font_px;
            let (texture, w, h) =
                text::render_text(&gfx.device, &refresh_rate_text, *refresh_rate_font_px, topbar::REFRESH_RATE_FONT_NAME, false)?;
            *refresh_rate_texture = Some((texture, w as f32, h as f32));
        }
    }

    *virtual_desktops = desktops::current();

    // **LE DOCK SUIT LE BUREAU VIRTUEL COURANT.** Défaut signalé : « quand je
    // change de bureau l'app disparait, elle n'est visible que sur le bureau par
    // défaut ». `win32::desktops::move_window_to_desktop` porte la raison —
    // **aucune API PUBLIQUE ne sait « afficher sur tous les bureaux »** (la doc
    // de module de `desktops` le dit), elle ne sait que DÉPLACER. On rappelle
    // donc le déplacement à chaque bascule.
    //
    // ⚠️ **SEULEMENT SUR CHANGEMENT** : `MoveWindowToDesktop` crée un appel COM
    // et déplace une fenêtre — l'infliger à chaque cycle serait du gâchis pur.
    // ⚠️ **PAS AU PREMIER TOUR** (`is_some()`) : au démarrage le dock est déjà
    // sur le bon bureau.
    if let Some(courant) = desktops::current_guid() {
        if dernier_bureau.as_deref() != Some(courant.as_slice()) {
            if dernier_bureau.is_some() {
                let mut suivies = 0;
                if desktops::move_window_to_desktop(window.hwnd, &courant) {
                    suivies += 1;
                }
                for m in &*secondary_docks {
                    if desktops::move_window_to_desktop(m.window.hwnd, &courant) {
                        suivies += 1;
                    }
                }
                crate::diag!("bureau virtuel change : dock deplace sur {suivies} fenetre(s)");
            }
            *dernier_bureau = Some(courant);
        }
    }

    // Voir la doc de `voicemeeter_running` plus haut — même
    // cadence que le reste de ce bloc.
    *voicemeeter_running = crate::win32::voicemeeter::snapshot().map(|s| s.running).unwrap_or(false);

    // Pastilles "en cours d'exécution" du dock (voir
    // `ui::dock::running_dot_instance`) — même cadence que le reste
    // de ce bloc, une vérification par frame serait inutile.
    //
    // UN SEUL instantané pour toutes les icônes : l'énumération
    // interroge chaque fenêtre (propriétaire, identités — voir
    // `win32::app_identity`), la refaire par icône la multiplierait
    // par le nombre d'épingles.
    *open_windows = app_identity::open_windows();
    // **LE TOP DÉPART DU CYCLE DU FIL DE TRAVAIL.** Publié ICI, dans le
    // bloc qui vient de calculer les fenêtres ouvertes, pour que les deux
    // fils restent alignés à 1 Hz. Ne bloque jamais : si le fil est encore
    // occupé, le message est abandonné et le cycle suivant suffira (voir
    // `TrayWorker::publish`, qui porte la doctrine).
    tray_worker.publish();
    // Les fenêtres de CHAQUE bureau virtuel (voir
    // `win32::desktops::windows_by_desktop`) — calculées ICI, à la même
    // cadence de 1 Hz et pour la même raison : la correspondance coûte
    // une création COM et un appel par fenêtre, donc jamais par frame.
    // C'est la matière de la carte d'un bureau (voir
    // `win32::cef_desktop_preview`).
    *desktop_windows = desktops::windows_by_desktop(&open_windows);
    for (running, process_name) in pinned_running.iter_mut().zip(pinned_process_names.iter()) {
        *running = app_identity::is_open(&open_windows, &WindowTarget::process(process_name));
    }
    // Idem pour les épingles de la barre des tâches Windows. Une
    // épingle SANS identité exploitable (raccourci cassé, « File
    // Explorer » — voir la doc de module de `app_identity`) reste
    // `false` plutôt que d'allumer une pastille qu'on ne saurait pas
    // justifier.
    for (running, pin) in winpin_running.iter_mut().zip(winpins.iter()) {
        *running = pin.target.as_ref().is_some_and(|t| app_identity::is_open(&open_windows, t));
    }
    // **Le lanceur de Firefox s'efface devant ses profils** — voir
    // `firefox_profiles::launcher_hidden`. Seules les épingles de
    // Firefox sont touchées : `Icon::hidden` sert aussi aux greffons
    // et aux zones, qu'on ne doit pas rallumer ici.
    let firefox_hidden = crate::win32::firefox_profiles::launcher_hidden(&open_windows);
    for (j, name) in pinned_process_names.iter().enumerate() {
        if crate::win32::firefox_profiles::is_firefox(name) {
            dock.set_icon_hidden(PINNED_ICON_BASE + j, firefox_hidden);
        }
    }
    for (j, pin) in winpins.iter().enumerate() {
        if matches!(&pin.target, Some(WindowTarget::Process(name)) if crate::win32::firefox_profiles::is_firefox(name)) {
            let Some(index) = dock.emplacement(crate::ui::dock::Plage::WinPins, j) else { continue };
            dock.set_icon_hidden(index, firefox_hidden);
        }
    }
    Ok(())
}
