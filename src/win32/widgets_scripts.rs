//! **LES WIDGETS SCRIPTÉS DES BARRES** — un fichier `.rhai` dans `%APPDATA%\NeuraDesk\mods\` écrit le
//! texte d'un widget de la barre. Idée venue des mods de WinRust (<https://github.com/HuhDept/WinRust>,
//! Apache-2.0) ; le langage est [Rhai](https://rhai.rs) (MIT / Apache-2.0).
//!
//! ## Le format (du Rhai ordinaire — aucune syntaxe maison)
//! ```text
//! // nom: Charge
//! // intervalle: 5
//! // permissions: systeme
//! fn widget() {
//!     `CPU ${cpu()} % · RAM ${ram()} %`
//! }
//! ```
//! - L'en-tête est le bloc de commentaires `// clé: valeur` en TÊTE de fichier : `nom`, `intervalle` (secondes),
//!   `permissions` (`systeme`, `net:hote.exemple`, séparées par des virgules ou des espaces).
//! - `widget()` REND le texte de la barre. Seules les FONCTIONS du fichier existent : les instructions de premier
//!   niveau ne sont jamais exécutées.
//! - Un fichier dont le nom commence par `_` est ignoré (`_exemple.rhai`, écrit au premier lancement).
//!
//! ## Le bac à sable — ce qu'un script ne peut JAMAIS faire
//! Lancer un programme, lire ou écrire un fichier, charger un autre fichier (`import` n'existe pas : la
//! fonctionnalité `no_module` de Rhai est active), `eval`, joindre un hôte qu'il n'a pas déclaré, ni boucler sans
//! fin (opérations, profondeur, tailles et DÉLAI de `DELAI_APPEL` bornés). Chaque fonction de l'hôte vérifie sa
//! permission et rend une erreur claire sinon.
//!
//! ⛔ **POURQUOI TANT DE BORNES : `panic = "abort"`.** Un dépassement de pile n'est pas une panique rattrapable, il
//! TUE l'application — que `plantages` relancerait alors en boucle. Les profondeurs sont donc basses, et le fil
//! a sa propre pile.
//!
//! ## Ce qui est volontairement hors de portée
//! - `mods\` n'est ni synchronisé (`fichiers_sync`) ni importable (`sauvegarde_config` n'accepte que sa liste
//!   blanche de sous-dossiers) : un fichier de ce dossier est un geste LOCAL de l'utilisateur, et il s'exécute
//!   tout seul — contrairement à `scripts\`, qui ne part qu'au clic.
//! - `fetch` ne suit AUCUNE redirection (un hôte autorisé qui renvoie ailleurs ferait sortir la requête de la
//!   liste), lit au plus `FETCH_MAX_OCTETS`, et n'a lieu qu'une fois par exécution.
//! - Un seul moteur, UN fil : jamais d'évaluation sur le fil de rendu.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant, SystemTime};

use rhai::{Dynamic, Engine, EvalAltResult, Position, Scope, AST};

/// Le sous-dossier de `%APPDATA%\NeuraDesk\`.
pub const SOUS_DOSSIER: &str = "mods";
const MAX_MODS: usize = 6;
const MAX_OCTETS: u64 = 64 * 1024;
/// Au plus ce nombre de caractères dans la barre : un texte sans fin la pousserait hors de l'écran.
pub const MAX_TEXTE: usize = 40;
const INTERVALLE_DEFAUT_S: u64 = 5;
const INTERVALLE_MIN_S: u64 = 1;
/// Avec `fetch` : une requête réseau par exécution, donc jamais plus souvent que ça.
const INTERVALLE_MIN_RESEAU_S: u64 = 15;
const INTERVALLE_MAX_S: u64 = 3600;
/// Le temps qu'un appel de `widget()` a pour finir (hors réseau, borné à part).
const DELAI_APPEL: Duration = Duration::from_millis(200);
const FETCH_MAX_OCTETS: usize = 256 * 1024;
const FETCH_DELAI_MS: i32 = 5_000;
const RELEVE_DOSSIER: Duration = Duration::from_secs(3);
const PAS: Duration = Duration::from_millis(250);

// ---------------------------------------------------------------------------
// Ce que l'hôte publie, et ce qu'il rend à la barre
// ---------------------------------------------------------------------------

static ACTIF: AtomicBool = AtomicBool::new(true);
static CPU: AtomicI32 = AtomicI32::new(0);
static RAM: AtomicI32 = AtomicI32::new(0);
static WIDGETS: Mutex<Vec<Widget>> = Mutex::new(Vec::new());
/// Les barres choisies dans les Réglages, par nom de fichier ; `None` tant que rien n'a été lu.
static CHOIX: Mutex<Option<BTreeMap<String, Barre>>> = Mutex::new(None);
const FICHIER_CHOIX: &str = "widgets_barres.txt";
/// Les widgets désactivés un par un (un nom de fichier par ligne) ; un fichier absent de la liste est actif.
static INACTIFS: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);
const FICHIER_INACTIFS: &str = "widgets_inactifs.txt";
/// La clé des limites IA dans ces choix ; sans « .rhai », aucun script ne peut la prendre.
pub const CLE_LIMITES: &str = "limites_ia";
static DEPART: Once = Once::new();

