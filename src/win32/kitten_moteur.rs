//! Le MOTEUR Kitten TTS 2 : texte → phonèmes (espeak) → jetons → ONNX → audio 24 kHz.
//!
//! Il vit dans le sous-processus de synthèse (`tts --tts-worker`), à côté du
//! moteur Piper, et charge onnxruntime À LA DEMANDE depuis
//! `<tts>\moteur\onnxruntime.dll` (la même que sherpa-onnx : `neuradesk.exe`
//! ne dépend d'aucune DLL de synthèse). Mesuré (CPU, 2 fils) : ~0,2 s de calcul
//! pour 6 s de parole, une voix = un modèle de 17 Mo + ses voix.
//!
//! ## Le « son parasite » du début
//!
//! Le code d'origine garde, sur le PREMIER morceau, les images du jeton de
//! remplissage qui ouvre la phrase (475 à 900 ms d'un bruit de bouche mesuré).
//! On rogne `durée[0] − 1` images au début ET `durée[−1] − 1` à la fin de
//! CHAQUE morceau (c'est `keep_start=False` du code d'origine, appliqué partout) :
//! NeuraDesk découpe déjà le texte et ajoute ses propres pauses.

use std::path::{Path, PathBuf};

use ort::session::Session;
use ort::value::Tensor;

use super::kitten_anglais::{Anglais, Repli};
use super::kitten_donnees::{lire_npz, VoixKitten, LARGEUR_STYLE};
use super::kitten_espeak::{voix_espeak, Espeak};
use super::kitten_frontend::{morceaux_de_phonemes, Vocabulaire};
use super::kitten_lexique::Lexique;
use super::kitten_spacy::{Decoupeur, Etiqueteur, Spacy};
use super::tts_moteur::Audio;

/// La fréquence d'échantillonnage de Kitten TTS 2.
pub const HZ: u32 = 24_000;
/// Le silence entre deux morceaux d'un même texte, en secondes.
const SILENCE_ENTRE_MORCEAUX_S: f32 = 0.15;
/// Les fondus d'entrée et de sortie d'un morceau : ~5 ms.
const FONDU_MAX: usize = 120;
/// Combien de paquets (langue) gardés chargés.
const PAQUETS_EN_MEMOIRE: usize = 2;
const FILS_DE_CALCUL: usize = 2;

/// Les fichiers d'un paquet de langue, dans son dossier.
pub fn fichiers_paquet(dossier: &Path, langue: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        dossier.join(format!("kitten_tts_2_nano_{langue}.onnx")),
        dossier.join(format!("voices_{langue}.npz")),
        dossier.join("vocab.json"),
    )
}

/// Les fichiers de plus de l'anglais (CMUdict, BART, lexiques de misaki, modèle de spaCy), relatifs au paquet.
pub const FICHIERS_ANGLAIS: [&str; 10] = [
    "g2p/cmu_misaki_us.json",
    "g2p/g2p_bart_en_us/config.json",
    "g2p/g2p_bart_en_us/model.safetensors",
    "anglais/us_gold.json",
    "anglais/us_silver.json",
    "anglais/tokenizer",
    "anglais/lookups.bin",
    "anglais/tok2vec_model",
    "anglais/tagger_model",
    "anglais/tagger_cfg",
];

/// Le paquet de langue est-il complet dans `dossier` ?
pub fn paquet_complet(dossier: &Path, langue: &str) -> bool {
    let (modele, voix, vocab) = fichiers_paquet(dossier, langue);
    modele.is_file() && voix.is_file() && vocab.is_file() && (langue != "en" || FICHIERS_ANGLAIS.iter().all(|f| dossier.join(f).is_file()))
}

