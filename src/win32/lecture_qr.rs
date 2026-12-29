//! **LIRE LES QR CODES D'UNE CAPTURE** — le pendant de `win32::qr` (qui les
//! dessine). Décodeur `rqrr`, en Rust pur (MIT/Apache-2.0 et ISC).
//!
//! ⛔ **RIEN NE S'OUVRE TOUT SEUL** : un QR code est un texte écrit par un
//! inconnu. On le montre, et seule une adresse `http`/`https` peut être ouverte,
//! sur un clic (voir `lien_ouvrable`).

/// Au-delà, la liste n'est plus lisible — et une image piégée n'a pas à remplir
/// la fenêtre.
pub const CODES_MAX: usize = 20;
/// La plus longue adresse qu'on accepte d'ouvrir.
const LIEN_MAX: usize = 2048;

/// Les textes des QR codes d'une image RGBA, sans doublon. Deux passes : telle
/// quelle, puis inversée (un code clair sur fond sombre).
pub fn lire(rgba: &[u8], largeur: u32, hauteur: u32) -> Vec<String> {
    let (l, h) = (largeur as usize, hauteur as usize);
    let attendu = l.checked_mul(h).and_then(|n| n.checked_mul(4));
    if l == 0 || h == 0 || !attendu.is_some_and(|n| rgba.len() >= n) {
        return Vec::new();
    }
    let gris: Vec<u8> = rgba[..l * h * 4].chunks_exact(4).map(luminance_sur_blanc).collect();
    let mut trouves: Vec<String> = Vec::new();
    for inverse in [false, true] {
        for texte in une_passe(&gris, l, h, inverse) {
            if trouves.len() < CODES_MAX && !trouves.contains(&texte) {
                trouves.push(texte);
            }
        }
    }
    trouves
}

/// La luminance d'un pixel, posé sur du blanc s'il est transparent.
fn luminance_sur_blanc(p: &[u8]) -> u8 {
    let gris = (299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2])) / 1000;
    let alpha = u32::from(p[3]);
    ((gris * alpha + 255 * (255 - alpha)) / 255) as u8
}

fn une_passe(gris: &[u8], l: usize, h: usize, inverse: bool) -> Vec<String> {
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(l, h, |x, y| {
        let v = gris[y * l + x];
        if inverse { 255 - v } else { v }
    });
    image
        .detect_grids()
        .iter()
        .filter_map(|grille| {
            // ⚠️ Des OCTETS, pas `decode` : un contenu qui n'est pas de l'UTF-8
            // ne doit pas faire disparaître le code.
            let mut octets = Vec::new();
            grille.decode_to(&mut octets).ok()?;
            Some(String::from_utf8_lossy(&octets).into_owned()).filter(|t| !t.is_empty())
        })
        .collect()
}

