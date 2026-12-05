//! Le lexique anglais de misaki (`misaki/en.py`, classe `Lexicon`) : accents toniques, cas
//! particuliers, pluriels, passés, « -ing », monnaies et nombres. Port fidèle, ligne à ligne,
//! de misaki 0.9.4 (Apache-2.0, <https://github.com/hexgrad/misaki>) : Kitten TTS 2 a été
//! entraîné sur SA sortie, il faut donc la reproduire, défauts compris.
//!
//! Les deux dictionnaires (`us_gold.json`, `us_silver.json`) ne sont PAS dans le binaire : ils
//! s'installent avec la voix. Les tests qui en ont besoin lisent ceux du venv de référence.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use super::kitten_nombres as nombres;

pub const ACCENT_PRIMAIRE: char = 'ˈ';
pub const ACCENT_SECONDAIRE: char = 'ˌ';
pub const VOYELLES: &str = "AIOQWYaiuæɑɒɔəɛɜɪʊʌᵻ";
pub const CONSONNES: &str = "bdfhjklmnpstvwzðŋɡɹɾʃʒʤʧθ";
const DIPHTONGUES: &str = "AIOQWYʤʧ";
const US_TAUS: &str = "AIOWYiuæɑəɛɪɹʊʌ";
pub const PONCTUATIONS: &str = ";:,.!?—…\"“”";
pub const PONCTUATIONS_SANS_GUILLEMETS: &str = ";:,.!?—…";
const CAP_ACCENTS: [f64; 2] = [0.5, 2.0];
const ORDINAUX: [&str; 4] = ["st", "nd", "rd", "th"];

/// `(symbole, mot, mot des centimes)`.
const MONNAIES: [(char, &str, &str); 3] = [('$', "dollar", "cent"), ('£', "pound", "pence"), ('€', "euro", "cent")];
const SYMBOLES: [(&str, &str); 4] = [("%", "percent"), ("&", "and"), ("+", "plus"), ("@", "at")];

pub type Resultat = (Option<String>, Option<i32>);

/// `MToken` de misaki : un mot (ou un bout de mot) et ce qu'on en sait.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Jeton {
    pub texte: String,
    pub etiquette: String,
    pub espace: String,
    pub phonemes: Option<String>,
    pub note: Option<i32>,
    pub est_tete: bool,
    pub alias: Option<String>,
    pub accent: Option<f64>,
    pub monnaie: Option<char>,
    pub drapeaux_nombre: String,
    pub avant_espace: bool,
}

