//! spaCy `en_core_web_sm` (MIT), calculé à la main : le découpeur de mots (`Tokenizer`) ET
//! l'étiqueteur grammatical (`tok2vec` + `tagger`). misaki lit les étiquettes de spaCy (nom,
//! verbe, article…) pour choisir une prononciation ; Kitten a été entraîné là-dessus, donc on
//! reproduit spaCy lui-même plutôt qu'une approximation à règles.
//!
//! Les modèles viennent de la roue officielle (`tokenizer`, `vocab/lookups.bin`, `tok2vec/model`,
//! `tagger/model`, `tagger/cfg`) et se lisent en MessagePack (voir `kitten_msgpack`). Les tests
//! rejouent `references_anglais.json`, produit par le vrai spaCy 3.8 : mêmes jetons, mêmes
//! étiquettes, mêmes espaces.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use fancy_regex::Regex;

use super::kitten_msgpack::{lire, Valeur};

const ORTH: i128 = 65;
const NORM: i128 = 67;
const LARGEUR: usize = 96;
const MORCEAUX_MAXOUT: usize = 3;
const REMPLISSAGE: usize = 4;
const GRAINES: [u32; 6] = [8, 9, 10, 11, 12, 13];
const EPSILON: f32 = 1e-8;

// ─── LES HACHAGES DE SPACY ───────────────────────────────────────────────────

/// `MurmurHash64A` (graine 1), le `hash_string` de spaCy.
pub fn hachage_pur(s: &str) -> u64 {
    const M: u64 = 0xc6a4a7935bd1e995;
    let d = s.as_bytes();
    let mut h: u64 = 1 ^ (d.len() as u64).wrapping_mul(M);
    let mut blocs = d.chunks_exact(8);
    for b in &mut blocs {
        let mut k = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        k = k.wrapping_mul(M);
        k ^= k >> 47;
        k = k.wrapping_mul(M);
        h ^= k;
        h = h.wrapping_mul(M);
    }
    let reste = blocs.remainder();
    if !reste.is_empty() {
        for (i, o) in reste.iter().enumerate().rev() {
            h ^= u64::from(*o) << (8 * i);
        }
        h = h.wrapping_mul(M);
    }
    h ^= h >> 47;
    h = h.wrapping_mul(M);
    h ^ (h >> 47)
}

fn symboles() -> &'static HashMap<&'static str, u64> {
    static S: OnceLock<HashMap<&'static str, u64>> = OnceLock::new();
    S.get_or_init(|| {
        include_str!("kitten_spacy_symboles.txt")
            .lines()
            .filter_map(|l| {
                let (id, nom) = l.split_once('\t')?;
                Some((nom, id.parse().ok()?))
            })
            .collect()
    })
}

/// `BASE_NORMS` de spaCy : des signes typographiques ramenés à leur forme simple.
fn normes_de_base() -> &'static HashMap<&'static str, &'static str> {
    static S: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    S.get_or_init(|| include_str!("kitten_spacy_normes.txt").lines().filter_map(|l| l.split_once('\t')).collect())
}

/// `StringStore.add` : un nom de symbole (« NN », « I »…) a son identifiant fixe, tout le reste est haché.
pub fn hachage_chaine(s: &str) -> u64 {
    if s.is_empty() {
        return 0;
    }
    symboles().get(s).copied().unwrap_or_else(|| hachage_pur(s))
}

/// `MurmurHash3_x86_128_uint64` de thinc (`ops.hash`) : quatre mots de 32 bits.
fn hachage_clef(valeur: u64, graine: u32) -> [u32; 4] {
    let graine = u64::from(graine);
    let mut h1 = valeur.wrapping_mul(0x87c37b91114253d5).rotate_left(31).wrapping_mul(0x4cf5ad432745937f);
    h1 ^= graine;
    h1 ^= 8;
    let mut h2 = graine ^ 8;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    let melange = |mut h: u64| {
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51afd7ed558ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
        h ^ (h >> 33)
    };
    h1 = melange(h1);
    h2 = melange(h2);
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    [h1 as u32, (h1 >> 32) as u32, h2 as u32, (h2 >> 32) as u32]
}

// ─── LES TRAITS D'UN MOT ─────────────────────────────────────────────────────

