//! LES RÉGLAGES DE L'APPLET « FLUX RSS » (`rss_reglages.json`) : lus tels que la page les envoie, ASSAINIS ICI — une valeur hors
//! bornes ou d'un mauvais type retombe sur le défaut, jamais crue.

use serde_json::{json, Value};

pub const TAILLE_MIN: u32 = 12;
pub const TAILLE_MAX: u32 = 28;
/// Les périodes d'actualisation automatique (minutes) ; 0 : à la demande seulement.
pub const PERIODES: [u32; 6] = [0, 15, 30, 60, 180, 720];

#[derive(Debug, Clone, PartialEq)]
pub struct Reglages {
    /// Taille du texte de l'article, en px.
    pub taille: u32,
    /// `lisible` (colonne étroite) ou `pleine`.
    pub largeur: String,
    /// `sans` ou `serif`.
    pub police: String,
    pub actualisation: u32,
    pub texte_complet_auto: bool,
    pub lu_a_l_ouverture: bool,
    pub notifications: bool,
    pub images: bool,
    pub croissant: bool,
    pub barre_laterale: bool,
    pub extraits: bool,
    /// La langue des résumés de l'IA : `fr`, `en` ou `auto` (celle de l'article).
    pub langue_resume: String,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages {
            taille: 16,
            largeur: "lisible".into(),
            police: "sans".into(),
            actualisation: 30,
            texte_complet_auto: false,
            lu_a_l_ouverture: true,
            notifications: true,
            images: true,
            croissant: false,
            barre_laterale: true,
            extraits: true,
            langue_resume: "fr".into(),
        }
    }
}

impl Reglages {
    pub fn assainir(v: &Value) -> Reglages {
        let d = Reglages::default();
        let booleen = |k: &str, defaut: bool| v.get(k).and_then(Value::as_bool).unwrap_or(defaut);
        let choix = |k: &str, permis: &[&str], defaut: &str| {
            v.get(k).and_then(Value::as_str).filter(|s| permis.contains(s)).unwrap_or(defaut).to_string()
        };
        let taille = v.get("taille").and_then(Value::as_f64).filter(|t| t.is_finite()).map_or(d.taille, |t| (t.round() as i64).clamp(i64::from(TAILLE_MIN), i64::from(TAILLE_MAX)) as u32);
        let periode = v.get("actualisation").and_then(Value::as_u64).and_then(|m| u32::try_from(m).ok()).filter(|m| PERIODES.contains(m)).unwrap_or(d.actualisation);
        Reglages {
            taille,
            largeur: choix("largeur", &["lisible", "pleine"], &d.largeur),
            police: choix("police", &["sans", "serif"], &d.police),
            actualisation: periode,
            texte_complet_auto: booleen("texteCompletAuto", d.texte_complet_auto),
            lu_a_l_ouverture: booleen("luALOuverture", d.lu_a_l_ouverture),
            notifications: booleen("notifications", d.notifications),
            images: booleen("images", d.images),
            croissant: booleen("croissant", d.croissant),
            barre_laterale: booleen("barreLaterale", d.barre_laterale),
            extraits: booleen("extraits", d.extraits),
            langue_resume: choix("langueResume", &["fr", "en", "auto"], &d.langue_resume),
        }
    }

    pub fn vers_json(&self) -> Value {
        json!({
            "taille": self.taille, "largeur": self.largeur, "police": self.police, "actualisation": self.actualisation,
            "texteCompletAuto": self.texte_complet_auto, "luALOuverture": self.lu_a_l_ouverture, "notifications": self.notifications,
            "images": self.images, "croissant": self.croissant, "barreLaterale": self.barre_laterale, "extraits": self.extraits, "langueResume": self.langue_resume,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn des_reglages_vides_donnent_les_defauts() {
        assert_eq!(Reglages::assainir(&json!({})), Reglages::default());
        assert_eq!(Reglages::assainir(&json!("n'importe quoi")), Reglages::default());
    }

    #[test]
    fn les_valeurs_hors_bornes_ou_mal_typees_sont_ramenees() {
        let r = Reglages::assainir(&json!({"taille": 500, "largeur": "énorme", "police": 3, "actualisation": 7, "images": "oui", "notifications": false}));
        assert_eq!((r.taille, r.largeur.as_str(), r.police.as_str(), r.actualisation), (TAILLE_MAX, "lisible", "sans", 30));
        assert!(r.images && !r.notifications);
        assert_eq!(Reglages::assainir(&json!({"taille": -5})).taille, TAILLE_MIN);
        assert_eq!(Reglages::assainir(&json!({"actualisation": 0})).actualisation, 0);
    }

    #[test]
    fn la_serialisation_revient_identique() {
        let r = Reglages { taille: 20, largeur: "pleine".into(), police: "serif".into(), actualisation: 60, texte_complet_auto: true, lu_a_l_ouverture: false, notifications: false, images: false, croissant: true, barre_laterale: false, extraits: false, langue_resume: "en".into() };
        assert_eq!(Reglages::assainir(&r.vers_json()), r);
    }
}
