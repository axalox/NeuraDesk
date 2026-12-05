//! **LE TEMPS RESTANT D'UN APPAREIL SANS FIL** — DEMANDE (2026-12-05) : « le temps restant
//! estimé, d'après la vitesse de décharge ».
//!
//! ⛔ **LE NIVEAU EST EN MARCHES** (1 point = 1 %) : on ne note donc QUE les changements, et
//! la vitesse se mesure entre deux instants de BAISSE. Le premier échantillon d'une série est
//! une observation arbitraire (« on a ouvert l'app à 47 % »), pas le moment où le niveau a
//! baissé : il ne sert pas de départ. Une souris met des JOURS à se décharger, d'où le fichier :
//! sans lui, chaque lancement de l'app repartirait de zéro et n'estimerait jamais rien.
//!
//! * Une charge (indicateur d'en charge) efface la série : c'est un autre cycle.
//! * Une REMONTÉE d'au moins `REMONTEE_NOUVEAU_CYCLE` points sans indicateur = rechargé pendant
//!   que l'app était fermée : nouveau cycle aussi. Une remontée d'un point est du bruit de mesure.
//! * Il faut au moins `DUREE_MIN_S` et `BAISSE_MIN` points entre deux baisses pour oser un chiffre.
//!
//! Le fichier est dans le dossier des CACHES (`%LOCALAPPDATA%`) : propre à cette machine, il ne
//! se sauvegarde ni ne s'exporte (voir `config::cache_dir`).

use std::collections::BTreeMap;

/// Combien d'échantillons gardés par appareil (les plus anciens partent d'abord). Un cycle de
/// décharge n'en produit jamais plus de ~100 (un par point perdu) : c'est une borne de sûreté.
pub const MAX_ECHANTILLONS: usize = 128;
/// Durée minimale entre la première et la dernière baisse pour estimer.
pub const DUREE_MIN_S: i64 = 3600;
/// Nombre de points perdus minimal entre ces deux baisses.
pub const BAISSE_MIN: u8 = 2;
/// Une remontée d'autant de points, sans charge signalée, ouvre un nouveau cycle.
pub const REMONTEE_NOUVEAU_CYCLE: u8 = 2;
const NOM_FICHIER: &str = "batterie_historique.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Echantillon {
    /// Secondes Unix.
    pub t: i64,
    pub pourcent: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Historique {
    par_appareil: BTreeMap<String, Vec<Echantillon>>,
}

impl Historique {
    /// Note une lecture FRAÎCHE. Rend `true` si l'historique a changé (donc à sauvegarder).
    pub fn noter(&mut self, cle: &str, t: i64, pourcent: u8, en_charge: bool) -> bool {
        if en_charge {
            return self.par_appareil.remove(cle).is_some();
        }
        let serie = self.par_appareil.entry(cle.to_string()).or_default();
        match serie.last() {
            Some(dernier) if pourcent == dernier.pourcent => return false,
            Some(dernier) if pourcent > dernier.pourcent => {
                if pourcent - dernier.pourcent < REMONTEE_NOUVEAU_CYCLE {
                    return false;
                }
                serie.clear();
            }
            _ => {}
        }
        serie.push(Echantillon { t, pourcent });
        if serie.len() > MAX_ECHANTILLONS {
            serie.remove(0);
        }
        true
    }

    /// Les secondes restantes estimées, ou `None` tant que les données ne suffisent pas.
    pub fn estimer(&self, cle: &str, maintenant: i64) -> Option<u64> {
        estimer_serie(self.par_appareil.get(cle)?, maintenant)
    }

    /// Une ligne par échantillon : `clé<TAB>instant<TAB>pourcent`.
    pub fn vers_texte(&self) -> String {
        let mut sortie = String::new();
        for (cle, serie) in &self.par_appareil {
            let cle = cle.replace(['\t', '\n', '\r'], " ");
            for e in serie {
                sortie.push_str(&format!("{cle}\t{}\t{}\n", e.t, e.pourcent));
            }
        }
        sortie
    }