/// `str.isspace()` de Python (ajoute les séparateurs U+001C à U+001F).
fn est_blanc(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `word_shape` de spaCy : « Hello3 » → « Xxxxd ».
pub fn forme_du_mot(texte: &str) -> String {
    if texte.chars().count() >= 100 {
        return "LONG".into();
    }
    let (mut sortie, mut dernier, mut suite) = (String::new(), None::<char>, 0);
    for c in texte.chars() {
        let f = if c.is_alphabetic() { if c.is_uppercase() { 'X' } else { 'x' } } else if c.is_numeric() { 'd' } else { c };
        if Some(f) == dernier {
            suite += 1;
        } else {
            suite = 0;
            dernier = Some(f);
        }
        if suite < 4 {
            sortie.push(f);
        }
    }
    sortie
}

fn trois_dernieres(texte: &str) -> String {
    let c: Vec<char> = texte.chars().collect();
    c[c.len().saturating_sub(3)..].iter().collect()
}

/// Un jeton tel que spaCy le rend à misaki.
#[derive(Debug, Clone, PartialEq)]
pub struct JetonSpacy {
    pub texte: String,
    pub espace: bool,
    /// La forme normalisée imposée par une règle spéciale (« n't » → « not »).
    pub norme: Option<String>,
}

impl JetonSpacy {
    fn nouveau(texte: &str) -> JetonSpacy {
        JetonSpacy { texte: texte.to_string(), espace: false, norme: None }
    }
}

// ─── LE DÉCOUPEUR ────────────────────────────────────────────────────────────

/// `\uXXXX` et `\UXXXXXXXX` de Python → `\x{…}` de Rust.
fn adapter_motif(p: &str) -> String {
    let c: Vec<char> = p.chars().collect();
    let mut s = String::with_capacity(p.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            let n = match c[i + 1] {
                'u' => 4,
                'U' => 8,
                _ => 0,
            };
            if n > 0 && i + 2 + n <= c.len() && c[i + 2..i + 2 + n].iter().all(char::is_ascii_hexdigit) {
                s.push_str(&format!("\\x{{{}}}", c[i + 2..i + 2 + n].iter().collect::<String>()));
                i += 2 + n;
                continue;
            }
            s.push(c[i]);
            s.push(c[i + 1]);
            i += 2;
            continue;
        }
        s.push(c[i]);
        i += 1;
    }
    s
}

fn compiler(nom: &str, p: &str) -> Result<Regex, String> {
    Regex::new(&adapter_motif(p)).map_err(|e| format!("motif {nom} du découpeur : {e}"))
}

#[derive(Debug)]
pub struct Decoupeur {
    prefixe: Regex,
    suffixe: Regex,
    infixe: Regex,
    url: Option<Regex>,
    regles: HashMap<String, Vec<(String, Option<String>)>>,
    /// Règles à repérer APRÈS coup dans la suite de jetons : `(clé, jetons du motif)`.
    motifs: Vec<(String, Vec<String>)>,
    normes: HashMap<u64, String>,
}

