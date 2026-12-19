//! **Le son d'un symbole phonétique, dit seul** (bouton ▶ de la fenêtre Phonétique).
//!
//! ⛔ Les modèles de voix (Piper, Kitten) ne savent pas lire un symbole phonétique : ni en phonèmes bruts
//! (`[[aSa]]`), ni même avec un texte ordinaire qui s'en approche (`acha`) — essayé le 2026-12-18, ça ne
//! sonnait pas juste. On joue donc de VRAIS ENREGISTREMENTS : ceux de Wikipédia (Wikimedia Commons, « IPA
//! consonant chart with audio » et « IPA vowel chart with audio », où les consonnes sont dites avec une voyelle
//! [a] et les voyelles seules), convertis en MP3 dans `assets/sons_phonetiques/`.
//!
//! ⭐ Licence : CC BY-SA 3.0 / 4.0 ou CC0 — l'auteur et la page de chaque fichier sont dans
//! `assets/sons_phonetiques/CREDITS.txt` (à garder à côté des sons, et cité dans la fenêtre).
//!
//! Les symboles SANS enregistrement n'ont pas de bouton : les 4 voyelles nasales françaises, les diphtongues et
//! consonnes syllabiques anglaises (Wikipédia ne publie que des sons isolés), et les signes (accent, coupe…).
//! `ɥ` est un mot enregistré par un contributeur (`LL-Q150 (fra)-WikiLucas00-IPA ɥ`), pas une planche API.
//!
//! Module PUR : aucune lecture ici, `cef_phonetique` joue le fichier avec `son::jouer_ecoute`.

use std::path::{Path, PathBuf};

/// Le dossier des sons, À CÔTÉ de l'exécutable (copié par `build.rs`, comme `assets/popups`).
pub const DOSSIER: &str = "sons_phonetiques";

/// Symbole → fichier (sans extension), pour le français — la table du Robert.
const FRANCAIS: &[(&str, &str)] = &[
    ("i", "close-front-unrounded-vowel"), ("e", "close-mid-front-unrounded-vowel"), ("ɛ", "open-mid-front-unrounded-vowel"), ("a", "pr-open-front-unrounded-vowel"), 
    ("ɑ", "open-back-unrounded-vowel"), ("ɔ", "pr-open-mid-back-rounded-vowel"), ("o", "close-mid-back-rounded-vowel"), ("u", "close-back-rounded-vowel"), 
    ("y", "close-front-rounded-vowel"), ("ø", "close-mid-front-rounded-vowel"), ("œ", "open-mid-front-rounded-vowel"), ("ə", "mid-central-vowel"), 
    ("j", "palatal-approximant"), ("w", "voiced-labio-velar-approximant"), ("ɥ", "voiced-labial-palatal-approximant"), ("p", "voiceless-bilabial-plosive"), 
    ("t", "voiceless-alveolar-plosive"), ("k", "voiceless-velar-plosive"), ("b", "voiced-bilabial-plosive"), ("d", "voiced-alveolar-plosive"), 
    ("g", "voiced-velar-plosive-02"), ("f", "voiceless-labio-dental-fricative"), ("s", "voiceless-alveolar-sibilant"), ("ʃ", "voiceless-palato-alveolar-sibilant"), 
    ("v", "voiced-labio-dental-fricative"), ("z", "voiced-alveolar-sibilant"), ("ʒ", "voiced-palato-alveolar-sibilant"), ("l", "alveolar-lateral-approximant"), 
    ("R", "voiced-uvular-fricative"), ("m", "bilabial-nasal"), ("n", "alveolar-nasal"), ("ɲ", "palatal-nasal"), 
    ("ŋ", "velar-nasal"), ("x", "voiceless-velar-fricative"), ("h", "voiceless-glottal-fricative"), ("ʀ", "uvular-trill"),
];

