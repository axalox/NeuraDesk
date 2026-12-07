//! Les NOMBRES de la calculatrice : la HAUTE PRÉCISION (crate `astro-float-num`,
//! MIT, Rust pur — pas de GMP à compiler sous Windows), l'arithmétique qui
//! REFUSE au lieu de rendre `NaN`, et l'affichage.
//!
//! DEMANDE EXPLICITE (2026-12-07) : s'inspirer de SpeedCrunch (GPL-2.0-or-later,
//! https://github.com/heldercorreia/speedcrunch) et intégrer la haute précision.
//! Rien n'est copié de SpeedCrunch : seules ses fonctions et ses conventions
//! ont servi de modèle.
//!
//! **LA PRÉCISION INTERNE DÉPASSE L'AFFICHAGE** de `CHIFFRES_GARDE` chiffres :
//! `0,1 + 0,2` n'est pas exactement `0,3` en binaire, mais l'erreur vit dans les
//! chiffres de garde, que l'arrondi à l'affichage efface.
//!
//! **LA CALCULATRICE VIT SUR LE FIL PRINCIPAL**, mais le cache de constantes
//! (`Consts`, π, e, ln 2…) est un `thread_local` : les tests, eux, tournent sur
//! plusieurs fils.

use std::cell::RefCell;
use std::ops::Neg;

use astro_float_num::{BigFloat, Consts, Radix, RoundingMode};

use crate::win32::calculatrice::Angle;

pub const RM: RoundingMode = RoundingMode::ToEven;
pub const CHIFFRES_MIN: usize = 6;
pub const CHIFFRES_MAX: usize = 100;
pub const CHIFFRES_DEFAUT: usize = 20;
/// Chiffres calculés EN PLUS de ceux qu'on affiche.
const CHIFFRES_GARDE: usize = 14;
/// Au-delà, une puissance entière passe par `pow` plutôt que par les carrés répétés.
const PUISSANCE_ENTIERE_MAX: i128 = 1_000_000;
/// Marge (en bits) sous laquelle un résultat trigonométrique est un RÉSIDU d'arrondi.
const BITS_DE_RESIDU: usize = 16;

pub type Calcul = Result<BigFloat, String>;

/// Les bits qu'il faut pour `chiffres` chiffres décimaux, gardes comprises.
pub fn bits_pour(chiffres: usize) -> usize {
    (((chiffres + CHIFFRES_GARDE) as f64) * std::f64::consts::LOG2_10).ceil() as usize
}

pub fn borner_chiffres(chiffres: usize) -> usize {
    chiffres.clamp(CHIFFRES_MIN, CHIFFRES_MAX)
}

thread_local! {
    static CONSTANTES: RefCell<Option<Consts>> = const { RefCell::new(None) };
}

/// Le contexte d'un calcul : la précision et le cache de constantes.
pub struct Ctx<'a> {
    /// Précision de travail, en bits.
    pub p: usize,
    pub chiffres: usize,
    pub cc: &'a mut Consts,
    seuil: BigFloat,
}

/// Exécute `f` avec un contexte de `chiffres` chiffres affichés.
pub fn avec_ctx<R>(chiffres: usize, f: impl FnOnce(&mut Ctx) -> R) -> R {
    let chiffres = borner_chiffres(chiffres);
    let p = bits_pour(chiffres);
    CONSTANTES.with(|cache| match cache.try_borrow_mut() {
        Ok(mut cache) => {
            let cc = cache.get_or_insert_with(|| Consts::new().expect("cache de constantes de astro-float"));
            f(&mut Ctx::nouveau(p, chiffres, cc))
        }
        // Un appel imbriqué : un cache neuf plutôt qu'une panique.
        Err(_) => {
            let mut cc = Consts::new().expect("cache de constantes de astro-float");
            f(&mut Ctx::nouveau(p, chiffres, &mut cc))
        }
    })
}

/// Un nombre décomposé en chiffres décimaux : `d1,d2d3… × 10^exp`, `d1 ≠ 0`.
#[derive(Clone, Debug, PartialEq)]
pub struct Decimal {
    pub negatif: bool,
    /// Sans zéros de fin ; VIDE pour zéro.
    pub chiffres: Vec<u8>,
    pub exp: i64,
}

