//! **LES QUATRE ZONES PAR DÉFAUT DE LA BARRE DE DROITE, RÉTABLIES UNE FOIS** quand une
//! configuration n'en a aucune.
//!
//! Le cas : une machine mise à jour depuis une vieille version, où rien de zone n'avait été
//! persisté. La migration n'a rien à migrer, `zones.toml` s'écrit SANS aucune `[zones.*]`, et
//! il est ensuite lu tel quel à chaque lancement — l'état est **scellé** : les Réglages
//! montrent « Aucune zone pour l'instant » pour toujours. Le repli des quatre zones d'une
//! installation neuve n'existait que sans `icon_order.txt`.
//!
//! Ce module ne porte que la DÉCISION et la FUSION (pures, testées). Le geste — créer les
//! quatre séparateurs et ranger les icônes — est celui du premier lancement, dans `app::run`.
//!
//! ⛔ **UNE SEULE FOIS** (drapeau `config::ZONES_PAR_DEFAUT_VERIFIEES`) : un utilisateur qui
//! retire VOLONTAIREMENT toutes ses zones ne doit pas les voir revenir à chaque lancement.
//! Le drapeau se pose dès qu'un lancement constate des zones présentes, ou après le
//! rétablissement.

use super::zones::{BarLetter, Zones};

/// Ce que la vérification du lancement décide.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    /// Déjà vérifié lors d'un lancement précédent : on ne touche à rien.
    RienAFaire,
    /// La barre a des zones : rien à réparer, mais on le note pour qu'un retrait ultérieur
    /// (volontaire) ne soit jamais « réparé ».
    MarquerSeulement,
    /// La barre n'a AUCUNE zone et n'a jamais été vérifiée : poser les zones par défaut.
    Retablir,
}

/// La barre porte-t-elle au moins un enregistrement de zone ?
pub fn a_des_zones(zones: &Zones, barre: BarLetter) -> bool {
    zones.zones.keys().any(|cle| cle.bar == barre)
}

/// La décision du lancement pour `barre`, d'après les zones lues et le drapeau.
pub fn decider(zones: &Zones, barre: BarLetter, deja_verifie: bool) -> Decision {
    if deja_verifie {
        Decision::RienAFaire
    } else if a_des_zones(zones, barre) {
        Decision::MarquerSeulement
    } else {
        Decision::Retablir
    }
}

/// `zones` avec, en plus, ce que `defauts` dit de `barre` : ses zones, le nombre d'espaces
/// qu'elle déclare, et la zone des ajouts du Dash si aucune n'était choisie. **Les autres
/// barres et leurs zones ne bougent pas.**
pub fn avec_les_zones_de(mut zones: Zones, defauts: &Zones, barre: BarLetter) -> Zones {
    for (cle, enregistrement) in defauts.zones.iter().filter(|(cle, _)| cle.bar == barre) {
        zones.zones.insert(*cle, enregistrement.clone());
    }
    if let Some(espaces) = defauts.bars.get(&barre) {
        zones.bars.insert(barre, espaces.clone());
    }
    if zones.dash_add_zone.is_none() {
        zones.dash_add_zone = defauts.dash_add_zone.filter(|cle| cle.bar == barre);
    }
    zones
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::zones::{BarSpacers, ZoneKey, ZoneRecord};

    fn cle(barre: BarLetter, rang: usize) -> ZoneKey {
        ZoneKey::new(barre, rang).expect("un rang commence à 1")
    }

    fn zone(cote: f32, nom: &str) -> ZoneRecord {
        ZoneRecord { cote, name: Some(nom.to_string()), ..Default::default() }
    }

    fn defauts_de_droite() -> Zones {
        let mut zones = Zones { dash_add_zone: Some(cle(BarLetter::Droite, 2)), ..Default::default() };
        zones.bars.insert(BarLetter::Droite, BarSpacers { spacers: 4, ..Default::default() });
        for (rang, nom) in ["Intégrés", "Applis", "Réglages", "Notifications"].into_iter().enumerate() {
            zones.zones.insert(cle(BarLetter::Droite, rang + 1), zone(100.0, nom));
        }
        zones
    }

    #[test]
    fn un_fichier_scelle_sans_zone_est_a_retablir() {
        // `zones.toml` écrit par la migration vidée : des barres déclarées, aucune zone.
        let mut scelle = Zones::default();
        scelle.bars.insert(BarLetter::Droite, BarSpacers::default());
        assert_eq!(decider(&scelle, BarLetter::Droite, false), Decision::Retablir);
    }

    #[test]
    fn des_zones_presentes_ne_sont_pas_reparees_mais_notees() {
        assert_eq!(decider(&defauts_de_droite(), BarLetter::Droite, false), Decision::MarquerSeulement);
    }

    #[test]
    fn une_fois_verifie_on_ne_repare_plus_meme_sans_zone() {
        // L'utilisateur a retiré ses zones VOLONTAIREMENT : elles ne reviennent pas.
        assert_eq!(decider(&Zones::default(), BarLetter::Droite, true), Decision::RienAFaire);
    }

    #[test]
    fn seules_les_zones_de_la_barre_comptent() {
        // Des zones à GAUCHE ne dispensent pas la barre de DROITE d'en avoir.
        let mut zones = Zones::default();
        zones.zones.insert(cle(BarLetter::Gauche, 1), zone(80.0, "Épingles"));
        assert!(!a_des_zones(&zones, BarLetter::Droite));
        assert!(a_des_zones(&zones, BarLetter::Gauche));
        assert_eq!(decider(&zones, BarLetter::Droite, false), Decision::Retablir);
    }

    #[test]
    fn la_fusion_ajoute_les_quatre_zones_sans_toucher_aux_autres_barres() {
        let mut existant = Zones::default();
        existant.zones.insert(cle(BarLetter::Gauche, 1), zone(80.0, "Épingles"));
        existant.bars.insert(BarLetter::Gauche, BarSpacers { spacers: 1, ..Default::default() });

        let fusion = avec_les_zones_de(existant.clone(), &defauts_de_droite(), BarLetter::Droite);

        assert_eq!(fusion.zones.get(&cle(BarLetter::Gauche, 1)), existant.zones.get(&cle(BarLetter::Gauche, 1)));
        assert_eq!(fusion.bars.get(&BarLetter::Gauche), existant.bars.get(&BarLetter::Gauche));
        assert_eq!(fusion.zones.keys().filter(|c| c.bar == BarLetter::Droite).count(), 4);
        assert_eq!(fusion.spacer_count(BarLetter::Droite), 4);
        assert_eq!(fusion.dash_add_zone, Some(cle(BarLetter::Droite, 2)));
    }

    #[test]
    fn la_fusion_respecte_la_zone_des_ajouts_deja_choisie() {
        let existant = Zones { dash_add_zone: Some(cle(BarLetter::Gauche, 3)), ..Default::default() };
        let fusion = avec_les_zones_de(existant, &defauts_de_droite(), BarLetter::Droite);
        assert_eq!(fusion.dash_add_zone, Some(cle(BarLetter::Gauche, 3)));
    }

    #[test]
    fn apres_la_fusion_la_barre_n_est_plus_a_retablir() {
        let fusion = avec_les_zones_de(Zones::default(), &defauts_de_droite(), BarLetter::Droite);
        assert_eq!(decider(&fusion, BarLetter::Droite, false), Decision::MarquerSeulement);
    }
}
