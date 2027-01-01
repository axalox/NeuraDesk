//! L’icône des rappels de notes.

use super::*;

/// Le clic sur l’icône de note.
pub(super) fn ouvrir_et_acquitter(c: &Contexte<'_>) {
    let Contexte { hwnd, active_layout, gfx, notes, clock_size, .. } = *c;
    // **LE CLIC SUR L'ICÔNE OUVRE LE PANNEAU NOTES *ET* ACQUITTE
    // LES RAPPELS DE NOTES DU JOUR.**
    //
    // ⚠️ **L'ACQUITTEMENT A ÉTÉ AJOUTÉ APRÈS USAGE**, et c'est
    // l'utilisateur qui l'a demandé : l'icône ne devait d'abord
    // qu'ouvrir le panneau, et il a rapporté le 2026-09-24 —
    // « le clic sur la note à côté de l'horloge ne coupe pas la
    // notification ». Un rappel qui sonne doit se taire au geste le
    // plus évident. C'est AUSSI ce que fait la cloche pour sa propre
    // famille, donc les deux icônes se comportent enfin pareil.
    //
    // ⚠️ **ON ACQUITTE TOUTE LA FAMILLE, PAS CETTE NOTE** : l'icône
    // n'est attachée à aucune note. Le bouton « Acquitter » du
    // panneau, lui, reste PAR NOTE — c'est la finesse que ce
    // geste-ci ne peut pas offrir.
    //
    // ⚠️ **AUCUN `hide_if_visible` ICI**, contrairement à la cloche
    // qui referme le mini calendrier : `cef_notes::toggle` masque
    // déjà les autres panneaux (voir son `toggle`).
    // L'ACQUITTEMENT — la cellule ET le fichier, jamais l'un sans
    // l'autre : le clignotement est relu à chaque frame depuis la
    // cellule (voir `fetes::note_clignote`), donc écrire le seul
    // fichier laisserait l'icône allumée jusqu'au redémarrage.
    // Même motif que le clic sur la cloche, et que
    // `set_rappel_feries` + `save_rappel_feries`.
    let (jour, heure) = jour_et_heure_locaux();
    let avant = crate::win32::fetes::rappels_notes_acquittes();
    let apres = crate::win32::fetes::acquitter_notes_du_jour(
        &avant,
        jour,
        // Les rappels DUS MAINTENANT, recalculés ici : la même
        // fonction que le clignotement et l'icône, donc les deux
        // ne peuvent pas parler de deux listes différentes.
        &crate::win32::fetes::rappels_des_notes(jour, heure, &notes),
    );
    if apres != avant {
        crate::win32::fetes::set_rappels_notes_acquittes(&apres);
        config::save_rappel_ack_notes(&apres);
    }
    if clock_size.is_some() {
        let origin = hwnd_screen_origin(hwnd);
        crate::win32::cef_notes::toggle(
            dash_rect_for_hwnd(origin, active_layout, hwnd),
            &gfx,
            &notes,
        );
    }
}
