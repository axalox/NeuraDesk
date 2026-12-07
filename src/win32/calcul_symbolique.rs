//! Le calcul SYMBOLIQUE : `diff(x^2; x)` rend `2x`, `integral(sin(x); x)` rend
//! `-cos(x)`. Un moteur d'expressions EXACTES (fractions d'entiers), sans la
//! haute précision des nombres : on y manipule des formules, pas des valeurs.
//!
//! Rien n'est copié d'un système de calcul formel : les règles de dérivation
//! sont celles du cours, la primitive procède par table, changement de
//! variable (`∫ f(g)·g'`), développement et intégration par parties.
//!
//! ⚠️ **L'UNITÉ D'ANGLE COMPTE** : en degrés, `sin(x)` est `sin(x·π/180)` et sa
//! dérivée porte le facteur `π/180` — le facteur `k` ci-dessous.
//! ⚠️ **PAS DE CONSTANTE `C`** : une primitive est rendue sans elle.
//! ⚠️ **UNE FORMULE EST SEULE SUR SA LIGNE** (voir `calcul_eval::symbolique_de_ligne`).
//!
//! La FORME CANONIQUE (`add`, `mulv`, `pow`, `func`) simplifie à la
//! construction : deux formules égales sont structurellement égales, ce qui
//! rend possibles le regroupement des termes et la recherche d'un changement
//! de variable.

use std::cell::Cell;

use crate::win32::calcul_eval::{decouper, Definitions, Jeton, MOTS_OPERATEURS, SPECIALES};
use crate::win32::calculatrice::Angle;

const PROFONDEUR_MAX: usize = 40;
const PROFONDEUR_PRIMITIVE: usize = 8;
const PUISSANCE_ENTIERE_MAX: i128 = 64;
const DEVELOPPEMENT_MAX: i128 = 12;
const TERMES_MAX: usize = 2000;
const CHIFFRES_MAX: usize = 15;
const FONCTIONS_GEREES: &[&str] = &[
    "sqrt", "racine", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "ln", "log", "exp", "abs",
];

thread_local! {
    static DEBORDE: Cell<bool> = const { Cell::new(false) };
}

fn deborde() -> Q {
    DEBORDE.with(|d| d.set(true));
    Q::ZERO
}

// ---------------------------------------------------------------------------
// LES FRACTIONS
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Q {
    n: i128,
    d: i128,
}

fn pgcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a as i128
}

impl Q {
    const ZERO: Q = Q { n: 0, d: 1 };
    const ONE: Q = Q { n: 1, d: 1 };

    fn new(n: i128, d: i128) -> Q {
        if d == 0 {
            return deborde();
        }
        let g = pgcd(n, d).max(1);
        let signe = if d < 0 { -1 } else { 1 };
        match ((n / g).checked_mul(signe), (d / g).checked_mul(signe)) {
            (Some(n), Some(d)) => Q { n, d },
            _ => deborde(),
        }
    }

    fn ent(n: i128) -> Q {
        Q { n, d: 1 }
    }

    fn add(self, o: Q) -> Q {
        let (a, b, d) = (self.n.checked_mul(o.d), o.n.checked_mul(self.d), self.d.checked_mul(o.d));
        match (a, b, d) {
            (Some(a), Some(b), Some(d)) => a.checked_add(b).map_or_else(deborde, |n| Q::new(n, d)),
            _ => deborde(),
        }
    }

    fn mul(self, o: Q) -> Q {
        let (g1, g2) = (pgcd(self.n, o.d).max(1), pgcd(o.n, self.d).max(1));
        match ((self.n / g1).checked_mul(o.n / g2), (self.d / g2).checked_mul(o.d / g1)) {
            (Some(n), Some(d)) => Q::new(n, d),
            _ => deborde(),
        }
    }

    fn oppose(self) -> Q {
        Q { n: -self.n, d: self.d }
    }

    fn inverse(self) -> Q {
        Q::new(self.d, self.n)
    }

    fn est_zero(self) -> bool {
        self.n == 0
    }

    fn est_un(self) -> bool {
        self == Q::ONE
    }

    fn est_entier(self) -> bool {
        self.d == 1
    }

    fn pow_entier(self, k: i128) -> Q {
        let mut r = Q::ONE;
        let base = if k < 0 { self.inverse() } else { self };
        for _ in 0..k.abs() {
            r = r.mul(base);
        }
        r
    }

    /// La racine carrée EXACTE, s'il y en a une.
    fn racine_exacte(self) -> Option<Q> {
        let racine = |v: i128| -> Option<i128> {
            if v < 0 {
                return None;
            }
            let r = (v as f64).sqrt().round() as i128;
            (r.checked_mul(r)? == v).then_some(r)
        };
        Some(Q::new(racine(self.n)?, racine(self.d)?))
    }
}

/// `1,5e-3` → fraction exacte.
fn lire_q(texte: &str) -> Option<Q> {
    let (negatif, texte) = match texte.strip_prefix('-') {
        Some(t) => (true, t),
        None => (false, texte),
    };
    let (mantisse, exposant) = match texte.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (texte, 0),
    };
    let (entier, fraction) = mantisse.split_once('.').unwrap_or((mantisse, ""));
    let chiffres = format!("{entier}{fraction}");
    let chiffres = chiffres.trim_start_matches('0');
    if chiffres.len() > 36 {
        return None;
    }
    let valeur: i128 = if chiffres.is_empty() { 0 } else { chiffres.parse().ok()? };
    let echelle = fraction.len() as i32 - exposant;
    let dix = |k: i32| 10_i128.checked_pow(u32::try_from(k).ok()?);
    let q = if echelle > 0 { Q::new(valeur, dix(echelle)?) } else { Q::new(valeur.checked_mul(dix(-echelle)?)?, 1) };
    Some(if negatif { q.oppose() } else { q })
}

