//! **L'aperçu d'une fenêtre RÉDUITE** (voir `win32::window_previews`).
//!
//! Windows.Graphics.Capture ne livre RIEN d'une fenêtre réduite — mesuré : la
//! session s'ouvre, annonce la taille de l'icône (219x39) et n'envoie aucune
//! image, d'où une cellule vide. DWM, lui, garde le dernier contenu : sa
//! miniature le montre, à la vraie taille. Une fenêtre NÉE réduite n'a jamais
//! rien dessiné ; DWM y met de lui-même un carton à l'icône du programme.
//!
//! ⛔ DWM compose la miniature PAR-DESSUS notre dessin : la croix de fermeture
//! et la surbrillance doivent rester hors de son rectangle (`rect_miniature`).

use windows::core::Result;
use windows::Win32::Foundation::{HWND, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowThreadProcessId, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

use crate::win32::window_previews::{close_rect, fit_rect};

/// Liseré laissé autour de la miniature, où se voit la surbrillance.
const LISERE: f32 = 4.0;
/// En dessous, une hauteur est celle d'une fenêtre réduite, pas d'un contenu.
const HAUTEUR_PLAUSIBLE: f32 = 64.0;
/// Côté de l'icône du repli, en part de la hauteur de la vignette, et ses bornes.
const PART_ICONE: f32 = 0.35;
const ICONE_MIN: f32 = 24.0;
pub(super) const ICONE_MAX: f32 = 96.0;
const ECART_MENTION: f32 = 6.0;

/// Ce qu'une cellule montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// L'image de Windows.Graphics.Capture, vivante ou figée.
    Capture,
    /// La miniature DWM.
    Miniature,
    /// L'icône du programme et « Fenêtre réduite ».
    Mention,
    /// La première image n'est pas encore arrivée, ou la capture est refusée.
    Attente,
}

/// Une image déjà capturée l'emporte : réduite pendant l'aperçu, la fenêtre
/// garde la dernière ; restaurée, elle quitte la miniature dès que la capture
/// a livré, pas avant.
pub(super) fn choisir_source(reduite: bool, a_une_image: bool, a_une_miniature: bool) -> Source {
    match (a_une_image, a_une_miniature, reduite) {
        (true, ..) => Source::Capture,
        (false, true, _) => Source::Miniature,
        (false, false, true) => Source::Mention,
        (false, false, false) => Source::Attente,
    }
}

/// Les proportions à respecter : celles de DWM, sauf s'il rend la taille d'une
/// fenêtre réduite — alors celles qu'elle aura une fois restaurée.
fn taille_du_contenu(dwm: (f32, f32), restauree: (f32, f32)) -> (f32, f32) {
    if dwm.0 > 0.0 && dwm.1 >= HAUTEUR_PLAUSIBLE {
        dwm
    } else {
        restauree
    }
}

/// Où poser la miniature dans `vignette` : en entier, et jamais sous la croix.
/// La place de la croix est réservée même sans survol, sinon la miniature
/// changerait de taille sous le pointeur.
fn rect_miniature(contenu: (f32, f32), vignette: [f32; 4]) -> [f32; 4] {
    let [x, y, l, h] = vignette;
    let dedans = [x + LISERE, y + LISERE, l - LISERE * 2.0, h - LISERE * 2.0];
    let croix = close_rect(vignette);
    let plein = fit_rect(contenu.0, contenu.1, dedans);
    if plein[0] + plein[2] <= croix[0] {
        return plein;
    }
    fit_rect(contenu.0, contenu.1, [dedans[0], dedans[1], croix[0] - LISERE - dedans[0], dedans[3]])
}

/// Rectangles de l'icône et du texte du repli, centrés ensemble.
pub(super) fn poser_mention(vignette: [f32; 4], icone: (f32, f32), texte: (f32, f32)) -> ([f32; 4], [f32; 4]) {
    let [x, y, l, h] = vignette;
    let cote = (h * PART_ICONE).clamp(ICONE_MIN, ICONE_MAX);
    let haut = y + (h - cote - ECART_MENTION - texte.1) * 0.5;
    let rect_icone = fit_rect(icone.0, icone.1, [x + (l - cote) * 0.5, haut, cote, cote]);
    let echelle = (l / texte.0.max(1.0)).min(1.0);
    let (tl, th) = (texte.0 * echelle, texte.1 * echelle);
    (rect_icone, [(x + (l - tl) * 0.5).round(), (haut + cote + ECART_MENTION).round(), tl, th])
}

