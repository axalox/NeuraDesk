//! **LES BORNES DES ÉCHELLES SUIVENT LA RÉSOLUTION** — DEMANDE (2026-12-24). Les bornes de l'échelle de l'interface,
//! des menus et des fenêtres ont été calibrées sur un écran 4K ; ailleurs elles sont multipliées par `hauteur / 2160`,
//! la règle qu'applique déjà `config_initiale` aux valeurs. Sur la 4K rien ne change.

const REFERENCE: f32 = 2160.0;
/// Sous 60 % (en 4K), une interface n'est plus lisible — DEMANDE (2026-12-24) : « les valeurs minimales sont trop faibles ».
const PLANCHER: f32 = 0.6;

/// Le rapport d'un écran, d'après son plus petit côté (un écran en portrait n'est pas « plus grand »).
pub fn rapport(largeur: i32, hauteur: i32) -> f32 {
    let cote = largeur.min(hauteur);
    if cote <= 0 {
        return 1.0;
    }
    (cote as f32 / REFERENCE).clamp(0.25, 2.0)
}

/// Le rapport de l'écran principal ; 1 dans les tests, qui ne dépendent pas de la machine.
pub fn rapport_principal() -> f32 {
    if cfg!(test) {
        return 1.0;
    }
    crate::config_initiale::Ecran::principal().map_or(1.0, |e| rapport(e.largeur as i32, e.hauteur as i32))
}

/// Les bornes 4K `[min, max]` ramenées à un écran, au centième (ce que le curseur sait montrer).
pub fn bornes(min: f32, max: f32, k: f32) -> (f32, f32) {
    let arrondi = |v: f32| (v * k * 100.0).round() / 100.0;
    (arrondi(min.max(PLANCHER)), arrondi(max))
}

/// `valeur` dans les bornes de l'écran principal.
pub fn borner(valeur: f32, min: f32, max: f32) -> f32 {
    let (min, max) = bornes(min, max, rapport_principal());
    valeur.clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_4k_ne_change_pas_et_un_1080p_est_divise_par_deux() {
        assert_eq!(bornes(0.5, 2.0, rapport(3840, 2160)), (0.6, 2.0));
        assert_eq!(bornes(0.5, 2.0, rapport(1920, 1080)), (0.3, 1.0));
        assert_eq!(bornes(0.25, 4.0, rapport(1080, 1920)), (0.3, 2.0));
        assert_eq!(rapport(0, 0), 1.0);
    }
}