// ---------------------------------------------------------------------------
// LES EXPRESSIONS
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum E {
    Num(Q),
    Var(String),
    Pow(Box<E>, Box<E>),
    Fn(String, Box<E>),
    Add(Vec<E>),
    Mul(Vec<E>),
}

fn num(q: Q) -> E {
    E::Num(q)
}

fn int(n: i128) -> E {
    E::Num(Q::ent(n))
}

fn var(nom: &str) -> E {
    E::Var(nom.to_string())
}

fn frac(n: i128, d: i128) -> E {
    E::Num(Q::new(n, d))
}

fn oppose(e: E) -> E {
    mulv(vec![int(-1), e])
}

/// (coefficient, reste) d'un terme canonique.
fn coef_reste(e: &E) -> (Q, E) {
    match e {
        E::Num(q) => (*q, int(1)),
        E::Mul(fs) => match fs.first() {
            Some(E::Num(q)) => (*q, reconstruire(fs[1..].to_vec())),
            _ => (Q::ONE, e.clone()),
        },
        _ => (Q::ONE, e.clone()),
    }
}

fn reconstruire(mut fs: Vec<E>) -> E {
    match fs.len() {
        0 => int(1),
        1 => fs.remove(0),
        _ => E::Mul(fs),
    }
}

pub fn add(termes: Vec<E>) -> E {
    let mut plats = Vec::new();
    for t in termes {
        match t {
            E::Add(sous) => plats.extend(sous),
            autre => plats.push(autre),
        }
    }
    let mut groupes: Vec<(Q, E)> = Vec::new();
    for t in &plats {
        let (c, reste) = coef_reste(t);
        match groupes.iter_mut().find(|(_, r)| *r == reste) {
            Some((total, _)) => *total = total.add(c),
            None => groupes.push((c, reste)),
        }
    }
    let mut termes: Vec<E> = groupes.into_iter().filter(|(c, _)| !c.est_zero()).map(|(c, r)| mulv(vec![num(c), r])).collect();
    termes.sort();
    match termes.len() {
        0 => int(0),
        1 => termes.remove(0),
        _ => E::Add(termes),
    }
}

/// Rang d'un facteur pour l'ordre d'écriture : variables, fonctions, sommes.
fn rang(f: &E) -> (u8, String) {
    let base = if let E::Pow(b, _) = f { b } else { f };
    match base {
        E::Var(n) if n == "π" || n == "e" => (0, format!("~{n}")),
        E::Var(n) => (0, n.clone()),
        E::Fn(n, _) => (1, n.clone()),
        E::Add(_) => (2, String::new()),
        _ => (3, String::new()),
    }
}

pub fn mulv(facteurs: Vec<E>) -> E {
    let mut plats = Vec::new();
    for f in facteurs {
        match f {
            E::Mul(sous) => plats.extend(sous),
            autre => plats.push(autre),
        }
    }
    let mut coef = Q::ONE;
    let mut groupes: Vec<(E, E)> = Vec::new();
    for f in plats {
        if let E::Num(q) = f {
            coef = coef.mul(q);
            continue;
        }
        let (base, exposant) = match f {
            E::Pow(b, e) => (*b, *e),
            autre => (autre, int(1)),
        };
        match groupes.iter_mut().find(|(b, _)| *b == base) {
            Some((_, total)) => *total = add(vec![total.clone(), exposant]),
            None => groupes.push((base, exposant)),
        }
    }
    if coef.est_zero() {
        return int(0);
    }
    let rebatis: Vec<E> = groupes.into_iter().map(|(b, e)| pow(b, e)).collect();
    if rebatis.iter().any(|f| matches!(f, E::Num(_) | E::Mul(_))) {
        let mut tout = rebatis;
        tout.push(num(coef));
        return mulv(tout);
    }
    let mut triés = rebatis;
    triés.sort_by(|a, b| rang(a).cmp(&rang(b)).then_with(|| a.cmp(b)));
    if !coef.est_un() {
        triés.insert(0, num(coef));
    }
    reconstruire(triés)
}

pub fn pow(base: E, exposant: E) -> E {
    if let E::Num(q) = &exposant {
        if q.est_zero() {
            return int(1);
        }
        if q.est_un() {
            return base;
        }
    }
    match (&base, &exposant) {
        (E::Num(b), _) if b.est_zero() => return int(0),
        (E::Num(b), _) if b.est_un() => return int(1),
        (E::Num(b), E::Num(r)) if r.est_entier() && r.n.abs() <= PUISSANCE_ENTIERE_MAX => {
            return num(b.pow_entier(r.n));
        }
        (E::Num(b), E::Num(r)) if *r == Q::new(1, 2) => {
            if let Some(racine) = b.racine_exacte() {
                return num(racine);
            }
        }
        (E::Pow(b2, e2), E::Num(r)) if r.est_entier() => return pow((**b2).clone(), mulv(vec![(**e2).clone(), exposant.clone()])),
        (E::Mul(fs), E::Num(r)) if r.est_entier() => return mulv(fs.iter().map(|f| pow(f.clone(), exposant.clone())).collect()),
        (E::Fn(n, u), E::Num(r)) if n == "abs" && r.est_entier() && r.n % 2 == 0 => return pow((**u).clone(), exposant.clone()),
        (E::Fn(n, u), _) if n == "exp" => return func("exp", mulv(vec![(**u).clone(), exposant.clone()])),
        (E::Var(v), _) if v == "e" => return func("exp", exposant),
        _ => {}
    }
    E::Pow(Box::new(base), Box::new(exposant))
}

