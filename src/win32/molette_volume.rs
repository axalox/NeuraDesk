//! **LE VOLUME À LA MOLETTE** — sur l'icône du son des barres et dans son panneau, nulle part ailleurs (ailleurs la
//! molette continue de faire défiler).
//!
//! Une souris envoie un cran de `WHEEL_DELTA` (120) à la fois ; un pavé tactile envoie une pluie de petits deltas. Les
//! deux sont CUMULÉS : la fraction de point non encore appliquée est gardée pour le message suivant
//! (<https://learn.microsoft.com/windows/win32/inputdev/wm-mousewheel>).
//!
//! Windows ne montre pas son indicateur de volume quand un programme règle le niveau : l'infobulle de l'icône affiche
//! donc la nouvelle valeur pendant [`DUREE_AFFICHAGE`].

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::audio;

/// Un cran complet vaut `WHEEL_DELTA`.
const CRAN: f32 = 120.0;
/// Points de pourcentage par cran : le pas des touches de volume de Windows.
const POINTS_PAR_CRAN: f32 = 2.0;
const DUREE_AFFICHAGE: Duration = Duration::from_millis(1500);

/// Ce que la molette règle : la sortie, ou une application du mélangeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cible {
    Sortie,
    Application(u32),
}

thread_local! {
    static RESTE: Cell<(Cible, f32)> = const { Cell::new((Cible::Sortie, 0.0)) };
    static REGLE: Cell<Option<(Instant, u8)>> = const { Cell::new(None) };
}

/// `(points à appliquer, reste à garder)`. Changer de sens abandonne le reste.
fn cumuler(reste: f32, delta: f32) -> (i32, f32) {
    let ajout = delta * POINTS_PAR_CRAN / CRAN;
    let total = if reste * ajout < 0.0 { ajout } else { reste + ajout };
    let points = total.trunc();
    (points as i32, total - points)
}

fn borner(volume: u8, points: i32) -> u8 {
    (i32::from(volume) + points).clamp(0, 100) as u8
}

/// Les points entiers que ce delta apporte à `cible`. Changer de cible repart de zéro.
pub fn points(cible: Cible, delta: f32) -> i32 {
    let (precedente, reste) = RESTE.get();
    let (points, reste) = cumuler(if precedente == cible { reste } else { 0.0 }, delta);
    RESTE.set((cible, reste));
    points
}

/// Applique un delta de molette (positif vers le haut) au volume de la sortie par défaut.
pub fn regler_sortie(delta: f32) {
    let points = points(Cible::Sortie, delta);
    let Some(volume) = audio::output_volume_percent() else { return };
    let nouveau = borner(volume, points);
    if points != 0 {
        audio::set_output_volume_percent(nouveau);
    }
    REGLE.set(Some((Instant::now(), nouveau)));
}

/// Applique un delta au volume d'une application dont on connaît le volume actuel.
pub fn regler_application(pid: u32, volume: u8, delta: f32) {
    let points = points(Cible::Application(pid), delta);
    if points != 0 {
        audio::set_app_volume_percent(pid, borner(volume, points));
    }
}

/// Le volume à montrer dans l'infobulle, juste après un réglage à la molette.
pub fn infobulle() -> Option<String> {
    REGLE.get().filter(|(quand, _)| quand.elapsed() < DUREE_AFFICHAGE).map(|(_, v)| format!("Volume : {v} %"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_cran_de_souris_vaut_deux_points() {
        assert_eq!(cumuler(0.0, 120.0), (2, 0.0));
        assert_eq!(cumuler(0.0, -240.0), (-4, 0.0));
    }

    #[test]
    fn les_petits_deltas_d_un_pave_tactile_se_cumulent() {
        let (mut reste, mut total) = (0.0, 0);
        for _ in 0..24 {
            let (points, suite) = cumuler(reste, 10.0);
            (total, reste) = (total + points, suite);
        }
        // 24 × 10 = 2 crans ; l'arrondi flottant peut garder le dernier point en reste.
        assert!((3..=4).contains(&total), "{total}");
        assert!((total as f32 + reste - 4.0).abs() < 1e-3);
    }

    #[test]
    fn changer_de_sens_abandonne_le_reste() {
        assert_eq!(cumuler(0.9, -60.0), (-1, 0.0));
    }

    #[test]
    fn le_volume_reste_entre_zero_et_cent() {
        assert_eq!(borner(99, 4), 100);
        assert_eq!(borner(1, -4), 0);
        assert_eq!(borner(50, 2), 52);
    }
}
