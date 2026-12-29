//! **UN ENREGISTREMENT VERS UN GIF** — décodé par Media Foundation
//! (`lecture_video_mf`, fourni par Windows : rien à livrer de plus), encodé par
//! la bibliothèque `gif`, image par image.
//!
//! ⭐ **SEUL CE QUI CHANGE EST ÉCRIT** : le rectangle modifié depuis l'image
//! précédente, et une image identique ne fait qu'allonger la précédente — un
//! écran immobile ne pèse presque rien.
//!
//! ⚠️ Fichier provisoire puis renommage : une conversion annulée ou en échec ne
//! laisse rien.

use std::borrow::Cow;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Une image décodée : sa date depuis le début, et ses pixels RGBA.
pub struct Image {
    /// En unités de 100 ns.
    pub date: i64,
    pub largeur: u32,
    pub hauteur: u32,
    pub rgba: Vec<u8>,
}

/// D'où viennent les images, dans l'ordre.
pub trait Images {
    fn suivante(&mut self) -> Result<Option<Image>, String>;
    /// La durée totale en unités de 100 ns, `0` si inconnue.
    fn duree(&self) -> i64;
}

/// Les largeurs proposées (jamais d'agrandissement).
pub const LARGEURS: [u32; 3] = [480, 640, 960];
/// Les cadences proposées : des diviseurs de 100, l'unité de délai d'un GIF.
pub const CADENCES: [u32; 3] = [5, 10, 20];
/// Les durées maximales proposées, en secondes.
pub const DUREES: [u32; 3] = [10, 30, 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reglages {
    pub largeur: u32,
    pub cadence: u32,
    pub duree: u32,
}

impl Default for Reglages {
    fn default() -> Self {
        Self { largeur: 640, cadence: 10, duree: 30 }
    }
}

impl Reglages {
    /// Applique un choix de la page ; hors des listes, il est refusé.
    pub fn regler(&mut self, cle: &str, valeur: u32) -> bool {
        let (champ, permis) = match cle {
            "largeur" => (&mut self.largeur, &LARGEURS),
            "cadence" => (&mut self.cadence, &CADENCES),
            "duree" => (&mut self.duree, &DUREES),
            _ => return false,
        };
        let accepte = permis.contains(&valeur);
        if accepte {
            *champ = valeur;
        }
        accepte
    }
}

#[derive(Debug, PartialEq)]
pub struct Bilan {
    pub images: usize,
    /// La vidéo dépassait la durée demandée.
    pub tronque: bool,
    /// Le nom réellement posé : un autre que `sortie` si elle a été prise entre-temps.
    pub fichier: std::path::PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum Echec {
    Annule,
    Erreur(String),
}

impl From<String> for Echec {
    fn from(message: String) -> Self {
        Echec::Erreur(message)
    }
}

/// Convertit `source` en `sortie`. `progres` reçoit un pourcentage.
pub fn convertir(
    source: &mut dyn Images,
    sortie: &Path,
    reglages: Reglages,
    annule: &AtomicBool,
    progres: &mut dyn FnMut(u32),
) -> Result<Bilan, Echec> {
    let provisoire = crate::win32::fichier_provisoire::a_cote_de(sortie);
    let resultat = ecrire(source, &provisoire, reglages, annule, progres).and_then(|bilan| {
        let base = sortie.file_stem().unwrap_or_default().to_string_lossy();
        let fichier = crate::win32::fichier_provisoire::publier_sans_ecraser(&provisoire, sortie, &base)
            .map_err(|e| Echec::Erreur(format!("écriture impossible : {e}")))?;
        Ok(Bilan { fichier, ..bilan })
    });
    if resultat.is_err() {
        let _ = std::fs::remove_file(&provisoire);
    }
    resultat
}

fn ecrire(
    source: &mut dyn Images,
    fichier: &Path,
    reglages: Reglages,
    annule: &AtomicBool,
    progres: &mut dyn FnMut(u32),
) -> Result<Bilan, Echec> {
    let limite = i64::from(reglages.duree) * 10_000_000;
    let pas = 10_000_000 / i64::from(reglages.cadence.max(1));
    let total = match source.duree() {
        0 => limite,
        d => d.min(limite),
    };
    let mut gif: Option<Ecrivain> = None;
    let mut prochaine = 0;
    let mut fin = 0;
    let mut tronque = false;
    while let Some(image) = source.suivante()? {
        if annule.load(Ordering::Relaxed) {
            return Err(Echec::Annule);
        }
        if image.date >= limite {
            tronque = true;
            break;
        }
        fin = image.date + pas;
        // La cadence : une image par case de temps, la première qui l'atteint.
        if image.date + pas / 4 < prochaine {
            continue;
        }
        prochaine = ((image.date + pas / 4) / pas + 1) * pas;
        progres((image.date.max(0) * 100 / total.max(1)).min(99) as u32);
        let reduite = reduire(image, reglages.largeur)?;
        match gif.as_mut() {
            Some(g) => g.recevoir(reduite)?,
            None => gif = Some(Ecrivain::nouveau(fichier, reduite)?),
        }
    }
    if annule.load(Ordering::Relaxed) {
        return Err(Echec::Annule);
    }
    let Some(gif) = gif else {
        return Err(Echec::Erreur("aucune image dans cette vidéo".to_string()));
    };
    let images = gif.finir(fin.min(limite))?;
    Ok(Bilan { images, tronque, fichier: fichier.to_path_buf() })
}

/// Ramène l'image à `largeur_max` au plus, proportions gardées.
fn reduire(image: Image, largeur_max: u32) -> Result<Image, Echec> {
    if image.largeur <= largeur_max {
        return Ok(image);
    }
    let hauteur = (u64::from(image.hauteur) * u64::from(largeur_max) / u64::from(image.largeur)).max(1) as u32;
    let pleine = image::RgbaImage::from_raw(image.largeur, image.hauteur, image.rgba)
        .ok_or_else(|| Echec::Erreur("image vidéo incomplète".to_string()))?;
    let rgba = image::imageops::thumbnail(&pleine, largeur_max, hauteur).into_raw();
    Ok(Image { date: image.date, largeur: largeur_max, hauteur, rgba })
}

/// Le GIF en cours : l'image ATTEND la suivante, qui seule dit sa durée.
struct Ecrivain {
    encodeur: gif::Encoder<BufWriter<std::fs::File>>,
    /// Ce que le lecteur verra une fois l'image en attente affichée.
    toile: Vec<u8>,
    largeur: u32,
    hauteur: u32,
    attente: Option<(i64, gif::Frame<'static>)>,
    images: usize,
}

impl Ecrivain {
    fn nouveau(fichier: &Path, premiere: Image) -> Result<Self, Echec> {
        let (l, h) = (premiere.largeur, premiere.hauteur);
        let (Ok(l16), Ok(h16)) = (u16::try_from(l), u16::try_from(h)) else {
            return Err(Echec::Erreur(format!("image trop grande ({l} × {h})")));
        };
        let sortie = std::fs::File::create(fichier).map_err(|e| format!("écriture impossible : {e}"))?;
        let mut encodeur = gif::Encoder::new(BufWriter::new(sortie), l16, h16, &[]).map_err(erreur_gif)?;
        encodeur.set_repeat(gif::Repeat::Infinite).map_err(erreur_gif)?;
        let trame = trame(&premiere.rgba, l, [0, 0, l, h]);
        Ok(Self { encodeur, toile: premiere.rgba, largeur: l, hauteur: h, attente: Some((premiere.date, trame)), images: 0 })
    }

    fn recevoir(&mut self, image: Image) -> Result<(), Echec> {
        if image.largeur != self.largeur || image.hauteur != self.hauteur || image.rgba.len() != self.toile.len() {
            return Err(Echec::Erreur("la vidéo change de taille en cours de route".to_string()));
        }
        let Some(zone) = zone_modifiee(&self.toile, &image.rgba, self.largeur) else {
            return Ok(());
        };
        self.ecrire_l_attente(image.date)?;
        self.attente = Some((image.date, trame(&image.rgba, self.largeur, zone)));
        self.toile = image.rgba;
        Ok(())
    }

    fn ecrire_l_attente(&mut self, jusqu_a: i64) -> Result<(), Echec> {
        if let Some((depuis, mut trame)) = self.attente.take() {
            // En centièmes de seconde, arrondis sur les DATES : l'erreur ne s'accumule pas.
            let centiemes = |d: i64| (d + 50_000) / 100_000;
            trame.delay = (centiemes(jusqu_a) - centiemes(depuis)).clamp(2, i64::from(u16::MAX)) as u16;
            self.encodeur.write_frame(&trame).map_err(erreur_gif)?;
            self.images += 1;
        }
        Ok(())
    }

    fn finir(mut self, fin: i64) -> Result<usize, Echec> {
        self.ecrire_l_attente(fin)?;
        let images = self.images;
        let mut sortie = self.encodeur.into_inner().map_err(|e| format!("écriture impossible : {e}"))?;
        sortie.flush().map_err(|e| format!("écriture impossible : {e}"))?;
        Ok(images)
    }
}

fn erreur_gif(e: gif::EncodingError) -> Echec {
    Echec::Erreur(format!("GIF : {e}"))
}

/// Le plus petit rectangle `[x, y, largeur, hauteur]` qui diffère, ou rien.
fn zone_modifiee(avant: &[u8], apres: &[u8], largeur: u32) -> Option<[u32; 4]> {
    let l = largeur as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (l, usize::MAX, 0, 0);
    for (y, (a, b)) in avant.chunks_exact(l * 4).zip(apres.chunks_exact(l * 4)).enumerate() {
        if a == b {
            continue;
        }
        let differe = |x: &usize| a[x * 4..x * 4 + 3] != b[x * 4..x * 4 + 3];
        let Some(premier) = (0..l).find(differe) else { continue };
        let dernier = (0..l).rev().find(differe).unwrap_or(premier);
        x0 = x0.min(premier);
        x1 = x1.max(dernier);
        y0 = y0.min(y);
        y1 = y;
    }
    (y0 != usize::MAX).then(|| [x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32])
}

/// La trame GIF d'un rectangle, posée par-dessus la précédente.
fn trame(rgba: &[u8], largeur: u32, [x, y, l, h]: [u32; 4]) -> gif::Frame<'static> {
    let mut pixels = Vec::with_capacity(l as usize * h as usize * 4);
    for ligne in y..y + h {
        let debut = (ligne * largeur + x) as usize * 4;
        pixels.extend_from_slice(&rgba[debut..debut + l as usize * 4]);
    }
    for alpha in pixels.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    let mut trame = gif::Frame::from_rgba_speed(l as u16, h as u16, &mut pixels, 10);
    trame.left = x as u16;
    trame.top = y as u16;
    trame.dispose = gif::DisposalMethod::Keep;
    let buffer = std::mem::replace(&mut trame.buffer, Cow::Borrowed(&[]));
    trame.buffer = Cow::Owned(buffer.into_owned());
    trame
}

#[cfg(test)]
#[path = "export_gif_tests.rs"]
mod tests;
