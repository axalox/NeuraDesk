//! La PROGRESSION et la POCHETTE du morceau en cours (voir `win32::media`, qui les relève sur son fil).
//!
//! - Position : Windows donne la position à un instant (`LastUpdatedTime`) et ne la tient pas à
//!   jour ; en lecture, on ajoute le temps écoulé depuis ([`position_estimee`]).
//! - Pochette : la vignette SMTC, rendue en adresse `data:` pour la page. Lue une fois par morceau
//!   (et deux fois de plus : certains lecteurs donnent d'abord la précédente), avec une attente
//!   BORNÉE — un lecteur muet ne doit pas bloquer le titre.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use windows::Storage::Streams::DataReader;

/// Au-delà, la vignette n'est pas montrée.
const TAILLE_MAX: u64 = 2 * 1024 * 1024;
const ATTENTE: Duration = Duration::from_millis(1500);
/// Sondages pendant lesquels on relit la vignette d'un nouveau morceau.
const RELECTURES: u32 = 3;
/// Une position plus vieille que cela n'est pas extrapolée (horodatage absent ou aberrant).
const AGE_MAX: i64 = 24 * 3600 * 10_000_000;

/// La chronologie telle que Windows la donne : durées et dates en centaines de ns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chronologie {
    pub debut: i64,
    pub fin: i64,
    pub position: i64,
    /// `LastUpdatedTime` (depuis 1601) ; 0 si le lecteur n'en donne pas.
    pub maj: i64,
    /// Vitesse de lecture ; 1 par défaut.
    pub vitesse: f64,
}

/// PURE : `(écoulé, durée)` en millisecondes à l'instant `maintenant` (depuis 1601) ; `None` sans
/// durée (direct, ou lecteur qui n'en dit rien).
pub fn position_estimee(c: Chronologie, maintenant: i64, en_lecture: bool) -> Option<(i64, i64)> {
    if c.fin <= c.debut {
        return None;
    }
    let mut position = c.position;
    let age = maintenant.saturating_sub(c.maj);
    if en_lecture && c.maj > 0 && age > 0 && age < AGE_MAX {
        let vitesse = if c.vitesse.is_finite() && c.vitesse > 0.0 { c.vitesse } else { 1.0 };
        position = position.saturating_add((age as f64 * vitesse) as i64);
    }
    Some(((position.clamp(c.debut, c.fin) - c.debut) / 10_000, (c.fin - c.debut) / 10_000))
}

