//! ⭐ **LE REMAPPAGE DE TOUCHES : LE CHEF D'ORCHESTRE** (lot 3, 2026-12-04) — ce que l'applet et la
//! rubrique des Réglages pilotent. Il tient la configuration active, ses règles (copie de travail
//! que l'éditeur modifie), le MODE, et passe au crochet (`remappage_crochet`) ce qu'il doit savoir.
//!
//! * **Clic gauche sur l'applet** : bascule éteint ⇄ dernier mode allumé. ⛔ Sans règle, rien ne
//!   s'allume : les Réglages s'ouvrent sur la rubrique.
//! * **Clic droit** : les Réglages, sur la rubrique « Remappage de touches ».
//! * ⛔ **LE MODE RESTE `Eteint` TANT QUE L'APPLET EST MASQUÉE** (`suivre`) : une règle invisible
//!   qui avale des touches serait un piège.
//! * ⛔ **LA COMBINAISON DE SECOURS** (Ctrl+Maj+Alt+Échap) éteint AUSSI le réglage enregistré : sans
//!   cela le remappage se rallumerait au prochain lancement.
//! * ⛔ **Un identifiant venu de la page** ne sert qu'à CHERCHER (`remappage_configs::ficher`).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::win32::remappage_configs::{self as configs, Configuration};
use crate::win32::remappage_crochet::{self as crochet, Mode};
use crate::win32::remappage_touches::{ecrire_combinaison, lire_combinaison, Regle, Touche};

/// Le titre FRANÇAIS de la rubrique des Réglages (voir `cef_settings::ouvrir_sur_rubrique`).
pub const RUBRIQUE: &str = "Remappage de touches";
/// Le mode retenu (`eteint`, `observation`, `actif`).
const FICHIER_MODE: &str = "touches_mode.txt";
/// Une capture oubliée s'éteint seule (la touche peut ne jamais venir).
const CAPTURE_DELAI: Duration = Duration::from_secs(15);

struct Etat {
    /// La configuration ACTIVE : son nom et ses règles (la copie que l'éditeur modifie).
    config: Option<Configuration>,
    message: String,
    /// Qui attend la capture (`de` ou `vers`), et depuis quand.
    capture: Option<(String, Instant)>,
    /// La touche prise, à remettre à la page : `(pour, nom)`.
    prise: Option<(String, String)>,
    charge: bool,
}

static ETAT: Mutex<Etat> =
    Mutex::new(Etat { config: None, message: String::new(), capture: None, prise: None, charge: false });
/// Le dernier mode ENVOYÉ au crochet (pour ne le renvoyer que s'il change).
static MODE_ENVOYE: AtomicU8 = AtomicU8::new(0);
static APPLET_VISIBLE: AtomicBool = AtomicBool::new(false);

fn etat() -> std::sync::MutexGuard<'static, Etat> {
    ETAT.lock().unwrap_or_else(PoisonError::into_inner)
}

// ─── Le pur ──────────────────────────────────────────────────────────────────

pub fn mode_depuis_texte(t: &str) -> Mode {
    match t.trim() {
        "actif" => Mode::Actif,
        "observation" => Mode::Observation,
        _ => Mode::Eteint,
    }
}

pub fn texte_du_mode(m: Mode) -> &'static str {
    match m {
        Mode::Actif => "actif",
        Mode::Observation => "observation",
        Mode::Eteint => "eteint",
    }
}

/// Le mode après un clic gauche : éteint → le dernier allumé (`Actif` par défaut) ; allumé → éteint.
/// `None` = rien ne change (aucune règle à appliquer). PURE.
pub fn apres_un_clic(actuel: Mode, dernier_allume: Mode, regles: usize) -> Option<Mode> {
    match actuel {
        Mode::Eteint if regles == 0 => None,
        Mode::Eteint => Some(if dernier_allume == Mode::Eteint { Mode::Actif } else { dernier_allume }),
        _ => Some(Mode::Eteint),
    }
}

/// Le mode RÉEL envoyé au crochet : éteint dès que l'applet est masquée. PURE.
pub fn mode_effectif(choisi: Mode, applet_visible: bool) -> Mode {
    if applet_visible { choisi } else { Mode::Eteint }
}

