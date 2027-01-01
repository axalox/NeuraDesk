//! Icônes de la zone de notification.

use super::*;

/// Le menu d’une icône de notification.
pub(super) fn menu(c: &Contexte<'_>, active_dock: &mut Dock, index: usize) {
    let Contexte { active_layout, active_hwnd, tray_entries, tray_icon_base, .. } = *c;
    // MENU CONTEXTUEL D'UNE ICÔNE DE NOTIFICATION —
    // DEMANDE EXPLICITE : « un clic droit sur une
    // icône de la zone système de droite permette
    // d'ouvrir un menu identique à celui qu'on obtient
    // avec le clic droit sur les icônes dans la zone
    // de notifications et de lancer les actions
    // proposées ».
    //
    // **C'EST LE VRAI MENU, ET IL EXÉCUTE SES VRAIES
    // ACTIONS** : `ShowContextMenu` fait afficher par
    // l'APPLICATION son propre menu — rien n'est
    // simulé, et aucune action n'est reproduite ici.
    // Voir `tray_icons::show_context_menu`, qui porte
    // aussi pourquoi `SendInput` a été écarté.
    //
    // Ce bras est AVANT celui des applications
    // ouvertes : la plage de notification est créée
    // SOUS la plage dynamique (voir
    // `Dock::set_tray_count`), donc tout index ≥
    // `dynamic_icon_base` est AUSSI ≥ sa base — d'où
    // la borne haute. ⛔ DÉFAUT RÉEL (2026-09-25),
    // lu au journal : sans elle, ce bras avalait le
    // clic droit de TOUTE application ouverte
    // (« entrée de notification 64 inconnue » —
    // base 179, 64 cases, applications à 243), et
    // le clic droit d'un profil Firefox ne faisait
    // rien.
    let offset = index - tray_icon_base.unwrap_or(index);
    match tray_entries.get(offset) {
        Some(entry) if crate::win32::tray_icons::est_l_icone_reseau(entry) => {
            // L'icône réseau de Windows : les paramètres
            // réseau, comme l'applet réseau (DEMANDE
            // EXPLICITE) — voir `est_l_icone_reseau`.
            crate::win32::network::ouvrir_parametres();
        }
        Some(entry) => {
            // **OÙ POSER LE MENU** — DEMANDE EXPLICITE :
            // « déplacer le menu à gauche de la barre
            // de droite au niveau de l'icône ». Le
            // repère est en coordonnées ÉCRAN, parce
            // que le menu appartient à une AUTRE
            // application : on part donc du coin de
            // la fenêtre du dock, dans laquelle
            // `icon_rect` et la disposition sont
            // exprimés.
            //
            // `active_dock` ET NON `dock` : dans ce
            // bras, `active_dock` emprunte déjà `dock`
            // (ou `secondary_docks[i]`), donc un
            // second emprunt ne compile pas — même
            // contrainte que `clock_enabled`, qui la
            // documente.
            let mut frame = windows::Win32::Foundation::RECT::default();
            let origin = match unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetWindowRect(active_hwnd, &mut frame)
            } {
                Ok(()) => (frame.left, frame.top),
                Err(_) => (0, 0),
            };
            let bar_left = origin.0
                + (active_layout.total_width - active_layout.right_width).round() as i32;
            let icon_centre = origin.1
                + active_dock
                    .icon_rect(index, active_layout)
                    .map_or(0, |rect| (rect[1] + rect[3] * 0.5).round() as i32);
            // REND LA MAIN IMMÉDIATEMENT : l'appel
            // d'ouverture et la pose du menu partent
            // sur des fils, et l'échec est journalisé
            // là-bas (voir sa doc — `ShowContextMenu`
            // bloque le fil appelant jusqu'à 30 s, ce
            // qui gelait le dock).
            crate::win32::tray_icons::ouvrir_menu_de_l_icone(
                entry, bar_left, icon_centre,
            );
        }
        None => crate::diag!("clic droit : entrée de notification {offset} inconnue"),
    }
    hide_overlay_windows();
}
