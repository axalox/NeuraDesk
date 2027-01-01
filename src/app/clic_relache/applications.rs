//! Lancer ou rejoindre une application.

use super::*;

/// Clic sur l’icône : barre des taches.
pub(super) fn barre_des_taches(c: &Contexte<'_>, winpin_notified: &mut Vec<Vec<String>>, index: usize) {
    let Contexte { winpins, winpin_icon_base, .. } = *c;
    if let Some(pin) = winpins.get(index - winpin_icon_base) {
        // `focus_or` fait exactement « basculer si
        // une fenêtre existe, lancer sinon » ; le
        // geste de lancement, lui, dépend du type
        // d'épingle et appartient à l'épingle
        // (voir `TaskbarPin::launch`). L'identité
        // est résolue une fois pour toutes à la
        // lecture des épingles.
        match &pin.target {
            Some(target) => appicon::focus_or(target, || pin.launch()),
            // Aucune identité exploitable
            // (raccourci cassé, ou sans cible
            // résoluble) : on lance quand même
            // plutôt que de ne rien faire.
            None => pin.launch(),
        }
    }
    // Voir le bras des épingles NeuraDesk plus haut.
    if let Some(aumids) = winpin_notified.get(index - winpin_icon_base) {
        notification::acknowledge(aumids);
    }
    hide_overlay_windows();
}

/// Clic sur l’icône : ouverte.
pub(super) fn ouverte(c: &Contexte<'_>, dynamic_notified: &mut Vec<Vec<String>>, active_dock: &mut Dock, index: usize) {
    let Contexte { dynamic_icon_base, .. } = *c;
    if let Some(key) = active_dock.dynamic_exe(index) {
        appicon::focus_or(&app_identity::dynamic_target(key), || {});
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

/// Clic sur l’icône : notification.
pub(super) fn notification(c: &Contexte<'_>, tray_entries: &mut Vec<crate::win32::tray_icons::TrayIcon>, index: usize) {
    let Contexte { tray_icon_base, .. } = *c;
    let offset = index - tray_icon_base.unwrap_or(index);
    match tray_entries.get(offset) {
        Some(entry) => crate::win32::tray_icons::invoke_icon(entry),
        None => {
            crate::diag!("clic gauche : entrée de notification {offset} inconnue")
        }
    }
    hide_overlay_windows();
}

/// Clic sur l’icône : epingle.
pub(super) fn epingle(pinned_apps: &mut Vec<config::PinnedApp>, pinned_process_names: &mut Vec<String>, pinned_notified: &mut Vec<Vec<String>>, index: usize) {
    let pinned_index = index - PINNED_ICON_BASE;
    if let (Some(app), Some(process_name)) =
        (pinned_apps.get(pinned_index), pinned_process_names.get(pinned_index))
    {
        // **UN JEU STEAM SE LANCE PAR SON PROTOCOLE**, pas par un
        // exécutable : `path` ne porte alors que son fichier
        // d'icône (voir `config::PinnedApp::uri`). `focus_or` ne
        // trouvera aucun processus à ramener au premier plan —
        // `pinned_process_names` est vide pour ces épingles — et
        // lancera donc, ce qui est le comportement voulu.
        appicon::focus_or(&WindowTarget::process(process_name), || {
            lancer_epingle(app)
        });
    }
    // Cliquer l'icône ÉTEINT son clignotement de
    // notification — c'est le geste que l'utilisateur
    // a désigné (voir `win32::notification`).
    if let Some(aumids) = pinned_notified.get(pinned_index) {
        notification::acknowledge(aumids);
    }
    hide_overlay_windows();
}