/// La phrase d'infobulle. PURE.
pub fn infobulle(mode: Mode, regles: usize) -> String {
    // ⛔ Phrases FIXES (sans nombre) : chacune a sa traduction dans `en.tsv`.
    match (mode, regles) {
        (_, 0) => "Remappage de touches — aucune règle (clic : ouvrir les réglages)",
        (Mode::Actif, _) => "Remappage de touches — actif (clic : couper, clic droit : réglages)",
        (Mode::Observation, _) => "Remappage de touches — observation (clic : couper, clic droit : réglages)",
        (Mode::Eteint, _) => "Remappage de touches — éteint (clic : allumer, clic droit : réglages)",
    }
    .to_string()
}

/// Une règle écrite par la page : les deux textes doivent se lire, et `de` ne peut pas être une
/// combinaison. PURE.
pub fn regle_depuis_textes(de: &str, vers: &str) -> Result<Regle, String> {
    let source = Touche::depuis_nom(de).ok_or_else(|| format!("touche inconnue « {} »", de.trim()))?;
    let cible = lire_combinaison(vers).ok_or_else(|| format!("cible inconnue « {} »", vers.trim()))?;
    if cible == [source] {
        return Err("une touche vers elle-même ne fait rien".to_string());
    }
    Ok(Regle { de: source, vers: cible })
}

// ─── Le mode et le crochet ───────────────────────────────────────────────────

fn mode_choisi() -> Mode {
    crate::config::config_path(FICHIER_MODE)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map_or(Mode::Eteint, |t| mode_depuis_texte(&t))
}

fn enregistrer_le_mode(m: Mode) {
    crate::config::write_config(FICHIER_MODE, texte_du_mode(m).to_string());
}

fn nombre_de_regles() -> usize {
    etat().config.as_ref().map_or(0, |c| c.regles.len())
}

/// Charge la configuration active au premier appel (sans rien allumer).
fn charger_si_besoin() {
    let mut e = etat();
    if e.charge {
        return;
    }
    e.charge = true;
    let Some(dossier) = configs::dossier_ici() else { return };
    let Some(nom) = configs::active_ici() else { return };
    match configs::charger(&dossier, &nom) {
        Ok(c) => {
            crochet::definir_regles(c.regles.clone());
            e.config = Some(c);
        }
        Err(raison) => e.message = raison,
    }
}

/// Envoie au crochet le mode effectif s'il a changé.
fn appliquer_le_mode() {
    let voulu = mode_effectif(mode_choisi(), APPLET_VISIBLE.load(Ordering::Relaxed));
    if MODE_ENVOYE.swap(voulu as u8, Ordering::SeqCst) != voulu as u8 {
        crochet::definir_mode(voulu);
    }
}

pub fn mode_courant() -> Mode {
    mode_effectif(mode_choisi(), APPLET_VISIBLE.load(Ordering::Relaxed))
}

pub fn choisir_mode(m: Mode) {
    charger_si_besoin();
    enregistrer_le_mode(m);
    appliquer_le_mode();
}

/// Le clic gauche. Rend `false` si rien n'a pu s'allumer faute de règle (l'appelant ouvre les Réglages).
pub fn basculer() -> bool {
    charger_si_besoin();
    let dernier = mode_depuis_texte(&dernier_allume());
    match apres_un_clic(mode_choisi(), dernier, nombre_de_regles()) {
        Some(nouveau) => {
            if nouveau != Mode::Eteint {
                memoriser_dernier_allume(nouveau);
            }
            choisir_mode(nouveau);
            true
        }
        None => false,
    }
}

fn dernier_allume() -> String {
    crate::config::config_path("touches_dernier.txt").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()
}

fn memoriser_dernier_allume(m: Mode) {
    crate::config::write_config("touches_dernier.txt", texte_du_mode(m).to_string());
}

pub fn libelle_infobulle() -> String {
    charger_si_besoin();
    infobulle(mode_courant(), nombre_de_regles())
}

/// À appeler à CHAQUE frame : règle la visibilité de l'applet, relaie le secours, et éteint une
/// capture oubliée. Bon marché (aucun disque sauf au changement).
pub fn suivre(applet_visible: bool) {
    let avant = APPLET_VISIBLE.swap(applet_visible, Ordering::Relaxed);
    if applet_visible && !avant {
        charger_si_besoin();
    }
    if applet_visible || avant {
        appliquer_le_mode();
    }
    if crochet::secours() {
        enregistrer_le_mode(Mode::Eteint);
        MODE_ENVOYE.store(Mode::Eteint as u8, Ordering::SeqCst);
        etat().message = "Combinaison de secours : le remappage a été coupé.".to_string();
    }
    let mut e = etat();
    if let Some(touche) = crochet::prendre_la_capture() {
        if let Some((pour, _)) = e.capture.take() {
            e.prise = Some((pour, touche.nom()));
        }
    }
    if e.capture.as_ref().is_some_and(|(_, depuis)| depuis.elapsed() > CAPTURE_DELAI) {
        e.capture = None;
        crochet::desarmer_capture();
    }
}

