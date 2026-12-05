//! ⭐ **LA LANGUE D'UN TEXTE À LIRE** — DEMANDE (2026-12-03) : « changer de voix suivant la langue
//! du texte ». On détecte parmi les SEULES langues du catalogue (liste blanche `whatlang`) : une
//! détection libre confond volontiers le français avec l'occitan ou le latin, qu'aucune voix ne lit.
//!
//! ⛔ **Un texte COURT ne dit pas sa langue** (« OK », « 12:30 », un prénom) : en dessous de
//! `MIN_CARACTERES_LETTRES` lettres, ou si le détecteur n'est pas fiable, on rend `None` et
//! l'appelant garde la langue du dernier texte lu (puis celle de l'interface). Se tromper de voix
//! sur un mot est pire que garder la précédente.

use whatlang::{Detector, Lang};

/// En dessous, la détection est du hasard.
pub const MIN_CARACTERES_LETTRES: usize = 12;

/// Un texte d'au moins autant de lettres est « long » pour la détection.
const LETTRES_TEXTE_LONG: usize = 30;
const CONFIANCE_TEXTE_LONG: f64 = 0.1;

const LANGUES: [(Lang, &str); 11] = [
    (Lang::Fra, "fr"),
    (Lang::Eng, "en"),
    (Lang::Spa, "es"),
    (Lang::Deu, "de"),
    (Lang::Ita, "it"),
    (Lang::Por, "pt"),
    (Lang::Nld, "nl"),
    (Lang::Rus, "ru"),
    (Lang::Ara, "ar"),
    (Lang::Cmn, "zh"),
    (Lang::Hin, "hi"),
];

fn nombre_de_lettres(texte: &str) -> usize {
    texte.chars().filter(|c| c.is_alphabetic()).count()
}

/// Le code de langue du catalogue (`fr`, `en`…), ou `None` si le texte est trop court ou la
/// détection peu sûre.
pub fn detecter(texte: &str) -> Option<&'static str> {
    // Le chinois s'écrit sans espaces et avec peu de caractères : seuil réduit pour lui.
    let lettres = nombre_de_lettres(texte);
    if lettres == 0 {
        return None;
    }
    let detecteur = Detector::with_allowlist(LANGUES.iter().map(|(l, _)| *l).collect());
    let info = detecteur.detect(texte)?;
    let seuil = if info.lang() == Lang::Cmn { 4 } else { MIN_CARACTERES_LETTRES };
    // Les langues voisines (espagnol/portugais/italien) donnent une confiance basse même quand
    // le verdict est juste (mesuré : espagnol 0,47, italien 0,13) : un texte LONG se contente d'une confiance
    // moyenne, un texte court exige la fiabilité de `whatlang`.
    let assez_sur = info.is_reliable() || (lettres >= LETTRES_TEXTE_LONG && info.confidence() >= CONFIANCE_TEXTE_LONG);
    if lettres < seuil || !assez_sur {
        return None;
    }
    LANGUES.iter().find(|(l, _)| *l == info.lang()).map(|(_, code)| *code)
}

/// La langue À UTILISER : la détectée, sinon la précédente, sinon celle de l'interface (`defaut`).
pub fn langue_effective(texte: &str, precedente: Option<&str>, defaut: &str) -> String {
    detecter(texte).or(precedente).unwrap_or(defaut).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_chaque_langue_du_catalogue() {
        let cas = [
            ("fr", "Bonjour, je voudrais réserver une table pour deux personnes ce soir."),
            ("en", "Hello, I would like to book a table for two people tonight."),
            ("es", "Hola, quisiera reservar una mesa para dos personas esta noche."),
            ("de", "Guten Tag, ich möchte für heute Abend einen Tisch für zwei Personen reservieren."),
            ("it", "Buongiorno, vorrei prenotare un tavolo per due persone questa sera."),
            ("pt", "Bom dia, gostaria de reservar uma mesa para duas pessoas esta noite."),
            ("nl", "Goedemiddag, ik wil graag een tafel reserveren voor twee personen vanavond."),
            ("ru", "Здравствуйте, я хотел бы забронировать столик на двоих на сегодня вечером."),
            ("ar", "مرحبا، أود أن أحجز طاولة لشخصين هذا المساء من فضلك."),
            ("zh", "你好，我想预订今晚两个人的餐桌。"),
        ];
        for (attendu, texte) in cas {
            assert_eq!(detecter(texte), Some(attendu), "{texte}");
        }
    }

    #[test]
    fn un_texte_court_ou_sans_lettres_ne_dit_rien() {
        for texte in ["", "OK", "12:30", "👍👍", "Paul", "  
"] {
            assert_eq!(detecter(texte), None, "{texte:?}");
        }
    }

    #[test]
    fn la_langue_precedente_sert_quand_le_texte_est_muet() {
        assert_eq!(langue_effective("OK", Some("de"), "fr"), "de");
        assert_eq!(langue_effective("OK", None, "fr"), "fr");
    }

    #[test]
    fn un_texte_clair_l_emporte_sur_la_langue_precedente() {
        let texte = "Hello, I would like to book a table for two people tonight.";
        assert_eq!(langue_effective(texte, Some("fr"), "fr"), "en");
    }
}
