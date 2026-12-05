//! ⭐ **ENREGISTRER UNE SÉQUENCE** (lot 10, 2026-12-04) — PUR, sans Windows.
//!
//! Le crochet note chaque appui et relâchement avec son heure ; ce module les traduit en une
//! séquence (voir `remappage_sequence`) que le champ « Séquence » affiche, une étape par ligne :
//!
//! * une touche tenue peu de temps → **tapée** (`A`), plus longtemps → **tenue** (`A:400`) ;
//! * des modificateurs tenus pendant qu'on tape une touche → une **combinaison** (`LCtrl+C`) ;
//! * un silence entre deux touches → une **pause** (`attendre:500`).
//!
//! ⛔ Les durées sont ARRONDIES à 10 ms (la lecture a une précision d'environ 15 ms de toute façon),
//! et les touches qui se chevauchent (frappe rapide) sont mises bout à bout dans l'ordre d'appui : une
//! séquence ne sait pas tenir deux touches indépendantes à la fois.
//! ⛔ La pause avant la PREMIÈRE touche n'est pas gardée (l'enregistrement commence au clic).

use crate::win32::remappage_sequence::{ecrire_sequence, lire_sequence, Etape, DUREE_MAX_MS, ETAPES_MAX};
use crate::win32::remappage_touches::Touche;

/// Jusqu'à cette durée (ms), une touche est « tapée » ; au-delà, « tenue ».
pub const TAP_MAX_MS: u64 = 150;
/// Un silence plus court n'est pas gardé (c'est le rythme normal de la frappe).
pub const PAUSE_MIN_MS: u64 = 30;
/// Les durées sont arrondies à ce pas (ms).
pub const ARRONDI_MS: u64 = 10;
/// Le plus d'événements gardés (le reste est avalé sans être noté).
pub const EVENEMENTS_MAX: usize = 600;

/// Un événement noté par le crochet : `ms` depuis le départ de son horloge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Evenement {
    pub ms: u64,
    pub touche: Touche,
    pub bas: bool,
}

/// Le résultat : le texte (une étape par ligne), le nombre d'étapes, et si on a dû couper.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Enregistree {
    pub texte: String,
    pub etapes: usize,
    pub tronquee: bool,
}

#[derive(Clone, Copy)]
struct Frappe {
    debut: u64,
    fin: u64,
    touche: Touche,
}

struct Pas {
    debut: u64,
    fin: u64,
    touches: Vec<Touche>,
}

fn est_modificateur(t: Touche) -> bool {
    matches!(t, Touche::Clavier(0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C))
}

fn arrondir(ms: u64) -> u32 {
    ((ms + ARRONDI_MS / 2) / ARRONDI_MS * ARRONDI_MS).clamp(ARRONDI_MS, u64::from(DUREE_MAX_MS)) as u32
}

/// Apparie chaque appui à son relâchement (l'autorépétition est ignorée ; une touche jamais
/// relâchée finit à `fin_ms`). Triées par appui.
fn frappes(evenements: &[Evenement], fin_ms: u64) -> Vec<Frappe> {
    let mut ouvertes: Vec<(Touche, u64)> = Vec::new();
    let mut sortie = Vec::new();
    for e in evenements {
        if e.bas {
            if !ouvertes.iter().any(|(t, _)| *t == e.touche) {
                ouvertes.push((e.touche, e.ms));
            }
        } else if let Some(i) = ouvertes.iter().position(|(t, _)| *t == e.touche) {
            let (touche, debut) = ouvertes.remove(i);
            sortie.push(Frappe { debut, fin: e.ms.max(debut), touche });
        }
    }
    sortie.extend(ouvertes.into_iter().map(|(touche, debut)| Frappe { debut, fin: fin_ms.max(debut), touche }));
    sortie.sort_by_key(|f| f.debut);
    sortie
}

