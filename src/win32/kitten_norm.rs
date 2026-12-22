//! La normalisation du texte anglais de Kitten (`tts_norm.normalize`) : développe dates, heures,
//! sommes, unités, fractions, abréviations et nombres en mots avant la phonétisation. Port de
//! `kittenml/kittentts2_tiny/frontend/tts_norm.py` (Apache-2.0), règle par règle et DANS LE MÊME
//! ORDRE — l'ordre compte (une date doit passer avant le nombre générique).
//! Les tests rejouent `references_anglais.json` (sortie du code Python).

use std::sync::OnceLock;

use fancy_regex::{Captures, Regex};
use unicode_normalization::UnicodeNormalization;

use super::kitten_nombres as nombres;

const MOIS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const UNITES: &[(&str, &str)] = &[
    ("km", "kilometres"), ("mi", "miles"), ("cm", "centimetres"), ("mm", "millimetres"), ("kg", "kilograms"), ("lb", "pounds"),
    ("lbs", "pounds"), ("oz", "ounces"), ("ml", "millilitres"), ("l", "litres"), ("ft", "feet"), ("in", "inches"), ("hr", "hours"),
    ("hrs", "hours"), ("min", "minutes"), ("mins", "minutes"), ("sec", "seconds"), ("secs", "seconds"), ("ms", "milliseconds"),
    ("gb", "gigabytes"), ("mb", "megabytes"), ("kb", "kilobytes"), ("tb", "terabytes"), ("hz", "hertz"), ("khz", "kilohertz"),
    ("mhz", "megahertz"), ("ghz", "gigahertz"), ("kw", "kilowatts"), ("mph", "miles per hour"), ("kph", "kilometres per hour"),
];
const MAGNITUDES: &[(&str, &str)] = &[("k", "thousand"), ("m", "million"), ("b", "billion"), ("t", "trillion")];
const FRACTIONS: &[((u128, u128), &str)] = &[((1, 2), "a half"), ((1, 3), "a third"), ((2, 3), "two thirds"), ((1, 4), "a quarter"), ((3, 4), "three quarters"), ((1, 8), "an eighth")];
const ABREVIATIONS: &[(&str, &str)] = &[
    ("mr", "Mister"), ("mrs", "Missus"), ("ms", "Miss"), ("dr", "Doctor"), ("prof", "Professor"), ("rev", "Reverend"),
    ("hon", "Honourable"), ("ext", "extension"), ("approx", "approximately"), ("vs", "versus"), ("est", "estimated"),
    ("dept", "department"), ("univ", "university"), ("fig", "figure"), ("eq", "equation"), ("ref", "reference"), ("vol", "volume"),
    ("incl", "including"), ("excl", "excluding"), ("min", "minimum"), ("max", "maximum"), ("avg", "average"), ("mt", "mount"),
    ("ft", "fort"), ("appt", "appointment"), ("pp", "pages"), ("jr", "Junior"), ("sr", "Senior"), ("inc", "Incorporated"),
    ("ltd", "Limited"), ("corp", "Corporation"), ("mins", "minutes"), ("hrs", "hours"), ("wks", "weeks"), ("yrs", "years"),
];
const JOURS_ET_MOIS_ABREGES: &[(&str, &str)] = &[
    ("Mon", "Monday"), ("Tue", "Tuesday"), ("Tues", "Tuesday"), ("Wed", "Wednesday"), ("Weds", "Wednesday"), ("Thu", "Thursday"),
    ("Thur", "Thursday"), ("Thurs", "Thursday"), ("Fri", "Friday"), ("Sat", "Saturday"), ("Sun", "Sunday"),
    ("Jan", "January"), ("Feb", "February"), ("Mar", "March"), ("Apr", "April"), ("Jun", "June"), ("Jul", "July"), ("Aug", "August"),
    ("Sep", "September"), ("Sept", "September"), ("Oct", "October"),
];
const MOIS_ABREGES_SUITE: &[(&str, &str)] = &[("Nov", "November"), ("Dec", "December")];
const SYMBOLES: &[(&str, &str)] = &[
    ("%", " percent "), ("&", " and "), ("@", " at "), ("+", " plus "), ("=", " equals "), ("×", " times "), ("÷", " divided by "),
    ("<", " less than "), (">", " greater than "), ("~", " about "), ("°", " degrees "), ("€", " euros "), ("£", " pounds "),
    ("¥", " yen "), ("©", " copyright "), ("™", " trademark "), ("§", " section "),
];
const ROMAINS: &[(&str, u128)] = &[("i", 1), ("ii", 2), ("iii", 3), ("iv", 4), ("v", 5), ("vi", 6), ("vii", 7), ("viii", 8), ("ix", 9), ("x", 10), ("xi", 11), ("xii", 12)];
const CONTEXTE_ROMAIN: &str = "(?:chapter|section|part|volume|book|act|phase|appendix|world war|type|class|figure|table|step|stage)";

