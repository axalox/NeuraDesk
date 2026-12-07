//! L'ÉVALUATEUR de la calculatrice : découpe, grammaire, variables et fonctions
//! de l'utilisateur. Les nombres sont ceux de `calcul_nombre` (haute précision),
//! les fonctions celles de `calcul_fonctions`.
//!
//! **L'ÉVALUATION VIT ICI, PAS DANS LA PAGE** : pas d'`eval` JavaScript sur une
//! saisie, et la grammaire se teste.
//!
//! LA GRAMMAIRE (priorités croissantes) :
//! - `|` `or` ; `xor` ; `&` `and` ; `<<` `>>` `shl` `shr` (sur des ENTIERS) ;
//! - `+ -` ; `a ± b%` vaut `a ± a×b/100` (la convention des calculatrices :
//!   `200 + 10%` = 220) ; un `%` ailleurs divise par 100 ;
//! - `* / × ÷ mod` et la multiplication IMPLICITE (`2π`, `3(1+1)`, `2 sin 30`) ;
//! - `-` et `+` unaires — `-2^2` = −4 ; `^`, associatif à droite (`2^3^2` = 512) ;
//! - les suffixes `!`, `%`, `²` ;
//! - nombres (virgule OU point décimal, exposant `1,5e3`, `0xFF`, `0b1010`,
//!   `0o17`), parenthèses, `√`, fonctions (`;` sépare les arguments : la
//!   VIRGULE reste le séparateur décimal), constantes, variables.
//!
//! Nombres COMPLEXES (`3+4j`, `j` et `i`), voir `calcul_complexe` ; dérivée et
//! intégrale NUMÉRIQUES (`diff`, `integral`), voir `calcul_analyse`.
//!
//! `x = 5` définit une variable, `f(x;y) = x^2+y` une fonction.

use std::collections::BTreeMap;

use astro_float_num::BigFloat;

use crate::win32::calcul_analyse;
use crate::win32::calcul_complexe::Val;
use crate::win32::calcul_fonctions;
use crate::win32::calcul_symbolique;
use crate::win32::calcul_nombre::{avec_ctx, Base, Ctx, Notation};
use crate::win32::calculatrice::Angle;

/// Imbrication maximale des fonctions de l'utilisateur (une récursion sans fin
/// est refusée, pas suivie).
const PROFONDEUR_MAX: usize = 40;
/// Noms qu'une définition ne peut pas prendre.
pub(crate) const MOTS_OPERATEURS: &[&str] = &["and", "or", "xor", "shl", "shr", "mod"];
pub(crate) const RESERVES: &[&str] = &["pi", "π", "e", "ans", "i", "j"];