impl Jeton {
    pub fn nouveau(texte: &str, etiquette: &str, espace: &str) -> Jeton {
        Jeton { texte: texte.into(), etiquette: etiquette.into(), espace: espace.into(), est_tete: true, ..Jeton::default() }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Contexte {
    pub voyelle_a_venir: Option<bool>,
    pub to_a_venir: bool,
}

/// `Lexicon.get_parent_tag` ne vaut que pour une étiquette présente.
fn etiquette_mere(etiquette: Option<&str>) -> Option<String> {
    let t = etiquette?;
    Some(if t.starts_with("VB") {
        "VERB".into()
    } else if t.starts_with("NN") {
        "NOUN".into()
    } else if t.starts_with("ADV") || t.starts_with("RB") {
        "ADV".into()
    } else if t.starts_with("ADJ") || t.starts_with("JJ") {
        "ADJ".into()
    } else {
        t.to_string()
    })
}

fn majuscule_initiale(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(p) => p.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect(),
        None => String::new(),
    }
}

fn maj(s: &str) -> String {
    s.to_uppercase()
}
fn min(s: &str) -> String {
    s.to_lowercase()
}

fn est_chiffres(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn tout_alpha(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_alphabetic)
}

/// Les lettres que le lexique connaît (`LEXICON_ORDS`).
fn lettre_du_lexique(c: char) -> bool {
    c == '\'' || c == '-' || c.is_ascii_alphabetic()
}

/// Le texte sans ses `n` premiers caractères (`s[n:]` de Python).
fn apres(s: &str, n: usize) -> String {
    s.chars().skip(n).collect()
}

fn longueur(s: &str) -> usize {
    s.chars().count()
}

fn sans_derniers(s: &str, n: usize) -> String {
    let l = longueur(s);
    s.chars().take(l.saturating_sub(n)).collect()
}

fn dernier(s: &str) -> Option<char> {
    s.chars().last()
}

fn avant_dernier(s: &str) -> Option<char> {
    let mut it = s.chars().rev();
    it.next()?;
    it.next()
}

pub fn poids_accent(ps: &str) -> usize {
    ps.chars().map(|c| if DIPHTONGUES.contains(c) { 2 } else { 1 }).sum()
}

/// `apply_stress`.
pub fn appliquer_accent(ps: &str, accent: Option<f64>) -> String {
    let Some(s) = accent else { return ps.to_string() };
    let (prim, sec) = (ps.contains(ACCENT_PRIMAIRE), ps.contains(ACCENT_SECONDAIRE));
    let a_voyelle = ps.chars().any(|c| VOYELLES.contains(c));
    if s < -1.0 {
        ps.replace([ACCENT_PRIMAIRE, ACCENT_SECONDAIRE], "")
    } else if s == -1.0 || ((s == 0.0 || s == -0.5) && prim) {
        ps.replace(ACCENT_SECONDAIRE, "").replace(ACCENT_PRIMAIRE, &ACCENT_SECONDAIRE.to_string())
    } else if (s == 0.0 || s == 0.5 || s == 1.0) && !prim && !sec {
        if !a_voyelle { ps.to_string() } else { deplacer_accents(&format!("{ACCENT_SECONDAIRE}{ps}")) }
    } else if s >= 1.0 && !prim && sec {
        ps.replace(ACCENT_SECONDAIRE, &ACCENT_PRIMAIRE.to_string())
    } else if s > 1.0 && !prim && !sec {
        if !a_voyelle { ps.to_string() } else { deplacer_accents(&format!("{ACCENT_PRIMAIRE}{ps}")) }
    } else {
        ps.to_string()
    }
}

/// `restress` : chaque accent passe juste avant la voyelle qui le suit.
fn deplacer_accents(ps: &str) -> String {
    let chars: Vec<char> = ps.chars().collect();
    let mut cles: Vec<(i64, char)> = chars.iter().enumerate().map(|(i, c)| (2 * i as i64, *c)).collect();
    for (i, c) in chars.iter().enumerate() {
        if *c == ACCENT_PRIMAIRE || *c == ACCENT_SECONDAIRE {
            if let Some(j) = (i..chars.len()).find(|&j| VOYELLES.contains(chars[j])) {
                cles[i].0 = 2 * j as i64 - 1;
            }
        }
    }
    cles.sort();
    cles.into_iter().map(|(_, c)| c).collect()
}

/// `merge_tokens` ; `inconnu` = `unk` (Some → on reconstitue les phonèmes).
pub fn fusionner_jetons(jetons: &[Jeton], inconnu: Option<&str>) -> Jeton {
    let accents: Vec<f64> = jetons.iter().filter_map(|t| t.accent).fold(Vec::new(), |mut v, a| {
        if !v.contains(&a) {
            v.push(a);
        }
        v
    });
    let monnaie = jetons.iter().filter_map(|t| t.monnaie).max();
    let notes: Vec<Option<i32>> = jetons.iter().map(|t| t.note).collect();
    let phonemes = inconnu.map(|unk| {
        let mut ps = String::new();
        for t in jetons {
            let non_vide = t.phonemes.as_deref().is_some_and(|p| !p.is_empty());
            if t.avant_espace && !ps.is_empty() && !ps.ends_with(char::is_whitespace) && non_vide {
                ps.push(' ');
            }
            ps.push_str(t.phonemes.as_deref().unwrap_or(unk));
        }
        ps
    });
    let poids = |t: &Jeton| -> usize { t.texte.chars().map(|c| if c.to_lowercase().eq(std::iter::once(c)) { 1 } else { 2 }).sum() };
    let mut meilleur = &jetons[0];
    for t in jetons {
        if poids(t) > poids(meilleur) {
            meilleur = t;
        }
    }
    let n = jetons.len();
    let mut texte: String = jetons[..n - 1].iter().map(|t| format!("{}{}", t.texte, t.espace)).collect();
    texte.push_str(&jetons[n - 1].texte);
    let mut drapeaux: Vec<char> = jetons.iter().flat_map(|t| t.drapeaux_nombre.chars()).collect();
    drapeaux.sort_unstable();
    drapeaux.dedup();
    Jeton {
        texte,
        etiquette: meilleur.etiquette.clone(),
        espace: jetons[n - 1].espace.clone(),
        phonemes,
        note: if notes.contains(&None) { None } else { notes.into_iter().flatten().min() },
        est_tete: jetons[0].est_tete,
        alias: None,
        accent: if accents.len() == 1 { Some(accents[0]) } else { None },
        monnaie,
        drapeaux_nombre: drapeaux.into_iter().collect(),
        avant_espace: jetons[0].avant_espace,
    }
}

#[derive(Debug, Clone)]
enum Entree {
    Texte(String),
    Dictionnaire(HashMap<String, Option<String>>),
}

impl Entree {
    fn depuis_json(v: &serde_json::Value) -> Option<Entree> {
        match v {
            serde_json::Value::String(s) => Some(Entree::Texte(s.clone())),
            serde_json::Value::Object(o) => Some(Entree::Dictionnaire(o.iter().map(|(k, x)| (k.clone(), x.as_str().map(str::to_owned))).collect())),
            _ => None,
        }
    }
}

/// `Lexicon.grow_dictionary` : les formes capitalisées (et minuscules) se déduisent.
fn agrandir(d: HashMap<String, Entree>) -> HashMap<String, Entree> {
    let mut e: HashMap<String, Entree> = HashMap::new();
    for (k, v) in &d {
        if longueur(k) < 2 {
            continue;
        }
        if *k == min(k) {
            let c = majuscule_initiale(k);
            if *k != c {
                e.insert(c, v.clone());
            }
        } else if *k == majuscule_initiale(&min(k)) {
            e.insert(min(k), v.clone());
        }
    }
    e.extend(d);
    e
}

#[derive(Debug)]
pub struct Lexique {
    or: HashMap<String, Entree>,
    argent: HashMap<String, Entree>,
}

fn charger_dictionnaire(json: &str, nom: &str) -> Result<HashMap<String, Entree>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("{nom} illisible : {e}"))?;
    let o = v.as_object().ok_or_else(|| format!("{nom} : un objet JSON est attendu"))?;
    let d = o.iter().map(|(k, x)| Entree::depuis_json(x).map(|e| (k.clone(), e)).ok_or_else(|| format!("{nom} : entrée « {k} » inattendue"))).collect::<Result<HashMap<_, _>, _>>()?;
    Ok(agrandir(d))
}