/// Un motif compilé une seule fois.
macro_rules! motif {
    ($p:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new($p).expect("motif de tts_norm"))
    }};
}

/// `re.sub` avec une fonction : les erreurs d'exécution du motif arrêtent le remplacement (le reste
/// du texte est gardé tel quel) au lieu de faire paniquer.
fn sub(re: &Regex, s: &str, mut f: impl FnMut(&Captures<str>) -> String) -> String {
    let (mut sortie, mut fin) = (String::with_capacity(s.len()), 0);
    for c in re.captures_iter(s) {
        let Ok(c) = c else { break };
        let Some(m) = c.get(0) else { break };
        sortie.push_str(&s[fin..m.start()]);
        sortie.push_str(&f(&c));
        fin = m.end();
    }
    sortie.push_str(&s[fin..]);
    sortie
}

fn sub_fixe(re: &Regex, s: &str, remplacement: &str) -> String {
    sub(re, s, |_| remplacement.to_string())
}

fn groupe<'a>(c: &'a Captures<str>, n: usize) -> &'a str {
    c.get(n).map_or("", |m| m.as_str())
}

fn entier(s: &str) -> Option<u128> {
    s.parse().ok()
}

/// `_card` : le nombre en lettres, ou ses chiffres si la bibliothèque échoue.
fn card(n: u128) -> String {
    nombres::cardinal(n).unwrap_or_else(|| n.to_string())
}

fn card_texte(s: &str) -> String {
    entier(s).map_or_else(|| s.to_string(), card)
}

fn ordinal_de(n: u128) -> String {
    nombres::ordinal(n).unwrap_or_else(|| n.to_string())
}

/// `_year`.
fn annee(y: u128) -> String {
    if (1100..=2099).contains(&y) {
        if let Some(a) = nombres::annee(y) {
            return a;
        }
    }
    card(y)
}

fn dates(s: &str) -> String {
    let s = sub(motif!(r"\b(\d{4})-(\d{1,2})-(\d{1,2})\b"), s, |c| {
        let (Some(y), Some(mo), Some(d)) = (entier(groupe(c, 1)), entier(groupe(c, 2)), entier(groupe(c, 3))) else { return groupe(c, 0).to_string() };
        if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
            return groupe(c, 0).to_string();
        }
        format!("{} {}, {}", MOIS[mo as usize - 1], ordinal_de(d), annee(y))
    });
    let s = sub(motif!(r"\b(\d{1,2})/(\d{1,2})/(\d{2,4})\b"), &s, |c| {
        let (Some(a), Some(b), Some(mut y)) = (entier(groupe(c, 1)), entier(groupe(c, 2)), entier(groupe(c, 3))) else { return groupe(c, 0).to_string() };
        if !(1..=12).contains(&a) || !(1..=31).contains(&b) {
            return groupe(c, 0).to_string();
        }
        if y < 100 {
            y += if y < 50 { 2000 } else { 1900 };
        }
        format!("{} {}, {}", MOIS[a as usize - 1], ordinal_de(b), annee(y))
    });
    sub(motif!(r"(?i)\b(January|February|March|April|May|June|July|August|September|October|November|December)\s+(\d{1,2}),?\s+(\d{4})\b"), &s, |c| {
        match (entier(groupe(c, 2)), entier(groupe(c, 3))) {
            (Some(j), Some(a)) => format!("{} {}, {}", groupe(c, 1), ordinal_de(j), annee(a)),
            _ => groupe(c, 0).to_string(),
        }
    })
}

/// `_keep_final_dot` : le point final avalé par « pm. » revient s'il terminait la phrase.
fn garder_le_point_final(s: &str, c: &Captures<str>, sortie: String) -> String {
    let m = c.get(0).expect("groupe 0");
    if !m.as_str().ends_with('.') {
        return sortie;
    }
    let reste = &s[m.end()..];
    let tronque = reste.trim();
    if tronque.is_empty() || (reste.chars().next().is_some_and(char::is_whitespace) && tronque.chars().next().is_some_and(char::is_uppercase)) {
        return format!("{sortie}.");
    }
    sortie
}

