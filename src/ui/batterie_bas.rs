//! ⭐ **LA BATTERIE DES PÉRIPHÉRIQUES, À DROITE DE LA BARRE DU BAS** — DEMANDE
//! (2026-12-03) : « les icônes à droite dans la barre du bas ». Le relevé est dans
//! `win32::batterie_peripheriques` ; ici l'affichage, sur le modèle de
//! `ui::capteurs` : des glyphes DESSINÉS SUR PLACE, pas une applet.
//!
//! ⛔ **LA BARRE DU BAS NE PORTE PAS D'APPLETS** (voir `Dock::bottom_order` : elle ne
//! contient que des dossiers et des séparateurs, rangés dans `dossiers.toml`). Ces
//! indicateurs ne sont donc ni déplaçables ni cliquables ; l'applet « Batterie » de
//! la barre de droite reste le bouton de relevé manuel.
//!
//! ⚠️ **LA PLACE EST RÉSERVÉE DANS LA MISE EN PAGE** (`dock::set_reserve_droite_du_bas`),
//! pas seulement dessinée : sans cela, la rangée des dossiers — ses élastiques
//! absorbent TOUTE la bande — passerait sous les indicateurs. La réserve vaut zéro
//! quand rien n'est à montrer, et la mise en page redevient exactement celle d'avant.
//!
//! ⚠️ **UNE TEXTURE DE GLYPHE ET UNE DE TEXTE**, comme `ui::capteurs` : la première
//! en `Segoe MDL2 Assets` (niveau de la pile, la plus basse), la seconde en
//! `Segoe UI` (« G502 47 % »).

use windows::Win32::Graphics::Direct3D11::ID3D11Device;

use crate::dock_instance::CachedText;
use crate::gfx::QuadInstance;
use crate::gfx::texture::Texture;
use crate::ui::dock::{self, DockLayout};
use crate::ui::topbar;
use crate::win32::batterie_peripheriques::{self, Niveau};

/// Dégagement à droite de la bande, contre la barre de droite.
const MARGE_DROITE: f32 = 16.0;
/// Écart entre le glyphe et le texte, et entre les indicateurs et la rangée des dossiers.
const ECART: f32 = 8.0;
/// Part de la hauteur d'icône de la barre du bas que prend la police (à l'échelle 100 %).
const PART_POLICE: f32 = 0.5;
const POLICE_MIN: i32 = 10;
/// La police ne dépasse jamais cette part de l'épaisseur de la barre : au-delà, le
/// glyphe sortirait de la bande, quel que soit le réglage.
const PART_MAX_EPAISSEUR: f32 = 0.9;

/// ⭐ **LA TAILLE RÉGLABLE** — DEMANDE (2026-12-03) : « régler la taille de l'applet de la
/// batterie ». Un facteur sur la police, 100 % = la taille d'origine.
pub const ECHELLE_DEFAUT: f32 = 1.0;
pub const ECHELLE_MIN: f32 = 0.5;
pub const ECHELLE_MAX: f32 = 4.0;
static ECHELLE_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000); // 1.0

