//! ⭐ **LES BARRES ET LES OMBRES D'UN THÈME, HARMONISÉES** — DEMANDE EXPLICITE
//! (2026-11-29) : « que les thèmes appliquent aussi des couleurs harmonisées, en
//! rapport avec le thème choisi, aux ombrages de couleur et aux barres », avec
//! « des curseurs et des champs pour les valeurs » et « un système de couleurs
//! aléatoires ».
//!
//! Ce module ne tient que l'ÉTAT (les quatre réglages, en mémoire et sur disque)
//! et le tirage au hasard. Le calcul des couleurs est pur et vit dans
//! `ui::color::barres_harmonisees` (la dérivation des teintes ne se fait qu'à un
//! seul endroit) ; leur pose sur les barres, dans `cef_settings`, ne passe
//! JAMAIS par `apply_theme`/`apply_famille` — qui effaceraient l'accent de chaque
//! panneau — mais par la base de chaque barre (`theme_bases`), comme les curseurs
//! de saturation et de luminosité du thème.
//!
//! Les quatre réglages :
//! * `actif` — « Barres harmonisées » ; éteint, un thème pose une surface unique
//!   sur les quatre barres, comme avant ;
//! * `teinte` — l'écart de teinte entre les barres, en degrés ;
//! * `luminosite` — l'écart de luminosité entre les barres, en pour-cent ;
//! * `accent` — la part de l'accent du thème mêlée aux BARRES elles-mêmes, en pour-cent
//!   (différente d'une barre à l'autre, voir `color::barres_avec_accent` ; un thème
//!   plat prête l'accent de repli `color::accent_de_repli`). Les ombres de couleur
//!   suivent les barres : elles n'ont plus de part d'accent propre ;
//! * `centre_teinte` — l'écart de TEINTE de cette zone centrale, en degrés ;
//! * `centre` — l'écart de luminosité de la zone centrale de la barre du haut par rapport
//!   à la barre, en pour-cent : plus claire, ou plus SOMBRE pour un thème clair
//!   (voir `color::centre_de_barre`) ;
//! * `texte` — la part de la couleur du thème mêlée au TEXTE de la barre du haut, en
//!   pour-cent, réduite au besoin pour qu'il reste lisible (voir `texte_barre_haut`).

use crate::ui::color;
use std::sync::Mutex;

/// L'écart de teinte par défaut — discret : trois lectures d'une même famille.
pub const TEINTE_DEFAUT: f32 = 12.0;
/// L'écart de luminosité par défaut, en pour-cent.
pub const LUMINOSITE_DEFAUT: f32 = 4.0;
/// Le plafond de l'écart de luminosité, en pour-cent (`color::HARMONIE_LUMINOSITE_MAX`).
pub const LUMINOSITE_MAX: f32 = color::HARMONIE_LUMINOSITE_MAX * 100.0;
/// La part d'accent par défaut dans les barres, en pour-cent.
pub const ACCENT_DEFAUT: f32 = 35.0;
/// Le plafond de la part d'accent, en pour-cent.
pub const ACCENT_MAX: f32 = 100.0;
/// L'écart de teinte par défaut de la zone centrale, en degrés — nettement plus que
/// celui des barres entre elles (`TEINTE_DEFAUT`) : c'est elle qui doit se distinguer.
pub const CENTRE_TEINTE_DEFAUT: f32 = 45.0;
/// Son plafond, en degrés (`color::CENTRE_TEINTE_MAX`).
pub const CENTRE_TEINTE_MAX: f32 = color::CENTRE_TEINTE_MAX;
/// L'éclaircissement par défaut de la zone centrale, en pour-cent.
pub const CENTRE_DEFAUT: f32 = 10.0;
/// Son plafond, en pour-cent (`color::CENTRE_ECLAIRCI_MAX`).
pub const CENTRE_MAX: f32 = color::CENTRE_ECLAIRCI_MAX * 100.0;
/// La part de teinte par défaut dans le texte de la barre du haut, en pour-cent.
pub const TEXTE_DEFAUT: f32 = 30.0;
/// Le plafond, en pour-cent.
pub const TEXTE_MAX: f32 = 100.0;
/// Contraste minimal du texte de la barre du haut contre sa couleur peinte (WCAG AA).
const TEXTE_CONTRASTE_MIN: f32 = 4.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reglages {
    pub actif: bool,
    /// Degrés, `0..=color::HARMONIE_TEINTE_MAX`.
    pub teinte: f32,
    /// Pour-cent, `0..=LUMINOSITE_MAX`.
    pub luminosite: f32,
    /// Pour-cent, `0..=OMBRE_MAX`.
    pub accent: f32,
    /// Pour-cent, `0..=TEXTE_MAX`.
    pub texte: f32,
    /// Pour-cent, `0..=CENTRE_MAX`.
    pub centre: f32,
    /// Degrés, `0..=CENTRE_TEINTE_MAX`.
    pub centre_teinte: f32,
    /// Quatre teintes distinctes pour les barres (`color::barres_quatre_teintes`) :
    /// les curseurs teinte, luminosité et accent n'agissent alors plus sur elles.
    pub quatre: bool,
}

