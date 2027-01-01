//! **RÉTABLIR L'APPARENCE** — DEMANDE (2026-12-25) : sortir d'un réglage qui bloque
//! (texte invisible, barre masquée, échelle démesurée). Commande du clic droit sur
//! le logo, du bouton d'alimentation et du haut des Réglages.
//!
//! La confirmation est une boîte de Windows, pas une page : c'est peut-être
//! l'apparence des pages qui les rend illisibles. Sur « Oui », une marque est
//! posée et l'application redémarre ; les fichiers ne sont déplacés qu'une fois
//! `app::run` fini (voir `sauvegarde_config::appliquer_si_confirme`). Ils sont
//! RANGÉS dans `avant-reinitialisation-<date>`, jamais effacés. Les thèmes,
//! couleurs, dégradés, lueurs, textures et shaders enregistrés restent en place.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
};

use crate::sauvegarde_config::{est_apparence, lister, vers_disque};

/// Posé quand l'utilisateur a dit oui.
const MARQUE: &str = "reinit-apparence.pret";

const PREFIXE_RANGEMENT: &str = "avant-reinitialisation-";

/// Ce que l'utilisateur a CRÉÉ : de l'apparence pour l'export, mais aucun de ces
/// fichiers n'agit tant qu'on ne le choisit pas.
pub(crate) const CREATIONS: &[&str] = &["custom_themes.txt", "custom_colors.txt", "degrade_sauvegardes.toml"];

/// Pas de l'apparence pour l'export, mais peut faire disparaître une barre ou
/// rendre un panneau inutilisable (s'y ajoutent les `*_menu_color.txt`).
const HORS_EXPORT: &[&str] = &[
    "top_auto_hide.txt",
    "left_auto_hide.txt",
    "right_auto_hide.txt",
    "bottom_auto_hide.txt",
    "primary_auto_hide.txt",
    "secondary_auto_hide.txt",
    "left_bar_hidden.txt",
    "right_bar_hidden.txt",
    "bottom_bar_hidden.txt",
    "masquage_auto.txt",
    "harmonie_barres.txt",
    "settings_content_width.txt",
    "survol_fond.txt",
    "survol_fond_taille.txt",
    "menu_corner_radius.txt",
    "tailles_menus.txt",
];

/// La TAILLE des séparateurs est gardée (leur couleur, elle, revient à l'origine).
const TAILLES_DES_SEPARATEURS: &[&str] = &["separator_size.txt", "secondary_screen_separator_sizes.txt"];

/// `relatif` en `/`. Les sous-dossiers (palettes, textures…) sont des créations.
pub(crate) fn est_a_reinitialiser(relatif: &str) -> bool {
    if relatif.contains('/') || CREATIONS.contains(&relatif) || TAILLES_DES_SEPARATEURS.contains(&relatif) || relatif == crate::config_initiale::REFERENCE {
        return false;
    }
    HORS_EXPORT.contains(&relatif) || relatif.ends_with("_menu_color.txt") || est_apparence(relatif)
}

/// Range les réglages d'apparence, puis repose ceux de la configuration initiale
/// du portable quand il y en a une. Sans elle, les valeurs par défaut du code
/// s'appliquent. Un déplacement refusé remet tout à sa place.
fn reinitialiser(dossier: &Path, initiale: Option<&Path>, rangement: &Path) -> io::Result<usize> {
    let mut faits: Vec<(PathBuf, PathBuf)> = Vec::new();
    for relatif in lister(dossier, est_a_reinitialiser)? {
        let de = vers_disque(dossier, &relatif);
        let vers = vers_disque(rangement, &relatif);
        if let Err(err) = fs::create_dir_all(rangement).and_then(|()| fs::rename(&de, &vers)) {
            for (de, vers) in faits.into_iter().rev() {
                let _ = fs::rename(vers, de);
            }
            return Err(err);
        }
        faits.push((de, vers));
    }
    if let Some(initiale) = initiale {
        semer_l_apparence(dossier, initiale, rangement)?;
    }
    Ok(faits.len())
}