pub fn func(nom: &str, u: E) -> E {
    match (nom, &u) {
        ("sqrt" | "racine", _) => return pow(u, frac(1, 2)),
        ("cbrt", _) => return pow(u, frac(1, 3)),
        ("ln", E::Num(q)) if q.est_un() => return int(0),
        ("ln", E::Var(v)) if v == "e" => return int(1),
        ("ln", E::Fn(n, v)) if n == "exp" => return (**v).clone(),
        ("exp", E::Num(q)) if q.est_zero() => return int(1),
        ("exp", E::Fn(n, v)) if n == "ln" => return (**v).clone(),
        ("sin" | "tan" | "sinh" | "tanh" | "asin" | "atan", E::Num(q)) if q.est_zero() => return int(0),
        ("cos" | "cosh", E::Num(q)) if q.est_zero() => return int(1),
        ("abs", E::Num(q)) => return num(if q.n < 0 { q.oppose() } else { *q }),
        _ => {}
    }
    E::Fn(nom.to_string(), Box::new(u))
}

fn libre(e: &E, x: &str) -> bool {
    match e {
        E::Num(_) => true,
        E::Var(v) => v != x,
        E::Pow(b, n) => libre(b, x) && libre(n, x),
        E::Fn(_, u) => libre(u, x),
        E::Add(ts) | E::Mul(ts) => ts.iter().all(|t| libre(t, x)),
    }
}

fn remplacer(e: &E, cible: &E, par: &E) -> E {
    if e == cible {
        return par.clone();
    }
    match e {
        E::Num(_) | E::Var(_) => e.clone(),
        E::Pow(b, n) => pow(remplacer(b, cible, par), remplacer(n, cible, par)),
        E::Fn(nom, u) => func(nom, remplacer(u, cible, par)),
        E::Add(ts) => add(ts.iter().map(|t| remplacer(t, cible, par)).collect()),
        E::Mul(fs) => mulv(fs.iter().map(|f| remplacer(f, cible, par)).collect()),
    }
}

// ---------------------------------------------------------------------------
// LA DÉRIVÉE
// ---------------------------------------------------------------------------

/// Le facteur qui ramène l'unité d'angle en radians.
fn facteur_angle(angle: Angle) -> E {
    match angle {
        Angle::Radians => int(1),
        Angle::Degres => mulv(vec![frac(1, 180), var("π")]),
        Angle::Grades => mulv(vec![frac(1, 200), var("π")]),
        Angle::Tours => mulv(vec![int(2), var("π")]),
    }
}

fn inverse(e: E) -> E {
    pow(e, int(-1))
}