impl Reglages {
    pub const DEFAUT: Self = Self { actif: true, teinte: TEINTE_DEFAUT, luminosite: LUMINOSITE_DEFAUT, accent: ACCENT_DEFAUT, texte: TEXTE_DEFAUT, centre: CENTRE_DEFAUT, centre_teinte: CENTRE_TEINTE_DEFAUT, quatre: false };

    /// Ramène chaque valeur dans ses bornes ; une valeur illisible reprend son défaut.
    pub fn bornes(self) -> Self {
        let borne = |v: f32, max: f32, defaut: f32| if v.is_finite() { v.clamp(0.0, max) } else { defaut };
        Self {
            actif: self.actif,
            quatre: self.quatre,
            teinte: borne(self.teinte, color::HARMONIE_TEINTE_MAX, TEINTE_DEFAUT),
            luminosite: borne(self.luminosite, LUMINOSITE_MAX, LUMINOSITE_DEFAUT),
            accent: borne(self.accent, ACCENT_MAX, ACCENT_DEFAUT),
            texte: borne(self.texte, TEXTE_MAX, TEXTE_DEFAUT),
            centre: borne(self.centre, CENTRE_MAX, CENTRE_DEFAUT),
            centre_teinte: borne(self.centre_teinte, CENTRE_TEINTE_MAX, CENTRE_TEINTE_DEFAUT),
        }
    }