// ─── Les configurations et les règles ────────────────────────────────────────

fn avec_dossier(f: impl FnOnce(&std::path::Path) -> Result<(), String>) {
    charger_si_besoin();
    let resultat = match configs::dossier_ici() {
        Some(d) => f(&d),
        None => Err("dossier de configuration introuvable".to_string()),
    };
    etat().message = resultat.err().unwrap_or_default();
}

/// Charge une configuration et l'active.
pub fn choisir_config(nom: &str) {
    avec_dossier(|d| {
        let c = configs::charger(d, nom)?;
        configs::choisir_active_ici(&c.nom);
        crochet::definir_regles(c.regles.clone());
        etat().config = Some(c);
        Ok(())
    });
}

pub fn creer(nom: &str) {
    avec_dossier(|d| {
        if configs::ficher(nom).is_some_and(|f| configs::lister(d).contains(&f)) {
            return Err(format!("« {} » existe déjà", nom.trim()));
        }
        let c = Configuration { nom: nom.trim().to_string(), ..Default::default() };
        configs::enregistrer(d, &c)?;
        configs::choisir_active_ici(&c.nom);
        crochet::definir_regles(Vec::new());
        etat().config = Some(c);
        Ok(())
    });
}

pub fn dupliquer(nom: &str) {
    avec_dossier(|d| {
        let copie = format!("{nom} copie");
        configs::dupliquer(d, nom, &copie)?;
        let c = configs::charger(d, &copie)?;
        configs::choisir_active_ici(&c.nom);
        crochet::definir_regles(c.regles.clone());
        etat().config = Some(c);
        Ok(())
    });
}

pub fn renommer(ancien: &str, nouveau: &str) {
    avec_dossier(|d| {
        configs::renommer(d, ancien, nouveau)?;
        if etat().config.as_ref().is_some_and(|c| configs::ficher(&c.nom) == configs::ficher(ancien)) {
            let c = configs::charger(d, nouveau)?;
            configs::choisir_active_ici(&c.nom);
            etat().config = Some(c);
        }
        Ok(())
    });
}

pub fn supprimer(nom: &str) {
    avec_dossier(|d| {
        configs::supprimer(d, nom)?;
        let etait_active = etat().config.as_ref().is_some_and(|c| configs::ficher(&c.nom) == configs::ficher(nom));
        if etait_active {
            etat().config = None;
            crochet::definir_regles(Vec::new());
            // ⛔ Plus de configuration active : on éteint plutôt que de laisser tourner du vide.
            choisir_mode(Mode::Eteint);
        }
        Ok(())
    });
}

/// Ajoute une règle à la configuration active (en la créant, sous le nom « Ma configuration », s'il
/// n'y en a pas) et la propage au crochet.
pub fn ajouter_regle(de: &str, vers: &str) {
    avec_dossier(|d| {
        let regle = regle_depuis_textes(de, vers)?;
        let mut e = etat();
        let config = e.config.get_or_insert_with(|| Configuration { nom: "Ma configuration".to_string(), ..Default::default() });
        if config.regles.iter().any(|r| r.de == regle.de) {
            return Err(format!("« {} » a déjà une règle", regle.de.nom()));
        }
        config.regles.push(regle);
        configs::enregistrer(d, config)?;
        configs::choisir_active_ici(&config.nom);
        crochet::definir_regles(config.regles.clone());
        Ok(())
    });
}

pub fn retirer_regle(index: usize) {
    avec_dossier(|d| {
        let mut e = etat();
        let config = e.config.as_mut().ok_or("aucune configuration active")?;
        if index >= config.regles.len() {
            return Err("cette règle n'existe plus".to_string());
        }
        config.regles.remove(index);
        configs::enregistrer(d, config)?;
        crochet::definir_regles(config.regles.clone());
        Ok(())
    });
}

// ─── La capture ──────────────────────────────────────────────────────────────

/// Arme la capture pour `pour` (`de` ou `vers`). ⛔ Tout autre mot est refusé.
pub fn capturer(pour: &str) {
    if !matches!(pour, "de" | "vers") {
        return;
    }
    etat().capture = Some((pour.to_string(), Instant::now()));
    crochet::armer_capture();
}