/// (nom, valeur, titre) — les constantes que la page propose.
pub const CONSTANTES: &[(&str, &str, &str)] = &[
    ("phi", "1.6180339887498948482045868343656381177203091798058", "Nombre d'or"),
    ("lumiere", "299792458", "Vitesse de la lumière, m/s"),
    ("planck", "6.62607015e-34", "Constante de Planck, J·s"),
    ("boltzmann", "1.380649e-23", "Constante de Boltzmann, J/K"),
    ("avogadro", "6.02214076e23", "Nombre d'Avogadro, 1/mol"),
    ("charge", "1.602176634e-19", "Charge élémentaire, C"),
    ("gaz", "8.31446261815324", "Constante des gaz parfaits, J/(mol·K)"),
    ("gravitation", "6.6743e-11", "Constante gravitationnelle, m³/(kg·s²)"),
    ("pesanteur", "9.80665", "Pesanteur normale, m/s²"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct FonctionUtilisateur {
    pub parametres: Vec<String>,
    pub corps: String,
}

/// Ce que l'utilisateur a défini : valeurs en texte relisible (`calcul_nombre::texte_brut`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Definitions {
    pub variables: BTreeMap<String, String>,
    pub fonctions: BTreeMap<String, FonctionUtilisateur>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Definition {
    Variable(String, String),
    Fonction(String, FonctionUtilisateur),
}

#[derive(Clone, Debug, Default)]
pub struct Reglages {
    pub chiffres: usize,
    pub notation: Notation,
    pub base: Base,
}

impl Reglages {
    pub fn nouveau() -> Self {
        Reglages { chiffres: crate::win32::calcul_nombre::CHIFFRES_DEFAUT, ..Default::default() }
    }
}

/// Le résultat d'une ligne.
#[derive(Clone, Debug, PartialEq)]
pub struct Sortie {
    /// Ce qui s'affiche (et se relit).
    pub affichage: String,
    /// La valeur à pleine précision — `ans` en prend ce texte.
    pub brut: String,
    pub definition: Option<Definition>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Jeton {
    Nombre(String),
    Nom(String),
    Op(char),
    Ouvrante,
    Fermante,
    PointVirgule,
    Egal,
}

fn est_operateur(c: char) -> bool {
    matches!(c, '+' | '-' | '−' | '*' | '×' | '·' | '/' | '÷' | '^' | '!' | '%' | '²' | '√' | '&' | '|')
}

/// `0xFF`, `0b101`, `0o17` : la base et la longueur du préfixe, s'il y en a un.
fn litteral_en_base(chars: &[char], i: usize) -> Option<(u32, usize)> {
    if chars[i] != '0' {
        return None;
    }
    let base = match chars.get(i + 1)? {
        'x' | 'X' => 16,
        'b' | 'B' => 2,
        'o' | 'O' => 8,
        _ => return None,
    };
    chars.get(i + 2).is_some_and(|c| c.is_digit(base)).then_some((base, 2))
}

/// Découpe `texte`. Les opérateurs typographiques sont ramenés à l'ASCII.
pub(crate) fn decouper(texte: &str) -> Result<Vec<Jeton>, String> {
    let chars: Vec<char> = texte.chars().collect();
    let mut jetons = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if let Some((base, prefixe)) = litteral_en_base(&chars, i) {
            let debut = i + prefixe;
            i = debut;
            while i < chars.len() && chars[i].is_digit(base) {
                i += 1;
            }
            let chiffres: String = chars[debut..i].iter().collect();
            let valeur = u128::from_str_radix(&chiffres, base).map_err(|_| "nombre trop grand".to_string())?;
            jetons.push(Jeton::Nombre(valeur.to_string()));
        } else if c.is_ascii_digit() || ((c == ',' || c == '.') && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let debut = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == ',' || chars[i] == '.') {
                i += 1;
            }
            // Un exposant : `e` suivi d'un chiffre, ou d'un signe PUIS d'un chiffre.
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let signe = matches!(chars.get(i + 1), Some('+' | '-'));
                let premier = if signe { i + 2 } else { i + 1 };
                if chars.get(premier).is_some_and(char::is_ascii_digit) {
                    i = premier;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let brut: String = chars[debut..i].iter().collect::<String>().replace(',', ".");
            let (mantisse, _) = brut.split_once(['e', 'E']).unwrap_or((&brut, ""));
            if mantisse.matches('.').count() > 1 {
                return Err(format!("nombre mal formé : {}", chars[debut..i].iter().collect::<String>()));
            }
            jetons.push(Jeton::Nombre(if brut.starts_with('.') { format!("0{brut}") } else { brut }));
        } else if c.is_alphabetic() && c != '²' {
            let debut = i;
            while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '_') {
                i += 1;
            }
            jetons.push(Jeton::Nom(chars[debut..i].iter().collect::<String>().to_lowercase()));
        } else if c == '(' {
            jetons.push(Jeton::Ouvrante);
            i += 1;
        } else if c == ')' {
            jetons.push(Jeton::Fermante);
            i += 1;
        } else if c == ';' {
            jetons.push(Jeton::PointVirgule);
            i += 1;
        } else if c == '=' {
            jetons.push(Jeton::Egal);
            i += 1;
        } else if (c == '<' || c == '>') && chars.get(i + 1) == Some(&c) {
            jetons.push(Jeton::Op(if c == '<' { '«' } else { '»' }));
            i += 2;
        } else if est_operateur(c) {
            jetons.push(Jeton::Op(match c {
                '−' => '-',
                '×' | '·' => '*',
                '÷' => '/',
                autre => autre,
            }));
            i += 1;
        } else {
            return Err(format!("caractère inattendu : « {c} »"));
        }
    }
    Ok(jetons)
}

/// Un terme, et s'il s'agissait d'un POURCENTAGE nu (`10%`) — voir `somme`.
struct Terme {
    valeur: Val,
    pourcentage: bool,
}

impl Terme {
    fn simple(valeur: Val) -> Self {
        Terme { valeur, pourcentage: false }
    }
}

/// Dérivée et intégrale : leurs arguments NE s'évaluent PAS d'avance.
pub(crate) const SPECIALES: &[&str] = &["diff", "derive", "integral", "integrale"];

type Locales = [(String, Val)];

struct Analyseur<'a, 'b> {
    ctx: &'a mut Ctx<'b>,
    jetons: &'a [Jeton],
    pos: usize,
    angle: Angle,
    ans: &'a Val,
    defs: &'a Definitions,
    /// Les paramètres de la fonction de l'utilisateur en cours, et la variable d'une dérivée.
    locales: &'a Locales,
    profondeur: usize,
}

type Rendu = Result<Val, String>;

/// Évalue TOUS les `jetons` : un reste est une erreur.
fn evaluer_en(ctx: &mut Ctx<'_>, jetons: &[Jeton], angle: Angle, ans: &Val, defs: &Definitions, locales: &Locales, profondeur: usize) -> Rendu {
    if profondeur > PROFONDEUR_MAX {
        return Err("calcul trop imbriqué".into());
    }
    Analyseur { ctx, jetons, pos: 0, angle, ans, defs, locales, profondeur }.tout_evaluer()
}

/// Relit un texte BRUT (`1e0-2e0j`) rangé dans une variable ou dans `ans`.
fn lire_brut(ctx: &mut Ctx<'_>, texte: &str) -> Rendu {
    let jetons = decouper(texte)?;
    let zero = Val::reel(ctx.zero());
    evaluer_en(ctx, &jetons, Angle::Degres, &zero, &Definitions::default(), &[], 0)
}

impl Analyseur<'_, '_> {
    fn courant(&self) -> Option<&Jeton> {
        self.jetons.get(self.pos)
    }

    fn est_op(&self, op: char) -> bool {
        self.courant() == Some(&Jeton::Op(op))
    }

    /// Un opérateur binaire de ce niveau : un des symboles OU un des mots.
    fn binaire(&mut self, symboles: &[char], mots: &[&str]) -> Option<String> {
        let trouve = match self.courant()? {
            Jeton::Op(op) if symboles.contains(op) => op.to_string(),
            Jeton::Nom(n) if mots.contains(&n.as_str()) => n.clone(),
            _ => return None,
        };
        self.pos += 1;
        Some(trouve)
    }

    fn bits(&mut self, nom: &str, a: &Val, b: &Val) -> Rendu {
        let nom = match nom {
            "&" => "and",
            "|" => "or",
            "«" => "shl",
            "»" => "shr",
            autre => autre,
        };
        let (a, b) = (self.ctx.reel_requis(a, nom)?, self.ctx.reel_requis(b, nom)?);
        Ok(Val::reel(self.ctx.appeler(nom, &[a, b], self.angle)?))
    }

    fn niveau_bits(&mut self, symboles: &[char], mots: &[&str], suivant: fn(&mut Self) -> Rendu) -> Rendu {
        let mut valeur = suivant(self)?;
        while let Some(op) = self.binaire(symboles, mots) {
            let droite = suivant(self)?;
            valeur = self.bits(&op, &valeur, &droite)?;
        }
        Ok(valeur)
    }

    fn expression(&mut self) -> Rendu {
        self.niveau_bits(&['|'], &["or"], Self::ou_exclusif)
    }

    fn ou_exclusif(&mut self) -> Rendu {
        self.niveau_bits(&[], &["xor"], Self::et)
    }

    fn et(&mut self) -> Rendu {
        self.niveau_bits(&['&'], &["and"], Self::decalage)
    }

    fn decalage(&mut self) -> Rendu {
        self.niveau_bits(&['«', '»'], &["shl", "shr"], Self::somme)
    }

    fn somme(&mut self) -> Rendu {
        let mut valeur = self.produit()?.valeur;
        while let Some(Jeton::Op(op @ ('+' | '-'))) = self.courant().cloned() {
            self.pos += 1;
            let terme = self.produit()?;
            let droite = if terme.pourcentage { self.ctx.v_mul(&valeur, &terme.valeur)? } else { terme.valeur };
            valeur = if op == '+' { self.ctx.v_add(&valeur, &droite)? } else { self.ctx.v_sub(&valeur, &droite)? };
        }
        Ok(valeur)
    }

    /// Un jeton qui peut COMMENCER un facteur — la multiplication implicite en dépend.
    fn commence_un_facteur(&self) -> bool {
        match self.courant() {
            Some(Jeton::Nombre(_) | Jeton::Ouvrante | Jeton::Op('√')) => true,
            Some(Jeton::Nom(n)) => !MOTS_OPERATEURS.contains(&n.as_str()),
            _ => false,
        }
    }

    fn produit(&mut self) -> Result<Terme, String> {
        let mut terme = self.signe()?;
        loop {
            let op = match self.courant() {
                Some(Jeton::Op(op @ ('*' | '/'))) => {
                    let op = *op;
                    self.pos += 1;
                    op
                }
                Some(Jeton::Nom(n)) if n == "mod" => {
                    self.pos += 1;
                    'm'
                }
                _ if self.commence_un_facteur() => '*',
                _ => break,
            };
            let droite = self.signe()?.valeur;
            let valeur = match op {
                '*' => self.ctx.v_mul(&terme.valeur, &droite)?,
                '/' => self.ctx.v_div(&terme.valeur, &droite)?,
                _ => {
                    let (a, b) = (self.ctx.reel_requis(&terme.valeur, "mod")?, self.ctx.reel_requis(&droite, "mod")?);
                    Val::reel(self.ctx.appeler("mod", &[a, b], self.angle)?)
                }
            };
            terme = Terme::simple(valeur);
        }
        Ok(terme)
    }

    fn signe(&mut self) -> Result<Terme, String> {
        if self.est_op('-') {
            self.pos += 1;
            let t = self.signe()?;
            return Ok(Terme { valeur: self.ctx.v_oppose(&t.valeur), pourcentage: t.pourcentage });
        }
        if self.est_op('+') {
            self.pos += 1;
            return self.signe();
        }
        self.puissance()
    }

    fn puissance(&mut self) -> Result<Terme, String> {
        let base = self.suffixes()?;
        if !self.est_op('^') {
            return Ok(base);
        }
        self.pos += 1;
        // À droite, `signe` : `2^-1` est permis, et `2^3^2` = 2^(3^2).
        let exposant = self.signe()?.valeur;
        let valeur = if base.valeur.est_complexe() || exposant.est_complexe() {
            self.ctx.v_pow(&base.valeur, &exposant)?
        } else {
            Val::reel(self.ctx.puissance(&base.valeur.re, &exposant.re)?)
        };
        Ok(Terme::simple(valeur))
    }

    fn suffixes(&mut self) -> Result<Terme, String> {
        let mut terme = Terme::simple(self.primaire()?);
        loop {
            if self.est_op('!') {
                self.pos += 1;
                let x = self.ctx.reel_requis(&terme.valeur, "factorielle")?;
                terme = Terme::simple(Val::reel(self.ctx.factorielle(&x)?));
            } else if self.est_op('²') {
                self.pos += 1;
                terme = Terme::simple(self.ctx.v_mul(&terme.valeur, &terme.valeur)?);
            } else if self.est_op('%') {
                self.pos += 1;
                let cent = Val::reel(self.ctx.entier(100));
                terme = Terme { valeur: self.ctx.v_div(&terme.valeur, &cent)?, pourcentage: true };
            } else {
                return Ok(terme);
            }
        }
    }

    /// L'argument NU d'une fonction ou de `√` (`sin 30`, `√2`) — un signe en
    /// tête s'y rattache (`√-4` doit être refusé, pas mal lu).
    fn argument_nu(&mut self, suite: fn(&mut Self) -> Result<Terme, String>) -> Rendu {
        if self.est_op('-') {
            self.pos += 1;
            let interieur = self.argument_nu(suite)?;
            return Ok(self.ctx.v_oppose(&interieur));
        }
        Ok(suite(self)?.valeur)
    }

    /// `( a ; b ; … )` — une parenthèse laissée ouverte en fin d'expression est
    /// fermée d'office, comme le fait toute calculatrice.
    fn arguments(&mut self) -> Result<Vec<Val>, String> {
        self.pos += 1;
        let mut args = Vec::new();
        if self.courant() == Some(&Jeton::Fermante) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            args.push(self.expression()?);
            match self.courant() {
                Some(Jeton::PointVirgule) => self.pos += 1,
                Some(Jeton::Fermante) => {
                    self.pos += 1;
                    return Ok(args);
                }
                None => return Ok(args),
                Some(_) => return Err("parenthèse fermante attendue".into()),
            }
        }
    }

    fn primaire(&mut self) -> Rendu {
        match self.courant().cloned() {
            Some(Jeton::Nombre(n)) => {
                self.pos += 1;
                let v = self.ctx.decimal(&n).map_err(|_| format!("nombre mal formé : {n}"))?;
                Ok(Val::reel(v))
            }
            Some(Jeton::Ouvrante) => {
                let mut v = self.arguments()?;
                match v.len() {
                    1 => Ok(v.remove(0)),
                    _ => Err("expression mal formée".into()),
                }
            }
            Some(Jeton::Op('√')) => {
                self.pos += 1;
                let x = self.argument_nu(Self::suffixes)?;
                if x.est_complexe() {
                    return self.ctx.v_sqrt(&x);
                }
                Ok(Val::reel(self.ctx.racine(&x.re)?))
            }
            Some(Jeton::Nom(nom)) => {
                self.pos += 1;
                self.nom(&nom)
            }
            Some(Jeton::Fermante) => Err("parenthèse fermante en trop".into()),
            Some(Jeton::Op(op)) => Err(format!("« {op} » mal placé")),
            Some(Jeton::PointVirgule) => Err("« ; » mal placé".into()),
            Some(Jeton::Egal) => Err("« = » mal placé".into()),
            None => Err("expression incomplète".into()),
        }
    }

    fn nom(&mut self, nom: &str) -> Rendu {
        if let Some((_, v)) = self.locales.iter().find(|(n, _)| n == nom) {
            return Ok(v.clone());
        }
        match nom {
            "pi" | "π" => return Ok(Val::reel(self.ctx.pi())),
            "e" => return Ok(Val::reel(self.ctx.e())),
            "ans" => return Ok(self.ans.clone()),
            _ => {}
        }
        if let Some(texte) = self.defs.variables.get(nom) {
            return lire_brut(self.ctx, texte);
        }
        if let Some(fonction) = self.defs.fonctions.get(nom) {
            let fonction = fonction.clone();
            let args = self.appel_args(nom)?;
            return self.appeler_utilisateur(nom, &fonction, &args);
        }
        if nom == "i" || nom == "j" {
            return Ok(self.ctx.unite_imaginaire());
        }
        if SPECIALES.contains(&nom) {
            return self.speciale(nom);
        }
        if let Some((_, valeur, _)) = CONSTANTES.iter().find(|(n, _, _)| *n == nom) {
            return Ok(Val::reel(self.ctx.decimal(valeur)?));
        }
        if calcul_fonctions::existe(nom) {
            let args = self.appel_args(nom)?;
            return self.ctx.v_appeler(nom, &args, self.angle);
        }
        Err(format!("nom inconnu : « {nom} »"))
    }

    /// Les arguments d'un appel : entre parenthèses, ou UN facteur nu (`sin 30`).
    fn appel_args(&mut self, nom: &str) -> Result<Vec<Val>, String> {
        if self.courant() == Some(&Jeton::Ouvrante) {
            return self.arguments();
        }
        if !self.commence_un_facteur() && !self.est_op('-') {
            return Err(format!("« {nom} » attend un argument"));
        }
        Ok(vec![self.argument_nu(Self::puissance)?])
    }

    fn appeler_utilisateur(&mut self, nom: &str, f: &FonctionUtilisateur, args: &[Val]) -> Rendu {
        if args.len() != f.parametres.len() {
            return Err(format!("« {nom} » attend {} argument{}", f.parametres.len(), if f.parametres.len() > 1 { "s" } else { "" }));
        }
        if self.profondeur >= PROFONDEUR_MAX {
            return Err(format!("« {nom} » s'appelle sans fin"));
        }
        let locales: Vec<(String, Val)> = f.parametres.iter().cloned().zip(args.iter().cloned()).collect();
        let jetons = decouper(&f.corps)?;
        evaluer_en(self.ctx, &jetons, self.angle, self.ans, self.defs, &locales, self.profondeur + 1)
    }

    /// Les tranches `(début, fin)` des arguments d'un appel, SANS les évaluer.
    fn tranches(&mut self, nom: &str) -> Result<Vec<(usize, usize)>, String> {
        if self.courant() != Some(&Jeton::Ouvrante) {
            return Err(format!("« {nom} » attend ses arguments entre parenthèses"));
        }
        self.pos += 1;
        let mut tranches = Vec::new();
        let (mut debut, mut profondeur) = (self.pos, 0_usize);
        while let Some(jeton) = self.jetons.get(self.pos) {
            match jeton {
                Jeton::Ouvrante => profondeur += 1,
                Jeton::Fermante if profondeur == 0 => break,
                Jeton::Fermante => profondeur -= 1,
                Jeton::PointVirgule if profondeur == 0 => {
                    tranches.push((debut, self.pos));
                    debut = self.pos + 1;
                }
                _ => {}
            }
            self.pos += 1;
        }
        tranches.push((debut, self.pos));
        if self.pos < self.jetons.len() {
            self.pos += 1;
        }
        Ok(tranches)
    }

    fn evaluer_tranche(&mut self, (debut, fin): (usize, usize)) -> Result<Val, String> {
        let jetons = self.jetons;
        evaluer_en(self.ctx, &jetons[debut..fin], self.angle, self.ans, self.defs, self.locales, self.profondeur + 1)
    }

    /// `diff(expr; x; point)` et `integral(expr; x; a; b)`.
    fn speciale(&mut self, nom: &str) -> Rendu {
        let derive = matches!(nom, "diff" | "derive");
        let (attendu, modele) = if derive { (3, "diff(expression ; x ; point)") } else { (4, "integral(expression ; x ; a ; b)") };
        let tranches = self.tranches(nom)?;
        if tranches.len() != attendu {
            return Err(if tranches.len() == 2 {
                format!("« {nom} » à 2 arguments rend une formule, et doit être SEUL sur la ligne ; ici : {modele}")
            } else {
                format!("« {nom} » attend {attendu} arguments : {modele}")
            });
        }
        let (debut, fin) = tranches[1];
        let variable = match &self.jetons[debut..fin] {
            [Jeton::Nom(v)] if !RESERVES.contains(&v.as_str()) => v.clone(),
            _ => return Err(format!("« {nom} » : le deuxième argument est le nom de la variable")),
        };
        let mut bornes = Vec::new();
        for tranche in &tranches[2..] {
            let v = self.evaluer_tranche(*tranche)?;
            bornes.push(self.ctx.reel_requis(&v, nom)?);
        }
        let (jetons, angle, ans, defs, locales, profondeur) = (self.jetons, self.angle, self.ans, self.defs, self.locales, self.profondeur);
        let (debut, fin) = tranches[0];
        let corps = &jetons[debut..fin];
        let mut fonction = |ctx: &mut Ctx<'_>, x: &BigFloat| -> Result<BigFloat, String> {
            let mut toutes = vec![(variable.clone(), Val::reel(x.clone()))];
            toutes.extend(locales.iter().cloned());
            let v = evaluer_en(ctx, corps, angle, ans, defs, &toutes, profondeur + 1)?;
            ctx.reel_requis(&v, "la fonction")
        };
        let resultat = if derive {
            calcul_analyse::derivee(self.ctx, &mut fonction, &bornes[0])?
        } else {
            calcul_analyse::integrale(self.ctx, &mut fonction, &bornes[0], &bornes[1])?
        };
        Ok(Val::reel(resultat))
    }

    /// Évalue TOUS les jetons : un reste est une erreur.
    fn tout_evaluer(&mut self) -> Rendu {
        if self.jetons.is_empty() {
            return Err("expression vide".into());
        }
        let valeur = self.expression()?;
        match self.courant() {
            None => Ok(valeur),
            Some(Jeton::Fermante) => Err("parenthèse fermante en trop".into()),
            Some(_) => Err("expression mal formée".into()),
        }
    }
}

