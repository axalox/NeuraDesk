//! Dérivée et intégrale NUMÉRIQUES (`diff(x^2; x; 3)`, `integral(sin(x); x; 0; π)`).
//!
//! ⚠️ **NUMÉRIQUES, PAS SYMBOLIQUES** : la calculatrice ne rend pas `2x`, elle
//! rend la valeur de la dérivée en un point. Les deux méthodes travaillent avec
//! une précision RELEVÉE (le double de bits) et n'écrivent que ce que l'on
//! demande d'afficher.
//!
//! - dérivée : différences finies centrées à 5 points, erreur en h⁴ ;
//! - intégrale : méthode de Romberg (trapèzes + extrapolation de Richardson),
//!   qui converge très vite sur une fonction lisse et REFUSE (« ne converge pas »)
//!   une singularité aux bornes (`1/√x` sur [0 ; 1]) plutôt que de rendre un
//!   résultat faux.

use astro_float_num::BigFloat;

use crate::win32::calcul_nombre::{Calcul, Ctx};

/// La fonction à analyser : valeur en `x`, avec le contexte pour calculer.
pub type Fonction<'f> = &'f mut dyn FnMut(&mut Ctx<'_>, &BigFloat) -> Calcul;

/// Niveaux de Romberg : 2^NIVEAUX_MAX évaluations au plus.
const NIVEAUX_MAX: usize = 11;
const NIVEAUX_MIN: usize = 3;
/// Bits ajoutés à 2× la précision de travail.
const BITS_EN_PLUS: usize = 64;

/// Exécute `f` avec la précision relevée, puis la remet.
fn precision_relevee<R>(ctx: &mut Ctx<'_>, f: impl FnOnce(&mut Ctx<'_>) -> R) -> R {
    let ancien = ctx.p;
    ctx.p = ancien * 2 + BITS_EN_PLUS;
    let r = f(ctx);
    ctx.p = ancien;
    r
}

pub fn derivee(ctx: &mut Ctx<'_>, f: Fonction, x: &BigFloat) -> Calcul {
    precision_relevee(ctx, |ctx| {
        // Troncature h⁴ ≈ 10^-(chiffres+8) ; l'arrondi, lui, est loin sous les bits relevés.
        let k = (ctx.chiffres + 8) / 4 + 1;
        let h = ctx.decimal(&format!("1e-{k}"))?;
        let h2 = ctx.mul(&h, &ctx.entier(2))?;
        let mut en = |ctx: &mut Ctx<'_>, delta: &BigFloat| -> Calcul {
            let point = ctx.add(x, delta)?;
            f(ctx, &point)
        };
        let (m2, m1) = (en(ctx, &h2.neg())?, en(ctx, &h.neg())?);
        let (p1, p2) = (en(ctx, &h)?, en(ctx, &h2)?);
        let huit = ctx.entier(8);
        let haut = ctx.add(&ctx.sub(&m2, &p2)?, &ctx.mul(&huit, &ctx.sub(&p1, &m1)?)?)?;
        ctx.div(&haut, &ctx.mul(&ctx.entier(12), &h)?)
    })
}

pub fn integrale(ctx: &mut Ctx<'_>, f: Fonction, a: &BigFloat, b: &BigFloat) -> Calcul {
    if a.cmp(b) == Some(0) {
        return Ok(ctx.zero());
    }
    precision_relevee(ctx, |ctx| romberg(ctx, f, a, b))
}

