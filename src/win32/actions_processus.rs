//! **AGIR SUR UN PROCESSUS** — priorité, suspension/reprise, arborescence (voir `win32::cef_taches`).
//! Tout passe par [`gestionnaire_taches::ouvrir_verifie`] : refus des processus critiques et de
//! NeuraDesk, puis contrôle de l'HEURE DE CRÉATION sur le descripteur qui sert à agir.
//!
//! - Priorité : `SetPriorityClass` / `GetPriorityClass` ; « temps réel » n'est pas proposé.
//! - Suspension : Windows n'a pas de fonction documentée pour un processus entier. On passe par ses
//!   fils (`Thread32First`/`Thread32Next`, `SuspendThread`, `ResumeThread`), en repassant tant que de
//!   nouveaux fils apparaissent. ⚠️ Un programme suspendu reste suspendu si NeuraDesk est fermé :
//!   « Reprendre » reste alors disponible (un `ResumeThread` par fil).
//! - Arborescence : un « enfant » n'en est un que s'il est né APRÈS son parent (Windows réutilise les
//!   numéros), et un seul membre interdit fait refuser tout l'arbre.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, GetPriorityClass, GetProcessIdOfThread, OpenThread, ResumeThread, SetPriorityClass, SuspendThread,
    TerminateProcess, ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS,
    NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_TERMINATE,
    REALTIME_PRIORITY_CLASS, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::win32::gestionnaire_taches::{self as taches, Processus};

/// Les priorités offertes : `(clé de la page, classe Windows)`.
const PRIORITES: [(&str, PROCESS_CREATION_FLAGS); 5] = [
    ("inactive", IDLE_PRIORITY_CLASS),
    ("inferieure", BELOW_NORMAL_PRIORITY_CLASS),
    ("normale", NORMAL_PRIORITY_CLASS),
    ("superieure", ABOVE_NORMAL_PRIORITY_CLASS),
    ("haute", HIGH_PRIORITY_CLASS),
];

/// En plus des processus critiques : les suspendre figerait le bureau.
const JAMAIS_SUSPENDUS: [&str; 2] = ["explorer.exe", "dwm.exe"];

/// PURE.
pub fn classe_depuis_nom(nom: &str) -> Option<PROCESS_CREATION_FLAGS> {
    PRIORITES.iter().find(|(n, _)| *n == nom).map(|&(_, c)| c)
}

/// PURE : la clé de la classe lue ; vide si illisible.
pub fn nom_de_priorite(classe: u32) -> &'static str {
    if classe == REALTIME_PRIORITY_CLASS.0 {
        return "temps-reel";
    }
    PRIORITES.iter().find(|(_, c)| c.0 == classe).map_or("", |(n, _)| n)
}

