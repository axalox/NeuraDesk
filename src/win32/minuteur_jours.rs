//! **LES COMPTES À REBOURS EN JOURS** du Minuteur — DEMANDE EXPLICITE
//! (2026-12-18) : « mettre un compte à rebours en jours dans l'applet Minuteur ».
//!
//! Une ÉCHÉANCE est une date (« Noël », « le 25/12/2026 ») dont on affiche le
//! nombre de jours restants. Elle ne sonne pas : un compte en jours se lit, il
//! ne réveille pas (pour être réveillé, il y a les alarmes).
//!
//! ⚠️ **UNE ÉCHÉANCE EST UNE DATE, PAS UNE DURÉE** : « dans 30 jours » est
//! converti en date à la saisie, et le reste se recalcule à chaque lecture. Un
//! reste enregistré serait faux dès le lendemain.
//!
//! Ce module est PUR (le jour d'aujourd'hui est passé en argument, aucun test ne
//! touche au vrai fichier) ; la persistance (`%APPDATA%\NeuraDesk\echeances.toml`)
//! est en bas. Le panneau est `win32::cef_minuteur`.

use std::cell::RefCell;

use crate::config;
use crate::win32::agenda_partage::{jours_depuis_epoque, Date};

const FICHIER: &str = "echeances.toml";

/// Au-delà, la liste ne se lit plus — et un fichier ne doit pas grossir sans fin.
pub const MAX_ECHEANCES: usize = 200;

/// Les années acceptées : de quoi viser un anniversaire lointain, sans qu'une
/// frappe de travers (`20266`) ne fasse un compte de 18 000 ans.
pub const AN_MIN: i32 = 1970;
pub const AN_MAX: i32 = 2200;