fn heures(s: &str) -> String {
    sub(motif!(r"(?i)\b(\d{1,2}):(\d{2})(?:\s*([ap]\.?m\.?))?"), s, |c| {
        let (Some(mut h), Some(mi)) = (entier(groupe(c, 1)), entier(groupe(c, 2))) else { return groupe(c, 0).to_string() };
        let ampm = groupe(c, 3).to_lowercase();
        if h > 23 || mi > 59 {
            return groupe(c, 0).to_string();
        }
        let mut suffixe = "";
        if !ampm.is_empty() {
            suffixe = if ampm.starts_with('a') { " AM" } else { " PM" };
        } else if h == 0 {
            h = 12;
            suffixe = " AM";
        }
        let heure = if h <= 12 || suffixe.is_empty() { h } else { h - 12 };
        let dit = if mi == 0 {
            if suffixe.is_empty() { format!("{} o'clock", card(h)) } else { card(heure) }
        } else if mi < 10 {
            format!("{} oh {}", card(heure), card(mi))
        } else {
            format!("{} {}", card(heure), card(mi))
        };
        garder_le_point_final(s, c, format!("{dit}{suffixe}"))
    })
}

fn heures_rondes(s: &str) -> String {
    sub(motif!(r"(?i)\b(\d{1,2})\s*([ap])\.?m\.?(?![a-z])"), s, |c| {
        let Some(h) = entier(groupe(c, 1)).filter(|h| (1..=12).contains(h)) else { return groupe(c, 0).to_string() };
        garder_le_point_final(s, c, format!("{} {}", card(h), if groupe(c, 2).to_lowercase().starts_with('a') { "AM" } else { "PM" }))
    })
}

fn telephones(s: &str) -> String {
    sub(motif!(r"\b(?:\+?1[-.\s]?)?(?:\(\d{3}\)|\d{3})[-.\s]\d{3}[-.\s]?\d{0,4}\b"), s, |c| {
        let chiffres: Vec<char> = groupe(c, 0).chars().filter(char::is_ascii_digit).collect();
        if !(7..=11).contains(&chiffres.len()) {
            return groupe(c, 0).to_string();
        }
        let n = chiffres.len();
        let mut groupes: Vec<String> = Vec::new();
        let mut i = 0;
        if n == 11 && chiffres[0] == '1' {
            groupes.push("one".into());
            i = 1;
        }
        for (a, b) in [(i, i + 3), (i + 3, i + 6), (i + 6, n)] {
            if a < n {
                groupes.push(chiffres[a..b.min(n)].iter().map(|c| card(u128::from(c.to_digit(10).unwrap_or(0)))).collect::<Vec<_>>().join(" "));
            }
        }
        groupes.into_iter().filter(|g| !g.is_empty()).collect::<Vec<_>>().join(", ")
    })
}

fn chiffres_apres_la_virgule(partie: &str) -> String {
    partie.chars().map(|d| card(u128::from(d.to_digit(10).unwrap_or(0)))).collect::<Vec<_>>().join(" ")
}

fn sommes(s: &str) -> String {
    sub(motif!(r"\$\s?(\d[\d,]*(?:\.\d+)?)(?:\s?([KkMmBbTt])\b)?"), s, |c| {
        let montant = groupe(c, 1).replace(',', "");
        let suffixe = groupe(c, 2).to_lowercase();
        let pluriel = |n: u128| if n == 1 { "" } else { "s" };
        if !suffixe.is_empty() {
            let (entiere, decimale) = montant.split_once('.').map_or((montant.as_str(), ""), |(a, b)| (a, b));
            let n = entier(entiere).unwrap_or(0);
            let nul = decimale.chars().all(|c| c == '0');
            let tout = if montant.contains('.') && !nul { format!("{} point {}", card(n), chiffres_apres_la_virgule(decimale)) } else { card(n) };
            let mag = MAGNITUDES.iter().find(|(k, _)| *k == suffixe).map_or("", |(_, v)| v);
            return format!("{tout} {mag} dollars");
        }
        if let Some((d, cts)) = montant.split_once('.') {
            let cts: String = format!("{cts}00").chars().take(2).collect();
            let (d, cts) = (entier(d).unwrap_or(0), entier(&cts).unwrap_or(0));
            let dollars = format!("{} dollar{}", card(d), pluriel(d));
            if cts != 0 {
                return format!("{dollars} and {} cent{}", card(cts), pluriel(cts));
            }
            return dollars;
        }
        let n = entier(&montant).unwrap_or(0);
        format!("{} dollar{}", card(n), pluriel(n))
    })
}

