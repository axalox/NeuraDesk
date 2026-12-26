//! **LE TEMPS D'ÉCRAN** — combien de temps chaque programme a été au premier
//! plan. Idée de `fursonek/smooth`.
//!
//! **Désactivé par défaut**, et rien ne sort de l'ordinateur : des secondes par
//! programme et par jour, dans `%APPDATA%\NeuraDesk\temps_ecran.json`, trente
//! jours au plus. Aucun titre de fenêtre n'est gardé.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::win32::agenda_partage::Date;

pub const REGLAGE: &str = "temps_ecran";
const PAS: Duration = Duration::from_secs(10);
/// Sans clavier ni souris depuis ce temps, personne ne regarde.
const ABSENT: Duration = Duration::from_secs(5 * 60);
const JOURS_GARDES: usize = 30;
const LIGNES: usize = 10;

/// jour (`AAAA-MM-JJ`) → programme → secondes.
type Jours = BTreeMap<String, BTreeMap<String, u64>>;

static VERROU: Mutex<()> = Mutex::new(());
/// La page des Réglages est repoussée à chaque image : pas de disque à ce rythme.
static ETAT: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
const FRAICHEUR: Duration = Duration::from_secs(5);

/// Un réglage vient de changer : relire tout de suite.
pub fn perimer() {
    if let Ok(mut e) = ETAT.lock() {
        *e = None;
    }
}

fn chemin() -> Option<std::path::PathBuf> {
    Some(crate::config::config_dir()?.join("temps_ecran.json"))
}

fn lire() -> Jours {
    chemin().and_then(|c| std::fs::read_to_string(c).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn ecrire(jours: &Jours) {
    let Some(c) = chemin() else { return };
    let provisoire = c.with_extension("json.tmp");
    let resultat = serde_json::to_string(jours)
        .map_err(std::io::Error::other)
        .and_then(|t| std::fs::write(&provisoire, t))
        .and_then(|_| std::fs::rename(&provisoire, &c));
    if let Err(e) = resultat {
        crate::diag!("[temps] ecriture impossible : {e}");
    }
}

fn ajouter(mut jours: Jours, jour: &str, programme: &str, secondes: u64) -> Jours {
    *jours.entry(jour.to_string()).or_default().entry(programme.to_string()).or_default() += secondes;
    while jours.len() > JOURS_GARDES {
        jours.pop_first();
    }
    jours
}

/// Les programmes les plus utilisés depuis `depuis` (inclus), et le total.
fn resumer(jours: &Jours, depuis: &str) -> (Vec<(String, u64)>, u64) {
    let mut cumul: BTreeMap<&str, u64> = BTreeMap::new();
    for (_, programmes) in jours.range(depuis.to_string()..) {
        for (nom, s) in programmes {
            *cumul.entry(nom).or_default() += s;
        }
    }
    let total = cumul.values().sum();
    let mut liste: Vec<(String, u64)> = cumul.into_iter().map(|(n, s)| (n.to_string(), s)).collect();
    liste.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    liste.truncate(LIGNES);
    (liste, total)
}

fn aujourdhui() -> Date {
    let t = unsafe { GetLocalTime() };
    Date { an: t.wYear as i32, mois: t.wMonth as u32, jour: t.wDay as u32 }
}

/// Le nom du programme au premier plan, sans chemin ni `.exe`.
fn premier_plan() -> Option<String> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let processus = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut tampon = [0u16; 1024];
    let mut n = tampon.len() as u32;
    let lu = unsafe { QueryFullProcessImageNameW(processus, PROCESS_NAME_WIN32, PWSTR(tampon.as_mut_ptr()), &mut n) };
    let _ = unsafe { CloseHandle(processus) };
    lu.ok()?;
    let chemin = String::from_utf16_lossy(&tampon[..n as usize]);
    let nom = std::path::Path::new(&chemin).file_stem()?.to_string_lossy().into_owned();
    // L'écran de verrouillage n'est pas un temps passé.
    (!nom.eq_ignore_ascii_case("LockApp")).then_some(nom)
}

/// Lance la mesure. Le fil ne fait rien tant que la case n'est pas cochée.
pub fn demarrer() {
    let lance = std::thread::Builder::new().name("temps-ecran".into()).spawn(|| loop {
        std::thread::sleep(PAS);
        if !crate::config::load_bool_setting(REGLAGE) {
            continue;
        }
        if crate::win32::super_heros::derniere_entree().1 >= ABSENT {
            continue;
        }
        let Some(programme) = premier_plan() else { continue };
        let Ok(_garde) = VERROU.lock() else { continue };
        ecrire(&ajouter(lire(), &aujourdhui().ecrire(), &programme, PAS.as_secs()));
    });
    if let Err(e) = lance {
        crate::diag!("[temps] fil non lance : {e}");
    }
}

pub fn effacer() {
    if let (Ok(_garde), Some(c)) = (VERROU.lock(), chemin()) {
        let _ = std::fs::remove_file(c);
    }
    perimer();
}

/// Pour la page des Réglages.
pub fn etat() -> Value {
    let Ok(mut cache) = ETAT.lock() else { return Value::Null };
    if let Some((quand, v)) = cache.as_ref() {
        if quand.elapsed() < FRAICHEUR {
            return v.clone();
        }
    }
    let v = calculer();
    *cache = Some((Instant::now(), v.clone()));
    v
}

fn calculer() -> Value {
    let jours = lire();
    let resume = |depuis: Date| {
        let (liste, total) = resumer(&jours, &depuis.ecrire());
        json!({ "total": total, "programmes": liste })
    };
    let auj = aujourdhui();
    json!({
        "actif": crate::config::load_bool_setting(REGLAGE),
        "jour": resume(auj),
        "semaine": resume(auj.plus_jours(-6)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cumule_classe_et_oublie_les_vieux_jours() {
        let mut j = Jours::new();
        j = ajouter(j, "2026-12-20", "gimp", 100);
        j = ajouter(j, "2026-12-26", "firefox", 30);
        j = ajouter(j, "2026-12-26", "gimp", 10);
        assert_eq!(resumer(&j, "2026-12-26"), (vec![("firefox".into(), 30), ("gimp".into(), 10)], 40));
        assert_eq!(resumer(&j, "2026-12-20"), (vec![("gimp".into(), 110), ("firefox".into(), 30)], 140));
        for n in 1..=40 {
            j = ajouter(j, &format!("2027-01-{n:02}"), "x", 1);
        }
        assert_eq!(j.len(), JOURS_GARDES);
        assert!(!j.contains_key("2026-12-20"));
    }
}
