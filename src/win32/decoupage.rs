//! **DÉTOURER UN SUJET, ET LUI DONNER SON CONTOUR ET SON OMBRE** — la partie PURE
//! des « autocollants » de l'éditeur d'image (idée d'OddSnap, 2026-12-22). Aucun
//! modèle ici : `win32::autocollants` l'exécute (dans un sous-processus) et
//! n'emploie que ces fonctions autour.
//!
//! La chaîne est celle de `rembg` avec U²-Net, que ses modèles attendent :
//! 1. [`preparer`] : l'image en RVB, réduite à `taille × taille`, divisée par son
//!    maximum puis normalisée par canal, rangée en NCHW ;
//! 2. le modèle rend une carte de probabilité `taille × taille` ;
//! 3. [`masque_en_alpha`] : étirée entre 0 et 1, agrandie à la taille de l'image ;
//! 4. [`decouper`] : le masque devient le canal alpha ;
//! 5. [`avec_contour_et_ombre`] : un liseré blanc (dilatation du canal alpha) et
//!    une ombre portée floue, sur une toile agrandie d'autant.

use image::imageops::{self, FilterType};
use image::{GrayImage, Luma, Rgba, RgbaImage};

/// Moyenne et écart-type par canal des modèles U²-Net (ceux d'ImageNet).
pub const MOYENNE: [f32; 3] = [0.485, 0.456, 0.406];
pub const ECART: [f32; 3] = [0.229, 0.224, 0.225];

/// Opacité maximale de l'ombre portée, et son décalage vers le bas (en pixels du
/// contour : proportionnel à la taille de l'image, voir `avec_contour_et_ombre`).
const OPACITE_OMBRE: f32 = 0.45;

/// **L'ENTRÉE DU MODÈLE** : `3 × taille × taille` flottants, canal par canal (NCHW).
pub fn preparer(image: &RgbaImage, taille: u32, moyenne: [f32; 3], ecart: [f32; 3]) -> Vec<f32> {
    let petite = imageops::resize(image, taille, taille, FilterType::Lanczos3);
    // rembg divise par le maximum de TOUTE l'image réduite (pas par 255) : une
    // image sombre est donc ré-étalée avant la normalisation.
    let maximum = petite.pixels().flat_map(|p| p.0[..3].iter().copied()).max().unwrap_or(0).max(1) as f32;
    let n = (taille * taille) as usize;
    let mut sortie = vec![0.0f32; 3 * n];
    for (i, p) in petite.pixels().enumerate() {
        for c in 0..3 {
            sortie[c * n + i] = (p.0[c] as f32 / maximum - moyenne[c]) / ecart[c];
        }
    }
    sortie
}

/// **LA SORTIE DU MODÈLE EN CANAL ALPHA** : `carte` (`taille × taille`, valeurs
/// quelconques) est étirée entre son minimum et son maximum puis agrandie à
/// `largeur × hauteur`. Une carte plate (tout égal) donne un masque vide : le
/// sujet n'a pas été trouvé, mieux vaut rien que tout.
pub fn masque_en_alpha(carte: &[f32], taille: u32, largeur: u32, hauteur: u32) -> Result<GrayImage, String> {
    if carte.len() != (taille * taille) as usize {
        return Err(format!("la sortie du modèle fait {} valeurs, {} attendues", carte.len(), taille * taille));
    }
    let (min, max) = carte.iter().fold((f32::MAX, f32::MIN), |(mn, mx), &v| (mn.min(v), mx.max(v)));
    let etendue = max - min;
    let petit = GrayImage::from_fn(taille, taille, |x, y| {
        let v = carte[(y * taille + x) as usize];
        let n = if etendue > 1e-6 { (v - min) / etendue } else { 0.0 };
        Luma([(n.clamp(0.0, 1.0) * 255.0).round() as u8])
    });
    Ok(imageops::resize(&petit, largeur, hauteur, FilterType::Lanczos3))
}

/// L'image dont le canal alpha est `masque` (multiplié par l'alpha d'origine).
pub fn decouper(image: &RgbaImage, masque: &GrayImage) -> RgbaImage {
    let mut sortie = image.clone();
    for (p, m) in sortie.pixels_mut().zip(masque.pixels()) {
        p.0[3] = (p.0[3] as u16 * m.0[0] as u16 / 255) as u8;
    }
    sortie
}

