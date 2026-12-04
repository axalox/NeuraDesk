//! ⭐ **LES SÉQUENCES DE TOUCHES AVEC TEMPORISATIONS** (lot 7, 2026-12-04) — PUR, sans Windows.
//!
//! Une règle peut jouer une SUITE d'étapes à l'appui de sa source, avec des durées :
//!
//! ```text
//! Ctrl+C ; attendre:200 ; Alt+Tab ; A:80 ; attendre:50 ; Entrée
//! ```
//!
//! * `Ctrl+C` — une touche ou une combinaison **tapée** (pressée puis relâchée aussitôt) ;
//! * `A:80` — pressée et **tenue 80 ms**, puis relâchée (le « timer d'appui ») ;
//! * `attendre:200` (ou `@200`) — une **pause** de 200 ms (la temporisation
//!   entre deux touches). ⛔ Pas de « nombre seul » : `5` est la touche 5.
//!
//! Les étapes se séparent par `;`, `,` ou un **retour à la ligne** (une étape par ligne est la façon
//! la plus lisible d'écrire une longue séquence). Les durées vont de 1 ms à 60 s.
//!
//! ⛔ **LA PRÉCISION EST CELLE DE LA MINUTERIE DU CROCHET** (~15 ms : Windows arrondit) : une pause de
//! 5 ms dure en pratique 15 ms. Et **une seule étape part par tic** : deux touches tapées à la suite,
//! sans pause, sont séparées d'un tic — c'est voulu, une application ne lit pas deux touches
//! simultanées dans le même instant.
//!
//! Une `Execution` ne sait QUE son horloge : on lui donne l'heure, elle rend les touches à envoyer.
//! Elle ne tient jamais plus qu'une étape de touches à la fois, et `annuler` rend exactement ce
//! qu'elle tient (rien n'est jamais laissé enfoncé).

use crate::win32::remappage_touches::{ecrire_combinaison, lire_combinaison, Sortie, Touche};

/// Les bornes d'une durée (ms) et d'une séquence.
pub const DUREE_MIN_MS: u32 = 1;
pub const DUREE_MAX_MS: u32 = 60_000;
pub const ETAPES_MAX: usize = 60;

/// Une étape d'une séquence.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Etape {
    /// Pressée puis relâchée aussitôt (dans l'ordre inverse).
    Taper(Vec<Touche>),
    /// Pressée, tenue `ms`, puis relâchée.
    Tenir(Vec<Touche>, u32),
    /// Rien pendant `ms`.
    Attendre(u32),
}

impl Etape {
    /// Les touches que l'étape presse (vide pour une pause).
    pub fn touches(&self) -> &[Touche] {
        match self {
            Etape::Taper(t) | Etape::Tenir(t, _) => t,
            Etape::Attendre(_) => &[],
        }
    }
}

fn duree(texte: &str) -> Result<u32, String> {
    let ms: u32 = texte.trim().parse().map_err(|_| format!("durée illisible « {} » (un nombre de millisecondes)", texte.trim()))?;
    if (DUREE_MIN_MS..=DUREE_MAX_MS).contains(&ms) {
        Ok(ms)
    } else {
        Err(format!("une durée va de {DUREE_MIN_MS} à {DUREE_MAX_MS} ms (reçu {ms})"))
    }
}

/// Lit une étape. PUR.
fn lire_etape(jeton: &str) -> Result<Etape, String> {
    let bas = jeton.to_lowercase();
    if let Some(reste) = bas.strip_prefix("attendre:").or_else(|| bas.strip_prefix('@')) {
        return Ok(Etape::Attendre(duree(reste)?));
    }
    let (combinaison, tenue) = match jeton.rsplit_once(':') {
        Some((c, ms)) => (c, Some(duree(ms)?)),
        None => (jeton, None),
    };
    let touches = lire_combinaison(combinaison.trim()).ok_or_else(|| format!("touche inconnue dans « {jeton} »"))?;
    Ok(match tenue {
        Some(ms) => Etape::Tenir(touches, ms),
        None => Etape::Taper(touches),
    })
}

/// Lit une séquence (`""` = aucune). ⛔ Toute étape illisible refuse TOUTE la séquence : jamais une
/// séquence amputée jouée en silence. PUR.
pub fn lire_sequence(texte: &str) -> Result<Vec<Etape>, String> {
    let etapes: Vec<Etape> = texte
        .split([';', ',', '\n', '\r'])
        .map(str::trim)
        .filter(|j| !j.is_empty())
        .map(lire_etape)
        .collect::<Result<_, _>>()?;
    valider_sequence(&etapes)?;
    Ok(etapes)
}

