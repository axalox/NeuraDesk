//! Restauration de l’ordre des icônes au démarrage.

use super::*;
pub(super) use super::index_icones::IndexIcones;

pub(super) mod etape_1;
pub(super) mod etape_2;
pub(super) mod etape_3;

pub(in crate::app) fn est_espace(dock: &Dock, index: usize) -> bool {
    dock.icons.get(index).is_some_and(|icone| icone.is_spacer)
}

/// La position, dans `right`, du `rang`-ième séparateur de zone (0 : celui qui
/// ouvre la première) — la fin d’une zone est le séparateur de la suivante. À
/// défaut, la fin de la barre.
pub(in crate::app) fn separateur(dock: &Dock, right: &[usize], rang: usize) -> usize {
    right
        .iter()
        .enumerate()
        .filter(|(_, &index)| est_espace(dock, index))
        .map(|(position, _)| position)
        .nth(rang)
        .unwrap_or(right.len())
}


/// Les applets posées par les dernières migrations : leur place héritée est à rendre.
pub(in crate::app) fn nouvelles(icones: IndexIcones) -> [usize; 19] {
    let IndexIcones {
        optional_features_icon_index,
        notifications_icon_index,
        recherche_icon_index,
        automatisations_icon_index,
        meteo_icon_index,
        verrouillage_icon_index,
        caracteres_icon_index,
        kaomoji_icon_index,
        proprietes_systeme_icon_index,
        scanner_icon_index,
        shaders_icon_index,
        phonetique_icon_index,
        maths_icon_index,
        conjugaison_icon_index,
        lueurs_icon_index,
        textures_icon_index,
        narrateur_icon_index,
        loupe_icon_index,
        moniteur_icon_index,
        ..
    } = icones;
    [
        optional_features_icon_index,
        notifications_icon_index,
        recherche_icon_index,
        automatisations_icon_index,
        meteo_icon_index,
        verrouillage_icon_index,
        caracteres_icon_index,
        kaomoji_icon_index,
        proprietes_systeme_icon_index,
        scanner_icon_index,
        shaders_icon_index,
        phonetique_icon_index,
        maths_icon_index,
        conjugaison_icon_index,
        lueurs_icon_index,
        textures_icon_index,
        narrateur_icon_index,
        loupe_icon_index,
        moniteur_icon_index,
    ]
}