/// `_decimal`.
fn decimal(tok: &str) -> String {
    let tok = tok.replace(',', "");
    if !tok.chars().any(|c| c.is_ascii_digit()) {
        return tok;
    }
    match tok.split_once('.') {
        Some((a, b)) => format!("{} point {}", card(if a.is_empty() { 0 } else { entier(a).unwrap_or(0) }), chiffres_apres_la_virgule(b)),
        None => card_texte(&tok),
    }
}

fn magnitudes(s: &str) -> String {
    sub(motif!(r"\b(\d[\d,]*(?:\.\d+)?)\s*([KMBT])\b"), s, |c| {
        let mag = MAGNITUDES.iter().find(|(k, _)| *k == groupe(c, 2).to_lowercase()).map_or("", |(_, v)| v);
        format!("{} {mag}", decimal(groupe(c, 1)))
    })
}

fn fractions(s: &str) -> String {
    sub(motif!(r"\b(\d{1,3})/(\d{1,3})\b"), s, |c| {
        let (Some(a), Some(b)) = (entier(groupe(c, 1)), entier(groupe(c, 2))) else { return groupe(c, 0).to_string() };
        if let Some((_, mots)) = FRACTIONS.iter().find(|(k, _)| *k == (a, b)) {
            return (*mots).to_string();
        }
        if b == 0 {
            return groupe(c, 0).to_string();
        }
        format!("{} {}{}", card(a), ordinal_de(b), if a != 1 { "s" } else { "" })
    })
}

fn versions(s: &str) -> String {
    sub(motif!(r"\b(\d+)\.(\d+)\.(\d+)\b"), s, |c| (1..=3).map(|i| card_texte(groupe(c, i))).collect::<Vec<_>>().join(" point "))
}

fn motif_des_unites() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let mut noms: Vec<&str> = UNITES.iter().map(|(k, _)| *k).collect();
        noms.sort_by_key(|k| std::cmp::Reverse(k.len()));
        Regex::new(&format!(r"(?i)\b(\d[\d,]*(?:\.\d+)?)\s?({})\b", noms.join("|"))).expect("motif des unités")
    })
}

fn unites(s: &str) -> String {
    let s = sub(motif_des_unites(), s, |c| {
        let n = groupe(c, 1);
        let mut mot = UNITES.iter().find(|(k, _)| *k == groupe(c, 2).to_lowercase()).map_or("", |(_, v)| v);
        if matches!(n.replace(',', "").as_str(), "1" | "1.0") && mot.ends_with('s') {
            mot = mot.trim_end_matches('s');
        }
        format!("{} {mot}", decimal(n))
    });
    sub(motif!(r"([-−]?[\d.]+)\s?°\s?([CF])\b"), &s, |c| {
        let brut = groupe(c, 1);
        let negatif = brut.starts_with(['-', '−']);
        let valeur = decimal(&if negatif { brut.chars().skip(1).collect::<String>() } else { brut.to_string() });
        let echelle = if groupe(c, 2).to_uppercase() == "C" { "Celsius" } else { "Fahrenheit" };
        format!("{}{valeur} degrees {echelle}", if negatif { "minus " } else { "" })
    })
}

fn remplacer_mot_abrege(s: &str, cle: &str, valeur: &str, insensible: bool) -> String {
    let motif = format!(r"{}\b{}\.", if insensible { "(?i)" } else { "" }, fancy_regex::escape(cle));
    match Regex::new(&motif) {
        Ok(re) => sub_fixe(&re, s, valeur),
        Err(_) => s.to_string(),
    }
}