fn nom_libre(nom: &str) -> Result<(), String> {
    if RESERVES.contains(&nom) || MOTS_OPERATEURS.contains(&nom) || calcul_fonctions::existe(nom) {
        return Err(format!("« {nom} » est un nom réservé"));
    }
    if CONSTANTES.iter().any(|(n, _, _)| *n == nom) {
        return Err(format!("« {nom} » est une constante"));
    }
    Ok(())
}

/// `nom = …` ou `nom(a;b) = …` : le nom, les paramètres et l'index du premier jeton du corps.
fn entete_de_definition(jetons: &[Jeton]) -> Option<(String, Option<Vec<String>>, usize)> {
    let Some(Jeton::Nom(nom)) = jetons.first() else { return None };
    match jetons.get(1) {
        Some(Jeton::Egal) => Some((nom.clone(), None, 2)),
        Some(Jeton::Ouvrante) => {
            let mut parametres = Vec::new();
            let mut i = 2;
            loop {
                match jetons.get(i)? {
                    Jeton::Nom(p) => parametres.push(p.clone()),
                    Jeton::Fermante if parametres.is_empty() => {}
                    _ => return None,
                }
                if matches!(jetons.get(i), Some(Jeton::Fermante)) {
                    i += 1;
                    break;
                }
                i += 1;
                match jetons.get(i)? {
                    Jeton::PointVirgule => i += 1,
                    Jeton::Fermante => {
                        i += 1;
                        break;
                    }
                    _ => return None,
                }
            }
            (jetons.get(i) == Some(&Jeton::Egal)).then(|| (nom.clone(), Some(parametres), i + 1))
        }
        _ => None,
    }
}