pub fn regler_priorite(pid: u32, creation: u64, nom: &str) -> Result<(), String> {
    let Some(classe) = classe_depuis_nom(nom) else { return Err("Priorité inconnue.".into()) };
    let processus = taches::ouvrir_verifie(&taches::liste_fraiche(), pid, creation, PROCESS_SET_INFORMATION)?;
    // SAFETY : descripteur valide tant que `processus` vit.
    unsafe {
        SetPriorityClass(processus.0, classe).map_err(|e| format!("Windows refuse de changer la priorité : {e}"))?;
        if GetPriorityClass(processus.0) != classe.0 {
            return Err("Windows n'a pas appliqué la priorité demandée.".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SUSPENDRE ET REPRENDRE
// ---------------------------------------------------------------------------

/// `(pid, création)` → les fils que NOUS avons suspendus.
static SUSPENDUS: Mutex<Option<HashMap<(u32, u64), Vec<u32>>>> = Mutex::new(None);

fn suspendus() -> MutexGuard<'static, Option<HashMap<(u32, u64), Vec<u32>>>> {
    SUSPENDUS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn est_suspendu(pid: u32, creation: u64) -> bool {
    suspendus().as_ref().is_some_and(|s| s.contains_key(&(pid, creation)))
}

fn fils_de(pid: u32) -> Vec<u32> {
    let mut fils = Vec::new();
    // SAFETY : instantané fermé ci-dessous ; `dwSize` est posé.
    unsafe {
        let Ok(instantane) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return fils };
        let mut entree = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut suite = Thread32First(instantane, &mut entree).is_ok();
        while suite {
            if entree.th32OwnerProcessID == pid {
                fils.push(entree.th32ThreadID);
            }
            suite = Thread32Next(instantane, &mut entree).is_ok();
        }
        let _ = CloseHandle(instantane);
    }
    fils
}

/// Ouvre le fil `tid` s'il appartient TOUJOURS à `pid`, et lui applique `f`.
fn sur_le_fil(pid: u32, tid: u32, f: unsafe fn(HANDLE) -> u32) -> Result<(), String> {
    // SAFETY : descripteur fermé avant de rendre la main.
    unsafe {
        let fil = OpenThread(THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION, false, tid)
            .map_err(|e| format!("Windows refuse d'ouvrir un fil de ce processus : {e}"))?;
        let resultat = if GetProcessIdOfThread(fil) != pid {
            Err("Ce fil n'appartient plus à ce processus.".to_string())
        } else if f(fil) == u32::MAX {
            Err("Windows refuse de suspendre ou de reprendre un fil.".to_string())
        } else {
            Ok(())
        };
        let _ = CloseHandle(fil);
        resultat
    }
}

unsafe fn geler(fil: HANDLE) -> u32 {
    unsafe { SuspendThread(fil) }
}

unsafe fn degeler(fil: HANDLE) -> u32 {
    unsafe { ResumeThread(fil) }
}

pub fn suspendre(pid: u32, creation: u64) -> Result<(), String> {
    let liste = taches::liste_fraiche();
    if let Some(cible) = liste.iter().find(|p| p.pid == pid) {
        if JAMAIS_SUSPENDUS.contains(&cible.nom.to_lowercase().as_str()) {
            return Err(format!("« {} » ne se suspend pas : le bureau se figerait.", cible.nom));
        }
    }
    // Gardé ouvert jusqu'au bout : tant qu'il l'est, le numéro ne peut pas resservir.
    let _processus = taches::ouvrir_verifie(&liste, pid, creation, PROCESS_QUERY_LIMITED_INFORMATION)?;
    if est_suspendu(pid, creation) {
        return Err("Ce processus est déjà suspendu.".into());
    }
    let mut geles: Vec<u32> = Vec::new();
    let mut vus: HashSet<u32> = HashSet::new();
    for _ in 0..5 {
        let nouveaux: Vec<u32> = fils_de(pid).into_iter().filter(|t| vus.insert(*t)).collect();
        if nouveaux.is_empty() {
            break;
        }
        for tid in nouveaux {
            match sur_le_fil(pid, tid, geler) {
                Ok(()) => geles.push(tid),
                // Un fil terminé entre l'instantané et l'ouverture n'est pas un échec.
                Err(_) if !fils_de(pid).contains(&tid) => {}
                Err(raison) => {
                    for &t in &geles {
                        let _ = sur_le_fil(pid, t, degeler);
                    }
                    return Err(raison);
                }
            }
        }
    }
    if geles.is_empty() {
        return Err("Aucun fil à suspendre : ce processus n'existe plus.".into());
    }
    suspendus().get_or_insert_with(HashMap::new).insert((pid, creation), geles);
    Ok(())
}

pub fn reprendre(pid: u32, creation: u64) -> Result<(), String> {
    let _processus = taches::ouvrir_verifie(&taches::liste_fraiche(), pid, creation, PROCESS_QUERY_LIMITED_INFORMATION)?;
    // Sans souvenir (NeuraDesk relancé, ou suspendu par un autre outil) : un cran pour chaque fil.
    let connus = suspendus().as_mut().and_then(|s| s.remove(&(pid, creation)));
    let fils = connus.unwrap_or_else(|| fils_de(pid));
    let echecs: Vec<(u32, String)> = fils.into_iter().filter_map(|t| sur_le_fil(pid, t, degeler).err().map(|e| (t, e))).collect();
    // Un fil disparu entre-temps n'est pas un échec ; un fil vivant resté gelé en est un.
    let vivants = fils_de(pid);
    let restes: Vec<(u32, String)> = echecs.into_iter().filter(|(t, _)| vivants.contains(t)).collect();
    let Some(raison) = restes.first().map(|(_, e)| e.clone()) else { return Ok(()) };
    suspendus().get_or_insert_with(HashMap::new).insert((pid, creation), restes.iter().map(|(t, _)| *t).collect());
    Err(raison)
}

// ---------------------------------------------------------------------------
// L'ARBORESCENCE
// ---------------------------------------------------------------------------

/// PURE : `racine` puis ses descendants, parents d'abord. Un processus illisible (`creation == 0`)
/// n'est pas suivi : sa parenté ne se vérifie pas.
pub fn arborescence(liste: &[Processus], racine: u32) -> Vec<Processus> {
    let mut arbre: Vec<Processus> = liste.iter().filter(|p| p.pid == racine).take(1).cloned().collect();
    let mut i = 0;
    while i < arbre.len() {
        let (pid, creation) = (arbre[i].pid, arbre[i].creation);
        i += 1;
        if creation == 0 {
            continue;
        }
        for p in liste {
            if p.parent == pid && p.creation != 0 && p.creation >= creation && !arbre.iter().any(|a| a.pid == p.pid) {
                arbre.push(p.clone());
            }
        }
    }
    arbre
}

/// PURE : pourquoi l'arbre entier est refusé.
pub fn refus_de_l_arbre(arbre: &[Processus], moi: u32) -> Option<String> {
    arbre.iter().find_map(|p| taches::refus(p, moi))
}

/// PURE : la question posée avant de terminer un arbre.
pub fn question(arbre: &[Processus]) -> String {
    const MONTRES: usize = 6;
    let mut noms: Vec<String> = arbre.iter().take(MONTRES).map(|p| format!("{} ({})", p.nom, p.pid)).collect();
    if arbre.len() > MONTRES {
        noms.push("…".into());
    }
    format!(
        "Terminer {} processus : {} ? Les données non enregistrées de ces programmes seront perdues.",
        arbre.len(),
        noms.join(", ")
    )
}

/// L'arbre de `pid` tel qu'il est à l'instant, si `pid` est toujours le processus vu (`creation`).
pub fn preparer_arbre(pid: u32, creation: u64) -> Result<Vec<Processus>, String> {
    let liste = taches::liste_fraiche();
    let arbre = arborescence(&liste, pid);
    if !arbre.first().is_some_and(|r| r.creation == creation && creation != 0) {
        return Err("Ce processus n'existe plus.".into());
    }
    // SAFETY : sans argument pointeur.
    match refus_de_l_arbre(&arbre, unsafe { GetCurrentProcessId() }) {
        Some(raison) => Err(raison),
        None => Ok(arbre),
    }
}

fn est_mort(processus: HANDLE) -> bool {
    const ENCORE_ACTIF: u32 = 259;
    let mut code = 0;
    // SAFETY : descripteur valide, ouvert avec le droit d'interrogation.
    unsafe { GetExitCodeProcess(processus, &mut code) }.is_ok() && code != ENCORE_ACTIF
}

/// Termine les processus CONFIRMÉS `(pid, création)`, parents d'abord. Tous sont ouverts et vérifiés
/// avant le premier arrêt ; ceux qui ont disparu entre-temps sont passés. Rend le nombre terminé.
pub fn terminer_arbre(cibles: &[(u32, u64)]) -> Result<usize, String> {
    let liste = taches::liste_fraiche();
    let mut ouverts = Vec::new();
    for &(pid, creation) in cibles {
        if !liste.iter().any(|p| p.pid == pid && p.creation == creation) {
            continue;
        }
        ouverts.push(taches::ouvrir_verifie(&liste, pid, creation, PROCESS_TERMINATE)?);
    }
    let mut termines = 0;
    let mut echecs = 0;
    for processus in &ouverts {
        // SAFETY : descripteur valide tant que `ouverts` vit.
        match unsafe { TerminateProcess(processus.0, 1) } {
            Ok(()) => termines += 1,
            // Windows refuse aussi de terminer ce qui l'est DÉJÀ : un enfant mort avec son parent.
            Err(_) if est_mort(processus.0) => termines += 1,
            Err(_) => echecs += 1,
        }
    }
    if echecs > 0 {
        return Err(format!("{termines} processus terminés, {echecs} que Windows refuse de terminer."));
    }
    Ok(termines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    const SANS_FENETRE: u32 = 0x0800_0000;

    /// Un processus lancé PAR LE TEST, tué quoi qu'il arrive.
    struct Enfant(std::process::Child);
    impl Drop for Enfant {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn ping() -> Enfant {
        let mut c = std::process::Command::new("ping");
        c.args(["-n", "30", "127.0.0.1"]).creation_flags(SANS_FENETRE).stdout(std::process::Stdio::null());
        Enfant(c.spawn().unwrap())
    }

    fn creation_de(pid: u32) -> u64 {
        taches::liste_fraiche().into_iter().find(|p| p.pid == pid).map(|p| p.creation).unwrap()
    }

    fn p(pid: u32, parent: u32, creation: u64, nom: &str) -> Processus {
        Processus { pid, parent, nom: nom.into(), cpu: 0.0, memoire: 0, fils: 1, acces: creation != 0, creation, priorite: 0 }
    }

    #[test]
    fn les_priorites_vont_et_viennent_et_le_temps_reel_n_est_pas_offert() {
        for (nom, classe) in PRIORITES {
            assert_eq!(nom_de_priorite(classe.0), nom);
            assert_eq!(classe_depuis_nom(nom), Some(classe));
        }
        assert_eq!(classe_depuis_nom("temps-reel"), None);
        assert_eq!(nom_de_priorite(0), "");
    }

    #[test]
    fn un_enfant_ne_avant_son_parent_n_est_pas_un_enfant() {
        let liste = [p(10, 1, 100, "a.exe"), p(11, 10, 200, "b.exe"), p(12, 11, 300, "c.exe"), p(13, 10, 50, "vieux.exe"), p(14, 10, 0, "secret.exe")];
        let pids: Vec<u32> = arborescence(&liste, 10).iter().map(|p| p.pid).collect();
        assert_eq!(pids, [10, 11, 12], "le pid 10 a resservi : « vieux » n'est pas de lui");
        assert!(arborescence(&liste, 99).is_empty());
    }

    #[test]
    fn un_cycle_de_parentes_ne_boucle_pas() {
        let liste = [p(10, 11, 100, "a.exe"), p(11, 10, 100, "b.exe")];
        assert_eq!(arborescence(&liste, 10).len(), 2);
    }

    #[test]
    fn un_seul_membre_interdit_refuse_tout_l_arbre() {
        let arbre = [p(10, 1, 100, "a.exe"), p(11, 10, 200, "neuradesk.exe")];
        assert!(refus_de_l_arbre(&arbre, 99).is_some());
        assert!(refus_de_l_arbre(&arbre[..1], 99).is_none());
        let texte = question(&arbre);
        assert!(texte.starts_with("Terminer 2 processus : a.exe (10), neuradesk.exe (11) ?"), "{texte}");
    }

    #[test]
    fn la_priorite_se_change_sur_un_processus_du_test() {
        let enfant = ping();
        let pid = enfant.0.id();
        let creation = creation_de(pid);
        assert!(regler_priorite(pid, creation + 1, "inferieure").is_err(), "mauvaise heure de création");
        regler_priorite(pid, creation, "inferieure").unwrap();
        let lue = taches::liste_fraiche().into_iter().find(|p| p.pid == pid).unwrap().priorite;
        assert_eq!(nom_de_priorite(lue), "inferieure");
    }

    #[test]
    fn suspendre_puis_reprendre_un_processus_du_test() {
        let enfant = ping();
        let pid = enfant.0.id();
        let creation = creation_de(pid);
        assert!(suspendre(pid, creation + 1).is_err());
        assert!(!est_suspendu(pid, creation));
        suspendre(pid, creation).unwrap();
        assert!(est_suspendu(pid, creation));
        assert!(suspendre(pid, creation).is_err(), "pas deux crans");
        let geles = suspendus().as_ref().unwrap()[&(pid, creation)].clone();
        // Le compte rendu par `SuspendThread` est celui d'AVANT l'appel : 1 = déjà suspendu une fois.
        for &tid in &geles {
            // SAFETY : descripteur fermé juste après.
            unsafe {
                let fil = OpenThread(THREAD_SUSPEND_RESUME, false, tid).unwrap();
                assert_eq!(SuspendThread(fil), 1);
                ResumeThread(fil);
                let _ = CloseHandle(fil);
            }
        }
        reprendre(pid, creation).unwrap();
        assert!(!est_suspendu(pid, creation));
        // SAFETY : idem.
        unsafe {
            let fil = OpenThread(THREAD_SUSPEND_RESUME, false, geles[0]).unwrap();
            assert_eq!(SuspendThread(fil), 0, "le fil tournait de nouveau");
            ResumeThread(fil);
            let _ = CloseHandle(fil);
        }
    }

    #[test]
    fn l_arbre_d_un_processus_du_test_se_termine_en_entier() {
        let mut c = std::process::Command::new("cmd");
        c.args(["/c", "ping -n 30 127.0.0.1 >nul"]).creation_flags(SANS_FENETRE);
        let mut racine = Enfant(c.spawn().unwrap());
        let pid = racine.0.id();
        let creation = creation_de(pid);
        let mut arbre = Vec::new();
        for _ in 0..50 {
            arbre = preparer_arbre(pid, creation).unwrap();
            if arbre.iter().any(|p| p.nom.eq_ignore_ascii_case("ping.exe")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let petit = arbre.iter().find(|p| p.nom.eq_ignore_ascii_case("ping.exe")).expect("ping lancé par cmd").pid;
        let cibles: Vec<(u32, u64)> = arbre.iter().map(|p| (p.pid, p.creation)).collect();
        assert!(terminer_arbre(&cibles).unwrap() >= 2);
        assert!(racine.0.wait().is_ok());
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!taches::liste_fraiche().iter().any(|p| p.pid == petit && p.nom.eq_ignore_ascii_case("ping.exe")));
    }
}