impl Decimal {
    /// Arrondit à `n` chiffres significatifs (moitié vers le haut sur le texte).
    pub fn arrondi(mut self, n: usize) -> Self {
        if self.chiffres.len() > n {
            let monte = self.chiffres[n] >= 5;
            self.chiffres.truncate(n);
            if monte {
                let mut i = n;
                loop {
                    if i == 0 {
                        self.chiffres.insert(0, 1);
                        self.exp += 1;
                        break;
                    }
                    i -= 1;
                    if self.chiffres[i] == 9 {
                        self.chiffres[i] = 0;
                    } else {
                        self.chiffres[i] += 1;
                        break;
                    }
                }
            }
        }
        while self.chiffres.last() == Some(&0) {
            self.chiffres.pop();
        }
        if self.chiffres.is_empty() {
            self.exp = 0;
            self.negatif = false;
        }
        self
    }
}

impl<'a> Ctx<'a> {
    fn nouveau(p: usize, chiffres: usize, cc: &'a mut Consts) -> Self {
        // 2^-(p - BITS_DE_RESIDU) : en dessous, un sinus est un résidu d'arrondi.
        let seuil = BigFloat::from_u8(2, p).powi(p - BITS_DE_RESIDU, p, RM).reciprocal(p, RM);
        Ctx { p, chiffres, cc, seuil }
    }

    pub fn entier(&self, n: u64) -> BigFloat {
        BigFloat::from_u64(n, self.p)
    }

    pub fn zero(&self) -> BigFloat {
        BigFloat::new(self.p)
    }

    /// Un nombre écrit en décimal (`1.5e3`, point décimal, sans espace).
    pub fn decimal(&mut self, texte: &str) -> Calcul {
        let v = BigFloat::parse(texte, Radix::Dec, self.p, RM, self.cc);
        Self::net(v)
    }

    pub fn de_f64(&self, v: f64) -> BigFloat {
        BigFloat::from_f64(v, self.p)
    }

    /// Refuse `NaN` et l'infini, avec un message en français.
    pub fn net(v: BigFloat) -> Calcul {
        if v.is_nan() {
            Err("résultat indéfini".into())
        } else if v.is_inf() {
            Err("nombre trop grand".into())
        } else {
            Ok(v)
        }
    }

    pub fn add(&self, a: &BigFloat, b: &BigFloat) -> Calcul {
        Self::net(a.add(b, self.p, RM))
    }

    pub fn sub(&self, a: &BigFloat, b: &BigFloat) -> Calcul {
        Self::net(a.sub(b, self.p, RM))
    }

    pub fn mul(&self, a: &BigFloat, b: &BigFloat) -> Calcul {
        Self::net(a.mul(b, self.p, RM))
    }

    pub fn div(&self, a: &BigFloat, b: &BigFloat) -> Calcul {
        if b.is_zero() {
            return Err("division par zéro".into());
        }
        Self::net(a.div(b, self.p, RM))
    }

    pub fn est_negatif(&self, a: &BigFloat) -> bool {
        !a.is_zero() && a.is_negative()
    }

    /// `a < b`.
    pub fn plus_petit(&self, a: &BigFloat, b: &BigFloat) -> bool {
        a.cmp(b).is_some_and(|c| c < 0)
    }

    pub fn pi(&mut self) -> BigFloat {
        self.cc.pi(self.p, RM)
    }

    pub fn e(&mut self) -> BigFloat {
        self.cc.e(self.p, RM)
    }

    pub fn racine(&self, x: &BigFloat) -> Calcul {
        if self.est_negatif(x) {
            return Err("racine d'un nombre négatif".into());
        }
        Self::net(x.sqrt(self.p, RM))
    }

