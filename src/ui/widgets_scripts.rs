//! **LES WIDGETS SCRIPTÉS DANS LES BARRES** — l'affichage ; les scripts et leurs bornes sont dans
//! `win32::widgets_scripts`.
//!
//! Ils se posent à l'EXTRÉMITÉ GAUCHE de la moitié droite de la barre : à gauche de Verr. num / maj, donc
//! sans jamais déplacer un widget existant. Leur largeur est celle du texte rendu (elle change d'un relevé à
//! l'autre) — et comme RIEN ne s'ancre à gauche d'eux, ce balancement ne fait trembler personne.
//!
//! Barre PRIMAIRE seulement : les barres des écrans secondaires ne les montrent pas (voir `dock_instance`).

use windows::Win32::Graphics::Direct3D11::ID3D11Device;

use crate::dock_instance::CachedText;
use crate::gfx::texture::Texture;
use crate::gfx::QuadInstance;
use crate::ui::dock::DockLayout;
use crate::ui::topbar;
use crate::win32::widgets_scripts::Barre;

/// Autant de widgets au plus (`win32::widgets_scripts::MAX_MODS` en charge davantage, la barre n'a pas la place).
pub const MAX_AFFICHES: usize = 6;
/// Le vide entre deux widgets, et contre Verr. num.
const ECART: f32 = 14.0;

/// Les rectangles de `tailles`, de DROITE à GAUCHE à partir de `bord_droit` — PURE. `limite` : le bord GAUCHE
/// à ne pas franchir (voir `limite_gauche`) ; un widget qui le franchirait n'est pas rendu, ni ceux qui suivent.
pub fn rectangles(bord_droit: f32, limite: f32, layout: &DockLayout, tailles: &[(f32, f32)]) -> Vec<[f32; 4]> {
    let mut droite = bord_droit - ECART;
    let mut rects = Vec::new();
    for &(w, h) in tailles {
        let x = (droite - w).round();
        if x < limite {
            break;
        }
        rects.push([x, ((layout.top_thickness - h) * 0.5).round(), w, h]);
        droite = x - ECART;
    }
    rects
}

/// La barre du haut : à droite de l'horloge, puis, pour ceux qui n'y tiennent plus, à sa gauche.
/// `gauche` : (bord droit, limite) de cette seconde place, absente tant que l'horloge n'est pas rendue — PURE.
pub fn rectangles_haut(bord_droit: f32, limite: f32, gauche: Option<(f32, f32)>, layout: &DockLayout, tailles: &[(f32, f32)]) -> Vec<[f32; 4]> {
    let mut rects = rectangles(bord_droit, limite, layout, tailles);
    if let Some((droite, limite)) = gauche {
        rects.extend(rectangles(droite, limite, layout, &tailles[rects.len()..]));
    }
    rects
}

/// ⭐ Le bord GAUCHE à ne pas franchir : le bord droit de la dernière case de la chaîne qui suit l'horloge (cloche,
/// minuteur, masque, réglages, enregistreur — leur place est réservée même cachée, comme celle de la note). Sans
/// horloge encore rendue : le milieu de l'écran.
pub fn limite_gauche(layout: &DockLayout, horloge: Option<(f32, f32)>) -> f32 {
    horloge.map_or(layout.total_width * 0.5, |(w, h)| {
        let [x, _, largeur, _] = topbar::rec_rect(layout, w, h);
        x + largeur + ECART
    })
}

/// Marge entre les widgets de la barre du bas et ce qui les borde.
const MARGE_BAS: f32 = 16.0;
/// Barres latérales : dégagement sous le dernier widget, vide entre deux lignes, lignes au plus par widget.
const MARGE_COTE: f32 = 8.0;
const INTERLIGNE: f32 = 1.0;
const LIGNES_MAX: usize = 4;
/// Une colonne ne cède jamais plus que cette part de sa hauteur : les icônes passent d'abord.
const PART_MAX_COLONNE: f32 = 0.4;

