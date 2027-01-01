//! ⭐ **LES ASPECTS ENREGISTRÉS** — des apparences nommées, réappliquées depuis les
//! Réglages (demande du 2027-01-01).
//!
//! Un aspect est une archive `aspects/<id>.zip` de sorte `Sorte::Aspect` (voir
//! `sauvegarde_config`), son nom dans `aspects/<id>.txt` : le nom saisi ne sert
//! jamais de chemin. L'appliquer passe par l'import — donc par un redémarrage —
//! et l'aspect quitté est gardé sous `PRECEDENT`, pour pouvoir revenir.

use std::fs;
use std::path::{Path, PathBuf};

use crate::sauvegarde_config::{self, Sorte};

const DOSSIER: &str = "aspects";
/// L'aspect quitté par la dernière application.
pub const PRECEDENT: &str = "precedent";
pub const NOM_MAX: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aspect {
    pub id: String,
    pub nom: String,
}

/// Un identifiant reçu de la page : `PRECEDENT`, ou les chiffres et tirets d'un
/// horodatage — rien qui puisse sortir du dossier.
fn id_valide(id: &str) -> bool {
    id == PRECEDENT || (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

fn chemin(dossier: &Path, id: &str, extension: &str) -> PathBuf {
    dossier.join(DOSSIER).join(format!("{id}.{extension}"))
}

fn ecrire(dossier: &Path, id: &str, nom: &str, date: &str) -> Result<(), String> {
    fs::create_dir_all(dossier.join(DOSSIER)).map_err(|e| e.to_string())?;
    sauvegarde_config::exporter(dossier, &chemin(dossier, id, "zip"), date, Sorte::Aspect).map_err(|e| e.to_string())?;
    fs::write(chemin(dossier, id, "txt"), nom).map_err(|e| e.to_string())
}

/// Enregistre l'aspect actuel. `horodatage` fait l'identifiant ; `date` nomme un
/// aspect laissé sans nom.
pub fn enregistrer(dossier: &Path, nom: &str, horodatage: &str, date: &str) -> Result<(), String> {
    let nom: String = nom.trim().chars().filter(|c| !c.is_control()).take(NOM_MAX).collect();
    let nom = if nom.is_empty() { format!("Aspect du {date}") } else { nom };
    // Deux enregistrements dans la même seconde ne s'écrasent pas.
    let mut id = horodatage.to_string();
    let mut n = 1;
    while chemin(dossier, &id, "zip").exists() {
        n += 1;
        id = format!("{horodatage}-{n}");
    }
    ecrire(dossier, &id, &nom, date)
}

/// Les aspects enregistrés, les plus anciens d'abord, `PRECEDENT` à la fin.
pub fn lister(dossier: &Path) -> Vec<Aspect> {
    let Ok(entrees) = fs::read_dir(dossier.join(DOSSIER)) else { return Vec::new() };
    let mut aspects: Vec<Aspect> = entrees
        .flatten()
        .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".zip")?.to_string()))
        .filter(|id| id_valide(id))
        .map(|id| {
            let nom = fs::read_to_string(chemin(dossier, &id, "txt")).unwrap_or_else(|_| id.clone());
            Aspect { id, nom }
        })
        .collect();
    aspects.sort_by(|a, b| a.id.cmp(&b.id));
    aspects
}

pub fn supprimer(dossier: &Path, id: &str) {
    if id_valide(id) {
        let _ = fs::remove_file(chemin(dossier, id, "zip"));
        let _ = fs::remove_file(chemin(dossier, id, "txt"));
    }
}

/// Ce qu'il reste à faire après `appliquer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    /// Les fichiers sont en place : relire les couleurs en mémoire.
    AChaud,
    /// L'import est confirmé : il s'applique au redémarrage.
    Redemarrer,
}

/// Les couleurs que les Réglages savent reposer sans redémarrer (voir
/// `win32::cef_settings`, `aspects_a_chaud`).
const A_CHAUD: &[&str] = &[
    "harmonie_barres.txt",
    "bar_colors.txt",
    "bar_tint.txt",
    "separator_color.txt",
    "running_dot_color.txt",
    "topbar_text_color.txt",
    "auto_color_scheme.txt",
    "ombre_centre_haut.txt",
    "theme_base_color.txt",
    "theme_famille.txt",
    "theme_force_saturation.txt",
    "theme_force_luminosite.txt",
    "theme_windows_actif.txt",
    "theme_windows_clair.txt",
];

