//! La chaîne de misaki (`misaki/en.py`, classe `G2P`) SANS spaCy : prétraitement des liens
//! `[texte](/phonèmes/)`, regroupement des sous-mots, résolution des accents d'un mot composé,
//! contexte « voyelle à venir ». Le découpage en jetons et leurs étiquettes viennent d'ailleurs
//! (`kitten_tokeniseur`) ; ici on prend des [`Jeton`] tout faits, ce qui permet de tester cette
//! logique EXACTEMENT, avec les jetons et étiquettes que spaCy a produits (fixtures).

use std::sync::OnceLock;

use fancy_regex::Regex;

use super::kitten_lexique::{
    appliquer_accent, fusionner_jetons, poids_accent, Contexte, Jeton, Lexique, ACCENT_PRIMAIRE, CONSONNES, PONCTUATIONS,
    PONCTUATIONS_SANS_GUILLEMETS, VOYELLES,
};

const JUNKS: &str = "',-._‘’/";
const ETIQUETTES_PONCTUATION: [&str; 11] = [".", ",", "-LRB-", "-RRB-", "``", "\"\"", "''", ":", "$", "#", "NFP"];
const MONNAIES: [char; 3] = ['$', '£', '€'];

/// Un mot de la phrase : un jeton seul, ou plusieurs sous-jetons collés (« well-known »).
#[derive(Debug, Clone)]
pub enum Mot {
    Seul(Jeton),
    Groupe(Vec<Jeton>),
}

/// Ce qu'un lien `[texte](…)` impose au mot qu'il entoure.
#[derive(Debug, Clone, PartialEq)]
pub enum Consigne {
    Accent(f64),
    Phonemes(String),
    Drapeaux(String),
}

fn motif_sous_jetons() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^['‘’]+|\p{Lu}(?=\p{Lu}\p{Ll})|(?:^-)?(?:\d?[,.]?\d)+|[-_]+|['‘’]{2,}|\p{L}*?(?:['‘’]\p{L})*?\p{Ll}(?=\p{Lu})|\p{L}+(?:['‘’]\p{L})*|[^-_\p{L}'‘’\d]|['‘’]+$")
            .expect("motif de sous-jetons de misaki")
    })
}

/// `subtokenize` : « co-operation » → `co`, `-`, `operation`.
pub fn sous_jetons(mot: &str) -> Vec<String> {
    motif_sous_jetons().find_iter(mot).filter_map(Result::ok).map(|m| m.as_str().to_string()).collect()
}

