//! **L'ALERTE DE BATTERIE FAIBLE** — DEMANDE (2026-12-05).
//!
//! Une machine à états PURE : on lui donne les niveaux du relevé, elle rend les appareils à
//! signaler. Une alerte part UNE FOIS quand un appareil passe sous le seuil ; elle ne se réarme
//! que si l'appareil se recharge ou remonte de `MARGE_REARMEMENT` points au-dessus du seuil.
//!
//! ⛔ **SANS CETTE MARGE** (hystérésis), un niveau qui oscille entre 19 et 21 % avec un seuil à
//! 20 % préviendrait à chaque oscillation. Et un appareil absent (éteint, endormi) reste dans
//! l'ensemble : qu'il revienne toujours aussi bas ne redéclenche rien.
//!
//! ⛔ **LE BANDEAU N'EST PAS APPELABLE D'ICI** : ses données sont `thread_local!` (`win32::bandeau`),
//! donc un `montrer` fait depuis le fil de relevé écrirait dans SA copie et rien ne s'afficherait
//! jamais. Le fil dépose les alertes dans une file (`deposer`), le fil du dessin la vide
//! (`prendre`) et appelle `bandeau::montrer`.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use super::batterie_peripheriques::{Niveau, Presence};

/// De combien de points au-dessus du seuil un appareil doit remonter pour être « réarmé ».
pub const MARGE_REARMEMENT: u8 = 5;
/// Plafond de la file : si le fil du dessin ne la vide pas, elle ne grossit pas sans fin.
const FILE_MAX: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alerte {
    pub nom: String,
    pub pourcent: u8,
}

/// Décide quelles alertes émettre. `declenchees` = les clés déjà signalées et pas réarmées.
/// `niveaux` doit être ce que l'utilisateur VOIT (masqués ôtés, noms choisis appliqués) : un
/// appareil masqué ne doit pas faire de bruit.
pub fn evaluer(declenchees: &mut HashSet<String>, niveaux: &[Niveau], seuil: u8) -> Vec<Alerte> {
    if seuil == 0 {
        // Alerte désactivée : tout est réarmé, pour que la réactiver prévienne de nouveau.
        declenchees.clear();
        return Vec::new();
    }
    let mut alertes = Vec::new();
    for niveau in niveaux {
        // Seule une lecture FRAÎCHE compte : un niveau gardé d'un appareil endormi ou éteint est
        // périmé, il ne dit rien de son état présent.
        let (Presence::Actif, Some(pourcent)) = (niveau.presence, niveau.pourcent) else { continue };
        if niveau.en_charge || pourcent >= seuil.saturating_add(MARGE_REARMEMENT) {
            declenchees.remove(&niveau.cle);
        } else if pourcent <= seuil && declenchees.insert(niveau.cle.clone()) {
            alertes.push(Alerte { nom: niveau.nom.clone(), pourcent });
        }
    }
    alertes
}

/// Le texte du bandeau, TRADUIT (le dictionnaire reconnaît le motif entier, pas le nom).
pub fn titre() -> String {
    crate::ui::langue::traduire("Batterie faible").into_owned()
}

pub fn texte(alerte: &Alerte) -> String {
    let phrase = format!("{} : {} %. Pensez à la recharger.", alerte.nom, alerte.pourcent);
    crate::ui::langue::traduire(&phrase).into_owned()
}

fn file() -> &'static Mutex<Vec<Alerte>> {
    static FILE: OnceLock<Mutex<Vec<Alerte>>> = OnceLock::new();
    FILE.get_or_init(|| Mutex::new(Vec::new()))
}

/// Appelé par le fil de relevé.
pub fn deposer(alertes: Vec<Alerte>) {
    if let Ok(mut file) = file().lock() {
        file.extend(alertes);
        let trop = file.len().saturating_sub(FILE_MAX);
        file.drain(..trop);
    }
}

