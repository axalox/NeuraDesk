//! LE RÉSUMÉ EXTRACTIF de l'applet « Flux RSS » : instantané, sans modèle, sans réseau. Il ne REFORMULE pas : il garde les phrases
//! les plus représentatives de l'article, dans l'ordre où l'auteur les a écrites.
//!
//! Méthode (la plus simple qui marche) : on compte les mots « pleins » du texte (ni mots vides français/anglais, ni mots courts) ;
//! une phrase vaut la somme des fréquences de ses mots, divisée par la racine de sa longueur (sans cela les phrases longues
//! gagneraient toujours), plus un bonus pour les premières phrases (celles d'un article de presse portent l'essentiel).

use std::collections::HashMap;

const PHRASE_MIN: usize = 35;
const PHRASE_MAX: usize = 420;
const MOT_MIN: usize = 4;
/// Un texte plus court que cela n'a rien à résumer : on le rend tel quel.
const TEXTE_COURT: usize = 280;

const MOTS_VIDES: &[&str] = &[
    // français
    "alors", "ainsi", "aussi", "avec", "avoir", "bien", "cela", "celle", "celui", "cette", "ceux", "chez", "comme", "dans", "depuis", "donc", "dont",
    "elle", "elles", "encore", "entre", "être", "faire", "fait", "leur", "leurs", "lors", "mais", "même", "mêmes", "moins", "nous", "notre", "pour",
    "plus", "puis", "quand", "que", "quel", "quelle", "qui", "sans", "sera", "ses", "sont", "sous", "tout", "tous", "toute", "toutes", "très", "une",
    "vous", "votre", "était", "étaient", "avait", "avaient", "peut", "peuvent", "après", "avant", "contre", "selon", "vers", "ici", "autre", "autres",
    // anglais
    "about", "after", "also", "been", "before", "being", "between", "both", "but", "can", "could", "did", "does", "each", "from", "have", "has",
    "had", "her", "here", "his", "how", "into", "its", "just", "like", "many", "more", "most", "much", "must", "not", "only", "other", "our", "out",
    "over", "she", "should", "some", "such", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those", "through",
    "was", "were", "what", "when", "where", "which", "while", "who", "will", "with", "would", "you", "your",
];

fn est_vide(mot: &str) -> bool {
    mot.chars().count() < MOT_MIN || MOTS_VIDES.contains(&mot)
}

/// Les mots pleins d'une phrase, en minuscules.
fn mots(phrase: &str) -> Vec<String> {
    phrase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .map(str::to_lowercase)
        .filter(|m| !est_vide(m))
        .collect()
}

/// Découpe un texte en phrases : fin de phrase = `.`, `!`, `?`, `…` suivis d'une espace puis d'une majuscule, d'un chiffre ou d'un guillemet ;
/// ou fin de ligne. Les abréviations d'une lettre (« M. Dupont ») et les nombres décimaux ne coupent pas.
pub fn phrases(texte: &str) -> Vec<String> {
    let mut sortie = Vec::new();
    for ligne in texte.lines() {
        let ligne = ligne.trim();
        if ligne.is_empty() {
            continue;
        }
        let car: Vec<char> = ligne.chars().collect();
        let mut debut = 0;
        for i in 0..car.len() {
            if !matches!(car[i], '.' | '!' | '?' | '…') {
                continue;
            }
            let suivante_espace = car.get(i + 1).is_some_and(|c| c.is_whitespace());
            if !suivante_espace {
                continue;
            }
            let prochain = car[i + 1..].iter().find(|c| !c.is_whitespace());
            let debut_de_phrase = prochain.is_some_and(|c| c.is_uppercase() || c.is_ascii_digit() || matches!(c, '"' | '«' | '“' | '('));
            let abreviation = car[i] == '.' && i >= 1 && car[i - 1].is_alphabetic() && (i == 1 || !car[i - 2].is_alphanumeric());
            if debut_de_phrase && !abreviation {
                sortie.push(car[debut..=i].iter().collect::<String>().trim().to_string());
                debut = i + 1;
            }
        }
        if debut < car.len() {
            sortie.push(car[debut..].iter().collect::<String>().trim().to_string());
        }
    }
    sortie.into_iter().filter(|p| !p.is_empty()).collect()
}