/// Charge le frontal anglais d'un paquet : spaCy, misaki, CMUdict, BART.
fn charger_anglais(dossier: &Path, vocab: Vocabulaire) -> Result<Anglais, String> {
    let octets = |f: &str| std::fs::read(dossier.join(f)).map_err(|e| format!("{f} : {e}"));
    let texte = |f: &str| String::from_utf8(octets(f)?).map_err(|_| format!("{f} n'est pas de l'UTF-8"));
    let spacy = Spacy {
        decoupeur: Decoupeur::charger(&octets("anglais/tokenizer")?, &octets("anglais/lookups.bin")?)?,
        etiqueteur: Etiqueteur::charger(&octets("anglais/tok2vec_model")?, &octets("anglais/tagger_model")?, &texte("anglais/tagger_cfg")?)?,
    };
    let lexique = Lexique::charger(&texte("anglais/us_gold.json")?, &texte("anglais/us_silver.json")?)?;
    let repli = Repli::charger(&texte("g2p/cmu_misaki_us.json")?, &texte("g2p/g2p_bart_en_us/config.json")?, &octets("g2p/g2p_bart_en_us/model.safetensors")?)?;
    Ok(Anglais::nouveau(spacy, lexique, repli, vocab))
}

struct PaquetCharge {
    dossier: PathBuf,
    session: Session,
    voix: Vec<VoixKitten>,
    vocab: Vocabulaire,
    /// Le frontal de l'anglais (sans espeak) ; absent pour les autres langues.
    anglais: Option<Anglais>,
}

pub struct MoteurKitten {
    espeak: Espeak,
    environnement: ort::environment::Environment,
    paquets: Vec<PaquetCharge>,
}

/// L'arrondi de Python (`round`) : à l'entier pair le plus proche sur un demi.
fn arrondi_pair(x: f64) -> i64 {
    let bas = x.floor();
    let reste = x - bas;
    let pair_bas = (bas as i64) % 2 == 0;
    if (reste - 0.5).abs() < f64::EPSILON {
        if pair_bas { bas as i64 } else { bas as i64 + 1 }
    } else {
        x.round() as i64
    }
}

/// Un morceau rendu par le modèle, débarrassé du remplissage des deux bouts
/// (`durees` : les durées par jeton, en images) et fondu aux extrémités. PUR.
pub fn rogner_le_morceau(onde: &[f32], durees: &[i64]) -> Vec<f32> {
    let mut w: Vec<f32> = onde.iter().map(|x| x.clamp(-1.0, 1.0)).collect();
    let total = durees.iter().sum::<i64>().max(1);
    let par_image = arrondi_pair(w.len() as f64 / total as f64).max(1) as usize;
    let rogne = |d: Option<&i64>| (d.copied().unwrap_or(1) - 1).max(0) as usize * par_image;
    let (debut, fin) = (rogne(durees.first()), rogne(durees.last()));
    if debut + fin + par_image < w.len() {
        w = w[debut..w.len() - fin].to_vec();
    }
    let fondu = FONDU_MAX.min(w.len() / 8);
    for i in 0..fondu {
        let pas = if fondu > 1 { i as f32 / (fondu - 1) as f32 } else { 0.0 };
        w[i] *= pas;
        let n = w.len();
        w[n - 1 - i] *= pas;
    }
    w
}

/// Les morceaux mis bout à bout, séparés d'un silence.
pub fn assembler(morceaux: Vec<Vec<f32>>) -> Vec<f32> {
    let silence = (SILENCE_ENTRE_MORCEAUX_S * HZ as f32) as usize;
    let mut sortie = Vec::new();
    for (i, m) in morceaux.into_iter().enumerate() {
        if i > 0 {
            sortie.extend(std::iter::repeat_n(0.0, silence));
        }
        sortie.extend(m);
    }
    sortie
}

impl MoteurKitten {
    /// Charge espeak (DLL de sherpa) et onnxruntime depuis `dossier_moteur`.
    pub fn charger(dossier_moteur: &Path, donnees_espeak: &Path) -> Result<MoteurKitten, String> {
        let espeak = Espeak::charger(dossier_moteur, donnees_espeak)?;
        let ort_dll = dossier_moteur.join("onnxruntime.dll");
        let environnement = ort::init_from(&ort_dll)
            .map_err(|e| format!("onnxruntime ({}) : {e}", ort_dll.display()))?
            .with_name("neuradesk-kitten")
            .build()
            .map_err(|e| format!("onnxruntime : {e}"))?;
        Ok(MoteurKitten { espeak, environnement, paquets: Vec::new() })
    }

