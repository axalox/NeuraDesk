//! Les NOMBRES COMPLEXES de la calculatrice (`3+4j`, `sqrt(-4+0j)`).
//!
//! ⚠️ **PAS `num-complex`** : il exige les traits `Num` de `num-traits`, que
//! `BigFloat` n'implémente pas. Un `Val` est donc une paire `BigFloat` maison.
//!
//! **UN `Val` COMPLEXE LE RESTE** (`im` vaut `Some`, même nul) : `sqrt(-4+0j)`
//! rend `2j`, alors que `sqrt(-4)`, réel, reste une erreur — personne ne
//! s'attend à `ln(-1)` = π·j en tapant un calcul de tous les jours.
//! Les fonctions trigonométriques complexes comptent en RADIANS ramenés de
//! l'unité d'angle (`z · π/180` en degrés).

use astro_float_num::BigFloat;

use crate::win32::calcul_nombre::{Base, Ctx, Notation, RM};
use crate::win32::calculatrice::Angle;

/// Un nombre : réel (`im` = `None`) ou complexe.
#[derive(Clone)]
pub struct Val {
    pub re: BigFloat,
    pub im: Option<BigFloat>,
}

impl Val {
    pub fn reel(re: BigFloat) -> Self {
        Val { re, im: None }
    }

    pub fn est_complexe(&self) -> bool {
        self.im.is_some()
    }
}

type Rendu = Result<Val, String>;

/// Les noms que `Ctx::v_appeler` traite lui-même, réels compris.
const PARTIES: &[&str] = &["re", "im", "conj", "arg"];
const ENTIER_MAX: i128 = 1000;

