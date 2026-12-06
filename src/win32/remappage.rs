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
use crate::win32::remappage_enregistrement::sequence_depuis_evenements;
use crate::win32::remappage_raccourcis::{configuration_suivante, demarrer as demarrer_les_raccourcis, prise_bascule, prise_suivante};
use crate::win32::remappage_sequence::{ecrire_sequence, lire_sequence};
use crate::win32::remappage_touches::{ecrire_combinaison, lire_combinaison, DoubleRole, Portee, Regle, Repetition, Touche};

/// Le titre FRANÇAIS de la rubrique des Réglages (voir `cef_settings::ouvrir_sur_rubrique`).
pub const RUBRIQUE: &str = "Remappage de touches";
/// Le mode retenu (`eteint`, `observation`, `actif`).
const FICHIER_MODE: &str = "touches_mode.txt";
/// Une capture oubliée s'éteint seule (la touche peut ne jamais venir).
const CAPTURE_DELAI: Duration = Duration::from_secs(15);
/// Un enregistrement oublié s'arrête seul (ses touches sont avalées : il ne doit pas durer).
const ENREGISTREMENT_DELAI: Duration = Duration::from_secs(60);

struct Etat {
    /// La configuration ACTIVE : son nom et ses règles (la copie que l'éditeur modifie).
    config: Option<Configuration>,
    message: String,
    /// Qui attend la capture (`de` ou `vers`), et depuis quand.
    capture: Option<(String, Instant)>,
    /// La touche prise, à remettre à la page : `(pour, nom)`.
    prise: Option<(String, String)>,
    /// Depuis quand une séquence s'enregistre (`None` = pas d'enregistrement).
    enregistrement: Option<Instant>,
    /// La séquence enregistrée, à remettre à la page (une fois).
    enregistre: Option<String>,
    charge: bool,
    /// Les programmes ouverts proposés dans la page (rafraîchis sur demande).
    programmes: Vec<String>,
}

static ETAT: Mutex<Etat> =
    Mutex::new(Etat { config: None, message: String::new(), capture: None, prise: None, enregistrement: None, enregistre: None, charge: false, programmes: Vec::new() });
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

/// La portée écrite par la page : `partout`, `dans` ou `sauf`, et le programme (`-` ou vide = aucun).
/// ⛔ Un mot inconnu ou un programme manquant est REFUSÉ, jamais interprété comme « partout ». PURE.
pub fn portee_depuis_textes(portee: &str, programme: &str) -> Result<Portee, String> {
    let programme = Some(programme.trim()).filter(|p| !p.is_empty() && *p != "-");
    match (portee, programme) {
        ("partout", _) => Ok(Portee::Partout),
        ("dans", Some(p)) => Portee::lire(Some(p), None),
        ("sauf", Some(p)) => Portee::lire(None, Some(p)),
        ("dans" | "sauf", None) => Err("indiquez le programme".to_string()),
        (autre, _) => Err(format!("portée inconnue « {autre} »")),
    }
}

/// Une règle écrite par la page : les deux textes doivent se lire, et `de` ne peut pas être une
/// combinaison. PURE.
pub fn regle_depuis_textes(
    de: &str,
    vers: &str,
    portee: Portee,
    repetition: Repetition,
    maintenu: &str,
    texte: &str,
    sequence: &str,
    boucle: bool,
    double: &str,
    couche: &str,
    bascule: bool,
) -> Result<Regle, String> {
    let couche = match couche.trim() {
        "" | "-" => None,
        t => Some(Touche::depuis_nom(t).ok_or_else(|| format!("couche inconnue « {t} »"))?),
    };
    let double = double_depuis_texte(double)?;
    let sequence = match sequence.trim() {
        "" | "-" => Vec::new(),
        t => lire_sequence(t).map_err(|e| format!("séquence : {e}"))?,
    };
    let maintenu = match maintenu.trim() {
        "" | "-" => Vec::new(),
        texte => lire_combinaison(texte).ok_or_else(|| format!("« maintenu » inconnu « {texte} »"))?,
    };
    let source = Touche::depuis_nom(de).ok_or_else(|| format!("touche inconnue « {} »", de.trim()))?;
    let cible = match vers.trim() {
        "" | "-" => Vec::new(),
        t => lire_combinaison(t).ok_or_else(|| format!("cible inconnue « {t} »"))?,
    };
    if cible == [source] {
        return Err("une touche vers elle-même ne fait rien".to_string());
    }
    let regle = Regle { de: source, vers: cible, portee, repetition, maintenu, texte: texte.to_string(), sequence, boucle, double, couche, bascule };
    regle.verifier()?;
    Ok(regle)
}

/// Le double rôle que la page transmet : `-` (aucun) ou `tenu@délai_ms@interruption` (`1`/`0`),
/// par exemple `Ctrl@200@1` (`@200@1` : tenir n'envoie rien, la couche agit). PUR.
pub fn double_depuis_texte(texte: &str) -> Result<Option<DoubleRole>, String> {
    let texte = texte.trim();
    if texte.is_empty() || texte == "-" {
        return Ok(None);
    }
    let mut morceaux = texte.split('@');
    let (Some(tenu), Some(delai), Some(interruption), None) =
        (morceaux.next(), morceaux.next(), morceaux.next(), morceaux.next())
    else {
        return Err("double rôle mal transmis par la page".to_string());
    };
    let tenu = match tenu.trim() {
        "" => Vec::new(),
        t => lire_combinaison(t).ok_or_else(|| format!("« tenu » inconnu « {t} »"))?,
    };
    let delai_ms = delai.trim().parse::<u32>().map_err(|_| format!("délai inconnu « {delai} »"))?;
    Ok(Some(DoubleRole { tenu, delai_ms, interruption: interruption.trim() != "0" }))
}