    /// Relit le fichier ; une ligne illisible est sautée, jamais fatale.
    pub fn depuis_texte(texte: &str) -> Self {
        let mut historique = Self::default();
        for ligne in texte.lines() {
            let mut champs = ligne.split('\t');
            let (Some(cle), Some(t), Some(pourcent)) = (champs.next(), champs.next(), champs.next()) else { continue };
            let (Ok(t), Ok(pourcent)) = (t.trim().parse::<i64>(), pourcent.trim().parse::<u8>()) else { continue };
            if cle.is_empty() || pourcent > 100 {
                continue;
            }
            historique.par_appareil.entry(cle.to_string()).or_default().push(Echantillon { t, pourcent });
        }
        for serie in historique.par_appareil.values_mut() {
            serie.sort_by_key(|e| e.t);
            let trop = serie.len().saturating_sub(MAX_ECHANTILLONS);
            serie.drain(..trop);
        }
        historique
    }
}

/// L'estimation sur UNE série (testable sans fichier ni horloge).
pub fn estimer_serie(serie: &[Echantillon], maintenant: i64) -> Option<u64> {
    // Le premier échantillon n'est pas un instant de baisse : voir la doc de module.
    let baisses = serie.get(1..)?;
    let (premier, dernier) = (baisses.first()?, baisses.last()?);
    let perdu = premier.pourcent.checked_sub(dernier.pourcent)?;
    let duree = dernier.t - premier.t;
    if perdu < BAISSE_MIN || duree < DUREE_MIN_S {
        return None;
    }
    let secondes_par_point = duree as f64 / f64::from(perdu);
    let total = f64::from(dernier.pourcent) * secondes_par_point;
    let ecoule = (maintenant - dernier.t).max(0) as f64;
    Some((total - ecoule).max(0.0) as u64)
}

/// « environ 3 j restants » / « environ 5 h restants » / « moins d'une heure restante ».
/// Chaque phrase est traduite D'UN BLOC (le dictionnaire reconnaît le motif, pas la ligne).
pub fn texte_restant(secondes: u64) -> String {
    const HEURE: u64 = 3600;
    const JOUR: u64 = 24 * HEURE;
    let phrase = if secondes >= 2 * JOUR {
        format!("environ {} j restants", (secondes + JOUR / 2) / JOUR)
    } else if secondes >= HEURE {
        format!("environ {} h restants", (secondes + HEURE / 2) / HEURE)
    } else {
        "moins d'une heure restante".to_string()
    };
    crate::ui::langue::traduire(&phrase).into_owned()
}

fn chemin() -> Option<std::path::PathBuf> {
    Some(crate::config::cache_dir()?.join(NOM_FICHIER))
}

/// L'historique du disque (vide s'il n'existe pas ou ne se lit pas).
pub fn charger() -> Historique {
    chemin()
        .and_then(|c| std::fs::read_to_string(c).ok())
        .map(|t| Historique::depuis_texte(&t))
        .unwrap_or_default()
}