fn romberg(ctx: &mut Ctx<'_>, f: Fonction, a: &BigFloat, b: &BigFloat) -> Calcul {
    let tolerance = ctx.decimal(&format!("1e-{}", ctx.chiffres + 2))?;
    let deux = ctx.entier(2);
    let mut h = ctx.sub(b, a)?;
    let (fa, fb) = (f(ctx, a)?, f(ctx, b)?);
    let mut ligne_precedente = vec![ctx.div(&ctx.mul(&h, &ctx.add(&fa, &fb)?)?, &deux)?];
    for niveau in 1..=NIVEAUX_MAX {
        h = ctx.div(&h, &deux)?;
        let mut somme = ctx.zero();
        for i in 0..(1_u64 << (niveau - 1)) {
            let pas = ctx.mul(&h, &ctx.entier(2 * i + 1))?;
            let point = ctx.add(a, &pas)?;
            let valeur = f(ctx, &point)?;
            somme = ctx.add(&somme, &valeur)?;
        }
        let mut ligne = vec![ctx.add(&ctx.div(&ligne_precedente[0], &deux)?, &ctx.mul(&h, &somme)?)?];
        for j in 1..=niveau {
            let facteur = ctx.entier((1_u64 << (2 * j)) - 1);
            let ecart = ctx.sub(&ligne[j - 1], &ligne_precedente[j - 1])?;
            ligne.push(ctx.add(&ligne[j - 1], &ctx.div(&ecart, &facteur)?)?);
        }
        let (courant, avant) = (&ligne[niveau], &ligne_precedente[niveau - 1]);
        let ecart = ctx.sub(courant, avant)?.abs();
        let limite = ctx.mul(&tolerance, &courant.abs())?;
        let converge = ecart.is_zero() || ecart.cmp(&limite).is_some_and(|c| c <= 0);
        if niveau >= NIVEAUX_MIN && converge {
            return Ok(courant.clone());
        }
        ligne_precedente = ligne;
    }
    Err("l'intégrale ne converge pas (singularité ou fonction trop irrégulière)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::calcul_nombre::{avec_ctx, Base, Notation, RM};

    fn voir(c: &mut Ctx, v: Calcul) -> String {
        c.formater(&v.unwrap(), Notation::Auto, Base::Decimale).unwrap()
    }

    #[test]
    fn la_derivee_d_un_polynome_et_d_une_fonction_usuelle() {
        avec_ctx(20, |c| {
            let trois = c.entier(3);
            let r = derivee(c, &mut |c, x| c.mul(x, x), &trois);
            assert_eq!(voir(c, r), "6");
            let un = c.entier(1);
            let r = derivee(c, &mut |c, x| exponentielle(c, x), &un);
            assert_eq!(voir(c, r), "2,7182818284590452354", "d/dx eˣ = eˣ");
            let zero = c.zero();
            let r = derivee(c, &mut |c, x| c.sin(x, crate::win32::calculatrice::Angle::Radians), &zero);
            assert_eq!(voir(c, r), "1");
        });
    }

    fn exponentielle(c: &mut Ctx, x: &BigFloat) -> Calcul {
        Ctx::net(x.exp(c.p, RM, c.cc))
    }

    #[test]
    fn l_integrale_d_une_fonction_lisse() {
        avec_ctx(20, |c| {
            let (zero, trois) = (c.zero(), c.entier(3));
            let r = integrale(c, &mut |c, x| c.mul(x, x), &zero, &trois);
            assert_eq!(voir(c, r), "9");
            let pi = c.pi();
            let r = integrale(c, &mut |c, x| c.sin(x, crate::win32::calculatrice::Angle::Radians), &zero, &pi);
            assert_eq!(voir(c, r), "2");
            let r = integrale(c, &mut |c, x| c.mul(x, x), &trois, &zero);
            assert_eq!(voir(c, r), "-9", "des bornes inversées changent le signe");
            let r = integrale(c, &mut |c, x| c.mul(x, x), &trois, &trois);
            assert_eq!(voir(c, r), "0");
        });
    }

    #[test]
    fn une_singularite_est_refusee() {
        avec_ctx(20, |c| {
            let (zero, un) = (c.zero(), c.entier(1));
            let r = integrale(c, &mut |c, x| c.div(&c.entier(1), x), &zero, &un);
            assert!(r.is_err(), "1/x sur [0 ; 1] ne doit pas rendre un nombre");
        });
    }
}