    pub fn puissance(&mut self, base: &BigFloat, exposant: &BigFloat) -> Calcul {
        if exposant.is_zero() {
            return Ok(self.entier(1));
        }
        if base.is_zero() {
            return if self.est_negatif(exposant) { Err("division par zéro".into()) } else { Ok(self.zero()) };
        }
        if exposant.is_int() {
            if let Some(n) = self.en_entier(exposant).filter(|n| n.abs() <= PUISSANCE_ENTIERE_MAX) {
                return self.puissance_entiere(base, n);
            }
        }
        if self.est_negatif(base) {
            if !exposant.is_int() {
                return Err("puissance d'un nombre négatif à exposant non entier".into());
            }
            // Un exposant entier ÉNORME : le signe suit sa parité.
            let impair = !exposant.rem(&self.entier(2)).is_zero();
            let magnitude = self.exp_ln(&base.abs(), exposant)?;
            return Ok(if impair { magnitude.neg() } else { magnitude });
        }
        self.exp_ln(base, exposant)
    }

    /// `base^exposant` = exp(exposant · ln base). ⛔ PAS `BigFloat::pow` : quand le
    /// résultat est EXACT (`16^0,25` = 2), son arrondi correct ne se termine jamais.
    fn exp_ln(&mut self, base: &BigFloat, exposant: &BigFloat) -> Calcul {
        let l = self.ln(base)?;
        let produit = self.mul(exposant, &l)?;
        Self::net(produit.exp(self.p, RM, self.cc))
    }

    /// Exponentiation par carrés répétés : exacte autant que la précision le permet.
    fn puissance_entiere(&self, base: &BigFloat, n: i128) -> Calcul {
        let mut reste = n.unsigned_abs();
        let mut courant = base.clone();
        let mut resultat = self.entier(1);
        while reste > 0 {
            if reste & 1 == 1 {
                resultat = self.mul(&resultat, &courant)?;
            }
            reste >>= 1;
            if reste > 0 {
                courant = self.mul(&courant, &courant)?;
            }
        }
        if n < 0 {
            self.div(&self.entier(1), &resultat)
        } else {
            Ok(resultat)
        }
    }

    // -----------------------------------------------------------------
    // LES ANGLES
    // -----------------------------------------------------------------

    /// Le facteur qui ramène l'unité `angle` en radians : π/180, π/200, 2π ou 1.
    pub fn vers_radians(&mut self, x: &BigFloat, angle: Angle) -> Calcul {
        let pi = self.pi();
        match angle {
            Angle::Radians => Ok(x.clone()),
            Angle::Degres => self.div(&self.mul(x, &pi)?, &self.entier(180)),
            Angle::Grades => self.div(&self.mul(x, &pi)?, &self.entier(200)),
            Angle::Tours => self.mul(x, &self.mul(&pi, &self.entier(2))?),
        }
    }

    pub fn depuis_radians(&mut self, x: &BigFloat, angle: Angle) -> Calcul {
        let pi = self.pi();
        match angle {
            Angle::Radians => Ok(x.clone()),
            Angle::Degres => self.div(&self.mul(x, &self.entier(180))?, &pi),
            Angle::Grades => self.div(&self.mul(x, &self.entier(200))?, &pi),
            Angle::Tours => self.div(x, &self.mul(&pi, &self.entier(2))?),
        }
    }

    /// `sin(π)` vaut 1e-60 en flottants, pas 0 : sous le seuil des résidus, 0.
    fn sans_residu(&self, v: BigFloat, argument: &BigFloat) -> BigFloat {
        let un = self.entier(1);
        let echelle = if self.plus_petit(&argument.abs(), &un) { un } else { argument.abs() };
        let limite = self.seuil.mul(&echelle, self.p, RM);
        if self.plus_petit(&v.abs(), &limite) {
            self.zero()
        } else {
            v
        }
    }

    pub fn sin(&mut self, x: &BigFloat, angle: Angle) -> Calcul {
        let r = self.vers_radians(x, angle)?;
        let v = Self::net(r.sin(self.p, RM, self.cc))?;
        Ok(self.sans_residu(v, &r))
    }

    pub fn cos(&mut self, x: &BigFloat, angle: Angle) -> Calcul {
        let r = self.vers_radians(x, angle)?;
        let v = Self::net(r.cos(self.p, RM, self.cc))?;
        Ok(self.sans_residu(v, &r))
    }

    pub fn tan(&mut self, x: &BigFloat, angle: Angle) -> Calcul {
        let r = self.vers_radians(x, angle)?;
        let cosinus = Self::net(r.cos(self.p, RM, self.cc))?;
        if self.sans_residu(cosinus.clone(), &r).is_zero() {
            return Err("tangente non définie".into());
        }
        let sinus = Self::net(r.sin(self.p, RM, self.cc))?;
        let sinus = self.sans_residu(sinus, &r);
        self.div(&sinus, &cosinus)
    }

