//! **LES LIMITES D'ABONNEMENT IA DANS LA BARRE** (Claude Code, Codex), d'après
//! `fursonek/smooth` (GPL-3.0), `core/usage.rs` et `shell/install.rs`.
//!
//! Claude Code donne ses limites à la commande de sa ligne d'état, sur l'entrée
//! standard : NeuraDesk s'y place (à la demande, depuis les Réglages), note les
//! limites, puis lance la ligne d'état d'avant, qui continue de s'afficher.
//! Codex les écrit dans ses fichiers de session, qu'on relit.
//!
//! Aucun accès au compte, aucun appel réseau.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub const REGLAGE: &str = "limites_ia";
const DRAPEAU: &str = "--claude-statusline";
const FICHIER_DONNEES: &str = "limites_claude.json";
const FICHIER_LIGNE: &str = "claude_ligne.txt";
const RELECTURE: Duration = Duration::from_secs(15);
const SANS_FENETRE: u32 = 0x0800_0000;
/// Un fichier de session Codex grossit sans fin : seule sa queue compte.
const QUEUE_CODEX: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fenetre {
    /// En pour cent.
    pub pris: f32,
    /// En secondes Unix ; 0 si inconnu.
    pub remise: i64,
}

impl Fenetre {
    /// Passée sa remise à zéro, plus rien n'est pris.
    fn a(&self, maintenant: i64) -> f32 {
        if self.remise > 0 && maintenant >= self.remise {
            0.0
        } else {
            self.pris.clamp(0.0, 999.0)
        }
    }
}

/// La fenêtre courte (5 h) et la longue (7 jours).
pub type Limites = [Option<Fenetre>; 2];

fn nombre(v: &Value, cles: &[&str]) -> Option<f64> {
    cles.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok()))
}

/// Ce qui est lu peut être n'importe quoi.
fn secondes(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}

/// Ce que Claude Code passe à sa ligne d'état.
pub fn claude(json: &str) -> Option<Limites> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limites = v.get("rate_limits")?;
    let fenetre = |cle: &str| {
        let w = limites.get(cle)?;
        Some(Fenetre {
            pris: nombre(w, &["used_percentage"])? as f32,
            remise: secondes(nombre(w, &["resets_at"]).unwrap_or(0.0)),
        })
    };
    let l = [fenetre("five_hour"), fenetre("seven_day")];
    l.iter().any(Option::is_some).then_some(l)
}

/// Les dernières limites notées dans une session Codex (un objet JSON par ligne).
pub fn codex(jsonl: &str, vu: i64) -> Option<Limites> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let limites = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        let fenetre = |cle: &str| {
            let w = limites.get(cle).filter(|w| w.is_object())?;
            let remise = nombre(w, &["resets_at", "resetsAt", "reset_at"])
                .map(secondes)
                .or_else(|| nombre(w, &["resets_in_seconds"]).map(|t| vu.saturating_add(secondes(t))))
                .unwrap_or(0);
            Some(Fenetre { pris: nombre(w, &["used_percent", "usedPercent"])? as f32, remise })
        };
        let l = [fenetre("primary"), fenetre("secondary")];
        l.iter().any(Option::is_some).then_some(l)
    })
}

/// « Claude 34 % · 61 % » ; « — » quand on ne sait pas, jamais un 0 % inventé.
pub fn libelle(nom: &str, limites: Option<Limites>, maintenant: i64) -> String {
    let Some(l) = limites else { return format!("{nom} —") };
    let part = |f: Option<Fenetre>| f.map_or_else(|| "—".to_string(), |f| format!("{:.0} %", f.a(maintenant)));
    format!("{nom} {} · {}", part(l[0]), part(l[1]))
}

fn maintenant() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn profil(dossier: &str) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(dossier))
}

fn dossier_claude() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| profil(".claude"))
}

fn fichier(nom: &str) -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join(nom))
}

// ---------------------------------------------------------------------------
// Ce que la barre affiche
// ---------------------------------------------------------------------------

static ACTIF: AtomicBool = AtomicBool::new(false);
static CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);