/// L'adresse à ouvrir, si `texte` en est une qu'on accepte : `http` ou `https`,
/// un hôte, et aucun caractère qui déguiserait ce qu'on lit (contrôle, espace,
/// sens d'écriture, invisible, octet illisible), ni guillemet.
pub fn lien_ouvrable(texte: &str) -> Option<&str> {
    let deguise = |c: char| {
        c.is_control()
            || c.is_whitespace()
            || c == '"'
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{FFFD}' | '\u{061C}')
    };
    if texte.len() > LIEN_MAX || texte.chars().any(deguise) {
        return None;
    }
    let (schema, reste) = texte.split_once("://")?;
    if !schema.eq_ignore_ascii_case("http") && !schema.eq_ignore_ascii_case("https") {
        return None;
    }
    let hote = reste.split(['/', '?', '#']).next().unwrap_or("");
    (!hote.is_empty()).then_some(texte)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: usize = 4;
    const MARGE: usize = 4;

    /// Le QR code de `texte` en pixels RGBA, marge comprise ; `inverse` = clair sur sombre.
    fn image_qr(texte: &str, inverse: bool) -> (Vec<u8>, usize) {
        let code = qrcode::QrCode::new(texte.as_bytes()).unwrap();
        let n = code.width();
        let couleurs = code.to_colors();
        let cote = (n + 2 * MARGE) * MODULE;
        let mut rgba = Vec::with_capacity(cote * cote * 4);
        for y in 0..cote {
            for x in 0..cote {
                let (mx, my) = ((x / MODULE).wrapping_sub(MARGE), (y / MODULE).wrapping_sub(MARGE));
                let noir = mx < n && my < n && couleurs[my * n + mx] == qrcode::Color::Dark;
                let v = if noir != inverse { 0 } else { 255 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        (rgba, cote)
    }

    #[test]
    fn un_code_fait_l_aller_retour() {
        let (rgba, c) = image_qr("https://example.org/chemin?a=1&b=é", false);
        assert_eq!(lire(&rgba, c as u32, c as u32), vec!["https://example.org/chemin?a=1&b=é".to_string()]);
    }

    #[test]
    fn un_code_clair_sur_fond_sombre_est_lu_a_la_seconde_passe() {
        let (rgba, c) = image_qr("fond sombre", true);
        assert_eq!(lire(&rgba, c as u32, c as u32), vec!["fond sombre".to_string()]);
    }

    #[test]
    fn plusieurs_codes_sont_tous_rendus() {
        let (a, ca) = image_qr("premier", false);
        let (b, cb) = image_qr("second", false);
        let (l, h) = (ca + cb + 40, ca.max(cb));
        let mut toile = vec![255u8; l * h * 4];
        for (image, cote, x0) in [(&a, ca, 0), (&b, cb, ca + 40)] {
            for y in 0..cote {
                let debut = (y * l + x0) * 4;
                toile[debut..debut + cote * 4].copy_from_slice(&image[y * cote * 4..(y + 1) * cote * 4]);
            }
        }
        let mut lus = lire(&toile, l as u32, h as u32);
        lus.sort();
        assert_eq!(lus, vec!["premier".to_string(), "second".to_string()]);
    }

    #[test]
    fn une_image_sans_code_ou_tronquee_ne_rend_rien() {
        assert!(lire(&vec![255; 200 * 200 * 4], 200, 200).is_empty());
        assert!(lire(&[0; 8], 200, 200).is_empty());
        assert!(lire(&[], 0, 0).is_empty());
    }

    /// ⛔ En version publiée une panique tue l'application (`panic = "abort"`) :
    /// une zone minuscule ou du bruit ne doivent pas en lever une dans `rqrr`.
    #[test]
    fn les_images_minuscules_ou_bruitees_ne_font_pas_paniquer() {
        let mut graine = 0x2545_F491u32;
        let mut hasard = move || {
            graine ^= graine << 13;
            graine ^= graine >> 17;
            graine ^= graine << 5;
            (graine >> 24) as u8
        };
        let tailles = [(1, 1), (1, 40), (40, 1), (2, 2), (7, 7), (10, 200), (200, 10), (39, 39), (101, 77), (640, 480)];
        for (l, h) in tailles {
            let n = (l * h) as usize;
            for gris in [0u8, 128, 255] {
                lire(&[gris, gris, gris, 255].repeat(n), l, h);
            }
            for seuil in [None, Some(128u8)] {
                let bruit: Vec<u8> = (0..n)
                    .flat_map(|_| {
                        let v = hasard();
                        let v = seuil.map_or(v, |s| if v < s { 0 } else { 255 });
                        [v, v, v, 255]
                    })
                    .collect();
                lire(&bruit, l, h);
            }
        }
    }

    #[test]
    fn seules_les_adresses_web_franches_s_ouvrent() {
        for bon in ["http://example.org", "https://example.org/a?b#c", "HTTPS://Example.org/é"] {
            assert_eq!(lien_ouvrable(bon), Some(bon));
        }
        for mauvais in [
            "", "example.org", "https://", "https:///chemin", "file:///C:/Windows", "javascript:alert(1)",
            "ms-settings://", "mailto:a@b.fr", r"\\serveur\partage", " https://example.org", "https://example.org/\"--x",
            "https://example.org/a b", "https://example.org/\ncalc", "https://exa\u{202E}gro.elpm",
            "https://example.org/\u{FFFD}",
        ] {
            assert_eq!(lien_ouvrable(mauvais), None, "{mauvais:?}");
        }
        assert_eq!(lien_ouvrable(&format!("https://e.org/{}", "a".repeat(LIEN_MAX))), None);
    }
}
