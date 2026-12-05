//! Les nombres en toutes lettres (anglais), port de `num2words` (lang_EN, algorithme de
//! `base.py`) tel que misaki l'appelle : cardinal, ordinal, année, décimal.
//!
//! On reprend l'algorithme d'origine (`splitnum` / `clean` / `merge`) plutôt qu'une version
//! « logique » : `num2words` a ses particularités (« one million, two hundred thirty-four
//! thousand… » sans « and » après un million) que misaki, donc Kitten, entend telles quelles.
//! Les tests rejouent `references_anglais.json`, produit par la vraie bibliothèque.
//! Limite : `u128` (jusqu'à 10³⁸) ; au-delà, `None` — le mot restera non dit.

const MOTS_BAS: [&str; 21] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty",
];
const MOTS_DIZAINES: [(u128, &str); 7] = [
    (90, "ninety"),
    (80, "eighty"),
    (70, "seventy"),
    (60, "sixty"),
    (50, "fifty"),
    (40, "forty"),
    (30, "thirty"),
];
/// `-illion` : 10⁶ à 10³⁶ (m, b, tr, quadr, quint, sext, sept, oct, non, dec, undec).
const MOTS_ILLIONS: [&str; 11] = ["m", "b", "tr", "quadr", "quint", "sext", "sept", "oct", "non", "dec", "undec"];
const ORDINAUX: [(&str, &str); 12] = [
    ("one", "first"),
    ("two", "second"),
    ("three", "third"),
    ("four", "fourth"),
    ("five", "fifth"),
    ("six", "sixth"),
    ("seven", "seventh"),
    ("eight", "eighth"),
    ("nine", "ninth"),
    ("ten", "tenth"),
    ("eleven", "eleventh"),
    ("twelve", "twelfth"),
];
const PLAFOND: u128 = 100_000_000_000_000_000_000_000_000_000_000_000_000; // 10³⁸

/// Les « cartes » de num2words, par valeur décroissante.
fn cartes() -> Vec<(u128, String)> {
    let mut c: Vec<(u128, String)> = Vec::new();
    for (i, m) in MOTS_ILLIONS.iter().enumerate().rev() {
        c.push((10u128.pow(6 + 3 * i as u32), format!("{m}illion")));
    }
    c.push((1000, "thousand".into()));
    c.push((100, "hundred".into()));
    c.extend(MOTS_DIZAINES.iter().map(|(n, m)| (*n, (*m).to_string())));
    for n in (0..=20u128).rev() {
        c.push((n, MOTS_BAS[n as usize].to_string()));
    }
    c
}

enum Noeud {
    Paire(String, u128),
    Liste(Vec<Noeud>),
}

fn separer(valeur: u128, cartes: &[(u128, String)]) -> Vec<Noeud> {
    for (elem, mot) in cartes {
        if *elem > valeur {
            continue;
        }
        let (div, reste) = if valeur == 0 { (1, 0) } else { (valeur / elem, valeur % elem) };
        let mut sortie = Vec::new();
        if div == 1 {
            sortie.push(Noeud::Paire("one".into(), 1));
        } else {
            if div == valeur {
                return vec![Noeud::Paire(format!("{}{}", div, mot), div * elem)];
            }
            sortie.push(Noeud::Liste(separer(div, cartes)));
        }
        sortie.push(Noeud::Paire(mot.clone(), *elem));
        if reste != 0 {
            sortie.push(Noeud::Liste(separer(reste, cartes)));
        }
        return sortie;
    }
    Vec::new()
}

/// `Num2Word_EN.merge`.
fn fusionner(g: (String, u128), d: (String, u128)) -> (String, u128) {
    let ((gt, gn), (dt, dn)) = (g, d);
    if gn == 1 && dn < 100 {
        (dt, dn)
    } else if 100 > gn && gn > dn {
        (format!("{gt}-{dt}"), gn + dn)
    } else if gn >= 100 && 100 > dn {
        (format!("{gt} and {dt}"), gn + dn)
    } else if dn > gn {
        (format!("{gt} {dt}"), gn * dn)
    } else {
        (format!("{gt}, {dt}"), gn + dn)
    }
}

/// `Num2Word_Base.clean`, boucle comprise.
fn nettoyer(mut val: Vec<Noeud>) -> (String, u128) {
    while val.len() != 1 {
        let mut sortie: Vec<Noeud> = Vec::new();
        let deux_paires = matches!((val.first(), val.get(1)), (Some(Noeud::Paire(..)), Some(Noeud::Paire(..))));
        if deux_paires {
            let mut it = val.into_iter();
            let (Some(Noeud::Paire(gt, gn)), Some(Noeud::Paire(dt, dn))) = (it.next(), it.next()) else { return (String::new(), 0) };
            let (t, n) = fusionner((gt, gn), (dt, dn));
            sortie.push(Noeud::Paire(t, n));
            let reste: Vec<Noeud> = it.collect();
            if !reste.is_empty() {
                sortie.push(Noeud::Liste(reste));
            }
        } else {
            for elem in val {
                match elem {
                    Noeud::Liste(mut l) if l.len() == 1 => sortie.push(l.remove(0)),
                    Noeud::Liste(l) => {
                        let (t, n) = nettoyer(l);
                        sortie.push(Noeud::Paire(t, n));
                    }
                    p => sortie.push(p),
                }
            }
        }
        val = sortie;
    }
    match val.pop() {
        Some(Noeud::Paire(t, n)) => (t, n),
        Some(Noeud::Liste(l)) => nettoyer(l),
        None => (String::new(), 0),
    }
}

