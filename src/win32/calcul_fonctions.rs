//! Les FONCTIONS de la calculatrice au-delà de l'arithmétique : entiers
//! (pgcd, binomial…), statistiques, bits, `gamma`, `erf`, hyperboliques.
//!
//! Inspiré des fonctions de SpeedCrunch (GPL-2.0-or-later) — noms et
//! conventions seulement, rien n'est copié. Les arguments se séparent par `;`
//! (la virgule est le séparateur décimal).

use std::ops::Neg;

use astro_float_num::BigFloat;

use crate::win32::calcul_nombre::{Calcul, Ctx, RM};
use crate::win32::calculatrice::Angle;

/// Au-delà, une factorielle prendrait des secondes : refusée.
pub const FACTORIELLE_MAX: i128 = 10_000;
/// Termes de la série de Bernoulli de `ln Γ` (z ≥ `GAMMA_DECALAGE`).
const GAMMA_DECALAGE: u32 = 40;
const BERNOULLI: [(i64, i64); 10] =
    [(1, 6), (-1, 30), (1, 42), (-1, 30), (5, 66), (-691, 2730), (7, 6), (-3617, 510), (43867, 798), (-174611, 330)];

/// Les noms que `appeler` reconnaît — la page s'en sert aussi (aide).
pub const FONCTIONS: &[&str] = &[
    "sqrt", "racine", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "sec", "csc", "cot", "ln", "log", "log2", "logn", "exp", "abs", "floor", "ceil", "trunc", "frac", "sgn", "round",
    "root", "gamma", "erf", "fact", "gcd", "pgcd", "lcm", "ppcm", "mod", "idiv", "binomial", "perm", "average", "moyenne",
    "mean", "median", "stddev", "variance", "sum", "somme", "product", "produit", "min", "max", "geomean", "not", "and", "or",
    "xor", "shl", "shr", "hypot", "re", "im", "conj", "arg", "diff", "derive", "integral", "integrale",
];

pub fn existe(nom: &str) -> bool {
    FONCTIONS.contains(&nom)
}

fn arite(nom: &str, args: &[BigFloat], attendu: usize) -> Result<(), String> {
    if args.len() == attendu {
        Ok(())
    } else {
        Err(format!("« {nom} » attend {attendu} argument{}", if attendu > 1 { "s" } else { "" }))
    }
}

fn au_moins_un(nom: &str, args: &[BigFloat]) -> Result<(), String> {
    if args.is_empty() { Err(format!("« {nom} » attend au moins un argument")) } else { Ok(()) }
}