    /// « actif,teinte,luminosite,accent,texte,centre,centre_teinte,quatre »
    /// (`actif` et `quatre` : 1 ou 0).
    pub fn serialiser(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{}",
            u8::from(self.actif),
            self.teinte,
            self.luminosite,
            self.accent,
            self.texte,
            self.centre,
            self.centre_teinte,
            u8::from(self.quatre)
        )
    }

    /// La couleur de la zone centrale de la barre du haut : celle de la barre, un peu
    /// plus claire — plus SOMBRE si le thème est clair (`clair`) — et d'une autre teinte
    /// (voir `color::centre_de_barre`).
    pub fn centre_de(&self, haut: [f32; 3], clair: bool) -> [f32; 3] {
        color::centre_de_barre(haut, self.centre / 100.0, self.centre_teinte, clair)
    }

    /// Relit `serialiser` ; un champ absent ou illisible garde son défaut.
    pub fn charger(contenu: &str) -> Self {
        let champs: Vec<Option<f32>> = contenu.trim().split(',').map(|c| c.trim().parse::<f32>().ok()).collect();
        let champ = |i: usize, defaut: f32| champs.get(i).copied().flatten().unwrap_or(defaut);
        Self {
            actif: champ(0, 1.0) != 0.0,
            teinte: champ(1, TEINTE_DEFAUT),
            luminosite: champ(2, LUMINOSITE_DEFAUT),
            accent: champ(3, ACCENT_DEFAUT),
            texte: champ(4, TEXTE_DEFAUT),
            centre: champ(5, CENTRE_DEFAUT),
            centre_teinte: champ(6, CENTRE_TEINTE_DEFAUT),
            quatre: champ(7, 0.0) != 0.0,
        }
        .bornes()
    }

    /// Les quatre couleurs de barre `[haut, gauche, droite, bas]` d'une surface :
    /// harmonisées si l'option est active, sinon la surface partout.
    pub fn barres(&self, surface: [f32; 3]) -> [[f32; 3]; 4] {
        if self.actif && self.quatre {
            color::barres_quatre_teintes(surface, color::mode_clair())
        } else if self.actif {
            let barres = color::barres_harmonisees(surface, self.teinte, self.luminosite / 100.0);
            let accent = color::accent_du_theme().unwrap_or_else(|| color::accent_de_repli(surface));
            color::barres_avec_accent(barres, surface, accent, self.accent / 100.0)
        } else {
            [surface; 4]
        }
    }

    /// Les barres d'une FAMILLE de thèmes. « Windows » reproduit les couleurs de
    /// Windows : sa surface va telle quelle sur les quatre barres, sans harmonie
    /// (sinon la part d'accent les colorait, et « Windows sombre » n'était pas sombre).
    pub fn barres_de_famille(&self, famille: &str, surface: [f32; 3]) -> [[f32; 3]; 4] {
        if famille == "windows" {
            [surface; 4]
        } else {
            self.barres(surface)
        }
    }

    /// Les réglages de la zone centrale d'une famille : « Windows » sans teinte.
    pub fn du_centre(self, famille: &str) -> Self {
        if famille == "windows" {
            Self { centre_teinte: 0.0, ..self }
        } else {
            self
        }
    }

    /// 🎲 Un tirage au hasard des écarts et de la part d'accent, chacun dans les bornes
    /// de son curseur ; l'option `actif` ne change pas. Le plancher des écarts est
    /// perceptible (un tirage à 0 ne se verrait pas et passerait pour un échec).
    pub fn au_hasard(self) -> Self {
        let entre = |min: f32, max: f32| min + color::random_unit() * (max - min);
        Self {
            actif: self.actif,
            quatre: false,
            teinte: entre(6.0, color::HARMONIE_TEINTE_MAX),
            luminosite: entre(2.0, LUMINOSITE_MAX),
            accent: entre(20.0, 70.0),
            texte: entre(15.0, 70.0),
            centre: entre(3.0, 12.0),
            centre_teinte: entre(15.0, 60.0),
        }
        .bornes()
    }
}

impl Reglages {
    /// 🎨 Passe aux quatre couleurs ; l'harmonie s'allume, les curseurs restent.
    pub fn quatre_couleurs(self) -> Self {
        Self { actif: true, quatre: true, ..self }
    }

    /// 🌈 Un tirage TRÈS COLORÉ : écarts de teinte et part d'accent poussés vers le
    /// haut de leurs curseurs, pour que les barres, la zone centrale et le texte
    /// prennent des teintes bien distinctes. `actif` ne change pas.
    pub fn tres_colore(self) -> Self {
        let entre = |min: f32, max: f32| min + color::random_unit() * (max - min);
        Self {
            actif: self.actif,
            quatre: false,
            teinte: entre(0.7 * color::HARMONIE_TEINTE_MAX, color::HARMONIE_TEINTE_MAX),
            luminosite: entre(2.0, 0.5 * LUMINOSITE_MAX),
            accent: entre(70.0, ACCENT_MAX),
            texte: entre(40.0, 90.0),
            centre: entre(6.0, CENTRE_MAX),
            centre_teinte: entre(0.6 * CENTRE_TEINTE_MAX, CENTRE_TEINTE_MAX),
        }
        .bornes()
    }
}

/// 🌈 Une couleur de fond VIVE (forte saturation), sombre ou claire selon `clair`.
pub fn fond_colore_au_hasard(clair: bool) -> [f32; 3] {
    let teinte = color::random_unit() * 360.0;
    let (saturation, luminosite) = if clair {
        (0.65 + color::random_unit() * 0.25, 0.68 + color::random_unit() * 0.08)
    } else {
        (0.6 + color::random_unit() * 0.3, 0.28 + color::random_unit() * 0.1)
    };
    color::hsl_to_rgb(teinte, saturation, luminosite)
}