/// Le texte arrive de la page préfixé de `t:` (un segment vide casserait l'adresse, et « - » est un
/// vrai texte possible) : on retire le préfixe. ⛔ Sans lui, le segment est refusé. PUR.
pub fn texte_du_segment(segment: &str) -> Result<&str, String> {
    segment.strip_prefix("t:").ok_or_else(|| "texte mal transmis par la page".to_string())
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
            appliquer_les_regles(&c.regles);
            e.config = Some(c);
        }
        Err(raison) => e.message = raison,
    }
}

/// **ENVOIE AU CROCHET** les règles de la configuration principale ET celles des configurations
/// actives en plus (voir `configs::fusionner` : la principale gagne un conflit). ⛔ Ne prend pas le
/// verrou de l'état : les appelants le tiennent déjà.
fn appliquer_les_regles(principale: &[Regle]) {
    let autres: Vec<Vec<Regle>> = configs::dossier_ici()
        .map(|d| configs::en_plus_ici().iter().filter_map(|r| configs::charger(&d, r).ok()).map(|c| c.regles).collect())
        .unwrap_or_default();
    crochet::definir_regles(configs::fusionner(principale, &autres));
}

/// Active ou désactive une configuration EN PLUS de la principale (elle n'est pas modifiée).
pub fn basculer_en_plus(reference: &str) {
    avec_dossier(|_| {
        let r = configs::sure(reference).ok_or("nom de configuration invalide")?;
        if etat().config.as_ref().is_some_and(|c| configs::sure(&c.reference()).as_deref() == Some(r.as_str())) {
            return Err("c'est déjà la configuration principale".to_string());
        }
        configs::choisir_en_plus_ici(&configs::basculer_en_plus(&configs::en_plus_ici(), &r));
        let regles = etat().config.as_ref().map(|c| c.regles.clone()).unwrap_or_default();
        appliquer_les_regles(&regles);
        Ok(())
    });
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
    if applet_visible {
        demarrer_les_raccourcis();
    }
    // Les raccourcis globaux : lus chaque image, mais SEULEMENT agissants si l'applet est visible.
    let (bascule, suivante) = (prise_bascule(), prise_suivante());
    if applet_visible && bascule && basculer() {
        signaler();
    }
    if applet_visible && suivante && passer_a_la_configuration_suivante() {
        signaler();
    }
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
    if e.enregistrement.is_some_and(|depuis| depuis.elapsed() > ENREGISTREMENT_DELAI) {
        terminer_l_enregistrement(&mut e);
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
/// Un petit bip : le raccourci agit sans rien afficher, on veut savoir qu'il a été pris.
fn signaler() {
    // SAFETY : appel Win32 sans pointeur.
    let _ = unsafe { windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_OK) };
}

/// Passe à la configuration suivante (le raccourci Ctrl+Alt+Maj+C). `true` si elle a changé.
fn passer_a_la_configuration_suivante() -> bool {
    charger_si_besoin();
    let Some(dossier) = configs::dossier_ici() else { return false };
    let active = configs::active_ici().unwrap_or_default();
    let Some(nom) = configuration_suivante(&configs::lister(&dossier), &active) else { return false };
    choisir_config(&nom);
    etat().config.as_ref().is_some_and(|c| configs::sure(&c.reference()) == configs::sure(&nom))
}

/// La taille maximale d'une configuration importée (octets) : un fichier de règles, pas un document.
const IMPORT_MAX_OCTETS: usize = 200_000;

/// Un nom qui n'existe pas encore : `nom`, sinon « nom (importée) », « nom (importée 2) »… PUR.
pub fn nom_libre(nom: &str, existants: &[String]) -> String {
    // Windows ignore la casse des noms de fichiers : « Jeu » et « jeu » seraient le même fichier.
    let pris = |n: &str| configs::ficher(n).is_some_and(|f| existants.iter().any(|x| x.eq_ignore_ascii_case(&f)));
    if !pris(nom) {
        return nom.to_string();
    }
    let premier = format!("{nom} (importée)");
    if !pris(&premier) {
        return premier;
    }
    (2..).map(|i| format!("{nom} (importée {i})")).find(|n| !pris(n)).unwrap_or(premier)
}

/// Lit une configuration collée : le texte doit se lire, être de taille raisonnable et contenir au
/// moins une règle valable. Rend la configuration (sous un nom libre) et le nombre de règles écartées. PUR.
pub fn configuration_importee(texte: &str, existants: &[String]) -> Result<(Configuration, usize), String> {
    if texte.len() > IMPORT_MAX_OCTETS {
        return Err("le texte collé est trop gros pour être une configuration".to_string());
    }
    let mut c = configs::analyser(texte, "Configuration importée").map_err(|e| format!("le presse-papiers ne contient pas une configuration : {e}"))?;
    if c.regles.is_empty() {
        return Err("aucune règle valable dans le texte collé".to_string());
    }
    let ecartees = c.ecartees.len();
    c.ecartees.clear();
    c.nom = nom_libre(c.nom.trim(), existants);
    Ok((c, ecartees))
}

/// Copie la configuration active (le fichier tel qu'on le lit) dans le presse-papiers.
pub fn exporter_dans_le_presse_papiers() {
    charger_si_besoin();
    let message = match etat().config.as_ref() {
        Some(c) if !c.regles.is_empty() => {
            if crate::win32::clipboard::write_text(&configs::serialiser(c)) {
                format!("Configuration « {} » copiée dans le presse-papiers ({} règles).", c.nom, c.regles.len())
            } else {
                "le presse-papiers est occupé : réessayez".to_string()
            }
        }
        _ => "aucune règle à copier".to_string(),
    };
    etat().message = message;
}

/// Importe la configuration du presse-papiers : elle devient une NOUVELLE configuration (jamais
/// l'écrasement d'une existante) et s'active.
pub fn importer_du_presse_papiers() {
    avec_dossier(|d| {
        let texte = crate::win32::clipboard::read_text().ok_or("le presse-papiers ne contient pas de texte")?;
        let (config, ecartees) = configuration_importee(&texte, &configs::lister(d))?;
        configs::enregistrer(d, &config)?;
        configs::choisir_active_ici(&config.reference());
        appliquer_les_regles(&config.regles);
        let mut e = etat();
        e.message = if ecartees == 0 { String::new() } else { format!("{ecartees} règle(s) illisible(s) écartée(s) à l'import") };
        e.config = Some(config);
        Ok(())
    });
}

/// Ouvre le dossier des configurations dans l'Explorateur (sauvegarder, partager, copier à la main).
pub fn ouvrir_le_dossier() {
    charger_si_besoin();
    let resultat = match configs::dossier_ici() {
        Some(d) => {
            let _ = std::fs::create_dir_all(&d);
            std::process::Command::new("explorer.exe").arg(&d).spawn().map(|_| ()).map_err(|e| format!("explorateur : {e}"))
        }
        None => Err("dossier de configuration introuvable".to_string()),
    };
    etat().message = resultat.err().unwrap_or_default();
}

/// Les configurations reçues du serveur qui attendent d'être lues et validées : `{ reference, texte, empreinte }`.
/// L'empreinte (en TEXTE : un u64 dépasse un nombre JS) est celle de CE texte, que `valider_recu` revérifiera.
fn configs_recues() -> serde_json::Value {
    let Some(d) = configs::dossier_ici() else { return json!([]) };
    let liste: Vec<_> = configs::recus(&d)
        .into_iter()
        .filter_map(|r| {
            let texte = configs::lire_recu(&d, &r)?;
            let empreinte = crate::win32::scripts::empreinte(&texte).to_string();
            Some(json!({ "reference": r, "texte": texte, "empreinte": empreinte }))
        })
        .collect();
    json!(liste)
}

/// **Valide** une configuration reçue : elle devient une vraie configuration (voir `recus`).
pub fn valider_config_recue(reference: &str, empreinte: &str) {
    avec_dossier(|d| {
        configs::valider_recu(d, reference, empreinte.parse::<u64>().unwrap_or(0))?;
        // Si c'est la principale ou une « aussi active », ses nouvelles règles s'appliquent maintenant.
        recharger_apres_synchro();
        Ok(())
    });
}

pub fn refuser_config_recue(reference: &str) {
    avec_dossier(|d| {
        configs::refuser_recu(d, reference);
        Ok(())
    });
}

pub fn choisir_config(nom: &str) {
    avec_dossier(|d| {
        let c = configs::charger(d, nom)?;
        configs::choisir_active_ici(&c.reference());
        appliquer_les_regles(&c.regles);
        etat().config = Some(c);
        Ok(())
    });
}

/// Crée une configuration. `nom` peut être une RÉFÉRENCE (`Jeux/Minecraft`) : le dossier doit
/// exister déjà. ⛔ Le nom d'affichage ne porte jamais de `/` ni de `\` (ce seraient des dossiers).
pub fn creer(nom: &str) {
    avec_dossier(|d| {
        let (parent, feuille) = configs::decouper(nom.trim());
        let dossier = if parent.is_empty() { String::new() } else { configs::sure(parent).ok_or("nom de dossier invalide")? };
        let c = Configuration { nom: feuille.trim().replace('\\', "-"), dossier, ..Default::default() };
        let reference = c.reference();
        if configs::sure(&reference).is_none() {
            return Err("nom de configuration invalide".to_string());
        }
        if configs::lister(d).iter().any(|r| r.eq_ignore_ascii_case(&reference)) {
            return Err(format!("« {} » existe déjà", nom.trim()));
        }
        configs::enregistrer(d, &c)?;
        configs::choisir_active_ici(&reference);
        appliquer_les_regles(&[]);
        etat().config = Some(c);
        Ok(())
    });
}

pub fn dupliquer(nom: &str) {
    avec_dossier(|d| {
        let copie = format!("{nom} copie");
        configs::dupliquer(d, nom, &copie)?;
        let c = configs::charger(d, &copie)?;
        configs::choisir_active_ici(&c.reference());
        appliquer_les_regles(&c.regles);
        etat().config = Some(c);
        Ok(())
    });
}

/// Renomme une configuration SUR PLACE : `nouveau` est un nom, le dossier reste le même.
pub fn renommer(ancien: &str, nouveau: &str) {
    avec_dossier(|d| {
        let ancienne = configs::sure(ancien).ok_or("nom de configuration invalide")?;
        let feuille = nouveau.trim().replace(['/', '\\'], "-");
        let vers = format!("{}{}", configs::decouper(&ancienne).0.to_string() + if ancienne.contains('/') { "/" } else { "" }, feuille);
        configs::renommer(d, &ancienne, &vers)?;
        suivre_les_en_plus(&ancienne, &configs::sure(&vers).unwrap_or_default());
        if etat().config.as_ref().is_some_and(|c| configs::sure(&c.reference()).as_deref() == Some(ancienne.as_str())) {
            let c = configs::charger(d, &vers)?;
            configs::choisir_active_ici(&c.reference());
            etat().config = Some(c);
        }
        Ok(())
    });
}

// ─── Les dossiers de configurations ─────────────────────────────────────────

/// Un dossier ou une configuration a changé de référence (renommé, rangé) : si la configuration
/// ACTIVE est dedans, elle suit — son fichier « active » et son dossier en mémoire.
/// La synchro avec le serveur a changé des configurations sur le disque : relit la principale et réapplique le tout.
pub fn recharger_apres_synchro() {
    {
        let mut e = etat();
        e.charge = false;
        e.config = None;
    }
    charger_si_besoin();
    reappliquer();
}

/// Renvoie au crochet les règles à jour (la principale en mémoire + les actives en plus).
fn reappliquer() {
    let regles = etat().config.as_ref().map(|c| c.regles.clone()).unwrap_or_default();
    appliquer_les_regles(&regles);
}

fn suivre_les_en_plus(ancien: &str, nouveau: &str) {
    configs::choisir_en_plus_ici(&configs::suivre_en_plus(&configs::en_plus_ici(), ancien, nouveau));
}

fn suivre_la_configuration_active(ancien: &str, nouveau: &str) {
    suivre_les_en_plus(ancien, nouveau);
    let Some(active) = etat().config.as_ref().and_then(|c| configs::sure(&c.reference())) else { return };
    if !configs::est_dans(&active, ancien) {
        return;
    }
    let suivie = format!("{nouveau}{}", &active[ancien.len()..]);
    configs::choisir_active_ici(&suivie);
    if let Some(c) = etat().config.as_mut() {
        c.dossier = configs::decouper(&suivie).0.to_string();
    }
}

pub fn creer_dossier(chemin: &str) {
    avec_dossier(|d| configs::creer_dossier(d, chemin.trim()).map(|_| ()));
}

pub fn supprimer_dossier(chemin: &str) {
    avec_dossier(|d| configs::supprimer_dossier(d, chemin));
}

pub fn renommer_dossier(ancien: &str, nouveau: &str) {
    avec_dossier(|d| {
        let neuf = configs::renommer_dossier(d, ancien, nouveau)?;
        suivre_la_configuration_active(&configs::sure(ancien).unwrap_or_default(), &neuf);
        reappliquer();
        Ok(())
    });
}

/// `vers` : `""` pour la racine.
pub fn deplacer_dossier(dossier: &str, vers: &str) {
    avec_dossier(|d| {
        let neuf = configs::deplacer_dossier(d, dossier, vers)?;
        suivre_la_configuration_active(&configs::sure(dossier).unwrap_or_default(), &neuf);
        reappliquer();
        Ok(())
    });
}

pub fn deplacer_config(reference: &str, vers: &str) {
    avec_dossier(|d| {
        let neuve = configs::deplacer(d, reference, vers)?;
        suivre_la_configuration_active(&configs::sure(reference).unwrap_or_default(), &neuve);
        reappliquer();
        Ok(())
    });
}

pub fn supprimer(nom: &str) {
    avec_dossier(|d| {
        configs::supprimer(d, nom)?;
        if !configs::en_plus_ici().is_empty() {
            reappliquer();
        }
        let etait_active = etat().config.as_ref().is_some_and(|c| configs::sure(&c.reference()) == configs::sure(nom));
        if etait_active {
            etat().config = None;
            appliquer_les_regles(&[]);
            // ⛔ Plus de configuration active : on éteint plutôt que de laisser tourner du vide.
            choisir_mode(Mode::Eteint);
        }
        Ok(())
    });
}

/// Ajoute une règle à la configuration active (en la créant, sous le nom « Ma configuration », s'il
/// n'y en a pas) et la propage au crochet.
pub fn ajouter_regle(
    de: &str,
    vers: &str,
    portee: &str,
    programme: &str,
    repetition: &str,
    maintenu: &str,
    texte: &str,
    sequence: &str,
    boucle: &str,
    double: &str,
    couche: &str,
    bascule: &str,
) {
    avec_dossier(|d| {
        let regle = regle_depuis_textes(de, vers, portee_depuis_textes(portee, programme)?, Repetition::lire(repetition)?, maintenu, texte_du_segment(texte)?, sequence, boucle == "1", double, couche, bascule == "1")?;
        let mut e = etat();
        let config = e.config.get_or_insert_with(|| Configuration { nom: "Ma configuration".to_string(), ..Default::default() });
        if config.regles.iter().any(|r| r.de == regle.de && r.portee == regle.portee && r.couche == regle.couche) {
            return Err(format!("« {} » a déjà une règle {}", regle.de.nom(), decrire_portee(&regle.portee)));
        }
        config.regles.push(regle);
        configs::enregistrer(d, config)?;
        configs::choisir_active_ici(&config.reference());
        appliquer_les_regles(&config.regles);
        Ok(())
    });
}

/// « partout », « dans code.exe », « sauf dans jeu.exe ». PURE.
pub fn decrire_portee(p: &Portee) -> String {
    match p {
        Portee::Partout => "partout".to_string(),
        Portee::Dans(x) => format!("dans {x}"),
        Portee::Sauf(x) => format!("sauf dans {x}"),
    }
}

/// `partout`, `dans` ou `sauf` : ce que `portee_depuis_textes` relit (le bouton « Modifier »). PURE.
pub fn type_de_portee(p: &Portee) -> &'static str {
    match p {
        Portee::Partout => "partout",
        Portee::Dans(_) => "dans",
        Portee::Sauf(_) => "sauf",
    }
}

