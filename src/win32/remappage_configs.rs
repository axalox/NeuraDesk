//! **LES CONFIGURATIONS DE REMAPPAGE, NOMMÉES ET CHARGÉES À LA DEMANDE** (lot 1, 2026-12-04).
//!
//! Une configuration = un fichier `%APPDATA%\NeuraDesk\touches\<nom>.toml` :
//!
//! ```toml
//! nom = "Jeu"
//!
//! [[regle]]
//! de = "VerrMaj"
//! vers = "Ctrl"
//!
//! [[regle]]          # facultatif : `dans` OU `sauf` (nom de l'exécutable)
//! de = "F13"
//! vers = "Ctrl+Maj+T"
//! dans = "code.exe"
//!
//! [[regle]]          # facultatif : `repetition = "aucune"` OU `rafale = <ms>` (10 à 1000)
//! de = "X2"
//! vers = "Entrée"
//! rafale = 40
//!
//! [[regle]]          # un TEXTE (kaomoji, caractères spéciaux) écrit à l'appui, sans touche
//! de = "F13"
//! texte = "(╯°□°)╯︵ ┻━┻"   # `vers` devient facultatif
//!
//! [[regle]]          # une SÉQUENCE avec temporisations (voir `remappage_sequence`)
//! de = "F13"
//! sequence = "Ctrl+C; attendre:200; A:80; Entrée"   # `A:80` = tenue 80 ms
//! boucle = true      # facultatif : recommence tant que le bouton est tenu
//!
//! [[regle]]          # facultatif : `maintenu` = ce qu'on envoie quand on GARDE le bouton
//! de = "X1"
//! vers = "A"         # à l'appui
//! maintenu = "B"     # puis, tenu : B (répétée, ou en rafale selon `rafale`)
//! ```
//!
//! La configuration ACTIVE est retenue dans `touches_active.txt`. Les fonctions qui touchent au
//! disque prennent le DOSSIER en argument (les tests utilisent un dossier temporaire) ; les
//! enveloppes `*_ici` visent le vrai dossier.
//!
//! ⛔ **L'ANALYSE EST TOLÉRANTE** : une règle mal formée est écartée et COMPTÉE, jamais fatale —
//! un fichier abîmé ne doit pas empêcher de charger les autres règles, ni de lire les autres
//! configurations. ⛔ **Le nom d'un fichier ne vient jamais d'un nom saisi tel quel** : `ficher`
//! réduit le nom à des caractères sûrs (pas de chemin, pas de `..`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::win32::remappage_sequence::{ecrire_sequence, lire_sequence};
use crate::win32::remappage_touches::{
    ecrire_combinaison, lire_combinaison, DoubleRole, Portee, Regle, Repetition, Touche, DOUBLE_DELAI_DEFAUT_MS,
};

/// Le fichier de la configuration active (dans le dossier de configuration, pas dans `touches\`).
const FICHIER_ACTIVE: &str = "touches_active.txt";
/// Les configurations ACTIVES EN PLUS de la principale, une référence par ligne.
const FICHIER_EN_PLUS: &str = "touches_en_plus.txt";
/// Garde-fou : une configuration qui dépasse ces bornes n'est pas une configuration à la main.
const REGLES_MAX: usize = 500;
const OCTETS_MAX: usize = 256 * 1024;
const NOM_MAX: usize = 40;

/// Une configuration lue : son nom, ses règles valides, et ce qu'on a écarté (avec la raison).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Configuration {
    /// Le nom d'AFFICHAGE (celui du fichier, `nom = …`).
    pub nom: String,
    /// Le dossier où elle vit sous `touches\` (`""` : à la racine ; `Jeux/FPS`). N'est PAS
    /// dans le fichier : c'est son EMPLACEMENT qui le dit.
    pub dossier: String,
    pub regles: Vec<Regle>,
    pub ecartees: Vec<String>,
}

/// Le nom réduit à un nom de fichier sûr : lettres, chiffres, `-` et `_` ; le reste devient `-`.
/// `None` si rien d'utilisable ne reste. PUR.
pub fn ficher(nom: &str) -> Option<String> {
    let sur: String = nom
        .trim()
        .chars()
        .take(NOM_MAX)
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '-' })
        .collect();
    let sur = sur.trim_matches('-').to_string();
    (!sur.is_empty()).then_some(sur)
}

/// Combien de dossiers l'un dans l'autre sous `touches\`.
pub const PROFONDEUR_MAX: usize = 4;

/// **LA RÉFÉRENCE SÛRE** (`Jeux/FPS/Minecraft`) : chaque segment réduit par `ficher`, jamais vide, au
/// plus `PROFONDEUR_MAX` dossiers + le fichier. `None` sinon. PUR. ⛔ C'est la SEULE porte par où un
/// texte venu de la page devient un chemin : `..`, `C:` et `\` y sont réduits à `-` puis retirés.
pub fn sure(reference: &str) -> Option<String> {
    let segments: Vec<&str> = reference.split('/').collect();
    if segments.len() > PROFONDEUR_MAX + 1 {
        return None;
    }
    let sures: Option<Vec<String>> = segments.iter().map(|s| ficher(s)).collect();
    sures.map(|v| v.join("/"))
}

/// Sépare une référence en (dossier, dernier nom). PUR.
pub fn decouper(reference: &str) -> (&str, &str) {
    reference.rsplit_once('/').unwrap_or(("", reference))
}

fn joindre(dossier: &str, nom: &str) -> String {
    if dossier.is_empty() { nom.to_string() } else { format!("{dossier}/{nom}") }
}

fn profondeur(chemin: &str) -> usize {
    if chemin.is_empty() { 0 } else { chemin.split('/').count() }
}

/// `chemin` est-il `ancetre` lui-même, ou dedans ? PUR.
pub fn est_dans(chemin: &str, ancetre: &str) -> bool {
    chemin == ancetre || chemin.strip_prefix(ancetre).is_some_and(|r| r.starts_with('/'))
}

impl Configuration {
    /// Sa RÉFÉRENCE : dossier + nom de fichier réduit. C'est ce que la page, le fichier de la
    /// configuration active et les raccourcis se passent.
    pub fn reference(&self) -> String {
        joindre(&self.dossier, &ficher(&self.nom).unwrap_or_default())
    }
}