/// La dilatation du canal alpha de `alpha` par un DISQUE de rayon `rayon`.
fn dilater(alpha: &GrayImage, rayon: u32) -> GrayImage {
    if rayon == 0 {
        return alpha.clone();
    }
    let (l, h) = alpha.dimensions();
    let r = rayon as i64;
    // Demi-largeur du disque à chaque décalage vertical.
    let demi: Vec<i64> = (-r..=r).map(|dy| ((r * r - dy * dy) as f64).sqrt().floor() as i64).collect();
    // 1re passe, par ligne : le maximum glissant sur chaque demi-largeur utile.
    // Calculé ligne par ligne pour chaque demi-largeur distincte (au plus `rayon + 1`).
    let mut par_demi: Vec<Option<Vec<u8>>> = vec![None; rayon as usize + 1];
    for &w in &demi {
        let w = w as usize;
        if par_demi[w].is_some() {
            continue;
        }
        let mut horizontal = vec![0u8; (l * h) as usize];
        for y in 0..h {
            let ligne = &alpha.as_raw()[(y * l) as usize..((y + 1) * l) as usize];
            for x in 0..l as usize {
                let debut = x.saturating_sub(w);
                let fin = (x + w).min(l as usize - 1);
                horizontal[y as usize * l as usize + x] = *ligne[debut..=fin].iter().max().unwrap_or(&0);
            }
        }
        par_demi[w] = Some(horizontal);
    }
    // 2e passe : pour chaque pixel, le maximum sur les lignes voisines.
    GrayImage::from_fn(l, h, |x, y| {
        let mut m = 0u8;
        for (k, &w) in demi.iter().enumerate() {
            let yy = y as i64 + k as i64 - r;
            if yy < 0 || yy >= h as i64 {
                continue;
            }
            let v = par_demi[w as usize].as_ref().map_or(0, |t| t[yy as usize * l as usize + x as usize]);
            m = m.max(v);
        }
        Luma([m])
    })
}

/// Une image teinte unie `couleur` dont l'alpha est `alpha`.
fn teinte(alpha: &GrayImage, couleur: [u8; 3], opacite: f32) -> RgbaImage {
    RgbaImage::from_fn(alpha.width(), alpha.height(), |x, y| {
        let a = (alpha.get_pixel(x, y).0[0] as f32 * opacite).round() as u8;
        Rgba([couleur[0], couleur[1], couleur[2], a])
    })
}

/// Les mesures d'un contour et d'une ombre pour une image de `largeur × hauteur`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effets {
    pub contour: u32,
    pub ombre: bool,
}

impl Effets {
    /// Un contour proportionnel à la taille du sujet (≈ 1,6 % du petit côté, 4 px au moins).
    pub fn pour(largeur: u32, hauteur: u32, contour: bool, ombre: bool) -> Self {
        let rayon = if contour { (largeur.min(hauteur) / 60).max(4) } else { 0 };
        Effets { contour: rayon, ombre }
    }

    fn flou_ombre(self, largeur: u32, hauteur: u32) -> u32 {
        (largeur.min(hauteur) / 80).max(4)
    }

    /// La marge ajoutée de chaque côté, pour que ni le contour ni l'ombre ne soient rognés.
    pub fn marge(self, largeur: u32, hauteur: u32) -> u32 {
        let ombre = if self.ombre { self.flou_ombre(largeur, hauteur) * 4 } else { 0 };
        self.contour + ombre
    }
}