fn est_chiffres(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// `G2P.preprocess` : le texte sans la syntaxe des liens, ses mots (séparés par espaces) et les
/// consignes `(rang du mot) → consigne`.
pub fn preparer(texte: &str) -> (String, Vec<String>, Vec<(usize, Consigne)>) {
    static LIEN: OnceLock<regex::Regex> = OnceLock::new();
    let lien = LIEN.get_or_init(|| regex::Regex::new(r"\[([^\]]+)\]\(([^\)]*)\)").expect("motif de lien"));
    let texte = texte.trim_start();
    let (mut resultat, mut mots, mut consignes, mut fin) = (String::new(), Vec::<String>::new(), Vec::new(), 0);
    for m in lien.captures_iter(texte) {
        let tout = m.get(0).expect("groupe 0");
        let avant = &texte[fin..tout.start()];
        resultat.push_str(avant);
        mots.extend(avant.split_whitespace().map(str::to_owned));
        let f = &m[2];
        let signe = f.chars().next().is_some_and(|c| c == '-' || c == '+');
        let consigne = if est_chiffres(if signe { &f[1..] } else { f }) {
            f.parse::<f64>().ok().map(Consigne::Accent)
        } else if f == "0.5" || f == "+0.5" {
            Some(Consigne::Accent(0.5))
        } else if f == "-0.5" {
            Some(Consigne::Accent(-0.5))
        } else if f.chars().count() > 1 && f.starts_with('/') && f.ends_with('/') {
            Some(Consigne::Phonemes(format!("/{}", f[1..].trim_end_matches('/'))))
        } else if f.chars().count() > 1 && f.starts_with('#') && f.ends_with('#') {
            Some(Consigne::Drapeaux(format!("#{}", f[1..].trim_end_matches('#'))))
        } else {
            None
        };
        if let Some(c) = consigne {
            consignes.push((mots.len(), c));
        }
        resultat.push_str(&m[1]);
        mots.push(m[1].to_string());
        fin = tout.end();
    }
    if fin < texte.len() {
        resultat.push_str(&texte[fin..]);
        mots.extend(texte[fin..].split_whitespace().map(str::to_owned));
    }
    (resultat, mots, consignes)
}

/// Applique les consignes d'un lien aux jetons qui recouvrent le mot visé (alignement par caractères
/// non blancs, comme `spacy.training.Alignment`).
pub fn appliquer_consignes(jetons: &mut [Jeton], mots: &[String], consignes: &[(usize, Consigne)]) {
    let mut debuts = Vec::new();
    let mut cumul = 0;
    for m in mots {
        debuts.push(cumul);
        cumul += m.chars().filter(|c| !c.is_whitespace()).count();
    }
    let mut position = 0;
    let mut rang_du_mot: Vec<usize> = Vec::new();
    for j in jetons.iter() {
        let n = debuts.partition_point(|d| *d <= position).saturating_sub(1);
        rang_du_mot.push(n);
        position += j.texte.chars().filter(|c| !c.is_whitespace()).count();
    }
    for (k, consigne) in consignes {
        for (i, j) in rang_du_mot.iter().enumerate().filter(|(_, r)| **r == *k).map(|(j, _)| j).enumerate() {
            match consigne {
                Consigne::Accent(a) => jetons[j].accent = Some(*a),
                Consigne::Phonemes(p) => {
                    jetons[j].est_tete = i == 0;
                    jetons[j].phonemes = Some(if i == 0 { p.trim_start_matches('/').to_string() } else { String::new() });
                    jetons[j].note = Some(5);
                }
                Consigne::Drapeaux(d) => jetons[j].drapeaux_nombre = d.trim_start_matches('#').to_string(),
            }
        }
    }
}

/// `fold_left` : les jetons « non-tête » se collent au précédent.
pub fn replier_a_gauche(jetons: Vec<Jeton>) -> Vec<Jeton> {
    let mut r: Vec<Jeton> = Vec::new();
    for t in jetons {
        match (r.pop(), t.est_tete) {
            (Some(prec), false) => r.push(fusionner_jetons(&[prec, t], Some(""))),
            (Some(prec), true) => {
                r.push(prec);
                r.push(t);
            }
            (None, _) => r.push(t),
        }
    }
    r
}

fn a_deja_phonemes(t: &Jeton) -> bool {
    t.alias.is_some() || t.phonemes.is_some()
}

fn phonemes_de_ponctuation(etiquette: &str, texte: &str) -> String {
    match etiquette {
        "-LRB-" => "(".into(),
        "-RRB-" => ")".into(),
        "``" => "“".into(),
        "\"\"" | "''" => "”".into(),
        _ => texte.chars().filter(|c| PONCTUATIONS.contains(*c)).collect(),
    }
}

/// `G2P.retokenize` : découpe chaque jeton en sous-mots, repère monnaies, tirets, ponctuation, « 2 » = to.
pub fn redecouper(jetons: &[Jeton]) -> Vec<Mot> {
    let mut mots: Vec<Mot> = Vec::new();
    let mut monnaie: Option<char> = None;
    for (i, jeton) in jetons.iter().enumerate() {
        let mut tks: Vec<Jeton> = if jeton.alias.is_none() && jeton.phonemes.is_none() {
            sous_jetons(&jeton.texte)
                .into_iter()
                .map(|t| Jeton {
                    texte: t,
                    etiquette: jeton.etiquette.clone(),
                    est_tete: true,
                    drapeaux_nombre: jeton.drapeaux_nombre.clone(),
                    accent: jeton.accent,
                    ..Jeton::default()
                })
                .collect()
        } else {
            vec![jeton.clone()]
        };
        let Some(dernier) = tks.last_mut() else { continue };
        dernier.espace = jeton.espace.clone();
        let n = tks.len();
        for j in 0..n {
            let (texte, etiq) = (tks[j].texte.clone(), tks[j].etiquette.clone());
            let symbole = { let mut c = texte.chars(); c.next().filter(|s| MONNAIES.contains(s) && c.next().is_none()) };
            if a_deja_phonemes(&tks[j]) {
            } else if etiq == "$" && symbole.is_some() {
                monnaie = symbole;
                tks[j].phonemes = Some(String::new());
                tks[j].note = Some(4);
            } else if etiq == ":" && (texte == "-" || texte == "–") {
                tks[j].phonemes = Some("—".into());
                tks[j].note = Some(3);
            } else if ETIQUETTES_PONCTUATION.contains(&etiq.as_str()) && !texte.chars().all(|c| c.to_lowercase().all(|l| l.is_ascii_lowercase())) {
                tks[j].phonemes = Some(phonemes_de_ponctuation(&etiq, &texte));
                tks[j].note = Some(4);
            } else if monnaie.is_some() {
                if etiq != "CD" {
                    monnaie = None;
                } else if j + 1 == n && (i + 1 == jetons.len() || jetons[i + 1].etiquette != "CD") {
                    tks[j].monnaie = monnaie;
                }
            } else if 0 < j && j < n - 1 && texte == "2" {
                let (a, b) = (tks[j - 1].texte.chars().last(), tks[j + 1].texte.chars().next());
                if matches!((a, b), (Some(a), Some(b)) if a.is_alphabetic() && b.is_alphabetic()) {
                    tks[j].alias = Some("to".into());
                }
            }
        }
        for mut tk in tks {
            if a_deja_phonemes(&tk) {
                mots.push(Mot::Seul(tk));
                continue;
            }
            if let Some(Mot::Groupe(g)) = mots.last_mut() {
                if g.last().is_some_and(|d| d.espace.is_empty()) {
                    tk.est_tete = false;
                    g.push(tk);
                    continue;
                }
            }
            mots.push(if tk.espace.is_empty() { Mot::Groupe(vec![tk]) } else { Mot::Seul(tk) });
        }
    }
    mots.into_iter().map(|m| match m {
        Mot::Groupe(mut g) if g.len() == 1 => Mot::Seul(g.remove(0)),
        autre => autre,
    }).collect()
}

/// `G2P.token_context`.
pub fn contexte_suivant(ctx: &Contexte, ps: Option<&str>, jeton: &Jeton) -> Contexte {
    let mut voyelle = ctx.voyelle_a_venir;
    if let Some(ps) = ps.filter(|p| !p.is_empty()) {
        if let Some(c) = ps.chars().find(|c| VOYELLES.contains(*c) || CONSONNES.contains(*c) || PONCTUATIONS_SANS_GUILLEMETS.contains(*c)) {
            voyelle = if PONCTUATIONS_SANS_GUILLEMETS.contains(c) { None } else { Some(VOYELLES.contains(c)) };
        }
    }
    let t = jeton.texte.as_str();
    Contexte { voyelle_a_venir: voyelle, to_a_venir: t == "to" || t == "To" || (t == "TO" && (jeton.etiquette == "TO" || jeton.etiquette == "IN")) }
}

/// `G2P.resolve_tokens` : rabat les accents d'un mot composé (un seul accent fort par morceau).
pub fn resoudre(jetons: &mut [Jeton]) {
    let Some(dernier) = jetons.last() else { return };
    let mut texte: String = jetons[..jetons.len() - 1].iter().map(|t| format!("{}{}", t.texte, t.espace)).collect();
    texte.push_str(&dernier.texte);
    let classes: std::collections::HashSet<u8> =
        texte.chars().filter(|c| !JUNKS.contains(*c)).map(|c| if c.is_alphabetic() { 0 } else if c.is_ascii_digit() { 1 } else { 2 }).collect();
    let avant_espace = texte.contains(' ') || texte.contains('/') || classes.len() > 1;
    let n = jetons.len();
    for (i, t) in jetons.iter_mut().enumerate() {
        if t.phonemes.is_none() {
            if i == n - 1 && PONCTUATIONS_SANS_GUILLEMETS.contains(t.texte.as_str()) && t.texte.chars().count() == 1 {
                t.phonemes = Some(t.texte.clone());
                t.note = Some(3);
            } else if t.texte.chars().all(|c| JUNKS.contains(c)) {
                t.phonemes = Some(String::new());
                t.note = Some(3);
            }
        } else if i > 0 {
            t.avant_espace = avant_espace;
        }
    }
    if avant_espace {
        return;
    }
    let mut indices: Vec<(bool, usize, usize)> = jetons
        .iter()
        .enumerate()
        .filter(|(_, t)| t.phonemes.as_deref().is_some_and(|p| !p.is_empty()))
        .map(|(i, t)| {
            let p = t.phonemes.as_deref().unwrap_or("");
            (p.contains(ACCENT_PRIMAIRE), poids_accent(p), i)
        })
        .collect();
    if indices.len() == 2 && jetons[indices[0].2].texte.chars().count() == 1 {
        let i = indices[1].2;
        jetons[i].phonemes = jetons[i].phonemes.as_deref().map(|p| appliquer_accent(p, Some(-0.5)));
        return;
    }
    if indices.len() < 2 || indices.iter().filter(|(b, ..)| *b).count() <= (indices.len() + 1) / 2 {
        return;
    }
    indices.sort_unstable();
    let moitie = indices.len() / 2;
    for (_, _, i) in indices.into_iter().take(moitie) {
        jetons[i].phonemes = jetons[i].phonemes.as_deref().map(|p| appliquer_accent(p, Some(-0.5)));
    }
}

/// Le repli de misaki : donne les phonèmes d'un jeton que le lexique ne connaît pas.
pub type Repli<'a> = &'a mut dyn FnMut(&Jeton) -> Option<String>;

/// `G2P.__call__` à partir de jetons déjà étiquetés. Rend la chaîne de phonèmes et les jetons.
pub fn convertir(lexique: &Lexique, jetons: Vec<Jeton>, repli: Option<Repli>) -> (String, Vec<Jeton>) {
    let mut repli = repli;
    let jetons = replier_a_gauche(jetons);
    let mut mots = redecouper(&jetons);
    let mut ctx = Contexte::default();
    for i in (0..mots.len()).rev() {
        match &mut mots[i] {
            Mot::Seul(w) => {
                if w.phonemes.is_none() {
                    let (p, n) = lexique.appeler(w, &ctx);
                    w.phonemes = p;
                    w.note = n;
                }
                if w.phonemes.is_none() {
                    if let Some(f) = repli.as_mut() {
                        w.phonemes = f(w);
                        w.note = w.phonemes.as_ref().map(|_| 2);
                    }
                }
                ctx = contexte_suivant(&ctx, w.phonemes.as_deref(), w);
            }
            Mot::Groupe(w) => {
                if traiter_groupe(lexique, w, &mut ctx, repli.as_mut()) {
                    let fusion = fusionner_jetons(w, None);
                    let ps = repli.as_mut().and_then(|f| f(&fusion));
                    w[0].note = ps.as_ref().map(|_| 2);
                    w[0].phonemes = ps;
                    let note = w[0].note;
                    for t in w.iter_mut().skip(1) {
                        t.phonemes = Some(String::new());
                        t.note = note;
                    }
                } else {
                    resoudre(w);
                }
            }
        }
    }
    let finaux: Vec<Jeton> = mots
        .into_iter()
        .map(|m| match m {
            Mot::Seul(t) => t,
            Mot::Groupe(g) => fusionner_jetons(&g, Some("")),
        })
        .map(|mut t| {
            if let Some(p) = t.phonemes.as_mut().filter(|p| !p.is_empty()) {
                *p = p.replace('ɾ', "T").replace('ʔ', "t");
            }
            t
        })
        .collect();
    let sortie = finaux.iter().map(|t| format!("{}{}", t.phonemes.as_deref().unwrap_or(""), t.espace)).collect();
    (sortie, finaux)
}

/// La boucle gauche/droite de misaki sur un mot composé. Vrai si le repli doit dire tout le mot.
fn traiter_groupe(lexique: &Lexique, w: &mut [Jeton], ctx: &mut Contexte, repli: Option<&mut Repli>) -> bool {
    let (mut gauche, mut droite) = (0, w.len());
    let a_un_repli = repli.is_some();
    while gauche < droite {
        let fusion = if w[gauche..droite].iter().any(a_deja_phonemes) { None } else { Some(fusionner_jetons(&w[gauche..droite], None)) };
        let (ps, note) = fusion.as_ref().map_or((None, None), |t| lexique.appeler(t, ctx));
        if let (Some(ps), Some(t)) = (ps, fusion.as_ref()) {
            *ctx = contexte_suivant(ctx, Some(&ps), t);
            w[gauche].phonemes = Some(ps);
            w[gauche].note = note;
            for x in &mut w[gauche + 1..droite] {
                x.phonemes = Some(String::new());
            }
            droite = gauche;
            gauche = 0;
        } else if gauche + 1 < droite {
            gauche += 1;
        } else {
            droite -= 1;
            if w[droite].phonemes.is_none() {
                if w[droite].texte.chars().all(|c| JUNKS.contains(c)) {
                    w[droite].phonemes = Some(String::new());
                    w[droite].note = Some(3);
                } else if a_un_repli {
                    return true;
                }
            }
            gauche = 0;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_sous_jetons_decoupent_comme_le_motif_de_misaki() {
        assert_eq!(sous_jetons("co-operation"), ["co", "-", "operation"]);
        assert_eq!(sous_jetons("McDonald"), ["Mc", "Donald"]);
        assert_eq!(sous_jetons("don't"), ["don't"]);
        assert_eq!(sous_jetons("1,234"), ["1,234"]);
        assert_eq!(sous_jetons("(hi)"), ["(", "hi", ")"]);
    }

    #[test]
    fn un_lien_markdown_perd_sa_syntaxe_et_garde_sa_consigne() {
        let (t, mots, c) = preparer("  say [Kokoro](/kˈOkəɹO/) now and [two](+2) [ok](http://x)");
        assert_eq!(t, "say Kokoro now and two ok");
        assert_eq!(mots, ["say", "Kokoro", "now", "and", "two", "ok"]);
        assert_eq!(c, [(1, Consigne::Phonemes("/kˈOkəɹO".into())), (4, Consigne::Accent(2.0))]);
    }

    fn lexique_de_reference() -> Option<Lexique> {
        let d = std::path::PathBuf::from(std::env::var_os("NEURADESK_MISAKI_DATA")?);
        Lexique::charger(&std::fs::read_to_string(d.join("us_gold.json")).ok()?, &std::fs::read_to_string(d.join("us_silver.json")).ok()?).ok()
    }

    /// ⭐ Les jetons et étiquettes de spaCy en entrée, la sortie de misaki 0.9.4 en référence.
    #[test]
    #[ignore = "demande NEURADESK_MISAKI_DATA (dossier avec us_gold.json et us_silver.json de misaki 0.9.4)"]
    fn le_coeur_de_misaki_rend_les_phonemes_de_misaki_sur_les_jetons_de_spacy() {
        let lexique = lexique_de_reference().expect("NEURADESK_MISAKI_DATA");
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_anglais.json")).unwrap();
        let phrases = refs["phrases"].as_array().unwrap();
        let mut faux = Vec::new();
        for p in phrases {
            let jetons: Vec<Jeton> = p["jetons"].as_array().unwrap().iter().map(|j| Jeton::nouveau(j[0].as_str().unwrap(), j[1].as_str().unwrap(), j[2].as_str().unwrap())).collect();
            let mut marqueur = |t: &Jeton| Some(format!("?{}", t.texte));
            let (obtenu, _) = convertir(&lexique, jetons, Some(&mut marqueur));
            let attendu = p["phonemes"].as_str().unwrap();
            if obtenu != attendu {
                faux.push(format!("{}
   obtenu : {obtenu}
   attendu: {attendu}", p["texte"].as_str().unwrap()));
            }
        }
        eprintln!("{} phrases fausses sur {}", faux.len(), phrases.len());
        assert!(faux.is_empty(), "{} phrases fausses sur {} :
{}", faux.len(), phrases.len(), faux.iter().take(8).cloned().collect::<Vec<_>>().join("
"));
    }
}
