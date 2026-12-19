//! Le RENDU HORS PAGE de l'applet « ASCII art » : une image décodée (RVB) devient des caractères, puis des PIXELS.
//!
//! Il existe pour que l'enregistrement d'une vidéo ne dépende plus du panneau (voir `win32::ascii_enreg`) : avant, la page
//! filmait son propre canvas, et fermer le dash coupait la prise. Ici, un fil de travail fait tout seul.
//!
//! ⚠️ **LA CONVERSION EST UN PORT DE `assets/popups/ascii_conv.js`** (mêmes jeux de caractères, même formule de contraste et
//! de luminosité, même règle « clair = dense »). Si l'un change, l'autre doit suivre : sinon la vidéo enregistrée ne
//! ressemble plus à l'aperçu.
//!
//! Le dessin : les caractères ASCII viennent de GDI (police à chasse fixe, lissage en niveaux de gris, une fois par
//! caractère dans un ATLAS de masques) ; les blocs (`░▒▓█`) et le braille sont tracés à la main — une police qui n'a pas ces
//! glyphes ne doit pas les faire sortir en carrés vides.

use std::collections::HashMap;

use windows::core::w;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetTextMetricsW, SelectObject, SetBkMode,
    SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS,
    FF_MODERN, FIXED_PITCH, FW_NORMAL, HDC, HFONT, OUT_DEFAULT_PRECIS, TEXTMETRICW, TRANSPARENT,
};

use crate::win32::cef_ascii::Reglages;

/// Les jeux de caractères, du PLUS CLAIR au PLUS DENSE (voir `JEUX` de `ascii_conv.js`).
pub fn jeu(nom: &str) -> Vec<char> {
    let texte = match nom {
        "detail" => " .^,:;Il!i><~+-?][}{1)(|/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
        "blocs" => " ░▒▓█",
        "points" => " ⠁⠃⠇⡇⣇⣧⣷⣿",
        "simple" => " .oO@",
        _ => " .:-=+*#%@",
    };
    texte.chars().collect()
}

/// Sur un fond SOMBRE un pixel clair doit être dense ; `inverse` ou un fond CLAIR retournent ce choix.
pub fn dense_pour_clair(fond: &str, inverse: bool) -> bool {
    (fond != "clair") != inverse
}

/// La rampe à utiliser : le jeu tel quel si « clair = dense », retourné sinon.
pub fn rampe(nom: &str, dense_sur_clair: bool) -> Vec<char> {
    let mut caracteres = jeu(nom);
    if !dense_sur_clair {
        caracteres.reverse();
    }
    caracteres
}

