//! Le DOSSIER DE SCRIPTS de l'applet Automatisations — DEMANDE EXPLICITE
//! (2026-12-06) : « un dossier pour stocker des scripts et pouvoir les éditer et
//! lancer en 1 clic ».
//!
//! Les scripts vivent dans `%APPDATA%\NeuraDesk\scripts\` (donc dans la
//! sauvegarde de la configuration). Ce module ne touche NI à la page NI au
//! moteur : il lit, écrit, liste et lance, sur un dossier PASSÉ en argument —
//! c'est ce qui rend chaque geste testable sur un dossier temporaire.
//!
//! # Le nom est la seule entrée qui vient de la page
//!
//! ⛔ **UN NOM N'EST JAMAIS UN CHEMIN.** La page envoie un nom de fichier ; il est
//! validé (`nom_valide`) AVANT d'être joint au dossier. Pas de séparateur, pas de
//! `..`, pas de caractère que `cmd.exe` interpréterait (`& ^ % !`…) : le nom finit
//! dans une ligne de commande, et un script s'appelant `x & del …` ne doit jamais
//! pouvoir s'y glisser.

use std::fs;
use std::path::{Path, PathBuf};

/// Le sous-dossier de `%APPDATA%\NeuraDesk\`.
pub const SOUS_DOSSIER: &str = "scripts";

/// Les types de scripts que l'on sait lancer — et RIEN d'autre : un `.exe` dans ce
/// dossier ne se lance pas d'un clic depuis une page.
pub const EXTENSIONS: [&str; 6] = ["ps1", "bat", "cmd", "py", "vbs", "sh"];

/// Bornes : un dossier rempli à la main ne doit pas alourdir la page ni la mémoire.
const MAX_SCRIPTS: usize = 200;
pub const MAX_OCTETS: u64 = 256 * 1024;
const MAX_NOM: usize = 64;
/// Combien de dossiers l'un dans l'autre : au-delà, la page ne s'y retrouve plus.
pub const MAX_PROFONDEUR: usize = 4;

/// Les caractères qu'un nom ne peut pas porter : interdits par Windows, ou
/// interprétés par `cmd.exe` dans la ligne qui lance le script.
const INTERDITS: &str = "\\/:*?\"<>|&^%!,;=()'`$@{}[]~#+";

/// Les noms que Windows réserve — `CON.ps1` désigne la console, pas un fichier.
const RESERVES: [&str; 30] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "COM0", "LPT0", "COM¹", "COM²", "COM³", "LPT¹", "LPT²",
    "LPT³",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// **LA RÉFÉRENCE** — `nom.ext` à la racine, `dossier/nom.ext` dans un
    /// dossier, `a/b/nom.ext` dans un dossier de dossier (jusqu'à
    /// `MAX_PROFONDEUR`). C'est ce que la page, les automatisations et les
    /// volets se passent.
    pub nom: String,
    /// Le CHEMIN du dossier (vide : à la racine) et le nom du fichier, déjà découpés.
    pub dossier: String,
    pub fichier: String,
    pub octets: u64,
    /// Reçu du serveur et pas encore validé : il ne se lance pas (voir `a_valider`).
    pub a_valider: bool,
}

/// Sépare une référence (ou un chemin de dossier) en (dossier parent, dernier nom).
pub fn decouper(reference: &str) -> (&str, &str) {
    reference.rsplit_once('/').unwrap_or(("", reference))
}

/// Le nombre de niveaux d'un chemin de dossier (`""` : 0).
fn profondeur(chemin: &str) -> usize {
    if chemin.is_empty() { 0 } else { chemin.split('/').count() }
}

/// Le chemin d'un nom dans un dossier.
fn joindre(dossier: &str, nom: &str) -> String {
    if dossier.is_empty() { nom.to_string() } else { format!("{dossier}/{nom}") }
}

/// `%APPDATA%\NeuraDesk\scripts`, SANS le créer (voir `preparer`).
pub fn dossier() -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join(SOUS_DOSSIER))
}

/// Crée le dossier s'il manque, et le rend.
pub fn preparer() -> Result<PathBuf, String> {
    let d = dossier().ok_or("le dossier de configuration est introuvable")?;
    fs::create_dir_all(&d).map_err(|e| format!("le dossier de scripts n'a pas pu être créé : {e}"))?;
    Ok(d)
}