/// La copie est suivie de `A_ADAPTER` : ses longueurs sont converties pour
/// l'écran au lancement suivant (voir `config_initiale::au_lancement`).
fn semer_l_apparence(dossier: &Path, initiale: &Path, rangement: &Path) -> io::Result<()> {
    let reference = crate::config_initiale::REFERENCE;
    if !initiale.join(reference).is_file() {
        return Ok(());
    }
    for relatif in lister(initiale, est_a_reinitialiser)? {
        fs::copy(vers_disque(initiale, &relatif), vers_disque(dossier, &relatif))?;
    }
    if dossier.join(reference).is_file() {
        fs::create_dir_all(rangement)?;
        fs::copy(dossier.join(reference), rangement.join(reference))?;
    }
    fs::copy(initiale.join(reference), dossier.join(reference))?;
    fs::write(dossier.join(crate::config_initiale::A_ADAPTER), "reinitialisation")
}

/// Sans marque, ne fait rien. La marque n'est retirée qu'une fois, réussite ou non.
fn appliquer_en_attente(dossier: &Path, initiale: Option<&Path>, horodatage: &str) -> Option<io::Result<usize>> {
    let marque = dossier.join(MARQUE);
    if !marque.is_file() {
        return None;
    }
    let _ = fs::remove_file(marque);
    Some(reinitialiser(dossier, initiale, &dossier.join(format!("{PREFIXE_RANGEMENT}{horodatage}"))))
}

/// À appeler quand plus rien ne réécrira les fichiers : au lancement, ou après
/// `app::run`.
pub fn appliquer_si_confirme(dossier: &Path) {
    let initiale = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(crate::config_initiale::DOSSIER)));
    let horodatage = crate::sauvegarde_config::maintenant(true);
    match appliquer_en_attente(dossier, initiale.as_deref(), &horodatage) {
        None => {}
        Some(Ok(n)) => crate::diag!("[apparence] rétablie : {n} fichier(s) rangés"),
        Some(Err(err)) => crate::diag!("[apparence] NON rétablie : {err}"),
    }
}

static OUVERTE: AtomicBool = AtomicBool::new(false);

/// Demande confirmation, sur son propre fil : la boucle principale ne doit pas
/// attendre la réponse (voir `blocage`).
pub fn demander() {
    if OUVERTE.swap(true, Ordering::SeqCst) {
        return;
    }
    let lance = std::thread::Builder::new().name("reinit-apparence".into()).spawn(|| {
        if confirmee() {
            poser_la_marque();
        }
        OUVERTE.store(false, Ordering::SeqCst);
    });
    if let Err(err) = lance {
        OUVERTE.store(false, Ordering::SeqCst);
        crate::diag!("[apparence] le fil n'a pas pu démarrer : {err}");
    }
}

fn confirmee() -> bool {
    let large = |texte: &str| -> Vec<u16> { texte.encode_utf16().chain(Some(0)).collect() };
    let traduit = |texte: &'static str| crate::ui::langue::traduire(texte).into_owned();
    let message = large(&format!(
        "{}\n\n{}",
        traduit("Remettre les couleurs, tailles, effets et barres à leur état d'origine, puis redémarrer NeuraDesk ?"),
        traduit("Les notes, icônes, zones et thèmes enregistrés sont conservés. L'apparence actuelle est mise de côté dans le dossier de configuration."),
    ));
    let titre = large(&traduit("Rétablir l'apparence"));
    let options = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    // SAFETY : les deux chaînes finissent par zéro et vivent jusqu'au retour.
    unsafe { MessageBoxW(None, PCWSTR(message.as_ptr()), PCWSTR(titre.as_ptr()), options) == IDYES }
}