impl Ctx<'_> {
    fn entier_requis(&mut self, nom: &str, x: &BigFloat) -> Result<i128, String> {
        self.en_entier(x).ok_or_else(|| format!("« {nom} » veut des entiers"))
    }

    pub fn factorielle(&mut self, x: &BigFloat) -> Calcul {
        let n = self.en_entier(x).filter(|n| *n >= 0).ok_or("factorielle d'un entier positif seulement")?;
        if n > FACTORIELLE_MAX {
            return Err("nombre trop grand".into());
        }
        let mut r = self.entier(1);
        for k in 2..=n as u64 {
            r = self.mul(&r, &self.entier(k))?;
        }
        Ok(r)
    }

    fn pgcd(a: i128, b: i128) -> i128 {
        let (mut a, mut b) = (a.abs(), b.abs());
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    }

    fn arrondir(&mut self, x: &BigFloat, decimales: i128) -> Calcul {
        let dix = self.entier(10);
        let echelle = self.puissance(&dix, &self.depuis_entier(decimales))?;
        let demi = self.decimal("0.5")?;
        let a = self.mul(&x.abs(), &echelle)?;
        let r = self.div(&self.add(&a, &demi)?.floor(), &echelle)?;
        Ok(if self.est_negatif(x) { r.neg() } else { r })
    }

    fn racine_n(&mut self, x: &BigFloat, n: &BigFloat) -> Calcul {
        if n.is_zero() {
            return Err("racine d'indice zéro".into());
        }
        let inverse = self.div(&self.entier(1), n)?;
        if self.est_negatif(x) {
            let impair = n.is_int() && !n.rem(&self.entier(2)).is_zero();
            if !impair {
                return Err("racine d'un nombre négatif".into());
            }
            return Ok(self.puissance(&x.abs(), &inverse)?.neg());
        }
        self.puissance(x, &inverse)
    }

    pub fn atan2(&mut self, y: &BigFloat, x: &BigFloat, angle: Angle) -> Calcul {
        if x.is_zero() && y.is_zero() {
            return Err("atan2(0 ; 0) n'est pas défini".into());
        }
        let pi = self.pi();
        let radians = if x.is_zero() {
            let quart = self.div(&pi, &self.entier(2))?;
            if self.est_negatif(y) { quart.neg() } else { quart }
        } else {
            let base = self.arc_radians(&self.div(y, x)?)?;
            if self.est_negatif(x) {
                if self.est_negatif(y) { self.sub(&base, &pi)? } else { self.add(&base, &pi)? }
            } else {
                base
            }
        };
        self.depuis_radians(&radians, angle)
    }

    fn arc_radians(&mut self, x: &BigFloat) -> Calcul {
        self.arc("atan", x, Angle::Radians)
    }

    /// `n! / (n−k)!` — le nombre d'arrangements.
    fn arrangements(&mut self, n: i128, k: i128) -> Calcul {
        if n < 0 || k < 0 || k > n {
            return Err("arrangements : 0 ≤ k ≤ n attendu".into());
        }
        let mut r = self.entier(1);
        for i in 0..k {
            r = self.mul(&r, &self.depuis_entier(n - i))?;
        }
        Ok(r)
    }

    fn binomial(&mut self, n: i128, k: i128) -> Calcul {
        if n < 0 || k < 0 || k > n {
            return Err("binomial : 0 ≤ k ≤ n attendu".into());
        }
        let k = k.min(n - k);
        let mut r = self.entier(1);
        for i in 1..=k {
            r = self.mul(&r, &self.depuis_entier(n - k + i))?;
            r = self.div(&r, &self.depuis_entier(i))?;
        }
        // Division exacte à `p` bits près : on rend l'entier le plus proche.
        let arrondi = self.arrondir(&r, 0)?;
        Ok(arrondi)
    }

    /// Série de Taylor de `erf`, calculée avec des bits de plus : les termes
    /// montent jusqu'à e^(x²) avant de se compenser.
    fn erf(&mut self, x: &BigFloat) -> Calcul {
        let six = self.entier(6);
        if self.plus_petit(&six, &x.abs()) {
            let un = self.entier(1);
            return Ok(if self.est_negatif(x) { un.neg() } else { un });
        }
        let ancien = self.p;
        // x² ≤ 36 : les termes montent jusqu'à e³⁶ ≈ 2⁵², d'où 128 bits de plus.
        self.p = ancien + 128;
        let resultat = self.erf_serie(x);
        self.p = ancien;
        resultat
    }

    fn erf_serie(&mut self, x: &BigFloat) -> Calcul {
        let carre = self.mul(x, x)?;
        let mut terme = x.clone();
        let mut somme = x.clone();
        let mut n: u64 = 0;
        let seuil_bits = self.p as i64;
        loop {
            n += 1;
            // terme_n = −terme_{n−1} · x² / n ; somme += terme_n / (2n + 1)
            terme = self.div(&self.mul(&terme, &carre)?.neg(), &self.entier(n))?;
            let ajout = self.div(&terme, &self.entier(2 * n + 1))?;
            somme = self.add(&somme, &ajout)?;
            let negligeable = ajout.is_zero()
                || somme.is_zero()
                || i64::from(ajout.exponent().unwrap_or(0)) < i64::from(somme.exponent().unwrap_or(0)) - seuil_bits;
            if negligeable || n > 2000 {
                break;
            }
        }
        let pi = self.pi();
        let facteur = self.div(&self.entier(2), &self.racine(&pi)?)?;
        self.mul(&facteur, &somme)
    }

    /// Γ(x) : entier → factorielle exacte ; sinon réflexion + décalage + Stirling
    /// (environ 25 chiffres exacts).
    pub fn gamma(&mut self, x: &BigFloat) -> Calcul {
        if let Some(n) = self.en_entier(x) {
            if n <= 0 {
                return Err("gamma n'est pas défini aux entiers négatifs".into());
            }
            return self.factorielle(&self.depuis_entier(n - 1));
        }
        let demi = self.decimal("0.5")?;
        if self.plus_petit(x, &demi) {
            // Γ(x) = π / (sin(πx) Γ(1−x))
            let pi = self.pi();
            let sinus = Self::net(self.mul(&pi, x)?.sin(self.p, RM, self.cc))?;
            let reflechi = self.gamma(&self.sub(&self.entier(1), x)?)?;
            return self.div(&pi, &self.mul(&sinus, &reflechi)?);
        }
        let mut z = x.clone();
        let mut diviseur = self.entier(1);
        let limite = self.entier(u64::from(GAMMA_DECALAGE));
        while self.plus_petit(&z, &limite) {
            diviseur = self.mul(&diviseur, &z)?;
            z = self.add(&z, &self.entier(1))?;
        }
        // ln Γ(z) ≈ (z−½) ln z − z + ½ ln 2π + Σ B₂ₖ / (2k(2k−1) z^(2k−1))
        let ln_z = self.ln(&z)?;
        let pi = self.pi();
        let deux_pi = self.mul(&pi, &self.entier(2))?;
        let mut somme = self.mul(&self.sub(&z, &demi)?, &ln_z)?;
        somme = self.sub(&somme, &z)?;
        let ln_deux_pi = self.ln(&deux_pi)?;
        somme = self.add(&somme, &self.mul(&demi, &ln_deux_pi)?)?;
        let z2 = self.mul(&z, &z)?;
        let mut puissance = z.clone();
        for (k, (num, den)) in BERNOULLI.iter().enumerate() {
            let k = k as u64 + 1;
            let bernoulli = self.div(&self.depuis_entier(i128::from(*num)), &self.depuis_entier(i128::from(*den)))?;
            let facteur = self.entier(2 * k * (2 * k - 1));
            let terme = self.div(&bernoulli, &self.mul(&facteur, &puissance)?)?;
            somme = self.add(&somme, &terme)?;
            puissance = self.mul(&puissance, &z2)?;
        }
        let valeur = Self::net(somme.exp(self.p, RM, self.cc))?;
        self.div(&valeur, &diviseur)
    }

    fn comparer(&self, a: &BigFloat, b: &BigFloat) -> std::cmp::Ordering {
        a.cmp(b).map_or(std::cmp::Ordering::Equal, |c| c.cmp(&0))
    }

    fn somme_de(&self, args: &[BigFloat]) -> Calcul {
        args.iter().try_fold(self.zero(), |acc, v| self.add(&acc, v))
    }

    fn variance(&self, args: &[BigFloat]) -> Calcul {
        let n = self.entier(args.len() as u64);
        let moyenne = self.div(&self.somme_de(args)?, &n)?;
        let ecarts = args
            .iter()
            .map(|v| {
                let d = self.sub(v, &moyenne)?;
                self.mul(&d, &d)
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.div(&self.somme_de(&ecarts)?, &n)
    }

    fn bits(&mut self, nom: &str, args: &[BigFloat]) -> Calcul {
        if nom == "not" {
            arite(nom, args, 1)?;
            let a = self.entier_requis(nom, &args[0])?;
            return Ok(self.depuis_entier(!a));
        }
        arite(nom, args, 2)?;
        let (a, b) = (self.entier_requis(nom, &args[0])?, self.entier_requis(nom, &args[1])?);
        let r = match nom {
            "and" => a & b,
            "or" => a | b,
            "xor" => a ^ b,
            _ => {
                let decalage = u32::try_from(b).ok().filter(|d| *d < 127).ok_or("décalage entre 0 et 126 attendu")?;
                if nom == "shl" { a.checked_shl(decalage).ok_or("nombre trop grand")? } else { a >> decalage }
            }
        };
        Ok(self.depuis_entier(r))
    }

    /// Les fonctions à un argument, qui se lisent aussi sans parenthèses.
    fn un_argument(&mut self, nom: &str, x: &BigFloat, angle: Angle) -> Calcul {
        let un = self.entier(1);
        match nom {
            "sqrt" | "racine" => self.racine(x),
            "cbrt" => self.racine_n(x, &self.entier(3)),
            "sin" => self.sin(x, angle),
            "cos" => self.cos(x, angle),
            "tan" => self.tan(x, angle),
            "asin" | "acos" | "atan" => self.arc(nom, x, angle),
            "sinh" => Self::net(x.sinh(self.p, RM, self.cc)),
            "cosh" => Self::net(x.cosh(self.p, RM, self.cc)),
            "tanh" => {
                let (s, c) = (Self::net(x.sinh(self.p, RM, self.cc))?, Self::net(x.cosh(self.p, RM, self.cc))?);
                self.div(&s, &c)
            }
            "asinh" => Self::net(x.asinh(self.p, RM, self.cc)),
            "acosh" if self.plus_petit(x, &un) => Err("acosh : x ≥ 1 attendu".into()),
            "acosh" => Self::net(x.acosh(self.p, RM, self.cc)),
            "atanh" if !self.plus_petit(&x.abs(), &un) => Err("atanh : |x| < 1 attendu".into()),
            "atanh" => Self::net(x.atanh(self.p, RM, self.cc)),
            "sec" => {
                let c = self.cos(x, angle)?;
                self.div(&un, &c)
            }
            "csc" => {
                let s = self.sin(x, angle)?;
                self.div(&un, &s)
            }
            "cot" => {
                let (c, s) = (self.cos(x, angle)?, self.sin(x, angle)?);
                self.div(&c, &s)
            }
            "ln" => self.ln(x),
            "log" => self.log10(x),
            "log2" => {
                if x.is_zero() || self.est_negatif(x) {
                    return Err("logarithme d'un nombre ≤ 0".into());
                }
                Self::net(x.log2(self.p, RM, self.cc))
            }
            "exp" => Self::net(x.exp(self.p, RM, self.cc)),
            "abs" => Ok(x.abs()),
            "floor" => Ok(x.floor()),
            "ceil" => Ok(x.ceil()),
            "trunc" => Ok(x.int()),
            "frac" => Ok(x.fract()),
            "sgn" => Ok(if x.is_zero() { self.zero() } else if self.est_negatif(x) { un.neg() } else { un }),
            "round" => self.arrondir(x, 0),
            "gamma" => self.gamma(x),
            "erf" => self.erf(x),
            "fact" => self.factorielle(x),
            "not" => self.bits("not", std::slice::from_ref(x)),
            _ => Err(format!("nom inconnu : « {nom} »")),
        }
    }

    /// Applique la fonction `nom` à `args`.
    pub fn appeler(&mut self, nom: &str, args: &[BigFloat], angle: Angle) -> Calcul {
        match nom {
            "atan2" => {
                arite(nom, args, 2)?;
                self.atan2(&args[0], &args[1], angle)
            }
            "logn" => {
                arite(nom, args, 2)?;
                let (haut, bas) = (self.ln(&args[0])?, self.ln(&args[1])?);
                self.div(&haut, &bas)
            }
            "root" => {
                arite(nom, args, 2)?;
                self.racine_n(&args[0], &args[1])
            }
            "hypot" => {
                arite(nom, args, 2)?;
                let somme = self.add(&self.mul(&args[0], &args[0])?, &self.mul(&args[1], &args[1])?)?;
                self.racine(&somme)
            }
            "round" if args.len() == 2 => {
                let n = self.entier_requis(nom, &args[1])?;
                self.arrondir(&args[0], n)
            }
            "mod" | "idiv" => {
                arite(nom, args, 2)?;
                if args[1].is_zero() {
                    return Err("division par zéro".into());
                }
                let quotient = self.div(&args[0], &args[1])?.floor();
                if nom == "idiv" {
                    return Ok(quotient);
                }
                self.sub(&args[0], &self.mul(&args[1], &quotient)?)
            }
            "gcd" | "pgcd" | "lcm" | "ppcm" => {
                au_moins_un(nom, args)?;
                let mut r = self.entier_requis(nom, &args[0])?.abs();
                for a in &args[1..] {
                    let b = self.entier_requis(nom, a)?.abs();
                    r = if nom.ends_with("gcd") || nom == "pgcd" {
                        Self::pgcd(r, b)
                    } else if r == 0 || b == 0 {
                        0
                    } else {
                        (r / Self::pgcd(r, b)).checked_mul(b).ok_or("nombre trop grand")?
                    };
                }
                Ok(self.depuis_entier(r))
            }
            "binomial" | "perm" => {
                arite(nom, args, 2)?;
                let (n, k) = (self.entier_requis(nom, &args[0])?, self.entier_requis(nom, &args[1])?);
                if nom == "perm" { self.arrangements(n, k) } else { self.binomial(n, k) }
            }
            "sum" | "somme" => self.somme_de(args),
            "product" | "produit" => args.iter().try_fold(self.entier(1), |acc, v| self.mul(&acc, v)),
            "average" | "moyenne" | "mean" => {
                au_moins_un(nom, args)?;
                self.div(&self.somme_de(args)?, &self.entier(args.len() as u64))
            }
            "geomean" => {
                au_moins_un(nom, args)?;
                let produit = args.iter().try_fold(self.entier(1), |acc, v| self.mul(&acc, v))?;
                self.racine_n(&produit, &self.entier(args.len() as u64))
            }
            "variance" | "stddev" => {
                au_moins_un(nom, args)?;
                let v = self.variance(args)?;
                if nom == "stddev" { self.racine(&v) } else { Ok(v) }
            }
            "median" => {
                au_moins_un(nom, args)?;
                let mut tri = args.to_vec();
                tri.sort_by(|a, b| self.comparer(a, b));
                let m = tri.len() / 2;
                if tri.len() % 2 == 1 {
                    Ok(tri[m].clone())
                } else {
                    self.div(&self.add(&tri[m - 1], &tri[m])?, &self.entier(2))
                }
            }
            "min" | "max" => {
                au_moins_un(nom, args)?;
                let mut meilleur = args[0].clone();
                for a in &args[1..] {
                    let ordre = self.comparer(a, &meilleur);
                    if (nom == "min" && ordre.is_lt()) || (nom == "max" && ordre.is_gt()) {
                        meilleur = a.clone();
                    }
                }
                Ok(meilleur)
            }
            "and" | "or" | "xor" | "shl" | "shr" | "not" => self.bits(nom, args),
            _ => {
                arite(nom, args, 1)?;
                self.un_argument(nom, &args[0], angle)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::calcul_nombre::{avec_ctx, Base, Notation};

    fn montrer(c: &mut Ctx, v: Calcul) -> String {
        c.formater(&v.unwrap(), Notation::Auto, Base::Decimale).unwrap()
    }

    fn appel(nom: &str, args: &[f64]) -> String {
        avec_ctx(20, |c| {
            let a: Vec<BigFloat> = args.iter().map(|v| c.de_f64(*v)).collect();
            let r = c.appeler(nom, &a, Angle::Degres);
            montrer(c, r)
        })
    }

    #[test]
    fn les_fonctions_entieres() {
        assert_eq!(appel("gcd", &[12.0, 18.0, 30.0]), "6");
        assert_eq!(appel("lcm", &[4.0, 6.0]), "12");
        assert_eq!(appel("mod", &[-7.0, 3.0]), "2", "le modulo suit le diviseur");
        assert_eq!(appel("idiv", &[7.0, 2.0]), "3");
        assert_eq!(appel("binomial", &[10.0, 3.0]), "120");
        assert_eq!(appel("perm", &[5.0, 2.0]), "20");
        assert_eq!(appel("fact", &[20.0]), "2,43290200817664e18");
    }

    #[test]
    fn les_statistiques() {
        assert_eq!(appel("average", &[1.0, 2.0, 3.0, 4.0]), "2,5");
        assert_eq!(appel("median", &[9.0, 1.0, 5.0]), "5");
        assert_eq!(appel("median", &[1.0, 2.0, 3.0, 10.0]), "2,5");
        assert_eq!(appel("stddev", &[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]), "2");
        assert_eq!(appel("variance", &[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]), "4");
        assert_eq!(appel("max", &[3.0, 9.0, 4.0]), "9");
        assert_eq!(appel("min", &[3.0, -9.0, 4.0]), "-9");
        assert_eq!(appel("geomean", &[2.0, 8.0]), "4");
    }

    #[test]
    fn arrondi_signe_et_racines() {
        assert_eq!(appel("round", &[2.5]), "3");
        assert_eq!(appel("round", &[-2.5]), "-3");
        assert_eq!(appel("round", &[3.14159, 2.0]), "3,14");
        assert_eq!(appel("trunc", &[-2.7]), "-2");
        assert_eq!(appel("frac", &[2.25]), "0,25");
        assert_eq!(appel("cbrt", &[-27.0]), "-3");
        assert_eq!(appel("root", &[16.0, 4.0]), "2");
        assert_eq!(appel("hypot", &[3.0, 4.0]), "5");
        assert_eq!(appel("sgn", &[-4.0]), "-1");
    }

    #[test]
    fn hyperboliques_et_trigonometrie_etendue() {
        assert_eq!(appel("sinh", &[0.0]), "0");
        assert_eq!(appel("cosh", &[0.0]), "1");
        assert_eq!(appel("tanh", &[0.0]), "0");
        assert_eq!(appel("sec", &[60.0]), "2");
        assert_eq!(appel("cot", &[45.0]), "1");
        assert_eq!(appel("atan2", &[1.0, -1.0]), "135");
        assert_eq!(appel("atan2", &[-1.0, 1.0]), "-45");
    }

    #[test]
    fn gamma_et_erf() {
        assert_eq!(appel("gamma", &[5.0]), "24");
        // Γ(½) = √π
        assert_eq!(
            avec_ctx(20, |c| {
                let g = c.gamma(&c.de_f64(0.5));
                montrer(c, g)
            }),
            "1,7724538509055160273"
        );
        assert_eq!(
            avec_ctx(20, |c| {
                let g = c.gamma(&c.de_f64(4.5));
                montrer(c, g)
            }),
            "11,631728396567448929"
        );
        assert_eq!(appel("erf", &[0.0]), "0");
        assert_eq!(
            avec_ctx(20, |c| {
                let v = c.erf(&c.entier(1));
                montrer(c, v)
            }),
            "0,84270079294971486934"
        );
        assert_eq!(appel("erf", &[10.0]), "1");
        assert!(avec_ctx(20, |c| c.gamma(&c.zero())).is_err());
    }

    #[test]
    fn les_bits_et_les_arites() {
        assert_eq!(appel("and", &[12.0, 10.0]), "8");
        assert_eq!(appel("or", &[12.0, 10.0]), "14");
        assert_eq!(appel("xor", &[12.0, 10.0]), "6");
        assert_eq!(appel("shl", &[1.0, 10.0]), "1024");
        assert_eq!(appel("shr", &[1024.0, 3.0]), "128");
        assert_eq!(appel("not", &[0.0]), "-1");
        avec_ctx(20, |c| {
            assert!(c.appeler("sin", &[], Angle::Degres).is_err());
            assert!(c.appeler("gcd", &[c.de_f64(1.5)], Angle::Degres).is_err());
            assert!(c.appeler("binomial", &[c.entier(3), c.entier(5)], Angle::Degres).is_err());
        });
    }
}