pub fn luminance(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Contraste et luminosité (−100..100 chacun) sur une luminance 0..255.
pub fn ajuster(l: f64, contraste: i64, luminosite: i64) -> f64 {
    let facteur = 1.0 + contraste.clamp(-100, 100) as f64 / 100.0;
    ((l - 128.0) * facteur + 128.0 + luminosite.clamp(-100, 100) as f64 * 2.55).clamp(0.0, 255.0)
}

/// Le résultat d'une conversion : un caractère par cellule et, en couleur, 3 octets par cellule.
#[derive(Debug, PartialEq)]
pub struct Cellules {
    pub colonnes: u32,
    pub lignes: u32,
    pub caracteres: Vec<char>,
    pub couleurs: Option<Vec<[u8; 3]>>,
}

/// Convertit `rvb` (une cellule = un pixel, 3 octets par pixel) — le miroir de `NDAscii.convertir`.
pub fn convertir(rvb: &[u8], colonnes: u32, lignes: u32, reglages: &Reglages) -> Cellules {
    let n = (colonnes * lignes) as usize;
    let rampe = rampe(&reglages.jeu, dense_pour_clair(&reglages.fond, reglages.inverse));
    let dernier = (rampe.len() - 1) as f64;
    let mut caracteres = Vec::with_capacity(n);
    let mut couleurs = reglages.couleur.then(|| Vec::with_capacity(n));
    for pixel in rvb.chunks_exact(3).take(n) {
        let (r, g, b) = (f64::from(pixel[0]), f64::from(pixel[1]), f64::from(pixel[2]));
        let l0 = luminance(r, g, b);
        let l = ajuster(l0, reglages.contraste, reglages.luminosite);
        caracteres.push(rampe[((l / 255.0) * dernier).round() as usize]);
        if let Some(couleurs) = couleurs.as_mut() {
            // La couleur suit l'ajustement de luminosité ; un pixel noir n'a pas de teinte à éclaircir : il devient le gris `l`.
            let plein = |v: f64| v.round().clamp(0.0, 255.0) as u8;
            couleurs.push(if l0 > 0.0 {
                let k = l / l0;
                [plein(r * k), plein(g * k), plein(b * k)]
            } else {
                [plein(l); 3]
            });
        }
    }
    // Une image plus courte que la grille (ne devrait pas arriver) est complétée par du « vide ».
    caracteres.resize(n, rampe[0]);
    if let Some(couleurs) = couleurs.as_mut() {
        couleurs.resize(n, [0; 3]);
    }
    Cellules { colonnes, lignes, caracteres, couleurs }
}

/// `(fond, encre)` d'un réglage de fond — l'encre est celle du mode noir et blanc.
pub fn couleurs_du_fond(fond: &str) -> ([u8; 3], [u8; 3]) {
    if fond == "clair" {
        ([255; 3], [0; 3])
    } else {
        ([0; 3], [255; 3])
    }
}

// ───────────────────────────── l'atlas de masques ─────────────────────────────

/// Les masques de couverture (0..255, `largeur × hauteur` octets) des caractères d'une rampe, à une taille de cellule fixe.
pub struct Atlas {
    pub largeur: u32,
    pub hauteur: u32,
    masques: HashMap<char, Vec<u8>>,
}

/// Largeur d'une cellule rapportée à sa hauteur, pour PRÉVOIR la largeur d'une image avant de bâtir l'atlas.
pub const RATIO_CELLULE: f64 = 0.55;

impl Atlas {
    /// Bâtit les masques de `caracteres` pour des cellules de `hauteur` pixels (police à chasse fixe de GDI).
    pub fn nouveau(hauteur: u32, caracteres: &[char]) -> Result<Atlas, String> {
        let hauteur = hauteur.clamp(4, 64);
        let (largeur, gdi) = unsafe { masques_gdi(hauteur, caracteres) }?;
        let mut masques = gdi;
        for &c in caracteres {
            if let Some(m) = masque_trace(c, largeur, hauteur) {
                masques.insert(c, m);
            }
        }
        Ok(Atlas { largeur, hauteur, masques })
    }

    pub fn masque(&self, c: char) -> Option<&[u8]> {
        self.masques.get(&c).map(Vec::as_slice)
    }
}

/// Les glyphes que GDI ne dessine pas : l'espace, les blocs et le braille — tracés à la main. `None` : GDI s'en charge.
fn masque_trace(c: char, largeur: u32, hauteur: u32) -> Option<Vec<u8>> {
    let (l, h) = (largeur as usize, hauteur as usize);
    let plein = |valeur: u8| Some(vec![valeur; l * h]);
    match c {
        ' ' => plein(0),
        '░' => plein(64),
        '▒' => plein(128),
        '▓' => plein(192),
        '█' => plein(255),
        '\u{2800}'..='\u{28FF}' => {
            let bits = c as u32 - 0x2800;
            let mut masque = vec![0u8; l * h];
            // Les 8 points : colonne 0 = points 1,2,3,7 ; colonne 1 = points 4,5,6,8 (ordre des bits du braille).
            const POINTS: [(usize, usize, u32); 8] = [(0, 0, 0), (0, 1, 1), (0, 2, 2), (1, 0, 3), (1, 1, 4), (1, 2, 5), (0, 3, 6), (1, 3, 7)];
            let rayon = (l as f64 / 4.0).min(h as f64 / 8.0) * 0.85;
            for (colonne, rangee, bit) in POINTS {
                if bits & (1 << bit) == 0 {
                    continue;
                }
                let cx = (colonne as f64 + 0.5) * l as f64 / 2.0;
                let cy = (rangee as f64 + 0.5) * h as f64 / 4.0;
                for y in 0..h {
                    for x in 0..l {
                        let distance = ((x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2)).sqrt();
                        // Bord adouci sur un pixel : un disque net scintille d'une image à l'autre.
                        let couverture = (rayon + 0.5 - distance).clamp(0.0, 1.0);
                        let v = (couverture * 255.0) as u8;
                        masque[y * l + x] = masque[y * l + x].max(v);
                    }
                }
            }
            Some(masque)
        }
        _ => None,
    }
}

unsafe fn creer_police(taille_em: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -taille_em,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            (FIXED_PITCH.0 as u32) | (FF_MODERN.0 as u32),
            w!("Consolas"),
        )
    }
}