pub fn actif() -> bool {
    ACTIF.load(Ordering::Relaxed)
}

/// Au démarrage : relit le réglage.
pub fn relire() {
    let oui = crate::config::load_bool_setting(REGLAGE);
    ACTIF.store(oui, Ordering::Relaxed);
    // NeuraDesk déplacé depuis le branchement : la ligne d'état pointerait dans le vide.
    if oui && exe_inscrit().is_some_and(|p| !p.is_file()) {
        if let Err(e) = brancher() {
            crate::diag!("[limites-ia] ligne d'etat non mise a jour : {e}");
        }
    }
}

fn exe_inscrit() -> Option<PathBuf> {
    let (_, v) = lire_reglages(&dossier_claude()?.join("settings.json")).ok()?;
    let c = commande_actuelle(&v).filter(|c| c.contains(DRAPEAU))?;
    c.split('"').nth(1).map(PathBuf::from)
}

/// Les sessions Codex récentes sont rangées en `année/mois/jour` : on descend
/// par les noms les plus grands.
fn derniere_session(dossier: &Path, profondeur: u8) -> Option<PathBuf> {
    let mut entrees: Vec<PathBuf> = std::fs::read_dir(dossier).ok()?.flatten().map(|e| e.path()).collect();
    if profondeur == 0 {
        return entrees
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    }
    entrees.sort();
    entrees.iter().rev().find_map(|p| derniere_session(p, profondeur - 1))
}

fn queue(chemin: &Path) -> Option<(String, i64)> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(chemin).ok()?;
    let m = f.metadata().ok()?;
    f.seek(SeekFrom::Start(m.len().saturating_sub(QUEUE_CODEX))).ok()?;
    let mut octets = Vec::new();
    f.read_to_end(&mut octets).ok()?;
    let vu = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((String::from_utf8_lossy(&octets).into_owned(), vu))
}

fn lire_textes() -> Vec<String> {
    let ici = maintenant();
    let mut textes = Vec::new();
    if dossier_claude().is_some_and(|d| d.is_dir()) {
        let lu = fichier(FICHIER_DONNEES).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| claude(&t));
        textes.push(libelle("Claude", lu, ici));
    }
    let sessions = profil(".codex").map(|d| d.join("sessions"));
    if let Some((texte, vu)) = sessions.and_then(|d| derniere_session(&d, 3)).and_then(|p| queue(&p)) {
        textes.push(libelle("Codex", codex(&texte, vu), ici));
    }
    textes
}

/// Les textes à poser dans la barre ; relus au plus toutes les quinze secondes.
pub fn textes() -> Vec<String> {
    if !actif() {
        return Vec::new();
    }
    let Ok(mut cache) = CACHE.lock() else { return Vec::new() };
    match cache.as_ref() {
        Some((quand, textes)) if quand.elapsed() < RELECTURE => textes.clone(),
        _ => {
            let textes = lire_textes();
            *cache = Some((Instant::now(), textes.clone()));
            textes
        }
    }
}

// ---------------------------------------------------------------------------
// La ligne d'état de Claude Code
// ---------------------------------------------------------------------------

/// La commande à inscrire : des barres obliques, que tous les shells comprennent.
fn commande(exe: &Path) -> String {
    format!("\"{}\" {DRAPEAU}", exe.display().to_string().replace('\\', "/"))
}

fn commande_actuelle(reglages: &Value) -> Option<&str> {
    reglages.get("statusLine")?.get("command")?.as_str()
}

/// La position qui suit `cle` employée comme CLÉ (suivie de `:`) — `"command"`
/// est aussi la valeur de `"type"`.
fn apres_la_cle(texte: &str, cle: &str) -> Option<usize> {
    texte.match_indices(cle).map(|(i, _)| i + cle.len()).find(|&fin| texte[fin..].trim_start().starts_with(':'))
}