/// Taille qu'aura la fenêtre une fois restaurée.
fn taille_restauree(hwnd: HWND) -> (f32, f32) {
    let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(hwnd, &mut placement) }.is_err() {
        return (16.0, 9.0);
    }
    let r = placement.rcNormalPosition;
    if placement.flags.contains(WPF_RESTORETOMAXIMIZED) {
        let (_, _, l, h) = crate::win32::tooltip::monitor_bounds((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        return (l as f32, h as f32);
    }
    ((r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

/// Une miniature DWM enregistrée, rendue à DWM quand elle est lâchée.
pub(super) struct Miniature {
    id: isize,
    source: HWND,
    posee: Option<[i32; 4]>,
}

impl Miniature {
    /// `None` si DWM ne sait pas montrer cette fenêtre.
    pub(super) fn new(panneau: HWND, source: HWND) -> Option<Self> {
        match unsafe { DwmRegisterThumbnail(panneau, source) } {
            Ok(id) => Some(Self { id, source, posee: None }),
            Err(e) => {
                crate::diag!("[apercus] miniature refusee : {e:?}");
                None
            }
        }
    }

    /// Pose la miniature dans `vignette` (repère du panneau). L'opacité reste
    /// pleine : c'est celle de la fenêtre du panneau qui fait le fondu.
    pub(super) fn poser(&mut self, vignette: [f32; 4]) -> Result<()> {
        let SIZE { cx, cy } = unsafe { DwmQueryThumbnailSourceSize(self.id) }?;
        let contenu = taille_du_contenu((cx as f32, cy as f32), taille_restauree(self.source));
        let [x, y, l, h] = rect_miniature(contenu, vignette);
        let bords = [x, y, x + l, y + h].map(|v| v.round() as i32);
        if self.posee == Some(bords) {
            return Ok(());
        }
        let proprietes = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: bords[0], top: bords[1], right: bords[2], bottom: bords[3] },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe { DwmUpdateThumbnailProperties(self.id, &proprietes) }?;
        self.posee = Some(bords);
        Ok(())
    }
}

impl Drop for Miniature {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.id) };
    }
}

/// L'icône du programme qui possède la fenêtre, en RGBA.
pub(super) fn icone_du_programme(hwnd: HWND) -> Option<(u32, u32, Vec<u8>)> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let (_, chemin) = crate::win32::app_identity::process_image_name(pid)?;
    crate::win32::cef_dash::file_icon_rgba(std::path::Path::new(&chemin), ICONE_MAX as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_source_suit_letat_de_la_fenetre() {
        assert_eq!(choisir_source(true, false, true), Source::Miniature, "déjà réduite");
        assert_eq!(choisir_source(true, true, false), Source::Capture, "réduite pendant l'aperçu : image figée");
        assert_eq!(choisir_source(true, false, false), Source::Mention, "DWM n'a rien : jamais vide");
        assert_eq!(choisir_source(false, false, true), Source::Miniature, "restaurée, capture pas encore là");
        assert_eq!(choisir_source(false, true, true), Source::Capture, "restaurée, capture arrivée");
        assert_eq!(choisir_source(false, false, false), Source::Attente);
    }

    #[test]
    fn une_taille_de_fenetre_reduite_cede_a_la_taille_restauree() {
        assert_eq!(taille_du_contenu((1600.0, 900.0), (800.0, 600.0)), (1600.0, 900.0));
        assert_eq!(taille_du_contenu((219.0, 39.0), (800.0, 600.0)), (800.0, 600.0));
        assert_eq!(taille_du_contenu((0.0, 0.0), (800.0, 600.0)), (800.0, 600.0));
    }

    /// ⛔ DWM passe par-dessus notre dessin : une miniature sous la croix la cacherait.
    #[test]
    fn la_miniature_ne_touche_jamais_la_croix_ni_les_bords() {
        for largeur in [96.0, 120.0, 240.0, 1440.0] {
            let vignette = [10.0, 20.0, largeur, (largeur * 9.0_f32 / 16.0).round()];
            let croix = close_rect(vignette);
            for (cw, ch) in [(1920.0, 1080.0), (800.0, 600.0), (400.0, 900.0), (3000.0, 300.0)] {
                let [x, y, l, h] = rect_miniature((cw, ch), vignette);
                assert!(l > 0.0 && h > 0.0, "{largeur} {cw}x{ch}");
                assert!(x + l <= croix[0], "{largeur} {cw}x{ch} : sous la croix");
                assert!(x >= vignette[0] + LISERE - 0.01 && y >= vignette[1] + LISERE - 0.01);
                assert!(y + h <= vignette[1] + vignette[3] - LISERE + 0.01);
                assert!((l / h - cw / ch).abs() < 0.01, "{largeur} {cw}x{ch} : déformée");
            }
        }
    }

    #[test]
    fn la_mention_tient_dans_la_vignette() {
        for largeur in [96.0, 240.0, 1440.0] {
            let v = [10.0, 20.0, largeur, (largeur * 9.0_f32 / 16.0).round()];
            let (i, t) = poser_mention(v, (48.0, 48.0), (110.0, 16.0));
            for r in [i, t] {
                assert!(r[0] >= v[0] - 0.5 && r[0] + r[2] <= v[0] + v[2] + 0.5, "{largeur} {r:?}");
                assert!(r[1] >= v[1] && r[1] + r[3] <= v[1] + v[3], "{largeur} {r:?}");
            }
            assert!(i[1] + i[3] <= t[1], "l'icône est au-dessus du texte");
        }
    }
}