/// `(largeur de cellule, masques)` des caractères que GDI sait dessiner. La police est dimensionnée pour que sa hauteur de
/// ligne (`tmHeight`) VAILLE la hauteur de cellule : ni rognée ni flottante.
unsafe fn masques_gdi(hauteur: u32, caracteres: &[char]) -> Result<(u32, HashMap<char, Vec<u8>>), String> {
    unsafe {
        let dc: HDC = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err("GDI indisponible".into());
        }
        let resultat = (|| {
            // Première police à la hauteur de cellule, pour mesurer ce que la police occupe vraiment.
            let essai = creer_police(hauteur as i32);
            let ancienne = SelectObject(dc, essai.into());
            let mut mesure = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut mesure);
            SelectObject(dc, ancienne);
            let _ = DeleteObject(essai.into());
            let hauteur_ligne = mesure.tmHeight.max(1) as f64;
            let em = ((f64::from(hauteur) * f64::from(hauteur)) / hauteur_ligne).round().max(3.0) as i32;
            let police = creer_police(em);
            let ancienne = SelectObject(dc, police.into());
            let _ = GetTextMetricsW(dc, &mut mesure);
            let largeur = mesure.tmAveCharWidth.max(2) as u32;

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: largeur as i32,
                    biHeight: -(hauteur as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| format!("DIB : {e}"))?;
            let ancien_bitmap = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let taille = (largeur * hauteur) as usize;
            let mut masques = HashMap::new();
            for &c in caracteres {
                if c == ' ' || c >= '\u{2580}' {
                    continue; // tracés à la main (voir `masque_trace`)
                }
                std::ptr::write_bytes(bits.cast::<u8>(), 0, taille * 4);
                let mut utf16 = [0u16; 2];
                let texte = c.encode_utf16(&mut utf16);
                let _ = TextOutW(dc, 0, 0, texte);
                let _ = GdiFlush();
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), taille * 4);
                // Lissage en niveaux de gris : R = G = B, on lit le bleu.
                masques.insert(c, pixels.chunks_exact(4).map(|p| p[0]).collect::<Vec<u8>>());
            }
            SelectObject(dc, ancien_bitmap);
            let _ = DeleteObject(bitmap.into());
            SelectObject(dc, ancienne);
            let _ = DeleteObject(police.into());
            Ok((largeur, masques))
        })();
        let _ = DeleteDC(dc);
        resultat
    }
}

// ───────────────────────────── le dessin d'une image ─────────────────────────────

/// Les dimensions de la vidéo pour `colonnes × lignes` cellules : arrondies au PAIR (H.264 en 4:2:0 l'exige).
pub fn dimensions_video(colonnes: u32, lignes: u32, atlas: &Atlas) -> (u32, u32) {
    let pair = |n: u32| (n + 1) & !1;
    (pair(colonnes * atlas.largeur).max(2), pair(lignes * atlas.hauteur).max(2))
}