/// Le programme d'une portée, `""` pour « partout ». PURE.
pub fn programme_de_portee(p: &Portee) -> String {
    match p {
        Portee::Partout => String::new(),
        Portee::Dans(x) | Portee::Sauf(x) => x.clone(),
    }
}

/// « maintien », « une seule fois », « rafale 25/s ». PURE.
pub fn decrire_repetition(r: Repetition) -> String {
    match r {
        Repetition::Maintien => "maintien".to_string(),
        Repetition::Aucune => "une seule fois".to_string(),
        Repetition::Rafale(ms) => format!("rafale {}/s", 1000 / ms.max(1)),
    }
}

/// Relit les programmes qui ont une fenêtre ouverte (le bouton « Actualiser » de la page).
pub fn actualiser_les_programmes() {
    let liste = crate::win32::remappage_programme::ouverts();
    etat().programmes = liste;
}

/// Remplace la règle `index` de la configuration active par celle que décrit la page (le bouton
/// « Modifier »). La règle garde sa place dans la liste ; un doublon (même source, même portée) avec
/// UNE AUTRE règle est refusé, et rien n'est écrit en cas d'erreur.
pub fn modifier_regle(
    index: usize,
    de: &str,
    vers: &str,
    portee: &str,
    programme: &str,
    repetition: &str,
    maintenu: &str,
    texte: &str,
    sequence: &str,
    boucle: &str,
    double: &str,
    couche: &str,
    bascule: &str,
) {
    avec_dossier(|d| {
        let regle = regle_depuis_textes(de, vers, portee_depuis_textes(portee, programme)?, Repetition::lire(repetition)?, maintenu, texte_du_segment(texte)?, sequence, boucle == "1", double, couche, bascule == "1")?;
        let mut e = etat();
        let config = e.config.as_mut().ok_or("aucune configuration active")?;
        if index >= config.regles.len() {
            return Err("cette règle n'existe plus".to_string());
        }
        if config.regles.iter().enumerate().any(|(i, r)| i != index && r.de == regle.de && r.portee == regle.portee && r.couche == regle.couche) {
            return Err(format!("« {} » a déjà une règle {}", regle.de.nom(), decrire_portee(&regle.portee)));
        }
        let ancienne = std::mem::replace(&mut config.regles[index], regle);
        if let Err(erreur) = configs::enregistrer(d, config) {
            config.regles[index] = ancienne;
            return Err(erreur);
        }
        appliquer_les_regles(&config.regles);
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
        appliquer_les_regles(&config.regles);
        Ok(())
    });
}