/// Lit le texte d'une configuration. `defaut` sert de nom si le fichier n'en porte pas. PUR.
pub fn analyser(texte: &str, defaut: &str) -> Result<Configuration, String> {
    if texte.len() > OCTETS_MAX {
        return Err("le fichier est trop gros pour une configuration de touches".to_string());
    }
    let table: toml::Table = texte.parse().map_err(|e| format!("fichier illisible : {e}"))?;
    let nom = table.get("nom").and_then(|v| v.as_str()).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(defaut);
    let mut config = Configuration { nom: nom.chars().take(NOM_MAX).collect(), ..Default::default() };
    let lignes = table.get("regle").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for (i, ligne) in lignes.iter().enumerate() {
        if config.regles.len() >= REGLES_MAX {
            config.ecartees.push(format!("règle {} : au-delà de {REGLES_MAX} règles", i + 1));
            continue;
        }
        match lire_regle(ligne) {
            Ok(r) if config.regles.iter().any(|x| x.de == r.de && x.portee == r.portee && x.couche == r.couche) => {
                config.ecartees.push(format!("règle {} : « {} » a déjà une règle ici", i + 1, r.de.nom()));
            }
            Ok(r) => config.regles.push(r),
            Err(raison) => config.ecartees.push(format!("règle {} : {raison}", i + 1)),
        }
    }
    Ok(config)
}

fn lire_regle(v: &toml::Value) -> Result<Regle, String> {
    let champ = |cle: &str| v.get(cle).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
    let de_texte = champ("de").ok_or("« de » manque")?;
    let texte = match v.get("texte") {
        Some(x) => x.as_str().ok_or("« texte » doit être une chaîne")?.to_string(),
        None => String::new(),
    };
    let sequence = match champ("sequence") {
        Some(t) => lire_sequence(t).map_err(|e| format!("séquence : {e}"))?,
        None => Vec::new(),
    };
    let boucle = match v.get("boucle") {
        Some(x) => x.as_bool().ok_or("« boucle » doit valoir true ou false")?,
        None => false,
    };
    // `tenu = ""` est permis (tenir n'envoie rien, la couche agit) : on teste la PRÉSENCE de la clé.
    let double = match v.get("tenu").and_then(|x| x.as_str()).map(str::trim) {
        Some(t) => {
            let tenu = if t.is_empty() { Vec::new() } else { lire_combinaison(t).ok_or_else(|| format!("tenu inconnu « {t} »"))? };
            let delai_ms = match v.get("delai") {
                Some(x) => x
                    .as_integer()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("« delai » doit être un nombre de millisecondes")?,
                None => DOUBLE_DELAI_DEFAUT_MS,
            };
            let interruption = match v.get("interruption") {
                Some(x) => x.as_bool().ok_or("« interruption » doit valoir true ou false")?,
                None => true,
            };
            Some(DoubleRole { tenu, delai_ms, interruption })
        }
        None => None,
    };
    if champ("vers").is_none() && texte.is_empty() && sequence.is_empty() && double.is_none() {
        return Err("« vers » (ou « texte », ou « sequence ») manque".to_string());
    }
    let de = Touche::depuis_nom(de_texte).ok_or_else(|| format!("touche inconnue « {de_texte} »"))?;
    let vers = match champ("vers") {
        Some(t) => lire_combinaison(t).ok_or_else(|| format!("cible inconnue « {t} »"))?,
        None => Vec::new(),
    };
    if vers == [de] {
        return Err(format!("« {de_texte} » vers elle-même ne fait rien"));
    }
    let bascule = match v.get("bascule") {
        Some(x) => x.as_bool().ok_or("« bascule » doit valoir true ou false")?,
        None => false,
    };
    let couche = match champ("couche") {
        Some(t) => Some(Touche::depuis_nom(t).ok_or_else(|| format!("couche inconnue « {t} »"))?),
        None => None,
    };
    let portee = Portee::lire(champ("dans"), champ("sauf"))?;
    let repetition = match (champ("repetition"), v.get("rafale")) {
        (_, Some(ms)) => {
            let ms = ms.as_integer().ok_or("« rafale » doit être un nombre de millisecondes")?;
            if champ("repetition").is_some_and(|r| !r.eq_ignore_ascii_case("rafale")) {
                return Err("« repetition » et « rafale » ensemble n'ont pas de sens".to_string());
            }
            Repetition::lire(&format!("rafale:{ms}"))?
        }
        (Some(r), None) => Repetition::lire(r)?,
        (None, None) => Repetition::default(),
    };
    let maintenu = match champ("maintenu") {
        Some(texte) => lire_combinaison(texte).ok_or_else(|| format!("maintenu inconnu « {texte} »"))?,
        None => Vec::new(),
    };
    let regle = Regle { de, vers, portee, repetition, maintenu, texte, sequence, boucle, double, couche, bascule };
    regle.verifier()?;
    Ok(regle)
}