/// PURE : le type de l'image d'après ses premiers octets (celui que le lecteur annonce est parfois
/// vide) ; `None` si la page ne saurait pas la montrer.
pub fn type_d_image(octets: &[u8]) -> Option<&'static str> {
    match octets {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// PURE.
pub fn en_adresse(octets: &[u8]) -> Option<String> {
    let genre = type_d_image(octets)?;
    Some(format!("data:{genre};base64,{}", base64::engine::general_purpose::STANDARD.encode(octets)))
}

#[derive(Default)]
struct Cache {
    cle: String,
    essais: u32,
    /// Change quand l'image change : la page ne la reçoit qu'alors.
    numero: u32,
    image: Option<Arc<str>>,
}

impl Cache {
    /// Vrai s'il faut (re)lire la vignette de `cle`.
    fn a_lire(&mut self, cle: &str) -> bool {
        if self.cle != cle {
            self.cle = cle.to_string();
            self.essais = 0;
            self.ranger(None);
        }
        self.essais += 1;
        self.essais <= RELECTURES
    }

    fn ranger(&mut self, image: Option<Arc<str>>) {
        if self.image != image {
            self.image = image;
            self.numero = self.numero.wrapping_add(1);
        }
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// `(numéro, image)` du morceau `cle` — `lire` n'est appelé que s'il le faut, sur un fil à part et
/// avec une attente bornée. À appeler depuis le fil de sondage SEULEMENT.
pub fn pochette(cle: &str, lire: fn() -> Option<Vec<u8>>) -> (u32, Option<Arc<str>>) {
    let a_lire = CACHE.lock().map(|mut c| c.get_or_insert_with(Cache::default).a_lire(cle)).unwrap_or(false);
    let lue = a_lire.then(|| {
        let (envoi, reception) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = envoi.send(lire());
        });
        reception.recv_timeout(ATTENTE).ok().flatten().and_then(|o| en_adresse(&o))
    });
    let Ok(mut cache) = CACHE.lock() else { return (0, None) };
    let cache = cache.get_or_insert_with(Cache::default);
    if let Some(Some(image)) = lue {
        if cache.cle == cle {
            cache.ranger(Some(image.into()));
        }
    }
    (cache.numero, cache.image.clone())
}

/// Lit les octets d'une vignette SMTC (bloquant : voir [`pochette`]).
pub fn lire_vignette(reference: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let flux = reference.OpenReadAsync().ok()?.join().ok()?;
    let taille = flux.Size().ok()?;
    if taille == 0 || taille > TAILLE_MAX {
        return None;
    }
    let lecteur = DataReader::CreateDataReader(&flux).ok()?;
    lecteur.LoadAsync(taille as u32).ok()?.join().ok()?;
    let mut octets = vec![0u8; taille as usize];
    lecteur.ReadBytes(&mut octets).ok()?;
    Some(octets)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 10_000_000;

    fn c(position: i64, maj: i64) -> Chronologie {
        Chronologie { debut: 0, fin: 200 * S, position, maj, vitesse: 1.0 }
    }

    #[test]
    fn en_lecture_la_position_avance_depuis_sa_mise_a_jour() {
        let maj = 1000 * S;
        assert_eq!(position_estimee(c(10 * S, maj), maj + 5 * S, true), Some((15_000, 200_000)));
        assert_eq!(position_estimee(c(10 * S, maj), maj + 5 * S, false), Some((10_000, 200_000)), "en pause");
        assert_eq!(position_estimee(c(10 * S, maj), maj + 500 * S, true), Some((200_000, 200_000)), "bornée");
        let double = Chronologie { vitesse: 2.0, ..c(10 * S, maj) };
        assert_eq!(position_estimee(double, maj + 5 * S, true), Some((20_000, 200_000)));
    }

    #[test]
    fn un_horodatage_absent_ou_futur_n_extrapole_pas_et_sans_duree_pas_de_barre() {
        assert_eq!(position_estimee(c(10 * S, 0), 1000 * S, true), Some((10_000, 200_000)));
        assert_eq!(position_estimee(c(10 * S, 2000 * S), 1000 * S, true), Some((10_000, 200_000)));
        let direct = Chronologie { fin: 0, ..c(0, 0) };
        assert_eq!(position_estimee(direct, 1, true), None);
    }

    #[test]
    fn l_image_est_reconnue_a_ses_octets() {
        assert_eq!(type_d_image(&[0x89, b'P', b'N', b'G', 13]), Some("image/png"));
        assert_eq!(type_d_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(type_d_image(b"RIFF....WEBPVP8 "), Some("image/webp"));
        assert_eq!(type_d_image(b"<svg>"), None);
        assert_eq!(en_adresse(&[b'G', b'I', b'F', b'8']).as_deref(), Some("data:image/gif;base64,R0lGOA=="));
    }

    #[test]
    fn la_vignette_se_relit_trois_fois_puis_plus_et_change_de_numero_avec_le_morceau() {
        let mut cache = Cache::default();
        assert!(cache.a_lire("a") && cache.a_lire("a") && cache.a_lire("a"));
        assert!(!cache.a_lire("a"));
        cache.ranger(Some("x".into()));
        let avant = cache.numero;
        cache.ranger(Some("x".into()));
        assert_eq!(cache.numero, avant, "la même image ne repart pas vers la page");
        assert!(cache.a_lire("b"));
        assert_eq!(cache.image, None);
        assert_ne!(cache.numero, avant);
    }
}