pub fn extension_de(nom: &str) -> Option<String> {
    Path::new(decouper(nom).1).extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// **VALIDE UN CHEMIN DE DOSSIER** (`Réseau` ou `Réseau/Linux`) : chaque nom
/// obéit aux mêmes interdits qu'un nom de fichier, sans extension.
pub fn dossier_valide(chemin: &str) -> Result<(), String> {
    if profondeur(chemin) > MAX_PROFONDEUR {
        return Err(format!("{MAX_PROFONDEUR} niveaux de dossiers au plus"));
    }
    chemin.split('/').try_for_each(nom_de_dossier_valide)
}

fn nom_de_dossier_valide(nom: &str) -> Result<(), String> {
    if nom.trim().is_empty() {
        return Err("donnez un nom au dossier".into());
    }
    if nom != nom.trim() || nom.starts_with('.') || nom.ends_with('.') {
        return Err("le nom ne peut pas commencer ou finir par un espace ou un point".into());
    }
    if nom.chars().count() > MAX_NOM {
        return Err(format!("le nom dépasse {MAX_NOM} caractères"));
    }
    if let Some(c) = nom.chars().find(|c| c.is_control() || INTERDITS.contains(*c)) {
        return Err(format!("le caractère « {c} » est interdit dans un nom de dossier"));
    }
    let premier = nom.split('.').next().unwrap_or(nom).trim_end().to_ascii_uppercase();
    if RESERVES.contains(&premier.as_str()) {
        return Err(format!("« {premier} » est un nom réservé par Windows"));
    }
    Ok(())
}

/// **VALIDE UNE RÉFÉRENCE** (`nom.ext`, `dossier/nom.ext`…) — la SEULE porte par
/// où un texte venu de la page devient un chemin.
pub fn nom_valide(reference: &str) -> Result<(), String> {
    let (dossier, fichier) = decouper(reference);
    if reference.contains('/') {
        dossier_valide(dossier)?;
    }
    fichier_valide(fichier)
}

/// **VALIDE UN NOM DE FICHIER** — voir la doc de module.
fn fichier_valide(nom: &str) -> Result<(), String> {
    if nom.trim().is_empty() {
        return Err("donnez un nom au script".into());
    }
    if nom != nom.trim() || nom.starts_with('.') || nom.ends_with('.') {
        return Err("le nom ne peut pas commencer ou finir par un espace ou un point".into());
    }
    if nom.chars().count() > MAX_NOM {
        return Err(format!("le nom dépasse {MAX_NOM} caractères"));
    }
    if let Some(c) = nom.chars().find(|c| c.is_control() || INTERDITS.contains(*c)) {
        return Err(format!("le caractère « {c} » est interdit dans un nom de script"));
    }
    let Some(extension) = extension_de(nom).filter(|e| EXTENSIONS.contains(&e.as_str())) else {
        return Err(format!("l'extension doit être l'une de : {}", EXTENSIONS.join(", ")));
    };
    let radical = &nom[..nom.len() - extension.len() - 1];
    if radical.trim().is_empty() {
        return Err("donnez un nom au script, pas seulement une extension".into());
    }
    let premier = radical.split('.').next().unwrap_or(radical).trim_end().to_ascii_uppercase();
    if RESERVES.contains(&premier.as_str()) {
        return Err(format!("« {premier} » est un nom réservé par Windows"));
    }
    Ok(())
}

fn chemin_de(dossier: &Path, nom: &str) -> Result<PathBuf, String> {
    nom_valide(nom)?;
    Ok(dossier.join(nom))
}

/// Les scripts du dossier, triés sans tenir compte de la casse. Un fichier au nom
/// invalide (ou d'une autre sorte) est ignoré : la page ne pourrait pas le rouvrir.
/// La racine d'abord, puis chaque dossier dans l'ordre de `lister_dossiers`.
pub fn lister(racine: &Path) -> Vec<Script> {
    let mut scripts = scripts_de(racine, "");
    for d in lister_dossiers(racine) {
        scripts.extend(scripts_de(&racine.join(&d), &d));
    }
    scripts.truncate(MAX_SCRIPTS);
    scripts
}

fn scripts_de(chemin: &Path, dossier: &str) -> Vec<Script> {
    let Ok(entrees) = fs::read_dir(chemin) else { return Vec::new() };
    let mut scripts: Vec<Script> = entrees
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            let fichier = e.file_name().into_string().ok()?;
            fichier_valide(&fichier).ok()?;
            Some(Script { nom: joindre(dossier, &fichier), dossier: dossier.to_string(), fichier, octets: meta.len(), a_valider: false })
        })
        .collect();
    scripts.sort_by_key(|s| s.fichier.to_lowercase());
    scripts
}

/// **TOUS LES DOSSIERS**, en chemins (`a`, `a/b`, `c`…), VIDES COMPRIS : un
/// dossier que l'on vient de créer doit se voir avant d'avoir reçu un script.
/// Parcours en profondeur : un dossier précède toujours ses sous-dossiers, et
/// ceux-ci le suivent AVANT le dossier frère suivant.
pub fn lister_dossiers(racine: &Path) -> Vec<String> {
    let mut sortie = Vec::new();
    descendre(racine, "", &mut sortie);
    sortie
}

fn descendre(racine: &Path, dossier: &str, sortie: &mut Vec<String>) {
    if profondeur(dossier) >= MAX_PROFONDEUR {
        return;
    }
    let Ok(entrees) = fs::read_dir(racine.join(dossier)) else { return };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| nom_de_dossier_valide(n).is_ok())
        .collect();
    noms.sort_by_key(|n| n.to_lowercase());
    for nom in noms {
        let chemin = joindre(dossier, &nom);
        sortie.push(chemin.clone());
        descendre(racine, &chemin, sortie);
    }
}

/// `chemin` est-il `ancetre` lui-même, ou dedans ?
fn est_dans(chemin: &str, ancetre: &str) -> bool {
    chemin == ancetre || chemin.strip_prefix(ancetre).is_some_and(|r| r.starts_with('/'))
}

/// Crée UN dossier (`parent/nom`) ; le parent doit exister déjà.
pub fn creer_dossier(racine: &Path, chemin: &str) -> Result<(), String> {
    dossier_valide(chemin)?;
    let parent = decouper(chemin).0;
    if !parent.is_empty() && !racine.join(parent).is_dir() {
        return Err(format!("le dossier « {parent} » n'existe pas"));
    }
    let complet = racine.join(chemin);
    if complet.exists() {
        return Err(format!("« {chemin} » existe déjà"));
    }
    fs::create_dir(&complet).map_err(|e| format!("le dossier n'a pas pu être créé : {e}"))
}

/// **UN DOSSIER NON VIDE NE SE SUPPRIME PAS** (scripts OU sous-dossiers) :
/// `remove_dir` échoue s'il reste quoi que ce soit dedans, et c'est voulu — des
/// scripts perdus d'un clic ne se retrouvent pas. On les déplace d'abord.
pub fn supprimer_dossier(racine: &Path, chemin: &str) -> Result<(), String> {
    dossier_valide(chemin)?;
    fs::remove_dir(racine.join(chemin)).map_err(|_| format!("« {chemin} » n'est pas vide : déplacez son contenu d'abord"))
}

/// Renomme un dossier SUR PLACE (`nouveau` est un nom, pas un chemin) — son
/// contenu le suit. Rend le NOUVEAU chemin. Un changement de CASSE seul passe :
/// Windows ne distingue pas les deux noms, mais le renommage les change.
pub fn renommer_dossier(racine: &Path, ancien: &str, nouveau: &str) -> Result<String, String> {
    dossier_valide(ancien)?;
    nom_de_dossier_valide(nouveau)?;
    if !racine.join(ancien).is_dir() {
        return Err(format!("le dossier « {ancien} » n'existe pas"));
    }
    let (parent, nom_actuel) = decouper(ancien);
    let chemin = joindre(parent, nouveau);
    if nom_actuel == nouveau {
        return Ok(chemin);
    }
    if racine.join(&chemin).exists() && !nom_actuel.eq_ignore_ascii_case(nouveau) {
        return Err(format!("« {chemin} » existe déjà"));
    }
    fs::rename(racine.join(ancien), racine.join(&chemin))
        .map_err(|e| format!("« {ancien} » n'a pas pu être renommé : {e}"))?;
    Ok(chemin)
}

