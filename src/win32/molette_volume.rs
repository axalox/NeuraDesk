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

use super::{audio, voicemeeter};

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
    /// Le gain d'une entrée de Voicemeeter.
    Voicemeeter(usize),
}

/// Un « point » de molette vaut un demi-décibel : un cran de souris, 1 dB.
const DB_PAR_POINT: f32 = 0.5;
/// La course d'un curseur de Voicemeeter.
const GAIN_MIN: f32 = -60.0;
const GAIN_MAX: f32 = 12.0;

thread_local! {
    static RESTE: Cell<(Cible, f32)> = const { Cell::new((Cible::Sortie, 0.0)) };
    static REGLE: Cell<Option<(Instant, Valeur)>> = const { Cell::new(None) };
    static MUET: Cell<Option<(Instant, usize, bool)>> = const { Cell::new(None) };
}

/// La dernière valeur réglée, pour l'infobulle.
#[derive(Clone, Copy)]
enum Valeur {
    Pourcent(u8),
    Gain(usize, f32),
}

/// L'entrée virtuelle de Voicemeeter qui reçoit la sortie `nom` de Windows ; la première quand
/// `nom` n'est pas un périphérique de Voicemeeter. `vtype` : 1 Standard, 2 Banana, 3 Potato.
fn entree_voicemeeter(vtype: i32, entrees: usize, nom: &str) -> usize {
    let virtuelles = match vtype {
        2 => 2,
        3 => 3,
        _ => 1,
    };
    let rang = if nom.contains("VAIO3 Input") {
        2
    } else if nom.contains("AUX Input") {
        1
    } else {
        0
    };
    entrees.saturating_sub(virtuelles) + rang.min(virtuelles - 1)
}

/// La sortie `nom` de Windows est-elle une entrée de Voicemeeter ? Son volume Windows n'agit alors pas.
fn est_entree_voicemeeter(nom: &str) -> bool {
    ["Voicemeeter Input", "Voicemeeter AUX Input", "Voicemeeter VAIO3 Input"].iter().any(|n| nom.contains(n))
}

/// L'entrée de Voicemeeter qui reçoit le son de Windows ; `None` si Voicemeeter ne tourne pas.
fn entree_de_la_sortie() -> Option<usize> {
    let etat = voicemeeter::snapshot().filter(|s| s.running)?;
    let nom = audio::default_output_name().unwrap_or_default();
    Some(entree_voicemeeter(etat.vtype, etat.strip_count, &nom))
}

/// Voicemeeter rend encore l'ancienne valeur juste après une écriture : ce qu'on vient d'écrire
/// prime pendant [`DUREE_AFFICHAGE`].
fn gain_de(entree: usize) -> Option<f32> {
    let recent = REGLE.get().and_then(|(quand, valeur)| match valeur {
        Valeur::Gain(e, db) if e == entree && quand.elapsed() < DUREE_AFFICHAGE => Some(db),
        _ => None,
    });
    recent.or_else(|| voicemeeter::get_float(&format!("Strip[{entree}].Gain")))
}

fn muet_de(entree: usize) -> bool {
    MUET
        .get()
        .filter(|(quand, e, _)| *e == entree && quand.elapsed() < DUREE_AFFICHAGE)
        .map(|(_, _, muet)| muet)
        .unwrap_or_else(|| voicemeeter::get_float(&format!("Strip[{entree}].Mute")).is_some_and(|v| v != 0.0))
}

fn ecrire_gain(entree: usize, db: f32, ecrire: bool) {
    let db = db.clamp(GAIN_MIN, GAIN_MAX);
    if ecrire {
        voicemeeter::set_float(&format!("Strip[{entree}].Gain"), db);
    }
    REGLE.set(Some((Instant::now(), Valeur::Gain(entree, db))));
}

/// Règle le gain Voicemeeter de l'entrée qui joue le son de Windows. `false` : Voicemeeter ne tourne pas.
pub fn regler_voicemeeter(delta: f32) -> bool {
    let Some(entree) = entree_de_la_sortie() else { return false };
    let points = points(Cible::Voicemeeter(entree), delta);
    let Some(gain) = gain_de(entree) else { return false };
    ecrire_gain(entree, gain + points as f32 * DB_PAR_POINT, points != 0);
    true
}

/// Ce que le panneau Son montre quand la sortie de Windows est une entrée de Voicemeeter.
pub struct Entree {
    pub nom: Option<String>,
    pub db: f32,
    pub muet: bool,
}

/// L'entrée qui fait le volume, ou `None` quand c'est le volume de Windows.
pub fn entree_qui_fait_le_volume() -> Option<Entree> {
    audio::default_output_name().filter(|n| est_entree_voicemeeter(n))?;
    let entree = entree_de_la_sortie()?;
    Some(Entree {
        nom: voicemeeter::get_string(&format!("Strip[{entree}].Label")),
        db: gain_de(entree)?,
        muet: muet_de(entree),
    })
}

/// Le curseur du panneau.
pub fn fixer_gain(db: f32) {
    if let Some(entree) = entree_de_la_sortie().filter(|_| db.is_finite()) {
        ecrire_gain(entree, db, true);
    }
}

pub fn basculer_muet() {
    if let Some(entree) = entree_de_la_sortie() {
        let muet = !muet_de(entree);
        voicemeeter::set_float(&format!("Strip[{entree}].Mute"), if muet { 1.0 } else { 0.0 });
        MUET.set(Some((Instant::now(), entree, muet)));
    }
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
    // Sortie dans Voicemeeter : c'est son curseur qui fait le volume.
    if audio::default_output_name().is_some_and(|n| est_entree_voicemeeter(&n)) && regler_voicemeeter(delta) {
        return;
    }
    let points = points(Cible::Sortie, delta);
    let Some(volume) = audio::output_volume_percent() else { return };
    let nouveau = borner(volume, points);
    if points != 0 {
        audio::set_output_volume_percent(nouveau);
    }
    REGLE.set(Some((Instant::now(), Valeur::Pourcent(nouveau))));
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
    REGLE.get().filter(|(quand, _)| quand.elapsed() < DUREE_AFFICHAGE).map(|(_, v)| match v {
        Valeur::Pourcent(p) => format!("Volume : {p} %"),
        Valeur::Gain(_, db) => format!("Voicemeeter : {db:.1} dB"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_sortie_windows_designe_son_entree_voicemeeter() {
        let potato = |nom| entree_voicemeeter(3, 8, nom);
        assert_eq!(potato("Voicemeeter Input (VB-Audio Voicemeeter VAIO)"), 5);
        assert_eq!(potato("Voicemeeter AUX Input (VB-Audio Voicemeeter VAIO)"), 6);
        assert_eq!(potato("Voicemeeter VAIO3 Input (VB-Audio Voicemeeter VAIO)"), 7);
        assert_eq!(potato("Haut-parleurs (Yeti Classic)"), 5);
        assert_eq!(entree_voicemeeter(2, 5, "Voicemeeter Input"), 3);
        assert_eq!(entree_voicemeeter(1, 3, "Voicemeeter AUX Input"), 2);
        assert!(est_entree_voicemeeter("Voicemeeter Input (VB-Audio Voicemeeter VAIO)"));
        assert!(!est_entree_voicemeeter("CABLE Input (VB-Audio Virtual Cable)"));
    }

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