impl Decoupeur {
    pub fn charger(fichier_decoupeur: &[u8], fichier_lexemes: &[u8]) -> Result<Decoupeur, String> {
        let t = lire(fichier_decoupeur)?;
        let motif = |nom: &str| -> Result<&str, String> { t.cle(nom).and_then(Valeur::texte).ok_or_else(|| format!("découpeur sans {nom}")) };
        let prefixe = compiler("prefix_search", motif("prefix_search")?)?;
        let suffixe = compiler("suffix_search", motif("suffix_search")?)?;
        let infixe = compiler("infix_finditer", motif("infix_finditer")?)?;
        let url = match t.cle("url_match") {
            Some(Valeur::Texte(p)) => Some(compiler("url_match", p)?),
            _ => None,
        };
        if matches!(t.cle("token_match"), Some(Valeur::Texte(_))) {
            return Err("token_match n'est pas pris en charge".into());
        }
        let mut regles = HashMap::new();
        for (cle, jetons) in t.cle("exceptions").and_then(Valeur::carte).ok_or("découpeur sans exceptions")? {
            let cle = cle.texte().ok_or("clé d'exception inattendue")?.to_string();
            let mut pieces = Vec::new();
            for j in jetons.liste().ok_or("exception inattendue")? {
                let orth = j.entier(ORTH).and_then(Valeur::texte).ok_or("exception sans ORTH")?.to_string();
                pieces.push((orth, j.entier(NORM).and_then(Valeur::texte).map(str::to_owned)));
            }
            if pieces.iter().map(|(o, _)| o.as_str()).collect::<String>() != cle {
                return Err(format!("exception « {cle} » incohérente"));
            }
            regles.insert(cle, pieces);
        }
        let mut normes = HashMap::new();
        let l = lire(fichier_lexemes)?;
        for (k, v) in l.cle("lexeme_norm").and_then(Valeur::carte).ok_or("lookups sans lexeme_norm")? {
            if let (Valeur::Entier(k), Some(n)) = (k, v.texte()) {
                normes.insert(u64::try_from(*k).map_err(|_| "clé de lexème hors limites")?, n.to_string());
            }
        }
        let mut d = Decoupeur { prefixe, suffixe, infixe, url, regles, motifs: Vec::new(), normes };
        let mut cles: Vec<String> = d.regles.keys().cloned().collect();
        cles.sort();
        for cle in cles {
            let a_un_affixe = d.trouver_prefixe(&cle) != 0 || d.trouver_suffixe(&cle) != 0 || d.infixes(&cle).next().is_some();
            if a_un_affixe || cle.contains(' ') {
                let motif: Vec<String> = d.decouper(&cle, false).into_iter().map(|j| j.texte).collect();
                d.motifs.push((cle, motif));
            }
        }
        Ok(d)
    }

    fn trouver_prefixe(&self, s: &str) -> usize {
        self.prefixe.find(s).ok().flatten().filter(|m| m.start() == 0).map_or(0, |m| m.end())
    }

    fn trouver_suffixe(&self, s: &str) -> usize {
        self.suffixe.find(s).ok().flatten().map_or(0, |m| m.end() - m.start())
    }