/// **RANGE UN DOSSIER DANS UN AUTRE** (`vers` : `""` pour la racine). Rend le
/// NOUVEAU chemin.
///
/// ⛔ Un dossier ne entre pas dans lui-même ni dans un de ses descendants : le
/// système de fichiers le refuserait aussi, mais avec un message d'OS.
pub fn deplacer_dossier(racine: &Path, dossier: &str, vers: &str) -> Result<String, String> {
    dossier_valide(dossier)?;
    if !vers.is_empty() {
        dossier_valide(vers)?;
        if !racine.join(vers).is_dir() {
            return Err(format!("le dossier « {vers} » n'existe pas"));
        }
    }
    if !racine.join(dossier).is_dir() {
        return Err(format!("le dossier « {dossier} » n'existe pas"));
    }
    if est_dans(vers, dossier) {
        return Err("un dossier ne peut pas entrer dans lui-même".into());
    }
    let nouveau = joindre(vers, decouper(dossier).1);
    if nouveau == dossier {
        return Ok(nouveau);
    }
    if racine.join(&nouveau).exists() {
        return Err(format!("« {nouveau} » existe déjà"));
    }
    // La hauteur de ce qu'on déplace, pour ne pas dépasser `MAX_PROFONDEUR`.
    let hauteur = lister_dossiers(racine)
        .iter()
        .filter(|d| est_dans(d, dossier))
        .map(|d| profondeur(d) - profondeur(dossier))
        .max()
        .unwrap_or(0);
    if profondeur(vers) + 1 + hauteur > MAX_PROFONDEUR {
        return Err(format!("{MAX_PROFONDEUR} niveaux de dossiers au plus"));
    }
    fs::rename(racine.join(dossier), racine.join(&nouveau))
        .map_err(|e| format!("« {dossier} » n'a pas pu être déplacé : {e}"))?;
    Ok(nouveau)
}

/// Range un script dans un dossier (`""` : la racine). Rend la NOUVELLE référence.
pub fn deplacer(racine: &Path, reference: &str, vers: &str) -> Result<String, String> {
    let source = chemin_de(racine, reference)?;
    if !vers.is_empty() {
        dossier_valide(vers)?;
        if !racine.join(vers).is_dir() {
            return Err(format!("le dossier « {vers} » n'existe pas"));
        }
    }
    let nouvelle = joindre(vers, decouper(reference).1);
    if nouvelle == reference {
        return Ok(nouvelle);
    }
    let cible = racine.join(&nouvelle);
    if cible.exists() {
        return Err(format!("« {nouvelle} » existe déjà"));
    }
    fs::rename(&source, &cible).map_err(|e| format!("« {reference} » n'a pas pu être déplacé : {e}"))?;
    Ok(nouvelle)
}

/// Le texte d'un script — fins de ligne ramenées à `\n`, BOM retiré, pour que la
/// zone de saisie ne montre ni `\r` ni caractère fantôme.
pub fn lire(dossier: &Path, nom: &str) -> Result<String, String> {
    let chemin = chemin_de(dossier, nom)?;
    let meta = fs::metadata(&chemin).map_err(|_| format!("« {nom} » n'existe pas"))?;
    if meta.len() > MAX_OCTETS {
        return Err(format!("« {nom} » dépasse {} Ko : à ouvrir dans un vrai éditeur", MAX_OCTETS / 1024));
    }
    let octets = fs::read(&chemin).map_err(|e| format!("« {nom} » n'a pas pu être lu : {e}"))?;
    let octets = octets.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&octets);
    Ok(String::from_utf8_lossy(octets).replace("\r\n", "\n"))
}

/// Écrit (ou crée) un script, de façon atomique.
///
/// ⚠️ **L'ENCODAGE DÉPEND DU TYPE** : un `.ps1` sans BOM est lu en ANSI par
/// Windows PowerShell 5 (les accents deviennent des caractères parasites), un
/// `.bat` sans CRLF peut sauter des étiquettes. Un `.bat` AVEC BOM, lui, casse sa
/// première ligne : ce n'est donc pas le même traitement partout.
pub fn ecrire(dossier: &Path, nom: &str, texte: &str) -> Result<(), String> {
    let chemin = chemin_de(dossier, nom)?;
    if texte.len() as u64 > MAX_OCTETS {
        return Err(format!("le script dépasse {} Ko", MAX_OCTETS / 1024));
    }
    if !chemin.exists() && lister(dossier).len() >= MAX_SCRIPTS {
        return Err(format!("{MAX_SCRIPTS} scripts au plus"));
    }
    let normalise = texte.replace("\r\n", "\n");
    let contenu = match extension_de(nom).as_deref() {
        Some("bat") | Some("cmd") => normalise.replace('\n', "\r\n"),
        Some("ps1") => format!("\u{feff}{}", normalise.replace('\n', "\r\n")),
        _ => normalise,
    };
    // Le dossier du script doit exister DÉJÀ (`creer_dossier`) : une faute de
    // frappe ne doit pas semer un dossier de plus.
    if !chemin.parent().is_some_and(Path::is_dir) {
        return Err(format!("le dossier de « {nom} » n'existe pas"));
    }
    if crate::config::write_atomique(&chemin, contenu) {
        Ok(())
    } else {
        Err(format!("« {nom} » n'a pas pu être écrit"))
    }
}

fn modele(nom: &str) -> &'static str {
    match extension_de(nom).as_deref() {
        Some("ps1") => "# Script NeuraDesk\nWrite-Host \"Bonjour\"\n",
        Some("bat") | Some("cmd") => "@echo off\necho Bonjour\n",
        Some("py") => "print(\"Bonjour\")\n",
        Some("sh") => "#!/usr/bin/env bash\nset -euo pipefail\n\necho \"Bonjour\"\n",
        _ => "WScript.Echo \"Bonjour\"\n",
    }
}

/// Crée un script d'après un modèle — et REFUSE d'en écraser un qui existe.
pub fn creer(dossier: &Path, nom: &str) -> Result<(), String> {
    if chemin_de(dossier, nom)?.exists() {
        return Err(format!("« {nom} » existe déjà"));
    }
    ecrire(dossier, nom, modele(nom))
}

pub fn supprimer(dossier: &Path, nom: &str) -> Result<(), String> {
    fs::remove_file(chemin_de(dossier, nom)?).map_err(|e| format!("« {nom} » n'a pas pu être supprimé : {e}"))
}

// ---------------------------------------------------------------------------
// Les scripts REÇUS DU SERVEUR : la salle d'attente (voir `recus`)
// ---------------------------------------------------------------------------

/// L'empreinte d'un TEXTE de script : elle ne sert PAS à autoriser (voir `recus`), seulement à vérifier que la version
/// que la personne a lue est bien celle qu'elle valide (`valider_recu`).
pub fn empreinte(texte: &str) -> u64 {
    texte.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, o| (h ^ u64::from(o)).wrapping_mul(0x0100_0000_01b3))
}

/// Le texte en attente de validation, s'il y en a un pour ce script.
pub fn lire_recu(dossier: &Path, nom: &str) -> Option<String> {
    nom_valide(nom).ok()?;
    crate::win32::recus::lire(dossier, nom, None)
}