/// **REMPLACE LA SEULE COMMANDE** de la ligne d'état dans le TEXTE des réglages :
/// réécrire tout le JSON changerait l'ordre et la mise en forme d'un fichier qui
/// n'est pas à nous. `Err` au moindre doute, le fichier restant intact.
pub fn avec_commande(texte: &str, nouvelle: &str) -> Result<String, String> {
    const ILLISIBLE: &str = "réglages de Claude Code illisibles";
    let (bom, corps) = match texte.strip_prefix('\u{feff}') {
        Some(c) => ("\u{feff}", c),
        None => ("", texte),
    };
    let corps_utile = if corps.trim().is_empty() { "{}" } else { corps };
    let avant: Value = serde_json::from_str(corps_utile).map_err(|_| ILLISIBLE.to_string())?;
    if !avant.is_object() {
        return Err(ILLISIBLE.into());
    }
    let litteral = serde_json::to_string(nouvelle).map_err(|e| e.to_string())?;
    let neuf = if avant.get("statusLine").is_none() {
        let debut = corps_utile.find('{').ok_or(ILLISIBLE)? + 1;
        let virgule = if avant.as_object().is_some_and(|o| !o.is_empty()) { "," } else { "\n" };
        format!(
            "{}\n  \"statusLine\": {{ \"type\": \"command\", \"command\": {litteral} }}{virgule}{}",
            &corps_utile[..debut],
            &corps_utile[debut..]
        )
    } else {
        let ligne = apres_la_cle(corps_utile, "\"statusLine\"").ok_or(ILLISIBLE)?;
        let apres = ligne + apres_la_cle(&corps_utile[ligne..], "\"command\"").ok_or(ILLISIBLE)?;
        let valeur = apres + corps_utile[apres..].find('"').ok_or(ILLISIBLE)?;
        let mut flux = serde_json::Deserializer::from_str(&corps_utile[valeur..]).into_iter::<String>();
        flux.next().and_then(Result::ok).ok_or(ILLISIBLE)?;
        let fin = valeur + flux.byte_offset();
        format!("{}{litteral}{}", &corps_utile[..valeur], &corps_utile[fin..])
    };
    // La preuve que rien d'autre n'a bougé.
    let apres: Value = serde_json::from_str(&neuf).map_err(|_| ILLISIBLE.to_string())?;
    let mut attendu = avant.clone();
    if attendu.get("statusLine").is_none() {
        attendu["statusLine"] = serde_json::json!({ "type": "command", "command": nouvelle });
    } else {
        attendu["statusLine"]["command"] = Value::String(nouvelle.to_string());
    }
    if apres != attendu {
        return Err(ILLISIBLE.into());
    }
    Ok(format!("{bom}{neuf}"))
}

fn ecrire_d_un_coup(chemin: &Path, texte: &str) -> Result<(), String> {
    let temporaire = chemin.with_extension("json.neuradesk-tmp");
    std::fs::write(&temporaire, texte).map_err(|e| e.to_string())?;
    std::fs::rename(&temporaire, chemin).map_err(|e| e.to_string())
}

fn lire_reglages(chemin: &Path) -> Result<(String, Value), String> {
    let texte = match std::fs::read_to_string(chemin) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let corps = texte.trim_start_matches('\u{feff}').trim();
    let valeur = serde_json::from_str(if corps.is_empty() { "{}" } else { corps })
        .map_err(|_| "réglages de Claude Code illisibles".to_string())?;
    Ok((texte, valeur))
}

/// Inscrit NeuraDesk comme ligne d'état, en gardant celle d'avant.
fn brancher() -> Result<(), String> {
    // Sans Claude Code, il reste Codex : rien à brancher.
    let Some(dossier) = dossier_claude().filter(|d| d.is_dir()) else { return Ok(()) };
    let chemin = dossier.join("settings.json");
    let (texte, valeur) = lire_reglages(&chemin)?;
    let gardee = fichier(FICHIER_LIGNE).ok_or("pas de dossier de configuration")?;
    match commande_actuelle(&valeur) {
        Some(c) if c.contains(DRAPEAU) => {}
        Some(c) => std::fs::write(&gardee, c).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(&gardee);
        }
    }
    let copie = chemin.with_extension("json.avant-neuradesk");
    if chemin.exists() && !copie.exists() {
        std::fs::copy(&chemin, &copie).map_err(|e| e.to_string())?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    ecrire_d_un_coup(&chemin, &avec_commande(&texte, &commande(&exe))?)
}