/// Les `n` meilleures phrases du texte, DANS L'ORDRE DU TEXTE. Un texte court est rendu tel quel.
pub fn resumer(texte: &str, n: usize) -> Vec<String> {
    let propre = texte.trim();
    if propre.chars().count() <= TEXTE_COURT || n == 0 {
        return if propre.is_empty() { Vec::new() } else { vec![propre.to_string()] };
    }
    let toutes: Vec<String> = phrases(propre);
    let candidates: Vec<(usize, &String)> = toutes
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let l = p.chars().count();
            (PHRASE_MIN..=PHRASE_MAX).contains(&l)
        })
        .collect();
    if candidates.len() <= n {
        return candidates.into_iter().map(|(_, p)| p.clone()).collect();
    }
    let mut frequence: HashMap<String, f64> = HashMap::new();
    for m in toutes.iter().flat_map(|p| mots(p)) {
        *frequence.entry(m).or_default() += 1.0;
    }
    let max = frequence.values().cloned().fold(1.0, f64::max);
    let mut notees: Vec<(usize, f64)> = candidates
        .iter()
        .map(|(rang, p)| {
            let m = mots(p);
            let somme: f64 = m.iter().map(|w| frequence.get(w).copied().unwrap_or(0.0) / max).sum();
            let base = if m.is_empty() { 0.0 } else { somme / (m.len() as f64).sqrt() };
            let bonus = 1.0 + 0.6 / (1.0 + *rang as f64);
            (*rang, base * bonus)
        })
        .collect();
    notees.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let mut gardees: Vec<usize> = notees.into_iter().take(n).map(|(r, _)| r).collect();
    gardees.sort_unstable();
    gardees.into_iter().map(|r| toutes[r].clone()).collect()
}

/// Le résumé extractif d'un article, présenté en puces.
pub fn resume_en_puces(texte: &str, n: usize) -> String {
    resumer(texte, n).iter().map(|p| format!("• {p}")).collect::<Vec<_>>().join("\n")
}

/// Le résumé d'une LISTE : pour chaque article, son titre et sa phrase la plus représentative.
pub fn resume_de_liste(articles: &[(String, String)]) -> String {
    articles
        .iter()
        .map(|(titre, texte)| {
            let phrase = resumer(texte, 1).into_iter().next().unwrap_or_default();
            if phrase.is_empty() {
                format!("• {titre}")
            } else {
                format!("• {titre} — {phrase}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARTICLE: &str = "Le compilateur Rust passe à la version 2030. Cette édition apporte une compilation incrémentale beaucoup plus rapide pour les gros projets. \
        Les messages d'erreur du compilateur sont aussi plus clairs, avec des suggestions de correction. \
        Le café de la cantine était excellent ce jour-là. \
        Selon l'équipe, la compilation incrémentale divise par deux le temps de construction des projets de grande taille. \
        Les développeurs peuvent migrer avec cargo fix, sans réécrire leur code. \
        Une réunion de suivi aura lieu mardi.";

    #[test]
    fn un_texte_court_est_rendu_tel_quel() {
        assert_eq!(resumer("Un tout petit texte.", 3), vec!["Un tout petit texte."]);
        assert!(resumer("   ", 3).is_empty());
    }

    #[test]
    fn le_resume_garde_l_ordre_du_texte_et_le_nombre_demande() {
        let r = resumer(ARTICLE, 3);
        assert_eq!(r.len(), 3);
        let positions: Vec<usize> = r.iter().map(|p| ARTICLE.find(p.as_str()).expect("phrase du texte")).collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]), "l'ordre d'origine est gardé : {positions:?}");
    }

    #[test]
    fn les_phrases_du_sujet_passent_avant_la_digression() {
        let r = resumer(ARTICLE, 3).join(" ");
        assert!(r.contains("compilation incrémentale"), "{r}");
        assert!(!r.contains("café"), "la digression n'est pas le sujet : {r}");
    }

    #[test]
    fn les_abreviations_et_les_decimaux_ne_coupent_pas() {
        let p = phrases("M. Dupont a mesuré 3.5 secondes. Il est content ! Et vous ? Oui.");
        assert_eq!(p, vec!["M. Dupont a mesuré 3.5 secondes.", "Il est content !", "Et vous ?", "Oui."]);
    }

    #[test]
    fn les_fins_de_ligne_separent_les_phrases() {
        assert_eq!(phrases("Premier titre\nDeuxième ligne sans point"), vec!["Premier titre", "Deuxième ligne sans point"]);
    }

    #[test]
    fn la_liste_donne_titre_et_phrase_cle() {
        let r = resume_de_liste(&[("Rust 2030".into(), ARTICLE.into()), ("Vide".into(), String::new())]);
        let lignes: Vec<&str> = r.lines().collect();
        assert_eq!(lignes.len(), 2);
        assert!(lignes[0].starts_with("• Rust 2030 — "), "{r}");
        assert_eq!(lignes[1], "• Vide");
    }

    #[test]
    fn un_texte_sans_phrase_utilisable_ne_plante_pas() {
        let long = "a ".repeat(400);
        let _ = resumer(&long, 2);
        let _ = resume_en_puces("....!!!???…", 2);
    }
}
