//! **L'AJOUT RAPIDE D'UN ÉVÉNEMENT** — « Dentiste demain 15h » → un titre, un
//! jour, une heure.
//!
//! Idée et structure reprises de `fursonek/smooth` (GPL-3.0),
//! `crates/core/src/quickadd.rs`, réécrites pour le français.

use crate::win32::agenda_partage::{jours_depuis_epoque, Date};

#[derive(Clone, Debug, PartialEq)]
pub struct Saisie {
    pub titre: String,
    pub jour: Date,
    /// Minutes après minuit. `None` : toute la journée.
    pub heure: Option<u32>,
}

const JOURS: [[&str; 2]; 7] = [
    ["lundi", "monday"],
    ["mardi", "tuesday"],
    ["mercredi", "wednesday"],
    ["jeudi", "thursday"],
    ["vendredi", "friday"],
    ["samedi", "saturday"],
    ["dimanche", "sunday"],
];

const MOIS: [&[&str]; 12] = [
    &["janvier"], &["février", "fevrier"], &["mars"], &["avril"], &["mai"], &["juin"], &["juillet"],
    &["août", "aout"], &["septembre"], &["octobre"], &["novembre"], &["décembre", "decembre"],
];

/// Les mots de liaison qui précèdent une date ou une heure et partent avec elle.
const LIAISONS: [&str; 5] = ["à", "le", "at", "on", "@"];

