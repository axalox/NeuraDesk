//! **« GARDER CETTE TAILLE DE BARRE ? »** — DEMANDE (2026-12-24) : un utilisateur avait tant réduit la barre de droite
//! qu'il ne voyait plus l'icône des Réglages. Après une réduction, la taille d'avant revient au bout de `DELAI` si
//! personne ne confirme ; tant qu'elle n'est pas confirmée, elle n'est pas enregistrée.

use std::time::{Duration, Instant};

/// Le curseur doit s'être posé : on demande une fois, pas à chaque pixel.
const REPOS: Duration = Duration::from_secs(1);
pub const DELAI: Duration = Duration::from_secs(10);

pub struct Garde {
    /// La dernière taille acceptée, `[haut, gauche, droite, bas]`.
    sure: [f32; 4],
    vu: [f32; 4],
    depuis: Instant,
    echeance: Option<Instant>,
}

#[derive(Debug, PartialEq)]
pub enum Suite {
    Rien,
    Demander,
    Revenir([f32; 4]),
}

impl Garde {
    pub fn new(tailles: [f32; 4], maintenant: Instant) -> Self {
        Self { sure: tailles, vu: tailles, depuis: maintenant, echeance: None }
    }

    pub fn suivre(&mut self, tailles: [f32; 4], en_glisse: bool, maintenant: Instant) -> Suite {
        if let Some(echeance) = self.echeance {
            return if maintenant >= echeance { self.refuser() } else { Suite::Rien };
        }
        if tailles != self.vu || en_glisse {
            self.vu = tailles;
            self.depuis = maintenant;
        } else if tailles != self.sure && maintenant.duration_since(self.depuis) >= REPOS {
            if tailles.iter().zip(self.sure).any(|(t, s)| *t < s) {
                self.echeance = Some(maintenant + DELAI);
                return Suite::Demander;
            }
            self.sure = tailles;
        }
        Suite::Rien
    }

    pub fn en_attente(&self) -> bool {
        self.echeance.is_some()
    }

    pub fn accepter(&mut self, tailles: [f32; 4]) {
        if self.echeance.take().is_some() {
            self.sure = tailles;
            self.vu = tailles;
        }
    }

    pub fn refuser(&mut self) -> Suite {
        if self.echeance.take().is_none() {
            return Suite::Rien;
        }
        self.vu = self.sure;
        Suite::Revenir(self.sure)
    }

    /// Ce qui va au disque : une réduction n'y entre qu'une fois confirmée.
    pub fn a_enregistrer(&self, tailles: [f32; 4]) -> [f32; 4] {
        std::array::from_fn(|i| tailles[i].max(self.sure[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVANT: [f32; 4] = [70.0, 88.0, 154.0, 60.0];
    const REDUITE: [f32; 4] = [70.0, 88.0, 112.0, 60.0];

    fn reduite() -> (Garde, Instant) {
        let t0 = Instant::now();
        let mut g = Garde::new(AVANT, t0);
        // Un glissement : rien n'est demandé tant que la souris tient le curseur.
        assert_eq!(g.suivre([70.0, 88.0, 130.0, 60.0], true, t0), Suite::Rien);
        assert_eq!(g.suivre(REDUITE, true, t0 + REPOS * 3), Suite::Rien);
        assert_eq!(g.suivre(REDUITE, false, t0 + REPOS * 4), Suite::Demander);
        (g, t0 + REPOS * 4)
    }

    #[test]
    fn sans_reponse_la_taille_d_avant_le_glissement_revient() {
        let (mut g, t) = reduite();
        assert_eq!(g.a_enregistrer(REDUITE), AVANT);
        assert_eq!(g.suivre(REDUITE, false, t + DELAI - REPOS), Suite::Rien);
        assert_eq!(g.suivre(REDUITE, false, t + DELAI), Suite::Revenir(AVANT));
        assert_eq!(g.suivre(AVANT, false, t + DELAI * 2), Suite::Rien);
    }

    #[test]
    fn acceptee_elle_reste_et_refusee_elle_revient() {
        let (mut g, t) = reduite();
        g.accepter(REDUITE);
        assert_eq!((g.a_enregistrer(REDUITE), g.suivre(REDUITE, false, t + DELAI * 2)), (REDUITE, Suite::Rien));
        assert_eq!(reduite().0.refuser(), Suite::Revenir(AVANT));
    }

    #[test]
    fn un_agrandissement_ne_demande_rien() {
        let t0 = Instant::now();
        let mut g = Garde::new(REDUITE, t0);
        g.suivre(AVANT, false, t0);
        assert_eq!(g.suivre(AVANT, false, t0 + REPOS * 2), Suite::Rien);
        assert_eq!(g.a_enregistrer(AVANT), AVANT);
    }
}