/// Le réglage « afficher les widgets scriptés ». Éteint, le fil se tait et la barre ne montre rien.
pub fn set_actif(actif: bool) {
    ACTIF.store(actif, Ordering::Relaxed);
    if actif {
        demarrer();
    }
}

pub fn actif() -> bool {
    ACTIF.load(Ordering::Relaxed)
}

/// La barre où un widget est dessiné.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Barre {
    #[default]
    Haut,
    Bas,
    Gauche,
    Droite,
}

impl Barre {
    pub fn cle(self) -> &'static str {
        match self {
            Barre::Haut => "haut",
            Barre::Bas => "bas",
            Barre::Gauche => "gauche",
            Barre::Droite => "droite",
        }
    }

    pub fn depuis(texte: &str) -> Option<Barre> {
        match texte.trim().to_lowercase().as_str() {
            "haut" | "top" => Some(Barre::Haut),
            "bas" | "bottom" => Some(Barre::Bas),
            "gauche" | "left" => Some(Barre::Gauche),
            "droite" | "right" => Some(Barre::Droite),
            _ => None,
        }
    }
}

/// Un widget chargé, tel que la barre et les Réglages le voient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widget {
    pub fichier: String,
    pub nom: String,
    pub barre: Barre,
    pub actif: bool,
    pub texte: String,
    pub erreur: Option<String>,
}

/// Une ligne `fichier=barre` par choix ; une ligne illisible est ignorée.
fn lire_choix(contenu: &str) -> BTreeMap<String, Barre> {
    contenu.lines().filter_map(|l| l.rsplit_once('=')).filter_map(|(f, b)| Some((f.to_string(), Barre::depuis(b)?))).collect()
}

fn choix() -> BTreeMap<String, Barre> {
    let Ok(mut cache) = CHOIX.lock() else { return BTreeMap::new() };
    cache
        .get_or_insert_with(|| {
            let chemin = crate::config::config_dir().map(|d| d.join(FICHIER_CHOIX));
            chemin.and_then(|c| std::fs::read_to_string(c).ok()).map(|c| lire_choix(&c)).unwrap_or_default()
        })
        .clone()
}

/// Range le widget `fichier` dans `barre`. Refusé pour un nom qui n'est pas un widget chargé : il vient d'une page.
pub fn choisir(fichier: &str, barre: Barre) {
    if fichier != CLE_LIMITES && !liste().iter().any(|w| w.fichier == fichier) {
        return;
    }
    let mut tous = choix();
    tous.insert(fichier.to_string(), barre);
    let contenu: String = tous.iter().map(|(f, b)| format!("{f}={}\n", b.cle())).collect();
    crate::config::write_config(FICHIER_CHOIX, contenu);
    if let Ok(mut cache) = CHOIX.lock() {
        *cache = Some(tous);
    }
}

fn lire_inactifs(contenu: &str) -> BTreeSet<String> {
    contenu.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

fn inactifs() -> BTreeSet<String> {
    let Ok(mut cache) = INACTIFS.lock() else { return BTreeSet::new() };
    cache
        .get_or_insert_with(|| {
            let chemin = crate::config::config_dir().map(|d| d.join(FICHIER_INACTIFS));
            chemin.and_then(|c| std::fs::read_to_string(c).ok()).map(|c| lire_inactifs(&c)).unwrap_or_default()
        })
        .clone()
}

/// Active ou désactive le widget `fichier`. Comme `choisir`, refusé pour un nom qui n'est pas un widget chargé.
pub fn activer(fichier: &str, actif: bool) {
    if !liste().iter().any(|w| w.fichier == fichier) {
        return;
    }
    let mut tous = inactifs();
    if actif {
        tous.remove(fichier);
    } else {
        tous.insert(fichier.to_string());
    }
    let contenu: String = tous.iter().map(|f| format!("{f}\n")).collect();
    crate::config::write_config(FICHIER_INACTIFS, contenu);
    if let Ok(mut cache) = INACTIFS.lock() {
        *cache = Some(tous);
    }
}

/// Les widgets chargés, dans l'ordre des fichiers, chacun dans sa barre effective.
pub fn liste() -> Vec<Widget> {
    let mut widgets = WIDGETS.lock().map(|w| w.clone()).unwrap_or_default();
    let choix = choix();
    let inactifs = inactifs();
    for w in &mut widgets {
        w.actif = !inactifs.contains(&w.fichier);
        if let Some(b) = choix.get(&w.fichier) {
            w.barre = *b;
        }
    }
    widgets
}

/// La barre des limites IA.
pub fn barre_des_limites() -> Barre {
    choix().get(CLE_LIMITES).copied().unwrap_or_default()
}

/// Les textes à dessiner dans `barre`. Les limites IA, réglées à part, passent devant : en bas, elles
/// touchent ainsi les indicateurs de batterie.
pub fn textes(barre: Barre) -> Vec<String> {
    let mut textes = if barre == barre_des_limites() { crate::win32::limites_ia::textes() } else { Vec::new() };
    if actif() {
        textes.extend(liste().into_iter().filter(|w| w.actif && w.barre == barre && !w.texte.is_empty()).map(|w| w.texte));
    }
    textes
}

/// Les exemples livrés : (fichier, contenu). L'ordre est celui des Réglages et de l'aide.
pub const EXEMPLES: [(&str, &str); 4] = [
    ("charge.rhai", include_str!("../../assets/widgets/charge.rhai")),
    ("batterie.rhai", include_str!("../../assets/widgets/batterie.rhai")),
    ("echeance.rhai", include_str!("../../assets/widgets/echeance.rhai")),
    ("temperature.rhai", include_str!("../../assets/widgets/temperature.rhai")),
];

/// Ouvre `mods\\` dans l'Explorateur.
pub fn ouvrir_dossier() -> Result<(), String> {
    let dossier = dossier().ok_or("pas de dossier de configuration")?;
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer.exe").arg(dossier).spawn().map(drop).map_err(|e| e.to_string())
}

/// Ce que la page des Réglages montre : les widgets chargés et les exemples.
pub fn etat() -> serde_json::Value {
    let dossier = dossier();
    let widgets: Vec<_> = liste()
        .into_iter()
        .map(|w| serde_json::json!({ "fichier": w.fichier, "nom": w.nom, "barre": w.barre.cle(), "actif": w.actif, "erreur": w.erreur }))
        .collect();
    let exemples: Vec<_> = EXEMPLES
        .iter()
        .map(|(f, source)| serde_json::json!({ "fichier": f, "nom": lire_entete(source).nom, "present": dossier.as_ref().is_some_and(|d| d.join(f).exists()) }))
        .collect();
    serde_json::json!({ "liste": widgets, "exemples": exemples })
}

/// Pose l'exemple `fichier` dans `mods\`, sans jamais écraser un fichier existant.
pub fn ajouter_exemple(fichier: &str) -> Result<(), String> {
    let (nom, contenu) = EXEMPLES.iter().find(|(n, _)| *n == fichier).ok_or("exemple inconnu")?;
    let dossier = dossier().ok_or("pas de dossier de configuration")?;
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    let cible = dossier.join(nom);
    if cible.exists() {
        return Err("ce fichier existe déjà : il n'est pas remplacé".into());
    }
    std::fs::write(cible, contenu).map_err(|e| e.to_string())
}

/// Le CPU et la RAM que la boucle principale relève DÉJÀ (un second échantillonneur donnerait des
/// différences sur des fenêtres de temps qui se chevauchent). Appelé à chaque relevé.
pub fn publier_systeme(cpu: f32, ram: f32) {
    CPU.store(cpu.round().clamp(0.0, 100.0) as i32, Ordering::Relaxed);
    RAM.store(ram.round().clamp(0.0, 100.0) as i32, Ordering::Relaxed);
}

pub fn dossier() -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join(SOUS_DOSSIER))
}