    pub fn arc(&mut self, nom: &str, x: &BigFloat, angle: Angle) -> Calcul {
        let un = self.entier(1);
        let hors = self.plus_petit(&un, &x.abs());
        let r = match nom {
            "asin" if hors => return Err("arc sinus hors de [−1 ; 1]".into()),
            "acos" if hors => return Err("arc cosinus hors de [−1 ; 1]".into()),
            "asin" => x.asin(self.p, RM, self.cc),
            "acos" => x.acos(self.p, RM, self.cc),
            _ => x.atan(self.p, RM, self.cc),
        };
        let r = Self::net(r)?;
        let v = self.depuis_radians(&r, angle)?;
        Ok(self.sans_residu(v, &un))
    }

    pub fn ln(&mut self, x: &BigFloat) -> Calcul {
        if x.is_zero() || self.est_negatif(x) {
            return Err("logarithme d'un nombre ≤ 0".into());
        }
        Self::net(x.ln(self.p, RM, self.cc))
    }

    pub fn log10(&mut self, x: &BigFloat) -> Calcul {
        if x.is_zero() || self.est_negatif(x) {
            return Err("logarithme d'un nombre ≤ 0".into());
        }
        Self::net(x.log10(self.p, RM, self.cc))
    }

    // -----------------------------------------------------------------
    // LES CONVERSIONS
    // -----------------------------------------------------------------

    /// Décompose `x` en chiffres décimaux.
    pub fn decomposer(&mut self, x: &BigFloat) -> Result<Decimal, String> {
        if x.is_nan() {
            return Err("résultat indéfini".into());
        }
        if x.is_inf() {
            return Err("nombre trop grand".into());
        }
        if x.is_zero() {
            return Ok(Decimal { negatif: false, chiffres: Vec::new(), exp: 0 });
        }
        let texte = x.format(Radix::Dec, RM, self.cc).map_err(|e| format!("affichage impossible : {e:?}"))?;
        lire_decimal(&texte)
    }

    /// La valeur entière de `x`, si elle en est une et tient dans un `i128`.
    pub fn en_entier(&mut self, x: &BigFloat) -> Option<i128> {
        if !x.is_int() {
            return None;
        }
        let d = self.decomposer(x).ok()?;
        if d.chiffres.is_empty() {
            return Some(0);
        }
        // d1,d2d3… × 10^exp, entier : exp + 1 chiffres avant la virgule.
        let longueur = usize::try_from(d.exp + 1).ok()?;
        if longueur > 38 {
            return None;
        }
        let mut valeur: i128 = 0;
        for i in 0..longueur {
            valeur = valeur.checked_mul(10)?.checked_add(i128::from(d.chiffres.get(i).copied().unwrap_or(0)))?;
        }
        Some(if d.negatif { -valeur } else { valeur })
    }

    /// Le nombre en texte RELISIBLE à pleine précision (`-1.2345e6`, point décimal) :
    /// la forme où variables et `ans` se rangent, sans la perte de l'affichage.
    pub fn texte_brut(&mut self, x: &BigFloat) -> Result<String, String> {
        let d = self.decomposer(x)?.arrondi(self.chiffres + CHIFFRES_GARDE);
        if d.chiffres.is_empty() {
            return Ok("0".into());
        }
        let chiffres: String = d.chiffres.iter().map(|c| char::from(b'0' + c)).collect();
        let (tete, queue) = chiffres.split_at(1);
        let point = if queue.is_empty() { String::new() } else { format!(".{queue}") };
        Ok(format!("{}{tete}{point}e{}", if d.negatif { "-" } else { "" }, d.exp))
    }

    pub fn vers_f64(&mut self, x: &BigFloat) -> Result<f64, String> {
        let d = self.decomposer(x)?;
        if d.chiffres.is_empty() {
            return Ok(0.0);
        }
        let mantisse: String = d.chiffres.iter().map(|c| char::from(b'0' + c)).collect();
        let texte = format!("{}0.{mantisse}e{}", if d.negatif { "-" } else { "" }, d.exp + 1);
        texte.parse::<f64>().map_err(|_| "nombre illisible".to_string())
    }

