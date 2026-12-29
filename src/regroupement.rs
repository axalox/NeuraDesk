//! **REGROUPER LES ÉCRITURES D'UN CURSEUR** — un curseur émet une action PAR PAS, et
//! chacune relisait puis réécrivait son fichier sur le fil d'interface (trois lectures et une
//! écriture pour `zones.toml`).
//!
//! La valeur s'applique tout de suite en mémoire ; le fichier, lui, attend [`CALME`] sans
//! nouveau pas. Un geste qui n'en finit pas est quand même écrit tous les [`RETARD_MAX`].
//!
//! ⛔ **RIEN N'EST ÉCRIT ICI** : ce module dit seulement QUAND. La boucle (`app::run`) écrit, et
//! vide ce qui reste en sortant — donc avant qu'un import de configuration ne s'applique.

use std::time::{Duration, Instant};

/// Le silence attendu après le dernier pas.
pub const CALME: Duration = Duration::from_millis(400);
/// Le retard maximal depuis le premier pas non écrit.
pub const RETARD_MAX: Duration = Duration::from_secs(2);

/// Combien d'écritures ratées de suite avant d'abandonner, jusqu'au prochain pas.
const ESSAIS_MAX: u32 = 3;

#[derive(Debug, Default)]
pub struct Regroupement {
    /// Une écriture en attente : `(premier pas, dernier pas)`.
    attente: Option<(Instant, Instant)>,
    echecs: u32,
}

impl Regroupement {
    pub const fn new() -> Self {
        Self { attente: None, echecs: 0 }
    }

    /// Un pas du curseur vient d'être appliqué en mémoire.
    pub fn noter(&mut self, maintenant: Instant) {
        let premier = self.attente.map_or(maintenant, |(premier, _)| premier);
        self.attente = Some((premier, maintenant));
        self.echecs = 0;
    }

    /// L'écriture due a échoué : la remet en attente, ou rend `false` après [`ESSAIS_MAX`] échecs.
    /// ⛔ Un échec peut être DURABLE (fichier illisible, disque plein) : sans cette borne, on
    /// relirait et réécrirait toutes les 400 ms jusqu'à la fermeture.
    pub fn reporter(&mut self, maintenant: Instant) -> bool {
        self.echecs += 1;
        let encore = self.echecs < ESSAIS_MAX;
        if encore {
            self.attente = Some((maintenant, maintenant));
        }
        encore
    }

    /// Faut-il écrire maintenant ? Rend `true` UNE fois par écriture due. `forcer` : en sortant,
    /// on n'attend plus le calme — mais sans rien en attente, il n'y a toujours rien à écrire.
    pub fn prendre(&mut self, maintenant: Instant, forcer: bool) -> bool {
        let Some((premier, dernier)) = self.attente else { return false };
        let echu = maintenant.saturating_duration_since(dernier) >= CALME
            || maintenant.saturating_duration_since(premier) >= RETARD_MAX;
        if echu || forcer {
            self.attente = None;
        }
        echu || forcer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_rafale_ne_donne_qu_une_ecriture_apres_le_calme() {
        let t = Instant::now();
        let mut r = Regroupement::new();
        for pas in 0..20 {
            let instant = t + Duration::from_millis(pas * 16);
            r.noter(instant);
            assert!(!r.prendre(instant, false), "pas {pas} : trop tôt");
        }
        let dernier = t + Duration::from_millis(19 * 16);
        assert!(!r.prendre(dernier + CALME - Duration::from_millis(1), false));
        assert!(r.prendre(dernier + CALME, false));
        assert!(!r.prendre(dernier + CALME * 2, false), "une seule fois");
    }

    #[test]
    fn un_geste_interminable_est_quand_meme_ecrit() {
        let t = Instant::now();
        let mut r = Regroupement::new();
        let mut ecritures = 0;
        for pas in 0..300 {
            let instant = t + Duration::from_millis(pas * 16);
            r.noter(instant);
            ecritures += u32::from(r.prendre(instant, false));
        }
        assert_eq!(ecritures, 2, "4,8 s de glissement : une écriture toutes les deux secondes");
    }

    #[test]
    fn un_echec_durable_finit_par_abandonner_et_un_nouveau_pas_relance() {
        let mut t = Instant::now();
        let mut r = Regroupement::new();
        for _ in 0..2 {
            r.noter(t);
            let mut essais = 0;
            for _ in 0..100 {
                t += CALME;
                if r.prendre(t, false) {
                    essais += 1;
                    r.reporter(t);
                }
            }
            assert_eq!(essais, ESSAIS_MAX);
        }
    }

    #[test]
    fn en_sortant_on_ecrit_ce_qui_attend_et_rien_d_autre() {
        let t = Instant::now();
        let mut r = Regroupement::new();
        assert!(!r.prendre(t, true), "rien en attente : rien à écrire");
        r.noter(t);
        assert!(r.prendre(t, true));
        assert!(!r.prendre(t, true));
    }
}
