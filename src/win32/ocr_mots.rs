//! **L'OCR AVEC LES BOÎTES DES MOTS** — la lecture qui nourrit le masquage
//! automatique (`win32::donnees_privees`). `win32::ocr` ne rend que du TEXTE ;
//! ici on garde, pour chaque mot, son rectangle en pixels de l'image.
//!
//! ⭐ **MOTEUR : CELUI DE WINDOWS** (`Windows.Media.Ocr`), en processus, sur un
//! fil MTA dédié — comme `ocr::lancer_windows`, et pour la même raison : attendre
//! une opération WinRT depuis le fil principal (STA) gèle l'application entière.
//!
//! ⛔ **`OcrEngine::MaxImageDimension()` (2600 px) BORNE CHAQUE CÔTÉ** — une capture
//! 4K (3840×2160) dépasse déjà. L'image est donc **découpée en tuiles qui se
//! recouvrent** (`tuiles`) ; le recouvrement laisse un mot coupé par une frontière
//! entier dans la tuile voisine. Un mot vu deux fois donne deux rectangles
//! superposés : sans conséquence pour un noircissement.

use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::win32::donnees_privees::{self, Mot, Rect};

/// Recouvrement entre deux tuiles voisines, en pixels : de quoi contenir une
/// adresse e-mail longue (≈ 40 caractères) à taille de texte courante.
const RECOUVREMENT_PX: u32 = 400;

/// Le découpage d'un côté de `total` pixels en segments `(début, longueur)` d'au
/// plus `max`, qui se recouvrent de `recouvrement`. Le dernier segment est calé
/// sur le bord (jamais de tuile minuscule, que l'OCR refuse).
fn tuiles(total: u32, max: u32, recouvrement: u32) -> Vec<(u32, u32)> {
    if total <= max {
        return vec![(0, total)];
    }
    let pas = max.saturating_sub(recouvrement).max(1);
    let mut segments = Vec::new();
    let mut debut = 0;
    loop {
        if debut + max >= total {
            segments.push((total - max, max));
            return segments;
        }
        segments.push((debut, max));
        debut += pas;
    }
}

/// Lit une image (PNG) et rend, par ligne, les mots avec leur boîte.
///
/// ⚠️ **À APPELER SUR UN FIL MTA** (voir `Reperage::lancer`), jamais sur le fil
/// principal : les `join()` y gèleraient l'application.
fn lire_lignes(png: &[u8]) -> Result<Vec<Vec<Mot>>, String> {
    use windows::Media::Ocr::OcrEngine;

    let moteur = crate::win32::ocr::moteur_windows()?;
    let maximum = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);
    let image = image::load_from_memory(png).map_err(|e| format!("image illisible : {e}"))?.to_rgba8();
    let (largeur, hauteur) = image.dimensions();

    let mut lignes = Vec::new();
    for (y0, h) in tuiles(hauteur, maximum, RECOUVREMENT_PX) {
        for (x0, l) in tuiles(largeur, maximum, RECOUVREMENT_PX) {
            let octets = if (x0, y0, l, h) == (0, 0, largeur, hauteur) {
                png.to_vec()
            } else {
                let morceau = image::imageops::crop_imm(&image, x0, y0, l, h).to_image();
                let mut sortie = Cursor::new(Vec::new());
                morceau
                    .write_to(&mut sortie, image::ImageFormat::Png)
                    .map_err(|e| format!("tuile non encodable : {e}"))?;
                sortie.into_inner()
            };
            let bitmap = crate::win32::ocr::bitmap_depuis_octets(&octets)?;
            let resultat = moteur
                .RecognizeAsync(&bitmap)
                .and_then(|op| op.join())
                .map_err(|e| format!("reconnaissance impossible : {e}"))?;
            let lues = resultat.Lines().map_err(|e| format!("lignes illisibles : {e}"))?;
            for i in 0..lues.Size().unwrap_or(0) {
                let Ok(ligne) = lues.GetAt(i) else { continue };
                let Ok(mots) = ligne.Words() else { continue };
                let mut ligne_lue = Vec::new();
                for j in 0..mots.Size().unwrap_or(0) {
                    let Ok(mot) = mots.GetAt(j) else { continue };
                    let (Ok(texte), Ok(boite)) = (mot.Text(), mot.BoundingRect()) else { continue };
                    ligne_lue.push(Mot {
                        texte: texte.to_string_lossy(),
                        rect: Rect { x: boite.X + x0 as f32, y: boite.Y + y0 as f32, l: boite.Width, h: boite.Height },
                    });
                }
                if !ligne_lue.is_empty() {
                    lignes.push(ligne_lue);
                }
            }
        }
    }
    // **LEVIER DE VÉRIFICATION** — ⛔ jamais par défaut : le texte d'une capture est privé, il n'a rien à faire
    // dans un journal. Le harnais le demande pour comprendre ce que l'OCR a réellement lu.
    if std::env::var_os("NEURADESK_DEBUG_MASQUAGE_LIGNES").is_some() {
        for ligne in &lignes {
            let mots: Vec<&str> = ligne.iter().map(|m| m.texte.as_str()).collect();
            crate::diag!("[masquage] ligne lue : {mots:?}");
        }
    }
    Ok(lignes)
}

/// Un repérage en cours : l'OCR tourne sur un fil à part, `relever` est appelé à
/// chaque frame (le motif de `ocr::Reconnaissance`).
pub struct Reperage {
    canal: Receiver<Result<Vec<Rect>, String>>,
}

impl Reperage {
    /// Démarre : lit `png`, repère les informations privées et les mots `perso`.
    pub fn lancer(png: Vec<u8>, perso: Vec<String>) -> Self {
        let (tx, canal) = mpsc::channel();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let resultat = lire_lignes(&png).map(|lignes| donnees_privees::detecter(&lignes, &perso));
            unsafe { windows::Win32::System::Com::CoUninitialize() };
            let _ = tx.send(resultat);
        });
        Self { canal }
    }

    /// `None` tant que ça travaille ; sinon le résultat, **une seule fois**.
    pub fn relever(&self) -> Option<Result<Vec<Rect>, String>> {
        match self.canal.try_recv() {
            Ok(resultat) => Some(resultat),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("la lecture du texte s'est arrêtée sans résultat".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tuiles;

    #[test]
    fn un_cote_assez_petit_n_est_pas_coupe() {
        assert_eq!(tuiles(2160, 2600, 400), vec![(0, 2160)]);
        assert_eq!(tuiles(2600, 2600, 400), vec![(0, 2600)]);
    }

    #[test]
    fn un_grand_cote_se_decoupe_avec_recouvrement_et_dernier_cale_au_bord() {
        let t = tuiles(3840, 2600, 400);
        assert_eq!(t, vec![(0, 2600), (1240, 2600)]);
        let t = tuiles(6000, 2600, 400);
        assert_eq!(t, vec![(0, 2600), (2200, 2600), (3400, 2600)]);
    }

    #[test]
    fn les_tuiles_couvrent_tout_le_cote_sans_trou() {
        for total in [2601, 3840, 5000, 12_345, 40_000] {
            let t = tuiles(total, 2600, 400);
            assert_eq!(t[0].0, 0);
            let dernier = t.last().unwrap();
            assert_eq!(dernier.0 + dernier.1, total, "le dernier segment finit au bord");
            for paire in t.windows(2) {
                assert!(paire[1].0 <= paire[0].0 + paire[0].1 - 400, "recouvrement d'au moins 400 px à {total}");
            }
        }
    }
}