    /// `from_i128` rend NaN quand `p` < 128 bits : l'entier se monte en deux moitiés de 64 bits.
    pub fn depuis_entier(&self, n: i128) -> BigFloat {
        let a = n.unsigned_abs();
        let (haut, bas) = ((a >> 64) as u64, a as u64);
        let deux_puissance_64 = BigFloat::from_u64(1 << 63, self.p).mul(&BigFloat::from_u8(2, self.p), self.p, RM);
        let v = BigFloat::from_u64(haut, self.p).mul(&deux_puissance_64, self.p, RM).add(&BigFloat::from_u64(bas, self.p), self.p, RM);
        if n < 0 { v.neg() } else { v }
    }
}

/// Relit la sortie de `BigFloat::format` : `-1.2345e+6`, `0.0e+0`.
fn lire_decimal(texte: &str) -> Result<Decimal, String> {
    let illisible = || format!("affichage illisible : {texte}");
    let (negatif, reste) = match texte.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, texte.strip_prefix('+').unwrap_or(texte)),
    };
    let (mantisse, exposant) = match reste.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().map_err(|_| illisible())?),
        None => (reste, 0),
    };
    let (entier, fraction) = mantisse.split_once('.').unwrap_or((mantisse, ""));
    let mut chiffres: Vec<u8> = Vec::with_capacity(entier.len() + fraction.len());
    for c in entier.chars().chain(fraction.chars()) {
        chiffres.push(c.to_digit(10).ok_or_else(illisible)? as u8);
    }
    // Le point se trouve après `entier.len()` chiffres : on le ramène après le premier non nul.
    let zeros_de_tete = chiffres.iter().take_while(|&&c| c == 0).count();
    if zeros_de_tete == chiffres.len() {
        return Ok(Decimal { negatif: false, chiffres: Vec::new(), exp: 0 });
    }
    let exp = exposant + entier.len() as i64 - 1 - zeros_de_tete as i64;
    chiffres.drain(..zeros_de_tete);
    while chiffres.last() == Some(&0) {
        chiffres.pop();
    }
    Ok(Decimal { negatif, chiffres, exp })
}

// ---------------------------------------------------------------------
// L'AFFICHAGE
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Notation {
    /// Décimale entre 1e-9 et 1e15, scientifique au-delà.
    #[default]
    Auto,
    Scientifique,
    /// Exposant multiple de 3.
    Ingenieur,
}

impl Notation {
    pub fn nom(self) -> &'static str {
        match self {
            Notation::Auto => "auto",
            Notation::Scientifique => "sci",
            Notation::Ingenieur => "ing",
        }
    }

    pub fn depuis_nom(nom: &str) -> Option<Self> {
        match nom {
            "auto" => Some(Notation::Auto),
            "sci" => Some(Notation::Scientifique),
            "ing" => Some(Notation::Ingenieur),
            _ => None,
        }
    }
}

/// La base d'affichage d'un entier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Base {
    #[default]
    Decimale,
    Hexa,
    Octale,
    Binaire,
}

impl Base {
    pub fn nom(self) -> &'static str {
        match self {
            Base::Decimale => "dec",
            Base::Hexa => "hex",
            Base::Octale => "oct",
            Base::Binaire => "bin",
        }
    }

    pub fn depuis_nom(nom: &str) -> Option<Self> {
        match nom {
            "dec" => Some(Base::Decimale),
            "hex" => Some(Base::Hexa),
            "oct" => Some(Base::Octale),
            "bin" => Some(Base::Binaire),
            _ => None,
        }
    }
}

const AUTO_EXP_MIN: i64 = -9;
const AUTO_EXP_MAX: i64 = 14;

impl Ctx<'_> {
    /// Le résultat tel qu'il s'affiche ET se relit : `chiffres` chiffres significatifs,
    /// virgule décimale, `0xFF` / `0b101` / `0o17` pour les entiers hors base 10.
    pub fn formater(&mut self, x: &BigFloat, notation: Notation, base: Base) -> Result<String, String> {
        if base != Base::Decimale {
            if let Some(n) = self.en_entier(x) {
                return Ok(ecrire_entier(n, base));
            }
        }
        let d = self.decomposer(x)?.arrondi(self.chiffres);
        Ok(ecrire_decimal(&d, notation))
    }
}