pub fn echelle() -> f32 {
    f32::from_bits(ECHELLE_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Pose l'échelle, bornée ; une valeur non finie revient au défaut.
pub fn set_echelle(echelle: f32) {
    let bornee = if echelle.is_finite() { echelle.clamp(ECHELLE_MIN, ECHELLE_MAX) } else { ECHELLE_DEFAUT };
    ECHELLE_BITS.store(bornee.to_bits(), std::sync::atomic::Ordering::Relaxed);
}
const NOM_COURT_MAX: usize = 8;

/// Le glyphe `Segoe MDL2 Assets` de la pile pour ce niveau : `E850`–`E859` pour 0–90 %,
/// `E83F` pleine ; en charge `E85A`–`E862` et `E83E`.
pub fn glyphe_pour(pourcent: u8, en_charge: bool) -> String {
    let dixieme = u32::from(pourcent.min(100) / 10);
    let code = match (dixieme >= 10, en_charge) {
        (true, false) => 0xE83F,
        (true, true) => 0xE83E,
        (false, false) => 0xE850 + dixieme,
        (false, true) => 0xE85A + dixieme,
    };
    char::from_u32(code).map(String::from).unwrap_or_default()
}

/// Les marques que les pilotes mettent EN TÊTE du nom (« Logitech G502 X PLUS ») : sans ça,
/// toutes les souris d'une même marque s'afficheraient « Logitech » dans la bande du bas.
const MARQUES: &[&str] = &[
    "logitech", "logi", "razer", "steelseries", "corsair", "hyperx", "asus", "rog", "msi", "lamzu", "pulsar",
    "glorious", "keychron", "rapoo", "zowie", "roccat", "fnatic", "jabra", "sony", "jbl", "bose", "samsung",
    "apple", "microsoft", "nintendo", "8bitdo", "turtle", "astro", "audeze", "cherry", "wlmouse", "mchose",
    "attack", "aula", "ajazz", "akko", "atk", "darmoshark", "vaxee", "finalmouse", "xiaomi", "anker", "soundcore",
];

/// Le premier mot du nom de l'appareil, borné : « G502 X PLUS » → « G502 ». Une marque en tête est
/// sautée quand un autre mot suit : « Logitech G502 X PLUS » → « G502 ».
fn nom_court(nom: &str) -> String {
    let mut mots = nom.split_whitespace().peekable();
    if let Some(premier) = mots.peek() {
        if MARQUES.contains(&premier.to_lowercase().as_str()) {
            let marque = mots.next();
            if mots.peek().is_none() {
                return marque.unwrap_or("").chars().take(NOM_COURT_MAX).collect();
            }
        }
    }
    mots.next().unwrap_or("").chars().take(NOM_COURT_MAX).collect()
}

/// Le texte : un appareil après l'autre, « G502 47 %   Casque 12 % ».
pub fn texte_pour(niveaux: &[Niveau]) -> String {
    niveaux
        .iter()
        .map(|n| format!("{} {} %", nom_court(&n.nom), n.pourcent))
        .collect::<Vec<_>>()
        .join("   ")
}

/// Police (px) des deux textures, suivant la hauteur d'icône de la barre du bas.
pub fn police_px(layout: &DockLayout) -> i32 {
    let voulue = dock::bottom_icon_size_for(layout.bottom_thickness) * PART_POLICE * echelle();
    let plafond = (layout.bottom_thickness * PART_MAX_EPAISSEUR).max(POLICE_MIN as f32);
    (voulue.min(plafond).round() as i32).max(POLICE_MIN)
}

/// `(glyphe, texte)` : leurs rectangles, collés au bord droit de la bande du bas,
/// centrés verticalement dans son épaisseur. Le texte est le plus à droite.
pub fn rectangles(layout: &DockLayout, glyphe: (f32, f32), texte: (f32, f32)) -> ([f32; 4], [f32; 4]) {
    let milieu = layout.total_height - layout.bottom_thickness * 0.5;
    let droite = layout.total_width - layout.right_width - MARGE_DROITE;
    let rect_texte = [droite - texte.0, milieu - texte.1 * 0.5, texte.0, texte.1];
    let rect_glyphe = [rect_texte[0] - ECART - glyphe.0, milieu - glyphe.1 * 0.5, glyphe.0, glyphe.1];
    (rect_glyphe, rect_texte)
}

/// Le plus petit rectangle `[x, y, largeur, hauteur]` qui contient les deux.
pub fn union_rects(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (gauche, haut) = (a[0].min(b[0]), a[1].min(b[1]));
    let (droite, bas) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
    [gauche, haut, droite - gauche, bas - haut]
}

/// Vrai si le point est dans le rectangle `[x, y, largeur, hauteur]`.
pub fn contient(rect: [f32; 4], x: f32, y: f32) -> bool {
    x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]
}

/// La largeur que la rangée des dossiers doit céder (marge comprise) : zéro tant que
/// rien n'est à montrer.
pub fn largeur_reservee(glyphe: Option<f32>, texte: Option<f32>) -> f32 {
    match (glyphe, texte) {
        (Some(g), Some(t)) if g > 0.0 && t > 0.0 => g + ECART + t + MARGE_DROITE + ECART,
        _ => 0.0,
    }
}

pub struct Textes {
    glyphe: CachedText,
    texte: CachedText,
}

impl Textes {
    pub fn new() -> Self {
        Self { glyphe: CachedText::new(), texte: CachedText::new() }
    }

    /// À appeler à chaque image : ne régénère qu'au changement de texte ou de taille.
    /// `actif` faux (case décochée, ou pas de barre du bas) : les deux textures se
    /// vident et la réserve retombe à zéro.
    pub fn sync(&mut self, device: &ID3D11Device, layout: &DockLayout, actif: bool) -> Result<(), Box<dyn std::error::Error>> {
        let niveaux = if actif && layout.bottom_thickness > 0.0 { batterie_peripheriques::instantane() } else { Vec::new() };
        let (glyphe, texte) = match batterie_peripheriques::le_plus_bas(&niveaux) {
            Some(plus_bas) => (glyphe_pour(plus_bas.pourcent, plus_bas.en_charge), texte_pour(&niveaux)),
            None => (String::new(), String::new()),
        };
        let px = police_px(layout);
        self.glyphe.sync(device, &glyphe, px, topbar::MEDIA_GLYPH_FONT_NAME, false)?;
        self.texte.sync(device, &texte, px, topbar::SYS_MONITOR_FONT_NAME, false)?;
        dock::set_reserve_droite_du_bas(largeur_reservee(
            self.glyphe.texture().map(|(_, w, _)| w),
            self.texte.texture().map(|(_, w, _)| w),
        ));
        Ok(())
    }

    /// Le rectangle SURVOLABLE (glyphe + texte, coordonnées fenêtre), pour l'infobulle : ces
    /// indicateurs ne sont pas des icônes, `icon_at` ne les rend donc jamais.
    pub fn rect_survol(&self, layout: &DockLayout) -> Option<[f32; 4]> {
        let (_, wg, hg) = self.glyphe.texture()?;
        let (_, wt, ht) = self.texte.texture()?;
        let (rg, rt) = rectangles(layout, (wg, hg), (wt, ht));
        Some(union_rects(rg, rt))
    }

    /// Les deux quads (glyphe, texte) avec leur texture, ou `None` s'il n'y a rien à montrer.
    pub fn instances(&self, layout: &DockLayout, couleur: [f32; 3]) -> Option<[(&Texture, QuadInstance); 2]> {
        let (tg, wg, hg) = self.glyphe.texture()?;
        let (tt, wt, ht) = self.texte.texture()?;
        let (rg, rt) = rectangles(layout, (wg, hg), (wt, ht));
        Some([(tg, QuadInstance::new_glyph(rg, couleur)), (tt, QuadInstance::new_glyph(rt, couleur))])
    }
}

impl Default for Textes {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> DockLayout {
        DockLayout {
            total_width: 1920.0,
            total_height: 1080.0,
            top_thickness: 48.0,
            haut_colonnes: 48.0,
            left_width: 60.0,
            right_width: 70.0,
            bottom_thickness: 50.0,
        }
    }

    fn niveau(nom: &str, pourcent: u8, en_charge: bool) -> Niveau {
        Niveau { nom: nom.into(), pourcent, en_charge }
    }

    #[test]
    fn le_glyphe_suit_le_niveau_et_la_charge() {
        assert_eq!(glyphe_pour(0, false), "\u{E850}");
        assert_eq!(glyphe_pour(47, false), "\u{E854}");
        assert_eq!(glyphe_pour(99, false), "\u{E859}");
        assert_eq!(glyphe_pour(100, false), "\u{E83F}");
        assert_eq!(glyphe_pour(47, true), "\u{E85E}");
        assert_eq!(glyphe_pour(100, true), "\u{E83E}");
        assert_eq!(glyphe_pour(250, false), "\u{E83F}", "un pourcentage absurde est borné");
    }

    #[test]
    fn le_texte_nomme_chaque_appareil_par_son_premier_mot() {
        let n = [niveau("G502 X PLUS", 47, false), niveau("Casque", 12, true)];
        assert_eq!(texte_pour(&n), "G502 47 %   Casque 12 %");
        assert_eq!(texte_pour(&[]), "");
        assert_eq!(texte_pour(&[niveau("UnNomBeaucoupTropLong", 5, false)]), "UnNomBea 5 %");
    }

    #[test]
    fn la_zone_survolable_couvre_le_glyphe_et_le_texte_et_rien_d_autre() {
        let glyphe = [100.0, 10.0, 20.0, 20.0];
        let texte = [128.0, 12.0, 60.0, 16.0];
        let zone = union_rects(glyphe, texte);
        assert_eq!(zone, [100.0, 10.0, 88.0, 20.0]);
        assert!(contient(zone, 110.0, 20.0), "sur le glyphe");
        assert!(contient(zone, 150.0, 20.0), "sur le texte");
        assert!(!contient(zone, 99.0, 20.0), "à gauche");
        assert!(!contient(zone, 188.0, 20.0), "à droite : le bord est exclu");
        assert!(!contient(zone, 150.0, 31.0), "dessous");
    }

    #[test]
    fn la_marque_en_tete_du_nom_des_pilotes_est_sautee() {
        // Le nom RÉEL rendu par les pilotes pour la souris mesurée (2026-12-05).
        assert_eq!(nom_court("Logitech G502 X PLUS"), "G502");
        assert_eq!(nom_court("Razer Basilisk V3 Pro"), "Basilisk");
        // Une marque seule reste affichée : mieux que rien.
        assert_eq!(nom_court("Logitech"), "Logitech");
        assert_eq!(nom_court("Casque"), "Casque");
    }

    /// Le texte est collé au bord droit de la bande (avant la barre de droite), le
    /// glyphe juste avant lui, tous deux centrés dans l'épaisseur du bas.
    #[test]
    fn les_indicateurs_tiennent_dans_la_bande_du_bas_contre_la_barre_de_droite() {
        let l = layout();
        let (g, t) = rectangles(&l, (20.0, 20.0), (90.0, 18.0));
        let bord_bande = l.total_width - l.right_width;
        assert_eq!(t[0] + t[2], bord_bande - MARGE_DROITE, "le texte finit avant la barre de droite");
        assert_eq!(g[0] + g[2] + ECART, t[0], "le glyphe précède le texte");
        let milieu_bande = l.total_height - l.bottom_thickness * 0.5;
        assert_eq!(g[1] + g[3] * 0.5, milieu_bande);
        assert_eq!(t[1] + t[3] * 0.5, milieu_bande);
        assert!(g[1] >= l.total_height - l.bottom_thickness, "dans la bande, pas au-dessus");
    }

    /// ⛔ **ZÉRO TANT QUE RIEN N'EST MONTRÉ** : une réserve résiduelle rognerait la rangée
    /// des dossiers pour rien. Et elle couvre toute la largeur dessinée plus les marges.
    #[test]
    fn la_reserve_est_nulle_sans_indicateur_et_couvre_tout_sinon() {
        assert_eq!(largeur_reservee(None, None), 0.0);
        assert_eq!(largeur_reservee(Some(20.0), None), 0.0);
        assert_eq!(largeur_reservee(Some(0.0), Some(90.0)), 0.0);
        assert_eq!(largeur_reservee(Some(20.0), Some(90.0)), 20.0 + ECART + 90.0 + MARGE_DROITE + ECART);
    }

    #[test]
    fn la_police_suit_la_barre_du_bas_sans_descendre_sous_le_minimum() {
        set_echelle(1.0);
        let mut l = layout();
        assert!(police_px(&l) >= POLICE_MIN);
        l.bottom_thickness = 6.0;
        assert_eq!(police_px(&l), POLICE_MIN);
    }

    /// ⭐ **LE RÉGLAGE AGRANDIT, RESTE BORNÉ, ET NE SORT JAMAIS DE LA BANDE.** L'échelle est
    /// globale (une atomique) : ce test la remet à 100 % quoi qu'il arrive.
    #[test]
    fn l_echelle_agrandit_la_police_sans_depasser_la_barre() {
        let l = layout();
        set_echelle(1.0);
        let normale = police_px(&l);
        set_echelle(2.0);
        let double = police_px(&l);
        set_echelle(ECHELLE_MAX);
        let maximale = police_px(&l);
        set_echelle(f32::NAN);
        let non_finie = echelle();
        set_echelle(100.0);
        let bornee = echelle();
        set_echelle(-3.0);
        let plancher = echelle();
        set_echelle(1.0);

        assert!(double > normale, "200 % est plus grand que 100 % : {double} contre {normale}");
        assert!(maximale as f32 <= l.bottom_thickness * PART_MAX_EPAISSEUR, "jamais plus haut que la bande : {maximale}");
        assert_eq!(non_finie, ECHELLE_DEFAUT);
        assert_eq!(bornee, ECHELLE_MAX);
        assert_eq!(plancher, ECHELLE_MIN);
    }
}