impl Lexique {
    pub fn charger(json_or: &str, json_argent: &str) -> Result<Lexique, String> {
        let l = Lexique { or: charger_dictionnaire(json_or, "us_gold")?, argent: charger_dictionnaire(json_argent, "us_silver")? };
        for mot in ["to", "am", "used"] {
            if !l.or.contains_key(mot) {
                return Err(format!("us_gold sans « {mot} » : fichier inattendu"));
            }
        }
        Ok(l)
    }

    fn or_texte(&self, mot: &str) -> String {
        match self.or.get(mot) {
            Some(Entree::Texte(s)) => s.clone(),
            _ => String::new(),
        }
    }

    fn or_selon(&self, mot: &str, cle: &str) -> String {
        match self.or.get(mot) {
            Some(Entree::Dictionnaire(d)) => d.get(cle).or_else(|| d.get("DEFAULT")).cloned().flatten().unwrap_or_default(),
            Some(Entree::Texte(s)) => s.clone(),
            None => String::new(),
        }
    }

    fn connu_en_or_ou_argent(&self, mot: &str) -> bool {
        self.or.contains_key(mot) || self.argent.contains_key(mot)
    }

    /// `get_NNP` : un nom propre épelé lettre par lettre.
    fn nom_propre(&self, mot: &str) -> Resultat {
        let mut ps = String::new();
        for c in mot.chars().filter(|c| c.is_alphabetic()) {
            match self.or.get(&c.to_uppercase().collect::<String>()) {
                Some(Entree::Texte(s)) => ps.push_str(s),
                _ => return (None, None),
            }
        }
        let ps = appliquer_accent(&ps, Some(0.0));
        let ps = match ps.rfind(ACCENT_SECONDAIRE) {
            Some(i) => format!("{}{}{}", &ps[..i], ACCENT_PRIMAIRE, &ps[i + ACCENT_SECONDAIRE.len_utf8()..]),
            None => ps,
        };
        (Some(ps), Some(3))
    }