// ---------------------------------------------------------------------------
// L'en-tête, les permissions, l'URL, le texte — du PUR, testé sans moteur
// ---------------------------------------------------------------------------

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
    pub systeme: bool,
    /// Les hôtes de `fetch`, en minuscules, COMPARÉS EN ENTIER (jamais « finit par »).
    pub hotes: Vec<String>,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Entete {
    pub nom: Option<String>,
    pub intervalle_s: Option<u64>,
    pub permissions: Permissions,
    pub barre: Barre,
    /// Ce qui n'a pas été compris : montré au journal, jamais en silence.
    pub avertissements: Vec<String>,
}

/// Un NOM de domaine : au moins un point (pas de `localhost`, pas de nom de machine du réseau local), et un
/// dernier segment non numérique (pas d'adresse IP : `127.0.0.1`, `192.168.1.1`).
fn hote_valide(h: &str) -> bool {
    h.contains('.')
        && h.rsplit('.').next().is_some_and(|tld| !tld.bytes().all(|b| b.is_ascii_digit()))
        && !h.is_empty()
        && h.len() <= 253
        && !h.starts_with(['.', '-'])
        && !h.ends_with(['.', '-'])
        && !h.contains("..")
        && h.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// Lit le bloc de commentaires `// clé: valeur` en TÊTE du fichier (lignes vides permises ; la première ligne de
/// code l'arrête).
pub fn lire_entete(source: &str) -> Entete {
    let mut e = Entete::default();
    for ligne in source.trim_start_matches('\u{feff}').lines() {
        let ligne = ligne.trim();
        if ligne.is_empty() {
            continue;
        }
        let Some(commentaire) = ligne.strip_prefix("//") else { break };
        let Some((cle, valeur)) = commentaire.split_once(':') else { continue };
        let (cle, valeur) = (cle.trim().to_lowercase(), valeur.trim());
        match cle.as_str() {
            "nom" | "name" => e.nom = Some(nettoyer_texte(valeur)).filter(|n| !n.is_empty()),
            "intervalle" | "interval" => match valeur.parse::<u64>() {
                Ok(s) => e.intervalle_s = Some(s),
                Err(_) => e.avertissements.push(format!("intervalle illisible : « {valeur} »")),
            },
            "permissions" => {
                for jeton in valeur.split(|c: char| c == ',' || c.is_whitespace()).filter(|j| !j.is_empty()) {
                    let jeton = jeton.to_lowercase();
                    if matches!(jeton.as_str(), "systeme" | "système" | "system") {
                        e.permissions.systeme = true;
                    } else if let Some(h) = jeton.strip_prefix("net:") {
                        if hote_valide(h) {
                            if !e.permissions.hotes.iter().any(|x| x == h) {
                                e.permissions.hotes.push(h.to_string());
                            }
                        } else {
                            e.avertissements.push(format!("hôte refusé : « {h} »"));
                        }
                    } else {
                        e.avertissements.push(format!("permission inconnue : « {jeton} »"));
                    }
                }
            }
            "barre" | "bar" => match Barre::depuis(valeur) {
                Some(b) => e.barre = b,
                None => e.avertissements.push(format!("barre inconnue : « {valeur} »")),
            },
            _ => {}
        }
    }
    e
}

/// L'intervalle effectif : défaut, plancher (plus haut avec le réseau), plafond.
pub fn borner_intervalle(demande: Option<u64>, avec_reseau: bool) -> Duration {
    let plancher = if avec_reseau { INTERVALLE_MIN_RESEAU_S } else { INTERVALLE_MIN_S };
    Duration::from_secs(demande.unwrap_or(INTERVALLE_DEFAUT_S).clamp(plancher, INTERVALLE_MAX_S))
}

/// L'hôte d'une URL `https://`, ou pourquoi elle est refusée. Ni identifiants (`@`), ni port.
pub fn hote_de_l_url(url: &str) -> Result<String, String> {
    let reste = url.strip_prefix("https://").ok_or("seules les adresses https:// sont permises")?;
    let fin = reste.find(['/', '?', '#']).unwrap_or(reste.len());
    let autorite = &reste[..fin];
    if autorite.contains('@') {
        return Err("les identifiants dans l'adresse sont refusés".into());
    }
    if autorite.contains(':') {
        return Err("un numéro de port dans l'adresse est refusé".into());
    }
    let hote = autorite.to_lowercase();
    if !hote_valide(&hote) {
        return Err(format!("hôte illisible : « {autorite} »"));
    }
    Ok(hote)
}

/// `Ok` seulement si l'hôte de l'URL est EXACTEMENT l'un de ceux que le script a déclarés.
pub fn autoriser(url: &str, hotes: &[String]) -> Result<(), String> {
    let hote = hote_de_l_url(url)?;
    if hotes.iter().any(|h| *h == hote) {
        Ok(())
    } else {
        Err(format!("permission « net:{hote} » manquante (à déclarer dans l'en-tête)"))
    }
}

/// Une ligne, sans caractère de contrôle ni marque de sens d'écriture, d'au plus `MAX_TEXTE` caractères.
pub fn nettoyer_texte(texte: &str) -> String {
    let propre: String = texte
        .chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let compact = propre.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() > MAX_TEXTE {
        let mut coupe: String = compact.chars().take(MAX_TEXTE - 1).collect();
        coupe.push('…');
        coupe
    } else {
        compact
    }
}

// ---------------------------------------------------------------------------
// Le moteur
// ---------------------------------------------------------------------------

fn refus(message: impl Into<String>) -> Box<EvalAltResult> {
    EvalAltResult::ErrorRuntime(Dynamic::from(message.into()), Position::NONE).into()
}

fn batterie() -> i64 {
    let mut etat = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    // SAFETY : `etat` est une structure locale que Windows remplit.
    if unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut etat) }.is_ok() && etat.BatteryLifePercent <= 100 {
        i64::from(etat.BatteryLifePercent)
    } else {
        -1
    }
}