/// Les références en attente, noms revalidés (rien d'autre n'entre dans la page).
pub fn recus(dossier: &Path) -> Vec<String> {
    crate::win32::recus::lister(dossier, None).into_iter().filter(|r| nom_valide(r).is_ok()).collect()
}

/// **VALIDER** : la version en attente devient le script vivant. `attendu` : l'empreinte du texte que la personne a LU ;
/// si le serveur en a envoyé une autre entre-temps, on refuse (elle doit relire). L'ancienne version vivante est gardée
/// dans `.conflits\`.
pub fn valider_recu(dossier: &Path, nom: &str, attendu: u64) -> Result<(), String> {
    nom_valide(nom)?;
    let texte = crate::win32::recus::lire(dossier, nom, None).ok_or_else(|| format!("« {nom} » n'a rien en attente"))?;
    if empreinte(&texte) != attendu {
        return Err(format!("« {nom} » a changé depuis que vous l'avez ouvert : rouvrez-le pour lire la nouvelle version"));
    }
    if let Ok(ancien) = lire(dossier, nom) {
        crate::win32::recus::garder(dossier, nom, &ancien, crate::win32::agenda_partage::maintenant_ms());
    }
    // Le dossier du script existe normalement (les dossiers se créent à la réception) ; on le recrée sinon.
    if let Some(parent) = chemin_de(dossier, nom)?.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("« {nom} » : {e}"))?;
    }
    ecrire(dossier, nom, &texte)?;
    crate::win32::recus::supprimer(dossier, nom, None);
    Ok(())
}

/// **REFUSER** : la version reçue disparaît ; la prochaine synchro renverra la version d'ici au serveur.
pub fn refuser_recu(dossier: &Path, nom: &str) -> Result<(), String> {
    nom_valide(nom)?;
    crate::win32::recus::supprimer(dossier, nom, None);
    Ok(())
}

// ---------------------------------------------------------------------------
// L'interpréteur de chaque type
// ---------------------------------------------------------------------------

/// Le fichier des choix, dans `%APPDATA%\NeuraDesk\` : `[interpreteurs]`, une
/// clé par extension.
pub const FICHIER_INTERPRETEURS: &str = "scripts.toml";

/// **CE QUI PRÉCÈDE LE CHEMIN** dans la ligne de lancement, par défaut. Le
/// chemin du script (entre guillemets) est ajouté à la suite.
pub fn interpreteur_par_defaut(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "ps1" => "powershell.exe -NoProfile -ExecutionPolicy Bypass -File",
        "bat" | "cmd" => "call",
        "py" => "python",
        "vbs" => "cscript //nologo",
        // Git Bash (ou tout `bash` du PATH) ; « wsl bash » se choisit dans la page.
        "sh" => "bash",
        _ => return None,
    })
}

/// **VALIDE UN INTERPRÉTEUR** choisi par l'utilisateur. Il finit dans une ligne
/// `cmd` : les guillemets passent (un chemin avec espaces en a besoin), mais pas
/// ce qui enchaînerait ou redirigerait une autre commande.
pub fn interpreteur_valide(texte: &str) -> Result<(), String> {
    if texte.trim().is_empty() {
        return Err("l'interpréteur est vide".into());
    }
    if texte.chars().count() > 256 {
        return Err("l'interpréteur dépasse 256 caractères".into());
    }
    if let Some(c) = texte.chars().find(|c| c.is_control() || "&|<>^%!`".contains(*c)) {
        return Err(format!("le caractère « {c} » est interdit dans un interpréteur"));
    }
    if texte.matches('"').count() % 2 != 0 {
        return Err("guillemets non fermés".into());
    }
    Ok(())
}