    fn infixes<'a>(&'a self, s: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
        self.infixe.find_iter(s).filter_map(Result::ok).map(|m| (m.start(), m.end()))
    }

    fn regle_pour(&self, s: &str, avec_regles: bool) -> Option<&Vec<(String, Option<String>)>> {
        if avec_regles { self.regles.get(s) } else { None }
    }

    fn pousser_regle(&self, regle: &[(String, Option<String>)], jetons: &mut Vec<JetonSpacy>) {
        jetons.extend(regle.iter().map(|(o, n)| JetonSpacy { texte: o.clone(), espace: false, norme: n.clone() }));
    }

    /// `Tokenizer._tokenize_affixes`.
    fn decouper(&self, texte: &str, avec_regles: bool) -> Vec<JetonSpacy> {
        let mut jetons: Vec<JetonSpacy> = Vec::new();
        let Some(premier) = texte.chars().next() else { return jetons };
        let (mut debut, mut dans_blancs) = (0usize, est_blanc(premier));
        let fin = texte.len();
        let mut i = 0usize;
        for (pos, c) in texte.char_indices() {
            i = pos;
            if est_blanc(c) != dans_blancs {
                if debut < i {
                    self.jeton_ou_regle(&texte[debut..i], &mut jetons, avec_regles);
                }
                if c == ' ' {
                    if let Some(d) = jetons.last_mut() {
                        d.espace = true;
                    }
                    debut = i + 1;
                } else {
                    debut = i;
                }
                dans_blancs = !dans_blancs;
            }
        }
        let _ = i;
        if debut < fin {
            self.jeton_ou_regle(&texte[debut..], &mut jetons, avec_regles);
            if let Some(d) = jetons.last_mut() {
                d.espace = texte.ends_with(' ') && !dans_blancs;
            }
        }
        jetons
    }

    fn jeton_ou_regle(&self, morceau: &str, jetons: &mut Vec<JetonSpacy>, avec_regles: bool) {
        if let Some(r) = self.regle_pour(morceau, avec_regles) {
            self.pousser_regle(r, jetons);
            return;
        }
        let (mut prefixes, mut suffixes): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        let reste = self.separer_affixes(morceau, &mut prefixes, &mut suffixes, avec_regles);
        self.attacher(&reste, prefixes, suffixes, jetons, avec_regles);
    }

    /// `_split_affixes` : retire préfixes et suffixes, rend ce qui reste.
    fn separer_affixes(&self, morceau: &str, prefixes: &mut Vec<String>, suffixes: &mut Vec<String>, avec_regles: bool) -> String {
        let mut s = morceau.to_string();
        let mut derniere_taille = 0usize;
        while !s.is_empty() && s.len() != derniere_taille {
            if self.regle_pour(&s, avec_regles).is_some() {
                break;
            }
            derniere_taille = s.len();
            let pre = self.trouver_prefixe(&s);
            let (mut prefixe, mut sans_prefixe) = (String::new(), String::new());
            if pre != 0 {
                prefixe = s[..pre].to_string();
                sans_prefixe = s[pre..].to_string();
                if !sans_prefixe.is_empty() && self.regle_pour(&sans_prefixe, avec_regles).is_some() {
                    prefixes.push(prefixe);
                    return sans_prefixe;
                }
            }
            let suf = self.trouver_suffixe(&s[pre..]);
            let (mut suffixe, mut sans_suffixe) = (String::new(), String::new());
            if suf != 0 {
                suffixe = s[s.len() - suf..].to_string();
                sans_suffixe = s[..s.len() - suf].to_string();
                if !sans_suffixe.is_empty() && self.regle_pour(&sans_suffixe, avec_regles).is_some() {
                    suffixes.push(suffixe);
                    return sans_suffixe;
                }
            }
            if pre != 0 && suf != 0 && pre + suf <= s.len() {
                s = s[pre..s.len() - suf].to_string();
                prefixes.push(prefixe);
                suffixes.push(suffixe);
            } else if pre != 0 {
                s = sans_prefixe;
                prefixes.push(prefixe);
            } else if suf != 0 {
                s = sans_suffixe;
                suffixes.push(suffixe);
            }
        }
        s
    }

    /// `_attach_tokens`.
    fn attacher(&self, reste: &str, prefixes: Vec<String>, suffixes: Vec<String>, jetons: &mut Vec<JetonSpacy>, avec_regles: bool) {
        jetons.extend(prefixes.iter().map(|p| JetonSpacy::nouveau(p)));
        if !reste.is_empty() {
            if let Some(r) = self.regle_pour(reste, avec_regles) {
                self.pousser_regle(r, jetons);
            } else if self.url.as_ref().is_some_and(|u| u.find(reste).ok().flatten().is_some_and(|m| m.start() == 0)) {
                jetons.push(JetonSpacy::nouveau(reste));
            } else {
                let infixes: Vec<(usize, usize)> = self.infixes(reste).collect();
                if infixes.is_empty() {
                    jetons.push(JetonSpacy::nouveau(reste));
                } else {
                    let mut debut = 0;
                    for (a, b) in infixes {
                        if a == 0 {
                            continue;
                        }
                        if a != debut {
                            jetons.push(JetonSpacy::nouveau(&reste[debut..a]));
                        }
                        if a != b {
                            jetons.push(JetonSpacy::nouveau(&reste[a..b]));
                        }
                        debut = b;
                    }
                    if debut < reste.len() {
                        jetons.push(JetonSpacy::nouveau(&reste[debut..]));
                    }
                }
            }
        }
        jetons.extend(suffixes.iter().rev().map(|s| JetonSpacy::nouveau(s)));
    }

    /// `_apply_special_cases` : les règles à affixes, repérées dans la suite de jetons.
    fn appliquer_les_regles(&self, jetons: Vec<JetonSpacy>) -> Vec<JetonSpacy> {
        let n = jetons.len();
        let mut trouvailles: Vec<(usize, usize)> = Vec::new();
        for (_, motif) in &self.motifs {
            let m = motif.len();
            if m == 0 || m > n {
                continue;
            }
            for debut in 0..=n - m {
                if (0..m).all(|k| jetons[debut + k].texte == motif[k]) {
                    trouvailles.push((debut, debut + m));
                }
            }
        }
        if trouvailles.is_empty() {
            return jetons;
        }
        trouvailles.sort_by(|a, b| (a.1 - a.0).cmp(&(b.1 - b.0)).then(b.0.cmp(&a.0)));
        let mut vus: HashSet<usize> = HashSet::new();
        let mut gardees: Vec<(usize, usize)> = Vec::new();
        for &(d, f) in trouvailles.iter().rev() {
            if !vus.contains(&d) && !vus.contains(&(f - 1)) {
                gardees.push((d, f));
            }
            vus.extend(d..f);
        }
        gardees.sort_unstable();
        let mut sortie = Vec::with_capacity(n);
        let mut i = 0;
        let mut suivantes = gardees.into_iter().peekable();
        while i < n {
            if suivantes.peek().is_some_and(|(d, _)| *d == i) {
                let (d, f) = suivantes.next().unwrap_or((i, i + 1));
                let mut texte = String::new();
                for (k, j) in jetons[d..f].iter().enumerate() {
                    texte.push_str(&j.texte);
                    if k + 1 < f - d && j.espace {
                        texte.push(' ');
                    }
                }
                match self.regles.get(&texte) {
                    Some(regle) => {
                        let dernier_espace = jetons[f - 1].espace;
                        let debut_sortie = sortie.len();
                        self.pousser_regle(regle, &mut sortie);
                        if let Some(l) = sortie[debut_sortie..].last_mut() {
                            l.espace = dernier_espace;
                        }
                    }
                    None => sortie.extend(jetons[d..f].iter().cloned()),
                }
                i = f;
            } else {
                sortie.push(jetons[i].clone());
                i += 1;
            }
        }
        sortie
    }

    /// Le texte en jetons, comme `nlp.make_doc`.
    pub fn jetons(&self, texte: &str) -> Vec<JetonSpacy> {
        self.appliquer_les_regles(self.decouper(texte, true))
    }

    /// `NORM` d'un jeton : celui de la règle, sinon `BASE_NORMS` (« € » → « $ »), sinon la table des
    /// lexèmes, sinon les minuscules.
    pub fn norme(&self, j: &JetonSpacy) -> String {
        j.norme
            .clone()
            .or_else(|| normes_de_base().get(j.texte.as_str()).map(|n| (*n).to_string()))
            .or_else(|| self.normes.get(&hachage_pur(&j.texte)).cloned())
            .unwrap_or_else(|| j.texte.to_lowercase())
    }
}