/// Appelé par le fil du dessin : vide la file.
pub fn prendre() -> Vec<Alerte> {
    file().lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn niveau(cle: &str, pourcent: u8, en_charge: bool) -> Niveau {
        Niveau { en_charge, ..Niveau::lu(cle, cle, pourcent, false) }
    }

    fn alerter(d: &mut HashSet<String>, n: &[Niveau]) -> Vec<u8> {
        evaluer(d, n, 20).iter().map(|a| a.pourcent).collect()
    }

    #[test]
    fn passer_sous_le_seuil_previent_une_seule_fois() {
        let mut d = HashSet::new();
        assert!(alerter(&mut d, &[niveau("a", 40, false)]).is_empty(), "au-dessus : rien");
        assert_eq!(alerter(&mut d, &[niveau("a", 20, false)]), vec![20], "le seuil est inclus");
        assert!(alerter(&mut d, &[niveau("a", 19, false)]).is_empty(), "déjà prévenu");
        assert!(alerter(&mut d, &[niveau("a", 18, false)]).is_empty());
    }

    /// ⛔ LE BUG QUE LA MARGE ÉVITE : 19 → 21 → 19 prévenait deux fois.
    #[test]
    fn une_oscillation_autour_du_seuil_ne_previent_pas_en_boucle() {
        let mut d = HashSet::new();
        assert_eq!(alerter(&mut d, &[niveau("a", 19, false)]), vec![19]);
        for p in [21, 19, 22, 20, 24, 19] {
            assert!(alerter(&mut d, &[niveau("a", p, false)]).is_empty(), "{p} % ne doit rien dire");
        }
        // Remonté franchement (seuil + marge) : réarmé, la prochaine baisse prévient.
        assert!(alerter(&mut d, &[niveau("a", 20 + MARGE_REARMEMENT, false)]).is_empty());
        assert_eq!(alerter(&mut d, &[niveau("a", 18, false)]), vec![18]);
    }

    #[test]
    fn la_charge_reamorce_et_un_appareil_en_charge_ne_previent_pas() {
        let mut d = HashSet::new();
        assert!(alerter(&mut d, &[niveau("a", 10, true)]).is_empty(), "il charge déjà");
        assert_eq!(alerter(&mut d, &[niveau("a", 10, false)]), vec![10]);
        assert!(alerter(&mut d, &[niveau("a", 12, true)]).is_empty());
        assert_eq!(alerter(&mut d, &[niveau("a", 15, false)]), vec![15], "après une charge, il prévient de nouveau");
    }

    #[test]
    fn un_appareil_endormi_inconnu_ou_absent_ne_declenche_rien_et_ne_reamorce_pas() {
        let mut d = HashSet::new();
        assert_eq!(alerter(&mut d, &[niveau("a", 10, false)]), vec![10]);
        let veille = Niveau { presence: Presence::Veille, ..niveau("a", 10, false) };
        let inconnu = Niveau { pourcent: None, ..niveau("a", 10, false) };
        assert!(alerter(&mut d, &[veille, inconnu]).is_empty());
        assert!(alerter(&mut d, &[]).is_empty(), "absent du relevé");
        assert!(alerter(&mut d, &[niveau("a", 10, false)]).is_empty(), "revenu aussi bas : déjà prévenu");
        let endormi_bas = Niveau { presence: Presence::Veille, ..niveau("b", 5, false) };
        assert!(alerter(&mut d, &[endormi_bas]).is_empty(), "un niveau gardé d'un endormi est périmé");
    }

    #[test]
    fn chaque_appareil_a_son_propre_etat() {
        let mut d = HashSet::new();
        assert_eq!(alerter(&mut d, &[niveau("a", 10, false), niveau("b", 50, false)]), vec![10]);
        assert_eq!(alerter(&mut d, &[niveau("a", 10, false), niveau("b", 15, false)]), vec![15]);
    }

    #[test]
    fn un_seuil_a_zero_desactive_et_la_reactivation_previent_de_nouveau() {
        let mut d = HashSet::new();
        assert_eq!(evaluer(&mut d, &[niveau("a", 10, false)], 20).len(), 1);
        assert!(evaluer(&mut d, &[niveau("a", 10, false)], 0).is_empty());
        assert_eq!(evaluer(&mut d, &[niveau("a", 10, false)], 20).len(), 1);
    }

    #[test]
    fn la_file_se_vide_et_reste_bornee() {
        let _ = prendre();
        deposer((0..40).map(|i| Alerte { nom: format!("a{i}"), pourcent: 5 }).collect());
        let vues = prendre();
        assert_eq!(vues.len(), FILE_MAX);
        assert_eq!(vues.last().map(|a| a.nom.as_str()), Some("a39"), "on garde les plus récentes");
        assert!(prendre().is_empty());
    }

    #[test]
    fn le_texte_nomme_l_appareil_et_son_niveau() {
        crate::ui::langue::sans_traduction(|| {
            assert_eq!(texte(&Alerte { nom: "Souris".into(), pourcent: 19 }), "Souris : 19 %. Pensez à la recharger.");
            assert_eq!(titre(), "Batterie faible");
        });
    }
}