    fn cas_particulier(&self, mot: &str, etiq: &str, accent: Option<f64>, ctx: &Contexte) -> Resultat {
        let ok = |s: String| (Some(s), Some(4));
        let sans_points = mot.trim_matches('.');
        if etiq == "ADD" && (mot == "." || mot == "/") {
            return self.chercher(if mot == "." { "dot" } else { "slash" }, None, Some(-0.5), Some(ctx));
        }
        if let Some((_, nom)) = SYMBOLES.iter().find(|(s, _)| *s == mot) {
            return self.chercher(nom, None, None, Some(ctx));
        }
        if sans_points.contains('.') && tout_alpha(&mot.replace('.', "")) && mot.split('.').map(longueur).max().unwrap_or(0) < 3 {
            return self.nom_propre(mot);
        }
        match mot {
            "a" | "A" => ok(if etiq == "DT" { "ɐ".into() } else { "ˈA".into() }),
            "am" | "Am" | "AM" => {
                if etiq.starts_with("NN") {
                    self.nom_propre(mot)
                } else if ctx.voyelle_a_venir.is_none() || mot != "am" || accent.is_some_and(|a| a > 0.0) {
                    ok(self.or_texte("am"))
                } else {
                    ok("ɐm".into())
                }
            }
            "an" | "An" | "AN" => {
                if mot == "AN" && etiq.starts_with("NN") { self.nom_propre(mot) } else { ok("ɐn".into()) }
            }
            "I" if etiq == "PRP" => ok(format!("{ACCENT_SECONDAIRE}I")),
            "by" | "By" | "BY" if etiquette_mere(Some(etiq)).as_deref() == Some("ADV") => ok("bˈI".into()),
            "to" | "To" => ok(self.le_to(ctx)),
            "TO" if etiq == "TO" || etiq == "IN" => ok(self.le_to(ctx)),
            "in" | "In" => ok(self.le_in(etiq, ctx)),
            "IN" if etiq != "NNP" => ok(self.le_in(etiq, ctx)),
            "the" | "The" => ok(if ctx.voyelle_a_venir == Some(true) { "ði".into() } else { "ðə".into() }),
            "THE" if etiq == "DT" => ok(if ctx.voyelle_a_venir == Some(true) { "ði".into() } else { "ðə".into() }),
            "used" | "Used" | "USED" if (etiq == "VBD" || etiq == "JJ") && ctx.to_a_venir => ok(self.or_selon("used", "VBD")),
            "used" | "Used" | "USED" => ok(self.or_selon("used", "DEFAULT")),
            _ if etiq == "IN" && est_versus(mot) => self.chercher("versus", None, None, Some(ctx)),
            _ => (None, None),
        }
    }

    fn le_to(&self, ctx: &Contexte) -> String {
        match ctx.voyelle_a_venir {
            None => self.or_texte("to"),
            Some(false) => "tə".into(),
            Some(true) => "tʊ".into(),
        }
    }

    fn le_in(&self, etiq: &str, ctx: &Contexte) -> String {
        let accent = if ctx.voyelle_a_venir.is_none() || etiq != "IN" { ACCENT_PRIMAIRE.to_string() } else { String::new() };
        format!("{accent}ɪn")
    }

    fn est_connu(&self, mot: &str) -> bool {
        if self.connu_en_or_ou_argent(mot) || SYMBOLES.iter().any(|(s, _)| *s == mot) {
            return true;
        }
        if !tout_alpha(mot) || !mot.chars().all(lettre_du_lexique) {
            return false;
        }
        if longueur(mot) == 1 {
            return true;
        }
        if mot == maj(mot) && self.or.contains_key(&min(mot)) {
            return true;
        }
        apres(mot, 1) == maj(&apres(mot, 1))
    }

    /// `Lexicon.lookup`.
    pub fn chercher(&self, mot: &str, etiq: Option<&str>, accent: Option<f64>, ctx: Option<&Contexte>) -> Resultat {
        let mut mot = mot.to_string();
        let mut est_nnp = false;
        if mot == maj(&mot) && !self.or.contains_key(&mot) {
            mot = min(&mot);
            est_nnp = etiq == Some("NNP");
        }
        let mut note = 4;
        let mut entree = self.or.get(&mot);
        if entree.is_none() && !est_nnp {
            entree = self.argent.get(&mot);
            note = 3;
        }
        let ps: Option<String> = match entree {
            None => None,
            Some(Entree::Texte(s)) => Some(s.clone()),
            Some(Entree::Dictionnaire(d)) => {
                let mut t: Option<String> = etiq.map(str::to_owned);
                if ctx.is_some_and(|c| c.voyelle_a_venir.is_none()) && d.contains_key("None") {
                    t = Some("None".into());
                } else if t.as_deref().is_none_or(|x| !d.contains_key(x)) {
                    t = etiquette_mere(t.as_deref());
                }
                match t.as_deref().and_then(|k| d.get(k)) {
                    Some(v) => v.clone(),
                    None => d.get("DEFAULT").cloned().flatten(),
                }
            }
        };
        if ps.as_deref().is_none_or(|p| est_nnp && !p.contains(ACCENT_PRIMAIRE)) {
            let (p, n) = self.nom_propre(&mot);
            if p.is_some() {
                return (p, n);
            }
        }
        (ps.map(|p| appliquer_accent(&p, accent)), Some(note))
    }

    fn pluriel(&self, racine: &str) -> Option<String> {
        let d = dernier(racine)?;
        Some(if "ptkfθ".contains(d) {
            format!("{racine}s")
        } else if "szʃʒʧʤ".contains(d) {
            format!("{racine}ᵻz")
        } else {
            format!("{racine}z")
        })
    }