/// `to_cardinal` d'un entier.
pub fn cardinal(valeur: u128) -> Option<String> {
    if valeur >= PLAFOND {
        return None;
    }
    Some(nettoyer(separer(valeur, &cartes())).0)
}

/// `to_ordinal` d'un entier.
pub fn ordinal(valeur: u128) -> Option<String> {
    let mots_cardinal = cardinal(valeur)?;
    let mut mots: Vec<String> = mots_cardinal.split(' ').map(str::to_owned).collect();
    let dernier_mot = mots.pop()?;
    let mut parties: Vec<String> = dernier_mot.split('-').map(str::to_owned).collect();
    let fin = parties.pop()?.to_lowercase();
    let fin = match ORDINAUX.iter().find(|(c, _)| *c == fin) {
        Some((_, o)) => (*o).to_string(),
        None => {
            let base = fin.strip_suffix('y').map_or(fin.clone(), |b| format!("{b}ie"));
            format!("{base}th")
        }
    };
    parties.push(fin);
    mots.push(parties.join("-"));
    Some(mots.join(" "))
}

/// `to_year` d'un entier positif.
pub fn annee(valeur: u128) -> Option<String> {
    let (haut, bas) = (valeur / 100, valeur % 100);
    if haut == 0 || (haut % 10 == 0 && bas < 10) || haut >= 100 {
        return cardinal(valeur);
    }
    let texte_haut = cardinal(haut)?;
    let texte_bas = match bas {
        0 => "hundred".to_string(),
        1..=9 => format!("oh-{}", cardinal(bas)?),
        _ => cardinal(bas)?,
    };
    Some(format!("{texte_haut} {texte_bas}"))
}

/// `num2words(float(texte))` : « 3.14 » → « three point one four ». Un flottant entier se lit comme
/// un entier (« 1.0 » → « one »), comme dans la bibliothèque.
pub fn decimal(texte: &str) -> Option<String> {
    let valeur: f64 = texte.parse().ok()?;
    if !valeur.is_finite() || valeur.abs() >= 1e38 {
        return None;
    }
    if valeur.fract() == 0.0 {
        return cardinal(valeur.abs() as u128).map(|c| if valeur < 0.0 { format!("minus {c}") } else { c });
    }
    let avant = valeur.trunc();
    let affiche = format!("{valeur}");
    let precision = affiche.split_once('.').map_or(0, |(_, d)| d.len());
    let mut apres = (valeur - avant).abs() * 10f64.powi(precision as i32);
    apres = if (apres.round() - apres).abs() < 0.01 { apres.round() } else { apres.floor() };
    let chiffres = format!("{:0>width$}", apres as u128, width = precision);
    let mut mots = vec![if avant < 0.0 { format!("minus {}", cardinal((-avant) as u128)?) } else { cardinal(avant as u128)? }];
    if precision > 0 {
        mots.push("point".into());
    }
    for c in chiffres.chars().take(precision) {
        mots.push(cardinal(u128::from(c.to_digit(10)?))?);
    }
    Some(mots.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_nombres_sont_ceux_de_num2words_pour_les_trois_formes_et_les_decimaux() {
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_anglais.json")).unwrap();
        let n = &refs["nombres"];
        let mut faux = Vec::new();
        let mut total = 0;
        for (cle, f) in [("cardinal", cardinal as fn(u128) -> Option<String>), ("ordinal", ordinal), ("annee", annee)] {
            for (k, v) in n[cle].as_object().unwrap() {
                total += 1;
                let obtenu = f(k.parse().unwrap());
                if obtenu.as_deref() != v.as_str() {
                    faux.push(format!("{cle} {k}: {obtenu:?} ≠ {v}"));
                }
            }
        }
        for (k, v) in n["decimal"].as_object().unwrap() {
            total += 1;
            if decimal(k).as_deref() != v.as_str() {
                faux.push(format!("décimal {k}: {:?} ≠ {v}", decimal(k)));
            }
        }
        assert!(total > 300, "{total}");
        assert!(faux.is_empty(), "{} faux : {:#?}", faux.len(), &faux[..faux.len().min(12)]);
    }

    #[test]
    fn au_dela_de_l_undecillion_on_renonce_sans_paniquer() {
        assert_eq!(cardinal(PLAFOND), None);
        assert!(cardinal(PLAFOND - 1).is_some());
        assert_eq!(decimal("1e300"), None);
    }
}
