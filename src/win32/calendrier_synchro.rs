//! LA SYNCHRONISATION DE L'APPLET CALENDRIER ENTRE PC (voir `fichiers_sync`, famille `calendrier`).
//!
//! DEMANDE (2026-12-24). Un élément par date saisie (`dates.toml`) et par fête de la table à rappeler
//! (`rappels_fetes.toml`) : les listes se complètent au lieu de se remplacer. Une date est reconnue à son genre, son
//! nom, son jour et son mois ; l'année et le rappel sont son contenu. Deux dates de même nom à des jours différents
//! restent toutes les deux et sont signalées dans l'applet.

use crate::config::{self, DatePersonnalisee, Genre, RappelFete};
use std::sync::{Mutex, MutexGuard};

const DATES: &str = "dates.toml";
const RAPPELS: &str = "rappels_fetes.toml";
const HOMONYMES: &str = "calendrier_homonymes.txt";
const GENRE_TABLE: &str = "fete-table";

/// Le fil de synchro et celui de l'interface écrivent les mêmes fichiers.
static VERROU: Mutex<()> = Mutex::new(());

pub fn verrou() -> MutexGuard<'static, ()> {
    VERROU.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Entree {
    Date(DatePersonnalisee),
    Fete(RappelFete),
}

/// `d` (date saisie) ou `r` (fête de la table), puis une empreinte de ce qui désigne l'entrée.
pub fn reference(e: &Entree) -> String {
    let (prefixe, cle) = match e {
        Entree::Date(d) => ('d', format!("{}|{}|{}|{}", d.genre.cle(), d.nom.to_lowercase(), d.jour, d.mois)),
        Entree::Fete(r) => ('r', format!("{}|{}|{}", r.nom.to_lowercase(), r.jour, r.mois)),
    };
    let h = cle.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, o| (h ^ u64::from(o)).wrapping_mul(0x0100_0000_01b3));
    format!("{prefixe}{h:016x}")
}

pub fn reference_valide(r: &str) -> bool {
    r.len() == 17 && (r.starts_with('d') || r.starts_with('r')) && r[1..].bytes().all(|o| o.is_ascii_hexdigit())
}

pub fn texte_de_synchro(e: &Entree) -> String {
    let mut t = toml::Table::new();
    let (nom, jour, mois, genre) = match e {
        Entree::Date(d) => {
            t.insert("rappel".into(), toml::Value::Boolean(d.rappel));
            if let Some(a) = d.annee {
                t.insert("annee".into(), toml::Value::Integer(a.into()));
            }
            (&d.nom, d.jour, d.mois, d.genre.cle())
        }
        Entree::Fete(r) => (&r.nom, r.jour, r.mois, GENRE_TABLE),
    };
    t.insert("nom".into(), toml::Value::String(nom.clone()));
    t.insert("jour".into(), toml::Value::Integer(jour.into()));
    t.insert("mois".into(), toml::Value::Integer(mois.into()));
    t.insert("genre".into(), toml::Value::String(genre.into()));
    toml::to_string(&t).unwrap_or_default()
}

/// Une entrée reçue. `None` au moindre écart.
pub fn lire_le_texte(texte: &str) -> Option<Entree> {
    let t = texte.parse::<toml::Table>().ok()?;
    let entier = |c: &str| u32::try_from(t.get(c)?.as_integer()?).ok();
    let (nom, jour, mois) = (t.get("nom")?.as_str()?, entier("jour")?, entier("mois")?);
    if nom.is_empty() || nom != nom.trim() || nom.chars().any(char::is_control) || !(1..=31).contains(&jour) || !(1..=12).contains(&mois) {
        return None;
    }
    let e = match t.get("genre")?.as_str()? {
        GENRE_TABLE => Entree::Fete(RappelFete { nom: nom.into(), jour, mois }),
        genre => Entree::Date(DatePersonnalisee {
            nom: nom.into(),
            jour,
            mois,
            genre: Genre::depuis_cle(genre)?,
            rappel: t.get("rappel")?.as_bool()?,
            annee: match t.get("annee") {
                Some(_) => Some(entier("annee").filter(|a| (config::ANNEE_MIN..=config::ANNEE_MAX).contains(a))?),
                None => None,
            },
        }),
    };
    (texte_de_synchro(&e) == texte).then_some(e)
}