    fn charger_paquet(&self, dossier: &Path, langue: &str) -> Result<PaquetCharge, String> {
        let (modele, voix, vocab) = fichiers_paquet(dossier, langue);
        let lire = |chemin: &Path| std::fs::read(chemin).map_err(|e| format!("{} : {e}", chemin.display()));
        let erreur = |e: &dyn std::fmt::Display| format!("modèle Kitten {} : {e}", modele.display());
        let constructeur = Session::builder(&self.environnement).map_err(|e| erreur(&e))?;
        let mut constructeur = constructeur.with_intra_threads(FILS_DE_CALCUL).map_err(|e| erreur(&e))?;
        let session = constructeur.commit_from_file(&modele).map_err(|e| erreur(&e))?;
        let vocab_json = String::from_utf8(lire(&vocab)?).map_err(|_| "vocab.json n'est pas de l'UTF-8".to_string())?;
        let vocab = Vocabulaire::depuis_json(&vocab_json)?;
        let anglais = if langue == "en" { Some(charger_anglais(dossier, vocab.clone())?) } else { None };
        Ok(PaquetCharge { dossier: dossier.to_path_buf(), session, voix: lire_npz(&lire(&voix)?)?, vocab, anglais })
    }

    /// Le rang du paquet dans le cache (chargé au besoin, le plus ancien déchargé au-delà de
    /// [`PAQUETS_EN_MEMOIRE`]) ; le paquet utilisé passe en dernier.
    fn paquet(&mut self, dossier: &Path, langue: &str) -> Result<usize, String> {
        if let Some(i) = self.paquets.iter().position(|p| p.dossier == dossier) {
            let p = self.paquets.remove(i);
            self.paquets.push(p);
        } else {
            let charge = self.charger_paquet(dossier, langue)?;
            if self.paquets.len() >= PAQUETS_EN_MEMOIRE {
                self.paquets.remove(0);
            }
            self.paquets.push(charge);
        }
        Ok(self.paquets.len() - 1)
    }

    /// Dit `texte` avec la voix `locuteur` du paquet `dossier` (langue `langue`).
    pub fn synthetiser(&mut self, dossier: &Path, langue: &str, locuteur: &str, texte: &str, vitesse: f32) -> Result<Audio, String> {
        let rang = self.paquet(dossier, langue)?;
        let paquet = &mut self.paquets[rang];
        let morceaux = if let Some(anglais) = paquet.anglais.as_mut() {
            anglais.morceaux(texte).0
        } else {
            let voix_e = voix_espeak(langue).ok_or_else(|| format!("langue {langue} non prise en charge par Kitten"))?;
            self.espeak.choisir_voix(voix_e)?;
            morceaux_de_phonemes(&mut self.espeak, &paquet.vocab, texte)
        };
        if morceaux.is_empty() {
            // Une ponctuation seule (« ... », « — ») : rien à dire, pas une panne. Un souffle de silence.
            return Ok(Audio { echantillons: vec![0.0; (HZ / 10) as usize], hz: HZ });
        }
        let voix = paquet
            .voix
            .iter()
            .find(|v| v.cle == locuteur)
            .ok_or_else(|| format!("voix {locuteur} absente du paquet"))?
            .clone();
        let mut sons = Vec::with_capacity(morceaux.len());
        for phonemes in &morceaux {
            let jetons = paquet.vocab.jetons(phonemes);
            let (onde, durees) = executer(&mut paquet.session, &jetons, voix.style(jetons.len()), vitesse)?;
            sons.push(rogner_le_morceau(&onde, &durees));
        }
        Ok(Audio { echantillons: assembler(sons), hz: HZ })
    }
}