pub fn annuler_capture() {
    etat().capture = None;
    crochet::desarmer_capture();
}

/// Acquitte la touche prise (la page vient de la lire).
pub fn capture_lue() {
    etat().prise = None;
}

// ─── L'état pour la page ─────────────────────────────────────────────────────

pub fn etat_json() -> Value {
    charger_si_besoin();
    let e = etat();
    let regles: Vec<Value> = e
        .config
        .as_ref()
        .map(|c| c.regles.iter().map(|r| json!({ "de": r.de.nom(), "vers": ecrire_combinaison(&r.vers) })).collect())
        .unwrap_or_default();
    let liste = configs::dossier_ici().map(|d| configs::lister(&d)).unwrap_or_default();
    json!({
        "mode": texte_du_mode(mode_choisi()),
        "appletMasquee": !APPLET_VISIBLE.load(Ordering::Relaxed),
        "active": e.config.as_ref().map(|c| c.nom.clone()).unwrap_or_default(),
        "configurations": liste,
        "regles": regles,
        "ecartees": e.config.as_ref().map(|c| c.ecartees.clone()).unwrap_or_default(),
        "message": e.message,
        "captureEn": e.capture.as_ref().map(|(p, _)| p.clone()).unwrap_or_default(),
        "prise": e.prise.as_ref().map(|(p, t)| json!({ "pour": p, "touche": t })).unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_clic_allume_le_dernier_mode_ou_coupe() {
        assert_eq!(apres_un_clic(Mode::Eteint, Mode::Eteint, 3), Some(Mode::Actif));
        assert_eq!(apres_un_clic(Mode::Eteint, Mode::Observation, 3), Some(Mode::Observation));
        assert_eq!(apres_un_clic(Mode::Actif, Mode::Actif, 3), Some(Mode::Eteint));
        assert_eq!(apres_un_clic(Mode::Observation, Mode::Actif, 3), Some(Mode::Eteint));
    }

    /// ⛔ Sans règle, un clic n'allume rien (on ouvre les Réglages) — mais éteindre reste possible.
    #[test]
    fn sans_regle_rien_ne_s_allume() {
        assert_eq!(apres_un_clic(Mode::Eteint, Mode::Actif, 0), None);
        assert_eq!(apres_un_clic(Mode::Actif, Mode::Actif, 0), Some(Mode::Eteint));
    }

    #[test]
    fn une_applet_masquee_eteint_le_remappage() {
        for m in [Mode::Actif, Mode::Observation, Mode::Eteint] {
            assert_eq!(mode_effectif(m, false), Mode::Eteint);
            assert_eq!(mode_effectif(m, true), m);
        }
    }

    #[test]
    fn le_mode_s_ecrit_et_se_relit_et_un_texte_inconnu_eteint() {
        for m in [Mode::Actif, Mode::Observation, Mode::Eteint] {
            assert_eq!(mode_depuis_texte(texte_du_mode(m)), m);
        }
        for inconnu in ["", "ACTIF", "n'importe quoi", "actif\n"] {
            let m = mode_depuis_texte(inconnu);
            assert!(m == Mode::Eteint || inconnu.trim() == "actif", "{inconnu:?}");
        }
    }

    #[test]
    fn l_infobulle_dit_l_etat_et_ce_que_fait_le_clic() {
        assert!(infobulle(Mode::Eteint, 0).contains("aucune règle"));
        assert!(infobulle(Mode::Actif, 2).contains("actif") && infobulle(Mode::Actif, 2).contains("couper"));
        assert!(infobulle(Mode::Eteint, 2).contains("allumer"));
        assert!(infobulle(Mode::Observation, 2).contains("observation"));
    }

    #[test]
    fn une_regle_de_la_page_est_validee() {
        let r = regle_depuis_textes("VerrMaj", "Ctrl+Maj+T").unwrap();
        assert_eq!(r.vers.len(), 3);
        assert!(regle_depuis_textes("Inconnue", "A").is_err());
        assert!(regle_depuis_textes("A", "Ctrl+Inconnue").is_err());
        assert!(regle_depuis_textes("A", "A").is_err());
        assert!(regle_depuis_textes("Ctrl+A", "B").is_err(), "la source est UNE touche");
    }

    /// ⛔ Seuls `de` et `vers` arment la capture : la page ne peut pas en inventer d'autres.
    #[test]
    fn la_capture_refuse_un_destinataire_inconnu() {
        capturer("n'importe quoi");
        assert!(etat().capture.is_none());
        assert!(!crochet::capture_armee());
    }
}