fn horloge() -> windows::Win32::Foundation::SYSTEMTIME {
    // SAFETY : ne fait que remplir une structure rendue par valeur.
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

/// `fetch` : voir la doc de module. Bloquant (jusqu'à `FETCH_DELAI_MS`), sur le fil des scripts.
fn lire_une_page(url: &str, hotes: &[String], deja: &Cell<u32>) -> Result<String, Box<EvalAltResult>> {
    autoriser(url, hotes).map_err(refus)?;
    if deja.get() >= 1 {
        return Err(refus("un seul fetch par exécution"));
    }
    deja.set(deja.get() + 1);
    let client = crate::win32::meteo::Client::ouvrir_sans_redirection("mods", FETCH_DELAI_MS).map_err(refus)?;
    let (statut, corps) = client
        .envoyer_borne("GET", url, &["Accept: text/plain, application/json".to_string()], &[], FETCH_MAX_OCTETS)
        .map_err(refus)?;
    if statut != 200 {
        return Err(refus(format!("le serveur répond {statut}")));
    }
    Ok(String::from_utf8_lossy(&corps).into_owned())
}

/// Un moteur BORNÉ, qui ne connaît que les fonctions que `perm` autorise.
fn moteur(nom: &str, perm: &Permissions, echeance: Rc<Cell<Instant>>, fetchs: Rc<Cell<u32>>) -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(200_000);
    e.set_max_call_levels(16);
    e.set_max_expr_depths(48, 24);
    e.set_max_string_size(64 * 1024);
    e.set_max_array_size(1024);
    e.set_max_map_size(1024);
    e.disable_symbol("eval");
    e.on_progress(move |_| (Instant::now() > echeance.get()).then(|| Dynamic::from("délai dépassé")));
    let journal = nom.to_string();
    e.on_print(move |s| crate::diag!("[mod {journal}] {s}"));
    let journal = nom.to_string();
    e.on_debug(move |s, _, _| crate::diag!("[mod {journal}] {s}"));

    // Sans permission : la fonction EXISTE et dit pourquoi elle refuse (un « fonction inconnue » ne dirait rien).
    let systeme = perm.systeme;
    let garde = move |nom: &str| -> Result<(), Box<EvalAltResult>> {
        if systeme { Ok(()) } else { Err(refus(format!("{nom}() demande la permission « systeme »"))) }
    };
    e.register_fn("cpu", move || garde("cpu").map(|()| i64::from(CPU.load(Ordering::Relaxed))));
    e.register_fn("ram", move || garde("ram").map(|()| i64::from(RAM.load(Ordering::Relaxed))));
    e.register_fn("batterie", move || garde("batterie").map(|()| batterie()));

    e.register_fn("heure", || {
        let t = horloge();
        format!("{:02}:{:02}", t.wHour, t.wMinute)
    });
    e.register_fn("date", || {
        let t = horloge();
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    });

    let hotes = perm.hotes.clone();
    e.register_fn("fetch", move |url: &str| lire_une_page(url, &hotes, &fetchs));
    e.register_fn("parse_json", |texte: &str| -> Result<rhai::Map, Box<EvalAltResult>> {
        if texte.len() > FETCH_MAX_OCTETS {
            return Err(refus("JSON trop gros"));
        }
        Engine::new_raw().parse_json(texte, true).map_err(|e| refus(format!("JSON illisible : {e}")))
    });
    e
}