    fn racine_s(&self, mot: &str, etiq: &str, accent: Option<f64>, ctx: Option<&Contexte>) -> Resultat {
        if longueur(mot) < 3 || !mot.ends_with('s') {
            return (None, None);
        }
        let racine = if !mot.ends_with("ss") && self.est_connu(&sans_derniers(mot, 1)) {
            sans_derniers(mot, 1)
        } else if (mot.ends_with("'s") || (longueur(mot) > 4 && mot.ends_with("es") && !mot.ends_with("ies"))) && self.est_connu(&sans_derniers(mot, 2)) {
            sans_derniers(mot, 2)
        } else if longueur(mot) > 4 && mot.ends_with("ies") && self.est_connu(&format!("{}y", sans_derniers(mot, 3))) {
            format!("{}y", sans_derniers(mot, 3))
        } else {
            return (None, None);
        };
        let (r, note) = self.chercher(&racine, Some(etiq), accent, ctx);
        (r.and_then(|r| self.pluriel(&r)), note)
    }

    fn passe(&self, racine: &str) -> Option<String> {
        let d = dernier(racine)?;
        Some(if "pkfθʃsʧ".contains(d) {
            format!("{racine}t")
        } else if d == 'd' {
            format!("{racine}ᵻd")
        } else if d != 't' {
            format!("{racine}d")
        } else if longueur(racine) < 2 {
            format!("{racine}ɪd")
        } else if avant_dernier(racine).is_some_and(|c| US_TAUS.contains(c)) {
            format!("{}ɾᵻd", sans_derniers(racine, 1))
        } else {
            format!("{racine}ᵻd")
        })
    }

    fn racine_ed(&self, mot: &str, etiq: &str, accent: Option<f64>, ctx: Option<&Contexte>) -> Resultat {
        if longueur(mot) < 4 || !mot.ends_with('d') {
            return (None, None);
        }
        let racine = if !mot.ends_with("dd") && self.est_connu(&sans_derniers(mot, 1)) {
            sans_derniers(mot, 1)
        } else if longueur(mot) > 4 && mot.ends_with("ed") && !mot.ends_with("eed") && self.est_connu(&sans_derniers(mot, 2)) {
            sans_derniers(mot, 2)
        } else {
            return (None, None);
        };
        let (r, note) = self.chercher(&racine, Some(etiq), accent, ctx);
        (r.and_then(|r| self.passe(&r)), note)
    }

    fn participe(&self, racine: &str) -> Option<String> {
        dernier(racine)?;
        if longueur(racine) > 1 && dernier(racine) == Some('t') && avant_dernier(racine).is_some_and(|c| US_TAUS.contains(c)) {
            return Some(format!("{}ɾɪŋ", sans_derniers(racine, 1)));
        }
        Some(format!("{racine}ɪŋ"))
    }

    fn racine_ing(&self, mot: &str, etiq: &str, accent: Option<f64>, ctx: Option<&Contexte>) -> Resultat {
        if longueur(mot) < 5 || !mot.ends_with("ing") {
            return (None, None);
        }
        let doublee = {
            let l: Vec<char> = mot.chars().collect();
            let n = l.len();
            n > 5 && ((n >= 5 && "bcdgklmnprstvxz".contains(l[n - 4]) && l[n - 4] == l[n - 5]) || mot.ends_with("cking"))
        };
        let racine = if longueur(mot) > 5 && self.est_connu(&sans_derniers(mot, 3)) {
            sans_derniers(mot, 3)
        } else if self.est_connu(&format!("{}e", sans_derniers(mot, 3))) {
            format!("{}e", sans_derniers(mot, 3))
        } else if doublee && self.est_connu(&sans_derniers(mot, 4)) {
            sans_derniers(mot, 4)
        } else {
            return (None, None);
        };
        let (r, note) = self.chercher(&racine, Some(etiq), accent, ctx);
        (r.and_then(|r| self.participe(&r)), note)
    }