/// Le texte du corps d'une définition (tout ce qui suit le `=`).
fn corps_apres_egal(texte: &str) -> &str {
    texte.split_once('=').map_or("", |(_, corps)| corps.trim())
}

fn ecrire(ctx: &mut Ctx, v: &Val, r: &Reglages) -> Result<(String, String), String> {
    Ok((ctx.formater_val(v, r.notation, r.base)?, ctx.brut_val(v)?))
}

/// `diff(expr ; x)` ou `integral(expr ; x)` SEUL sur la ligne : une FORMULE, pas un nombre.
fn symbolique_de_ligne(jetons: &[Jeton], angle: Angle, defs: &Definitions) -> Option<Result<String, String>> {
    let (Some(Jeton::Nom(nom)), Some(Jeton::Ouvrante)) = (jetons.first(), jetons.get(1)) else { return None };
    if !SPECIALES.contains(&nom.as_str()) {
        return None;
    }
    let (mut tranches, mut debut, mut profondeur) = (Vec::new(), 2, 0_usize);
    let mut fin = None;
    for (i, jeton) in jetons.iter().enumerate().skip(2) {
        match jeton {
            Jeton::Ouvrante => profondeur += 1,
            Jeton::Fermante if profondeur == 0 => {
                fin = Some(i);
                break;
            }
            Jeton::Fermante => profondeur -= 1,
            Jeton::PointVirgule if profondeur == 0 => {
                tranches.push((debut, i));
                debut = i + 1;
            }
            _ => {}
        }
    }
    let fin = fin.unwrap_or(jetons.len());
    if fin + 1 < jetons.len() {
        return None;
    }
    tranches.push((debut, fin));
    if tranches.len() != 2 {
        return None;
    }
    let derive = matches!(nom.as_str(), "diff" | "derive");
    let variable = match &jetons[tranches[1].0..tranches[1].1] {
        [Jeton::Nom(v)] if !RESERVES.contains(&v.as_str()) => v.clone(),
        _ => return Some(Err(format!("« {nom} » : le deuxième argument est le nom de la variable"))),
    };
    let corps = &jetons[tranches[0].0..tranches[0].1];
    Some(if derive {
        calcul_symbolique::deriver(corps, &variable, angle, defs)
    } else {
        calcul_symbolique::primitive(corps, &variable, angle, defs)
    })
}