struct Mod {
    chemin: PathBuf,
    modifie: Option<SystemTime>,
    taille: u64,
    nom: String,
    barre: Barre,
    intervalle: Duration,
    moteur: Option<Engine>,
    ast: Option<AST>,
    echeance: Rc<Cell<Instant>>,
    fetchs: Rc<Cell<u32>>,
    prochain: Instant,
    texte: String,
    /// La dernière erreur : le journal ne la répète pas à chaque exécution.
    erreur: Option<String>,
}

impl Mod {
    /// Charge un fichier. Un fichier fautif donne quand même un `Mod` (affiché `⚠ nom`, erreur au journal) :
    /// l'utilisateur voit que son fichier est pris en compte ET qu'il est faux.
    fn charger(chemin: &Path) -> Mod {
        let meta = std::fs::metadata(chemin).ok();
        let fichier = chemin.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut m = Mod {
            chemin: chemin.to_path_buf(),
            modifie: meta.as_ref().and_then(|m| m.modified().ok()),
            taille: meta.as_ref().map_or(0, |m| m.len()),
            nom: nettoyer_texte(&fichier),
            barre: Barre::Haut,
            intervalle: borner_intervalle(None, false),
            moteur: None,
            ast: None,
            echeance: Rc::new(Cell::new(Instant::now())),
            fetchs: Rc::new(Cell::new(0)),
            prochain: Instant::now(),
            texte: String::new(),
            erreur: None,
        };
        if m.taille > MAX_OCTETS {
            m.echouer(format!("fichier trop gros ({} octets, au plus {MAX_OCTETS})", m.taille));
            return m;
        }
        let source = match std::fs::read(chemin) {
            // ⚠️ SANS LE BOM : le Bloc-notes et PowerShell (`-Encoding utf8`) en écrivent un, et il masquait le `//`
            // du début — donc tout l'en-tête (permissions comprises).
            Ok(octets) => String::from_utf8_lossy(&octets).trim_start_matches('\u{feff}').to_owned(),
            Err(e) => {
                m.echouer(format!("lecture impossible : {e}"));
                return m;
            }
        };
        let entete = lire_entete(&source);
        for a in &entete.avertissements {
            crate::diag!("[mod {fichier}] {a}");
        }
        if let Some(nom) = entete.nom {
            m.nom = nom;
        }
        m.barre = entete.barre;
        let reseau = !entete.permissions.hotes.is_empty();
        m.intervalle = borner_intervalle(entete.intervalle_s, reseau);
        let moteur = moteur(&m.nom, &entete.permissions, m.echeance.clone(), m.fetchs.clone());
        match moteur.compile(&source) {
            // SEULES LES FONCTIONS : un `loop {}` au premier niveau ne s'exécute jamais.
            Ok(ast) => {
                let ast = ast.clone_functions_only();
                if ast.iter_functions().any(|f| f.name == "widget" && f.params.is_empty()) {
                    m.ast = Some(ast);
                    m.moteur = Some(moteur);
                } else {
                    m.echouer("la fonction widget() est absente".into());
                }
            }
            Err(e) => m.echouer(format!("{e}")),
        }
        m
    }

    /// Un tour du fil. Désactivé, le script ne tourne pas (aucune requête réseau) et repart dès sa réactivation.
    fn passer(&mut self, inactif: bool, maintenant: Instant) {
        if inactif {
            self.texte.clear();
            self.prochain = maintenant;
        } else if maintenant >= self.prochain {
            self.executer();
            self.prochain = Instant::now() + self.intervalle;
        }
    }

    fn echouer(&mut self, message: String) {
        if self.erreur.as_deref() != Some(message.as_str()) {
            crate::diag!("[mod {}] ERREUR : {message}", self.nom);
        }
        self.erreur = Some(message);
        self.texte = nettoyer_texte(&format!("⚠ {}", self.nom));
    }

    fn executer(&mut self) {
        let (Some(moteur), Some(ast)) = (&self.moteur, &self.ast) else { return };
        self.echeance.set(Instant::now() + DELAI_APPEL);
        self.fetchs.set(0);
        let resultat = moteur.call_fn::<Dynamic>(&mut Scope::new(), ast, "widget", ());
        // Le délai ne court pas pendant `fetch` : il est compté APRÈS lui, par `on_progress` à l'opération suivante.
        match resultat {
            Ok(v) => {
                self.erreur = None;
                self.texte = if v.is_unit() { String::new() } else { nettoyer_texte(&v.to_string()) };
            }
            Err(e) => {
                let message = e.to_string();
                self.echouer(message);
            }
        }
    }
}