/// `Some(false)` : absent. `None` : illisible ou abîmé (on ne touche alors à rien).
fn present(fichier: &str) -> Option<bool> {
    let Some(p) = config::config_path(fichier) else { return None };
    if !p.exists() {
        return Some(false);
    }
    std::fs::read_to_string(p).ok()?.parse::<toml::Table>().ok()?;
    Some(true)
}

/// Les préfixes dont le fichier manque : ce PC repart comme un neuf pour eux, rien n'est supprimé sur le serveur.
pub fn prefixes_absents() -> Vec<char> {
    [(DATES, 'd'), (RAPPELS, 'r')].into_iter().filter(|(f, _)| present(f) == Some(false)).map(|(_, p)| p).collect()
}

pub fn chemin() -> Option<std::path::PathBuf> {
    config::config_path(DATES)
}

/// Le fichier d'où vient une référence : sa date de modification est celle de SES éléments, pas de l'autre.
pub fn chemin_de(reference: &str) -> Option<std::path::PathBuf> {
    config::config_path(if reference.starts_with('d') { DATES } else { RAPPELS })
}

pub fn reference_date(d: &DatePersonnalisee) -> String {
    reference(&Entree::Date(d.clone()))
}

/// Le rang actuel de la date que la page désigne : la synchro peut avoir déplacé la liste depuis l'affichage. PURE.
pub fn rang(dates: &[DatePersonnalisee], reference: &str) -> Option<usize> {
    dates.iter().position(|d| reference_date(d) == reference)
}

/// Les entrées d'ici, une par référence. `None` : un fichier illisible.
pub fn elements_du_disque() -> Option<Vec<(String, String)>> {
    let _verrou = verrou();
    present(DATES)?;
    present(RAPPELS)?;
    let mut vus = std::collections::BTreeSet::new();
    Some(
        config::load_dates()
            .into_iter()
            .map(Entree::Date)
            .chain(config::load_rappels_fetes().into_iter().map(Entree::Fete))
            .filter(|e| vus.insert(reference(e)))
            .map(|e| (reference(&e), texte_de_synchro(&e)))
            .filter(|(_, t)| lire_le_texte(t).is_some())
            .collect(),
    )
}

/// PURE. Remplace l'entrée de même référence, ou l'ajoute.
fn accueillir(dates: &mut Vec<DatePersonnalisee>, rappels: &mut Vec<RappelFete>, recu: Entree) {
    let cle = reference(&recu);
    match recu {
        Entree::Date(d) => match dates.iter_mut().find(|x| reference(&Entree::Date((*x).clone())) == cle) {
            Some(ici) => *ici = d,
            None => dates.push(d),
        },
        Entree::Fete(r) => {
            rappels.retain(|x| !(x.jour == r.jour && x.mois == r.mois && x.nom.to_lowercase() == r.nom.to_lowercase()));
            rappels.push(r);
        }
    }
}

pub fn ecrire_depuis_synchro(texte: &str) -> Result<(), String> {
    let recu = lire_le_texte(texte).ok_or("date invalide")?;
    let _verrou = verrou();
    present(DATES).ok_or("dates.toml illisible")?;
    present(RAPPELS).ok_or("rappels_fetes.toml illisible")?;
    let (mut dates, mut rappels) = (config::load_dates(), config::load_rappels_fetes());
    let est_une_date = matches!(recu, Entree::Date(_));
    accueillir(&mut dates, &mut rappels, recu);
    let ecrit = if est_une_date { config::save_dates(&dates) } else { config::save_rappels_fetes(&rappels) };
    ecrit.then_some(()).ok_or_else(|| "les dates n'ont pas pu être écrites".into())
}

/// Supprimé depuis un autre PC. Le dernier fichier d'avant est gardé (`<nom>.toml.avant`).
pub fn supprimer_depuis_synchro(distante: &str) -> Result<(), String> {
    let _verrou = verrou();
    let fichier = if distante.starts_with('d') { DATES } else { RAPPELS };
    if !present(fichier).ok_or("fichier illisible")? {
        return Ok(());
    }
    let (mut dates, mut rappels) = (config::load_dates(), config::load_rappels_fetes());
    let avant = (dates.len(), rappels.len());
    dates.retain(|d| reference(&Entree::Date(d.clone())) != distante);
    rappels.retain(|r| reference(&Entree::Fete(RappelFete { nom: r.nom.clone(), jour: r.jour, mois: r.mois })) != distante);
    if (dates.len(), rappels.len()) == avant {
        return Ok(());
    }
    let p = config::config_path(fichier).ok_or("pas de dossier")?;
    std::fs::copy(&p, p.with_extension("toml.avant")).map_err(|_| "copie impossible")?;
    let ecrit = if fichier == DATES { config::save_dates(&dates) } else { config::save_rappels_fetes(&rappels) };
    ecrit.then_some(()).ok_or_else(|| "les dates n'ont pas pu être écrites".into())
}