/// Écrit une séquence comme `lire_sequence` la relit. PUR.
pub fn ecrire_sequence(etapes: &[Etape]) -> String {
    etapes
        .iter()
        .map(|e| match e {
            Etape::Taper(t) => ecrire_combinaison(t),
            Etape::Tenir(t, ms) => format!("{}:{ms}", ecrire_combinaison(t)),
            Etape::Attendre(ms) => format!("attendre:{ms}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Les bornes d'une séquence (aussi vérifiées pour une séquence bâtie sans passer par le texte). PUR.
pub fn valider_sequence(etapes: &[Etape]) -> Result<(), String> {
    if etapes.len() > ETAPES_MAX {
        return Err(format!("une séquence tient en {ETAPES_MAX} étapes au plus"));
    }
    for e in etapes {
        let ms = match e {
            Etape::Tenir(t, ms) if t.is_empty() => return Err(format!("étape vide ({ms} ms)")),
            Etape::Taper(t) if t.is_empty() => return Err("étape vide".to_string()),
            Etape::Tenir(_, ms) | Etape::Attendre(ms) => *ms,
            Etape::Taper(_) => continue,
        };
        if !(DUREE_MIN_MS..=DUREE_MAX_MS).contains(&ms) {
            return Err(format!("une durée va de {DUREE_MIN_MS} à {DUREE_MAX_MS} ms (reçu {ms})"));
        }
    }
    Ok(())
}

/// Une séquence en cours de lecture.
#[derive(Clone, Debug)]
pub struct Execution {
    etapes: Vec<Etape>,
    index: usize,
    /// L'heure (ms) à partir de laquelle la prochaine action peut partir.
    prochain: u64,
    /// Les touches pressées par une étape `Tenir` et pas encore relâchées.
    en_tenue: Vec<Touche>,
    boucle: bool,
    finie: bool,
}

impl Execution {
    /// Démarre à l'heure `maintenant` : la première action part au premier `avancer`.
    pub fn nouvelle(etapes: Vec<Etape>, boucle: bool, maintenant: u64) -> Self {
        let finie = etapes.is_empty();
        Execution { etapes, index: 0, prochain: maintenant, en_tenue: Vec::new(), boucle, finie }
    }

    pub fn est_finie(&self) -> bool {
        self.finie
    }

    pub fn est_en_boucle(&self) -> bool {
        self.boucle
    }

    /// Les touches à envoyer à l'heure `maintenant`. ⛔ AU PLUS UNE action par appel : un retard ne
    /// déclenche jamais un rattrapage en rafale.
    pub fn avancer(&mut self, maintenant: u64) -> Vec<Sortie> {
        if self.finie || maintenant < self.prochain {
            return Vec::new();
        }
        let mut sorties = Vec::new();
        if !self.en_tenue.is_empty() {
            // Fin d'une étape « tenir » : on rend ce qu'elle tenait.
            sorties.extend(self.en_tenue.drain(..).rev().map(|touche| Sortie { touche, bas: false }));
            self.passer_a_la_suivante(maintenant);
            return sorties;
        }
        match self.etapes[self.index].clone() {
            Etape::Taper(touches) => {
                sorties.extend(touches.iter().map(|&touche| Sortie { touche, bas: true }));
                sorties.extend(touches.iter().rev().map(|&touche| Sortie { touche, bas: false }));
                self.passer_a_la_suivante(maintenant);
            }
            Etape::Tenir(touches, ms) => {
                sorties.extend(touches.iter().map(|&touche| Sortie { touche, bas: true }));
                self.en_tenue = touches;
                self.prochain = maintenant + u64::from(ms);
            }
            Etape::Attendre(ms) => {
                self.passer_a_la_suivante(maintenant);
                self.prochain = maintenant + u64::from(ms);
            }
        }
        sorties
    }

    fn passer_a_la_suivante(&mut self, maintenant: u64) {
        self.prochain = maintenant;
        self.index += 1;
        if self.index >= self.etapes.len() {
            if self.boucle {
                self.index = 0;
            } else {
                self.finie = true;
            }
        }
    }

    /// Arrête la lecture et rend EXACTEMENT ce qu'elle tenait. PUR.
    pub fn annuler(&mut self) -> Vec<Sortie> {
        self.finie = true;
        self.en_tenue.drain(..).rev().map(|touche| Sortie { touche, bas: false }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(nom: &str) -> Touche {
        Touche::depuis_nom(nom).unwrap()
    }
    fn bas(nom: &str) -> Sortie {
        Sortie { touche: k(nom), bas: true }
    }
    fn haut(nom: &str) -> Sortie {
        Sortie { touche: k(nom), bas: false }
    }
    fn jouer(texte: &str, boucle: bool) -> Execution {
        Execution::nouvelle(lire_sequence(texte).unwrap(), boucle, 0)
    }

    #[test]
    fn une_sequence_se_lit_et_s_ecrit_a_l_identique() {
        let texte = "Ctrl+C; attendre:200; A:80; Milieu; attendre:1";
        let etapes = lire_sequence(texte).unwrap();
        assert_eq!(
            etapes,
            vec![
                Etape::Taper(vec![k("Ctrl"), k("C")]),
                Etape::Attendre(200),
                Etape::Tenir(vec![k("A")], 80),
                Etape::Taper(vec![k("Milieu")]),
                Etape::Attendre(1),
            ]
        );
        assert_eq!(ecrire_sequence(&etapes), "LCtrl+C; attendre:200; A:80; Milieu; attendre:1", "forme canonique : Ctrl s'écrit LCtrl");
        assert_eq!(lire_sequence(&ecrire_sequence(&etapes)).unwrap(), etapes);
    }

    /// Une étape par ligne : le retour à la ligne (Windows ou Unix) sépare comme `;`.
    #[test]
    fn un_retour_a_la_ligne_separe_les_etapes() {
        let multi = "Ctrl+C\r\nattendre:200\n\n  A:80  \nEntrée\n";
        let etapes = lire_sequence(multi).unwrap();
        assert_eq!(etapes, lire_sequence("Ctrl+C; attendre:200; A:80; Entrée").unwrap());
        assert!(lire_sequence("A\nInconnue").is_err(), "une ligne illisible refuse toute la séquence");
    }

    #[test]
    fn les_trois_ecritures_d_une_pause_et_les_deux_separateurs_sont_acceptes() {
        let a = lire_sequence("A, @150 ;attendre:150, 5").unwrap();
        assert_eq!(a, vec![Etape::Taper(vec![k("A")]), Etape::Attendre(150), Etape::Attendre(150), Etape::Taper(vec![k("5")])]);
        assert_eq!(lire_sequence("").unwrap(), vec![]);
        assert_eq!(lire_sequence(" ; ; ").unwrap(), vec![], "des séparateurs seuls ne font rien");
    }

    /// ⛔ Une étape illisible refuse TOUTE la séquence (jamais une séquence amputée).
    #[test]
    fn une_etape_illisible_ou_hors_bornes_refuse_toute_la_sequence() {
        for mauvais in ["A; Inconnue", "A:0", "A:60001", "A:abc", "attendre:0", "attendre:", "@70000", "Ctrl+Truc:50", ":50"] {
            assert!(lire_sequence(mauvais).is_err(), "{mauvais}");
        }
        assert!(lire_sequence("A:1; attendre:60000").is_ok());
        let trop = vec!["A"; ETAPES_MAX + 1].join(";");
        assert!(lire_sequence(&trop).is_err());
        assert!(lire_sequence(&vec!["A"; ETAPES_MAX].join(";")).is_ok());
    }

    /// Une touche tapée : appui puis relâchement (ordre inverse), une étape par tic.
    #[test]
    fn une_touche_tapee_part_en_une_fois_et_une_etape_par_tic() {
        let mut e = jouer("Ctrl+C; A", false);
        assert_eq!(e.avancer(0), vec![bas("Ctrl"), bas("C"), haut("C"), haut("Ctrl")]);
        assert!(!e.est_finie());
        assert_eq!(e.avancer(0), vec![bas("A"), haut("A")], "l'étape suivante ne part qu'au tic suivant");
        assert!(e.est_finie());
        assert!(e.avancer(1000).is_empty());
    }

    /// ⭐ « Tenir 80 ms » : pressée maintenant, relâchée pas avant 80 ms, puis l'étape suivante.
    #[test]
    fn une_touche_tenue_est_relachee_apres_sa_duree() {
        let mut e = jouer("A:80; B", false);
        assert_eq!(e.avancer(100), vec![bas("A")]);
        assert!(e.avancer(179).is_empty(), "pas avant 80 ms");
        assert_eq!(e.avancer(180), vec![haut("A")]);
        assert_eq!(e.avancer(180), vec![bas("B"), haut("B")]);
        assert!(e.est_finie());
    }

    /// ⭐ Une temporisation sépare deux touches : la seconde ne part qu'après la pause.
    #[test]
    fn une_pause_separe_deux_touches() {
        let mut e = jouer("A; attendre:200; B", false);
        assert_eq!(e.avancer(0), vec![bas("A"), haut("A")]);
        assert!(e.avancer(0).is_empty(), "l'étape « attendre » ne produit rien");
        assert!(e.avancer(199).is_empty());
        assert_eq!(e.avancer(200), vec![bas("B"), haut("B")]);
        assert!(e.est_finie());
    }

    /// Un retard ne rattrape pas : un tic tardif n'envoie qu'UNE action.
    #[test]
    fn un_retard_ne_declenche_pas_de_rattrapage() {
        let mut e = jouer("A; B; C", false);
        assert_eq!(e.avancer(10_000).len(), 2);
        assert_eq!(e.avancer(10_000).len(), 2);
        assert_eq!(e.avancer(10_000).len(), 2);
        assert!(e.est_finie());
    }

    /// En boucle : elle recommence au début et ne finit jamais d'elle-même.
    #[test]
    fn une_sequence_en_boucle_recommence() {
        let mut e = jouer("A; attendre:100", true);
        assert_eq!(e.avancer(0), vec![bas("A"), haut("A")]);
        assert!(e.avancer(0).is_empty());
        assert!(e.avancer(99).is_empty());
        assert_eq!(e.avancer(100), vec![bas("A"), haut("A")], "elle repart au début");
        assert!(!e.est_finie());
    }

    /// ⛔ Annuler en pleine « tenue » rend la touche tenue, et seulement elle.
    #[test]
    fn annuler_relache_exactement_ce_qui_est_tenu() {
        let mut e = jouer("Ctrl+A:500; B", true);
        assert_eq!(e.avancer(0), vec![bas("Ctrl"), bas("A")]);
        assert_eq!(e.annuler(), vec![haut("A"), haut("Ctrl")]);
        assert!(e.est_finie());
        assert!(e.annuler().is_empty(), "rien à rendre la seconde fois");
        assert!(e.avancer(10_000).is_empty());
        let mut seule = jouer("A; attendre:100", true);
        seule.avancer(0);
        assert!(seule.annuler().is_empty(), "une touche déjà relâchée n'est pas relâchée deux fois");
    }

    /// ⭐ Les exemples de l'aide existent VRAIMENT : chacun se lit, et figure tel quel dans l'aide FR,
    /// l'aide EN et la page des Réglages (jamais un exemple faux, ni dérivé d'un côté seulement).
    #[test]
    fn les_exemples_de_l_aide_se_lisent_et_figurent_partout() {
        let fr = include_str!("../../assets/popups/aide.html").replace("\r\n", "\n");
        let en = include_str!("../../assets/popups/aide.en.html").replace("\r\n", "\n");
        let page = include_str!("../../assets/popups/settings.html");
        let exemples: [&str; 12] = ["A\nEntrée\nCtrl+C\nAlt+Tab\nWin+D", "Espace:1500\nA:80\nCtrl+Maj:300", "attendre:200\n@50", "Milieu\nX1:100\nClicGauche:30", "Ctrl+C; attendre:100; Alt+Tab; attendre:300; Ctrl+V", "Ctrl+C\nattendre:100\nAlt+Tab\nattendre:300\nCtrl+V", "Espace:1500", "Bas:40\nBas+Droite:40\nDroite:40\nA:40", "ClicGauche:30\nattendre:70", "Bas:20\nattendre:80", "Win+D\nattendre:1000\nWin+D", "Entrée"];
        for e in exemples {
            assert!(lire_sequence(e).is_ok_and(|s| !s.is_empty()), "exemple illisible : {e:?}");
            assert!(fr.contains(&format!("<pre>{e}</pre>")), "absent de l'aide FR : {e:?}");
            assert!(en.contains(&format!("<pre>{e}</pre>")), "absent de l'aide EN : {e:?}");
            assert!(page.contains(&e.replace('\n', "\\n")), "absent de la page : {e:?}");
        }
    }

    #[test]
    fn une_sequence_vide_est_finie_d_emblee() {
        let mut e = Execution::nouvelle(vec![], false, 0);
        assert!(e.est_finie() && e.avancer(0).is_empty());
    }
}