/// 🎲 Une couleur de FOND tirée au hasard pour les barres : sombre, ou claire si le
/// thème l'est, sur laquelle `Reglages::barres` bâtit les quatre barres.
pub fn fond_au_hasard(clair: bool) -> [f32; 3] {
    if !clair {
        return color::random_dark_theme();
    }
    let teinte = color::random_unit() * 360.0;
    color::hsl_to_rgb(teinte, 0.35 + color::random_unit() * 0.4, 0.72 + color::random_unit() * 0.12)
}

static REGLAGES: Mutex<Reglages> = Mutex::new(Reglages::DEFAUT);

pub fn reglages() -> Reglages {
    *REGLAGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Change les réglages (bornés) et rend ceux retenus — à enregistrer.
pub fn modifier(modifier: impl FnOnce(&mut Reglages)) -> Reglages {
    let mut r = REGLAGES.lock().unwrap_or_else(|e| e.into_inner());
    modifier(&mut r);
    *r = r.bornes();
    *r
}

/// Au démarrage : relit le fichier, ou garde les défauts.
pub fn charger_depuis_la_config() {
    if let Some(contenu) = crate::config::load_harmonie_barres() {
        modifier(|r| *r = Reglages::charger(&contenu));
    }
}

/// ⭐ **L'HARMONIE PILOTE-T-ELLE LE TEXTE ?** Oui quand elle est active, que sa part de
/// texte n'est pas nulle ET qu'un thème de famille est appliqué (`accent_du_theme`).
/// ⛔ Sans cela, l'harmonisation ne servait qu'à la colorisation AUTOMATIQUE ou au mode
/// clair : un utilisateur à couleur de texte choisie à la main (cas réel, mesuré le
/// 2026-11-29 : `auto_color_scheme.txt` = 0) ne voyait JAMAIS le texte bouger. Le texte
/// suit alors le thème ; pour garder SA couleur, il met la part à 0 ou décoche l'harmonie.
pub fn pilote_le_texte() -> bool {
    let r = reglages();
    r.actif && r.texte > 0.0 && color::accent_du_theme().is_some()
}

/// ⭐ **LA COULEUR DU TEXTE DE LA BARRE DU HAUT** quand elle est automatique (ou en
/// mode clair) : le pôle de texte (`color::menu_fg`) teinté de l'accent du thème —
/// à défaut, de la couleur de la barre —, de `texte` pour cent, et RÉDUIT jusqu'à
/// ce que le contraste contre `fond` (la couleur PEINTE de la barre du haut) tienne
/// (`color::texte_harmonise`). Option éteinte : le pôle, comme avant. Une couleur de
/// texte CHOISIE à la main n'est pas touchée (voir ses appelants).
pub fn texte_barre_haut(fond: [f32; 3]) -> [f32; 3] {
    let pole = color::menu_fg();
    let r = reglages();
    if !r.actif {
        return pole;
    }
    let cible = color::accent_du_theme().unwrap_or(fond);
    color::texte_harmonise(pole, cible, fond, r.texte / 100.0, TEXTE_CONTRASTE_MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_reglages_font_l_aller_retour_et_se_bornent() {
        let r = Reglages { actif: false, teinte: 20.0, luminosite: 6.0, accent: 50.0, texte: 60.0, centre: 9.0, centre_teinte: 50.0, quatre: true };
        assert_eq!(Reglages::charger(&r.serialiser()), r);
        let hors = Reglages::charger("1,999,999,999,999,999,999");
        assert_eq!(
            (hors.teinte, hors.luminosite, hors.accent, hors.texte, hors.centre, hors.centre_teinte),
            (color::HARMONIE_TEINTE_MAX, LUMINOSITE_MAX, ACCENT_MAX, TEXTE_MAX, CENTRE_MAX, CENTRE_TEINTE_MAX)
        );
        // Un fichier d'avant le curseur du texte (quatre champs) garde la valeur par défaut.
        assert_eq!(Reglages::charger("1,12,4,35").texte, TEXTE_DEFAUT);
        assert_eq!(Reglages::charger("1,12,4,35,30").centre, CENTRE_DEFAUT);
        assert_eq!(Reglages::charger("1,12,4,35,30,6").centre_teinte, CENTRE_TEINTE_DEFAUT);
        assert!(!Reglages::charger("1,12,4,35,30,6,45").quatre);
        assert_eq!(Reglages::charger("n'importe quoi"), Reglages::DEFAUT);
        assert_eq!(Reglages::charger(""), Reglages::DEFAUT);
    }

    #[test]
    fn eteint_les_quatre_barres_ont_la_surface() {
        let surface = [0.1, 0.2, 0.3];
        assert_eq!(Reglages { actif: false, ..Reglages::DEFAUT }.barres(surface), [surface; 4]);
        assert_ne!(Reglages::DEFAUT.barres(surface)[1], surface);
    }

    #[test]
    fn le_theme_windows_garde_sa_surface_sur_les_quatre_barres() {
        let surface = color::SURFACE_WINDOWS_SOMBRE;
        assert_eq!(Reglages::DEFAUT.barres_de_famille("windows", surface), [surface; 4]);
        assert_ne!(Reglages::DEFAUT.barres_de_famille("fedora", surface)[1], surface);
        // La zone centrale s'éclaircit sans se teinter : un gris reste un gris.
        let [r, v, b] = Reglages::DEFAUT.du_centre("windows").centre_de(surface, false);
        assert!((r - v).abs() < 0.001 && (v - b).abs() < 0.001, "{r} {v} {b}");
    }

    #[test]
    fn quatre_couleurs_distinctes_et_lisibles_dans_les_deux_modes() {
        for clair in [false, true] {
            let texte: f32 = if clair { 0.0 } else { 1.0 };
            for teinte in (0..360).step_by(5) {
                let fond = color::fond_des_quatre_teintes(teinte as f32, clair);
                let barres = color::barres_quatre_teintes(fond, clair);
                let peintes = barres.map(|b| color::soften_tint(b, !clair));
                let l = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
                let y_fond = 0.2126 * l(fond[0]) + 0.7152 * l(fond[1]) + 0.0722 * l(fond[2]);
                let reste = (y_fond.max(texte) + 0.05) / (y_fond.min(texte) + 0.05);
                assert!(reste >= 4.5, "reste illisible à {teinte}° (clair={clair}) : {reste}");
                for (i, a) in peintes.iter().enumerate() {
                    for b in &peintes[i + 1..] {
                        let ecart: f32 = a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum();
                        assert!(ecart > 0.2, "barres confondues à {teinte}° : {a:?} {b:?}");
                    }
                    let lineaire = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
                    let lum = |c: [f32; 3]| 0.2126 * lineaire(c[0]) + 0.7152 * lineaire(c[1]) + 0.0722 * lineaire(c[2]);
                    let (x, y) = (lum(*a), lum([texte; 3]));
                    let contraste = (x.max(y) + 0.05) / (x.min(y) + 0.05);
                    assert!(contraste >= 4.5, "texte illisible à {teinte}° (clair={clair}) : {contraste}");
                }
            }
        }
    }

    #[test]
    fn les_curseurs_gardent_les_quatre_couleurs() {
        let r = Reglages::DEFAUT.quatre_couleurs();
        let fond = color::fond_des_quatre_teintes(200.0, false);
        let apres = Reglages { teinte: 0.0, accent: 100.0, centre: 0.0, texte: 0.0, ..r };
        assert_eq!(r.barres(fond), apres.barres(fond));
        assert!(!r.au_hasard().quatre && !r.tres_colore().quatre);
    }

    #[test]
    fn le_hasard_reste_dans_les_bornes_et_se_voit() {
        for _ in 0..200 {
            let r = Reglages::DEFAUT.au_hasard();
            assert_eq!(r, r.bornes());
            assert!(r.teinte >= 6.0 && r.luminosite >= 2.0 && r.accent >= 20.0 && r.texte >= 15.0 && r.centre >= 3.0 && r.centre_teinte >= 15.0, "écart imperceptible : {r:?}");
        }
    }
}