/// Rend la ligne d'état d'avant.
fn debrancher() -> Result<(), String> {
    let Some(chemin) = dossier_claude().map(|d| d.join("settings.json")) else { return Ok(()) };
    if !chemin.is_file() {
        return Ok(());
    }
    let (texte, valeur) = lire_reglages(&chemin)?;
    if !commande_actuelle(&valeur).is_some_and(|c| c.contains(DRAPEAU)) {
        return Ok(());
    }
    match fichier(FICHIER_LIGNE).and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(avant) => ecrire_d_un_coup(&chemin, &avec_commande(&texte, &avant)?),
        None => {
            // Il n'y en avait pas : retirer l'entrée entière.
            let mut sans = valeur;
            if let Some(o) = sans.as_object_mut() {
                o.remove("statusLine");
            }
            let joli = serde_json::to_string_pretty(&sans).map_err(|e| e.to_string())?;
            ecrire_d_un_coup(&chemin, &(joli + "\n"))
        }
    }
}

/// La case des Réglages. Le refus laisse le réglage tel qu'il était.
pub fn regler(oui: bool) -> Result<(), String> {
    if oui {
        brancher()?;
    } else {
        debrancher()?;
    }
    crate::config::save_bool_setting(REGLAGE, oui);
    ACTIF.store(oui, Ordering::Relaxed);
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Le processus de ligne d'état
// ---------------------------------------------------------------------------

/// Git Bash, et pas le `bash` du sous-système Linux que Windows trouverait d'abord.
fn git_bash() -> Option<PathBuf> {
    let dit = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let habituel = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"Git\bin\bash.exe"));
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let dans_le_chemin = std::env::var_os("PATH").and_then(|chemins| {
        std::env::split_paths(&chemins)
            .filter(|d| {
                let d = d.to_string_lossy().to_lowercase();
                !d.starts_with(&windows) && !d.contains("windowsapps")
            })
            .map(|d| d.join("bash.exe"))
            .find(|p| p.is_file())
    });
    dit.into_iter().chain(habituel).find(|p| p.is_file()).or(dans_le_chemin)
}

fn lancer_la_ligne_d_avant(ligne: &str, entree: &[u8]) {
    let mut c = match git_bash() {
        Some(bash) => {
            let mut c = Command::new(bash);
            c.args(["-c", ligne]);
            c
        }
        None => {
            let mut c = Command::new("cmd");
            c.raw_arg(format!("/S /C \"{ligne}\""));
            c
        }
    };
    c.stdin(Stdio::piped()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).creation_flags(SANS_FENETRE);
    if let Ok(mut enfant) = c.spawn() {
        if let Some(mut tuyau) = enfant.stdin.take() {
            let _ = tuyau.write_all(entree);
        }
        let _ = enfant.wait();
    }
}