/// Sur le fil de l'interface : reprend le disque. Un fichier absent ou abîmé laisse la liste en mémoire.
/// ⚠️ Sans verrou : l'appelant le tient.
pub fn recharger(dates: &mut Vec<DatePersonnalisee>, rappels: &mut Vec<RappelFete>) {
    if present(DATES) == Some(true) {
        *dates = config::load_dates();
    }
    if present(RAPPELS) == Some(true) {
        *rappels = config::load_rappels_fetes();
    }
}

/// Des dates de même genre et de même nom à des jours différents, sauf celles qu'on a choisi de garder.
/// Chaque groupe : sa clé et les rangs dans `dates`. PURE.
pub fn homonymes(dates: &[DatePersonnalisee], gardes: &str) -> Vec<(String, Vec<usize>)> {
    let mut groupes = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, d) in dates.iter().enumerate() {
        groupes.entry(format!("{}|{}", d.genre.cle(), d.nom.to_lowercase())).or_default().push(i);
    }
    groupes
        .into_iter()
        .filter(|(_, rangs)| rangs.iter().any(|&i| (dates[i].jour, dates[i].mois) != (dates[rangs[0]].jour, dates[rangs[0]].mois)))
        .filter(|(cle, _)| !gardes.lines().any(|l| l == cle))
        .collect()
}

/// Lu une fois : l'état de la page est refait à chaque image.
static GARDES: Mutex<Option<String>> = Mutex::new(None);

pub fn homonymes_gardes() -> String {
    GARDES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| config::config_path(HOMONYMES).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
        .clone()
}

pub fn garder_les_homonymes(cle: &str) {
    let gardes = format!("{}{cle}\n", homonymes_gardes());
    config::write_config_atomique(HOMONYMES, gardes.clone());
    *GARDES.lock().unwrap_or_else(|e| e.into_inner()) = Some(gardes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(nom: &str, jour: u32, annee: Option<u32>) -> DatePersonnalisee {
        DatePersonnalisee { nom: nom.into(), jour, mois: 3, rappel: false, genre: Genre::depuis_cle("anniversaire").unwrap(), annee }
    }

    #[test]
    fn un_texte_fait_l_aller_retour_et_un_texte_abime_est_refuse() {
        for e in [Entree::Date(date("Ana", 4, Some(1990))), Entree::Fete(RappelFete { nom: "Luc".into(), jour: 18, mois: 10 })] {
            let t = texte_de_synchro(&e);
            assert!(reference_valide(&reference(&e)));
            assert_eq!(texte_de_synchro(&lire_le_texte(&t).unwrap()), t);
            assert!(lire_le_texte(&format!("{t}autre = 1\n")).is_none());
        }
    }

    #[test]
    fn la_date_visee_reste_la_bonne_quand_la_liste_a_bouge() {
        let affichee = [date("Ana", 4, None), date("Bob", 9, None)];
        let visee = reference_date(&affichee[1]);
        let apres = [date("Bob", 9, Some(1980)), date("Zoe", 1, None)];
        assert_eq!((rang(&apres, &visee), rang(&apres, &reference_date(&affichee[0]))), (Some(0), None));
    }

    #[test]
    fn une_date_recue_complete_ou_remplace() {
        let (mut dates, mut rappels) = (vec![date("Ana", 4, None)], Vec::new());
        accueillir(&mut dates, &mut rappels, Entree::Date(date("ana", 4, Some(1990))));
        accueillir(&mut dates, &mut rappels, Entree::Date(date("Bob", 9, None)));
        assert_eq!((dates.len(), dates[0].annee, rappels.len()), (2, Some(1990), 0));
    }

    #[test]
    fn le_meme_nom_a_deux_jours_est_signale_jusqu_a_ce_qu_on_le_garde() {
        let dates = [date("Ana", 4, None), date("Bob", 9, None), date("ana", 5, None)];
        let groupes = homonymes(&dates, "");
        assert_eq!(groupes, [("anniversaire|ana".to_string(), vec![0, 2])]);
        assert!(homonymes(&dates, "anniversaire|ana\n").is_empty());
    }
}