/// **LE CONTOUR ET L'OMBRE** : une toile agrandie de [`Effets::marge`], l'ombre
/// d'abord (alpha du sujet + contour, flouté, décalé vers le bas), le liseré blanc,
/// puis le sujet par-dessus.
pub fn avec_contour_et_ombre(sujet: &RgbaImage, effets: Effets) -> RgbaImage {
    if effets.contour == 0 && !effets.ombre {
        return sujet.clone();
    }
    let (l, h) = sujet.dimensions();
    let marge = effets.marge(l, h);
    let (lt, ht) = (l + 2 * marge, h + 2 * marge);
    let mut toile = RgbaImage::new(lt, ht);

    let mut alpha = GrayImage::new(lt, ht);
    for (x, y, p) in sujet.enumerate_pixels() {
        alpha.put_pixel(x + marge, y + marge, Luma([p.0[3]]));
    }
    let forme = dilater(&alpha, effets.contour);

    if effets.ombre {
        let flou = effets.flou_ombre(l, h);
        let decalage = flou as i64;
        let mut ombre = RgbaImage::new(lt, ht);
        let teintee = teinte(&forme, [0, 0, 0], OPACITE_OMBRE);
        imageops::overlay(&mut ombre, &teintee, 0, decalage);
        let ombre = imageops::blur(&ombre, flou as f32);
        imageops::overlay(&mut toile, &ombre, 0, 0);
    }
    if effets.contour > 0 {
        imageops::overlay(&mut toile, &teinte(&forme, [255, 255, 255], 1.0), 0, 0);
    }
    imageops::overlay(&mut toile, sujet, marge as i64, marge as i64);
    toile
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uni(l: u32, h: u32, p: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(l, h, Rgba(p))
    }

    #[test]
    fn la_preparation_range_en_nchw_et_normalise() {
        // Une image uniforme (100, 150, 200) : le maximum vaut 200.
        let entree = preparer(&uni(8, 8, [100, 150, 200, 255]), 4, MOYENNE, ECART);
        assert_eq!(entree.len(), 3 * 16);
        let attendu = |c: usize, v: f32| (v / 200.0 - MOYENNE[c]) / ECART[c];
        for i in 0..16 {
            assert!((entree[i] - attendu(0, 100.0)).abs() < 1e-3, "canal R");
            assert!((entree[16 + i] - attendu(1, 150.0)).abs() < 1e-3, "canal V");
            assert!((entree[32 + i] - attendu(2, 200.0)).abs() < 1e-3, "canal B");
        }
    }

    #[test]
    fn une_image_noire_ne_divise_pas_par_zero() {
        let entree = preparer(&uni(4, 4, [0, 0, 0, 255]), 2, MOYENNE, ECART);
        assert!(entree.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn le_masque_est_etire_entre_zero_et_un_et_agrandi() {
        // Moitié gauche à -3, moitié droite à +5 : après étirement 0 et 255.
        let carte: Vec<f32> = (0..16).map(|i| if i % 4 < 2 { -3.0 } else { 5.0 }).collect();
        let m = masque_en_alpha(&carte, 4, 8, 8).unwrap();
        assert_eq!(m.dimensions(), (8, 8));
        // Lanczos dépasse un peu près d'un bord net (comme rembg) : des seuils, pas des égalités.
        assert!(m.get_pixel(0, 4).0[0] < 32, "côté bas : {}", m.get_pixel(0, 4).0[0]);
        assert!(m.get_pixel(7, 4).0[0] > 223, "côté haut : {}", m.get_pixel(7, 4).0[0]);
    }

    #[test]
    fn une_carte_plate_donne_un_masque_vide() {
        let m = masque_en_alpha(&[0.7; 16], 4, 4, 4).unwrap();
        assert!(m.pixels().all(|p| p.0[0] == 0));
    }

    #[test]
    fn une_sortie_de_mauvaise_taille_est_refusee() {
        assert!(masque_en_alpha(&[0.0; 15], 4, 4, 4).is_err());
    }

    #[test]
    fn decouper_multiplie_l_alpha_et_garde_les_couleurs() {
        let image = uni(2, 1, [10, 20, 30, 255]);
        let masque = GrayImage::from_raw(2, 1, vec![255, 0]).unwrap();
        let d = decouper(&image, &masque);
        assert_eq!(d.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(d.get_pixel(1, 0).0[3], 0);
        assert_eq!(d.get_pixel(1, 0).0[..3], [10, 20, 30]);
    }

    #[test]
    fn la_dilatation_epaissit_d_un_disque_exact() {
        let mut a = GrayImage::new(21, 21);
        a.put_pixel(10, 10, Luma([255]));
        let d = dilater(&a, 3);
        assert_eq!(d.get_pixel(13, 10).0[0], 255, "3 px à droite");
        assert_eq!(d.get_pixel(10, 7).0[0], 255, "3 px en haut");
        assert_eq!(d.get_pixel(14, 10).0[0], 0, "4 px : hors du disque");
        assert_eq!(d.get_pixel(13, 13).0[0], 0, "la diagonale (3;3) est hors du disque de rayon 3");
        assert_eq!(d.get_pixel(12, 12).0[0], 255, "(2;2) est dedans");
    }

    #[test]
    fn sans_effet_l_image_est_rendue_telle_quelle() {
        let s = uni(5, 5, [1, 2, 3, 200]);
        assert_eq!(avec_contour_et_ombre(&s, Effets { contour: 0, ombre: false }), s);
    }

    #[test]
    fn le_contour_agrandit_la_toile_et_borde_de_blanc() {
        let mut s = RgbaImage::new(20, 20);
        for y in 5..15 {
            for x in 5..15 {
                s.put_pixel(x, y, Rgba([200, 0, 0, 255]));
            }
        }
        let e = Effets { contour: 4, ombre: false };
        let r = avec_contour_et_ombre(&s, e);
        assert_eq!(r.dimensions(), (28, 28), "marge de 4 de chaque côté");
        // Le sujet est resté rouge, décalé de la marge.
        assert_eq!(r.get_pixel(4 + 10, 4 + 10).0, [200, 0, 0, 255]);
        // Juste à gauche du sujet (dans le contour) : blanc opaque.
        assert_eq!(r.get_pixel(4 + 3, 4 + 10).0, [255, 255, 255, 255]);
        // Le coin de la toile reste transparent.
        assert_eq!(r.get_pixel(0, 0).0[3], 0);
    }

    #[test]
    fn l_ombre_est_sombre_sous_le_sujet_et_decalee_vers_le_bas() {
        let mut s = RgbaImage::new(40, 40);
        for y in 10..20 {
            for x in 10..30 {
                s.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        let e = Effets { contour: 0, ombre: true };
        let r = avec_contour_et_ombre(&s, e);
        let m = e.marge(40, 40);
        // Sous le sujet : un pixel d'ombre (noir, alpha > 0) ; au-dessus : moins.
        let dessous = r.get_pixel(m + 20, m + 20 + 2).0;
        let dessus = r.get_pixel(m + 20, m + 10 - 3).0;
        assert!(dessous[3] > dessus[3], "l'ombre est plus marquée sous le sujet ({dessous:?} contre {dessus:?})");
        assert_eq!(dessous[..3], [0, 0, 0]);
    }

    #[test]
    fn les_effets_se_dimensionnent_sur_l_image() {
        assert_eq!(Effets::pour(600, 600, true, true).contour, 10);
        assert_eq!(Effets::pour(100, 100, true, false).contour, 4, "4 px au moins");
        assert_eq!(Effets::pour(600, 600, false, true).contour, 0);
    }
}
