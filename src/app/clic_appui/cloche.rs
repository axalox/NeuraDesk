//! La cloche de rappel.

use super::*;

/// Le clic sur la cloche.
pub(super) fn ouvrir_et_acquitter(c: &Contexte<'_>) {
    let Contexte { hwnd, active_layout, gfx, dates, rappels_fetes, secondary_screen_scales, clock_size, .. } = *c;
    // **LE CLIC SUR LA CLOCHE OUVRE LE PANNEAU CALENDRIER,
    // ET ACQUITTE LES RAPPELS QU'ELLE SIGNALAIT.**
    //
    // ⚠️ `cef_calendar_applet` ET NON `cef_calendar` : c'est le
    // PANNEAU (celui que l'applet de la zone Intégrés ouvre), pas
    // le mini calendrier qu'ouvre l'horloge juste au-dessus. Les
    // deux se ressemblent par leur nom et n'ont rien à voir.
    //
    // ⚠️ **LE MINI CALENDRIER EST REFERMÉ AVANT.** `toggle` masque
    // Dash, Réglages et Notes (voir `cef_calendar_applet::toggle`)
    // mais **pas** `cef_calendar` : sans cette ligne, cliquer la
    // cloche pendant que le mini calendrier est ouvert laisserait
    // les deux fenêtres sur le MÊME rectangle, empilées.
    crate::win32::cef_calendar::hide_if_visible();
    // ⭐ **UN RAPPEL D'AGENDA EN ATTENTE : LE CLIC OUVRE L'AGENDA**, pas le panneau
    // Calendrier — c'est lui que la cloche signalait. Les rappels sont alors vus
    // (retirés de la liste AVANT le calcul de l'empreinte plus bas, pour que ce qui
    // reste — fêtes, anniversaires — soit acquitté tel qu'il restera affiché).
    let agenda_attend = crate::win32::cef_agenda::a_des_rappels_en_attente();
    if agenda_attend {
        crate::win32::cef_agenda::acquitter_les_rappels();
        crate::win32::cef_agenda::ouvrir(crate::win32::cef_agenda::rect_pour_ecran_primaire(), &gfx);
    } else if let Some((w, h)) = clock_size {
        let origin = hwnd_screen_origin(hwnd);
        let _ = h;
        let scale = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
        crate::win32::cef_calendar_applet::toggle(
            dash_rect_for_hwnd(origin, active_layout, hwnd),
            &gfx,
            scale,
            &dates,
            &rappels_fetes,
        );
    }
    // **L'ACQUITTEMENT PASSE PAR LA CELLULE AUTANT QUE PAR LE
    // FICHIER**, et les deux ensemble — jamais l'un sans l'autre.
    // Le clignotement est relu à CHAQUE FRAME depuis la cellule
    // (voir `fetes::cloche_doit_clignoter`) : écrire le seul
    // fichier laisserait la cloche allumée jusqu'au prochain
    // redémarrage. Même motif que `set_rappel_feries` +
    // `save_rappel_feries`.
    //
    // ⚠️ **ON ACQUITTE L'EMPREINTE DE CE QUI ÉTAIT AFFICHÉ**, pas
    // « la journée » : un rappel ajouté ensuite change l'empreinte
    // et rallume la cloche (DEMANDE EXPLICITE de l'utilisateur).
    //
    // ⛔ **ET LES RAPPELS DE NOTES N'Y SONT PLUS** — ils y étaient, et
    // un commentaire d'ici disait le contraire : « les alarmes de notes
    // aussi, sinon on n'acquitte pas ce que la cloche signale ».
    // C'était vrai TANT QUE la cloche les signalait. Depuis le
    // 2026-09-24 elles ont leur propre icône et leur propre
    // acquittement, **par note** : les inclure ferait acquitter, au
    // clic sur la cloche, des rappels qu'elle ne montre même pas — et
    // l'icône de note se tairait sans qu'on l'ait touchée.
    //
    // ⚠️ **LA LISTE DOIT RESTER CELLE DU CLIGNOTEMENT**, calculée plus
    // bas dans la MÊME frame : si les deux diffèrent, le clic acquitte
    // une empreinte que personne ne regarde et **la cloche continue de
    // sonner indéfiniment**. C'est le défaut que ce commentaire
    // empêche de réintroduire — et il vaut maintenant pour
    // `rappels_fetes_du_jour` seul.
    let date = crate::win32::cef_calendar_applet::aujourdhui();
    let du_jour = crate::win32::fetes::rappels_du_jour(
        date,
        &dates,
        &rappels_fetes,
        crate::win32::fetes::rappel_feries(),
    );
    if let Some(empreinte) = crate::win32::fetes::empreinte_des_rappels(date, &du_jour) {
        crate::win32::fetes::set_rappels_acquittes(&empreinte);
        config::save_rappel_ack(&empreinte);
    }
}