// ─── L'ÉTIQUETEUR ────────────────────────────────────────────────────────────

#[derive(Debug)]
struct Maxout {
    sorties: usize,
    entrees: usize,
    w: Vec<f32>,
    b: Vec<f32>,
}

#[derive(Debug)]
struct NormeDeCouche {
    g: Vec<f32>,
    b: Vec<f32>,
}

#[derive(Debug)]
struct Bloc {
    maxout: Maxout,
    norme: NormeDeCouche,
}

#[derive(Debug)]
pub struct Etiqueteur {
    plongements: Vec<(usize, Vec<f32>)>,
    entree: Bloc,
    blocs: Vec<Bloc>,
    w: Vec<f32>,
    b: Vec<f32>,
    etiquettes: Vec<String>,
}

fn maxout_de(forme: &[usize], w: Vec<f32>, b: (Vec<usize>, Vec<f32>)) -> Result<Maxout, String> {
    if forme.len() != 3 || forme[0] != LARGEUR || forme[1] != MORCEAUX_MAXOUT || b.0 != [LARGEUR, MORCEAUX_MAXOUT] {
        return Err(format!("couche maxout de forme inattendue : {forme:?}"));
    }
    Ok(Maxout { sorties: LARGEUR, entrees: forme[2], w, b: b.1 })
}