pub fn deriver_expr(e: &E, x: &str, k: &E) -> E {
    let d = |u: &E| deriver_expr(u, x, k);
    match e {
        E::Num(_) => int(0),
        E::Var(v) => int(i128::from(v == x)),
        E::Add(ts) => add(ts.iter().map(d).collect()),
        E::Mul(fs) => add(
            (0..fs.len())
                .map(|i| {
                    let mut copie = fs.clone();
                    copie[i] = d(&fs[i]);
                    mulv(copie)
                })
                .collect(),
        ),
        E::Pow(a, b) => {
            if libre(b, x) {
                mulv(vec![(**b).clone(), pow((**a).clone(), add(vec![(**b).clone(), int(-1)])), d(a)])
            } else if libre(a, x) {
                mulv(vec![e.clone(), func("ln", (**a).clone()), d(b)])
            } else {
                let interne = add(vec![mulv(vec![d(b), func("ln", (**a).clone())]), mulv(vec![(**b).clone(), d(a), inverse((**a).clone())])]);
                mulv(vec![e.clone(), interne])
            }
        }
        E::Fn(nom, u) => {
            let du = d(u);
            let u = (**u).clone();
            let f = |n: &str| func(n, u.clone());
            match nom.as_str() {
                "sin" => mulv(vec![k.clone(), f("cos"), du]),
                "cos" => mulv(vec![int(-1), k.clone(), f("sin"), du]),
                "tan" => mulv(vec![k.clone(), add(vec![int(1), pow(f("tan"), int(2))]), du]),
                "asin" => mulv(vec![inverse(k.clone()), pow(add(vec![int(1), oppose(pow(u.clone(), int(2)))]), frac(-1, 2)), du]),
                "acos" => mulv(vec![int(-1), inverse(k.clone()), pow(add(vec![int(1), oppose(pow(u.clone(), int(2)))]), frac(-1, 2)), du]),
                "atan" => mulv(vec![inverse(k.clone()), inverse(add(vec![int(1), pow(u.clone(), int(2))])), du]),
                "sinh" => mulv(vec![f("cosh"), du]),
                "cosh" => mulv(vec![f("sinh"), du]),
                "tanh" => mulv(vec![add(vec![int(1), oppose(pow(f("tanh"), int(2)))]), du]),
                "ln" => mulv(vec![du, inverse(u.clone())]),
                "log" => mulv(vec![du, inverse(u.clone()), inverse(func("ln", int(10)))]),
                "exp" => mulv(vec![f("exp"), du]),
                _ => mulv(vec![u.clone(), du, inverse(f("abs"))]),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// LA PRIMITIVE
// ---------------------------------------------------------------------------

const ECHEC: &str = "primitive non trouvée (cas non géré)";

fn distribuer(facteurs: Vec<E>) -> E {
    let mut acc = vec![int(1)];
    for f in facteurs {
        let termes = match f {
            E::Add(t) => t,
            autre => vec![autre],
        };
        let mut suite = Vec::new();
        for a in &acc {
            for t in &termes {
                suite.push(mulv(vec![a.clone(), t.clone()]));
            }
        }
        if suite.len() > TERMES_MAX {
            deborde();
            return int(0);
        }
        acc = suite;
    }
    add(acc)
}

fn developper(e: &E) -> E {
    match e {
        E::Add(ts) => add(ts.iter().map(developper).collect()),
        E::Mul(fs) => distribuer(fs.iter().map(developper).collect()),
        E::Pow(b, n) => {
            let b = developper(b);
            if let (E::Add(_), E::Num(q)) = (&b, &**n) {
                if q.est_entier() && (2..=DEVELOPPEMENT_MAX).contains(&q.n) {
                    return distribuer(vec![b; q.n as usize]);
                }
            }
            pow(b, (**n).clone())
        }
        _ => e.clone(),
    }
}

fn sous_expressions(e: &E, x: &str, sortie: &mut Vec<E>) {
    let ajouter = |g: &E, sortie: &mut Vec<E>| {
        if !libre(g, x) && *g != var(x) && !sortie.contains(g) {
            sortie.push(g.clone());
        }
    };
    match e {
        E::Fn(_, u) => {
            ajouter(e, sortie);
            ajouter(u, sortie);
            sous_expressions(u, x, sortie);
        }
        E::Pow(b, n) => {
            ajouter(b, sortie);
            ajouter(n, sortie);
            sous_expressions(b, x, sortie);
            sous_expressions(n, x, sortie);
        }
        E::Add(ts) | E::Mul(ts) => ts.iter().for_each(|t| sous_expressions(t, x, sortie)),
        _ => {}
    }
}

/// Les primitives de la table, pour `x` seul comme argument.
fn table(e: &E, x: &str, k: &E) -> Option<E> {
    let vx = var(x);
    let k_inverse = inverse(k.clone());
    match e {
        E::Var(v) if v == x => Some(mulv(vec![frac(1, 2), pow(vx, int(2))])),
        E::Pow(b, n) if **b == vx => match &**n {
            E::Num(q) if *q == Q::ent(-1) => Some(func("ln", func("abs", vx))),
            E::Num(q) => {
                let p = q.add(Q::ONE);
                Some(mulv(vec![num(p.inverse()), pow(vx, num(p))]))
            }
            _ => None,
        },
        E::Pow(a, b) if libre(a, x) && **b == vx => Some(mulv(vec![e.clone(), inverse(func("ln", (**a).clone()))])),
        E::Pow(base, n) if **n == int(-1) => match &**base {
            E::Add(t) if *t == [int(1), pow(vx.clone(), int(2))] => Some(mulv(vec![k.clone(), func("atan", vx)])),
            _ => None,
        },
        E::Pow(base, n) if **n == frac(-1, 2) => match &**base {
            E::Add(t) if *t == [int(1), oppose(pow(vx.clone(), int(2)))] => Some(mulv(vec![k.clone(), func("asin", vx)])),
            _ => None,
        },
        E::Fn(nom, u) if **u == vx => {
            let f = |n: &str| func(n, vx.clone());
            let x_ln_x_moins_x = || add(vec![mulv(vec![vx.clone(), f("ln")]), oppose(vx.clone())]);
            let racine = || pow(add(vec![int(1), oppose(pow(vx.clone(), int(2)))]), frac(1, 2));
            Some(match nom.as_str() {
                "exp" => f("exp"),
                "sin" => mulv(vec![int(-1), k_inverse, f("cos")]),
                "cos" => mulv(vec![k_inverse, f("sin")]),
                "tan" => mulv(vec![int(-1), k_inverse, func("ln", func("abs", f("cos")))]),
                "sinh" => f("cosh"),
                "cosh" => f("sinh"),
                "tanh" => func("ln", f("cosh")),
                "ln" => x_ln_x_moins_x(),
                "log" => mulv(vec![inverse(func("ln", int(10))), x_ln_x_moins_x()]),
                "atan" => add(vec![
                    mulv(vec![vx.clone(), f("atan")]),
                    mulv(vec![frac(-1, 2), k_inverse, func("ln", add(vec![int(1), pow(vx.clone(), int(2))]))]),
                ]),
                "asin" => add(vec![mulv(vec![vx.clone(), f("asin")]), mulv(vec![k_inverse, racine()])]),
                "acos" => add(vec![mulv(vec![vx.clone(), f("acos")]), mulv(vec![int(-1), k_inverse, racine()])]),
                _ => return None,
            })
        }
        _ => None,
    }
}

fn primitive_expr(e: &E, x: &str, k: &E, profondeur: usize) -> Result<E, String> {
    if profondeur > PROFONDEUR_PRIMITIVE {
        return Err(ECHEC.into());
    }
    if libre(e, x) {
        return Ok(mulv(vec![e.clone(), var(x)]));
    }
    if let E::Add(ts) = e {
        let parts: Result<Vec<E>, String> = ts.iter().map(|t| primitive_expr(t, x, k, profondeur + 1)).collect();
        return Ok(add(parts?));
    }
    if let E::Mul(fs) = e {
        let (constantes, reste): (Vec<E>, Vec<E>) = fs.iter().cloned().partition(|f| libre(f, x));
        if !constantes.is_empty() && !reste.is_empty() {
            let interieur = primitive_expr(&reconstruire(reste), x, k, profondeur + 1)?;
            return Ok(mulv([constantes, vec![interieur]].concat()));
        }
    }
    if let Some(p) = table(e, x, k) {
        return Ok(p);
    }
    if let Some(p) = par_substitution(e, x, k, profondeur) {
        return Ok(p);
    }
    let developpe = developper(e);
    if developpe != *e {
        return primitive_expr(&developpe, x, k, profondeur + 1);
    }
    par_parties(e, x, k, profondeur).ok_or_else(|| ECHEC.to_string())
}

/// `∫ f(g(x))·g'(x) dx` : on cherche une sous-expression `g` dont la dérivée
/// divise le reste.
fn par_substitution(e: &E, x: &str, k: &E, profondeur: usize) -> Option<E> {
    let mut candidats = Vec::new();
    sous_expressions(e, x, &mut candidats);
    let u = var("§");
    for g in candidats {
        let dg = deriver_expr(&g, x, k);
        if dg == int(0) {
            continue;
        }
        let rapport = mulv(vec![e.clone(), inverse(dg)]);
        let en_u = remplacer(&rapport, &g, &u);
        if !libre(&en_u, x) {
            continue;
        }
        if let Ok(p) = primitive_expr(&en_u, "§", k, profondeur + 1) {
            return Some(remplacer(&p, &u, &g));
        }
    }
    None
}

fn est_polynomial(f: &E, x: &str) -> bool {
    match f {
        E::Var(v) => v == x,
        E::Pow(b, n) => **b == var(x) && matches!(&**n, E::Num(q) if q.est_entier() && q.n >= 1),
        _ => false,
    }
}

fn est_logarithmique(f: &E, x: &str) -> bool {
    matches!(f, E::Fn(n, u) if matches!(n.as_str(), "ln" | "log" | "atan" | "asin" | "acos") && !libre(u, x))
}

/// `∫ u·dv = u·v − ∫ v·du`.
fn par_parties(e: &E, x: &str, k: &E, profondeur: usize) -> Option<E> {
    let facteurs = match e {
        E::Mul(fs) => fs.clone(),
        autre => vec![autre.clone()],
    };
    let mut ordre: Vec<usize> = (0..facteurs.len()).filter(|i| est_logarithmique(&facteurs[*i], x)).collect();
    ordre.extend((0..facteurs.len()).filter(|i| est_polynomial(&facteurs[*i], x)));
    for i in ordre {
        let u = facteurs[i].clone();
        let dv = reconstruire(facteurs.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, f)| f.clone()).collect());
        let Ok(v) = primitive_expr(&dv, x, k, profondeur + 1) else { continue };
        let du = deriver_expr(&u, x, k);
        let Ok(reste) = primitive_expr(&developper(&mulv(vec![v.clone(), du])), x, k, profondeur + 1) else { continue };
        return Some(add(vec![mulv(vec![u, v]), developper(&oppose(reste))]));
    }
    None
}

// ---------------------------------------------------------------------------
// LA LECTURE
// ---------------------------------------------------------------------------

struct Lecteur<'a> {
    jetons: &'a [Jeton],
    pos: usize,
    defs: &'a Definitions,
    locales: &'a [(String, E)],
    profondeur: usize,
}

type Lu = Result<E, String>;

impl Lecteur<'_> {
    fn courant(&self) -> Option<&Jeton> {
        self.jetons.get(self.pos)
    }

    fn est_op(&self, op: char) -> bool {
        self.courant() == Some(&Jeton::Op(op))
    }

    fn somme(&mut self) -> Lu {
        let mut termes = vec![self.produit()?];
        while let Some(Jeton::Op(op @ ('+' | '-'))) = self.courant().cloned() {
            self.pos += 1;
            let t = self.produit()?;
            termes.push(if op == '-' { oppose(t) } else { t });
        }
        Ok(add(termes))
    }

    fn commence_un_facteur(&self) -> bool {
        match self.courant() {
            Some(Jeton::Nombre(_) | Jeton::Ouvrante | Jeton::Op('√')) => true,
            Some(Jeton::Nom(n)) => !MOTS_OPERATEURS.contains(&n.as_str()),
            _ => false,
        }
    }

    fn produit(&mut self) -> Lu {
        let mut facteurs = vec![self.signe()?];
        loop {
            match self.courant() {
                Some(Jeton::Op('*')) => {
                    self.pos += 1;
                    facteurs.push(self.signe()?);
                }
                Some(Jeton::Op('/')) => {
                    self.pos += 1;
                    facteurs.push(inverse(self.signe()?));
                }
                _ if self.commence_un_facteur() => facteurs.push(self.signe()?),
                _ => return Ok(mulv(facteurs)),
            }
        }
    }

    fn signe(&mut self) -> Lu {
        if self.est_op('-') {
            self.pos += 1;
            return Ok(oppose(self.signe()?));
        }
        if self.est_op('+') {
            self.pos += 1;
            return self.signe();
        }
        self.puissance()
    }

    fn puissance(&mut self) -> Lu {
        let base = self.suffixes()?;
        if !self.est_op('^') {
            return Ok(base);
        }
        self.pos += 1;
        Ok(pow(base, self.signe()?))
    }

    fn suffixes(&mut self) -> Lu {
        let mut t = self.primaire()?;
        loop {
            if self.est_op('²') {
                self.pos += 1;
                t = pow(t, int(2));
            } else if self.est_op('!') || self.est_op('%') {
                return Err("« ! » et « % » ne sont pas gérés en calcul symbolique".into());
            } else {
                return Ok(t);
            }
        }
    }

    fn argument_nu(&mut self, suite: fn(&mut Self) -> Lu) -> Lu {
        if self.est_op('-') {
            self.pos += 1;
            return Ok(oppose(self.argument_nu(suite)?));
        }
        suite(self)
    }

    fn arguments(&mut self) -> Result<Vec<E>, String> {
        self.pos += 1;
        let mut args = Vec::new();
        if self.courant() == Some(&Jeton::Fermante) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            args.push(self.somme()?);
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

    fn primaire(&mut self) -> Lu {
        match self.courant().cloned() {
            Some(Jeton::Nombre(n)) => {
                self.pos += 1;
                lire_q(&n).map(num).ok_or_else(|| format!("nombre trop long pour le calcul symbolique : {n}"))
            }
            Some(Jeton::Ouvrante) => {
                let mut v = self.arguments()?;
                if v.len() == 1 { Ok(v.remove(0)) } else { Err("expression mal formée".into()) }
            }
            Some(Jeton::Op('√')) => {
                self.pos += 1;
                Ok(pow(self.argument_nu(Self::suffixes)?, frac(1, 2)))
            }
            Some(Jeton::Nom(nom)) => {
                self.pos += 1;
                self.nom(&nom)
            }
            Some(Jeton::Fermante) => Err("parenthèse fermante en trop".into()),
            Some(Jeton::Op(op)) => Err(format!("« {op} » mal placé")),
            Some(_) => Err("expression mal formée".into()),
            None => Err("expression incomplète".into()),
        }
    }

    fn nom(&mut self, nom: &str) -> Lu {
        if let Some((_, v)) = self.locales.iter().find(|(n, _)| n == nom) {
            return Ok(v.clone());
        }
        match nom {
            "pi" | "π" => return Ok(var("π")),
            "e" => return Ok(var("e")),
            "i" | "j" => return Err("les complexes ne sont pas gérés en calcul symbolique".into()),
            "ans" => return Err("« ans » n'est pas géré en calcul symbolique".into()),
            _ => {}
        }
        if let Some(f) = self.defs.fonctions.get(nom) {
            if self.courant() == Some(&Jeton::Ouvrante) {
                let args = self.arguments()?;
                if args.len() != f.parametres.len() {
                    return Err(format!("« {nom} » attend {} argument(s)", f.parametres.len()));
                }
                if self.profondeur >= PROFONDEUR_MAX {
                    return Err(format!("« {nom} » s'appelle sans fin"));
                }
                let locales: Vec<(String, E)> = f.parametres.iter().cloned().zip(args).collect();
                let jetons = decouper(&f.corps)?;
                let mut interne =
                    Lecteur { jetons: &jetons, pos: 0, defs: self.defs, locales: &locales, profondeur: self.profondeur + 1 };
                return interne.tout();
            }
        }
        if let Some(brut) = self.defs.variables.get(nom) {
            let court = brut.split(['e', 'E']).next().is_some_and(|m| m.chars().filter(char::is_ascii_digit).count() <= CHIFFRES_MAX);
            return Ok(match lire_q(brut).filter(|_| court) {
                Some(q) => num(q),
                None => var(nom),
            });
        }
        if SPECIALES.contains(&nom) {
            return Err("diff et integral ne s'imbriquent pas en calcul symbolique".into());
        }
        if FONCTIONS_GEREES.contains(&nom) {
            let args = if self.courant() == Some(&Jeton::Ouvrante) {
                self.arguments()?
            } else if self.commence_un_facteur() || self.est_op('-') {
                vec![self.argument_nu(Self::puissance)?]
            } else {
                return Err(format!("« {nom} » attend un argument"));
            };
            let [u] = <[E; 1]>::try_from(args).map_err(|_| format!("« {nom} » attend 1 argument"))?;
            return Ok(func(nom, u));
        }
        if crate::win32::calcul_fonctions::existe(nom) {
            return Err(format!("« {nom} » n'est pas géré en calcul symbolique"));
        }
        Ok(var(nom))
    }

    fn tout(&mut self) -> Lu {
        if self.jetons.is_empty() {
            return Err("expression vide".into());
        }
        let e = self.somme()?;
        match self.courant() {
            None => Ok(e),
            Some(Jeton::Fermante) => Err("parenthèse fermante en trop".into()),
            Some(_) => Err("expression mal formée".into()),
        }
    }
}

// ---------------------------------------------------------------------------
// L'ÉCRITURE
// ---------------------------------------------------------------------------

fn degre(e: &E, x: &str) -> Q {
    match e {
        E::Var(v) if v == x => Q::ONE,
        E::Pow(b, n) if **b == var(x) => if let E::Num(q) = &**n { *q } else { Q::ZERO },
        E::Mul(fs) => fs.iter().fold(Q::ZERO, |acc, f| acc.add(degre(f, x))),
        _ => Q::ZERO,
    }
}

/// Précédence : 1 somme, 2 produit, 3 puissance, 4 atome.
fn precedence(e: &E) -> u8 {
    match e {
        E::Add(_) => 1,
        E::Num(q) if q.n < 0 => 1,
        E::Num(q) if !q.est_entier() => 2,
        E::Mul(_) => 2,
        E::Pow(_, n) => match &**n {
            E::Num(q) if *q == Q::new(1, 2) => 4,
            E::Num(q) if q.n < 0 => 2,
            _ => 3,
        },
        _ => 4,
    }
}

fn ecrire(e: &E, x: &str, min: u8) -> String {
    let texte = ecrire_brut(e, x);
    if precedence(e) < min { format!("({texte})") } else { texte }
}

fn ecrire_brut(e: &E, x: &str) -> String {
    match e {
        E::Num(q) if q.est_entier() => q.n.to_string(),
        E::Num(q) => format!("{}/{}", q.n, q.d),
        E::Var(v) => v.clone(),
        E::Fn(nom, u) => format!("{nom}({})", ecrire(u, x, 0)),
        E::Pow(b, n) => match &**n {
            E::Num(q) if *q == Q::new(1, 2) => format!("sqrt({})", ecrire(b, x, 0)),
            E::Num(q) if q.n < 0 => ecrire_produit(std::slice::from_ref(e), x),
            E::Num(q) if q.est_entier() => format!("{}^{}", ecrire(b, x, 4), q.n),
            E::Var(v) => format!("{}^{v}", ecrire(b, x, 4)),
            autre => format!("{}^({})", ecrire(b, x, 4), ecrire(autre, x, 0)),
        },
        E::Add(ts) => {
            let mut tries: Vec<&E> = ts.iter().collect();
            tries.sort_by_key(|t| (std::cmp::Reverse(degre(t, x)), coef_reste(t).0.n < 0));
            let mut sortie = ecrire(tries[0], x, 1);
            for t in &tries[1..] {
                let (c, _) = coef_reste(t);
                if c.n < 0 {
                    sortie.push_str(&format!(" - {}", ecrire(&oppose((*t).clone()), x, 2)));
                } else {
                    sortie.push_str(&format!(" + {}", ecrire(t, x, 2)));
                }
            }
            sortie
        }
        E::Mul(fs) => ecrire_produit(fs, x),
    }
}

fn ecrire_produit(fs: &[E], x: &str) -> String {
    let (coef, facteurs) = match fs.first() {
        Some(E::Num(q)) => (*q, &fs[1..]),
        _ => (Q::ONE, fs),
    };
    let (mut haut, mut bas): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for f in facteurs {
        match f {
            E::Pow(b, n) if matches!(&**n, E::Num(q) if q.n < 0 && *q != Q::new(1, 2)) => {
                let E::Num(q) = &**n else { continue };
                let positif = pow((**b).clone(), num(q.oppose()));
                bas.push(ecrire(&positif, x, 3));
            }
            autre => haut.push(ecrire(autre, x, 3)),
        }
    }
    let numerateur = coef.n.abs();
    let mut texte = String::new();
    if numerateur != 1 || haut.is_empty() {
        texte.push_str(&numerateur.to_string());
    }
    for (i, f) in haut.iter().enumerate() {
        let colle = i == 0 && !texte.is_empty() && f.starts_with(|c: char| c.is_alphabetic() && c != 'e');
        if !texte.is_empty() && !colle {
            texte.push('*');
        }
        texte.push_str(f);
    }
    if coef.d != 1 {
        bas.insert(0, coef.d.to_string());
    }
    match bas.len() {
        0 => {}
        1 => texte.push_str(&format!("/{}", bas[0])),
        _ => texte.push_str(&format!("/({})", bas.join("*"))),
    }
    if coef.n < 0 { format!("-{texte}") } else { texte }
}

// ---------------------------------------------------------------------------
// L'ENTRÉE
// ---------------------------------------------------------------------------

fn lire(corps: &[Jeton], defs: &Definitions) -> Lu {
    Lecteur { jetons: corps, pos: 0, defs, locales: &[], profondeur: 0 }.tout()
}

fn garde_debordement<R>(f: impl FnOnce() -> Result<R, String>) -> Result<R, String> {
    DEBORDE.with(|d| d.set(false));
    let r = f();
    if DEBORDE.with(Cell::get) {
        return Err("nombres trop grands pour le calcul symbolique".into());
    }
    r
}

/// La dérivée de `corps` par rapport à `variable`, écrite.
pub fn deriver(corps: &[Jeton], variable: &str, angle: Angle, defs: &Definitions) -> Result<String, String> {
    garde_debordement(|| {
        let e = lire(corps, defs)?;
        Ok(ecrire(&deriver_expr(&e, variable, &facteur_angle(angle)), variable, 0))
    })
}

/// Une primitive de `corps` (sans constante).
pub fn primitive(corps: &[Jeton], variable: &str, angle: Angle, defs: &Definitions) -> Result<String, String> {
    garde_debordement(|| {
        let e = lire(corps, defs)?;
        let p = primitive_expr(&e, variable, &facteur_angle(angle), 0)?;
        Ok(ecrire(&p, variable, 0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(texte: &str, angle: Angle) -> Result<String, String> {
        deriver(&decouper(texte)?, "x", angle, &Definitions::default())
    }

    fn p(texte: &str, angle: Angle) -> Result<String, String> {
        primitive(&decouper(texte)?, "x", angle, &Definitions::default())
    }

    fn dr(t: &str) -> String {
        d(t, Angle::Radians).unwrap()
    }

    fn pr(t: &str) -> String {
        p(t, Angle::Radians).unwrap()
    }

    #[test]
    fn les_fractions_restent_exactes() {
        assert_eq!(lire_q("0.5"), Some(Q::new(1, 2)));
        assert_eq!(lire_q("1.5e2"), Some(Q::ent(150)));
        assert_eq!(lire_q("2e-3"), Some(Q::new(1, 500)));
        assert_eq!(lire_q("-0.25"), Some(Q::new(-1, 4)));
        assert_eq!(Q::new(1, 3).add(Q::new(1, 6)), Q::new(1, 2));
        assert_eq!(Q::new(4, 9).racine_exacte(), Some(Q::new(2, 3)));
        assert_eq!(Q::new(2, 1).racine_exacte(), None);
    }

    #[test]
    fn la_forme_canonique_regroupe() {
        assert_eq!(add(vec![var("x"), var("x")]), mulv(vec![int(2), var("x")]));
        assert_eq!(add(vec![var("x"), oppose(var("x"))]), int(0));
        assert_eq!(mulv(vec![var("x"), var("x")]), pow(var("x"), int(2)));
        assert_eq!(mulv(vec![var("x"), inverse(var("x"))]), int(1));
        assert_eq!(pow(pow(var("x"), int(2)), int(3)), pow(var("x"), int(6)));
        assert_eq!(func("exp", func("ln", var("x"))), var("x"));
        assert_eq!(pow(var("e"), var("x")), func("exp", var("x")));
        assert_eq!(pow(int(4), frac(1, 2)), int(2));
    }

    #[test]
    fn derivees_usuelles() {
        assert_eq!(dr("x^2"), "2x");
        assert_eq!(dr("3x^3 + 2x + 1"), "9x^2 + 2");
        assert_eq!(dr("5"), "0");
        assert_eq!(dr("sin(x)"), "cos(x)");
        assert_eq!(dr("cos(2x)"), "-2sin(2x)");
        assert_eq!(dr("exp(3x)"), "3*exp(3x)");
        assert_eq!(dr("ln(x)"), "1/x");
        assert_eq!(dr("1/x"), "-1/x^2");
        assert_eq!(dr("sqrt(x)"), "1/(2*sqrt(x))");
        assert_eq!(dr("x*exp(x)"), "x*exp(x) + exp(x)");
        assert_eq!(dr("x^x"), "x^x*(1 + ln(x))");
        assert_eq!(dr("2^x"), "ln(2)*2^x");
        assert_eq!(dr("atan(x)"), "1/(x^2 + 1)");
        assert_eq!(dr("tan(x)"), "1 + tan(x)^2");
    }

    #[test]
    fn la_derivee_suit_l_unite_d_angle() {
        assert_eq!(d("sin(x)", Angle::Degres).unwrap(), "π*cos(x)/180");
        assert_eq!(d("x^2", Angle::Degres).unwrap(), "2x", "sans trigonométrie, l'unité ne compte pas");
        assert_eq!(d("sin(x)", Angle::Tours).unwrap(), "2π*cos(x)");
    }

    #[test]
    fn primitives_usuelles() {
        assert_eq!(pr("x^2"), "x^3/3");
        assert_eq!(pr("3x^2 + 2x"), "x^3 + x^2");
        assert_eq!(pr("5"), "5x");
        assert_eq!(pr("sin(x)"), "-cos(x)");
        assert_eq!(pr("1/x"), "ln(abs(x))");
        assert_eq!(pr("exp(2x)"), "exp(2x)/2");
        assert_eq!(pr("1/(1+x^2)"), "atan(x)");
        assert_eq!(pr("2^x"), "2^x/ln(2)");
        assert_eq!(pr("sqrt(x)"), "2x^(3/2)/3");
    }

    #[test]
    fn primitives_par_substitution_developpement_et_parties() {
        assert_eq!(pr("2x/(x^2+1)"), "ln(abs(x^2 + 1))");
        assert_eq!(pr("sin(x)*cos(x)"), "-cos(x)^2/2", "égal à sin²/2 à une constante près");
        assert_eq!(pr("x*exp(x^2)"), "exp(x^2)/2");
        assert_eq!(pr("(3x+1)^5"), "(3x + 1)^6/18");
        assert_eq!(pr("(x+1)*(x-1)"), "x^3/3 - x");
        assert_eq!(pr("x*exp(x)"), "x*exp(x) - exp(x)");
        assert_eq!(pr("x*ln(x)"), "x^2*ln(x)/2 - x^2/4");
        assert_eq!(pr("ln(x)"), "x*ln(x) - x");
        assert_eq!(pr("x^2*sin(x)"), "-x^2*cos(x) + 2x*sin(x) + 2cos(x)");
    }

    #[test]
    fn la_primitive_suit_l_unite_d_angle() {
        assert_eq!(p("sin(x)", Angle::Degres).unwrap(), "-180cos(x)/π");
    }

    #[test]
    fn variables_et_fonctions_de_l_utilisateur() {
        let mut defs = Definitions::default();
        defs.variables.insert("a".into(), "5e0".into());
        defs.variables.insert("b".into(), "3.3333333333333333333333333e-1".into());
        defs.fonctions.insert(
            "f".into(),
            crate::win32::calcul_eval::FonctionUtilisateur { parametres: vec!["t".into()], corps: "t^2 + a".into() },
        );
        let corps = decouper("a*x^2").unwrap();
        assert_eq!(deriver(&corps, "x", Angle::Radians, &defs).unwrap(), "10x", "une variable numérique se remplace");
        let corps = decouper("b*x").unwrap();
        assert_eq!(deriver(&corps, "x", Angle::Radians, &defs).unwrap(), "b", "un nombre long reste un symbole");
        let corps = decouper("f(3x)").unwrap();
        assert_eq!(deriver(&corps, "x", Angle::Radians, &defs).unwrap(), "18x");
        let corps = decouper("y*x").unwrap();
        assert_eq!(deriver(&corps, "x", Angle::Radians, &defs).unwrap(), "y", "un autre nom est une constante");
    }

    #[test]
    fn les_cas_refuses_sont_nommes() {
        assert!(p("sin(x)/x", Angle::Radians).is_err(), "pas de primitive élémentaire");
        assert_eq!(d("5!", Angle::Radians), Err("« ! » et « % » ne sont pas gérés en calcul symbolique".into()));
        assert!(d("gcd(x;2)", Angle::Radians).is_err());
        assert!(d("j*x", Angle::Radians).is_err());
        assert!(d("2 +", Angle::Radians).is_err());
    }

    #[test]
    fn la_derivee_d_une_primitive_redonne_l_integrande() {
        for f in ["x^3", "sin(x)", "exp(2x)", "x*exp(x)", "1/x", "2x/(x^2+1)"] {
            let primitive_ecrite = pr(f);
            let retour = dr(&primitive_ecrite);
            let direct = ecrire(&developper(&lire(&decouper(f).unwrap(), &Definitions::default()).unwrap()), "x", 0);
            let retour_developpe = ecrire(&developper(&lire(&decouper(&retour).unwrap(), &Definitions::default()).unwrap()), "x", 0);
            assert_eq!(retour_developpe, direct, "d/dx de {primitive_ecrite} devrait redonner {f}");
        }
    }
}