/// Évalue une ligne : une expression, ou une définition (`x = 5`, `f(x) = x^2`).
pub fn calculer_ligne(texte: &str, angle: Angle, ans: &str, r: &Reglages, defs: &Definitions) -> Result<Sortie, String> {
    avec_ctx(r.chiffres, |ctx| {
        let ans = lire_brut(ctx, ans).unwrap_or_else(|_| Val::reel(ctx.zero()));
        let jetons = decouper(texte)?;
        if let Some(formule) = symbolique_de_ligne(&jetons, angle, defs) {
            return formule.map(|affichage| Sortie { affichage, brut: String::new(), definition: None });
        }
        let Some((nom, parametres, debut)) = entete_de_definition(&jetons) else {
            let v = evaluer_en(ctx, &jetons, angle, &ans, defs, &[], 0)?;
            let (affichage, brut) = ecrire(ctx, &v, r)?;
            return Ok(Sortie { affichage, brut, definition: None });
        };
        nom_libre(&nom)?;
        if debut >= jetons.len() {
            return Err("expression incomplète".into());
        }
        let corps = corps_apres_egal(texte).to_string();
        match parametres {
            None => {
                if defs.fonctions.contains_key(&nom) {
                    return Err(format!("« {nom} » est déjà une fonction"));
                }
                let v = evaluer_en(ctx, &decouper(&corps)?, angle, &ans, defs, &[], 0)?;
                let (affichage, brut) = ecrire(ctx, &v, r)?;
                Ok(Sortie { affichage, brut: brut.clone(), definition: Some(Definition::Variable(nom, brut)) })
            }
            Some(parametres) => {
                if defs.variables.contains_key(&nom) {
                    return Err(format!("« {nom} » est déjà une variable"));
                }
                if let Some(p) = parametres.iter().find(|p| RESERVES.contains(&p.as_str()) || MOTS_OPERATEURS.contains(&p.as_str())) {
                    return Err(format!("« {p} » est un nom réservé"));
                }
                let affichage = format!("{nom}({}) = {corps}", parametres.join(" ; "));
                let fonction = FonctionUtilisateur { parametres, corps };
                Ok(Sortie { affichage, brut: "0".into(), definition: Some(Definition::Fonction(nom, fonction)) })
            }
        }
    })
}

