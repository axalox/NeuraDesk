//! Nouvelle fenêtre d’une application.

use super::*;

/// Une épingle de la barre des tâches Windows.
pub(super) fn nouvelle_instance_barre_des_taches(c: &Contexte<'_>, index: usize) {
    let Contexte { winpins, winpin_icon_base, winpin_notified, .. } = *c;
    // Épingles de la VRAIE barre des tâches : le
    // geste « nouvelle instance » appartient à
    // l'épingle elle-même (voir `TaskbarPin::
    // launch`) — pour « File Explorer », dont la
    // cible est `%windir%\explorer.exe`, le `.lnk`
    // ouvre donc une NOUVELLE fenêtre de dossier,
    // ce qui est exactement la demande.
    //
    // Ce bras DOIT rester APRÈS celui des
    // applications ouvertes ci-dessus : la base
    // dynamique vaut `winpin_icon_base + winpins.
    // len()`, donc tout index dynamique satisfait
    // AUSSI `index >= winpin_icon_base` — dans
    // l'autre ordre, le clic droit sur une
    // application non épinglée retomberait sur un
    // `winpins.get(...)` qui rend `None`, donc sur
    // rien du tout, en silence.
    if let Some(pin) = winpins.get(index - winpin_icon_base) {
        pin.launch();
    }
    // Voir le bras des épingles NeuraDesk ci-dessus.
    if let Some(aumids) = winpin_notified.get(index - winpin_icon_base) {
        notification::acknowledge(aumids);
    }
    hide_overlay_windows();
}

/// Une application ouverte non épinglée : nouvelle fenêtre.
pub(super) fn nouvelle_instance_ouverte(c: &Contexte<'_>, dynamic_icon_base: &mut Option<usize>, active_dock: &mut Dock, index: usize) {
    let Contexte { open_windows, dynamic_notified, .. } = *c;
    // Applications OUVERTES non épinglées — même
    // famille que le bras du clic gauche, mais ici
    // aucun chemin n'est connu d'avance
    // (contrairement à une épingle) : on reprend
    // celui de l'instantané 1 Hz des fenêtres,
    // seule source du chemin COMPLET (voir
    // `OpenWindow::exe_path`). Le nom est copié
    // aussitôt pour ne pas garder `active_dock`
    // emprunté pendant qu'on lit `open_windows`.
    let key = active_dock.dynamic_exe(index).map(str::to_owned);
    if let Some(window) = key.as_deref().and_then(|key| {
        open_windows.iter().find(|w| w.has_dynamic_key(key))
    }) {
        // Application EMPAQUETÉE : son exécutable
        // est un stub sans point d'entrée utile —
        // c'est le même cas mesuré que
        // l'extraction d'icône plus bas (« WhatsApp
        // n'a pas son icône »). On la lance par son
        // AUMID, la seule syntaxe qui marche,
        // comme `TaskbarPin::launch` pour une
        // épingle du Store. Contrepartie assumée :
        // Windows RÉACTIVE l'instance déjà ouverte
        // au lieu d'en créer une seconde (voir
        // `PinLaunch::Aumid`, doc).
        //
        // Un profil de navigateur : relancé DANS
        // son profil, comme sa commande de relance
        // — ou, sans arguments (Firefox), par le
        // sélecteur de profils (voir
        // `BrowserProfile::launch_args`).
        match (&window.profile, window.process_aumid.as_deref()) {
            (Some(profile), _) => match &profile.launch_args {
                Some(args) => {
                    appicon::launch_with_args(std::path::Path::new(&window.exe_path), args)
                }
                // Le sélecteur s'ouvrirait SOUS
                // les fenêtres (voir sa doc).
                None => appicon::launch_to_front(std::path::Path::new(&window.exe_path)),
            },
            (None, Some(aumid)) => appicon::open(&format!(r"shell:AppsFolder\{aumid}")),
            (None, None) => appicon::launch(std::path::Path::new(&window.exe_path)),
        }
    }
    // Voir le bras des épingles NeuraDesk ci-dessus.
    if let Some(aumids) = dynamic_icon_base
        .and_then(|base| index.checked_sub(base))
        .and_then(|i| dynamic_notified.get(i))
    {
        notification::acknowledge(aumids);
    }
    hide_overlay_windows();
}

/// Une application épinglée : nouvelle fenêtre.
pub(super) fn nouvelle_instance_epinglee(c: &Contexte<'_>, index: usize) {
    let Contexte { pinned_apps, pinned_notified, .. } = *c;
    // Clic droit sur une application ÉPINGLÉE :
    // NOUVELLE INSTANCE — décision utilisateur,
    // là où le clic GAUCHE bascule/cycle entre les
    // fenêtres déjà ouvertes (voir le bras
    // équivalent d'`Event::MouseUp` plus haut).
    // `appicon::launch` est exactement un
    // double-clic dans l'Explorateur ; surtout PAS
    // `focus_or` ici, ce serait le geste du clic
    // gauche et le réglage n'aurait aucun effet.
    if let Some(app) = pinned_apps.get(index - PINNED_ICON_BASE) {
        lancer_epingle(app);
    }
    // Le clic droit ÉTEINT aussi le clignotement :
    // ouvrir une nouvelle fenêtre vaut acknowledgement.
    if let Some(aumids) = pinned_notified.get(index - PINNED_ICON_BASE) {
        notification::acknowledge(aumids);
    }
    hide_overlay_windows();
}