impl Etiqueteur {
    pub fn charger(modele_tok2vec: &[u8], modele_etiqueteur: &[u8], config_etiqueteur: &str) -> Result<Etiqueteur, String> {
        let params = |octets: &[u8]| -> Result<Vec<Valeur>, String> {
            let v = lire(octets)?;
            Ok(v.cle("params").and_then(Valeur::liste).ok_or("modèle sans params")?.iter().filter(|p| p.carte().is_some_and(|c| !c.is_empty())).cloned().collect())
        };
        let tok = params(modele_tok2vec)?;
        let tab = |p: &Valeur, nom: &str| p.cle(nom).and_then(Valeur::tableau_f32).ok_or_else(|| format!("tableau {nom} absent ou illisible"));
        if tok.len() != 6 + 2 + 8 {
            return Err(format!("tok2vec : {} jeux de paramètres au lieu de 16", tok.len()));
        }
        let mut plongements = Vec::new();
        for p in &tok[..6] {
            let (forme, v) = tab(p, "E")?;
            if forme.len() != 2 || forme[0] == 0 || forme[1] != LARGEUR {
                return Err("plongement de forme inattendue".into());
            }
            plongements.push((forme[0], v));
        }
        let bloc = |m: &Valeur, n: &Valeur| -> Result<Bloc, String> {
            let (forme, w) = tab(m, "W")?;
            let maxout = maxout_de(&forme, w, tab(m, "b")?)?;
            let (gf, g) = tab(n, "G")?;
            let (bf, b) = tab(n, "b")?;
            if gf != [LARGEUR] || bf != [LARGEUR] {
                return Err("normalisation de forme inattendue".into());
            }
            Ok(Bloc { maxout, norme: NormeDeCouche { g, b } })
        };
        let entree = bloc(&tok[6], &tok[7])?;
        if entree.maxout.entrees != 6 * LARGEUR {
            return Err("première couche maxout de forme inattendue".into());
        }
        let blocs = (0..4).map(|k| bloc(&tok[8 + 2 * k], &tok[9 + 2 * k])).collect::<Result<Vec<_>, _>>()?;
        if blocs.iter().any(|b| b.maxout.entrees != 3 * LARGEUR) {
            return Err("couche maxout du codeur de forme inattendue".into());
        }
        let etiq = params(modele_etiqueteur)?;
        let [sortie] = etiq.as_slice() else { return Err("étiqueteur : un seul jeu de paramètres est attendu".into()) };
        let (wf, w) = tab(sortie, "W")?;
        let (_, b) = tab(sortie, "b")?;
        let cfg: serde_json::Value = serde_json::from_str(config_etiqueteur).map_err(|e| format!("configuration de l'étiqueteur illisible : {e}"))?;
        let etiquettes: Vec<String> = cfg["labels"].as_array().ok_or("étiqueteur sans labels")?.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        if etiquettes.is_empty() || wf != [etiquettes.len(), LARGEUR] || b.len() != etiquettes.len() {
            return Err("tête de l'étiqueteur de forme inattendue".into());
        }
        Ok(Etiqueteur { plongements, entree, blocs, w, b, etiquettes })
    }

    fn maxout(m: &Maxout, x: &[f32], n: usize) -> Vec<f32> {
        let mut sortie = vec![0.0; n * m.sorties];
        for i in 0..n {
            let ligne = &x[i * m.entrees..(i + 1) * m.entrees];
            for o in 0..m.sorties {
                let mut meilleur = f32::NEG_INFINITY;
                for p in 0..MORCEAUX_MAXOUT {
                    let r = o * MORCEAUX_MAXOUT + p;
                    let poids = &m.w[r * m.entrees..(r + 1) * m.entrees];
                    let v: f32 = poids.iter().zip(ligne).map(|(a, b)| a * b).sum::<f32>() + m.b[r];
                    meilleur = meilleur.max(v);
                }
                sortie[i * m.sorties + o] = meilleur;
            }
        }
        sortie
    }

    fn normer(c: &NormeDeCouche, x: &mut [f32]) {
        for ligne in x.chunks_exact_mut(LARGEUR) {
            let moyenne = ligne.iter().sum::<f32>() / LARGEUR as f32;
            let variance = ligne.iter().map(|v| (v - moyenne).powi(2)).sum::<f32>() / LARGEUR as f32;
            let echelle = 1.0 / (variance + EPSILON).sqrt();
            for (i, v) in ligne.iter_mut().enumerate() {
                *v = (*v - moyenne) * echelle * c.g[i] + c.b[i];
            }
        }
    }

    fn fenetre(x: &[f32], n: usize) -> Vec<f32> {
        let mut s = vec![0.0; n * 3 * LARGEUR];
        for i in 0..n {
            let ligne = &mut s[i * 3 * LARGEUR..(i + 1) * 3 * LARGEUR];
            if i > 0 {
                ligne[..LARGEUR].copy_from_slice(&x[(i - 1) * LARGEUR..i * LARGEUR]);
            }
            ligne[LARGEUR..2 * LARGEUR].copy_from_slice(&x[i * LARGEUR..(i + 1) * LARGEUR]);
            if i + 1 < n {
                ligne[2 * LARGEUR..].copy_from_slice(&x[(i + 1) * LARGEUR..(i + 2) * LARGEUR]);
            }
        }
        s
    }

