//! **ENCODER LA VOIX EN MP3** — DEMANDE (2026-12-04) : « enregistrer directement le TTS en mp3
//! pour la lecture de textes ». LAME (crate `mp3lame-encoder`, LGPL, compilée depuis ses sources) :
//! aucune DLL de plus à livrer, et la voix de Piper (mono, 22 050 Hz) est encodée telle quelle,
//! sans rééchantillonnage ni décodeur du système (l'encodeur MP3 de Windows manque aux éditions N).
//!
//! Le PCM `f32` du moteur est converti en `i16` ICI, borné à [-1, 1] : la variante flottante de
//! LAME attend une autre échelle selon l'entrée, et un dépassement ferait claquer au lieu de saturer.

use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, MonoPcm, Quality};

/// 64 kb/s suffit à une voix parlée mono (≈ 480 Ko par minute) : plus gros n'ajouterait rien.
const DEBIT: Bitrate = Bitrate::Kbps64;

/// `f32` [-1, 1] → `i16`, saturé. PUR.
fn en_i16(echantillons: &[f32]) -> Vec<i16> {
    echantillons
        .iter()
        .map(|e| (e.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16)
        .collect()
}

/// Un encodeur MP3 qui reçoit le son MORCEAU PAR MORCEAU : un long texte n'a jamais son audio
/// entier en mémoire (un `f32` par échantillon pèse 80 Mo par heure, le MP3 à 64 kb/s 28 Mo).
pub struct Flux {
    encodeur: mp3lame_encoder::Encoder,
    mp3: Vec<u8>,
}

impl Flux {
    pub fn nouveau(hz: u32) -> Result<Self, String> {
        let mut builder = Builder::new().ok_or("encodeur MP3 indisponible")?;
        builder.set_num_channels(1).map_err(|e| format!("canaux : {e}"))?;
        builder.set_sample_rate(hz).map_err(|e| format!("fréquence {hz} Hz : {e}"))?;
        builder.set_brate(DEBIT).map_err(|e| format!("débit : {e}"))?;
        builder.set_quality(Quality::Good).map_err(|e| format!("qualité : {e}"))?;
        let encodeur = builder.build().map_err(|e| format!("initialisation de l'encodeur : {e}"))?;
        Ok(Self { encodeur, mp3: Vec::new() })
    }

    /// Encode un morceau de son (mono, à la fréquence donnée à `nouveau`).
    pub fn ajouter(&mut self, echantillons: &[f32]) -> Result<(), String> {
        if echantillons.is_empty() {
            return Ok(());
        }
        let pcm = en_i16(echantillons);
        self.mp3.reserve(mp3lame_encoder::max_required_buffer_size(pcm.len()));
        let ecrit = self.encodeur.encode(MonoPcm(&pcm), self.mp3.spare_capacity_mut()).map_err(|e| format!("encodage : {e}"))?;
        // SAFETY : `encode` vient d'écrire `ecrit` octets au début de la capacité réservée.
        unsafe { self.mp3.set_len(self.mp3.len() + ecrit) };
        Ok(())
    }

    /// Termine le flux et rend le fichier MP3 complet (en-tête LAME compris).
    pub fn terminer(mut self) -> Result<Vec<u8>, String> {
        self.mp3.reserve(7200); // la fin du flux : LAME en garantit au plus 7200 octets
        let fin = self.encodeur.flush::<FlushNoGap>(self.mp3.spare_capacity_mut()).map_err(|e| format!("fin du flux : {e}"))?;
        // SAFETY : idem pour `flush`.
        unsafe { self.mp3.set_len(self.mp3.len() + fin) };
        Ok(self.mp3)
    }
}

/// Encode de l'audio mono en un fichier MP3 complet (en-tête LAME compris).
pub fn encoder_mp3(echantillons: &[f32], hz: u32) -> Result<Vec<u8>, String> {
    if echantillons.is_empty() {
        return Err("aucun son à enregistrer".to_string());
    }
    let mut flux = Flux::nouveau(hz)?;
    flux.ajouter(echantillons)?;
    flux.terminer()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sinus(hz: u32, secondes: f32) -> Vec<f32> {
        (0..(hz as f32 * secondes) as usize)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / hz as f32).sin() * 0.5)
            .collect()
    }

    #[test]
    fn un_son_donne_un_flux_mp3_valide() {
        let mp3 = encoder_mp3(&sinus(22_050, 2.0), 22_050).unwrap();
        // Une trame MP3 commence par 11 bits à 1 (0xFFE…) ; l'en-tête ID3 éventuel est sauté.
        let debut = if mp3.starts_with(b"ID3") { 10 + ((usize::from(mp3[6]) << 21) | (usize::from(mp3[7]) << 14) | (usize::from(mp3[8]) << 7) | usize::from(mp3[9])) } else { 0 };
        assert!(mp3[debut] == 0xFF && mp3[debut + 1] & 0xE0 == 0xE0, "pas de synchro de trame MP3 : {:02X?}", &mp3[debut..debut + 4]);
    }

    #[test]
    fn la_taille_suit_le_debit_et_la_duree() {
        // 64 kb/s = 8 000 octets par seconde ; 4 s ≈ 32 000, avec une marge pour l'en-tête LAME.
        let mp3 = encoder_mp3(&sinus(22_050, 4.0), 22_050).unwrap();
        assert!((26_000..40_000).contains(&mp3.len()), "taille inattendue : {}", mp3.len());
    }

    #[test]
    fn le_silence_et_le_vide_sont_geres() {
        assert!(encoder_mp3(&[], 22_050).is_err(), "rien à encoder : une erreur claire");
        assert!(encoder_mp3(&vec![0.0; 22_050], 22_050).is_ok());
    }

    #[test]
    fn un_son_qui_depasse_est_sature_pas_enroule() {
        assert_eq!(en_i16(&[2.0, -2.0, 0.0]), vec![i16::MAX, -i16::MAX, 0]);
    }

    #[test]
    fn les_frequences_des_voix_piper_sont_encodees() {
        // LAME accepte toute fréquence et la ramène à une cadence MP3 : mesuré (1 234 Hz passe).
        for hz in [16_000, 22_050, 24_000] {
            assert!(encoder_mp3(&sinus(hz, 1.0), hz).is_ok(), "{hz} Hz");
        }
    }
}