impl Ctx<'_> {
    fn parties(&self, v: &Val) -> (BigFloat, BigFloat) {
        (v.re.clone(), v.im.clone().unwrap_or_else(|| self.zero()))
    }

    fn complexe(&self, re: BigFloat, im: BigFloat) -> Val {
        Val { re, im: Some(im) }
    }

    /// La valeur RÉELLE de `v` — refuse un complexe de partie imaginaire non nulle.
    pub fn reel_requis(&self, v: &Val, nom: &str) -> Result<BigFloat, String> {
        match &v.im {
            Some(i) if !i.is_zero() => Err(format!("{nom} : nombre réel attendu")),
            _ => Ok(v.re.clone()),
        }
    }

    pub fn v_add(&self, a: &Val, b: &Val) -> Rendu {
        if !a.est_complexe() && !b.est_complexe() {
            return Ok(Val::reel(self.add(&a.re, &b.re)?));
        }
        let ((ar, ai), (br, bi)) = (self.parties(a), self.parties(b));
        Ok(self.complexe(self.add(&ar, &br)?, self.add(&ai, &bi)?))
    }

    pub fn v_sub(&self, a: &Val, b: &Val) -> Rendu {
        self.v_add(a, &self.v_oppose(b))
    }

    pub fn v_oppose(&self, a: &Val) -> Val {
        Val { re: a.re.neg(), im: a.im.as_ref().map(BigFloat::neg) }
    }

    pub fn v_mul(&self, a: &Val, b: &Val) -> Rendu {
        if !a.est_complexe() && !b.est_complexe() {
            return Ok(Val::reel(self.mul(&a.re, &b.re)?));
        }
        let ((ar, ai), (br, bi)) = (self.parties(a), self.parties(b));
        let re = self.sub(&self.mul(&ar, &br)?, &self.mul(&ai, &bi)?)?;
        let im = self.add(&self.mul(&ar, &bi)?, &self.mul(&ai, &br)?)?;
        Ok(self.complexe(re, im))
    }

    pub fn v_div(&self, a: &Val, b: &Val) -> Rendu {
        if !a.est_complexe() && !b.est_complexe() {
            return Ok(Val::reel(self.div(&a.re, &b.re)?));
        }
        let ((ar, ai), (br, bi)) = (self.parties(a), self.parties(b));
        let denominateur = self.add(&self.mul(&br, &br)?, &self.mul(&bi, &bi)?)?;
        let re = self.div(&self.add(&self.mul(&ar, &br)?, &self.mul(&ai, &bi)?)?, &denominateur)?;
        let im = self.div(&self.sub(&self.mul(&ai, &br)?, &self.mul(&ar, &bi)?)?, &denominateur)?;
        Ok(self.complexe(re, im))
    }

    fn module(&self, re: &BigFloat, im: &BigFloat) -> Result<BigFloat, String> {
        self.racine(&self.add(&self.mul(re, re)?, &self.mul(im, im)?)?)
    }

    /// Racine principale, en forme fermée : `sqrt(-4+0j)` vaut EXACTEMENT `2j`.
    pub fn v_sqrt(&self, z: &Val) -> Rendu {
        let (a, b) = self.parties(z);
        let r = self.module(&a, &b)?;
        let deux = self.entier(2);
        let re = self.racine(&self.div(&self.add(&r, &a)?, &deux)?)?;
        let im = self.racine(&self.div(&self.sub(&r, &a)?, &deux)?)?;
        Ok(self.complexe(re, if self.est_negatif(&b) { im.neg() } else { im }))
    }

    pub fn v_exp(&mut self, z: &Val) -> Rendu {
        let (a, b) = self.parties(z);
        let e = Self::net(a.exp(self.p, RM, self.cc))?;
        let (c, s) = (self.cos(&b, Angle::Radians)?, self.sin(&b, Angle::Radians)?);
        Ok(self.complexe(self.mul(&e, &c)?, self.mul(&e, &s)?))
    }

    pub fn v_ln(&mut self, z: &Val) -> Rendu {
        let (a, b) = self.parties(z);
        if a.is_zero() && b.is_zero() {
            return Err("logarithme de 0".into());
        }
        let m = self.module(&a, &b)?;
        let re = self.ln(&m)?;
        let im = self.atan2(&b, &a, Angle::Radians)?;
        Ok(self.complexe(re, im))
    }

    pub fn v_pow(&mut self, base: &Val, exposant: &Val) -> Rendu {
        if let (None, Some(n)) = (&exposant.im, self.en_entier(&exposant.re)) {
            if n.abs() <= ENTIER_MAX {
                let mut reste = n.unsigned_abs();
                let (mut courant, mut r) = (base.clone(), Val::reel(self.entier(1)));
                while reste > 0 {
                    if reste & 1 == 1 {
                        r = self.v_mul(&r, &courant)?;
                    }
                    reste >>= 1;
                    if reste > 0 {
                        courant = self.v_mul(&courant, &courant)?;
                    }
                }
                return if n < 0 { self.v_div(&Val::reel(self.entier(1)), &r) } else { Ok(r) };
            }
        }
        let (a, b) = self.parties(base);
        if a.is_zero() && b.is_zero() {
            return if self.est_negatif(&exposant.re) { Err("division par zéro".into()) } else { Ok(Val::reel(self.zero())) };
        }
        let l = self.v_ln(base)?;
        let produit = self.v_mul(exposant, &l)?;
        self.v_exp(&produit)
    }

    fn v_hyperbolique(&mut self, x: &BigFloat) -> Result<(BigFloat, BigFloat), String> {
        Ok((Self::net(x.sinh(self.p, RM, self.cc))?, Self::net(x.cosh(self.p, RM, self.cc))?))
    }

    /// `(sin z, cos z)` — `z` ramené de l'unité d'angle en radians.
    fn v_sin_cos(&mut self, z: &Val, angle: Angle) -> Result<(Val, Val), String> {
        let (a, b) = self.parties(z);
        let (a, b) = (self.vers_radians(&a, angle)?, self.vers_radians(&b, angle)?);
        let (sa, ca) = (self.sin(&a, Angle::Radians)?, self.cos(&a, Angle::Radians)?);
        let (sh, ch) = self.v_hyperbolique(&b)?;
        let sin = self.complexe(self.mul(&sa, &ch)?, self.mul(&ca, &sh)?);
        let cos = self.complexe(self.mul(&ca, &ch)?, self.mul(&sa, &sh)?.neg());
        Ok((sin, cos))
    }

    /// Applique `nom` à des arguments réels OU complexes.
    pub fn v_appeler(&mut self, nom: &str, args: &[Val], angle: Angle) -> Rendu {
        if PARTIES.contains(&nom) {
            let [z] = args else { return Err(format!("« {nom} » attend 1 argument")) };
            let (a, b) = self.parties(z);
            return Ok(match nom {
                "re" => Val::reel(a),
                "im" => Val::reel(b),
                "conj" => Val { re: a, im: z.im.as_ref().map(|_| b.neg()) },
                _ => {
                    if a.is_zero() && b.is_zero() {
                        return Err("arg(0) n'est pas défini".into());
                    }
                    Val::reel(self.atan2(&b, &a, angle)?)
                }
            });
        }
        if args.iter().all(|a| !a.est_complexe()) {
            let reels: Vec<BigFloat> = args.iter().map(|a| a.re.clone()).collect();
            return Ok(Val::reel(self.appeler(nom, &reels, angle)?));
        }
        let [z] = args else { return Err(format!("« {nom} » ne s'applique pas aux nombres complexes")) };
        match nom {
            "abs" => {
                let (a, b) = self.parties(z);
                Ok(Val::reel(self.module(&a, &b)?))
            }
            "sqrt" | "racine" => self.v_sqrt(z),
            "exp" => self.v_exp(z),
            "ln" => self.v_ln(z),
            "sin" => Ok(self.v_sin_cos(z, angle)?.0),
            "cos" => Ok(self.v_sin_cos(z, angle)?.1),
            "tan" => {
                let (s, c) = self.v_sin_cos(z, angle)?;
                self.v_div(&s, &c)
            }
            _ => Err(format!("« {nom} » ne s'applique pas aux nombres complexes")),
        }
    }

    /// L'unité imaginaire.
    pub fn unite_imaginaire(&self) -> Val {
        self.complexe(self.zero(), self.entier(1))
    }

    /// `3+4j`, `-2j`, `1-j` : ce qui s'affiche ET se relit.
    pub fn formater_val(&mut self, v: &Val, notation: Notation, base: Base) -> Result<String, String> {
        let Some(im) = &v.im else { return self.formater(&v.re, notation, base) };
        let re = self.formater(&v.re, notation, Base::Decimale)?;
        let im = self.formater(im, notation, Base::Decimale)?;
        if im == "0" {
            return Ok(re);
        }
        let (negatif, absolu) = match im.strip_prefix('-') {
            Some(reste) => (true, reste.to_string()),
            None => (false, im),
        };
        let coefficient = if absolu == "1" { String::new() } else { absolu };
        if re == "0" {
            return Ok(format!("{}{coefficient}j", if negatif { "-" } else { "" }));
        }
        Ok(format!("{re}{}{coefficient}j", if negatif { "-" } else { "+" }))
    }

    /// Le texte BRUT (pleine précision) : `1e0-2e0j`.
    pub fn brut_val(&mut self, v: &Val) -> Result<String, String> {
        let re = self.texte_brut(&v.re)?;
        let Some(im) = &v.im else { return Ok(re) };
        let im = self.texte_brut(im)?;
        if im == "0" {
            return Ok(re);
        }
        Ok(match im.strip_prefix('-') {
            Some(absolu) => format!("{re}-{absolu}j"),
            None => format!("{re}+{im}j"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::calcul_nombre::avec_ctx;

    fn cx(c: &Ctx, re: f64, im: f64) -> Val {
        Val { re: c.de_f64(re), im: Some(c.de_f64(im)) }
    }

    fn voir(c: &mut Ctx, v: Rendu) -> String {
        c.formater_val(&v.unwrap(), Notation::Auto, Base::Decimale).unwrap()
    }

    #[test]
    fn les_quatre_operations_complexes() {
        avec_ctx(20, |c| {
            let (a, b) = (cx(c, 3.0, 4.0), cx(c, 1.0, -2.0));
            let r = c.v_add(&a, &b);
            assert_eq!(voir(c, r), "4+2j");
            let r = c.v_sub(&a, &b);
            assert_eq!(voir(c, r), "2+6j");
            let r = c.v_mul(&a, &b);
            assert_eq!(voir(c, r), "11-2j");
            let r = c.v_div(&a, &b);
            assert_eq!(voir(c, r), "-1+2j");
            let zero = cx(c, 0.0, 0.0);
            assert!(c.v_div(&a, &zero).is_err());
        });
    }

    #[test]
    fn l_affichage_se_relit() {
        avec_ctx(20, |c| {
            assert_eq!(c.formater_val(&cx(c, 0.0, 1.0), Notation::Auto, Base::Decimale).unwrap(), "j");
            assert_eq!(c.formater_val(&cx(c, 0.0, -2.0), Notation::Auto, Base::Decimale).unwrap(), "-2j");
            assert_eq!(c.formater_val(&cx(c, 1.0, -1.0), Notation::Auto, Base::Decimale).unwrap(), "1-j");
            assert_eq!(c.formater_val(&cx(c, 5.0, 0.0), Notation::Auto, Base::Decimale).unwrap(), "5");
            assert_eq!(c.brut_val(&cx(c, 1.0, -2.0)).unwrap(), "1e0-2e0j");
        });
    }

    #[test]
    fn racine_exponentielle_logarithme_et_puissances() {
        avec_ctx(20, |c| {
            let z = cx(c, -4.0, 0.0);
            let r = c.v_sqrt(&z);
            assert_eq!(voir(c, r), "2j", "la racine d'un négatif complexe est exacte");
            let ipi = Val { re: c.zero(), im: Some(c.pi()) };
            let r = c.v_exp(&ipi);
            assert_eq!(voir(c, r), "-1", "l'identité d'Euler, sans résidu");
            let r = c.v_ln(&cx(c, -1.0, 0.0));
            assert_eq!(voir(c, r), "3,1415926535897932385j");
            let j = c.unite_imaginaire();
            let r = c.v_pow(&j, &Val::reel(c.entier(2)));
            assert_eq!(voir(c, r), "-1", "j² = −1");
            let r = c.v_pow(&cx(c, 1.0, 1.0), &Val::reel(c.entier(8)));
            assert_eq!(voir(c, r), "16");
            let r = c.v_pow(&j, &Val::reel(c.entier(2).neg()));
            assert_eq!(voir(c, r), "-1");
        });
    }

    #[test]
    fn les_fonctions_sur_les_parties() {
        avec_ctx(20, |c| {
            let z = cx(c, 3.0, 4.0);
            let r = c.v_appeler("abs", std::slice::from_ref(&z), Angle::Degres);
            assert_eq!(voir(c, r), "5");
            let r = c.v_appeler("re", std::slice::from_ref(&z), Angle::Degres);
            assert_eq!(voir(c, r), "3");
            let r = c.v_appeler("im", std::slice::from_ref(&z), Angle::Degres);
            assert_eq!(voir(c, r), "4");
            let r = c.v_appeler("conj", std::slice::from_ref(&z), Angle::Degres);
            assert_eq!(voir(c, r), "3-4j");
            let j = c.unite_imaginaire();
            let r = c.v_appeler("arg", std::slice::from_ref(&j), Angle::Degres);
            assert_eq!(voir(c, r), "90");
            let r = c.v_appeler("sin", &[cx(c, 0.0, 0.0)], Angle::Degres);
            assert_eq!(voir(c, r), "0");
            assert!(c.v_appeler("gcd", std::slice::from_ref(&z), Angle::Degres).is_err());
            assert!(c.reel_requis(&z, "x").is_err());
        });
    }
}