fn ecrire_entier(n: i128, base: Base) -> String {
    let signe = if n < 0 { "-" } else { "" };
    let a = n.unsigned_abs();
    match base {
        Base::Hexa => format!("{signe}0x{a:X}"),
        Base::Octale => format!("{signe}0o{a:o}"),
        Base::Binaire => format!("{signe}0b{a:b}"),
        Base::Decimale => format!("{n}"),
    }
}

fn ecrire_decimal(d: &Decimal, notation: Notation) -> String {
    if d.chiffres.is_empty() {
        return "0".into();
    }
    let signe = if d.negatif { "-" } else { "" };
    let texte = |c: &[u8]| -> String { c.iter().map(|c| char::from(b'0' + c)).collect() };
    let plain = notation == Notation::Auto && (AUTO_EXP_MIN..=AUTO_EXP_MAX).contains(&d.exp);
    if plain {
        return if d.exp >= 0 {
            let avant = d.exp as usize + 1;
            let mut entier = texte(&d.chiffres[..avant.min(d.chiffres.len())]);
            entier.push_str(&"0".repeat(avant.saturating_sub(d.chiffres.len())));
            let fraction = if d.chiffres.len() > avant { texte(&d.chiffres[avant..]) } else { String::new() };
            if fraction.is_empty() { format!("{signe}{entier}") } else { format!("{signe}{entier},{fraction}") }
        } else {
            format!("{signe}0,{}{}", "0".repeat((-d.exp - 1) as usize), texte(&d.chiffres))
        };
    }
    let (exp, avant) = if notation == Notation::Ingenieur {
        let e = d.exp.div_euclid(3) * 3;
        (e, (d.exp - e) as usize + 1)
    } else {
        (d.exp, 1)
    };
    let mut entier = texte(&d.chiffres[..avant.min(d.chiffres.len())]);
    entier.push_str(&"0".repeat(avant.saturating_sub(d.chiffres.len())));
    let fraction = if d.chiffres.len() > avant { texte(&d.chiffres[avant..]) } else { String::new() };
    if fraction.is_empty() { format!("{signe}{entier}e{exp}") } else { format!("{signe}{entier},{fraction}e{exp}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avec<R>(f: impl FnOnce(&mut Ctx) -> R) -> R {
        avec_ctx(20, f)
    }

    #[test]
    fn la_decomposition_relit_la_sortie_d_astro_float() {
        assert_eq!(
            lire_decimal("-1.2345e+6").unwrap(),
            Decimal { negatif: true, chiffres: vec![1, 2, 3, 4, 5], exp: 6 }
        );
        assert_eq!(lire_decimal("0.0e+0").unwrap().chiffres, Vec::<u8>::new());
        assert_eq!(lire_decimal("5.0e-3").unwrap(), Decimal { negatif: false, chiffres: vec![5], exp: -3 });
    }

    #[test]
    fn l_arrondi_propage_la_retenue() {
        let d = Decimal { negatif: false, chiffres: vec![9, 9, 9, 6], exp: 2 }.arrondi(3);
        assert_eq!((d.chiffres, d.exp), (vec![1], 3));
        let d = Decimal { negatif: false, chiffres: vec![1, 2, 4, 9], exp: 0 }.arrondi(3);
        assert_eq!((d.chiffres, d.exp), (vec![1, 2, 5], 0));
    }

    #[test]
    fn les_notations_s_ecrivent_et_se_relisent() {
        let d = |c: &[u8], exp: i64| Decimal { negatif: false, chiffres: c.to_vec(), exp };
        assert_eq!(ecrire_decimal(&d(&[1, 5], 20), Notation::Auto), "1,5e20");
        assert_eq!(ecrire_decimal(&d(&[1], -10), Notation::Auto), "1e-10");
        assert_eq!(ecrire_decimal(&d(&[1, 2, 3, 4], 2), Notation::Auto), "123,4");
        assert_eq!(ecrire_decimal(&d(&[1, 2], 5), Notation::Auto), "120000");
        assert_eq!(ecrire_decimal(&d(&[1, 2], -3), Notation::Auto), "0,0012");
        assert_eq!(ecrire_decimal(&d(&[1, 5], 4), Notation::Scientifique), "1,5e4");
        assert_eq!(ecrire_decimal(&d(&[1, 5], 4), Notation::Ingenieur), "15e3");
        assert_eq!(ecrire_decimal(&d(&[1, 5], 20), Notation::Ingenieur), "150e18");
        assert_eq!(ecrire_decimal(&d(&[1, 5], -4), Notation::Ingenieur), "150e-6");
    }

    #[test]
    fn un_tiers_a_vingt_chiffres_et_zero_sans_residu() {
        avec(|c| {
            let tiers = c.div(&c.entier(1), &c.entier(3)).unwrap();
            assert_eq!(c.formater(&tiers, Notation::Auto, Base::Decimale).unwrap(), "0,33333333333333333333");
            let (a, b) = (c.decimal("0.1").unwrap(), c.decimal("0.2").unwrap());
            let somme = c.add(&a, &b).unwrap();
            assert_eq!(c.formater(&somme, Notation::Auto, Base::Decimale).unwrap(), "0,3");
            let sinus = c.sin(&c.entier(180), Angle::Degres).unwrap();
            assert_eq!(c.formater(&sinus, Notation::Auto, Base::Decimale).unwrap(), "0");
            assert!(c.tan(&c.entier(90), Angle::Degres).is_err());
        });
    }

    #[test]
    fn pi_a_cent_chiffres() {
        avec_ctx(100, |c| {
            let pi = c.pi();
            let texte = c.formater(&pi, Notation::Auto, Base::Decimale).unwrap();
            assert_eq!(
                texte,
                "3,141592653589793238462643383279502884197169399375105820974944592307816406286208998628034825342117068"
            );
        });
    }

    #[test]
    fn les_puissances_entieres_sont_exactes_et_le_signe_suit() {
        avec(|c| {
            let deux = c.entier(2);
            let p = c.puissance(&deux, &c.entier(100)).unwrap();
            assert_eq!(c.formater(&p, Notation::Auto, Base::Decimale).unwrap(), "1,2676506002282294015e30");
            let neg = c.puissance(&c.entier(2).neg(), &c.entier(3)).unwrap();
            assert_eq!(c.formater(&neg, Notation::Auto, Base::Decimale).unwrap(), "-8");
            let demi = c.decimal("0.5").unwrap();
            assert!(c.puissance(&c.entier(2).neg(), &demi).is_err());
            assert!(c.puissance(&c.zero(), &c.entier(1).neg()).is_err());
            let inv = c.puissance(&c.entier(2), &c.entier(2).neg()).unwrap();
            assert_eq!(c.formater(&inv, Notation::Auto, Base::Decimale).unwrap(), "0,25");
        });
    }

    #[test]
    fn les_bases_n_affichent_que_des_entiers() {
        avec(|c| {
            let n = c.entier(255);
            assert_eq!(c.formater(&n, Notation::Auto, Base::Hexa).unwrap(), "0xFF");
            assert_eq!(c.formater(&n, Notation::Auto, Base::Binaire).unwrap(), "0b11111111");
            assert_eq!(c.formater(&n, Notation::Auto, Base::Octale).unwrap(), "0o377");
            let demi = c.decimal("0.5").unwrap();
            assert_eq!(c.formater(&demi, Notation::Auto, Base::Hexa).unwrap(), "0,5", "un non-entier reste décimal");
            assert_eq!(c.en_entier(&c.entier(7).neg()), Some(-7));
            assert_eq!(c.en_entier(&demi), None);
        });
    }

    #[test]
    fn les_conversions_vers_f64() {
        avec(|c| {
            let v = c.decimal("1.5e300").unwrap();
            assert_eq!(c.vers_f64(&v), Ok(1.5e300));
            assert_eq!(c.vers_f64(&c.zero()), Ok(0.0));
            let neg = c.decimal("-2.5").unwrap();
            assert_eq!(c.vers_f64(&neg), Ok(-2.5));
        });
    }
}