    fn mot_dans_lexique(&self, mot: &str, etiq: &str, accent: Option<f64>, ctx: &Contexte) -> Resultat {
        let (ps, note) = self.cas_particulier(mot, etiq, accent, ctx);
        if ps.is_some() {
            return (ps, note);
        }
        let mut mot = mot.to_string();
        let mn = min(&mot);
        let c = Some(ctx);
        if longueur(&mot) > 1
            && tout_alpha(&mot.replace('\'', ""))
            && mot != mn
            && (etiq != "NNP" || longueur(&mot) > 7)
            && !self.or.contains_key(&mot)
            && !self.argent.contains_key(&mot)
            && (mot == maj(&mot) || apres(&mot, 1) == min(&apres(&mot, 1)))
            && (self.connu_en_or_ou_argent(&mn)
                || self.racine_s(&mn, etiq, accent, c).0.is_some()
                || self.racine_ed(&mn, etiq, accent, c).0.is_some()
                || self.racine_ing(&mn, etiq, accent, c).0.is_some())
        {
            mot = mn;
        }
        if self.est_connu(&mot) {
            return self.chercher(&mot, Some(etiq), accent, c);
        }
        if mot.ends_with("s'") && self.est_connu(&format!("{}'s", sans_derniers(&mot, 2))) {
            return self.chercher(&format!("{}'s", sans_derniers(&mot, 2)), Some(etiq), accent, c);
        }
        if mot.ends_with('\'') && self.est_connu(&sans_derniers(&mot, 1)) {
            return self.chercher(&sans_derniers(&mot, 1), Some(etiq), accent, c);
        }
        let r = self.racine_s(&mot, etiq, accent, c);
        if r.0.is_some() {
            return r;
        }
        let r = self.racine_ed(&mot, etiq, accent, c);
        if r.0.is_some() {
            return r;
        }
        let r = self.racine_ing(&mot, etiq, Some(accent.unwrap_or(0.5)), c);
        if r.0.is_some() {
            return r;
        }
        (None, None)
    }

    fn monnaie_valide(mot: &str) -> bool {
        if !mot.contains('.') {
            return true;
        }
        if mot.matches('.').count() > 1 {
            return false;
        }
        mot.split('.').nth(1).is_some_and(|c| longueur(c) < 3)
    }