/// **CE FICHIER QUI CHANGE PEUT-IL ÊTRE REPRIS À CHAUD ?** `present` : l'aspect le
/// porte. Une palette ou une couleur de menu absente veut dire « aucune » ; tout
/// autre fichier absent reprend un défaut que seul le lancement sait calculer.
fn a_chaud(nom: &str, present: bool) -> bool {
    if nom.ends_with("_menu_color.txt") || nom.ends_with("_palette_accent_color.txt") {
        return true;
    }
    present && (nom.ends_with("_accent_color.txt") || A_CHAUD.contains(&nom))
}

/// Les fichiers d'aspect qui diffèrent entre `dossier` et `voulu` (absences
/// comprises), avec leur contenu voulu.
fn ecarts(dossier: &Path, voulu: &Path) -> Result<Vec<(String, Option<Vec<u8>>)>, String> {
    let lister = |d: &Path| sauvegarde_config::lister(d, sauvegarde_config::est_aspect).map_err(|e| e.to_string());
    let mut noms = lister(dossier)?;
    noms.extend(lister(voulu)?);
    noms.sort();
    noms.dedup();
    Ok(noms
        .into_iter()
        .filter_map(|nom| {
            let neuf = fs::read(voulu.join(&nom)).ok();
            (fs::read(dossier.join(&nom)).ok() != neuf).then_some((nom, neuf))
        })
        .collect())
}

fn poser(dossier: &Path, ecarts: &[(String, Option<Vec<u8>>)]) -> std::io::Result<()> {
    for (nom, contenu) in ecarts {
        match contenu {
            Some(octets) => fs::write(dossier.join(nom), octets)?,
            None => fs::remove_file(dossier.join(nom))?,
        }
    }
    Ok(())
}

/// Applique `id` : à chaud si seules des couleurs changent, sinon l'import est
/// confirmé et il reste à redémarrer.
///
/// ⛔ L'ordre compte : l'archive est EXTRAITE avant d'enregistrer l'aspect actuel
/// sous `PRECEDENT`, sinon réappliquer « précédent » l'écraserait avant de le lire.
pub fn appliquer(dossier: &Path, id: &str, date: &str) -> Result<Issue, String> {
    if !id_valide(id) {
        return Err("aspect inconnu".to_string());
    }
    let apercu = sauvegarde_config::preparer_import(&chemin(dossier, id, "zip"), dossier)?;
    // Une archive d'une autre sorte remplacerait plus que l'aspect.
    let resultat = if apercu.sorte == Sorte::Aspect {
        ecrire(dossier, PRECEDENT, "Aspect précédent", date).and_then(|()| installer(dossier))
    } else {
        Err("ce fichier n'est pas un aspect enregistré".to_string())
    };
    if resultat != Ok(Issue::Redemarrer) {
        sauvegarde_config::annuler_import(dossier);
    }
    resultat
}