/// Écrit une configuration. ⚠️ À la main, pas par `toml::to_string` : le tableau de tables serait
/// réécrit en forme imbriquée, et on veut le même texte qu'un humain écrirait. PUR.
pub fn serialiser(config: &Configuration) -> String {
    let mut s = format!("nom = {}\n", toml::Value::String(config.nom.clone()));
    for r in &config.regles {
        s.push_str(&format!("\n[[regle]]\nde = {}\n", toml::Value::String(r.de.nom())));
        if !r.vers.is_empty() {
            s.push_str(&format!("vers = {}\n", toml::Value::String(ecrire_combinaison(&r.vers))));
        }
        if !r.texte.is_empty() {
            s.push_str(&format!("texte = {}\n", toml::Value::String(r.texte.clone())));
        }
        if !r.sequence.is_empty() {
            s.push_str(&format!("sequence = {}\n", toml::Value::String(ecrire_sequence(&r.sequence))));
            if r.boucle {
                s.push_str("boucle = true\n");
            }
        }
        if r.bascule {
            s.push_str("bascule = true\n");
        }
        if let Some(c) = r.couche {
            s.push_str(&format!("couche = {}\n", toml::Value::String(c.nom())));
        }
        if let Some(d) = &r.double {
            s.push_str(&format!("tenu = {}
", toml::Value::String(ecrire_combinaison(&d.tenu))));
            s.push_str(&format!("delai = {}
", d.delai_ms));
            if !d.interruption {
                s.push_str("interruption = false
");
            }
        }
        if !r.maintenu.is_empty() {
            s.push_str(&format!("maintenu = {}\n", toml::Value::String(ecrire_combinaison(&r.maintenu))));
        }
        match r.repetition {
            Repetition::Maintien => {}
            Repetition::Aucune => s.push_str("repetition = \"aucune\"\n"),
            Repetition::Rafale(ms) => s.push_str(&format!("rafale = {ms}\n")),
        }
        match &r.portee {
            Portee::Partout => {}
            Portee::Dans(p) => s.push_str(&format!("dans = {}\n", toml::Value::String(p.clone()))),
            Portee::Sauf(p) => s.push_str(&format!("sauf = {}\n", toml::Value::String(p.clone()))),
        }
    }
    s
}

pub fn chemin(dossier: &Path, reference: &str) -> Option<PathBuf> {
    Some(dossier.join(format!("{}.toml", sure(reference)?)))
}

/// Les configurations (RÉFÉRENCES) : celles de la racine, puis celles de chaque dossier dans
/// l'ordre de `lister_dossiers`. Un fichier illisible est listé sous son nom de fichier plutôt que
/// d'être caché.
pub fn lister(racine: &Path) -> Vec<String> {
    let mut refs = fichiers_de(racine, "");
    for d in lister_dossiers(racine) {
        refs.extend(fichiers_de(&racine.join(&d), &d));
    }
    refs
}

fn fichiers_de(chemin: &Path, dossier: &str) -> Vec<String> {
    let Ok(entrees) = fs::read_dir(chemin) else { return Vec::new() };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.is_file() && p.extension().is_some_and(|x| x == "toml")).then(|| p.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    noms.sort();
    noms.into_iter().map(|n| joindre(dossier, &n)).collect()
}

/// **TOUS LES DOSSIERS** (`Jeux`, `Jeux/FPS`…), VIDES COMPRIS, le père avant ses fils. Seuls les
/// noms que `ficher` laisserait tels quels : un dossier au nom exotique, déposé à la main, n'est
/// pas listé (la page ne pourrait pas le désigner).
pub fn lister_dossiers(racine: &Path) -> Vec<String> {
    let mut sortie = Vec::new();
    descendre(racine, "", &mut sortie);
    sortie
}

fn descendre(racine: &Path, dossier: &str, sortie: &mut Vec<String>) {
    if profondeur(dossier) >= PROFONDEUR_MAX {
        return;
    }
    let Ok(entrees) = fs::read_dir(racine.join(dossier)) else { return };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| ficher(n).as_deref() == Some(n.as_str()))
        .collect();
    noms.sort_by_key(|n| n.to_lowercase());
    for nom in noms {
        let chemin = joindre(dossier, &nom);
        sortie.push(chemin.clone());
        descendre(racine, &chemin, sortie);
    }
}

pub fn charger(dossier: &Path, reference: &str) -> Result<Configuration, String> {
    let p = chemin(dossier, reference).ok_or("nom de configuration invalide")?;
    let texte = fs::read_to_string(&p).map_err(|e| format!("lecture de « {reference} » : {e}"))?;
    let sure_ref = sure(reference).unwrap_or_default();
    let (parent, feuille) = decouper(&sure_ref);
    let mut config = analyser(&texte, feuille)?;
    config.dossier = parent.to_string();
    Ok(config)
}

/// Enregistre (écriture atomique). ⛔ Le fichier prend le nom RÉDUIT : deux noms qui se réduisent
/// pareil désignent la même configuration. Le dossier doit EXISTER déjà : une faute de frappe ne
/// sème pas un dossier de plus.
pub fn enregistrer(dossier: &Path, config: &Configuration) -> Result<(), String> {
    let p = chemin(dossier, &config.reference()).ok_or("nom de configuration invalide")?;
    if config.regles.len() > REGLES_MAX {
        return Err(format!("plus de {REGLES_MAX} règles"));
    }
    if !config.dossier.is_empty() && !p.parent().is_some_and(Path::is_dir) {
        return Err(format!("le dossier « {} » n'existe pas", config.dossier));
    }
    if crate::config::write_atomique(&p, serialiser(config)) {
        Ok(())
    } else {
        Err(format!("écriture de « {} » impossible", config.nom))
    }
}

/// Le TEXTE d'une configuration, tel qu'il est sur le disque (fins de ligne ramenées à LF) : la synchro avec le serveur
/// compare et transporte des textes, pas des structures.
pub fn lire_brut(dossier: &Path, reference: &str) -> Result<String, String> {
    let p = chemin(dossier, reference).ok_or("nom de configuration invalide")?;
    let texte = fs::read_to_string(&p).map_err(|e| format!("lecture de « {reference} » : {e}"))?;
    Ok(texte.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

/// Les configurations reçues du serveur et pas encore validées (voir `recus`), noms revalidés.
pub fn recus(racine: &Path) -> Vec<String> {
    crate::win32::recus::lister(racine, Some("toml")).into_iter().filter(|r| chemin(racine, r).is_some()).collect()
}

pub fn lire_recu(racine: &Path, reference: &str) -> Option<String> {
    chemin(racine, reference)?;
    crate::win32::recus::lire(racine, reference, Some("toml"))
}

/// Valide : la version en attente devient la configuration vivante. `attendu` : l'empreinte du texte que la personne a
/// LU (`scripts::empreinte`) ; autre texte entre-temps = refus. L'ancienne version est gardée dans `.conflits\`.
pub fn valider_recu(racine: &Path, reference: &str, attendu: u64) -> Result<(), String> {
    chemin(racine, reference).ok_or("nom de configuration invalide")?;
    let texte = lire_recu(racine, reference).ok_or_else(|| format!("« {reference} » n'a rien en attente"))?;
    if crate::win32::scripts::empreinte(&texte) != attendu {
        return Err(format!("« {reference} » a changé depuis que vous l'avez ouvert : rouvrez-la pour lire la nouvelle version"));
    }
    if let Ok(ancien) = lire_brut(racine, reference) {
        crate::win32::recus::garder(racine, reference, &ancien, crate::win32::agenda_partage::maintenant_ms());
    }
    if let Some(parent) = chemin(racine, reference).as_deref().and_then(Path::parent) {
        fs::create_dir_all(parent).map_err(|e| format!("« {reference} » : {e}"))?;
    }
    ecrire_brut(racine, reference, &texte)?;
    crate::win32::recus::supprimer(racine, reference, Some("toml"));
    Ok(())
}

pub fn refuser_recu(racine: &Path, reference: &str) {
    if chemin(racine, reference).is_some() {
        crate::win32::recus::supprimer(racine, reference, Some("toml"));
    }
}

/// Taille maximale d'un texte de configuration reçu du serveur.
pub const TEXTE_MAX_OCTETS: usize = 200_000;

/// Écrit le texte REÇU d'une configuration, tel quel (jamais réécrit par `serialiser` : deux PC ne doivent pas se renvoyer
/// chacun leur mise en forme). ⛔ Le texte doit se lire (`analyser`) ET le dossier exister.
pub fn ecrire_brut(racine: &Path, reference: &str, texte: &str) -> Result<(), String> {
    let p = chemin(racine, reference).ok_or("nom de configuration invalide")?;
    if texte.len() > TEXTE_MAX_OCTETS {
        return Err("configuration trop grosse".into());
    }
    analyser(texte, decouper(reference).1)?;
    if !p.parent().is_some_and(Path::is_dir) {
        if p.parent() == Some(racine) {
            fs::create_dir_all(racine).map_err(|e| format!("dossier des configurations : {e}"))?;
        } else {
            return Err(format!("le dossier de « {reference} » n'existe pas"));
        }
    }
    if crate::config::write_atomique(&p, texte.to_string()) {
        Ok(())
    } else {
        Err(format!("écriture de « {reference} » impossible"))
    }
}

pub fn supprimer(dossier: &Path, reference: &str) -> Result<(), String> {
    let p = chemin(dossier, reference).ok_or("nom de configuration invalide")?;
    fs::remove_file(&p).map_err(|e| format!("suppression de « {reference} » : {e}"))
}

/// Copie une configuration sous une autre RÉFÉRENCE. Refuse d'écraser.
pub fn dupliquer(dossier: &Path, depuis: &str, vers: &str) -> Result<(), String> {
    let cible = chemin(dossier, vers).ok_or("nom de configuration invalide")?;
    if cible.exists() {
        return Err(format!("« {vers} » existe déjà"));
    }
    let mut config = charger(dossier, depuis)?;
    let (parent, feuille) = decouper(vers.trim());
    config.nom = feuille.trim().chars().take(NOM_MAX).collect();
    config.dossier = sure(parent).filter(|_| !parent.is_empty()).unwrap_or_default();
    enregistrer(dossier, &config)
}

/// Renomme : copie puis supprime l'ancienne (jamais l'inverse, pour ne rien perdre en cas d'échec).
pub fn renommer(dossier: &Path, depuis: &str, vers: &str) -> Result<(), String> {
    if sure(depuis) == sure(vers) {
        return Err("le nouveau nom désigne la même configuration".to_string());
    }
    dupliquer(dossier, depuis, vers)?;
    supprimer(dossier, depuis)
}

/// Range une configuration dans un dossier (`""` : la racine). Rend la NOUVELLE référence.
pub fn deplacer(racine: &Path, reference: &str, vers: &str) -> Result<String, String> {
    let source = chemin(racine, reference).ok_or("nom de configuration invalide")?;
    if !source.is_file() {
        return Err(format!("« {reference} » n'existe pas"));
    }
    let vers = dossier_sur(vers)?;
    if !vers.is_empty() && !racine.join(&vers).is_dir() {
        return Err(format!("le dossier « {vers} » n'existe pas"));
    }
    let nouvelle = joindre(&vers, decouper(&sure(reference).unwrap_or_default()).1);
    let cible = chemin(racine, &nouvelle).ok_or("nom de configuration invalide")?;
    if cible == source {
        return Ok(nouvelle);
    }
    if cible.exists() {
        return Err(format!("« {nouvelle} » existe déjà"));
    }
    fs::rename(&source, &cible).map_err(|e| format!("« {reference} » n'a pas pu être déplacé : {e}"))?;
    Ok(nouvelle)
}

/// Un chemin de dossier réduit (`""` reste la racine).
fn dossier_sur(chemin: &str) -> Result<String, String> {
    if chemin.is_empty() {
        return Ok(String::new());
    }
    let s = sure(chemin).ok_or("nom de dossier invalide")?;
    if profondeur(&s) > PROFONDEUR_MAX {
        return Err(format!("{PROFONDEUR_MAX} niveaux de dossiers au plus"));
    }
    Ok(s)
}

/// Crée UN dossier (`parent/nom`) ; le parent doit exister déjà. Rend le chemin réduit.
pub fn creer_dossier(racine: &Path, chemin: &str) -> Result<String, String> {
    let s = dossier_sur(chemin)?;
    if s.is_empty() {
        return Err("donnez un nom au dossier".into());
    }
    let parent = decouper(&s).0;
    if !parent.is_empty() && !racine.join(parent).is_dir() {
        return Err(format!("le dossier « {parent} » n'existe pas"));
    }
    if racine.join(&s).exists() {
        return Err(format!("« {s} » existe déjà"));
    }
    fs::create_dir_all(racine).map_err(|e| format!("le dossier n'a pas pu être créé : {e}"))?;
    fs::create_dir(racine.join(&s)).map_err(|e| format!("le dossier n'a pas pu être créé : {e}"))?;
    Ok(s)
}

/// **UN DOSSIER NON VIDE NE SE SUPPRIME PAS** : des configurations perdues d'un clic ne se retrouvent
/// pas. On les déplace d'abord.
pub fn supprimer_dossier(racine: &Path, chemin: &str) -> Result<(), String> {
    let s = dossier_sur(chemin)?;
    if s.is_empty() {
        return Err("donnez un nom au dossier".into());
    }
    fs::remove_dir(racine.join(&s)).map_err(|_| format!("« {s} » n'est pas vide : déplacez son contenu d'abord"))
}

/// Renomme un dossier SUR PLACE (`nouveau` est un nom, pas un chemin). Rend le NOUVEAU chemin.
pub fn renommer_dossier(racine: &Path, ancien: &str, nouveau: &str) -> Result<String, String> {
    let ancien = dossier_sur(ancien)?;
    let leaf = ficher(nouveau).ok_or("nom de dossier invalide")?;
    if ancien.is_empty() || !racine.join(&ancien).is_dir() {
        return Err(format!("le dossier « {ancien} » n'existe pas"));
    }
    let (parent, actuel) = decouper(&ancien);
    let chemin = joindre(parent, &leaf);
    if actuel == leaf {
        return Ok(chemin);
    }
    if racine.join(&chemin).exists() && !actuel.eq_ignore_ascii_case(&leaf) {
        return Err(format!("« {chemin} » existe déjà"));
    }
    fs::rename(racine.join(&ancien), racine.join(&chemin)).map_err(|e| format!("« {ancien} » n'a pas pu être renommé : {e}"))?;
    Ok(chemin)
}

/// **RANGE UN DOSSIER DANS UN AUTRE** (`vers` : `""` pour la racine). Rend le NOUVEAU chemin.
/// ⛔ Un dossier n'entre ni dans lui-même ni dans un de ses descendants, ni au-delà de
/// `PROFONDEUR_MAX` niveaux avec tout son contenu.
pub fn deplacer_dossier(racine: &Path, dossier: &str, vers: &str) -> Result<String, String> {
    let dossier = dossier_sur(dossier)?;
    let vers = dossier_sur(vers)?;
    if dossier.is_empty() || !racine.join(&dossier).is_dir() {
        return Err(format!("le dossier « {dossier} » n'existe pas"));
    }
    if !vers.is_empty() && !racine.join(&vers).is_dir() {
        return Err(format!("le dossier « {vers} » n'existe pas"));
    }
    if est_dans(&vers, &dossier) {
        return Err("un dossier ne peut pas entrer dans lui-même".into());
    }
    let nouveau = joindre(&vers, decouper(&dossier).1);
    if nouveau == dossier {
        return Ok(nouveau);
    }
    if racine.join(&nouveau).exists() {
        return Err(format!("« {nouveau} » existe déjà"));
    }
    let hauteur = lister_dossiers(racine)
        .iter()
        .filter(|d| est_dans(d, &dossier))
        .map(|d| profondeur(d) - profondeur(&dossier))
        .max()
        .unwrap_or(0);
    if profondeur(&vers) + 1 + hauteur > PROFONDEUR_MAX {
        return Err(format!("{PROFONDEUR_MAX} niveaux de dossiers au plus"));
    }
    fs::rename(racine.join(&dossier), racine.join(&nouveau)).map_err(|e| format!("« {dossier} » n'a pas pu être déplacé : {e}"))?;
    Ok(nouveau)
}

// ─── Le vrai dossier ─────────────────────────────────────────────────────────

/// `%APPDATA%\NeuraDesk\touches\`.
pub fn dossier_ici() -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("touches"))
}

/// La RÉFÉRENCE de la configuration active, s'il y en a une ET qu'elle existe encore. Un fichier
/// d'avant les dossiers porte un NOM d'affichage (« Jeu rapide ») : il est ramené à la référence du
/// fichier (« Jeu-rapide »).
pub fn active_ici() -> Option<String> {
    let nom = crate::config::config_path(FICHIER_ACTIVE).and_then(|p| fs::read_to_string(p).ok())?;
    let voulue = sure(nom.trim())?;
    lister(&dossier_ici()?).into_iter().find(|n| *n == voulue)
}

pub fn choisir_active_ici(nom: &str) {
    crate::config::write_config(FICHIER_ACTIVE, nom.trim().to_string());
}

/// Les références des configurations actives EN PLUS de la principale, celles qui existent encore
/// (une supprimée disparaît d'elle-même). Sans doublon, sans la principale. Ordre = ordre du fichier :
/// c'est aussi l'ordre de PRIORITÉ (voir `fusionner`).
pub fn en_plus_ici() -> Vec<String> {
    let Some(texte) = crate::config::config_path(FICHIER_EN_PLUS).and_then(|p| fs::read_to_string(p).ok()) else { return Vec::new() };
    let Some(racine) = dossier_ici() else { return Vec::new() };
    let existantes = lister(&racine);
    let principale = active_ici();
    let mut sortie: Vec<String> = Vec::new();
    for ligne in texte.lines() {
        let Some(r) = sure(ligne.trim()) else { continue };
        if existantes.contains(&r) && principale.as_deref() != Some(r.as_str()) && !sortie.contains(&r) {
            sortie.push(r);
        }
    }
    sortie
}

pub fn choisir_en_plus_ici(liste: &[String]) {
    crate::config::write_config(FICHIER_EN_PLUS, liste.join("\n"));
}

/// Ajoute `reference` à la liste (ou l'en retire si elle y est). PUR : rend la nouvelle liste.
pub fn basculer_en_plus(liste: &[String], reference: &str) -> Vec<String> {
    if liste.iter().any(|r| r == reference) {
        liste.iter().filter(|r| *r != reference).cloned().collect()
    } else {
        liste.iter().cloned().chain(std::iter::once(reference.to_string())).collect()
    }
}

/// La liste après qu'une configuration ou un dossier est passé de `ancien` à `nouveau`. PUR.
pub fn suivre_en_plus(liste: &[String], ancien: &str, nouveau: &str) -> Vec<String> {
    liste.iter().map(|r| if est_dans(r, ancien) { format!("{nouveau}{}", &r[ancien.len()..]) } else { r.clone() }).collect()
}

/// **LES RÈGLES DE PLUSIEURS CONFIGURATIONS, EN UNE LISTE.** La principale d'abord, puis chaque
/// autre dans l'ordre. Une règle qui vise la même touche, la même portée et la même couche qu'une
/// règle DÉJÀ retenue est écartée : la première gagne, et le moteur ne voit jamais deux règles
/// concurrentes. PUR.
pub fn fusionner(principale: &[Regle], autres: &[Vec<Regle>]) -> Vec<Regle> {
    let mut sortie: Vec<Regle> = principale.to_vec();
    for regles in autres {
        for r in regles {
            if !sortie.iter().any(|x| x.de == r.de && x.portee == r.portee && x.couche == r.couche) {
                sortie.push(r.clone());
            }
        }
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::remappage_touches::lire_combinaison;

    fn regle(de: &str, vers: &str) -> Regle {
        Regle::partout(Touche::depuis_nom(de).unwrap(), lire_combinaison(vers).unwrap())
    }

    /// Un double rôle dont la touche tenue est vide (couche seule) fait l'aller-retour.
    #[test]
    fn un_double_role_sans_touche_tenue_fait_l_aller_retour() {
        let mut r = regle("VerrMaj", "Échap");
        r.double = Some(DoubleRole { tenu: Vec::new(), delai_ms: 200, interruption: true });
        let config = Configuration { nom: "T".to_string(), regles: vec![r], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("tenu = \"\""), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, config.regles);
    }

    /// Une bascule fait l'aller-retour du fichier ; combinée à un double rôle, la règle est écartée.
    #[test]
    fn une_bascule_fait_l_aller_retour_du_fichier() {
        let mut r = regle("X1", "W");
        r.bascule = true;
        let config = Configuration { nom: "T".to_string(), regles: vec![r], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("bascule = true"), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, config.regles);
        let melange = format!("{texte}tenu = \"Ctrl\"\n");
        assert_eq!(analyser(&melange, "T").unwrap().ecartees.len(), 1);
    }

    /// Une couche fait l'aller-retour du fichier ; deux règles de même source dans deux couches cohabitent.
    #[test]
    fn une_couche_fait_l_aller_retour_du_fichier() {
        let mut a = regle("H", "B");
        a.couche = Touche::depuis_nom("VerrMaj");
        let mut b = regle("H", "C");
        b.couche = Touche::depuis_nom("F13");
        let config = Configuration { nom: "T".to_string(), regles: vec![a, b, regle("H", "A")], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("couche = \"VerrMaj\""), "{texte}");
        let relue = analyser(&texte, "T").unwrap();
        assert_eq!(relue.regles, config.regles);
        assert!(relue.ecartees.is_empty(), "{:?}", relue.ecartees);
        assert!(analyser(&texte.replace("VerrMaj", "Ctrl"), "T").unwrap().ecartees.len() == 1, "un modificateur est refusé");
    }

    /// Un double rôle fait l'aller-retour du fichier ; un délai hors bornes écarte la règle.
    #[test]
    fn un_double_role_fait_l_aller_retour_du_fichier() {
        let mut r = regle("VerrMaj", "Échap");
        r.double = Some(DoubleRole { tenu: lire_combinaison("Ctrl").unwrap(), delai_ms: 250, interruption: false });
        let config = Configuration { nom: "Test".to_string(), regles: vec![r.clone()], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("tenu = ") && texte.contains("delai = 250") && texte.contains("interruption = false"), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, vec![r]);
        let trop_court = texte.replace("delai = 250", "delai = 5");
        let relue = analyser(&trop_court, "T").unwrap();
        assert!(relue.regles.is_empty() && relue.ecartees.len() == 1, "{:?}", relue.ecartees);
        let d_office = analyser("nom = \"T\"\n[[regle]]\nde = \"VerrMaj\"\ntenu = \"Ctrl\"\n", "T").unwrap();
        let double = d_office.regles[0].double.clone().unwrap();
        assert_eq!((double.delai_ms, double.interruption), (200, true), "valeurs par défaut");
    }

    #[test]
    fn un_texte_s_ecrit_et_se_relit_avec_ses_caracteres_speciaux() {
        let mut c = Configuration { nom: "T".into(), ..Default::default() };
        for (de, texte) in [("F13", "¯\\_(ツ)_/¯"), ("F14", "  (╯°□°)╯︵ ┻━┻ \"guillemets\" 😀")] {
            c.regles.push(Regle { vers: Vec::new(), texte: texte.to_string(), ..regle(de, "A") });
        }
        c.regles.push(Regle { texte: "ok".into(), ..regle("F15", "Ctrl+V") });
        let relue = analyser(&serialiser(&c), "T").unwrap();
        assert_eq!(relue.regles, c.regles, "{}", serialiser(&c));
        assert!(relue.ecartees.is_empty());
        let mauvais = "[[regle]]\nde = \"F13\"\n\n[[regle]]\nde = \"F14\"\ntexte = \"a\\nb\"\n\n[[regle]]\nde = \"F15\"\ntexte = 3\n";
        let c = analyser(mauvais, "T").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 3, "{:?}", c.ecartees);
    }

    #[test]
    fn une_sequence_s_ecrit_et_se_relit_et_une_etape_illisible_ecarte_la_regle() {
        let mut c = Configuration { nom: "S".into(), ..Default::default() };
        c.regles.push(Regle { vers: Vec::new(), sequence: lire_sequence("Ctrl+C; attendre:200; A:80").unwrap(), boucle: true, ..regle("F13", "A") });
        c.regles.push(Regle { vers: Vec::new(), sequence: lire_sequence("B").unwrap(), ..regle("F14", "A") });
        let texte = serialiser(&c);
        assert!(texte.contains("boucle = true") && texte.contains("A:80"), "{texte}");
        assert_eq!(analyser(&texte, "S").unwrap().regles, c.regles);
        let mauvais = "[[regle]]\nde = \"F13\"\nsequence = \"A; Inconnue\"\n\n[[regle]]\nde = \"F14\"\nsequence = \"A:0\"\n\n[[regle]]\nde = \"F15\"\nvers = \"B\"\nsequence = \"A\"\n\n[[regle]]\nde = \"F16\"\nvers = \"B\"\nboucle = true\n";
        let c = analyser(mauvais, "S").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 4, "{:?}", c.ecartees);
    }

    #[test]
    fn le_maintien_s_ecrit_et_se_relit_et_un_nom_inconnu_ecarte_la_regle() {
        let mut c = Configuration { nom: "M".into(), ..Default::default() };
        c.regles.push(Regle { maintenu: lire_combinaison("Ctrl+V").unwrap(), repetition: Repetition::Rafale(40), ..regle("X1", "A") });
        c.regles.push(regle("X2", "Tab"));
        let texte = serialiser(&c);
        assert!(texte.contains("maintenu = ") && texte.contains("Ctrl+V"), "{texte}");
        assert_eq!(analyser(&texte, "M").unwrap().regles, c.regles);
        let mauvais = "[[regle]]\nde = \"A\"\nvers = \"B\"\nmaintenu = \"Ctrl+Inconnue\"\n";
        let c = analyser(mauvais, "M").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 1);
    }

    #[test]
    fn la_repetition_s_ecrit_et_se_relit_et_une_valeur_folle_ecarte_la_regle() {
        let mut c = Configuration { nom: "R".into(), ..Default::default() };
        c.regles.push(Regle { repetition: Repetition::Rafale(40), ..regle("X2", "Entrée") });
        c.regles.push(Regle { repetition: Repetition::Aucune, ..regle("X1", "Tab") });
        c.regles.push(regle("F13", "Ctrl"));
        let texte = serialiser(&c);
        assert!(texte.contains("rafale = 40") && texte.contains("repetition = \"aucune\""));
        assert_eq!(analyser(&texte, "R").unwrap().regles, c.regles);
        for mauvais in ["rafale = 5", "rafale = 100000", "rafale = \"vite\"", "repetition = \"turbo\"", "repetition = \"aucune\"\nrafale = 40"] {
            let t = format!("[[regle]]\nde = \"A\"\nvers = \"B\"\n{mauvais}\n");
            let c = analyser(&t, "R").unwrap();
            assert!(c.regles.is_empty() && c.ecartees.len() == 1, "{mauvais}");
        }
    }

    #[test]
    fn la_portee_s_ecrit_et_se_relit_et_une_portee_invalide_ecarte_la_regle() {
        let mut c = Configuration { nom: "P".into(), ..Default::default() };
        c.regles.push(regle("F13", "Ctrl"));
        c.regles.push(Regle { portee: Portee::Dans("code.exe".into()), ..regle("F13", "Alt") });
        c.regles.push(Regle { portee: Portee::Sauf("jeu.exe".into()), ..regle("F14", "Maj") });
        let relu = analyser(&serialiser(&c), "P").unwrap();
        assert_eq!(relu.regles, c.regles, "même touche, portées différentes : trois règles");
        assert!(relu.ecartees.is_empty());
        let texte = "[[regle]]\nde = \"A\"\nvers = \"B\"\ndans = \"x.exe\"\nsauf = \"y.exe\"\n\n[[regle]]\nde = \"A\"\nvers = \"B\"\ndans = \"a:b\"\n";
        let c = analyser(texte, "P").unwrap();
        assert!(c.regles.is_empty());
        assert_eq!(c.ecartees.len(), 2);
    }

    /// Un dossier temporaire PROPRE À CE TEST (les tests tournent en parallèle).
    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neuradesk-touches-test-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn un_nom_ne_devient_jamais_un_chemin() {
        for dangereux in ["..\\..\\Windows\\x", "../a", "C:\\a", "a/b", "  ", "...", "\\"] {
            let f = ficher(dangereux);
            assert!(f.as_deref().is_none_or(|n| !n.contains(['/', '\\', ':', '.'])), "{dangereux:?} → {f:?}");
        }
        assert_eq!(ficher("Jeu rapide").as_deref(), Some("Jeu-rapide"));
        assert_eq!(ficher("Écriture_2").as_deref(), Some("Écriture_2"));
        assert_eq!(ficher("").as_deref(), None);
    }

    #[test]
    fn une_configuration_s_ecrit_et_se_relit_a_l_identique() {
        let c = Configuration {
            nom: "Mon \"jeu\"".to_string(),
            dossier: String::new(),
            regles: vec![regle("CapsLock", "Ctrl"), regle("F13", "Ctrl+Maj+T"), regle("X1", "Alt+Gauche")],
            ecartees: vec![],
        };
        assert_eq!(analyser(&serialiser(&c), "x").unwrap(), c);
    }

    #[test]
    fn une_regle_mal_formee_est_ecartee_et_ne_fait_perdre_qu_elle() {
        let texte = r#"
nom = "Test"
[[regle]]
de = "CapsLock"
vers = "Ctrl"
[[regle]]
de = "ToucheQuiNExistePas"
vers = "A"
[[regle]]
de = "F13"
[[regle]]
de = "A"
vers = "A"
[[regle]]
de = "CapsLock"
vers = "Alt"
[[regle]]
de = "F14"
vers = "Ctrl+Inconnue"
[[regle]]
de = "F15"
vers = "B"
"#;
        let c = analyser(texte, "x").unwrap();
        assert_eq!(c.regles, vec![regle("CapsLock", "Ctrl"), regle("F15", "B")]);
        assert_eq!(c.ecartees.len(), 5, "{:?}", c.ecartees);
    }

    #[test]
    fn un_fichier_illisible_ou_trop_gros_est_refuse_sans_planter() {
        assert!(analyser("ceci n'est pas du toml [[", "x").is_err());
        assert!(analyser(&"#".repeat(OCTETS_MAX + 1), "x").is_err());
        let vide = analyser("", "Défaut").unwrap();
        assert_eq!((vide.nom.as_str(), vide.regles.len()), ("Défaut", 0));
    }

    #[test]
    fn les_clics_gauche_et_droit_ne_sont_acceptes_que_dans_un_programme_choisi() {
        let refuses = "[[regle]]\nde = \"ClicGauche\"\nvers = \"A\"\n\n[[regle]]\nde = \"RButton\"\nvers = \"A\"\nsauf = \"jeu.exe\"\n\n[[regle]]\nde = \"X1\"\nvers = \"ClicDroit\"\n\n[[regle]]\nde = \"ClicGauche\"\nvers = \"A\"\ndans = \"neuradesk.exe\"\n";
        let c = analyser(refuses, "x").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 4, "{:?}", c.ecartees);
        let permis = "[[regle]]\nde = \"ClicGauche\"\nvers = \"X1\"\ndans = \"jeu.exe\"\nrafale = 30\n";
        let c = analyser(permis, "x").unwrap();
        assert_eq!(c.regles.len(), 1, "{:?}", c.ecartees);
        assert_eq!(analyser(&serialiser(&c), "x").unwrap().regles, c.regles);
    }

    #[test]
    fn enregistrer_lister_charger_dupliquer_renommer_supprimer() {
        let d = dossier("cycle");
        let c = Configuration { nom: "Jeu".into(), regles: vec![regle("CapsLock", "Ctrl")], ..Default::default() };
        enregistrer(&d, &c).unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string()]);
        assert_eq!(charger(&d, "Jeu").unwrap(), c);

        dupliquer(&d, "Jeu", "Bureau").unwrap();
        assert_eq!(lister(&d), vec!["Bureau".to_string(), "Jeu".to_string()]);
        assert_eq!(charger(&d, "Bureau").unwrap().nom, "Bureau");
        assert!(dupliquer(&d, "Jeu", "Bureau").unwrap_err().contains("existe déjà"), "jamais d'écrasement");

        renommer(&d, "Bureau", "Travail").unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string(), "Travail".to_string()]);
        assert!(renommer(&d, "Jeu", "jeu").is_err(), "même nom réduit ≠ un nouveau nom");

        supprimer(&d, "Travail").unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string()]);
        assert!(charger(&d, "Travail").is_err());
        assert!(charger(&d, "..\\..\\autre").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn une_reference_ne_sort_jamais_du_dossier() {
        assert_eq!(sure("Jeux/FPS/Mine").as_deref(), Some("Jeux/FPS/Mine"));
        assert_eq!(sure("Jeu rapide").as_deref(), Some("Jeu-rapide"));
        for mauvais in ["", "/", "a//b", "../x", "a/../b", "C:/x", "a\\b/c", "/abs"] {
            let r = sure(mauvais);
            assert!(r.as_deref().is_none_or(|v| !v.contains("..") && !v.starts_with('/') && !v.contains('\\') && !v.contains(':')), "{mauvais} -> {r:?}");
        }
        assert!(sure("a/b/c/d/e/f").is_none(), "trop profond");
        assert!(sure("a/b/c/d/e").is_some(), "4 dossiers + le fichier");
    }

    #[test]
    fn les_configurations_se_rangent_dans_des_dossiers() {
        let d = dossier("dossiers");
        assert_eq!(creer_dossier(&d, "Jeux").unwrap(), "Jeux");
        assert_eq!(creer_dossier(&d, "Jeux/FPS").unwrap(), "Jeux/FPS");
        assert!(creer_dossier(&d, "Absent/Sous").is_err(), "le parent doit exister");
        assert!(creer_dossier(&d, "Jeux").unwrap_err().contains("existe déjà"));

        let c = Configuration { nom: "Mine".into(), dossier: "Jeux/FPS".into(), regles: vec![regle("CapsLock", "Ctrl")], ..Default::default() };
        enregistrer(&d, &c).unwrap();
        assert_eq!(lister(&d), vec!["Jeux/FPS/Mine".to_string()]);
        assert_eq!(lister_dossiers(&d), vec!["Jeux".to_string(), "Jeux/FPS".to_string()]);
        assert_eq!(charger(&d, "Jeux/FPS/Mine").unwrap(), c);
        let sans_dossier = Configuration { dossier: "Fantome".into(), ..c.clone() };
        assert!(enregistrer(&d, &sans_dossier).is_err(), "pas de dossier semé par une faute de frappe");

        assert!(supprimer_dossier(&d, "Jeux/FPS").is_err(), "non vide");
        assert_eq!(deplacer(&d, "Jeux/FPS/Mine", "").unwrap(), "Mine");
        assert_eq!(lister(&d), vec!["Mine".to_string()]);
        assert!(deplacer(&d, "Mine", "Inconnu").is_err());
        supprimer_dossier(&d, "Jeux/FPS").unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_dossier_se_renomme_et_se_range_sans_boucle() {
        let d = dossier("dossiers-deplacement");
        for p in ["A", "A/B", "C"] {
            creer_dossier(&d, p).unwrap();
        }
        assert!(deplacer_dossier(&d, "A", "A/B").is_err(), "pas dans un descendant");
        assert!(deplacer_dossier(&d, "A", "A").is_err(), "pas dans lui-même");
        assert_eq!(deplacer_dossier(&d, "A", "C").unwrap(), "C/A");
        assert_eq!(lister_dossiers(&d), vec!["C".to_string(), "C/A".to_string(), "C/A/B".to_string()]);
        assert_eq!(renommer_dossier(&d, "C/A", "Z").unwrap(), "C/Z");
        let reduit = renommer_dossier(&d, "C/Z", "../x").unwrap_or_else(|_| "C/Z".into());
        assert!(d.join(&reduit).is_dir() && reduit.starts_with("C/") && reduit.matches('/').count() == 1, "reste sous C : {reduit}");
        assert_eq!(renommer_dossier(&d, &reduit, "Z").unwrap(), "C/Z");
        assert_eq!(deplacer_dossier(&d, "C/Z/B", "").unwrap(), "B");

        for p in ["P1", "P1/P2", "P1/P2/P3"] {
            creer_dossier(&d, p).unwrap();
        }
        assert!(deplacer_dossier(&d, "C", "P1/P2/P3").is_err(), "au-delà de {PROFONDEUR_MAX} niveaux");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn deux_configurations_de_meme_nom_cohabitent_dans_deux_dossiers() {
        let d = dossier("dossiers-homonymes");
        creer_dossier(&d, "X").unwrap();
        enregistrer(&d, &Configuration { nom: "Jeu".into(), regles: vec![regle("CapsLock", "Ctrl")], ..Default::default() }).unwrap();
        enregistrer(&d, &Configuration { nom: "Jeu".into(), dossier: "X".into(), regles: vec![regle("CapsLock", "Ctrl")], ..Default::default() }).unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string(), "X/Jeu".to_string()]);
        assert!(deplacer(&d, "Jeu", "X").unwrap_err().contains("existe déjà"), "jamais d'écrasement");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn plusieurs_configurations_se_fusionnent_sans_doublon() {
        let a = vec![regle("CapsLock", "Ctrl")];
        let b = vec![regle("CapsLock", "Alt"), regle("Pause", "Ctrl")];
        let fusion = fusionner(&a, &[b]);
        assert_eq!(fusion.len(), 2, "la touche déjà prise n'est pas reprise");
        assert_eq!(fusion[0], a[0], "la principale gagne");
        assert!(fusionner(&[], &[]).is_empty());
    }

    #[test]
    fn la_liste_des_actives_en_plus_se_bascule_et_suit_les_renommages() {
        let l = basculer_en_plus(&[], "A");
        let l = basculer_en_plus(&l, "D/B");
        assert_eq!(l, vec!["A".to_string(), "D/B".to_string()]);
        assert_eq!(basculer_en_plus(&l, "A"), vec!["D/B".to_string()]);
        assert_eq!(suivre_en_plus(&l, "D", "E/D"), vec!["A".to_string(), "E/D/B".to_string()]);
        assert_eq!(suivre_en_plus(&l, "D/B", "B"), vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn un_dossier_absent_donne_une_liste_vide() {
        assert!(lister(Path::new("Z:\\n-existe-pas\\touches")).is_empty());
    }
}