fn abreviations(s: &str) -> String {
    let s = sub_fixe(motif!(r"\bSt\.\s+(?=[A-Z])"), s, "Saint ");
    let s = sub_fixe(motif!(r"\bSt\.(?=\s*$)"), &s, "Street.");
    let s = sub_fixe(motif!(r#"\bSt\.(?=\s*["'\)])"#), &s, "Street.");
    let s = sub_fixe(motif!(r"\bSt\.(?!\s+[A-Z])"), &s, "Street");
    let s = sub_fixe(motif!(r"\bAve\."), &s, "Avenue");
    let s = sub_fixe(motif!(r"\bRd\."), &s, "Road");
    let s = sub_fixe(motif!(r"\bBlvd\."), &s, "Boulevard");
    let s = sub_fixe(motif!(r"\bNo\.\s*(?=\d)"), &s, "number ");
    let mut s = sub_fixe(motif!(r"\bNos\.\s*(?=\d)"), &s, "numbers ");
    for (k, v) in JOURS_ET_MOIS_ABREGES.iter().chain(MOIS_ABREGES_SUITE.iter()) {
        s = remplacer_mot_abrege(&s, k, v, false);
    }
    for (k, v) in ABREVIATIONS.iter() {
        s = remplacer_mot_abrege(&s, k, v, true);
    }
    s
}

fn chiffres_romains(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(&format!(r"(?i)\b({CONTEXTE_ROMAIN})\s+([IVX]{{1,4}})\b")).expect("motif des chiffres romains"));
    sub(re, s, |c| match ROMAINS.iter().find(|(k, _)| *k == groupe(c, 2).to_lowercase()) {
        Some((_, n)) => format!("{} {}", groupe(c, 1), card(*n)),
        None => groupe(c, 0).to_string(),
    })
}

fn ordinaux(s: &str) -> String {
    sub(motif!(r"(?i)\b(\d+)(?:st|nd|rd|th)\b"), s, |c| entier(groupe(c, 1)).map_or_else(|| groupe(c, 0).to_string(), ordinal_de))
}

fn intervalles(s: &str) -> String {
    sub(motif!(r"\b(\d+)\s?[-–—]\s?(\d+)\b"), s, |c| format!("{} to {}", card_texte(groupe(c, 1)), card_texte(groupe(c, 2))))
}

fn nombres_restants(s: &str) -> String {
    let s = sub(motif!(r"(?<![\w.])[-−](\d)"), s, |c| format!("minus {}", groupe(c, 1)));
    sub(motif!(r"\b\d[\d,]*(?:\.\d+)?\b"), &s, |c| {
        let tok = groupe(c, 0);
        if !tok.contains(',') && tok.len() == 4 && tok.chars().all(|c| c.is_ascii_digit()) {
            if let Some(y) = entier(tok).filter(|y| (1100..=2099).contains(y)) {
                return annee(y);
            }
        }
        decimal(tok)
    })
}

/// `normalize` : le texte développé, prêt pour la phonétisation.
pub fn normaliser(texte: &str) -> String {
    let s: String = texte.nfkc().collect();
    let s = s.replace('’', "'").replace('‘', "'").replace('“', "\"").replace('”', "\"").replace('—', " - ").replace('–', "-").replace('…', "...");
    let s = sub_fixe(motif!(r"https?://\S+|www\.\S+"), &s, " link ");
    let s = sub_fixe(motif!(r"\b[\w.+-]+@[\w-]+\.[\w.]+\b"), &s, " email address ");
    let s = sub_fixe(motif!(r"(?i)\be\.\s?g\."), &s, "for example,");
    let s = sub_fixe(motif!(r"(?i)\bi\.\s?e\."), &s, "that is,");
    let s = sub_fixe(motif!(r"(?i)\betc\."), &s, "etcetera");
    let s = sub_fixe(motif!(r"(?i)\bvs\.?\b"), &s, "versus");
    let s = dates(&s);
    let s = heures(&s);
    let s = heures_rondes(&s);
    let s = telephones(&s);
    let s = sommes(&s);
    let s = versions(&s);
    let s = fractions(&s);
    let s = magnitudes(&s);
    let s = unites(&s);
    let s = abreviations(&s);
    let s = chiffres_romains(&s);
    let s = ordinaux(&s);
    let mut s = intervalles(&s);
    for (k, v) in SYMBOLES {
        s = s.replace(*k, v);
    }
    let s = nombres_restants(&s).replace(':', ",");
    let s = sub_fixe(motif!(r"[_*`^|\\/\[\]{}<>]"), &s, " ");
    let s = sub(motif!(r"\s+([.,!?;])"), &s, |c| groupe(c, 1).to_string());
    let s = sub(motif!(r#"([.,!?;])(?=[^\s"',.!?;])"#), &s, |c| format!("{} ", groupe(c, 1)));
    sub_fixe(motif!(r"\s{2,}"), &s, " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_normalisation_est_celle_du_code_python_sur_les_cas_de_reference() {
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_anglais.json")).unwrap();
        let mut faux = Vec::new();
        let (cas, phrases) = (refs["normalisations"].as_array().unwrap(), refs["phrases"].as_array().unwrap());
        for p in cas.iter().chain(phrases.iter()) {
            let (t, attendu) = (p["texte"].as_str().unwrap(), p["norme"].as_str().unwrap());
            let obtenu = normaliser(t);
            if obtenu != attendu {
                faux.push(format!("{t}\n   obtenu : {obtenu}\n   attendu: {attendu}"));
            }
        }
        assert!(cas.len() > 20 && phrases.len() > 600);
        assert!(faux.is_empty(), "{} textes faux :\n{}", faux.len(), faux.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn un_texte_sans_rien_a_developper_reste_tel_quel() {
        assert_eq!(normaliser("Hello, world!"), "Hello, world!");
        assert_eq!(normaliser("   "), "");
    }
}