/// Un passage du modèle : `(onde, durées par jeton)`.
fn executer(session: &mut Session, jetons: &[i64], style: &[f32], vitesse: f32) -> Result<(Vec<f32>, Vec<i64>), String> {
    let erreur = |e: ort::Error| format!("Kitten : {e}");
    let entrees = ort::inputs![
        "input_ids" => Tensor::from_array(([1usize, jetons.len()], jetons.to_vec())).map_err(erreur)?,
        "style" => Tensor::from_array(([1usize, LARGEUR_STYLE], style.to_vec())).map_err(erreur)?,
        "speed" => Tensor::from_array(([1usize], vec![vitesse])).map_err(erreur)?,
    ];
    let sortie = session.run(entrees).map_err(erreur)?;
    let (_, onde) = sortie["waveform"].try_extract_tensor::<f32>().map_err(erreur)?;
    let (_, durees) = sortie["durations"].try_extract_tensor::<i64>().map_err(erreur)?;
    Ok((onde.to_vec(), durees.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_arrondi_est_celui_de_python() {
        assert_eq!(arrondi_pair(600.0), 600);
        assert_eq!(arrondi_pair(0.5), 0);
        assert_eq!(arrondi_pair(1.5), 2);
        assert_eq!(arrondi_pair(2.5), 2);
        assert_eq!(arrondi_pair(599.6), 600);
        assert_eq!(arrondi_pair(599.4), 599);
    }

    #[test]
    fn le_remplissage_des_deux_bouts_est_rogne() {
        // 50 images de 600 échantillons : 30 000 échantillons.
        let onde = vec![0.5f32; 30_000];
        let durees = [4, 10, 16, 17, 3];
        // Début : (4 − 1) × 600 = 1800 ; fin : (3 − 1) × 600 = 1200.
        let rogne = rogner_le_morceau(&onde, &durees);
        assert_eq!(rogne.len(), 30_000 - 1800 - 1200);
    }

    #[test]
    fn un_jeton_de_une_image_n_est_pas_rogne_et_un_audio_trop_court_reste_entier() {
        let onde = vec![0.5f32; 6000];
        assert_eq!(rogner_le_morceau(&onde, &[1, 5, 4]).len(), 6000 - 3 * 600, "dernier jeton de 4 images : 3 rognées");
        assert_eq!(rogner_le_morceau(&onde, &[1, 8, 1]).len(), 6000, "des jetons de une image : rien à rogner");
        // Durées incohérentes avec l'onde : tout rogner ne laisserait rien → on garde le tout.
        assert_eq!(rogner_le_morceau(&[0.5; 6], &[5]).len(), 6);
    }

    #[test]
    fn les_extremites_sont_fondues_et_le_milieu_intact() {
        let onde = vec![1.0f32; 6000];
        let w = rogner_le_morceau(&onde, &[1, 8, 1]);
        assert_eq!(w[0], 0.0);
        assert_eq!(w[w.len() - 1], 0.0);
        assert_eq!(w[FONDU_MAX], 1.0);
        assert_eq!(w[w.len() / 2], 1.0);
        assert!(w[10] > 0.0 && w[10] < 1.0);
    }

    #[test]
    fn l_onde_est_bornee_a_un() {
        let w = rogner_le_morceau(&[3.0, -3.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5], &[1, 1]);
        assert!(w.iter().all(|x| x.abs() <= 1.0));
    }

    #[test]
    fn deux_morceaux_sont_separes_de_cent_cinquante_millisecondes() {
        let a = assembler(vec![vec![1.0; 100], vec![1.0; 50]]);
        assert_eq!(a.len(), 100 + 3600 + 50);
        assert_eq!(assembler(vec![vec![1.0; 10]]).len(), 10);
        assert!(assembler(Vec::new()).is_empty());
    }

    #[test]
    fn un_paquet_incomplet_est_reconnu() {
        let d = std::env::temp_dir().join(format!("nd-kitten-paquet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(!paquet_complet(&d, "fr"));
        let (m, v, c) = fichiers_paquet(&d, "fr");
        for f in [&m, &v] {
            std::fs::write(f, b"x").unwrap();
        }
        assert!(!paquet_complet(&d, "fr"), "sans vocab.json");
        std::fs::write(c, b"{}").unwrap();
        assert!(paquet_complet(&d, "fr"));
        let (m, v, _) = fichiers_paquet(&d, "en");
        std::fs::write(m, b"x").unwrap();
        std::fs::write(v, b"x").unwrap();
        assert!(!paquet_complet(&d, "en"), "l'anglais veut aussi son frontal");
        for f in FICHIERS_ANGLAIS {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert!(paquet_complet(&d, "en"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// De bout en bout, contre le moteur installé et le cache Hugging Face : le modèle rend la
    /// même durée que le code Python, et un audio net (sans le parasite de début).
    #[test]
    #[ignore = "demande le moteur TTS installé et le cache Hugging Face de cette machine"]
    fn essai_reel_francais_de_bout_en_bout() {
        let base = crate::win32::tts::dossier_tts().expect("dossier tts");
        let racine = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap())
            .join(".cache/huggingface/hub/models--KittenML--kitten-tts-2-nano/snapshots");
        let snap = std::fs::read_dir(racine).unwrap().next().unwrap().unwrap().path();
        let donnees = base.join("voix").join("fr_FR-siwis-medium").join("espeak-ng-data");
        let mut moteur = MoteurKitten::charger(&crate::win32::tts::dossier_moteur(&base), &donnees).expect("moteur");
        let debut = std::time::Instant::now();
        let audio = moteur.synthetiser(&snap, "fr", "juliette", "épi, il, lyre, midi", 1.0).expect("synthèse");
        let duree = audio.echantillons.len() as f32 / audio.hz as f32;
        println!("{} échantillons ({duree:.2} s) en {:?}", audio.echantillons.len(), debut.elapsed());
        // Python : 56 400 échantillons bruts ; rognés des deux bouts, moins de 2,35 s et plus d'1 s.
        assert!((1.0..2.35).contains(&duree), "durée {duree}");
        assert_eq!(audio.hz, HZ);
    }

    /// L'anglais de bout en bout : le paquet est assemblé comme le fait l'installateur, puis une phrase est dite.
    #[test]
    #[ignore = "demande le moteur TTS installé, le cache Hugging Face, NEURADESK_SPACY_DIR et NEURADESK_MISAKI_DATA"]
    fn essai_reel_anglais_de_bout_en_bout() {
        let base = crate::win32::tts::dossier_tts().expect("dossier tts");
        let racine = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap()).join(".cache/huggingface/hub/models--KittenML--kitten-tts-2-nano/snapshots");
        let snap = std::fs::read_dir(racine).unwrap().next().unwrap().unwrap().path();
        let paquet = std::env::temp_dir().join(format!("nd-kitten-en-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&paquet);
        let copier = |de: &Path, vers: &str| {
            let cible = paquet.join(vers);
            std::fs::create_dir_all(cible.parent().unwrap()).unwrap();
            std::fs::copy(de, cible).unwrap_or_else(|e| panic!("{} : {e}", de.display()));
        };
        for f in ["kitten_tts_2_nano_en.onnx", "voices_en.npz", "vocab.json", "g2p/cmu_misaki_us.json", "g2p/g2p_bart_en_us/config.json", "g2p/g2p_bart_en_us/model.safetensors"] {
            copier(&snap.join(f), f);
        }
        let (spacy, misaki) = (PathBuf::from(std::env::var("NEURADESK_SPACY_DIR").unwrap()), PathBuf::from(std::env::var("NEURADESK_MISAKI_DATA").unwrap()));
        for f in ["tokenizer", "lookups.bin", "tok2vec_model", "tagger_model", "tagger_cfg"] {
            copier(&spacy.join(f), &format!("anglais/{f}"));
        }
        for f in ["us_gold", "us_silver"] {
            copier(&misaki.join(format!("{f}.json")), &format!("anglais/{f}.json"));
        }
        assert!(paquet_complet(&paquet, "en"));
        let donnees = base.join("voix").join("fr_FR-siwis-medium").join("espeak-ng-data");
        let mut moteur = MoteurKitten::charger(&crate::win32::tts::dossier_moteur(&base), &donnees).expect("moteur");
        let debut = std::time::Instant::now();
        let audio = moteur.synthetiser(&paquet, "en", "eleanor", "Hello Kevin, you have 3 new messages.", 1.0).expect("synthèse");
        let duree = audio.echantillons.len() as f32 / audio.hz as f32;
        println!("{duree:.2} s en {:?}", debut.elapsed());
        assert!((1.5..6.0).contains(&duree), "durée {duree}");
        let _ = std::fs::remove_dir_all(&paquet);
    }
}
