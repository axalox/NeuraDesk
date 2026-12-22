//! **LES WIDGETS SCRIPTÉS DANS LA BARRE DU HAUT** — l'affichage ; les scripts et leurs bornes sont dans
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

/// Autant de widgets au plus (`win32::widgets_scripts::MAX_MODS` en charge davantage, la barre n'a pas la place).
pub const MAX_AFFICHES: usize = 4;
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

/// ⭐ Le bord GAUCHE à ne pas franchir : le bord droit de la dernière case de la chaîne qui suit l'horloge (cloche,
/// minuteur, masque, réglages, enregistreur — leur place est réservée même cachée, comme celle de la note). Sans
/// horloge encore rendue : le milieu de l'écran.
pub fn limite_gauche(layout: &DockLayout, horloge: Option<(f32, f32)>) -> f32 {
    horloge.map_or(layout.total_width * 0.5, |(w, h)| {
        let [x, _, largeur, _] = topbar::rec_rect(layout, w, h);
        x + largeur + ECART
    })
}

/// Les textes d'UNE barre, à SA police.
pub struct Textes {
    textes: [CachedText; MAX_AFFICHES],
}

impl Textes {
    pub fn new() -> Self {
        Self { textes: std::array::from_fn(|_| CachedText::new()) }
    }

    /// À chaque frame : ne régénère que si le texte ou la police change.
    pub fn sync(&mut self, device: &ID3D11Device, layout: &DockLayout, taille_texte: Option<f32>) -> Result<(), Box<dyn std::error::Error>> {
        let px = topbar::sys_monitor_font_px(layout, taille_texte);
        let actuels = if crate::win32::widgets_scripts::actif() { crate::win32::widgets_scripts::textes() } else { Vec::new() };
        for (i, cache) in self.textes.iter_mut().enumerate() {
            cache.sync(device, actuels.get(i).map_or("", String::as_str), px, topbar::SYS_MONITOR_FONT_NAME, false)?;
        }
        Ok(())
    }

    pub fn instances(&self, bord_droit: f32, limite: f32, layout: &DockLayout, couleur: [f32; 3]) -> Vec<(&Texture, QuadInstance)> {
        let presents: Vec<(&Texture, f32, f32)> = self.textes.iter().filter_map(CachedText::texture).collect();
        let tailles: Vec<(f32, f32)> = presents.iter().map(|&(_, w, h)| (w, h)).collect();
        rectangles(bord_droit, limite, layout, &tailles)
            .into_iter()
            .zip(presents)
            .map(|(rect, (texture, _, _))| (texture, QuadInstance::new_glyph(rect, couleur)))
            .collect()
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
}