/// Un texte en lignes courtes, pour une barre étroite — PURE. Coupé aux « · » puis aux espaces ; une valeur
/// reste avec son unité (« 34 % », « 12 °C »).
pub fn lignes_empilees(texte: &str) -> Vec<String> {
    let mut lignes: Vec<String> = Vec::new();
    for mot in texte.split_whitespace().filter(|m| *m != "·") {
        let unite = matches!(mot, "%" | "°C" | "°F");
        match lignes.last_mut() {
            Some(l) if unite => {
                l.push(' ');
                l.push_str(mot);
            }
            _ => lignes.push(mot.to_string()),
        }
    }
    lignes.truncate(LIGNES_MAX);
    lignes
}

/// Barre du bas : de droite à gauche depuis `droite`, sans franchir `limite` — PURE.
pub fn rectangles_bas(droite: f32, limite: f32, layout: &DockLayout, tailles: &[(f32, f32)]) -> Vec<[f32; 4]> {
    let milieu = layout.total_height - layout.bottom_thickness * 0.5;
    let mut droite = droite;
    let mut rects = Vec::new();
    for &(w, h) in tailles {
        let x = (droite - w).round();
        if x < limite {
            break;
        }
        rects.push([x, (milieu - h * 0.5).round(), w, h]);
        droite = x - ECART;
    }
    rects
}

/// Barre latérale : les widgets empilés au BAS de la colonne `[x, largeur]`, dans l'ordre des fichiers de haut en
/// bas, chaque ligne centrée et réduite à la largeur — PURE. `tailles[i]` : les lignes du widget `i`. Rend les
/// rectangles (un par ligne posée) et la hauteur à réserver ; un widget qui dépasserait le plafond est écarté.
pub fn rectangles_cote(x: f32, largeur: f32, layout: &DockLayout, tailles: &[Vec<(f32, f32)>]) -> (Vec<Vec<[f32; 4]>>, f32) {
    let utile = largeur - 4.0;
    let plafond = (layout.total_height - layout.haut_colonnes) * PART_MAX_COLONNE;
    if utile <= 0.0 {
        return (Vec::new(), 0.0);
    }
    let reduites: Vec<Vec<(f32, f32)>> = tailles
        .iter()
        .map(|lignes| {
            lignes
                .iter()
                .map(|&(w, h)| {
                    let echelle = (utile / w).min(1.0);
                    ((w * echelle).floor(), (h * echelle).floor())
                })
                .collect()
        })
        .collect();
    let mut hauteur = MARGE_COTE;
    let mut retenus = 0;
    for lignes in &reduites {
        let bloc: f32 = lignes.iter().map(|&(_, h)| h + INTERLIGNE).sum::<f32>() + ECART * 0.5;
        if lignes.is_empty() || hauteur + bloc > plafond {
            break;
        }
        hauteur += bloc;
        retenus += 1;
    }
    if retenus == 0 {
        return (Vec::new(), 0.0);
    }
    let mut y = layout.total_height - hauteur;
    let rects = reduites[..retenus]
        .iter()
        .map(|lignes| {
            y += ECART * 0.5;
            lignes
                .iter()
                .map(|&(w, h)| {
                    let rect = [(x + (largeur - w) * 0.5).round(), y.round(), w, h];
                    y += h + INTERLIGNE;
                    rect
                })
                .collect()
        })
        .collect();
    (rects, hauteur)
}

/// Les textes d'UNE barre.
pub struct Textes {
    barre: Barre,
    caches: Vec<CachedText>,
    /// Le nombre de lignes de chaque widget, dans l'ordre de `caches`.
    lignes: Vec<usize>,
}

impl Textes {
    pub fn new(barre: Barre) -> Self {
        Self { barre, caches: Vec::new(), lignes: Vec::new() }
    }

    fn lateral(&self) -> bool {
        matches!(self.barre, Barre::Gauche | Barre::Droite)
    }