pub type Jour = (i32, u32, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echeance {
    pub id: u64,
    pub nom: String,
    pub date: Jour,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Echeances {
    pub liste: Vec<Echeance>,
}

fn jours_du_mois(an: i32, mois: u32) -> u32 {
    match mois {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (an % 4 == 0 && an % 100 != 0) || an % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

/// `true` si `(an, mois, jour)` est un vrai jour du calendrier (29 février compris).
pub fn date_valide((an, mois, jour): Jour) -> bool {
    (AN_MIN..=AN_MAX).contains(&an) && jour >= 1 && jour <= jours_du_mois(an, mois)
}

/// `"2026-12-25"` → `(2026, 12, 25)`. STRICT : quatre chiffres, deux, deux — la
/// page envoie ce que donne un `<input type=date>`, rien d'autre n'est accepté.
pub fn lire_date(texte: &str) -> Option<Jour> {
    let mut p = texte.split('-');
    let (a, m, j) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some() || a.len() != 4 || m.len() != 2 || j.len() != 2 {
        return None;
    }
    if ![a, m, j].iter().all(|s| s.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let date = (a.parse().ok()?, m.parse().ok()?, j.parse().ok()?);
    date_valide(date).then_some(date)
}

pub fn ecrire_date((an, mois, jour): Jour) -> String {
    format!("{an:04}-{mois:02}-{jour:02}")
}

/// Le nombre de jours de `aujourdhui` à `date` : positif = à venir, `0` =
/// aujourd'hui, négatif = passé. On compte des JOURS DU CALENDRIER (pas des
/// tranches de 24 h) : le passage à l'heure d'été ne décale rien.
pub fn jours_restants(date: Jour, aujourdhui: Jour) -> i64 {
    let n = |(an, mois, jour): Jour| jours_depuis_epoque(Date { an, mois, jour });
    n(date) - n(aujourdhui)
}

impl Echeances {
    fn prochain_id(&self) -> u64 {
        self.liste.iter().map(|e| e.id).max().unwrap_or(0) + 1
    }

    /// Ajoute une échéance. Rend `false` (sans rien changer) si la date n'existe
    /// pas ou si la liste est pleine.
    pub fn ajouter(&mut self, nom: &str, date: Jour) -> bool {
        if !date_valide(date) || self.liste.len() >= MAX_ECHEANCES {
            return false;
        }
        let id = self.prochain_id();
        self.liste.push(Echeance { id, nom: nom.trim().to_string(), date });
        // La plus proche en tête ; à date égale, l'ordre de création.
        self.liste.sort_by_key(|e| (e.date, e.id));
        true
    }

    pub fn supprimer(&mut self, id: u64) {
        self.liste.retain(|e| e.id != id);
    }
}

// ---------------------------------------------------------------------------
// FICHIER
// ---------------------------------------------------------------------------

/// Relit `echeances.toml`. Une ligne illisible est OMISE plutôt que de faire
/// perdre tout le fichier — même discipline que `minuteur::depuis_toml`.
pub fn depuis_toml(texte: &str) -> Echeances {
    let Ok(table) = texte.parse::<toml::Table>() else { return Echeances::default() };
    let lignes = table.get("echeances").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut liste: Vec<Echeance> = lignes
        .iter()
        .filter_map(|v| {
            Some(Echeance {
                id: u64::try_from(v.get("id")?.as_integer()?).ok()?,
                nom: v.get("nom").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                date: lire_date(v.get("date")?.as_str()?)?,
            })
        })
        .take(MAX_ECHEANCES)
        .collect();
    liste.sort_by_key(|e| (e.date, e.id));
    Echeances { liste }
}

pub fn vers_toml(e: &Echeances) -> String {
    use toml::Value;
    let lignes = e
        .liste
        .iter()
        .map(|x| {
            let mut t = toml::Table::new();
            t.insert("id".into(), Value::Integer(x.id as i64));
            t.insert("nom".into(), Value::String(x.nom.clone()));
            t.insert("date".into(), Value::String(ecrire_date(x.date)));
            Value::Table(t)
        })
        .collect();
    let mut table = toml::Table::new();
    table.insert("echeances".into(), Value::Array(lignes));
    toml::to_string(&table).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// L'ÉTAT DE L'APPLICATION
// ---------------------------------------------------------------------------

thread_local! {
    static ETAT: RefCell<Echeances> = RefCell::new(Echeances::default());
}

/// Relit `echeances.toml` — une fois, au démarrage (voir `app::run`).
pub fn charger() {
    let texte = config::config_path(FICHIER).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    ETAT.with(|e| *e.borrow_mut() = depuis_toml(&texte));
}

pub fn lire<R>(f: impl FnOnce(&Echeances) -> R) -> R {
    ETAT.with(|e| f(&e.borrow()))
}

/// Modifie l'état PUIS l'enregistre — le seul chemin d'écriture.
pub fn modifier<R>(f: impl FnOnce(&mut Echeances) -> R) -> R {
    ETAT.with(|e| {
        let mut m = e.borrow_mut();
        let r = f(&mut m);
        if !config::write_config_atomique(FICHIER, vers_toml(&m)) {
            crate::diag!("[minuteur] echeances.toml n'a pas pu être écrit");
        }
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn des_jours_du_calendrier_pas_des_tranches_de_24_heures() {
        assert_eq!(jours_restants((2026, 12, 25), (2026, 12, 18)), 7);
        assert_eq!(jours_restants((2026, 12, 18), (2026, 12, 18)), 0);
        assert_eq!(jours_restants((2026, 12, 17), (2026, 12, 18)), -1);
    }

    #[test]
    fn le_compte_traverse_les_fins_de_mois_et_d_annee() {
        assert_eq!(jours_restants((2027, 1, 1), (2026, 12, 31)), 1);
        assert_eq!(jours_restants((2027, 1, 1), (2026, 1, 1)), 365);
    }

    #[test]
    fn le_29_fevrier_n_existe_que_les_annees_bissextiles() {
        assert!(date_valide((2028, 2, 29)));
        assert!(!date_valide((2027, 2, 29)));
        assert!(!date_valide((2100, 2, 29)), "1900 et 2100 ne sont pas bissextiles");
        assert!(date_valide((2000, 2, 29)), "2000 l'est");
        assert_eq!(jours_restants((2028, 3, 1), (2028, 2, 28)), 2);
        assert_eq!(jours_restants((2027, 3, 1), (2027, 2, 28)), 1);
    }

    #[test]
    fn une_date_se_lit_strictement() {
        assert_eq!(lire_date("2026-12-25"), Some((2026, 12, 25)));
        for mauvaise in ["", "2026-12", "2026-12-25-1", "26-12-25", "2026-1-5", "2026-13-01", "2026-02-30", "2026-00-10", "abcd-ef-gh", "+026-12-25", "20266-12-25", "1969-12-31", "2201-01-01"] {
            assert_eq!(lire_date(mauvaise), None, "{mauvaise:?} doit être refusée");
        }
    }

    #[test]
    fn une_date_s_ecrit_comme_elle_se_lit() {
        assert_eq!(ecrire_date((2026, 3, 5)), "2026-03-05");
        assert_eq!(lire_date(&ecrire_date((2026, 3, 5))), Some((2026, 3, 5)));
    }

    #[test]
    fn la_plus_proche_est_en_tete_et_les_ids_ne_se_reutilisent_pas() {
        let mut e = Echeances::default();
        assert!(e.ajouter("  Noël ", (2026, 12, 25)));
        assert!(e.ajouter("Anniversaire", (2026, 12, 20)));
        assert!(e.ajouter("Même jour", (2026, 12, 20)));
        let noms: Vec<&str> = e.liste.iter().map(|x| x.nom.as_str()).collect();
        assert_eq!(noms, ["Anniversaire", "Même jour", "Noël"], "triées par date, puis par création ; nom rogné");
        let id_noel = e.liste[2].id;
        e.supprimer(e.liste[0].id);
        assert!(e.ajouter("Neuf", (2027, 1, 1)));
        assert!(e.liste.iter().all(|x| x.id != 0));
        let ids: Vec<u64> = e.liste.iter().map(|x| x.id).collect();
        let mut sans_doublon = ids.clone();
        sans_doublon.sort_unstable();
        sans_doublon.dedup();
        assert_eq!(sans_doublon.len(), ids.len());
        assert!(e.liste.iter().any(|x| x.id == id_noel));
    }

    #[test]
    fn une_date_impossible_ou_une_liste_pleine_ne_change_rien() {
        let mut e = Echeances::default();
        assert!(!e.ajouter("Faux", (2026, 2, 30)));
        assert!(e.liste.is_empty());
        for i in 0..MAX_ECHEANCES {
            assert!(e.ajouter(&format!("n{i}"), (2026, 12, 25)));
        }
        assert!(!e.ajouter("de trop", (2026, 12, 25)));
        assert_eq!(e.liste.len(), MAX_ECHEANCES);
    }

    #[test]
    fn le_fichier_garde_tout_et_omet_une_ligne_illisible() {
        let mut e = Echeances::default();
        e.ajouter("Noël", (2026, 12, 25));
        e.ajouter("", (2027, 2, 28));
        assert_eq!(depuis_toml(&vers_toml(&e)), e);

        let abime = "[[echeances]]\nid = 1\nnom = \"ok\"\ndate = \"2026-12-25\"\n\n[[echeances]]\nid = 2\nnom = \"mauvaise date\"\ndate = \"2026-02-31\"\n\n[[echeances]]\nnom = \"sans id\"\ndate = \"2026-12-25\"\n";
        let relu = depuis_toml(abime);
        assert_eq!(relu.liste.len(), 1);
        assert_eq!(relu.liste[0].nom, "ok");
        assert_eq!(depuis_toml("pas du toml ===").liste.len(), 0);
        assert_eq!(depuis_toml("").liste.len(), 0);
    }
}
