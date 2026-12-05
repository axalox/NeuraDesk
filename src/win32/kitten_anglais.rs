//! L'anglais de Kitten, de bout en bout et sans espeak (`kittentts2_tiny/frontend/english.py`) :
//! normalisation du texte → spaCy (jetons + étiquettes) → lexique de misaki → CMUdict →
//! BART pour les mots qu'aucun des deux ne connaît → `FOLD` et filtre du vocabulaire.

use std::collections::HashMap;

use fancy_regex::Regex;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

use super::kitten_bart::G2pBart;
use super::kitten_frontend::{couper_aux_espaces, phrases, replier_les_symboles, Vocabulaire, PHONEMES_MAX};
use super::kitten_lexique::{Jeton, Lexique};
use super::kitten_misaki::{appliquer_consignes, convertir, preparer};
use super::kitten_norm::normaliser;
use super::kitten_spacy::Spacy;

const CHIFFRES: [&str; 10] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
/// Les lettres latines que NFKD ne décompose pas, et l'apostrophe typographique.
const TRANSLITTERATION: [(char, &str); 12] = [
    ('ø', "o"), ('Ø', "O"), ('ß', "ss"), ('æ', "ae"), ('Æ', "AE"), ('œ', "oe"), ('Œ', "OE"),
    ('ł', "l"), ('Ł', "L"), ('đ', "d"), ('Đ', "D"), ('’', "'"),
];

/// Ce que l'on sait d'un texte une fois dit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resultat {
    /// Le texte après normalisation, tel que le G2P l'a vu.
    pub texte: String,
    pub phonemes: String,
    /// `(mot, phonèmes)` : les mots que ni misaki ni lui n'avaient.
    pub repli: Vec<(String, String)>,
    /// Ce que rien n'a pu prononcer (autres écritures, émojis…).
    pub ignores: Vec<String>,
}

/// CMUdict (au format de misaki), puis BART.
#[derive(Debug)]
pub struct Repli {
    cmu: HashMap<String, String>,
    bart: G2pBart,
    morceaux: Regex,
}

impl Repli {
    pub fn charger(cmu_json: &str, config_bart: &str, modele_bart: &[u8]) -> Result<Repli, String> {
        let cmu: HashMap<String, String> = serde_json::from_str(cmu_json).map_err(|e| format!("CMUdict illisible : {e}"))?;
        let bart = G2pBart::charger(config_bart, modele_bart)?;
        let config: serde_json::Value = serde_json::from_str(config_bart).map_err(|e| e.to_string())?;
        let lettres: String = config["grapheme_chars"].as_str().ok_or("config BART sans grapheme_chars")?.chars().skip(4).filter(|c| bart.connait(*c)).collect();
        let classe: String = lettres.chars().map(|c| format!("\\x{{{:x}}}", c as u32)).collect();
        let morceaux = Regex::new(&format!(r"(?s)(\d+)|([{classe}]+)|(.)")).map_err(|e| format!("motif du repli : {e}"))?;
        Ok(Repli { cmu, bart, morceaux })
    }

    fn cmu(&self, mot: &str) -> Option<String> {
        let m = mot.to_lowercase();
        if let Some(p) = self.cmu.get(&m) {
            return Some(p.clone());
        }
        let souche = self.cmu.get(m.strip_suffix("'s")?)?;
        let fin = souche.chars().last()?;
        let z = if "ptkfθ".contains(fin) { "s" } else if "szʃʒʧʤ".contains(fin) { "ᵻz" } else { "z" };
        Some(format!("{souche}{z}"))
    }

    fn mot(&mut self, mot: &str) -> Result<String, String> {
        if let Some(p) = self.cmu(mot) {
            return Ok(p);
        }
        if mot.contains('-') {
            let parties = mot.split('-').filter(|p| !p.is_empty()).map(|p| self.mot(p)).collect::<Result<Vec<_>, _>>()?;
            return Ok(parties.join(" "));
        }
        self.bart.mot(mot)
    }