// ─── La capture ──────────────────────────────────────────────────────────────

/// Arme la capture pour `pour` (`de`, `vers` ou `maintenu`). ⛔ Tout autre mot est refusé.
pub fn capturer(pour: &str) {
    if !matches!(pour, "de" | "vers" | "maintenu" | "tenu" | "couche") {
        return;
    }
    etat().capture = Some((pour.to_string(), Instant::now()));
    crochet::armer_capture();
}

pub fn annuler_capture() {
    etat().capture = None;
    crochet::desarmer_capture();
}

// ─── L'enregistrement d'une séquence ─────────────────────────────────────────

/// Démarre l'enregistrement : les touches tapées sont notées avec leur heure (et avalées).
pub fn enregistrer_une_sequence() {
    charger_si_besoin();
    let mut e = etat();
    e.message.clear();
    e.enregistre = None;
    e.enregistrement = Some(Instant::now());
    crochet::armer_enregistrement();
}

/// Arrête l'enregistrement et met la séquence (ou la raison de l'échec) à la disposition de la page.
pub fn arreter_l_enregistrement() {
    let mut e = etat();
    terminer_l_enregistrement(&mut e);
}

fn terminer_l_enregistrement(e: &mut Etat) {
    if e.enregistrement.take().is_none() {
        return;
    }
    let (evenements, fin) = crochet::arreter_enregistrement();
    match sequence_depuis_evenements(&evenements, fin) {
        Ok(r) => {
            e.message = if r.tronquee { "séquence coupée à 60 étapes (le maximum)".to_string() } else { String::new() };
            e.enregistre = Some(r.texte);
        }
        Err(raison) => e.message = raison,
    }
}