/// `15h`, `15h30`, `15:30`, `3pm`.
fn heure(mot: &str) -> Option<u32> {
    let (corps, apres_midi) = match (mot.strip_suffix("pm"), mot.strip_suffix("am")) {
        (Some(c), _) => (c, Some(true)),
        (_, Some(c)) => (c, Some(false)),
        _ => (mot, None),
    };
    let (h, m) = match corps.split_once(['h', ':']) {
        Some((h, "")) if corps.ends_with('h') => (h.parse::<u32>().ok()?, 0),
        Some((h, m)) if m.len() == 2 => (h.parse().ok()?, m.parse::<u32>().ok()?),
        None if apres_midi.is_some() => (corps.parse().ok()?, 0),
        _ => return None,
    };
    let h = match apres_midi {
        Some(pm) if (1..=12).contains(&h) => h % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Lundi = 0.
fn jour_de_semaine(d: Date) -> usize {
    (jours_depuis_epoque(d) + 3).rem_euclid(7) as usize
}

fn mois(mot: &str) -> Option<u32> {
    MOIS.iter().position(|noms| noms.contains(&mot)).map(|i| i as u32 + 1)
}

/// La date de ce jour et de ce mois, cette année, ou la suivante si elle est passée.
fn prochaine(jour: u32, mois: u32, an: Option<i32>, auj: Date) -> Option<Date> {
    let lire = |an: i32| Date::lire(&format!("{an:04}-{mois:02}-{jour:02}"));
    match an {
        Some(an) => lire(an),
        None => lire(auj.an).filter(|d| *d >= auj).or_else(|| lire(auj.an + 1)),
    }
}

/// `12/03` ou `12/03/2027`.
fn date_chiffree(mot: &str, auj: Date) -> Option<Date> {
    let mut parts = mot.split('/');
    let jour = parts.next()?.parse().ok()?;
    let mois = parts.next()?.parse().ok()?;
    let an = match parts.next() {
        Some(a) if a.len() == 4 => Some(a.parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    parts.next().is_none().then(|| prochaine(jour, mois, an, auj))?
}

pub fn analyser(texte: &str, auj: Date) -> Option<Saisie> {
    let mots: Vec<&str> = texte.split_whitespace().collect();
    let bas: Vec<String> = mots.iter().map(|m| m.trim_matches([',', ';', '.']).to_lowercase()).collect();
    let mut titre: Vec<&str> = Vec::new();
    let (mut jour, mut quand) = (None, None);
    let mut i = 0;
    while i < mots.len() {
        let mot = bas[i].as_str();
        let suivant = bas.get(i + 1).map(String::as_str);
        let mut pris = 0;
        if quand.is_none() {
            // « 15 h », « 15 h 30 », « 3 pm » : l'unité est détachée.
            if matches!(suivant, Some("h" | "pm" | "am")) {
                let minutes = bas.get(i + 2).filter(|m| suivant == Some("h") && m.len() == 2 && m.parse::<u32>().is_ok());
                let colle = format!("{mot}{}{}", suivant.unwrap_or(""), minutes.map_or("", |m| m.as_str()));
                if let Some(h) = heure(&colle) {
                    quand = Some(h);
                    pris = 2 + usize::from(minutes.is_some());
                }
            }
            if pris == 0 {
                if let Some(h) = heure(mot) {
                    quand = Some(h);
                    pris = 1;
                }
            }
        }
        if pris == 0 && jour.is_none() {
            let dans = |n| Some((auj.plus_jours(n), 1));
            let trouve = match mot {
                "aujourd'hui" | "aujourd’hui" | "today" => dans(0),
                "demain" | "tomorrow" => dans(1),
                "après-demain" | "apres-demain" => dans(2),
                _ => JOURS
                    .iter()
                    .position(|noms| noms.contains(&mot))
                    .map(|voulu| {
                        let ecart = (voulu as i64 - jour_de_semaine(auj) as i64).rem_euclid(7);
                        let prochain = usize::from(suivant == Some("prochain"));
                        (auj.plus_jours(if ecart == 0 { 7 } else { ecart }), 1 + prochain)
                    })
                    .or_else(|| date_chiffree(mot, auj).map(|d| (d, 1)))
                    .or_else(|| {
                        // « 12 mars », « 1er mai ».
                        let numero = mot.trim_end_matches("er").parse().ok()?;
                        prochaine(numero, mois(suivant?)?, None, auj).map(|d| (d, 2))
                    }),
            };
            if let Some((d, n)) = trouve {
                jour = Some(d);
                pris = n;
            }
        }
        if pris == 0 {
            titre.push(mots[i]);
            i += 1;
        } else {
            if titre.last().is_some_and(|m| LIAISONS.contains(&m.to_lowercase().as_str())) {
                titre.pop();
            }
            i += pris;
        }
    }
    let titre = titre.join(" ").trim_matches([',', ' ']).to_string();
    (!titre.is_empty()).then_some(Saisie { titre, jour: jour.unwrap_or(auj), heure: quand })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(an: i32, mois: u32, jour: u32) -> Date {
        Date { an, mois, jour }
    }

    #[test]
    fn comprend_le_francais_et_l_anglais() {
        // Le 26 décembre 2026 est un samedi.
        let auj = d(2026, 12, 26);
        for (texte, titre, jour, heure) in [
            ("Dentiste demain 15h", "Dentiste", d(2026, 12, 27), Some(900)),
            ("Dentiste demain à 15h30", "Dentiste", d(2026, 12, 27), Some(930)),
            ("Appeler Zoé après-demain", "Appeler Zoé", d(2026, 12, 28), None),
            ("Réunion lundi prochain 9 h 05", "Réunion", d(2026, 12, 28), Some(545)),
            ("Courses samedi", "Courses", d(2027, 1, 2), None),
            ("Impôts le 12 mars", "Impôts", d(2027, 3, 12), None),
            ("Fête 31/12 22:00", "Fête", d(2026, 12, 31), Some(1320)),
            ("Lunch friday at 1pm", "Lunch", d(2027, 1, 1), Some(780)),
            ("Ranger le garage", "Ranger le garage", auj, None),
        ] {
            assert_eq!(analyser(texte, auj), Some(Saisie { titre: titre.into(), jour, heure }), "{texte}");
        }
    }

    #[test]
    fn ne_prend_pas_un_nombre_pour_une_date() {
        let auj = d(2026, 12, 26);
        let s = analyser("Acheter 3 ampoules 25h 31/02", auj).expect("un titre");
        assert_eq!((s.titre.as_str(), s.jour, s.heure), ("Acheter 3 ampoules 25h 31/02", auj, None));
        assert_eq!(analyser("demain 15h", auj), None, "sans titre, rien à créer");
    }
}