/// Un texte BRUT relu puis écrit selon `r` — pour afficher une variable rangée.
pub fn afficher_brut(brut: &str, r: &Reglages) -> String {
    avec_ctx(r.chiffres, |ctx| {
        lire_brut(ctx, brut).and_then(|v| ctx.formater_val(&v, r.notation, r.base)).unwrap_or_else(|_| brut.to_string())
    })
}

/// Le résultat seul, sans définitions — la forme de `conversion` et de la recherche.
pub fn evaluer_simple(texte: &str, angle: Angle, ans: f64) -> Result<f64, String> {
    avec_ctx(crate::win32::calcul_nombre::CHIFFRES_DEFAUT, |ctx| {
        let ans = Val::reel(ctx.de_f64(ans));
        let jetons = decouper(texte)?;
        let v = evaluer_en(ctx, &jetons, angle, &ans, &Definitions::default(), &[], 0)?;
        let reel = ctx.reel_requis(&v, "résultat")?;
        ctx.vers_f64(&reel)
    })
}

/// Les valeurs d'une courbe, et les PÔLES : `poles` contient les `i` tels qu'une asymptote
/// verticale passe entre l'échantillon `i` et `i+1`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Echantillons {
    /// Les abscisses, croissantes — NON régulières : l'échantillonnage est adaptatif.
    pub x: Vec<f64>,
    pub y: Vec<Option<f64>>,
    pub poles: Vec<usize>,
}