    /// `get_number`.
    fn nombre(&self, mot: &str, monnaie: Option<char>, est_tete: bool, drapeaux: &str) -> Resultat {
        let suffixe: String = {
            let rev: String = mot.chars().rev().take_while(|c| c.is_ascii_lowercase() || *c == '\'').collect();
            rev.chars().rev().collect()
        };
        let suffixe = if suffixe.is_empty() { None } else { Some(suffixe) };
        let mut mot = match &suffixe {
            Some(s) => sans_derniers(mot, longueur(s)),
            None => mot.to_string(),
        };
        let mut resultat: Vec<Resultat> = Vec::new();
        if let Some(reste) = mot.strip_prefix('-') {
            resultat.push(self.chercher("minus", None, None, None));
            mot = reste.to_string();
        }
        let est_ordinal = suffixe.as_deref().is_some_and(|s| ORDINAUX.contains(&s));
        let en_u128 = |s: &str| s.parse::<u128>().ok();
        let mut etendre = |resultat: &mut Vec<Resultat>, texte: Option<String>, premier: bool| -> bool {
            let Some(texte) = texte else { return false };
            let morceaux: Vec<&str> = split_non_az(&texte);
            for (i, w) in morceaux.iter().enumerate() {
                if *w != "and" || drapeaux.contains('&') {
                    if premier && i == 0 && morceaux.len() > 1 && *w == "one" && drapeaux.contains('a') {
                        resultat.push((Some("ə".into()), Some(4)));
                    } else {
                        resultat.push(self.chercher(w, None, if *w == "point" { Some(-2.0) } else { None }, None));
                    }
                } else if *w == "and" && drapeaux.contains('n') && !resultat.is_empty() {
                    let l = resultat.len() - 1;
                    resultat[l].0 = resultat[l].0.take().map(|p| format!("{p}ən"));
                }
            }
            true
        };
        let mut ok = true;
        let chiffre_a_chiffre = |etendre: &mut dyn FnMut(&mut Vec<Resultat>, Option<String>, bool) -> bool, r: &mut Vec<Resultat>, s: &str| -> bool {
            s.chars().all(|c| etendre(r, nombres::cardinal(u128::from(c.to_digit(10).unwrap_or(0))), false))
        };
        if est_chiffres(&mot) && est_ordinal {
            ok = etendre(&mut resultat, en_u128(&mot).and_then(nombres::ordinal), true);
        } else if resultat.is_empty() && longueur(&mot) == 4 && monnaie.is_none() && est_chiffres(&mot) {
            ok = etendre(&mut resultat, en_u128(&mot).and_then(nombres::annee), true);
        } else if !est_tete && !mot.contains('.') {
            let num = mot.replace(',', "");
            let l = longueur(&num);
            if num.starts_with('0') || l > 3 {
                ok = chiffre_a_chiffre(&mut etendre, &mut resultat, &num);
            } else if l == 3 && !num.ends_with("00") {
                ok = etendre(&mut resultat, en_u128(&num[..1]).and_then(nombres::cardinal), true);
                if num[1..2] == *"0" {
                    resultat.push(self.chercher("O", None, Some(-2.0), None));
                    ok = ok && etendre(&mut resultat, en_u128(&num[2..]).and_then(nombres::cardinal), false);
                } else {
                    ok = ok && etendre(&mut resultat, en_u128(&num[1..]).and_then(nombres::cardinal), false);
                }
            } else {
                ok = etendre(&mut resultat, en_u128(&num).and_then(nombres::cardinal), true);
            }
        } else if mot.matches('.').count() > 1 || !est_tete {
            let mut premier = true;
            for num in mot.replace(',', "").split('.') {
                if num.is_empty() {
                } else if num.starts_with('0') || (longueur(num) != 2 && apres(num, 1).chars().any(|c| c != '0')) {
                    ok = ok && chiffre_a_chiffre(&mut etendre, &mut resultat, num);
                } else {
                    ok = ok && etendre(&mut resultat, en_u128(num).and_then(nombres::cardinal), premier);
                }
                premier = false;
            }
        } else if let Some((symbole, unites)) = monnaie.and_then(|m| MONNAIES.iter().find(|(s, ..)| *s == m)).map(|(s, d, c)| (*s, [*d, *c])).filter(|_| Self::monnaie_valide(&mot)) {
            let _ = symbole;
            let sans_virgule = mot.replace(',', "");
            let mut paires: Vec<(u128, &str)> = Vec::new();
            for (num, unite) in sans_virgule.split('.').zip(unites) {
                paires.push((if num.is_empty() { 0 } else { num.parse().unwrap_or(0) }, unite));
            }
            if paires.len() > 1 {
                if paires[1].0 == 0 {
                    paires.truncate(1);
                } else if paires[0].0 == 0 {
                    paires.remove(0);
                }
            }
            for (i, (num, unite)) in paires.iter().enumerate() {
                if i > 0 {
                    resultat.push(self.chercher("and", None, None, None));
                }
                ok = ok && etendre(&mut resultat, nombres::cardinal(*num), i == 0);
                resultat.push(if *num != 1 && *unite != "pence" { self.racine_s(&format!("{unite}s"), "", None, None) } else { self.chercher(unite, None, None, None) });
            }
        } else {
            let texte = if est_chiffres(&mot) {
                en_u128(&mot).and_then(nombres::cardinal)
            } else if !mot.contains('.') {
                let n = en_u128(&mot.replace(',', ""));
                if est_ordinal { n.and_then(nombres::ordinal) } else { n.and_then(nombres::cardinal) }
            } else {
                let m = mot.replace(',', "");
                if let Some(chiffres) = m.strip_prefix('.') {
                    chiffres.chars().map(|c| c.to_digit(10).and_then(|d| nombres::cardinal(u128::from(d)))).collect::<Option<Vec<_>>>().map(|v| format!("point {}", v.join(" ")))
                } else {
                    nombres::decimal(&m)
                }
            };
            ok = etendre(&mut resultat, texte, true);
        }
        if !ok || resultat.is_empty() || resultat.iter().any(|(p, _)| p.is_none()) {
            return (None, None);
        }
        let ps = resultat.iter().filter_map(|(p, _)| p.as_deref()).collect::<Vec<_>>().join(" ");
        let note = resultat.iter().filter_map(|(_, r)| *r).min();
        match suffixe.as_deref() {
            Some("s") | Some("'s") => (self.pluriel(&ps), note),
            Some("ed") | Some("'d") => (self.passe(&ps), note),
            Some("ing") => (self.participe(&ps), note),
            _ => (Some(ps), note),
        }
    }

    fn ajouter_monnaie(&self, ps: &str, monnaie: Option<char>) -> String {
        let Some((_, mot, _)) = monnaie.and_then(|m| MONNAIES.iter().find(|(s, ..)| *s == m)) else { return ps.to_string() };
        match self.racine_s(&format!("{mot}s"), "", None, None).0 {
            Some(m) => format!("{ps} {m}"),
            None => ps.to_string(),
        }
    }

    /// `Lexicon.is_number`.
    fn est_nombre(mot: &str, est_tete: bool) -> bool {
        if !mot.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        let mut mot = mot.to_string();
        for s in ["ing", "'d", "ed", "'s", "st", "nd", "rd", "th", "s"] {
            if mot.ends_with(s) {
                mot = sans_derniers(&mot, longueur(s));
                break;
            }
        }
        mot.chars().enumerate().all(|(i, c)| c.is_ascii_digit() || c == ',' || c == '.' || (est_tete && i == 0 && c == '-'))
    }