/// Regroupe les frappes en pas : une touche seule, ou des modificateurs + une touche, ou des
/// modificateurs seuls.
fn pas(frappes: &[Frappe]) -> Vec<Pas> {
    let n = frappes.len();
    let mut fait = vec![false; n];
    let mut sortie = Vec::new();
    for i in 0..n {
        if fait[i] {
            continue;
        }
        fait[i] = true;
        let f = frappes[i];
        if !est_modificateur(f.touche) {
            sortie.push(Pas { debut: f.debut, fin: f.fin, touches: vec![f.touche] });
            continue;
        }
        let mut modificateurs = vec![f];
        let mut avec_touche = false;
        for j in i + 1..n {
            if fait[j] {
                continue;
            }
            let g = frappes[j];
            let encore_tenus = modificateurs.iter().map(|m| m.fin).min().unwrap_or(0);
            if g.debut >= encore_tenus {
                break;
            }
            if est_modificateur(g.touche) {
                if avec_touche {
                    break;
                }
                fait[j] = true;
                modificateurs.push(g);
            } else {
                fait[j] = true;
                let debut = if avec_touche { g.debut } else { modificateurs.iter().map(|m| m.debut).min().unwrap_or(g.debut) };
                avec_touche = true;
                let mut touches: Vec<Touche> = modificateurs.iter().map(|m| m.touche).collect();
                touches.push(g.touche);
                sortie.push(Pas { debut, fin: g.fin, touches });
            }
        }
        if !avec_touche {
            let debut = modificateurs.iter().map(|m| m.debut).min().unwrap_or(f.debut);
            let fin = modificateurs.iter().map(|m| m.fin).max().unwrap_or(f.fin);
            sortie.push(Pas { debut, fin, touches: modificateurs.iter().map(|m| m.touche).collect() });
        }
    }
    sortie.sort_by_key(|p| p.debut);
    sortie
}

