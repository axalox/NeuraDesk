//! Barre du haut.

use super::*;

/// Les éléments de la barre du haut qui ont une action.
pub(super) fn geste(c: &Contexte<'_>, geste: GesteDroit) {
    let Contexte { hwnd, gfx, secondary_screen_scales, layout, .. } = *c;
    // Clic droit sur un élément de la barre du haut qui a
    // une action (voir `topbar_right_click_target`) —
    // aujourd'hui le seul : le MONITEUR SYSTÈME, qui ouvre
    // le Gestionnaire des tâches.
    //
    // **La cible est LUE, pas recalculée.** `tooltip_hovered_widget`
    // est posé à chaque frame par le test qui décide de
    // l'infobulle (voir `topbar_widget_under`, quelques
    // centaines de lignes plus bas) : reprendre CE résultat
    // garantit que le geste et l'infobulle désignent la même
    // zone, testée avec les fonctions du DESSIN. Le
    // recalculer ici avec d'autres valeurs (celles par écran
    // de la boucle d'affichage) pourrait désigner un autre
    // élément.
    //
    // Lire un état de survol au moment du clic est déjà le
    // motif de CE bras : `bar_kind` juste en dessous lit
    // `topbar_hover`/`clock_hover` pour la même raison.
    match geste {
        GesteDroit::Lancer(programme) => {
            crate::diag!("clic droit sur le moniteur système : ouverture du gestionnaire des tâches");
            appicon::open(programme);
        }
        // L'HORLOGE — l'historique des notifications,
        // ancré SOUS elle comme le mini calendrier que son
        // clic GAUCHE ouvre, et avec la MÊME géométrie
        // (case au repos, écran de la barre).
        GesteDroit::Historique => {
            // Toute la géométrie — l'ancre sous l'horloge,
            // la marge, et la TAILLE EN UNITÉS DE PAGE —
            // vit dans `rect_historique`, partagée avec le
            // harnais. Son commentaire porte la
            // démonstration du ×3 et le défaut mesuré que
            // la divergence avait produit.
            let echelle = content_scale_pour(hwnd, None, &secondary_screen_scales, None);
            crate::diag!("clic droit sur l'horloge : historique des notifications");
            crate::win32::bandeau::basculer_l_historique(
                rect_historique(hwnd, &layout, echelle),
                &gfx,
                echelle,
            );
        }
    }
}