/// Symbole → fichier (sans extension), pour l'anglais — la table de Cambridge.
const ANGLAIS: &[(&str, &str)] = &[
    ("iː", "close-front-unrounded-vowel"), ("ɪ", "near-close-near-front-unrounded-vowel"), ("ɑː", "open-back-unrounded-vowel"), ("æ", "near-open-front-unrounded-vowel"), 
    ("ʌ", "pr-open-mid-back-unrounded-vowel2"), ("ɔː", "pr-open-mid-back-rounded-vowel"), ("ɒ", "pr-open-back-rounded-vowel"), ("uː", "close-back-rounded-vowel"), 
    ("ʊ", "near-close-near-back-rounded-vowel"), ("e", "close-mid-front-unrounded-vowel"), ("ɜː", "open-mid-central-unrounded-vowel"), ("ɝː", "open-mid-central-unrounded-vowel"), 
    ("ə", "mid-central-vowel"), ("p", "voiceless-bilabial-plosive"), ("b", "voiced-bilabial-plosive"), ("t", "voiceless-alveolar-plosive"), 
    ("d", "voiced-alveolar-plosive"), ("k", "voiceless-velar-plosive"), ("g", "voiced-velar-plosive-02"), ("f", "voiceless-labio-dental-fricative"), 
    ("v", "voiced-labio-dental-fricative"), ("θ", "voiceless-dental-fricative"), ("ð", "voiced-dental-fricative"), ("s", "voiceless-alveolar-sibilant"), 
    ("z", "voiced-alveolar-sibilant"), ("ʃ", "voiceless-palato-alveolar-sibilant"), ("ʒ", "voiced-palato-alveolar-sibilant"), ("tʃ", "voiceless-palato-alveolar-affricate"), 
    ("dʒ", "voiced-palato-alveolar-affricate"), ("m", "bilabial-nasal"), ("n", "alveolar-nasal"), ("ŋ", "velar-nasal"), 
    ("l", "alveolar-lateral-approximant"), ("r", "alveolar-approximant"), ("w", "voiced-labio-velar-approximant"), ("j", "palatal-approximant"), 
    ("h", "voiceless-glottal-fricative"), ("i", "close-front-unrounded-vowel"), ("u", "close-back-rounded-vowel"), ("x", "voiceless-velar-fricative"),
];

/// Le fichier (sans extension) qui dit `symbole` seul, dans la langue `langue` (`fr` ou `en`). `None` : ce
/// symbole n'a pas d'enregistrement (voir l'en-tête du module). PUR.
pub fn fichier_du_son(langue: &str, symbole: &str) -> Option<&'static str> {
    let table = match langue {
        "fr" => FRANCAIS,
        "en" => ANGLAIS,
        _ => return None,
    };
    table.iter().find(|(s, _)| *s == symbole).map(|(_, fichier)| *fichier)
}