/// Les fichiers `.rhai` du dossier, sans les `_…`, triés, au plus `MAX_MODS`.
fn lister(dossier: &Path) -> Vec<PathBuf> {
    let mut fichiers: Vec<PathBuf> = std::fs::read_dir(dossier)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            let nom = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            !nom.starts_with(['_', '.']) && nom.to_lowercase().ends_with(".rhai")
        })
        .collect();
    fichiers.sort();
    fichiers.truncate(MAX_MODS);
    fichiers
}

const EXEMPLE: &str = "// nom: Charge\n// intervalle: 5\n// permissions: systeme\n//\n// Un widget de la barre du haut : la fonction widget() REND le texte.\n// Renommez ce fichier SANS le « _ » du début pour l'activer (par exemple charge.rhai).\n// En-tête « barre: » : haut, bas, gauche ou droite.\n// Fonctions : cpu(), ram(), batterie() [permission « systeme »], heure(), date(),\n// fetch(url) [permission « net:hote.exemple »], parse_json(texte).\nfn widget() {\n    `CPU ${cpu()} % · RAM ${ram()} %`\n}\n";

fn publier(mods: &[Mod]) {
    let nouveaux: Vec<Widget> = mods
        .iter()
        .map(|m| Widget {
            fichier: m.chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            nom: m.nom.clone(),
            barre: m.barre,
            actif: true,
            texte: m.texte.clone(),
            erreur: m.erreur.clone(),
        })
        .collect();
    if let Ok(mut w) = WIDGETS.lock() {
        if *w != nouveaux {
            *w = nouveaux;
        }
    }
}

fn boucle(dossier: PathBuf) {
    let _ = std::fs::create_dir_all(&dossier);
    let exemple = dossier.join("_exemple.rhai");
    if !exemple.exists() {
        let _ = std::fs::write(&exemple, EXEMPLE);
    }
    let mut mods: Vec<Mod> = Vec::new();
    let mut dernier_releve: Option<Instant> = None;
    loop {
        std::thread::sleep(PAS);
        if !actif() {
            if !mods.is_empty() {
                mods.clear();
                publier(&mods);
            }
            dernier_releve = None;
            continue;
        }
        if dernier_releve.is_none_or(|t| t.elapsed() >= RELEVE_DOSSIER) {
            dernier_releve = Some(Instant::now());
            let mut anciens = std::mem::take(&mut mods);
            for chemin in lister(&dossier) {
                let meta = std::fs::metadata(&chemin).ok();
                let (modifie, taille) = (meta.as_ref().and_then(|m| m.modified().ok()), meta.as_ref().map_or(0, |m| m.len()));
                match anciens.iter().position(|m| m.chemin == chemin && m.modifie == modifie && m.taille == taille) {
                    Some(i) => mods.push(anciens.swap_remove(i)),
                    None => mods.push(Mod::charger(&chemin)),
                }
            }
        }
        let maintenant = Instant::now();
        let inactifs = inactifs();
        for m in &mut mods {
            let inactif = m.chemin.file_name().is_some_and(|n| inactifs.contains(n.to_string_lossy().as_ref()));
            m.passer(inactif, maintenant);
        }
        publier(&mods);
    }
}