    /// `Lexicon.__call__` : les phonèmes d'un jeton, ou `(None, None)`.
    pub fn appeler(&self, jeton: &Jeton, ctx: &Contexte) -> Resultat {
        let brut = jeton.alias.as_deref().unwrap_or(&jeton.texte).replace(['‘', '’'], "'");
        let mot: String = brut.nfkc().map(chiffre_si_besoin).collect();
        let accent = if mot == min(&mot) { None } else { Some(CAP_ACCENTS[usize::from(mot == maj(&mot))]) };
        let (ps, note) = self.mot_dans_lexique(&mot, &jeton.etiquette, accent, ctx);
        if let Some(ps) = ps {
            return (Some(appliquer_accent(&self.ajouter_monnaie(&ps, jeton.monnaie), jeton.accent)), note);
        }
        if Self::est_nombre(&mot, jeton.est_tete) {
            let (ps, note) = self.nombre(&mot, jeton.monnaie, jeton.est_tete, &jeton.drapeaux_nombre);
            return (ps.map(|p| appliquer_accent(&p, jeton.accent)), note);
        }
        (None, None)
    }
}

fn est_versus(mot: &str) -> bool {
    let m = min(mot);
    m == "vs" || m == "vs."
}

/// `re.split(r'[^a-z]+', texte)`.
fn split_non_az(texte: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut debut = 0;
    let mut dans_separateur = false;
    for (i, c) in texte.char_indices() {
        let separe = !c.is_ascii_lowercase();
        if separe && !dans_separateur {
            v.push(&texte[debut..i]);
            dans_separateur = true;
        } else if !separe && dans_separateur {
            debut = i;
            dans_separateur = false;
        }
    }
    if !dans_separateur {
        v.push(&texte[debut..]);
    } else {
        v.push("");
    }
    v
}

/// `Lexicon.numeric_if_needed` : un chiffre exotique (arabe-indien…) devient ASCII ; une fraction reste.
fn chiffre_si_besoin(c: char) -> char {
    const DEBUTS: [u32; 19] = [0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xE50, 0xED0, 0xF20, 0x1040, 0x17E0, 0x1810, 0xFF10];
    let u = c as u32;
    DEBUTS.iter().find(|&&d| (d..d + 10).contains(&u)).and_then(|&d| char::from_digit(u - d, 10)).unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_accents_se_deplacent_devant_la_voyelle_comme_en_python() {
        assert_eq!(appliquer_accent("kæt", Some(2.0)), "kˈæt");
        assert_eq!(appliquer_accent("kæt", Some(0.5)), "kˌæt");
        assert_eq!(appliquer_accent("kˈæt", Some(0.0)), "kˌæt");
        assert_eq!(appliquer_accent("kˌæt", Some(1.0)), "kˈæt");
        assert_eq!(appliquer_accent("kˈæt", Some(-2.0)), "kæt");
        assert_eq!(appliquer_accent("kæt", None), "kæt");
        assert_eq!(appliquer_accent("st", Some(2.0)), "st", "sans voyelle on ne pose rien");
    }

    #[test]
    fn le_decoupage_au_modele_de_re_split_garde_les_bords() {
        assert_eq!(split_non_az("twenty-one"), ["twenty", "one"]);
        assert_eq!(split_non_az("one hundred and one"), ["one", "hundred", "and", "one"]);
        assert_eq!(split_non_az("a, b"), ["a", "b"]);
    }

    #[test]
    fn la_fusion_de_jetons_suit_merge_tokens() {
        let mut a = Jeton::nouveau("Ab", "NN", "");
        a.phonemes = Some("ab".into());
        let mut b = Jeton::nouveau("cd", "NN", " ");
        b.phonemes = Some("cd".into());
        b.avant_espace = true;
        let f = fusionner_jetons(&[a, b], Some(""));
        assert_eq!((f.texte.as_str(), f.phonemes.as_deref(), f.espace.as_str()), ("Abcd", Some("ab cd"), " "));
    }

    #[test]
    fn un_pluriel_un_passe_et_un_participe_suivent_les_regles_de_wiktionary() {
        let l = Lexique { or: HashMap::new(), argent: HashMap::new() };
        assert_eq!(l.pluriel("kæt").as_deref(), Some("kæts"));
        assert_eq!(l.pluriel("bʌs").as_deref(), Some("bʌsᵻz"));
        assert_eq!(l.pluriel("dɔɡ").as_deref(), Some("dɔɡz"));
        assert_eq!(l.passe("wɔk").as_deref(), Some("wɔkt"));
        assert_eq!(l.passe("nid").as_deref(), Some("nidᵻd"));
        assert_eq!(l.participe("wɔk").as_deref(), Some("wɔkɪŋ"));
        assert_eq!(l.participe("hit").as_deref(), Some("hiɾɪŋ"));
    }
}