/// Peint `cellules` dans `sortie` (BGRA, `largeur × hauteur`, de haut en bas). Les marges (dimensions arrondies) gardent le fond.
pub fn peindre(cellules: &Cellules, atlas: &Atlas, fond: [u8; 3], encre: [u8; 3], largeur: u32, hauteur: u32, sortie: &mut Vec<u8>) {
    let (largeur, hauteur) = (largeur as usize, hauteur as usize);
    sortie.clear();
    sortie.reserve(largeur * hauteur * 4);
    for _ in 0..largeur * hauteur {
        sortie.extend_from_slice(&[fond[2], fond[1], fond[0], 255]);
    }
    let (cw, ch) = (atlas.largeur as usize, atlas.hauteur as usize);
    for ligne in 0..cellules.lignes as usize {
        for colonne in 0..cellules.colonnes as usize {
            let indice = ligne * cellules.colonnes as usize + colonne;
            let Some(masque) = atlas.masque(cellules.caracteres[indice]) else { continue };
            let couleur = cellules.couleurs.as_ref().map_or(encre, |c| c[indice]);
            for y in 0..ch {
                let ligne_pixels = (ligne * ch + y) * largeur + colonne * cw;
                for x in 0..cw {
                    let a = u32::from(masque[y * cw + x]);
                    if a == 0 {
                        continue;
                    }
                    let o = (ligne_pixels + x) * 4;
                    for (canal, (&c, &f)) in couleur.iter().zip(fond.iter()).enumerate() {
                        // BGRA : le canal 0 de `couleur` (rouge) va à l'octet 2.
                        let (c, f) = (u32::from(c), u32::from(f));
                        sortie[o + 2 - canal] = ((f * (255 - a) + c * a + 127) / 255) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reglages() -> Reglages {
        Reglages::default()
    }

    #[test]
    fn un_pixel_clair_est_dense_sur_fond_sombre() {
        let c = convertir(&[0, 0, 0, 255, 255, 255], 2, 1, &reglages());
        assert_eq!(c.caracteres, vec![' ', '@']);
        assert!(c.couleurs.is_none(), "noir et blanc : pas de couleurs");
    }

    #[test]
    fn le_fond_clair_et_l_inverse_retournent_la_rampe() {
        let mut r = reglages();
        r.fond = "clair".into();
        assert_eq!(convertir(&[0, 0, 0, 255, 255, 255], 2, 1, &r).caracteres, vec!['@', ' ']);
        r.inverse = true; // deux inversions s'annulent
        assert_eq!(convertir(&[0, 0, 0, 255, 255, 255], 2, 1, &r).caracteres, vec![' ', '@']);
    }

    #[test]
    fn la_luminosite_et_le_contraste_se_bornent() {
        assert_eq!(ajuster(128.0, 0, 0), 128.0);
        assert_eq!(ajuster(10.0, 0, 100), 255.0, "10 + 255 de luminosité sature");
        assert_eq!(ajuster(250.0, 100, 0), 255.0);
        assert_eq!(ajuster(5.0, 100, 0), 0.0);
        assert_eq!(ajuster(128.0, 999, 999), 255.0, "les réglages hors bornes sont ramenés à ±100");
    }

    #[test]
    fn la_couleur_suit_la_luminosite_et_le_noir_devient_gris() {
        let mut r = reglages();
        r.couleur = true;
        let c = convertir(&[200, 100, 50], 1, 1, &r);
        assert_eq!(c.couleurs.unwrap()[0], [200, 100, 50]);
        r.luminosite = 100;
        let noir = convertir(&[0, 0, 0], 1, 1, &r).couleurs.unwrap()[0];
        assert_eq!(noir, [255, 255, 255], "un pixel noir très éclairci devient gris clair, sans teinte");
    }

    #[test]
    fn chaque_jeu_va_du_plus_clair_au_plus_dense() {
        for nom in ["standard", "detail", "blocs", "points", "simple"] {
            let j = jeu(nom);
            assert_eq!(j[0], ' ', "{nom}");
            assert!(j.len() >= 5, "{nom}");
        }
        assert_eq!(jeu("inconnu"), jeu("standard"), "un nom inconnu retombe sur le standard");
    }

    #[test]
    fn les_blocs_et_le_braille_sont_traces_sans_police() {
        let (l, h) = (8, 16);
        assert!(masque_trace(' ', l, h).unwrap().iter().all(|&v| v == 0));
        let (a, b, c, d) = (
            masque_trace('░', l, h).unwrap()[0],
            masque_trace('▒', l, h).unwrap()[0],
            masque_trace('▓', l, h).unwrap()[0],
            masque_trace('█', l, h).unwrap()[0],
        );
        assert!(a < b && b < c && c < d && d == 255);
        let vide = masque_trace('\u{2800}', l, h).unwrap();
        let plein = masque_trace('\u{28FF}', l, h).unwrap();
        assert!(vide.iter().all(|&v| v == 0));
        let encre = |m: &[u8]| m.iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(encre(&plein) > 0 && encre(&plein) > encre(&masque_trace('\u{2801}', l, h).unwrap()), "8 points > 1 point");
        assert!(masque_trace('A', l, h).is_none(), "les lettres sont à GDI");
    }

    #[test]
    fn gdi_dessine_une_lettre_et_pas_l_espace() {
        let atlas = Atlas::nouveau(16, &['M', ' ', '.']).expect("atlas");
        assert!(atlas.largeur >= 5 && atlas.largeur <= 12, "largeur de cellule : {}", atlas.largeur);
        assert_eq!(atlas.hauteur, 16);
        let encre = |c| atlas.masque(c).unwrap().iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(encre('M') > encre('.') && encre('.') > 0, "M {} / . {}", encre('M'), encre('.'));
        assert_eq!(encre(' '), 0);
    }

    #[test]
    fn peindre_pose_l_encre_sur_le_fond_et_garde_les_marges() {
        let atlas = Atlas::nouveau(10, &['█', ' ']).unwrap();
        let cellules = Cellules { colonnes: 2, lignes: 1, caracteres: vec!['█', ' '], couleurs: None };
        let (l, h) = dimensions_video(2, 1, &atlas);
        assert_eq!((l % 2, h % 2), (0, 0), "dimensions paires");
        let mut image = Vec::new();
        peindre(&cellules, &atlas, [0, 0, 0], [255, 255, 255], l, h, &mut image);
        assert_eq!(image.len(), (l * h * 4) as usize);
        assert_eq!(&image[0..4], &[255, 255, 255, 255], "la première cellule est pleine d'encre");
        let apres = (atlas.largeur as usize) * 4;
        assert_eq!(&image[apres..apres + 4], &[0, 0, 0, 255], "la seconde (espace) garde le fond");
    }

    #[test]
    fn peindre_en_couleur_utilise_la_couleur_de_la_cellule() {
        let atlas = Atlas::nouveau(10, &['█']).unwrap();
        let cellules = Cellules { colonnes: 1, lignes: 1, caracteres: vec!['█'], couleurs: Some(vec![[200, 100, 50]]) };
        let (l, h) = dimensions_video(1, 1, &atlas);
        let mut image = Vec::new();
        peindre(&cellules, &atlas, [0, 0, 0], [255, 255, 255], l, h, &mut image);
        assert_eq!(&image[0..3], &[50, 100, 200], "BGRA : bleu, vert, rouge");
    }

    /// ⭐ **PARITÉ AVEC `ascii_conv.js`** : les attendus viennent de `NDAscii.convertir` lui-même (script `parite.cjs`, node), sur
    /// douze pixels et cinq combinaisons de réglages. Si ce test casse, la vidéo enregistrée ne ressemble plus à l'aperçu.
    #[test]
    fn la_conversion_donne_les_memes_caracteres_et_couleurs_que_le_moteur_js() {
        let rvb: [u8; 36] = [0, 0, 0, 255, 255, 255, 200, 100, 50, 10, 200, 30, 128, 128, 128, 30, 30, 90, 250, 250, 10, 5, 5, 5, 90, 60, 200, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        // (jeu, fond, inverse, couleur, contraste, luminosité, texte attendu, couleurs attendues)
        let cas: [(&str, &str, bool, bool, i64, i64, &str, Option<&[u8]>); 5] = [
            ("standard", "sombre", false, false, 0, 0, " @=++.% -:*.", None),
            ("detail", "sombre", false, true, 30, -20, " %]f{ a , U ", Some(&[0, 0, 0, 242, 242, 242, 108, 54, 27, 7, 139, 21, 77, 77, 77, 0, 0, 0, 229, 229, 9, 0, 0, 0, 12, 8, 26, 0, 0, 0, 0, 206, 0, 0, 0, 0])),
            ("blocs", "clair", false, true, -40, 50, "░    ░ ░ ░ ░", Some(&[179, 179, 179, 255, 255, 255, 255, 212, 106, 17, 255, 52, 255, 255, 255, 174, 174, 255, 255, 255, 11, 182, 182, 182, 255, 176, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255])),
            ("points", "sombre", true, true, 100, 100, "⡇    ⠃ ⡇ ⠁ ⠇", Some(&[127, 127, 127, 255, 255, 255, 255, 217, 108, 17, 255, 52, 255, 255, 255, 171, 171, 255, 255, 255, 11, 137, 137, 137, 255, 200, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255])),
            ("simple", "clair", true, false, 0, -100, "            ", None),
        ];
        for (jeu, fond, inverse, couleur, contraste, luminosite, texte, couleurs) in cas {
            let r = Reglages { jeu: jeu.into(), fond: fond.into(), inverse, couleur, contraste, luminosite, ..Reglages::default() };
            let c = convertir(&rvb, 6, 2, &r);
            assert_eq!(c.caracteres.iter().collect::<String>(), texte, "{jeu}/{fond}/inverse={inverse}");
            let obtenues: Option<Vec<u8>> = c.couleurs.map(|v| v.iter().flatten().copied().collect());
            assert_eq!(obtenues.as_deref(), couleurs, "couleurs de {jeu}/{fond}");
        }
    }
}