/// Lance le fil des scripts, UNE fois. Sa pile est la sienne et plus large que d'ordinaire : l'évaluateur de Rhai
/// est récursif, et un dépassement de pile ne se rattrape pas (voir la doc de module).
fn demarrer() {
    DEPART.call_once(|| {
        let Some(dossier) = dossier() else { return };
        let _ = std::thread::Builder::new().name("widgets-scripts".into()).stack_size(8 * 1024 * 1024).spawn(move || boucle(dossier));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_widgets_desactives_se_lisent_un_par_ligne() {
        let lus = lire_inactifs("charge.rhai\r\n\n batterie.rhai \n");
        assert_eq!(lus.into_iter().collect::<Vec<_>>(), ["batterie.rhai", "charge.rhai"]);
    }

    #[test]
    fn un_widget_desactive_ne_tourne_pas_et_repart_a_la_reactivation() {
        let chemin = std::env::temp_dir().join(format!("nd_widget_inactif_{}.rhai", std::process::id()));
        std::fs::write(&chemin, "fn widget() { \"ok\" }").unwrap();
        let mut m = Mod::charger(&chemin);
        let _ = std::fs::remove_file(&chemin);

        m.passer(false, Instant::now());
        assert_eq!(m.texte, "ok");
        m.passer(true, Instant::now());
        assert_eq!(m.texte, "");
        m.passer(false, Instant::now());
        assert_eq!(m.texte, "ok", "sans attendre l'intervalle");
    }

    fn perm(systeme: bool, hotes: &[&str]) -> Permissions {
        Permissions { systeme, hotes: hotes.iter().map(|h| h.to_string()).collect() }
    }

    /// Compile `source` comme le fait `Mod::charger` (mêmes bornes), et appelle `widget()`.
    fn lancer(source: &str, p: &Permissions) -> Result<String, String> {
        let echeance = Rc::new(Cell::new(Instant::now()));
        let moteur = moteur("test", p, echeance.clone(), Rc::new(Cell::new(0)));
        let ast = moteur.compile(source).map_err(|e| format!("compilation : {e}"))?.clone_functions_only();
        echeance.set(Instant::now() + DELAI_APPEL);
        moteur.call_fn::<Dynamic>(&mut Scope::new(), &ast, "widget", ()).map(|v| v.to_string()).map_err(|e| e.to_string())
    }

    #[test]
    fn l_entete_se_lit_en_tete_de_fichier_seulement() {
        let e = lire_entete("// nom: Charge\n\n// intervalle: 7\n// permissions: systeme, net:api.exemple.fr  net:b.fr\nfn widget() { // nom: faux\n}\n");
        assert_eq!(e.nom.as_deref(), Some("Charge"));
        assert_eq!(e.intervalle_s, Some(7));
        assert_eq!(e.permissions, perm(true, &["api.exemple.fr", "b.fr"]));
        assert!(e.avertissements.is_empty());
        let apres_le_code = lire_entete("fn widget() {}\n// nom: Trop tard\n");
        assert_eq!(apres_le_code.nom, None, "le premier code arrête l'en-tête");
    }

    #[test]
    fn un_fichier_avec_bom_garde_son_entete() {
        let e = lire_entete("\u{feff}// nom: Charge\n// permissions: systeme\nfn widget() { 1 }");
        assert_eq!(e.nom.as_deref(), Some("Charge"));
        assert!(e.permissions.systeme);
    }

    #[test]
    fn l_entete_signale_ce_qu_il_ne_comprend_pas() {
        let e = lire_entete("// permissions: fichiers, net:Mauvais Hote, net:..x\n// intervalle: vite\n");
        assert!(e.permissions.hotes.is_empty() && !e.permissions.systeme);
        assert_eq!(e.avertissements.len(), 5, "{:?}", e.avertissements);
    }

    #[test]
    fn l_intervalle_est_borne_et_plus_lent_avec_le_reseau() {
        assert_eq!(borner_intervalle(None, false), Duration::from_secs(5));
        assert_eq!(borner_intervalle(Some(0), false), Duration::from_secs(1));
        assert_eq!(borner_intervalle(Some(2), true), Duration::from_secs(15));
        assert_eq!(borner_intervalle(Some(999_999), false), Duration::from_secs(3600));
    }

    #[test]
    fn l_hote_se_compare_en_entier() {
        let ok = ["api.exemple.fr".to_string()];
        assert!(autoriser("https://api.exemple.fr/v1?x=1", &ok).is_ok());
        assert!(autoriser("https://API.Exemple.fr", &ok).is_ok(), "la casse ne compte pas");
        for piege in [
            "https://api.exemple.fr.evil.com/",
            "https://evilapi.exemple.fr/",
            "https://api.exemple.fr@evil.com/",
            "https://evil.com#@api.exemple.fr/",
            "https://evil.com\\@api.exemple.fr/",
            "https://api.exemple.fr:8443/",
            "http://api.exemple.fr/",
            "ftp://api.exemple.fr/",
            "https://api.exemple.fr./",
            "//api.exemple.fr/",
            "https://127.0.0.1/",
            "https://localhost/",
            "https://192.168.1.1/",
            "https://[::1]/",
        ] {
            assert!(autoriser(piege, &ok).is_err(), "{piege} doit être refusée");
        }
    }

    #[test]
    fn le_texte_tient_sur_une_ligne_et_dans_la_barre() {
        assert_eq!(nettoyer_texte("  a\n\tb\r\n  c  "), "a b c");
        assert_eq!(nettoyer_texte("x\u{202E}y\u{200B}z"), "xyz", "pas de marque de sens d'écriture");
        let long = nettoyer_texte(&"é".repeat(500));
        assert_eq!(long.chars().count(), MAX_TEXTE);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn un_widget_simple_rend_son_texte() {
        let r = lancer("fn widget() { `a${1 + 2}b` }", &perm(false, &[]));
        assert_eq!(r.as_deref(), Ok("a3b"));
    }

    #[test]
    fn une_fonction_sans_permission_dit_laquelle_manque() {
        let r = lancer("fn widget() { cpu() }", &perm(false, &[]));
        let e = r.unwrap_err();
        assert!(e.contains("permission") && e.contains("systeme"), "{e}");
        assert!(lancer("fn widget() { cpu() }", &perm(true, &[])).is_ok());
    }

    #[test]
    fn un_fetch_vers_un_hote_non_declare_est_refuse_sans_reseau() {
        let r = lancer("fn widget() { fetch(\"https://evil.com/\") }", &perm(false, &["api.exemple.fr"]));
        let e = r.unwrap_err();
        assert!(e.contains("net:evil.com"), "{e}");
    }

    #[test]
    fn une_boucle_sans_fin_s_arrete_dans_le_delai() {
        let debut = Instant::now();
        let e = lancer("fn widget() { loop { } }", &perm(false, &[])).unwrap_err();
        assert!(debut.elapsed() < Duration::from_secs(5), "arrêtée en {:?}", debut.elapsed());
        assert!(e.contains("délai") || e.to_lowercase().contains("operations") || e.to_lowercase().contains("terminated"), "{e}");
    }

    #[test]
    fn une_recursion_sans_fin_est_une_erreur_pas_une_mort_du_processus() {
        let e = lancer("fn f(n) { f(n + 1) } fn widget() { f(0) }", &perm(false, &[])).unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn import_et_eval_n_existent_pas() {
        assert!(lancer("import \"C:/Windows/win.ini\" as m; fn widget() { 1 }", &perm(false, &[])).is_err());
        let e = lancer("fn widget() { eval(\"1 + 1\") }", &perm(false, &[])).unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn les_instructions_de_premier_niveau_ne_s_executent_jamais() {
        let echeance = Rc::new(Cell::new(Instant::now()));
        let moteur = moteur("test", &perm(false, &[]), echeance.clone(), Rc::new(Cell::new(0)));
        let ast = moteur.compile("loop { }\nfn widget() { `ok` }").unwrap().clone_functions_only();
        echeance.set(Instant::now() + DELAI_APPEL);
        let r = moteur.call_fn::<Dynamic>(&mut Scope::new(), &ast, "widget", ()).unwrap();
        assert_eq!(r.to_string(), "ok");
    }

    #[test]
    fn parse_json_rend_une_table() {
        let r = lancer("fn widget() { let j = parse_json(`{\"a\": {\"b\": 42}}`); j.a.b }", &perm(false, &[]));
        assert_eq!(r.as_deref(), Ok("42"));
    }

    #[test]
    fn un_mod_fautif_est_affiche_et_ne_tue_rien() {
        let dossier = std::env::temp_dir().join(format!("nd-mods-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).unwrap();
        for (nom, source) in [
            ("bon.rhai", "// nom: Bon\nfn widget() { `ok` }"),
            ("syntaxe.rhai", "// nom: Casse\nfn widget( { "),
            ("sans.rhai", "// nom: Sans\nfn autre() { 1 }"),
            ("_ignore.rhai", "fn widget() { `non` }"),
            ("note.txt", "pas un mod"),
        ] {
            std::fs::write(dossier.join(nom), source).unwrap();
        }
        let fichiers = lister(&dossier);
        assert_eq!(fichiers.len(), 3, "{fichiers:?}");
        let mut mods: Vec<Mod> = fichiers.iter().map(|c| Mod::charger(c)).collect();
        for m in &mut mods {
            m.executer();
        }
        let textes: Vec<&str> = mods.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(textes, ["ok", "⚠ Sans", "⚠ Casse"], "triés par nom de fichier : bon, sans, syntaxe");
        let _ = std::fs::remove_dir_all(&dossier);
    }

    /// ⭐ LE TROU QU'ON FERME : sans `ouvrir_sans_redirection`, WinHTTP suivrait ce 302 hors de la liste d'hôtes.
    #[test]
    fn fetch_ne_suit_pas_les_redirections() {
        use std::io::{Read, Write};
        let ecoute = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = ecoute.local_addr().unwrap().port();
        let fil = std::thread::spawn(move || {
            let (mut flux, _) = ecoute.accept().unwrap();
            let mut tampon = [0u8; 2048];
            let _ = flux.read(&mut tampon);
            let _ = flux.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/ailleurs\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let client = crate::win32::meteo::Client::ouvrir_sans_redirection("test", 3000).unwrap();
        let (statut, corps) = client
            .envoyer_borne("GET", &format!("http://127.0.0.1:{port}/"), &["Accept: text/plain".to_string()], &[], 1024)
            .expect("la réponse 302 doit être rendue telle quelle, pas suivie");
        assert_eq!(statut, 302);
        assert!(corps.is_empty());
        fil.join().unwrap();
    }
}

#[cfg(test)]
mod exemples {
    use super::*;

    #[test]
    fn chaque_exemple_livre_se_compile_et_rend_un_texte() {
        for (fichier, source) in EXEMPLES {
            let entete = lire_entete(source);
            assert!(entete.avertissements.is_empty(), "{fichier} : {:?}", entete.avertissements);
            assert!(entete.nom.is_some(), "{fichier} sans nom");
            let moteur = moteur(fichier, &entete.permissions, Rc::new(Cell::new(Instant::now() + Duration::from_secs(5))), Rc::new(Cell::new(0)));
            let ast = moteur.compile(source).unwrap_or_else(|e| panic!("{fichier} : {e}")).clone_functions_only();
            if entete.permissions.hotes.is_empty() {
                moteur.call_fn::<Dynamic>(&mut Scope::new(), &ast, "widget", ()).unwrap_or_else(|e| panic!("{fichier} : {e}"));
            } else {
                // Sans réseau : la partie qui lit la réponse, sur un texte du même format.
                let lu: rhai::Dynamic = moteur.eval(r#"parse_json("{\"current\":{\"temperature_2m\":12.5}}").current.temperature_2m"#).expect("JSON");
                assert_eq!(lu.to_string(), "12.5");
            }
        }
    }

    #[test]
    fn la_barre_se_lit_dans_l_en_tete_et_dans_les_choix() {
        assert_eq!(lire_entete("// barre: Gauche\n").barre, Barre::Gauche);
        assert_eq!(lire_entete("fn widget() {}").barre, Barre::Haut);
        assert_eq!(lire_entete("// barre: milieu\n").avertissements.len(), 1);
        let choix = lire_choix("a=b.rhai=bas\nc.rhai=nulle\nsans egal\n");
        assert_eq!(choix.get("a=b.rhai"), Some(&Barre::Bas));
        assert_eq!(choix.len(), 1);
    }
}