    /// À chaque frame : ne régénère que si le texte ou la police change.
    pub fn sync(&mut self, device: &ID3D11Device, layout: &DockLayout, taille_texte: Option<f32>) -> Result<(), Box<dyn std::error::Error>> {
        let px = topbar::sys_monitor_font_px(layout, taille_texte);
        let mut textes = crate::win32::widgets_scripts::textes(self.barre);
        textes.truncate(MAX_AFFICHES);
        let lignes: Vec<Vec<String>> = textes.into_iter().map(|t| if self.lateral() { lignes_empilees(&t) } else { vec![t] }).collect();
        self.lignes = lignes.iter().map(Vec::len).collect();
        let total: usize = self.lignes.iter().sum();
        self.caches.resize_with(total, CachedText::new);
        for (cache, ligne) in self.caches.iter_mut().zip(lignes.iter().flatten()) {
            cache.sync(device, ligne, px, topbar::SYS_MONITOR_FONT_NAME, false)?;
        }
        Ok(())
    }

    fn textures(&self) -> Vec<(&Texture, f32, f32)> {
        self.caches.iter().filter_map(CachedText::texture).collect()
    }

    fn quads<'a>(textures: Vec<(&'a Texture, f32, f32)>, rects: impl IntoIterator<Item = [f32; 4]>, couleur: [f32; 3]) -> Vec<(&'a Texture, QuadInstance)> {
        rects.into_iter().zip(textures).map(|(rect, (texture, _, _))| (texture, QuadInstance::new_glyph(rect, couleur))).collect()
    }

    /// Barre du HAUT.
    pub fn instances(&self, bord_droit: f32, limite: f32, gauche: Option<(f32, f32)>, layout: &DockLayout, couleur: [f32; 3]) -> Vec<(&Texture, QuadInstance)> {
        let textures = self.textures();
        let tailles: Vec<(f32, f32)> = textures.iter().map(|&(_, w, h)| (w, h)).collect();
        let rects = rectangles_haut(bord_droit, limite, gauche, layout, &tailles);
        Self::quads(textures, rects, couleur)
    }

    /// Barre du BAS, à gauche des indicateurs de batterie ; rend aussi la largeur à réserver.
    pub fn instances_bas(&self, layout: &DockLayout, batterie: f32, couleur: [f32; 3]) -> (Vec<(&Texture, QuadInstance)>, f32) {
        if layout.bottom_thickness <= 0.0 {
            return (Vec::new(), 0.0);
        }
        let textures = self.textures();
        let tailles: Vec<(f32, f32)> = textures.iter().map(|&(_, w, h)| (w, h)).collect();
        let droite = layout.total_width - layout.right_width - batterie - MARGE_BAS;
        let limite = layout.left_width + (layout.total_width - layout.left_width - layout.right_width) * 0.5;
        let rects = rectangles_bas(droite, limite, layout, &tailles);
        let largeur = rects.last().map_or(0.0, |r| droite - r[0] + MARGE_BAS + ECART);
        (Self::quads(textures, rects, couleur), largeur)
    }

    /// Barre latérale ; rend aussi la hauteur à réserver au bas de la colonne.
    pub fn instances_cote(&self, layout: &DockLayout, couleur: [f32; 3]) -> (Vec<(&Texture, QuadInstance)>, f32) {
        let (x, largeur) = match self.barre {
            Barre::Gauche => (0.0, layout.left_width),
            _ => (layout.total_width - layout.right_width, layout.right_width),
        };
        let textures = self.textures();
        let mut reste = textures.iter();
        let tailles: Vec<Vec<(f32, f32)>> = self.lignes.iter().map(|&n| reste.by_ref().take(n).map(|&(_, w, h)| (w, h)).collect()).collect();
        let (rects, hauteur) = rectangles_cote(x, largeur, layout, &tailles);
        (Self::quads(textures, rects.into_iter().flatten(), couleur), hauteur)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> DockLayout {
        DockLayout { total_width: 1920.0, total_height: 1080.0, top_thickness: 48.0, haut_colonnes: 48.0, left_width: 60.0, right_width: 70.0, bottom_thickness: 50.0 }
    }

    #[test]
    fn les_widgets_se_rangent_de_droite_a_gauche() {
        let r = rectangles(1500.0, 960.0, &layout(), &[(100.0, 20.0), (60.0, 20.0)]);
        assert_eq!(r[0], [1500.0 - ECART - 100.0, 14.0, 100.0, 20.0]);
        assert_eq!(r[1][0] + r[1][2], r[0][0] - ECART, "le second finit un écart avant le premier");
    }

    #[test]
    fn les_widgets_qui_debordent_passent_a_gauche_de_l_horloge() {
        let tailles = [(100.0, 20.0), (300.0, 20.0), (50.0, 20.0)];
        let r = rectangles_haut(1200.0, 1060.0, Some((900.0, 400.0)), &layout(), &tailles);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1][0], 900.0 - ECART - 300.0);
        assert_eq!(r[2][0] + r[2][2], r[1][0] - ECART);
        assert_eq!(rectangles_haut(1200.0, 1060.0, None, &layout(), &tailles).len(), 1);
    }

    #[test]
    fn la_limite_suit_la_chaine_apres_l_horloge() {
        let sans_horloge = limite_gauche(&layout(), None);
        assert_eq!(sans_horloge, 960.0);
        let avec = limite_gauche(&layout(), Some((90.0, 24.0)));
        assert!(avec > 960.0 + 90.0 * 0.5, "après l'horloge ET ses cinq cases : {avec}");
    }

    #[test]
    fn un_widget_qui_franchit_la_moitie_de_l_ecran_n_est_pas_rendu() {
        let r = rectangles(1500.0, 960.0, &layout(), &[(30.0, 20.0), (700.0, 20.0), (10.0, 20.0)]);
        assert_eq!(r.len(), 1, "le premier tient, le deuxième déborde, et celui d'après n'est plus tenté");
    }

    #[test]
    fn un_texte_s_empile_sans_separer_une_valeur_de_son_unite() {
        assert_eq!(lignes_empilees("Claude 7 % · 14 %"), ["Claude", "7 %", "14 %"]);
        assert_eq!(lignes_empilees("Paris · 12.5 °C"), ["Paris", "12.5 °C"]);
        assert_eq!(lignes_empilees("a b c d e f").len(), LIGNES_MAX);
    }

    #[test]
    fn les_widgets_lateraux_tiennent_dans_la_largeur_au_bas_de_la_colonne() {
        let l = layout();
        let (rects, hauteur) = rectangles_cote(0.0, 60.0, &l, &[vec![(112.0, 20.0)], vec![(30.0, 20.0)]]);
        assert_eq!(rects[0][0][2], 56.0, "réduit à la largeur");
        assert!(rects.iter().flatten().all(|r| r[0] >= 0.0 && r[0] + r[2] <= 60.0 && r[1] >= l.total_height - hauteur && r[1] + r[3] <= l.total_height));
        assert!(rects[0][0][1] + rects[0][0][3] <= rects[1][0][1], "sans chevauchement");
        assert_eq!(rectangles_cote(0.0, 0.0, &l, &[vec![(30.0, 20.0)]]).1, 0.0, "barre absente : rien");
        assert_eq!(rectangles_cote(0.0, 60.0, &l, &[]).1, 0.0, "aucun widget : rien");
        assert_eq!(rectangles_cote(0.0, 60.0, &l, &[vec![(30.0, 900.0)]]).1, 0.0, "trop haut : écarté");
    }

    #[test]
    fn les_widgets_du_bas_s_arretent_a_la_limite() {
        let r = rectangles_bas(1800.0, 1600.0, &layout(), &[(100.0, 20.0), (200.0, 20.0)]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0][0] + r[0][2], 1800.0);
    }
}