/// Acquitte la séquence enregistrée (la page vient de la lire).
pub fn sequence_lue() {
    etat().enregistre = None;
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
        .map(|c| {
            c.regles
                .iter()
                .map(|r| json!({ "de": r.de.nom(), "vers": ecrire_combinaison(&r.vers), "portee": decrire_portee(&r.portee), "repetition": decrire_repetition(r.repetition), "maintenu": ecrire_combinaison(&r.maintenu), "porteeType": type_de_portee(&r.portee), "programme": programme_de_portee(&r.portee), "repetitionTexte": r.repetition.ecrire(), "texte": r.texte, "sequence": ecrire_sequence(&r.sequence), "boucle": r.boucle, "bascule": r.bascule, "couche": r.couche.map(|c| c.nom()).unwrap_or_default(), "double": r.double.is_some(), "tenu": r.double.as_ref().map(|d| ecrire_combinaison(&d.tenu)).unwrap_or_default(), "delaiDouble": r.double.as_ref().map_or(0, |d| d.delai_ms), "interruption": r.double.as_ref().is_none_or(|d| d.interruption) }))
                .collect()
        })
        .unwrap_or_default();
    let liste = configs::dossier_ici().map(|d| configs::lister(&d)).unwrap_or_default();
    json!({
        "mode": texte_du_mode(mode_choisi()),
        "appletMasquee": !APPLET_VISIBLE.load(Ordering::Relaxed),
        "active": e.config.as_ref().map(Configuration::reference).unwrap_or_default(),
        "configurations": liste,
        "enPlus": configs::en_plus_ici(),
        "recus": configs_recues(),
        "sync": crate::win32::fichiers_sync::etat_json(crate::win32::fichiers_sync::Famille::Touches),
        "dossiersTouches": configs::dossier_ici().map(|d| configs::lister_dossiers(&d)).unwrap_or_default(),
        "regles": regles,
        "ecartees": e.config.as_ref().map(|c| c.ecartees.clone()).unwrap_or_default(),
        "programmes": e.programmes,
        "message": e.message,
        "captureEn": e.capture.as_ref().map(|(p, _)| p.clone()).unwrap_or_default(),
        "enregistrement": e.enregistrement.is_some(),
        "enregistre": e.enregistre.clone().map_or(Value::Null, Value::String),
        "prise": e.prise.as_ref().map(|(p, t)| json!({ "pour": p, "touche": t })).unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nom_deja_pris_recoit_un_suffixe() {
        // `lister` rend des noms de FICHIERS (déjà réduits par `ficher`).
        let pris = vec!["jeu".to_string(), "jeu--importée".to_string()];
        assert_eq!(nom_libre("Travail", &pris), "Travail");
        assert_eq!(nom_libre("Jeu", &pris), "Jeu (importée 2)");
        assert_eq!(nom_libre("jeu", &[]), "jeu");
    }

    #[test]
    fn une_configuration_collee_se_lit_ou_se_refuse() {
        let ok = "nom = \"Jeu\"\n\n[[regle]]\nde = \"X1\"\nvers = \"A\"\n\n[[regle]]\nde = \"Inconnue\"\nvers = \"B\"\n";
        let (c, ecartees) = configuration_importee(ok, &["jeu".to_string()]).unwrap();
        assert_eq!((c.regles.len(), ecartees), (1, 1));
        assert_eq!(c.nom, "Jeu (importée)", "jamais l'écrasement d'une existante");
        assert!(configuration_importee("n'importe quoi = [", &[]).is_err());
        assert!(configuration_importee("nom = \"Vide\"\n", &[]).is_err(), "aucune règle valable");
        assert!(configuration_importee(&"x".repeat(IMPORT_MAX_OCTETS + 1), &[]).is_err());
    }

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
        let rien = Repetition::default();
        let partout = || Portee::Partout;
        let r = regle_depuis_textes("VerrMaj", "Ctrl+Maj+T", partout(), rien, "-", "", "-", false, "-", "-", false).unwrap();
        assert_eq!(r.vers.len(), 3);
        assert!(r.maintenu.is_empty());
        assert!(regle_depuis_textes("Inconnue", "A", partout(), rien, "-", "", "-", false, "-", "-", false).is_err());
        assert!(regle_depuis_textes("A", "Ctrl+Inconnue", partout(), rien, "-", "", "-", false, "-", "-", false).is_err());
        assert!(regle_depuis_textes("A", "A", partout(), rien, "-", "", "-", false, "-", "-", false).is_err());
        assert!(regle_depuis_textes("Ctrl+A", "B", partout(), rien, "-", "", "-", false, "-", "-", false).is_err(), "la source est UNE touche");
        assert!(regle_depuis_textes("ClicGauche", "A", partout(), rien, "-", "", "-", false, "-", "-", false).is_err(), "un clic exige un programme choisi");
        assert!(regle_depuis_textes("X1", "ClicDroit", Portee::Sauf("a.exe".into()), rien, "-", "", "-", false, "-", "-", false).is_err());
        assert!(regle_depuis_textes("ClicGauche", "A", Portee::Dans("jeu.exe".into()), rien, "-", "", "-", false, "-", "-", false).is_ok());
        let m = regle_depuis_textes("X1", "A", partout(), rien, "Ctrl+V", "", "-", false, "-", "-", false).unwrap();
        assert_eq!(m.maintenu.len(), 2);
        assert!(regle_depuis_textes("X1", "A", partout(), rien, "Ctrl+Inconnue", "", "-", false, "-", "-", false).is_err(), "un maintenu illisible est refusé");
        assert!(regle_depuis_textes("X1", "A", partout(), rien, "", "", "-", false, "-", "-", false).unwrap().maintenu.is_empty());
        let t = regle_depuis_textes("F13", "-", partout(), rien, "-", "(ʘ‿ʘ)", "-", false, "-", "-", false).unwrap();
        assert!(t.vers.is_empty() && t.texte == "(ʘ‿ʘ)", "un texte seul suffit");
        assert!(regle_depuis_textes("F13", "-", partout(), rien, "-", "", "-", false, "-", "-", false).is_err(), "ni touche ni texte");
        assert!(regle_depuis_textes("F13", "A", partout(), rien, "-", "a\nb", "-", false, "-", "-", false).is_err(), "pas de retour à la ligne");
        let q = regle_depuis_textes("F13", "-", partout(), rien, "-", "", "A; attendre:100; B:50", true, "-", "-", false).unwrap();
        assert!(q.vers.is_empty() && q.sequence.len() == 3 && q.boucle, "une séquence seule suffit");
        assert!(regle_depuis_textes("F13", "-", partout(), rien, "-", "", "A; Inconnue", false, "-", "-", false).is_err());
        assert!(regle_depuis_textes("F13", "A", partout(), rien, "-", "", "B", false, "-", "-", false).is_err(), "séquence et « Produire »");
        assert!(regle_depuis_textes("F13", "-", partout(), rien, "-", "", "-", true, "-", "-", false).is_err(), "boucle sans séquence");
        assert_eq!(texte_du_segment("t:-"), Ok("-"));
        assert_eq!(texte_du_segment("t:"), Ok(""));
        assert!(texte_du_segment("-").is_err());
    }

    /// ⛔ La page dit `dans`/`sauf` + un programme : un mot inconnu ou un programme absent est refusé,
    /// jamais lu comme « partout » (une règle censée rester dans un programme se serait répandue).
    #[test]
    fn la_portee_de_la_page_est_validee() {
        assert_eq!(portee_depuis_textes("partout", "-"), Ok(Portee::Partout));
        assert_eq!(portee_depuis_textes("dans", "Code"), Ok(Portee::Dans("code.exe".into())));
        assert_eq!(portee_depuis_textes("sauf", r"C:\jeux\Jeu.exe"), Ok(Portee::Sauf("jeu.exe".into())));
        for (p, prog) in [("dans", ""), ("dans", "-"), ("sauf", "  "), ("ailleurs", "x"), ("", ""), ("dans", "a:b")] {
            assert!(portee_depuis_textes(p, prog).is_err(), "{p:?} {prog:?}");
        }
    }

    #[test]
    fn la_repetition_se_decrit_en_clair() {
        assert_eq!(decrire_repetition(Repetition::Maintien), "maintien");
        assert_eq!(decrire_repetition(Repetition::Aucune), "une seule fois");
        assert_eq!(decrire_repetition(Repetition::Rafale(40)), "rafale 25/s");
        assert_eq!(decrire_repetition(Repetition::Rafale(1000)), "rafale 1/s");
    }

    #[test]
    fn la_portee_se_decrit_en_clair() {
        assert_eq!(decrire_portee(&Portee::Partout), "partout");
        assert_eq!(decrire_portee(&Portee::Dans("code.exe".into())), "dans code.exe");
        assert_eq!(decrire_portee(&Portee::Sauf("jeu.exe".into())), "sauf dans jeu.exe");
    }

    /// ⭐ **DE BOUT EN BOUT, SUR UN DOSSIER JETABLE** : créer, ajouter, retirer, et relire le fichier.
    /// (`APPDATA` pointe un dossier temporaire le temps du test ; le crochet n'est pas lancé.)
    #[test]
    fn ajouter_puis_retirer_une_regle_met_le_fichier_a_jour() {
        let racine = std::env::temp_dir().join(format!("nd-remappage-essai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(&racine).unwrap();
        let ancien = std::env::var_os("APPDATA");
        std::env::set_var("APPDATA", &racine);
        let fichier = racine.join("NeuraDesk").join("touches").join("essai.toml");

        creer("essai");
        ajouter_regle("F13", "Ctrl", "partout", "-", "maintien", "-", "t:", "-", "0", "-", "-", "0");
        ajouter_regle("F14", "Alt", "dans", "code.exe", "rafale:40", "Tab", "t:", "-", "0", "-", "-", "0");
        let texte = std::fs::read_to_string(&fichier).unwrap_or_default();
        let apres_ajout = etat_json();
        modifier_regle(1, "F14", "Alt+Tab", "sauf", "jeu.exe", "aucune", "-", "t:", "-", "0", "-", "-", "0");
        let texte_modifie = std::fs::read_to_string(&fichier).unwrap_or_default();
        let apres_modif = etat_json();
        modifier_regle(1, "F13", "Alt", "partout", "-", "maintien", "-", "t:", "-", "0", "-", "-", "0");
        let refus_doublon = etat_json()["message"].as_str().unwrap_or_default().to_string();
        modifier_regle(9, "F14", "Alt", "partout", "-", "maintien", "-", "t:", "-", "0", "-", "-", "0");
        let refus_hors_borne = etat_json()["message"].as_str().unwrap_or_default().to_string();
        let texte_apres_refus = std::fs::read_to_string(&fichier).unwrap_or_default();
        let kaomoji = "(╯°□°)╯︵ ┻━┻";
        ajouter_regle("F15", "-", "partout", "-", "maintien", "-", &format!("t:{kaomoji}"), "-", "0", "-", "-", "0");
        let apres_texte = etat_json();
        let texte_kaomoji = std::fs::read_to_string(&fichier).unwrap_or_default();
        modifier_regle(2, "F15", "-", "partout", "-", "maintien", "-", "t:", "-", "0", "-", "-", "0");
        let refus_vide = etat_json()["message"].as_str().unwrap_or_default().to_string();
        ajouter_regle("F16", "A", "partout", "-", "maintien", "-", "sans prefixe", "-", "0", "-", "-", "0");
        let refus_prefixe = etat_json()["message"].as_str().unwrap_or_default().to_string();
        modifier_regle(2, "F15", "-", "partout", "-", "maintien", "-", "t:", "-", "0", "-", "-", "0");
        ajouter_regle("F17", "-", "partout", "-", "maintien", "-", "t:", "Ctrl+C; attendre:200; A:80", "1", "-", "-", "0");
        let apres_sequence = etat_json();
        let texte_sequence = std::fs::read_to_string(&fichier).unwrap_or_default();
        ajouter_regle("F18", "A", "partout", "-", "maintien", "-", "t:", "B", "0", "-", "-", "0");
        let refus_melange = etat_json()["message"].as_str().unwrap_or_default().to_string();
        ajouter_regle("F18", "-", "partout", "-", "maintien", "-", "t:", "B; Inconnue", "0", "-", "-", "0");
        let refus_etape = etat_json()["message"].as_str().unwrap_or_default().to_string();
        retirer_regle(3);
        retirer_regle(2);
        retirer_regle(0);
        let texte_apres = std::fs::read_to_string(&fichier).unwrap_or_default();
        let apres_retrait = etat_json();
        retirer_regle(7);
        let message_hors_borne = etat_json()["message"].as_str().unwrap_or_default().to_string();
        dupliquer("essai");
        let copie_presente = fichier.with_file_name("essai-copie.toml").exists();
        renommer("essai copie", "second");
        let renommee = fichier.with_file_name("second.toml").exists() && !fichier.with_file_name("essai-copie.toml").exists();
        supprimer("second");
        let supprimee = !fichier.with_file_name("second.toml").exists();
        let message_final = etat_json()["message"].as_str().unwrap_or_default().to_string();

        match ancien {
            Some(v) => std::env::set_var("APPDATA", v),
            None => std::env::remove_var("APPDATA"),
        }
        let _ = std::fs::remove_dir_all(&racine);

        assert_eq!(texte.matches("[[regle]]").count(), 2, "{texte}");
        assert!(texte_modifie.contains("sauf = \"jeu.exe\"") && texte_modifie.contains("Tab") && texte_modifie.contains("repetition = \"aucune\"") && !texte_modifie.contains("code.exe") && !texte_modifie.contains("rafale"), "{texte_modifie}");
        assert_eq!(texte_modifie.find("F13") < texte_modifie.find("F14"), true, "la règle garde sa place");
        let modifiee = &apres_modif["regles"][1];
        assert_eq!((modifiee["porteeType"].as_str(), modifiee["programme"].as_str(), modifiee["repetitionTexte"].as_str()), (Some("sauf"), Some("jeu.exe"), Some("aucune")), "{apres_modif}");
        assert!(refus_doublon.contains("a déjà une règle"), "{refus_doublon}");
        assert_eq!(apres_texte["regles"][2]["texte"].as_str(), Some(kaomoji), "{apres_texte}");
        assert!(texte_kaomoji.contains(kaomoji) && !texte_kaomoji.contains("vers = \"-\""), "{texte_kaomoji}");
        assert!(refus_vide.contains("rien à envoyer"), "{refus_vide}");
        assert_eq!(apres_sequence["regles"][3]["sequence"].as_str(), Some("LCtrl+C; attendre:200; A:80"), "{apres_sequence}");
        assert_eq!(apres_sequence["regles"][3]["boucle"].as_bool(), Some(true));
        assert!(texte_sequence.contains("sequence = ") && texte_sequence.contains("boucle = true"), "{texte_sequence}");
        assert!(refus_melange.contains("remplace"), "{refus_melange}");
        assert!(refus_etape.contains("séquence"), "{refus_etape}");
        assert!(refus_prefixe.contains("mal transmis"), "{refus_prefixe}");
        assert!(refus_hors_borne.contains("n'existe plus"), "{refus_hors_borne}");
        assert_eq!(texte_apres_refus, texte_modifie, "un refus n'écrit rien");
        assert_eq!(apres_ajout["regles"].as_array().map(Vec::len), Some(2), "{apres_ajout}");
        assert_eq!(texte_apres.matches("[[regle]]").count(), 1, "le fichier doit perdre la règle : {texte_apres}");
        assert!(!texte_apres.contains("F13") && texte_apres.contains("F14") && texte_apres.contains("sauf = \"jeu.exe\"") && !texte_apres.contains("F15"), "{texte_apres}");
        assert_eq!(apres_retrait["regles"].as_array().map(Vec::len), Some(1), "{apres_retrait}");
        assert!(message_hors_borne.contains("n'existe plus"), "{message_hors_borne}");
        assert!(copie_presente, "dupliquer doit écrire essai-copie.toml");
        assert!(renommee, "renommer doit déplacer le fichier");
        assert!(supprimee, "supprimer doit retirer le fichier");
        assert_eq!(message_final, "", "aucun message d'erreur après une suppression réussie");
    }

    /// ⛔ **UN BOUTON NE SE DÉSACTIVE PAS PAR `disabled: <booléen>`** : `el()` écrit l'attribut
    /// `disabled="false"`, que le navigateur lit comme DÉSACTIVÉ (« Supprimer l'active » est resté
    /// mort ainsi, 2026-12-04). La section doit passer par la propriété (`touchesDesactive`).
    #[test]
    fn la_section_des_touches_ne_desactive_pas_un_bouton_par_attribut() {
        let page = include_str!("../../assets/popups/settings.html");
        let debut = page.find("el(\"h2\", {}, [\"Remappage de touches\"])").expect("section absente");
        let fin = debut + page[debut..].find("// Captures d'écran et éditeur").expect("fin de section");
        let section = &page[debut..fin];
        assert!(!section.contains("disabled:"), "utiliser touchesDesactive(bouton, booléen)");
        assert!(section.contains("touchesDesactive("));
    }

    /// ⛔ Seuls `de` et `vers` arment la capture : la page ne peut pas en inventer d'autres.
    #[test]
    fn la_capture_refuse_un_destinataire_inconnu() {
        capturer("n'importe quoi");
        capturer("");
        assert!(etat().capture.is_none());
        assert!(!crochet::capture_armee());
    }
}