/// Sauvegarde ATOMIQUE (temporaire puis renommage) : un arrêt en plein écrit ne tronque pas.
pub fn sauver(historique: &Historique) {
    if let Some(chemin) = chemin() {
        let _ = crate::config::write_atomique(&chemin, historique.vers_texte());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEURE: i64 = 3600;

    fn serie(points: &[(i64, u8)]) -> Vec<Echantillon> {
        points.iter().map(|&(t, pourcent)| Echantillon { t, pourcent }).collect()
    }

    #[test]
    fn rien_n_est_estime_sans_assez_de_donnees() {
        assert_eq!(estimer_serie(&[], 0), None);
        assert_eq!(estimer_serie(&serie(&[(0, 50)]), 10), None, "un seul échantillon");
        // Le premier échantillon n'est PAS un instant de baisse : deux échantillons = une seule baisse.
        assert_eq!(estimer_serie(&serie(&[(0, 50), (10 * HEURE, 49)]), 11 * HEURE), None);
    }

    #[test]
    fn la_vitesse_se_mesure_entre_deux_baisses_pas_depuis_la_premiere_observation() {
        // Observé à 50 % à t=0 (arbitraire), baisses à 49 % (t=10 h) puis 47 % (t=30 h) :
        // 2 points en 20 h = 10 h par point ; à 47 % il reste 470 h.
        let s = serie(&[(0, 50), (10 * HEURE, 49), (30 * HEURE, 47)]);
        assert_eq!(estimer_serie(&s, 30 * HEURE), Some(470 * 3600));
        // Le temps déjà écoulé depuis la dernière baisse est retiré.
        assert_eq!(estimer_serie(&s, 40 * HEURE), Some(460 * 3600));
        // Jamais négatif.
        assert_eq!(estimer_serie(&s, 1000 * HEURE), Some(0));
    }

    #[test]
    fn un_intervalle_trop_court_ou_une_baisse_trop_faible_ne_donne_rien() {
        let court = serie(&[(0, 50), (0, 50), (HEURE / 2, 40)]);
        assert_eq!(estimer_serie(&court, HEURE), None, "moins d'une heure entre les baisses");
        let faible = serie(&[(0, 50), (HEURE, 49), (40 * HEURE, 48)]);
        assert_eq!(estimer_serie(&faible, 40 * HEURE), None, "un seul point perdu : trop grossier");
    }

    #[test]
    fn la_charge_efface_la_serie_et_une_remontee_d_un_point_n_est_que_du_bruit() {
        let mut h = Historique::default();
        assert!(h.noter("k", 0, 50, false));
        assert!(h.noter("k", HEURE, 49, false));
        assert!(!h.noter("k", 2 * HEURE, 49, false), "même niveau : rien à noter");
        assert!(!h.noter("k", 3 * HEURE, 50, false), "+1 point : bruit, ignoré");
        assert_eq!(h.par_appareil["k"].len(), 2);
        assert!(h.noter("k", 4 * HEURE, 100, true), "en charge : la série disparaît");
        assert!(!h.par_appareil.contains_key("k"));
        assert!(!h.noter("k", 5 * HEURE, 100, true), "rien à effacer la deuxième fois");
    }

    #[test]
    fn une_forte_remontee_sans_charge_ouvre_un_nouveau_cycle() {
        let mut h = Historique::default();
        h.noter("k", 0, 30, false);
        h.noter("k", HEURE, 28, false);
        assert!(h.noter("k", 100 * HEURE, 95, false), "rechargé hors de la vue de l'app");
        assert_eq!(h.par_appareil["k"], serie(&[(100 * HEURE, 95)]));
    }

    /// Une série qui ne fait que BAISSER ne dépasse jamais 100 échantillons : la borne ne sert que
    /// contre un fichier gonflé ou écrit à la main. On garde alors les plus RÉCENTS.
    #[test]
    fn un_fichier_gonfle_est_borne_en_gardant_les_plus_recents() {
        let texte: String = (0..500).map(|i| format!("k\t{i}\t50\n")).collect();
        let relu = Historique::depuis_texte(&texte);
        let serie = &relu.par_appareil["k"];
        assert_eq!(serie.len(), MAX_ECHANTILLONS);
        assert_eq!(serie.last().map(|e| e.t), Some(499));
        assert_eq!(serie.first().map(|e| e.t), Some(500 - MAX_ECHANTILLONS as i64));
    }

    #[test]
    fn le_fichier_se_relit_a_l_identique_et_saute_les_lignes_illisibles() {
        let mut h = Historique::default();
        h.noter("hub:logi:unit:3B980E70", 1_000, 80, false);
        h.noter("hub:logi:unit:3B980E70", 5_000, 79, false);
        h.noter("hub:autre", 2_000, 10, false);
        let relu = Historique::depuis_texte(&h.vers_texte());
        assert_eq!(relu, h);
        let abime = Historique::depuis_texte("pas assez\nk\tx\t5\nk\t10\t101\nk\t10\t55\n\n");
        assert_eq!(abime.par_appareil["k"], serie(&[(10, 55)]));
    }

    #[test]
    fn le_texte_dit_des_jours_puis_des_heures_puis_moins_d_une_heure() {
        crate::ui::langue::sans_traduction(|| {
            assert_eq!(texte_restant(3 * 86400), "environ 3 j restants");
            assert_eq!(texte_restant(5 * 3600), "environ 5 h restants");
            assert_eq!(texte_restant(10 * 60), "moins d'une heure restante");
            assert_eq!(texte_restant(0), "moins d'une heure restante");
        });
    }
}