/// Appelé tout au début de `main` : note les limites, affiche, et SORT.
pub fn executer_si_demande() {
    if std::env::args_os().nth(1).is_none_or(|a| a != DRAPEAU) {
        return;
    }
    let mut entree = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut entree);
    let texte = String::from_utf8_lossy(&entree);
    let lu = claude(&texte);
    // Une réponse sans limites (début de session) n'efface pas les précédentes.
    if lu.is_some() {
        let limites = serde_json::from_str::<Value>(&texte).ok().and_then(|v| v.get("rate_limits").cloned());
        if let (Some(chemin), Some(l)) = (fichier(FICHIER_DONNEES), limites) {
            // Plusieurs sessions écrivent pendant que la barre lit : jamais de demi-fichier.
            let temporaire = chemin.with_extension(format!("{}.tmp", std::process::id()));
            if std::fs::write(&temporaire, serde_json::json!({ "rate_limits": l }).to_string()).is_ok() && std::fs::rename(&temporaire, &chemin).is_err() {
                let _ = std::fs::remove_file(&temporaire);
            }
        }
    }
    match fichier(FICHIER_LIGNE).and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(ligne) if !ligne.contains(DRAPEAU) => lancer_la_ligne_d_avant(&ligne, &entree),
        _ => println!("{}", libelle("Claude", lu, maintenant())),
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r#"{"rate_limits":{"five_hour":{"used_percentage":58.2,"resets_at":1000},"seven_day":{"used_percentage":12,"resets_at":5000}}}"#;

    #[test]
    fn lit_les_deux_fenetres_de_claude_et_oublie_ce_qui_est_remis_a_zero() {
        let l = claude(CLAUDE).unwrap();
        assert_eq!(libelle("Claude", Some(l), 0), "Claude 58 % · 12 %");
        assert_eq!(libelle("Claude", Some(l), 2000), "Claude 0 % · 12 %");
        assert_eq!(libelle("Claude", None, 0), "Claude —");
    }

    #[test]
    fn lit_la_derniere_ligne_de_codex() {
        let jsonl = "{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"resets_in_seconds\":50}}}}\n{\"autre\":1}";
        let l = codex(jsonl, 100).unwrap();
        assert_eq!(l[0], Some(Fenetre { pris: 10.0, remise: 150 }));
        assert_eq!(libelle("Codex", Some(l), 0), "Codex 10 % · —");
    }

    #[test]
    fn des_entrees_abimees_ne_font_rien_tomber() {
        for texte in [CLAUDE, "{\"rate_limits\":{\"five_hour\":{\"used_percentage\":\"x\"}}}", "[]", "null", ""] {
            for fin in 0..=texte.len() {
                if texte.is_char_boundary(fin) {
                    let _ = claude(&texte[..fin]);
                    let _ = codex(&texte[..fin], i64::MAX);
                }
            }
        }
        let _ = codex("{\"rate_limits\":{\"primary\":{\"used_percent\":1e999,\"resets_in_seconds\":1e300}}}", i64::MAX);
    }

    #[test]
    fn ne_change_que_la_commande_de_la_ligne_d_etat() {
        let texte = "{\n  \"z\": 1,\n  \"subagentStatusLine\": {\"command\": \"autre\"},\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"node \\\"a b.js\\\"\"\n  },\n  \"a\": [2]\n}\n";
        let neuf = avec_commande(texte, "\"C:/n.exe\" --claude-statusline").unwrap();
        assert_eq!(neuf, texte.replace("\"node \\\"a b.js\\\"\"", "\"\\\"C:/n.exe\\\" --claude-statusline\""));
        assert_eq!(avec_commande(&neuf, "node \"a b.js\"").unwrap(), texte, "et se défait");
    }

    #[test]
    fn ajoute_la_ligne_d_etat_absente_et_refuse_un_fichier_illisible() {
        for texte in ["", "{}", "{\n  \"a\": 1\n}"] {
            let neuf = avec_commande(texte, "x").unwrap();
            let v: Value = serde_json::from_str(&neuf).unwrap();
            assert_eq!(commande_actuelle(&v), Some("x"));
        }
        assert!(avec_commande("{ pas du json", "x").is_err());
        assert!(avec_commande("[1]", "x").is_err());
    }
}
#[cfg(test)]
mod essai {
    /// Sur une COPIE de vrais réglages : `ND_REGLAGES`.
    #[test]
    #[ignore]
    fn sur_de_vrais_reglages() {
        let texte = std::fs::read_to_string(std::env::var("ND_REGLAGES").expect("ND_REGLAGES")).unwrap();
        let v: serde_json::Value = serde_json::from_str(texte.trim_start_matches('\u{feff}')).unwrap();
        let avant = super::commande_actuelle(&v).expect("une ligne d'etat").to_string();
        let neuf = super::avec_commande(&texte, "\"C:/n.exe\" --claude-statusline").unwrap();
        assert_eq!(super::avec_commande(&neuf, &avant).unwrap(), texte, "aller-retour à l'octet près");
    }
}