/// Bisections pour départager un pôle (|y| diverge) d'un simple passage par zéro.
const BISECTIONS_POLE: usize = 40;
/// Passes de raffinement, et plafond de points par courbe.
const PASSES_RAFFINAGE: usize = 8;
const POINTS_MAX: usize = 4000;
/// Un intervalle est coupé si ses extrémités diffèrent de plus de cette part de l'étendue de la courbe.
const SAUT_RAFFINAGE: f64 = 0.25;

/// Une valeur au-delà de ce multiple de celles qui l'entourent est « divergente ».
const FACTEUR_POLE: f64 = 8.0;

/// Vrai si `f` change de signe entre `a` et `b` en DIVERGEANT (tan en 90°, 1/x en 0) ;
/// faux pour un passage par zéro (sin) ou un saut fini. On resserre l'intervalle qui garde le
/// changement de signe : au bout, |y| est grand pour un pôle, tend vers 0 pour un zéro.
fn est_un_pole(f: &mut dyn FnMut(f64) -> Option<f64>, mut a: f64, mut b: f64, ya: f64, yb: f64) -> bool {
    let echelle = ya.abs().max(yb.abs());
    let (mut ya, mut yb) = (ya, yb);
    for _ in 0..BISECTIONS_POLE {
        let m = (a + b) / 2.0;
        match f(m) {
            Some(ym) if ym.is_finite() => {
                if ym.signum() == ya.signum() {
                    (a, ya) = (m, ym);
                } else {
                    (b, yb) = (m, ym);
                }
            }
            // Non défini au milieu (1/x en 0 exactement) : une singularité, donc un pôle.
            _ => return true,
        }
    }
    ya.abs().max(yb.abs()) > echelle * FACTEUR_POLE
}