/// L'aspect est extrait dans `EN_ATTENTE` : le poser, ou le confirmer.
fn installer(dossier: &Path) -> Result<Issue, String> {
    let ecarts = ecarts(dossier, &dossier.join(sauvegarde_config::EN_ATTENTE))?;
    let bloquants: Vec<&str> = ecarts.iter().filter(|(n, c)| !a_chaud(n, c.is_some())).map(|(n, _)| n.as_str()).collect();
    if bloquants.is_empty() {
        // Une écriture ratée : le redémarrage reposera tout.
        match poser(dossier, &ecarts) {
            Ok(()) => return Ok(Issue::AChaud),
            Err(err) => crate::diag!("[aspects] application à chaud impossible : {err}"),
        }
    } else {
        crate::diag!("[aspects] redémarrage nécessaire pour : {}", bloquants.join(", "));
    }
    sauvegarde_config::confirmer_import(dossier).map(|()| Issue::Redemarrer).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier_de_test(nom: &str) -> PathBuf {
        let dossier = std::env::temp_dir().join(format!("neuradesk_aspects_{nom}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dossier);
        fs::create_dir_all(dossier.join("textures")).unwrap();
        dossier
    }

    fn poser_fichier(d: &Path, nom: &str, contenu: &str) {
        fs::write(d.join(nom), contenu).unwrap();
    }

    fn lire(d: &Path, nom: &str) -> Option<String> {
        fs::read_to_string(d.join(nom)).ok()
    }

    fn redemarrer(d: &Path) {
        sauvegarde_config::appliquer_import_en_attente(d, "2027-01-01-000000").expect("rien en attente").unwrap();
    }

    #[test]
    fn des_couleurs_seules_s_appliquent_sans_redemarrer() {
        let d = dossier_de_test("a_chaud");
        for f in ["bar_colors.txt", "dash_accent_color.txt", "harmonie_barres.txt", "taskbar_size.txt"] {
            poser_fichier(&d, f, "A");
        }
        enregistrer(&d, "a", "1", "date").unwrap();
        for f in ["bar_colors.txt", "dash_accent_color.txt"] {
            poser_fichier(&d, f, "B");
        }
        poser_fichier(&d, "dash_palette_accent_color.txt", "B");
        assert_eq!(appliquer(&d, "1", "date").unwrap(), Issue::AChaud);
        assert_eq!(lire(&d, "bar_colors.txt").as_deref(), Some("A"));
        assert_eq!(lire(&d, "dash_palette_accent_color.txt"), None);
        assert!(!d.join(sauvegarde_config::EN_ATTENTE).exists());

        // Une taille change : tout passe par le redémarrage, rien n'est posé avant.
        poser_fichier(&d, "bar_colors.txt", "C");
        poser_fichier(&d, "taskbar_size.txt", "C");
        assert_eq!(appliquer(&d, "1", "date").unwrap(), Issue::Redemarrer);
        assert_eq!(lire(&d, "bar_colors.txt").as_deref(), Some("C"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_accent_absent_de_l_aspect_demande_le_redemarrage() {
        assert!(!a_chaud("dash_accent_color.txt", false));
        assert!(a_chaud("dash_accent_color.txt", true));
        assert!(a_chaud("context_menu_color.txt", false));
        assert!(!a_chaud("texture_bar.txt", true));
    }

    #[test]
    fn appliquer_rend_l_aspect_sans_toucher_au_reste_et_revient() {
        let d = dossier_de_test("aller_retour");
        let apparence = ["harmonie_barres.txt", "bar_colors.txt", "dash_menu_color.txt", "survol_fond.txt"];
        let reste = ["notes.toml", "custom_themes.txt", "textures/x.png", "left_bar_hidden.txt"];
        for f in apparence.iter().chain(&reste) {
            poser_fichier(&d, f, "A");
        }
        enregistrer(&d, "Été \"bleu\" / soir", "2027-01-01-000001", "2027-01-01 00:00").unwrap();
        let aspects = lister(&d);
        assert_eq!(aspects[0].nom, "Été \"bleu\" / soir");
        for f in apparence.iter().chain(&reste) {
            poser_fichier(&d, f, "B");
        }
        poser_fichier(&d, "dash_palette_accent_color.txt", "B");

        assert_eq!(appliquer(&d, &aspects[0].id, "date").unwrap(), Issue::Redemarrer);
        redemarrer(&d);
        assert!(apparence.iter().all(|f| lire(&d, f).as_deref() == Some("A")));
        assert!(reste.iter().all(|f| lire(&d, f).as_deref() == Some("B")));
        assert_eq!(lire(&d, "dash_palette_accent_color.txt"), None);
        assert!(!d.join("avant-import-2027-01-01-000000").exists());

        for attendu in ["B", "A"] {
            if appliquer(&d, PRECEDENT, "date").unwrap() == Issue::Redemarrer {
                redemarrer(&d);
            }
            assert_eq!(lire(&d, "bar_colors.txt").as_deref(), Some(attendu));
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn refuse_un_identifiant_qui_sort_du_dossier_et_une_autre_sorte() {
        let d = dossier_de_test("refus");
        poser_fichier(&d, "bar_colors.txt", "A");
        assert!(appliquer(&d, "../x", "date").is_err());
        fs::create_dir_all(d.join(DOSSIER)).unwrap();
        sauvegarde_config::exporter(&d, &chemin(&d, "1", "zip"), "date", Sorte::Complete).unwrap();
        assert!(appliquer(&d, "1", "date").is_err());
        assert!(sauvegarde_config::appliquer_import_en_attente(&d, "h").is_none());
        supprimer(&d, "1");
        assert!(lister(&d).is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