fn poser_la_marque() {
    let Some(dossier) = crate::config::config_dir() else { return };
    match fs::write(dossier.join(MARQUE), "") {
        Ok(()) => crate::app::request_reload(),
        Err(err) => crate::diag!("[apparence] marque non écrite : {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier_de_test(nom: &str) -> PathBuf {
        let dossier = std::env::temp_dir().join(format!("neuradesk_reinit_{nom}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dossier);
        fs::create_dir_all(&dossier).unwrap();
        dossier
    }

    fn poser(dossier: &Path, relatif: &str, contenu: &str) {
        let chemin = vers_disque(dossier, relatif);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, contenu).unwrap();
    }

    #[test]
    fn l_apparence_active_est_rangee_et_le_reste_ne_bouge_pas() {
        let dossier = dossier_de_test("range");
        let actifs = ["color.txt", "menu_scale.txt", "bar_thicknesses.txt", "lueurs.txt", "power_menu_color.txt", "right_bar_hidden.txt"];
        let gardes = [
            "custom_themes.txt",
            "lueurs_integres.txt",
            "degrade_sauvegardes.toml",
            "textures/a.png",
            "notes.toml",
            "zones.toml",
            "icon_order.txt",
            "top_slots.txt",
            "media_decalage.txt",
            "separator_size.txt",
            "secondary_screen_separator_sizes.txt",
            "secondary_screen_slot_widths.txt",
            "reference_ecran.txt",
        ];
        for relatif in actifs.iter().chain(&gardes) {
            poser(&dossier, relatif, "x");
        }
        poser(&dossier, MARQUE, "");

        let n = appliquer_en_attente(&dossier, None, "date").unwrap().unwrap();

        assert_eq!(n, actifs.len());
        assert!(!est_apparence("media_decalage.txt"));
        for relatif in actifs {
            assert!(!vers_disque(&dossier, relatif).exists(), "{relatif} devait partir");
            assert!(dossier.join("avant-reinitialisation-date").join(relatif).is_file());
        }
        for relatif in gardes {
            assert!(vers_disque(&dossier, relatif).is_file(), "{relatif} devait rester");
        }
        assert!(!dossier.join(MARQUE).exists());
        let _ = fs::remove_dir_all(dossier);
    }

    #[test]
    fn sans_marque_rien_ne_change() {
        let dossier = dossier_de_test("sans_marque");
        poser(&dossier, "color.txt", "x");

        assert!(appliquer_en_attente(&dossier, None, "date").is_none());

        assert!(dossier.join("color.txt").is_file());
        let _ = fs::remove_dir_all(dossier);
    }

    #[test]
    fn la_configuration_initiale_est_reposee_et_marquee_a_adapter() {
        let dossier = dossier_de_test("initiale");
        let initiale = dossier_de_test("initiale_source");
        poser(&dossier, "color.txt", "actuelle");
        poser(&initiale, "color.txt", "origine");
        poser(&initiale, "notes.toml", "pas de l'apparence");
        poser(&initiale, "reference_ecran.txt", "ecran");
        poser(&dossier, MARQUE, "");

        appliquer_en_attente(&dossier, Some(&initiale), "date").unwrap().unwrap();

        assert_eq!(fs::read_to_string(dossier.join("color.txt")).unwrap(), "origine");
        assert!(!dossier.join("notes.toml").exists());
        assert_eq!(fs::read_to_string(dossier.join(crate::config_initiale::A_ADAPTER)).unwrap(), "reinitialisation");
        let _ = fs::remove_dir_all(dossier);
        let _ = fs::remove_dir_all(initiale);
    }

    #[test]
    fn un_deplacement_refuse_remet_tout_en_place() {
        let dossier = dossier_de_test("retour");
        poser(&dossier, "color.txt", "x");
        poser(&dossier, "menu_scale.txt", "x");
        // Un dossier non vide occupe la destination du second.
        let rangement = dossier.join("range");
        poser(&rangement, "menu_scale.txt/occupe", "x");

        assert!(reinitialiser(&dossier, None, &rangement).is_err());

        assert!(dossier.join("color.txt").is_file());
        assert!(dossier.join("menu_scale.txt").is_file());
        let _ = fs::remove_dir_all(dossier);
    }
}