    /// Les étiquettes de `jetons` ; chaque jeton donne `(texte, norme, espace)`.
    pub fn etiqueter(&self, jetons: &[(String, String, bool)]) -> Vec<String> {
        let n = jetons.len();
        if n == 0 {
            return Vec::new();
        }
        let mut x = vec![0.0f32; n * 6 * LARGEUR];
        for (i, (texte, norme, espace)) in jetons.iter().enumerate() {
            let traits: [u64; 6] = [
                hachage_chaine(norme),
                hachage_chaine(&texte.chars().take(1).collect::<String>()),
                hachage_chaine(&trois_dernieres(texte)),
                hachage_chaine(&forme_du_mot(texte)),
                u64::from(*espace),
                u64::from(!texte.is_empty() && texte.chars().all(est_blanc)),
            ];
            for (c, (lignes, table)) in self.plongements.iter().enumerate() {
                for cle in hachage_clef(traits[c], GRAINES[c]) {
                    let r = cle as usize % lignes;
                    for (d, v) in table[r * LARGEUR..(r + 1) * LARGEUR].iter().enumerate() {
                        x[i * 6 * LARGEUR + c * LARGEUR + d] += v;
                    }
                }
            }
        }
        let mut h = Self::maxout(&self.entree.maxout, &x, n);
        Self::normer(&self.entree.norme, &mut h);
        let total = n + 2 * REMPLISSAGE;
        let mut r = vec![0.0f32; total * LARGEUR];
        r[REMPLISSAGE * LARGEUR..(REMPLISSAGE + n) * LARGEUR].copy_from_slice(&h);
        for b in &self.blocs {
            let mut y = Self::maxout(&b.maxout, &Self::fenetre(&r, total), total);
            Self::normer(&b.norme, &mut y);
            r.iter_mut().zip(&y).for_each(|(a, b)| *a += b);
        }
        (0..n)
            .map(|i| {
                let v = &r[(REMPLISSAGE + i) * LARGEUR..(REMPLISSAGE + i + 1) * LARGEUR];
                let meilleur = (0..self.etiquettes.len())
                    .map(|k| (k, self.w[k * LARGEUR..(k + 1) * LARGEUR].iter().zip(v).map(|(a, b)| a * b).sum::<f32>() + self.b[k]))
                    .fold((0, f32::NEG_INFINITY), |m, (k, s)| if s > m.1 { (k, s) } else { m });
                self.etiquettes[meilleur.0].clone()
            })
            .collect()
    }
}

/// Le pipeline : découpage puis étiquettes. Rend `(texte, étiquette, espace après)` par jeton.
#[derive(Debug)]
pub struct Spacy {
    pub decoupeur: Decoupeur,
    pub etiqueteur: Etiqueteur,
}