/// `n` valeurs de `texte` pour `x` de `xmin` à `xmax` (bornes comprises) — le TRACÉ.
/// La précision est la plus basse : l'écran ne montre pas plus de 4 chiffres.
/// Un point où l'évaluation échoue (`1/x` en 0) vaut `None` ; si TOUS échouent,
/// la première erreur est rendue.
pub fn echantillonner(texte: &str, angle: Angle, defs: &Definitions, xmin: f64, xmax: f64, n: usize) -> Result<Echantillons, String> {
    let jetons = decouper(texte)?;
    if jetons.is_empty() {
        return Err("expression vide".into());
    }
    let n = n.max(2);
    avec_ctx(crate::win32::calcul_nombre::CHIFFRES_MIN, |ctx| {
        let ans = Val::reel(ctx.zero());
        let premiere_erreur = std::cell::RefCell::new(None::<String>);
        let mut f = |x: f64| -> Option<f64> {
            let locales = [("x".to_string(), Val::reel(ctx.de_f64(x)))];
            let y = evaluer_en(ctx, &jetons, angle, &ans, defs, &locales, 0)
                .and_then(|v| ctx.reel_requis(&v, "la fonction"))
                .and_then(|r| ctx.vers_f64(&r));
            match y {
                Ok(v) if v.is_finite() => Some(v),
                Ok(_) => None,
                Err(e) => {
                    premiere_erreur.borrow_mut().get_or_insert(e);
                    None
                }
            }
        };
        let mut xs: Vec<f64> = (0..n).map(|i| xmin + (xmax - xmin) * (i as f64) / ((n - 1) as f64)).collect();
        let mut y: Vec<Option<f64>> = xs.iter().map(|&x| f(x)).collect();
        // ADAPTATIF : `tan(x^2)` oscille plus vite que la grille. On coupe en deux les intervalles
        // où la courbe saute (par rapport à l'étendue de la courbe, hors extrêmes), les plus
        // violents d'abord, jusqu'au plafond de points.
        let mut finies: Vec<f64> = y.iter().flatten().copied().collect();
        finies.sort_by(|a, b| a.total_cmp(b));
        let etendue = match finies.len() {
            0..=9 => 0.0,
            k => finies[k * 9 / 10] - finies[k / 10],
        };
        let seuil = (etendue * SAUT_RAFFINAGE).max(1e-12);
        for _ in 0..PASSES_RAFFINAGE {
            let reste = POINTS_MAX.saturating_sub(xs.len());
            if reste == 0 {
                break;
            }
            let mut candidats: Vec<(f64, usize)> = (0..xs.len() - 1)
                .filter_map(|i| match (y[i], y[i + 1]) {
                    (Some(a), Some(b)) if (a - b).abs() > seuil => Some(((a - b).abs(), i)),
                    // Bord du domaine (√x en 0) : on resserre aussi.
                    (Some(_), None) | (None, Some(_)) => Some((seuil, i)),
                    _ => None,
                })
                .filter(|&(_, i)| xs[i + 1] - xs[i] > (xmax - xmin) * 1e-9)
                .collect();
            if candidats.is_empty() {
                break;
            }
            candidats.sort_by(|a, b| b.0.total_cmp(&a.0));
            candidats.truncate(reste);
            candidats.sort_by_key(|&(_, i)| std::cmp::Reverse(i));
            for (_, i) in candidats {
                let m = (xs[i] + xs[i + 1]) / 2.0;
                let v = f(m);
                xs.insert(i + 1, m);
                y.insert(i + 1, v);
            }
        }
        let n = xs.len();
        let mut poles = Vec::new();
        // Deux valeurs voisines — ou séparées par UN seul point non défini (x exact du pôle) —
        // de signes opposés : candidat. `i` est la dernière valeur d'avant l'asymptote.
        for i in 0..n - 1 {
            let Some(a) = y[i] else { continue };
            let j = match y[i + 1] {
                Some(_) => i + 1,
                None if i + 2 < n && y[i + 2].is_some() => i + 2,
                None => continue,
            };
            let Some(b) = y[j] else { continue };
            if a.signum() != b.signum() && est_un_pole(&mut f, xs[i], xs[j], a, b) {
                poles.push(i);
            }
        }
        let erreur = premiere_erreur.into_inner();
        match erreur {
            Some(e) if y.iter().all(Option::is_none) => Err(e),
            _ => Ok(Echantillons { x: xs, y, poles }),
        }
    })
}

/// La FORMULE d'une ligne `diff(expr ; x)` / `integral(expr ; x)`, si c'en est une.
pub fn formule_de(texte: &str, angle: Angle, defs: &Definitions) -> Option<Result<String, String>> {
    let jetons = decouper(texte).ok()?;
    symbolique_de_ligne(&jetons, angle, defs)
}

/// Un `f64` écrit comme l'ancien `formater` : 12 chiffres significatifs.
pub fn formater_f64(valeur: f64) -> String {
    avec_ctx(12, |ctx| {
        let v = ctx.de_f64(valeur);
        ctx.formater(&v, Notation::Auto, Base::Decimale).unwrap_or_default()
    })
}