    /// `Fallback.say` : `(phonèmes, texte ignoré)`.
    fn dire(&mut self, texte: &str) -> Result<(String, Vec<String>), String> {
        let t: String = texte.chars().flat_map(|c| TRANSLITTERATION.iter().find(|(a, _)| *a == c).map_or_else(|| c.to_string(), |(_, b)| (*b).to_string()).chars().collect::<Vec<_>>()).collect();
        let t: String = t.nfkd().filter(|c| !is_combining_mark(*c)).collect();
        let (mut sortie, mut ignores) = (Vec::<String>::new(), Vec::<String>::new());
        let pieces: Vec<(Option<String>, Option<String>, Option<String>)> = self
            .morceaux
            .captures_iter(&t)
            .filter_map(Result::ok)
            .map(|c| (c.get(1).map(|m| m.as_str().to_string()), c.get(2).map(|m| m.as_str().to_string()), c.get(3).map(|m| m.as_str().to_string())))
            .collect();
        for (chiffres, lettres, autre) in pieces {
            if let Some(ch) = chiffres {
                let mots = ch.chars().filter_map(|d| d.to_digit(10)).map(|d| self.mot(CHIFFRES[d as usize])).collect::<Result<Vec<_>, _>>()?;
                sortie.push(mots.join(" "));
            } else if let Some(l) = lettres {
                let l = l.trim_matches(|c| c == '\'' || c == '-' || c == '.');
                if !l.is_empty() {
                    sortie.push(self.mot(l)?);
                }
            } else if let Some(a) = autre.filter(|a| !a.trim().is_empty()) {
                ignores.push(a);
            }
        }
        Ok((sortie.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "), ignores))
    }
}

/// Le pipeline complet.
#[derive(Debug)]
pub struct Anglais {
    spacy: Spacy,
    lexique: Lexique,
    repli: Repli,
    vocabulaire: Vocabulaire,
}

impl Anglais {
    pub fn nouveau(spacy: Spacy, lexique: Lexique, repli: Repli, vocabulaire: Vocabulaire) -> Anglais {
        Anglais { spacy, lexique, repli, vocabulaire }
    }

    /// `EnglishG2P.__call__` pour un texte.
    pub fn phonemiser(&mut self, texte: &str, normaliser_le_texte: bool) -> Resultat {
        let texte = if normaliser_le_texte { normaliser(texte) } else { texte.to_string() };
        let (propre, mots, consignes) = preparer(&texte);
        let mut jetons: Vec<Jeton> = self.spacy.analyser(&propre).iter().map(|(t, e, w)| Jeton::nouveau(t, e, w)).collect();
        appliquer_consignes(&mut jetons, &mots, &consignes);
        let (mut utilises, mut ignores) = (Vec::<(String, String)>::new(), Vec::<String>::new());
        let repli = &mut self.repli;
        let mut f = |j: &Jeton| -> Option<String> {
            match repli.dire(&j.texte) {
                Ok((ps, mut ign)) => {
                    ignores.append(&mut ign);
                    if ps.is_empty() {
                        ignores.push(j.texte.clone());
                        return None;
                    }
                    utilises.push((j.texte.clone(), ps.clone()));
                    Some(ps)
                }
                Err(_) => {
                    ignores.push(j.texte.clone());
                    None
                }
            }
        };
        let (brut, finaux) = convertir(&self.lexique, jetons, Some(&mut f));
        ignores.extend(finaux.iter().filter(|t| t.phonemes.is_none()).map(|t| t.texte.clone()));
        let mut vus = std::collections::HashSet::new();
        ignores.retain(|x| vus.insert(x.clone()));
        let phonemes = self.vocabulaire.filtrer(&replier_les_symboles(brut.trim()));
        Resultat { texte, phonemes, repli: utilises, ignores }
    }

    /// `front_end` : le texte en morceaux d'au plus 350 phonèmes.
    pub fn morceaux(&mut self, texte: &str) -> (Vec<String>, Resultat) {
        let tout = self.phonemiser(texte, true);
        if tout.phonemes.chars().count() <= PHONEMES_MAX {
            return (if tout.phonemes.is_empty() { Vec::new() } else { vec![tout.phonemes.clone()] }, tout);
        }
        let (mut morceaux, mut courant) = (Vec::<String>::new(), String::new());
        for phrase in phrases(&tout.texte).iter().filter(|p| !p.trim().is_empty()) {
            for ps in couper_aux_espaces(&self.phonemiser(phrase, false).phonemes) {
                if !courant.is_empty() && courant.chars().count() + 1 + ps.chars().count() > PHONEMES_MAX {
                    morceaux.push(std::mem::replace(&mut courant, ps));
                } else {
                    courant = format!("{courant} {ps}").trim().to_string();
                }
            }
        }
        if !courant.is_empty() {
            morceaux.push(courant);
        }
        (morceaux, tout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charger() -> Option<Anglais> {
        let spacy_dir = std::path::PathBuf::from(std::env::var_os("NEURADESK_SPACY_DIR")?);
        let misaki = std::path::PathBuf::from(std::env::var_os("NEURADESK_MISAKI_DATA")?);
        let modele = std::path::PathBuf::from(std::env::var_os("NEURADESK_KITTEN_DIR")?);
        let lire = |d: &std::path::Path, n: &str| std::fs::read(d.join(n)).unwrap_or_else(|e| panic!("{n} : {e}"));
        let texte = |d: &std::path::Path, n: &str| String::from_utf8(lire(d, n)).expect("UTF-8");
        let spacy = Spacy {
            decoupeur: super::super::kitten_spacy::Decoupeur::charger(&lire(&spacy_dir, "tokenizer"), &lire(&spacy_dir, "lookups.bin")).expect("découpeur"),
            etiqueteur: super::super::kitten_spacy::Etiqueteur::charger(&lire(&spacy_dir, "tok2vec_model"), &lire(&spacy_dir, "tagger_model"), &texte(&spacy_dir, "tagger_cfg")).expect("étiqueteur"),
        };
        let lexique = Lexique::charger(&texte(&misaki, "us_gold.json"), &texte(&misaki, "us_silver.json")).expect("lexique");
        let g2p = modele.join("g2p");
        let repli = Repli::charger(&texte(&g2p, "cmu_misaki_us.json"), &texte(&g2p.join("g2p_bart_en_us"), "config.json"), &lire(&g2p.join("g2p_bart_en_us"), "model.safetensors")).expect("repli");
        let vocab = Vocabulaire::depuis_json(&texte(&modele, "vocab.json")).expect("vocabulaire");
        Some(Anglais::nouveau(spacy, lexique, repli, vocab))
    }

    /// ⭐ Le pipeline anglais complet contre le vrai code Python de `kittenml` (avec CMUdict + BART).
    #[test]
    #[ignore = "demande NEURADESK_SPACY_DIR, NEURADESK_MISAKI_DATA, NEURADESK_KITTEN_DIR (dépôt HF avec g2p/)"]
    fn l_anglais_complet_rend_les_morceaux_de_kittenml() {
        let mut anglais = charger().expect("variables d'environnement");
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_anglais_complet.json")).unwrap();
        let cas = refs["cas"].as_array().unwrap();
        let mut faux = Vec::new();
        for c in cas {
            let texte = c["texte"].as_str().unwrap();
            let attendu: Vec<String> = c["morceaux"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect();
            let (obtenu, r) = anglais.morceaux(texte);
            let attendu_repli: Vec<(String, String)> = c["repli"].as_array().unwrap().iter().map(|m| (m[0].as_str().unwrap().into(), m[1].as_str().unwrap().into())).collect();
            if obtenu != attendu || r.repli != attendu_repli {
                faux.push(format!("{texte:?}\n   obtenu : {obtenu:?} {:?}\n   attendu: {attendu:?} {attendu_repli:?}", r.repli));
            }
        }
        eprintln!("{} cas faux sur {}", faux.len(), cas.len());
        assert!(faux.is_empty(), "{} cas faux sur {} :\n{}", faux.len(), cas.len(), faux.iter().take(6).cloned().collect::<Vec<_>>().join("\n"));
    }
}