thread_local! {
    /// Les choix, relus du fichier au premier besoin. Fil d'interface seulement.
    static CHOIX: std::cell::RefCell<Option<std::collections::BTreeMap<String, String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Lit le TOML ; une entrée inconnue ou invalide est ignorée (on retombe alors
/// sur le défaut, jamais sur une ligne douteuse).
pub fn choix_depuis_toml(texte: &str) -> std::collections::BTreeMap<String, String> {
    let Ok(table) = texte.parse::<toml::Table>() else { return Default::default() };
    let Some(t) = table.get("interpreteurs").and_then(|v| v.as_table()) else { return Default::default() };
    t.iter()
        .filter(|(k, _)| interpreteur_par_defaut(k).is_some())
        .filter_map(|(k, v)| {
            let v = v.as_str()?.trim().to_string();
            interpreteur_valide(&v).ok().map(|()| (k.clone(), v))
        })
        .collect()
}

fn choix_vers_toml(choix: &std::collections::BTreeMap<String, String>) -> String {
    let mut t = toml::Table::new();
    for (k, v) in choix {
        t.insert(k.clone(), toml::Value::String(v.clone()));
    }
    let mut racine = toml::Table::new();
    racine.insert("interpreteurs".into(), toml::Value::Table(t));
    toml::to_string(&racine).unwrap_or_default()
}

fn avec_choix<T>(f: impl FnOnce(&mut std::collections::BTreeMap<String, String>) -> T) -> T {
    CHOIX.with(|c| {
        let mut c = c.borrow_mut();
        let choix = c.get_or_insert_with(|| {
            crate::config::config_path(FICHIER_INTERPRETEURS)
                .and_then(|p| fs::read_to_string(p).ok())
                .map(|t| choix_depuis_toml(&t))
                .unwrap_or_default()
        });
        f(choix)
    })
}

/// L'interpréteur EFFECTIF d'une extension : le choix, sinon le défaut.
pub fn interpreteur(extension: &str) -> Option<String> {
    let defaut = interpreteur_par_defaut(extension)?;
    Some(avec_choix(|c| c.get(extension).cloned()).unwrap_or_else(|| defaut.to_string()))
}

/// Choisit l'interpréteur d'une extension — `""` rend le défaut — et l'écrit.
pub fn choisir_interpreteur(extension: &str, texte: &str) -> Result<(), String> {
    let extension = extension.to_ascii_lowercase();
    let defaut = interpreteur_par_defaut(&extension).ok_or("type de script inconnu")?;
    let texte = texte.trim();
    if !texte.is_empty() && texte != defaut {
        interpreteur_valide(texte)?;
    }
    let ecrit = avec_choix(|c| {
        if texte.is_empty() || texte == defaut {
            c.remove(&extension);
        } else {
            c.insert(extension, texte.to_string());
        }
        choix_vers_toml(c)
    });
    if crate::config::write_config_atomique(FICHIER_INTERPRETEURS, ecrit) {
        Ok(())
    } else {
        Err(format!("{FICHIER_INTERPRETEURS} n'a pas pu être écrit"))
    }
}

/// `{ "ps1": { "valeur": …, "defaut": … }, … }` pour la page.
pub fn interpreteurs_json() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for e in EXTENSIONS {
        m.insert(
            e.into(),
            serde_json::json!({ "valeur": interpreteur(e), "defaut": interpreteur_par_defaut(e) }),
        );
    }
    m.into()
}

/// **LA LIGNE QUI LANCE LE SCRIPT**, à passer à `cmd.exe /d /s /c "<ligne> & pause"`.
/// Le chemin est entre guillemets ; `nom_valide` a déjà écarté tout ce que `cmd`
/// interpréterait dans le nom.
pub fn ligne_de_lancement(chemin: &Path, interpreteur: &str) -> String {
    format!("{} \"{}\"", interpreteur.trim(), chemin_pour(interpreteur, chemin))
}

/// **LE CHEMIN, DANS LA LANGUE DE L'INTERPRÉTEUR.** `wsl …` ne comprend pas
/// `C:\x\y.sh` : il lui faut `/mnt/c/x/y.sh`. Un `.sh` lancé par Git Bash préfère
/// les barres obliques (les antislashs y sont des échappements).
fn chemin_pour(interpreteur: &str, chemin: &Path) -> String {
    let brut = chemin.display().to_string();
    let avec_barres = brut.replace('\\', "/");
    let premier = interpreteur.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if premier == "wsl" || premier == "wsl.exe" {
        let mut c = avec_barres.chars();
        return match (c.next(), c.next()) {
            (Some(lettre), Some(':')) if lettre.is_ascii_alphabetic() => {
                format!("/mnt/{}{}", lettre.to_ascii_lowercase(), c.as_str())
            }
            _ => avec_barres,
        };
    }
    if extension_de(&brut).as_deref() == Some("sh") { avec_barres } else { brut }
}

// ---------------------------------------------------------------------------
// Depuis les terminaux et les consoles SSH
// ---------------------------------------------------------------------------

thread_local! {
    /// Les scripts du dossier, relevés à l'ouverture d'un panneau — JAMAIS à
    /// chaque frame (un `read_dir` à 60 Hz serait ruineux).
    static CACHE: std::cell::RefCell<(Vec<Script>, Vec<String>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

/// Relit le dossier et garde le résultat.
pub fn relever() {
    let racine = dossier();
    let mut scripts = racine.as_deref().map(lister).unwrap_or_default();
    // Les scripts reçus du serveur et pas encore validés : listés, marqués, jamais lançables tant qu'ils attendent.
    if let Some(r) = racine.as_deref() {
        for nom in recus(r) {
            let octets = crate::win32::recus::chemin(r, &nom, None).metadata().map_or(0, |m| m.len());
            match scripts.iter_mut().find(|s| s.nom == nom) {
                Some(vivant) => vivant.a_valider = true,
                None => {
                    let (dossier, fichier) = decouper(&nom);
                    scripts.push(Script { nom: nom.clone(), dossier: dossier.to_string(), fichier: fichier.to_string(), octets, a_valider: true });
                }
            }
        }
    }
    let dossiers = racine.as_deref().map(lister_dossiers).unwrap_or_default();
    CACHE.with(|c| *c.borrow_mut() = (scripts, dossiers));
}

pub fn en_cache() -> Vec<Script> {
    CACHE.with(|c| c.borrow().0.clone())
}

/// Les dossiers, vides compris.
pub fn dossiers_en_cache() -> Vec<String> {
    CACHE.with(|c| c.borrow().1.clone())
}

/// Ce qu'une console SSH sait exécuter : le système distant est un Linux, pas un
/// Windows — ni `.ps1`, ni `.bat`, ni `.vbs`.
pub fn interpreteur_distant(extension: &str) -> Option<&'static str> {
    match extension {
        "sh" => Some("bash -s"),
        "py" => Some("python3 -"),
        _ => None,
    }
}

/// `[{nom, octets}]` pour le volet des commandes d'un panneau.
pub fn json_pour_le_volet(distant: bool) -> serde_json::Value {
    en_cache()
        .into_iter()
        .filter(|s| !distant || extension_de(&s.nom).is_some_and(|e| interpreteur_distant(&e).is_some()))
        .map(|s| serde_json::json!({ "nom": s.nom, "dossier": s.dossier, "fichier": s.fichier, "aValider": s.a_valider }))
        .collect()
}

/// **LA LIGNE À TAPER DANS UN TERMINAL LOCAL** pour lancer le script, selon le
/// shell de l'onglet (`cmd`, `powershell`, `pwsh`).
///
/// ⚠️ `call` n'existe que dans `cmd` : PowerShell lance un `.bat` par `&`.
pub fn commande_locale(nom: &str, shell: &str) -> Result<String, String> {
    let racine = dossier().ok_or("le dossier de configuration est introuvable")?;
    let chemin = chemin_de(&racine, nom)?;
    if !chemin.is_file() {
        return Err(format!("« {nom} » n'existe pas"));
    }
    let extension = extension_de(nom).unwrap_or_default();
    let interpreteur = interpreteur(&extension).ok_or("type de script inconnu")?;
    let est_powershell = matches!(shell, "powershell" | "pwsh");
    if est_powershell && interpreteur.trim().eq_ignore_ascii_case("call") {
        return Ok(format!("& \"{}\"", chemin.display()));
    }
    Ok(ligne_de_lancement(&chemin, &interpreteur))
}

/// Rend à la page d'un panneau la ligne composée — ou l'erreur, que le volet
/// affiche dans sa ligne de cible. `serde_json` : la ligne porte guillemets,
/// antislashs et retours à la ligne.
pub fn envoyer_dans_le_volet(
    slot: &'static std::thread::LocalKey<crate::win32::cef_popup::PopupSlot>,
    ligne: Result<String, String>,
) {
    let js = match ligne {
        Ok(texte) => format!("window.voletCommandes && window.voletCommandes.envoyerScript({})", serde_json::json!(texte)),
        Err(message) => format!("window.voletCommandes && window.voletCommandes.dire({})", serde_json::json!(message)),
    };
    crate::win32::cef_popup::execute_js(slot, &js);
}

/// Au-delà, un collage dans un terminal distant devient pénible : on refuse
/// plutôt que de noyer la session.
pub const MAX_OCTETS_DISTANT: usize = 64 * 1024;

/// **LE TEXTE À COLLER DANS UNE CONSOLE SSH** : le script lui-même, en
/// document ici (`<<'FIN'`, sans aucune expansion), lu par `bash -s` ou
/// `python3 -`. Rien n'est copié sur le serveur, rien n'y reste.
///
/// ⚠️ Le script arrive sur l'ENTRÉE standard de l'interpréteur : un script qui
/// LIT l'entrée (`read`, `input()`) la trouverait vide.
pub fn commande_distante(nom: &str) -> Result<String, String> {
    let extension = extension_de(nom).unwrap_or_default();
    let Some(interpreteur) = interpreteur_distant(&extension) else {
        return Err("seuls les scripts .sh et .py se lancent sur un serveur".into());
    };
    let d = dossier().ok_or("le dossier de configuration est introuvable")?;
    let texte = lire(&d, nom)?;
    corps_distant(interpreteur, &texte)
}

fn corps_distant(interpreteur: &str, texte: &str) -> Result<String, String> {
    if texte.len() > MAX_OCTETS_DISTANT {
        return Err(format!("« script » dépasse {} Ko : trop gros pour un collage", MAX_OCTETS_DISTANT / 1024));
    }
    // Un délimiteur qui n'apparaît dans AUCUNE ligne du script.
    let mut fin = "NEURADESK_FIN".to_string();
    while texte.lines().any(|l| l.trim() == fin) {
        fin.push('_');
    }
    Ok(format!("{interpreteur} <<'{fin}'\n{}\n{fin}", texte.trim_end_matches('\n')))
}

/// **LANCE UN SCRIPT.** `visible` : dans sa propre console, qui reste ouverte à
/// la fin (`pause`) — sans cela, un script qui échoue refermerait la fenêtre
/// avant qu'on lise l'erreur. Sinon (une automatisation, personne devant),
/// aucune fenêtre et aucune pause : une `pause` sans console attendrait une
/// touche pour toujours.
///
/// Détaché du Job de NeuraDesk (`CREATE_BREAKAWAY_FROM_JOB`) pour survivre à la
/// fermeture de l'application ; si le Job l'interdit, on retombe sans.
pub fn lancer(dossier: &Path, nom: &str, visible: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

    let chemin = chemin_de(dossier, nom)?;
    if !chemin.is_file() {
        return Err(format!("« {nom} » n'existe pas"));
    }
    let extension = extension_de(nom).unwrap_or_default();
    let interpreteur = interpreteur(&extension).ok_or("type de script inconnu")?;
    let ligne = ligne_de_lancement(&chemin, &interpreteur);
    let (console, suite) = if visible { (CREATE_NEW_CONSOLE, " & pause") } else { (CREATE_NO_WINDOW, "") };
    let demarrer = |drapeaux: u32| {
        std::process::Command::new("cmd.exe")
            .current_dir(dossier)
            // ⛔ `cmd.exe` cherchait `python`, `bash`… dans le dossier courant (celui des scripts) AVANT le PATH : un fichier
            // déposé là (`python.bat`) aurait servi d'interpréteur. Avec cette variable, le PATH seul compte.
            .env("NoDefaultCurrentDirectoryInExePath", "1")
            .raw_arg(format!("/d /s /c \"{ligne}{suite}\""))
            .creation_flags(drapeaux)
            .spawn()
    };
    demarrer(console | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| demarrer(console))
        .map(|_| ())
        .map_err(|e| format!("« {nom} » n'a pas pu être lancé : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un dossier temporaire PROPRE À CE TEST (les tests tournent en parallèle).
    fn dossier_de_test(etiquette: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neuradesk-scripts-{etiquette}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn un_nom_ordinaire_est_accepte() {
        for nom in ["sauve.bat", "Sauvegarde du soir.ps1", "été.py", "a.b.cmd", "x.VBS"] {
            assert!(nom_valide(nom).is_ok(), "{nom} devrait passer");
        }
    }

    #[test]
    fn un_nom_qui_sortirait_du_dossier_ou_glisserait_dans_cmd_est_refuse() {
        for nom in [
            "", " ", "..\\x.bat", "../x.bat", "C:\\x.bat", "x & del y.bat", "x%PATH%.bat", "x^y.bat", "x!.bat",
            ".bat", "x.exe", "x", "x.ps1.", " x.bat", "CON.bat", "nul.ps1", "com1.cmd", "x\n.bat", "x\".bat", "$(x).ps1",
        ] {
            assert!(nom_valide(nom).is_err(), "{nom:?} devrait être refusé");
        }
        assert!(nom_valide(&format!("{}.bat", "a".repeat(80))).is_err());
    }

    #[test]
    fn creer_puis_lire_rend_le_modele_et_refuse_d_ecraser() {
        let d = dossier_de_test("creer");
        creer(&d, "bonjour.bat").unwrap();
        assert_eq!(lire(&d, "bonjour.bat").unwrap(), "@echo off\necho Bonjour\n");
        assert!(creer(&d, "bonjour.bat").is_err(), "un script existant ne s'écrase pas");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn l_encodage_suit_le_type_du_script() {
        let d = dossier_de_test("encodage");
        ecrire(&d, "a.bat", "echo é\necho 2").unwrap();
        ecrire(&d, "b.ps1", "Write-Host 'é'").unwrap();
        ecrire(&d, "c.py", "print('é')\n").unwrap();
        assert_eq!(fs::read(d.join("a.bat")).unwrap(), "echo é\r\necho 2".as_bytes());
        assert!(fs::read(d.join("b.ps1")).unwrap().starts_with(&[0xEF, 0xBB, 0xBF]), "un .ps1 porte un BOM");
        assert!(!fs::read(d.join("c.py")).unwrap().starts_with(&[0xEF, 0xBB, 0xBF]));
        // Et la lecture rend ce que la zone de saisie attend : ni BOM ni \r.
        assert_eq!(lire(&d, "a.bat").unwrap(), "echo é\necho 2");
        assert_eq!(lire(&d, "b.ps1").unwrap(), "Write-Host 'é'");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn lister_trie_et_ignore_ce_qui_n_est_pas_un_script() {
        let d = dossier_de_test("lister");
        ecrire(&d, "b.bat", "x").unwrap();
        ecrire(&d, "A.ps1", "x").unwrap();
        fs::write(d.join("notes.txt"), "x").unwrap();
        fs::write(d.join("x & y.bat"), "x").unwrap();
        fs::create_dir_all(d.join("dossier.bat")).unwrap();
        let noms: Vec<String> = lister(&d).into_iter().map(|s| s.nom).collect();
        assert_eq!(noms, ["A.ps1", "b.bat"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn supprimer_retire_le_fichier_et_lire_dit_qu_il_manque() {
        let d = dossier_de_test("supprimer");
        ecrire(&d, "x.cmd", "x").unwrap();
        supprimer(&d, "x.cmd").unwrap();
        assert!(lire(&d, "x.cmd").is_err());
        assert!(supprimer(&d, "x.cmd").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_script_trop_gros_est_refuse_a_l_ecriture() {
        let d = dossier_de_test("gros");
        let gros = "a".repeat(MAX_OCTETS as usize + 1);
        assert!(ecrire(&d, "gros.py", &gros).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn une_reference_accepte_des_dossiers_imbriques_jusqu_a_la_limite() {
        for r in ["a.sh", "Réseau/a.sh", "Mes sauvegardes/x y.ps1", "a/b/c.sh", "a/b/c/d/e.sh"] {
            assert!(nom_valide(r).is_ok(), "{r} devrait passer");
        }
        for r in [
            "../a.sh", "/a.sh", "d/", "d/.sh", "CON/a.sh", ".d/a.sh", "d /a.sh", "d&/a.sh", "d\\x/a.sh", "d/a.exe",
            "a//b.sh", "a/../b.sh", "a/./b.sh", "a/b/c/d/e/f.sh",
        ] {
            assert!(nom_valide(r).is_err(), "{r:?} devrait être refusé");
        }
        assert_eq!(decouper("d/a.sh"), ("d", "a.sh"));
        assert_eq!(decouper("a/b/c.sh"), ("a/b", "c.sh"));
        assert_eq!(decouper("a.sh"), ("", "a.sh"));
        assert_eq!(extension_de("d/e/a.SH").as_deref(), Some("sh"));
    }

    #[test]
    fn un_dossier_se_range_dans_un_autre_et_ses_scripts_suivent() {
        let d = dossier_de_test("dossier-dans-dossier");
        creer_dossier(&d, "Linux").unwrap();
        creer_dossier(&d, "Réseau").unwrap();
        creer_dossier(&d, "Réseau/Test").unwrap();
        assert!(creer_dossier(&d, "Absent/Fils").is_err(), "le parent doit exister");
        ecrire(&d, "Réseau/Test/p.sh", "x").unwrap();
        assert_eq!(lister_dossiers(&d), ["Linux", "Réseau", "Réseau/Test"], "un dossier précède ses fils");
        assert_eq!(lister(&d)[0].dossier, "Réseau/Test");

        assert_eq!(deplacer_dossier(&d, "Réseau", "Linux").unwrap(), "Linux/Réseau");
        assert_eq!(lire(&d, "Linux/Réseau/Test/p.sh").unwrap(), "x");
        assert_eq!(lister_dossiers(&d), ["Linux", "Linux/Réseau", "Linux/Réseau/Test"]);
        // Retour à la racine.
        assert_eq!(deplacer_dossier(&d, "Linux/Réseau", "").unwrap(), "Réseau");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_dossier_n_entre_ni_dans_lui_meme_ni_dans_un_descendant_ni_sur_un_nom_pris() {
        let d = dossier_de_test("dossier-refus");
        creer_dossier(&d, "A").unwrap();
        creer_dossier(&d, "A/B").unwrap();
        creer_dossier(&d, "C").unwrap();
        creer_dossier(&d, "C/A").unwrap();
        assert!(deplacer_dossier(&d, "A", "A").is_err());
        assert!(deplacer_dossier(&d, "A", "A/B").is_err());
        assert!(deplacer_dossier(&d, "A", "C").is_err(), "C/A existe déjà");
        assert!(deplacer_dossier(&d, "A", "Absent").is_err());
        assert!(deplacer_dossier(&d, "Absent", "C").is_err());
        assert!(est_dans("A/B", "A") && !est_dans("AB", "A") && est_dans("A", "A"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn la_profondeur_est_bornee_aussi_pour_un_dossier_que_l_on_deplace() {
        let d = dossier_de_test("profondeur");
        creer_dossier(&d, "a").unwrap();
        creer_dossier(&d, "a/b").unwrap();
        creer_dossier(&d, "a/b/c").unwrap();
        creer_dossier(&d, "a/b/c/d").unwrap();
        assert!(creer_dossier(&d, "a/b/c/d/e").is_err(), "5 niveaux");
        creer_dossier(&d, "x").unwrap();
        creer_dossier(&d, "x/y").unwrap();
        // « a » pèse 4 niveaux : sous « x/y » il en prendrait 6.
        assert!(deplacer_dossier(&d, "a", "x/y").is_err());
        assert!(deplacer_dossier(&d, "x", "").is_ok(), "déjà à la racine");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn les_dossiers_se_creent_se_listent_et_ne_se_suppriment_que_vides() {
        let d = dossier_de_test("dossiers");
        creer_dossier(&d, "Réseau").unwrap();
        creer_dossier(&d, "Backup").unwrap();
        assert!(creer_dossier(&d, "Backup").is_err(), "un dossier existant ne se recrée pas");
        assert!(creer_dossier(&d, "a/b").is_err());
        assert_eq!(lister_dossiers(&d), ["Backup", "Réseau"], "vides compris, triés");
        creer(&d, "Backup/sauve.sh").unwrap();
        assert!(creer(&d, "Absent/x.sh").is_err(), "pas de dossier semé par une faute de frappe");
        assert!(supprimer_dossier(&d, "Backup").is_err(), "non vide");
        assert!(d.join("Backup").join("sauve.sh").exists());
        supprimer_dossier(&d, "Réseau").unwrap();
        assert_eq!(lister_dossiers(&d), ["Backup"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn lister_porte_le_dossier_et_la_reference() {
        let d = dossier_de_test("lister-dossiers");
        creer_dossier(&d, "Z").unwrap();
        ecrire(&d, "racine.bat", "x").unwrap();
        ecrire(&d, "Z/b.sh", "x").unwrap();
        ecrire(&d, "Z/a.sh", "x").unwrap();
        let l = lister(&d);
        let noms: Vec<&str> = l.iter().map(|s| s.nom.as_str()).collect();
        assert_eq!(noms, ["racine.bat", "Z/a.sh", "Z/b.sh"]);
        assert_eq!((l[1].dossier.as_str(), l[1].fichier.as_str()), ("Z", "a.sh"));
        assert_eq!(lire(&d, "Z/a.sh").unwrap(), "x");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn renommer_un_dossier_garde_ses_scripts_et_refuse_un_nom_pris() {
        let d = dossier_de_test("renommer");
        creer_dossier(&d, "Vieux").unwrap();
        creer_dossier(&d, "Pris").unwrap();
        ecrire(&d, "Vieux/a.sh", "x").unwrap();
        assert!(renommer_dossier(&d, "Vieux", "Pris").is_err());
        assert!(renommer_dossier(&d, "Absent", "N").is_err());
        assert!(renommer_dossier(&d, "Vieux", "a/b").is_err());
        assert!(renommer_dossier(&d, "Vieux", "..").is_err());
        assert_eq!(renommer_dossier(&d, "Vieux", "Neuf").unwrap(), "Neuf");
        assert_eq!(lire(&d, "Neuf/a.sh").unwrap(), "x");
        assert!(lire(&d, "Vieux/a.sh").is_err());
        // La casse seule change (sous Windows, « neuf » et « Neuf » sont le même chemin).
        renommer_dossier(&d, "Neuf", "NEUF").unwrap();
        assert!(lister_dossiers(&d).contains(&"NEUF".to_string()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn deplacer_range_un_script_et_refuse_d_ecraser() {
        let d = dossier_de_test("deplacer");
        creer_dossier(&d, "D").unwrap();
        ecrire(&d, "a.sh", "un").unwrap();
        assert_eq!(deplacer(&d, "a.sh", "D").unwrap(), "D/a.sh");
        assert!(!d.join("a.sh").exists());
        ecrire(&d, "a.sh", "deux").unwrap();
        assert!(deplacer(&d, "a.sh", "D").is_err(), "D/a.sh existe déjà");
        assert_eq!(lire(&d, "D/a.sh").unwrap(), "un", "rien n'est écrasé");
        assert_eq!(deplacer(&d, "D/a.sh", "").unwrap_err().contains("existe déjà"), true);
        fs::remove_file(d.join("a.sh")).unwrap();
        assert_eq!(deplacer(&d, "D/a.sh", "").unwrap(), "a.sh");
        assert!(deplacer(&d, "a.sh", "Absent").is_err());
        assert!(deplacer(&d, "a.sh", "../x").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_script_bash_est_un_type_connu() {
        assert!(nom_valide("deploie.sh").is_ok());
        assert_eq!(interpreteur_par_defaut("sh"), Some("bash"));
        assert!(modele("x.sh").starts_with("#!/usr/bin/env bash"));
        let d = dossier_de_test("sh");
        ecrire(&d, "x.sh", "echo a\r\necho b").unwrap();
        assert_eq!(fs::read(d.join("x.sh")).unwrap(), b"echo a\necho b", "un .sh reste en LF, sans BOM");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn le_chemin_suit_la_langue_de_l_interpreteur() {
        let p = PathBuf::from("C:\\Mes scripts\\a.sh");
        assert_eq!(ligne_de_lancement(&p, "bash"), "bash \"C:/Mes scripts/a.sh\"");
        assert_eq!(ligne_de_lancement(&p, "wsl bash"), "wsl bash \"/mnt/c/Mes scripts/a.sh\"");
        let b = PathBuf::from("C:\\s\\a.bat");
        assert_eq!(ligne_de_lancement(&b, "call"), "call \"C:\\s\\a.bat\"");
    }

    #[test]
    fn le_script_distant_est_un_document_ici_au_delimiteur_libre() {
        let c = corps_distant("bash -s", "echo $HOME\nls\n").unwrap();
        assert_eq!(c, "bash -s <<'NEURADESK_FIN'\necho $HOME\nls\nNEURADESK_FIN");
        // Un script qui contient déjà le délimiteur n'est pas coupé en deux.
        let c = corps_distant("bash -s", "cat <<X\nNEURADESK_FIN\nX").unwrap();
        assert!(c.ends_with("\nNEURADESK_FIN_"), "{c}");
        assert!(c.starts_with("bash -s <<'NEURADESK_FIN_'\n"));
        assert!(corps_distant("bash -s", &"a".repeat(MAX_OCTETS_DISTANT + 1)).is_err());
    }

    #[test]
    fn un_serveur_ne_lance_que_du_shell_et_du_python() {
        assert_eq!(interpreteur_distant("sh"), Some("bash -s"));
        assert_eq!(interpreteur_distant("py"), Some("python3 -"));
        for e in ["ps1", "bat", "cmd", "vbs"] {
            assert!(interpreteur_distant(e).is_none(), "{e}");
        }
        assert!(commande_distante("a.ps1").is_err());
    }

    #[test]
    fn la_ligne_de_lancement_ajoute_le_chemin_entre_guillemets() {
        let p = PathBuf::from("C:\\s\\a.py");
        assert_eq!(ligne_de_lancement(&p, "python"), "python \"C:\\s\\a.py\"");
        assert_eq!(ligne_de_lancement(&p, " py -3 "), "py -3 \"C:\\s\\a.py\"");
        for e in EXTENSIONS {
            assert!(interpreteur_par_defaut(e).is_some(), "{e} sans défaut");
            assert!(interpreteur_valide(interpreteur_par_defaut(e).unwrap()).is_ok(), "le défaut de {e} doit être valide");
        }
        assert!(interpreteur_par_defaut("exe").is_none());
    }

    #[test]
    fn un_interpreteur_qui_enchainerait_une_commande_est_refuse() {
        for t in ["", "  ", "python & del x", "a | b", "a > b", "a ^ b", "%PATH%", "pwsh\n-x", "\"pwsh.exe", "a!b"] {
            assert!(interpreteur_valide(t).is_err(), "{t:?} devrait être refusé");
        }
        for t in ["pwsh.exe -NoProfile -File", "\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -File", "py -3", "wscript"] {
            assert!(interpreteur_valide(t).is_ok(), "{t:?} devrait passer");
        }
    }

    #[test]
    fn les_choix_se_relisent_et_ignorent_le_douteux() {
        let texte = "[interpreteurs]\nps1 = \"pwsh.exe -File\"\npy = \"python & calc\"\nexe = \"x\"\nbat = 3\n";
        let choix = choix_depuis_toml(texte);
        assert_eq!(choix.len(), 1);
        assert_eq!(choix["ps1"], "pwsh.exe -File");
        let mut m = std::collections::BTreeMap::new();
        m.insert("py".to_string(), "py -3".to_string());
        assert_eq!(choix_depuis_toml(&choix_vers_toml(&m)), m);
        assert!(choix_depuis_toml("pas du toml [").is_empty());
    }

    #[test]
    fn l_empreinte_d_un_script_depend_du_texte_seul() {
        assert_eq!(empreinte("echo 1
"), empreinte("echo 1
"));
        assert_ne!(empreinte("echo 1
"), empreinte("echo 2
"));
        assert_ne!(empreinte(""), empreinte(" "));
    }
}