impl Spacy {
    pub fn analyser(&self, texte: &str) -> Vec<(String, String, String)> {
        let jetons = self.decoupeur.jetons(texte);
        let entrees: Vec<(String, String, bool)> = jetons.iter().map(|j| (j.texte.clone(), self.decoupeur.norme(j), j.espace)).collect();
        self.etiqueteur.etiqueter(&entrees).into_iter().zip(jetons).map(|(e, j)| (j.texte, e, if j.espace { " ".into() } else { String::new() })).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_hachages_sont_ceux_de_spacy_et_de_thinc() {
        assert_eq!(hachage_pur("hello"), 5983625672228268878);
        assert_eq!(hachage_pur("because"), 16950148841647037698);
        assert_eq!(hachage_pur("résumé"), 7545801987643780203);
        assert_eq!(hachage_chaine("NOUN"), symboles()["NOUN"], "un symbole garde son identifiant");
        assert_ne!(hachage_chaine("hello"), 0);
        assert_eq!(hachage_chaine(""), 0);
    }

    #[test]
    fn la_forme_d_un_mot_tasse_les_repetitions() {
        assert_eq!(forme_du_mot("Hello3"), "Xxxxxd");
        assert_eq!(forme_du_mot("aaaaaaaa"), "xxxx");
        assert_eq!(forme_du_mot("U.S."), "X.X.");
        assert_eq!(forme_du_mot(&"x".repeat(100)), "LONG");
    }

    #[test]
    fn un_motif_python_avec_des_echappements_unicode_devient_un_motif_rust() {
        let (barre, python) = ('\\', |hex: &str| format!("{}u{hex}", '\\'));
        let entree = format!("[{}{}]|{}U0001F600|{barre}d|{barre}{barre}u", python("00A6"), python("00A9"), barre);
        let attendu = format!("[{b}x{{00A6}}{b}x{{00A9}}]|{b}x{{0001F600}}|{b}d|{b}{b}u", b = barre);
        assert_eq!(adapter_motif(&entree), attendu);
    }

    fn dossier_du_modele() -> Option<std::path::PathBuf> {
        Some(std::path::PathBuf::from(std::env::var_os("NEURADESK_SPACY_DIR")?))
    }

    fn charger_spacy() -> Option<Spacy> {
        let d = dossier_du_modele()?;
        let lire_fichier = |n: &str| std::fs::read(d.join(n)).ok();
        Some(Spacy {
            decoupeur: Decoupeur::charger(&lire_fichier("tokenizer")?, &lire_fichier("lookups.bin")?).map_err(|e| panic!("{e}")).ok()?,
            etiqueteur: Etiqueteur::charger(&lire_fichier("tok2vec_model")?, &lire_fichier("tagger_model")?, &String::from_utf8(lire_fichier("tagger_cfg")?).ok()?).map_err(|e| panic!("{e}")).ok()?,
        })
    }

    fn comparer(spacy: &Spacy, cas: &serde_json::Value, champ: &str, entree: &str) -> Vec<String> {
        let mut faux = Vec::new();
        for p in cas.as_array().unwrap() {
            let texte = p[entree].as_str().unwrap();
            let attendu: Vec<(String, String, String)> = p[champ].as_array().unwrap().iter().map(|j| (j[0].as_str().unwrap().into(), j[1].as_str().unwrap().into(), j[2].as_str().unwrap().into())).collect();
            let obtenu = spacy.analyser(texte);
            if obtenu != attendu {
                let d = obtenu.iter().zip(&attendu).position(|(a, b)| a != b).unwrap_or(obtenu.len().min(attendu.len()));
                faux.push(format!("{texte:?}\n   premier écart au jeton {d} : obtenu {:?} / attendu {:?}", obtenu.get(d), attendu.get(d)));
            }
        }
        faux
    }

    /// ⭐ Jetons, étiquettes et espaces de spaCy 3.8 sur 619 phrases normalisées et 33 textes difficiles.
    #[test]
    #[ignore = "demande NEURADESK_SPACY_DIR (tokenizer, lookups.bin, tok2vec_model, tagger_model, tagger_cfg extraits de la roue)"]
    fn le_pipeline_rend_les_jetons_et_les_etiquettes_de_spacy() {
        let spacy = charger_spacy().expect("NEURADESK_SPACY_DIR");
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_anglais.json")).unwrap();
        let mut faux = comparer(&spacy, &refs["bruts"], "jetons", "texte");
        let bruts = faux.len();
        // Les phrases du corpus : spaCy a vu le texte normalisé puis prétraité par misaki.
        for p in refs["phrases"].as_array().unwrap() {
            let (texte, _, _) = super::super::kitten_misaki::preparer(p["norme"].as_str().unwrap());
            let attendu: Vec<(String, String, String)> = p["jetons"].as_array().unwrap().iter().map(|j| (j[0].as_str().unwrap().into(), j[1].as_str().unwrap().into(), j[2].as_str().unwrap().into())).collect();
            let obtenu = spacy.analyser(&texte);
            if obtenu != attendu {
                let d = obtenu.iter().zip(&attendu).position(|(a, b)| a != b).unwrap_or(obtenu.len().min(attendu.len()));
                faux.push(format!("{texte:?}\n   premier écart au jeton {d} : obtenu {:?} / attendu {:?}", obtenu.get(d), attendu.get(d)));
            }
        }
        eprintln!("{} textes faux dont {bruts} difficiles", faux.len());
        assert!(faux.is_empty(), "{} textes faux ({bruts} difficiles) :\n{}", faux.len(), faux.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
    }
}