/// Le chemin complet du MP3 d'un fichier de la table, dans `dossier_exe` (le dossier de l'exécutable). PUR.
pub fn chemin_du_son(dossier_exe: &Path, fichier: &str) -> PathBuf {
    dossier_exe.join(DOSSIER).join(format!("{fichier}.mp3"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::phonetique::LANGUES;

    /// Le dossier des sons DANS LE DÉPÔT (la source ; `build.rs` le copie à côté de l'exe).
    fn dossier_depot() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join(DOSSIER)
    }

    #[test]
    fn un_symbole_donne_son_enregistrement() {
        assert_eq!(fichier_du_son("fr", "ʃ"), Some("voiceless-palato-alveolar-sibilant"));
        assert_eq!(fichier_du_son("en", "θ"), Some("voiceless-dental-fricative"));
        assert_eq!(fichier_du_son("fr", "ø"), Some("close-mid-front-rounded-vowel"));
        assert_eq!(fichier_du_son("en", "iː"), fichier_du_son("fr", "i"), "la longueur ne change pas l'enregistrement");
    }

    /// Wikipédia n'a pas de son isolé pour ces symboles : pas de bouton plutôt qu'un mauvais son.
    #[test]
    fn les_symboles_sans_enregistrement_n_ont_pas_de_bouton() {
        for symbole in ["ɛ̃", "ɑ̃", "ɔ̃", "œ̃", "'"] {
            assert_eq!(fichier_du_son("fr", symbole), None, "{symbole}");
        }
        for symbole in ["eɪ", "aɪ", "əʊ", "əl", "ˈ", "ː", "t̬"] {
            assert_eq!(fichier_du_son("en", symbole), None, "{symbole}");
        }
    }

    /// ⭐ **CHAQUE FICHIER DE LA TABLE EXISTE** et son auteur est crédité : un nom faux serait un bouton muet.
    #[test]
    fn chaque_fichier_existe_et_est_credite() {
        let credits = std::fs::read_to_string(dossier_depot().join("CREDITS.txt")).expect("CREDITS.txt");
        for (nom, table) in [("fr", FRANCAIS), ("en", ANGLAIS)] {
            for (symbole, fichier) in table {
                let chemin = chemin_du_son(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"), fichier);
                assert!(chemin.is_file(), "{nom} « {symbole} » : {} manque", chemin.display());
                assert!(std::fs::metadata(&chemin).unwrap().len() > 2_000, "{fichier} est vide ou tronqué");
                assert!(credits.contains(&format!("{fichier}.mp3")), "{fichier} n'est pas dans CREDITS.txt");
            }
        }
    }

    /// Pas de fichier orphelin : tout MP3 du dossier sert à un symbole (sinon on livre du poids mort).
    #[test]
    fn aucun_fichier_orphelin() {
        let utilises: Vec<&str> = FRANCAIS.iter().chain(ANGLAIS.iter()).map(|(_, f)| *f).collect();
        for entree in std::fs::read_dir(dossier_depot()).unwrap().flatten() {
            let chemin = entree.path();
            if chemin.extension().and_then(|e| e.to_str()) != Some("mp3") {
                continue;
            }
            let nom = chemin.file_stem().unwrap().to_string_lossy().into_owned();
            assert!(utilises.contains(&nom.as_str()), "{nom}.mp3 ne sert à aucun symbole");
        }
    }

    /// Les symboles de la fenêtre qui n'ont PAS de son sont exactement ceux que le module déclare.
    #[test]
    fn les_symboles_sans_son_sont_ceux_que_le_module_declare() {
        let sans_son: &[(&str, &str)] = &[
            ("fr", "'"), ("fr", "ɛ̃"), ("fr", "ɑ̃"), ("fr", "ɔ̃"), ("fr", "œ̃"),
            ("en", "ˈ"), ("en", "ˌ"), ("en", "."), ("en", "·"), ("en", "ː"), ("en", "ʳ"), ("en", "ɚ"), ("en", "eɪ"),
            ("en", "aɪ"), ("en", "ɔɪ"), ("en", "əʊ"), ("en", "oʊ"), ("en", "aʊ"), ("en", "ɪə"), ("en", "eə"),
            ("en", "ʊə"), ("en", "aɪə"), ("en", "aʊə"), ("en", "t̬"), ("en", "ɒ̃"), ("en", "əl"), ("en", "əm"),
            ("en", "ən"), ("en", "ər"),
        ];
        for l in LANGUES {
            for e in l.groupes.iter().flat_map(|g| g.symboles.iter()) {
                let attendu = sans_son.contains(&(l.code, e.symbole));
                assert_eq!(fichier_du_son(l.code, e.symbole).is_none(), attendu, "{} « {} »", l.code, e.symbole);
            }
        }
    }

    /// Pas de ligne morte ni de doublon : chaque symbole de la table existe dans la fenêtre.
    #[test]
    fn aucune_ligne_morte_ni_doublon() {
        for (code, table) in [("fr", FRANCAIS), ("en", ANGLAIS)] {
            let langue = LANGUES.iter().find(|l| l.code == code).expect("langue");
            let presents: Vec<&str> = langue.groupes.iter().flat_map(|g| g.symboles.iter()).map(|e| e.symbole).collect();
            let mut vus: Vec<&str> = Vec::new();
            for (symbole, _) in table {
                assert!(presents.contains(symbole), "{code} « {symbole} » n'est pas dans la fenêtre");
                assert!(!vus.contains(symbole), "{code} « {symbole} » est en double");
                vus.push(symbole);
            }
        }
    }

    #[test]
    fn langue_ou_symbole_inconnu() {
        assert_eq!(fichier_du_son("de", "ʃ"), None);
        assert_eq!(fichier_du_son("fr", "zzz"), None);
    }
}