/// Traduit les événements notés en une séquence. `fin_ms` : l'heure de l'arrêt (pour une touche
/// encore enfoncée). ⛔ Refuse (au lieu de rendre une séquence fausse) ce qui ne se relit pas.
pub fn sequence_depuis_evenements(evenements: &[Evenement], fin_ms: u64) -> Result<Enregistree, String> {
    let pas = pas(&frappes(evenements, fin_ms));
    let mut etapes: Vec<Etape> = Vec::new();
    let mut dernier_fin: Option<u64> = None;
    for p in &pas {
        if let Some(fin) = dernier_fin {
            let silence = p.debut.saturating_sub(fin);
            if silence >= PAUSE_MIN_MS {
                etapes.push(Etape::Attendre(arrondir(silence)));
            }
        }
        let duree = p.fin.saturating_sub(p.debut);
        etapes.push(if duree <= TAP_MAX_MS { Etape::Taper(p.touches.clone()) } else { Etape::Tenir(p.touches.clone(), arrondir(duree)) });
        dernier_fin = Some(dernier_fin.map_or(p.fin, |d| d.max(p.fin)));
    }
    if etapes.is_empty() {
        return Err("rien n'a été enregistré : appuyez sur des touches pendant l'enregistrement".to_string());
    }
    let tronquee = etapes.len() > ETAPES_MAX;
    if tronquee {
        etapes.truncate(ETAPES_MAX);
        if matches!(etapes.last(), Some(Etape::Attendre(_))) {
            etapes.pop();
        }
    }
    let ligne = ecrire_sequence(&etapes);
    if lire_sequence(&ligne).map_or(true, |relue| relue != etapes) {
        return Err("une touche enregistrée ne peut pas s'écrire dans une séquence".to_string());
    }
    Ok(Enregistree { texte: ligne.replace("; ", "\n"), etapes: etapes.len(), tronquee })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(nom: &str) -> Touche {
        Touche::depuis_nom(nom).unwrap_or_else(|| panic!("nom inconnu : {nom}"))
    }

    fn bas(ms: u64, nom: &str) -> Evenement {
        Evenement { ms, touche: k(nom), bas: true }
    }

    fn haut(ms: u64, nom: &str) -> Evenement {
        Evenement { ms, touche: k(nom), bas: false }
    }

    /// Les étapes d'un enregistrement, après avoir vérifié que le texte rendu se relit à l'identique.
    fn etapes(evenements: &[Evenement]) -> Vec<Etape> {
        let r = sequence_depuis_evenements(evenements, 10_000).unwrap();
        lire_sequence(&r.texte).unwrap()
    }

    fn taper(nom: &str) -> Etape {
        Etape::Taper(vec![k(nom)])
    }

    #[test]
    fn un_appui_court_est_tape_et_un_appui_long_est_tenu() {
        assert_eq!(etapes(&[bas(0, "A"), haut(90, "A")]), vec![taper("A")]);
        assert_eq!(etapes(&[bas(0, "A"), haut(150, "A")]), vec![taper("A")], "150 ms : encore un tap");
        assert_eq!(etapes(&[bas(0, "A"), haut(404, "A")]), vec![Etape::Tenir(vec![k("A")], 400)], "arrondi à 10 ms");
    }

    #[test]
    fn un_silence_devient_une_pause_et_un_petit_ecart_non() {
        let e = etapes(&[bas(0, "A"), haut(80, "A"), bas(580, "B"), haut(660, "B")]);
        assert_eq!(e, vec![taper("A"), Etape::Attendre(500), taper("B")]);
        let vite = etapes(&[bas(0, "A"), haut(80, "A"), bas(100, "B"), haut(180, "B")]);
        assert_eq!(vite, vec![taper("A"), taper("B")], "20 ms : le rythme normal de la frappe");
    }

    #[test]
    fn la_pause_avant_la_premiere_touche_n_est_pas_gardee() {
        assert_eq!(etapes(&[bas(3000, "A"), haut(3080, "A")]), vec![taper("A")]);
    }

    #[test]
    fn des_modificateurs_et_une_touche_font_une_combinaison() {
        let e = etapes(&[bas(0, "Ctrl"), bas(40, "C"), haut(120, "C"), haut(160, "Ctrl")]);
        assert_eq!(e, vec![Etape::Taper(vec![k("Ctrl"), k("C")])]);
        // Ctrl reste tenue pour deux touches : deux combinaisons.
        let deux = etapes(&[bas(0, "Ctrl"), bas(40, "C"), haut(100, "C"), bas(120, "V"), haut(180, "V"), haut(240, "Ctrl")]);
        assert_eq!(deux, vec![Etape::Taper(vec![k("Ctrl"), k("C")]), Etape::Taper(vec![k("Ctrl"), k("V")])]);
    }

    #[test]
    fn un_modificateur_seul_est_tape_ou_tenu() {
        assert_eq!(etapes(&[bas(0, "Alt"), haut(600, "Alt")]), vec![Etape::Tenir(vec![k("Alt")], 600)]);
        assert_eq!(etapes(&[bas(0, "Alt"), haut(80, "Alt")]), vec![Etape::Taper(vec![k("Alt")])]);
    }

    #[test]
    fn l_autorepetition_ne_compte_pas() {
        let e = etapes(&[bas(0, "A"), bas(30, "A"), bas(60, "A"), bas(90, "A"), haut(500, "A")]);
        assert_eq!(e, vec![Etape::Tenir(vec![k("A")], 500)]);
    }

    #[test]
    fn les_touches_qui_se_chevauchent_sont_mises_bout_a_bout() {
        let e = etapes(&[bas(0, "A"), bas(50, "B"), haut(100, "A"), haut(150, "B")]);
        assert_eq!(e, vec![taper("A"), taper("B")], "ni pause ni retard inventés");
    }

    #[test]
    fn une_touche_jamais_relachee_finit_a_l_arret() {
        let r = sequence_depuis_evenements(&[bas(0, "A")], 700).unwrap();
        assert_eq!(lire_sequence(&r.texte).unwrap(), vec![Etape::Tenir(vec![k("A")], 700)]);
    }

    #[test]
    fn rien_d_enregistre_est_refuse() {
        assert!(sequence_depuis_evenements(&[], 1000).is_err());
        assert!(sequence_depuis_evenements(&[haut(10, "A")], 1000).is_err(), "un relâchement seul ne dit rien");
    }

    #[test]
    fn une_longue_frappe_est_coupee_a_60_etapes() {
        let mut ev = Vec::new();
        for i in 0..80u64 {
            ev.push(bas(i * 500, "A"));
            ev.push(haut(i * 500 + 80, "A"));
        }
        let r = sequence_depuis_evenements(&ev, 100_000).unwrap();
        assert!(r.tronquee && r.etapes >= ETAPES_MAX - 1 && r.etapes <= ETAPES_MAX, "{r:?}");
        assert!(lire_sequence(&r.texte).is_ok());
        assert!(!r.texte.lines().last().unwrap().starts_with("attendre"), "jamais finie par une pause");
    }

    #[test]
    fn le_texte_a_une_etape_par_ligne_et_se_relit() {
        let r = sequence_depuis_evenements(&[bas(0, "A"), haut(80, "A"), bas(580, "B"), haut(660, "B")], 1000).unwrap();
        assert_eq!(r.texte.lines().count(), 3, "{}", r.texte);
        assert!(!r.tronquee && r.etapes == 3);
    }

    #[test]
    fn un_clic_du_milieu_ou_un_bouton_lateral_s_enregistre() {
        let e = etapes(&[bas(0, "X1"), haut(80, "X1")]);
        assert_eq!(e, vec![taper("X1")]);
    }
}
