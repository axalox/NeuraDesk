//! **LE GESTIONNAIRE DE TÂCHES** — la liste de TOUS les processus, avec processeur, mémoire et
//! « Terminer » (voir `win32::cef_taches`, la page). Idée venue de WinRust (`rtaskmgr-win32`,
//! <https://github.com/HuhDept/WinRust>, Apache-2.0), écrite pour NeuraDesk ; le calcul du taux
//! de processeur est celui de `moniteur_taches` (une DIFFÉRENCE entre deux relevés).
//!
//! - **Sans droits administrateur** : un instantané `ToolHelp`, puis `GetProcessTimes` et
//!   `GetProcessMemoryInfo` sur un descripteur `PROCESS_QUERY_LIMITED_INFORMATION`. Les processus
//!   PROTÉGÉS le refusent : ils figurent dans la liste, sans chiffres (`acces == false`).
//! - ⛔ **Relevé SEULEMENT panneau ouvert**, par un fil à part (voir [`demander`]) : ouvrir
//!   quelques centaines de processus chaque seconde n'a de sens que si quelqu'un regarde.
//! - ⛔ **TERMINER EST DESTRUCTIF** : la page ne dit qu'un `pid` ; c'est [`terminer`] qui décide
//!   (voir [`refus`]). Le `pid` est vérifié contre l'HEURE DE CRÉATION relevée : Windows réutilise
//!   les numéros, et la confirmation arrive des secondes plus tard — sans cette vérification, un
//!   « oui » pourrait tuer un AUTRE processus que celui qui était affiché.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::win32::connexions::Connexion;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetCurrentProcessId, GetPriorityClass, GetProcessTimes, OpenProcess, TerminateProcess, ALL_PROCESSOR_GROUPS,
    PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

/// Le panneau redemande à chaque frame ; passé ce délai sans demande, le fil cesse de relever.
const DEMANDE_VALABLE: Duration = Duration::from_secs(3);
/// Le temps entre deux relevés.
const PERIODE: Duration = Duration::from_millis(1500);
/// Les processus que Windows ne survit pas à voir disparaître (ou qui ferment la session) : la
/// liste est celle des processus CRITIQUES, en minuscules.
const CRITIQUES: [&str; 12] = [
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe",
    "memory compression", "secure system", "lsm.exe", "system idle process",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Processus {
    pub pid: u32,
    pub parent: u32,
    pub nom: String,
    /// En % de la machine entière ; 0 au premier relevé.
    pub cpu: f32,
    /// Mémoire de travail, en octets ; 0 si le processus refuse (`acces == false`).
    pub memoire: u64,
    pub fils: u32,
    /// Vrai si les compteurs ont pu être lus.
    pub acces: bool,
    /// Heure de création (centaines de ns) — l'identité réelle d'un `pid`.
    pub creation: u64,
    /// La classe de priorité Windows (`GetPriorityClass`) ; 0 si illisible.
    pub priorite: u32,
}

fn en_u64(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

/// Ce que `ToolHelp` et les compteurs ont donné, avant calcul du taux.
struct Brut {
    pid: u32,
    parent: u32,
    nom: String,
    fils: u32,
    /// `(création, temps processeur, mémoire)` si lisible.
    compteurs: Option<(u64, u64, u64)>,
    priorite: u32,
}

fn instantane() -> Vec<Brut> {
    let mut liste = Vec::new();
    // SAFETY : instantané et descripteurs fermés ci-dessous ; `dwSize` est posé.
    unsafe {
        let Ok(instantane) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return liste };
        let mut entree = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut suite = Process32FirstW(instantane, &mut entree).is_ok();
        while suite {
            let long = entree.szExeFile.iter().position(|&c| c == 0).unwrap_or(entree.szExeFile.len());
            let pid = entree.th32ProcessID;
            let mut compteurs = None;
            let mut priorite = 0;
            if pid != 0 {
                if let Ok(processus) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let (mut creation, mut fin, mut noyau, mut utilisateur) = Default::default();
                    if GetProcessTimes(processus, &mut creation, &mut fin, &mut noyau, &mut utilisateur).is_ok() {
                        let mut memoire = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                        let octets = if GetProcessMemoryInfo(processus, &mut memoire, memoire.cb).is_ok() { memoire.WorkingSetSize as u64 } else { 0 };
                        compteurs = Some((en_u64(creation), en_u64(noyau) + en_u64(utilisateur), octets));
                    }
                    priorite = GetPriorityClass(processus);
                    let _ = CloseHandle(processus);
                }
            }
            liste.push(Brut {
                pid,
                parent: entree.th32ParentProcessID,
                nom: String::from_utf16_lossy(&entree.szExeFile[..long]),
                fils: entree.cntThreads,
                compteurs,
                priorite,
            });
            suite = Process32NextW(instantane, &mut entree).is_ok();
        }
        let _ = CloseHandle(instantane);
    }
    liste
}

/// Le taux de la machine (en %) d'un processus entre deux relevés — PUR. `capacite` : le temps
/// processeur disponible entre les relevés, en centaines de ns, tous cœurs confondus.
pub fn taux(temps: u64, temps_avant: u64, capacite: f64) -> f32 {
    if capacite <= 0.0 {
        return 0.0;
    }
    (temps.saturating_sub(temps_avant) as f64 * 100.0 / capacite).clamp(0.0, 100.0) as f32
}

/// Garde le relevé précédent : un taux est une DIFFÉRENCE entre deux relevés.
#[derive(Default)]
pub struct Releveur {
    /// pid → (création, temps processeur). La création distingue un pid réutilisé.
    precedents: HashMap<u32, (u64, u64)>,
    quand: Option<Instant>,
}

impl Releveur {
    pub fn relever(&mut self) -> Vec<Processus> {
        let maintenant = Instant::now();
        let ecoule = self.quand.map(|q| maintenant.duration_since(q));
        let brut = instantane();
        let precedents = std::mem::take(&mut self.precedents);
        self.precedents = brut.iter().filter_map(|b| b.compteurs.map(|(c, t, _)| (b.pid, (c, t)))).collect();
        self.quand = Some(maintenant);
        // Après une longue pause, le taux couvrirait toute la pause : on repart de zéro.
        let ecoule = ecoule.filter(|e| *e <= DEMANDE_VALABLE + PERIODE);
        // SAFETY : sans argument pointeur.
        let coeurs = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1);
        let capacite = ecoule.map_or(0.0, |e| e.as_nanos() as f64 / 100.0 * f64::from(coeurs));
        brut.into_iter()
            .map(|b| {
                let (creation, memoire, cpu) = match b.compteurs {
                    Some((creation, temps, memoire)) => {
                        let cpu = precedents.get(&b.pid).filter(|(c, _)| *c == creation).map_or(0.0, |&(_, avant)| taux(temps, avant, capacite));
                        (creation, memoire, cpu)
                    }
                    None => (0, 0, 0.0),
                };
                Processus { pid: b.pid, parent: b.parent, nom: b.nom, cpu, memoire, fils: b.fils, acces: b.compteurs.is_some(), creation, priorite: b.priorite }
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// LE FIL DE RELEVÉ
// ---------------------------------------------------------------------------

static DEMANDE_MS: AtomicU32 = AtomicU32::new(0);
/// La vue « Ports » est montrée : le fil relève aussi les connexions.
static VUE_PORTS: AtomicBool = AtomicBool::new(false);
static CONNEXIONS: Mutex<Vec<Connexion>> = Mutex::new(Vec::new());

pub fn montrer_les_ports(oui: bool) {
    VUE_PORTS.store(oui, Ordering::Relaxed);
}

/// Les connexions du dernier relevé (vide hors de la vue « Ports »).
pub fn connexions() -> Vec<Connexion> {
    CONNEXIONS.lock().map(|c| c.clone()).unwrap_or_default()
}
/// Le dernier relevé et son numéro (le panneau ne repousse que ce qui a changé).
static DERNIER: Mutex<Option<(u32, Vec<Processus>)>> = Mutex::new(None);
static DEPART: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn ms_depuis_le_depart() -> u32 {
    DEPART.get_or_init(Instant::now).elapsed().as_millis() as u32
}

/// Le panneau est ouvert : à appeler à chaque frame. Lance le fil au premier appel.
pub fn demander() {
    static FIL: std::sync::Once = std::sync::Once::new();
    DEMANDE_MS.store(ms_depuis_le_depart().max(1), Ordering::Relaxed);
    FIL.call_once(|| {
        let _ = std::thread::Builder::new().name("gestionnaire-taches".into()).spawn(|| {
            let mut releveur = Releveur::default();
            let mut numero = 0u32;
            loop {
                std::thread::sleep(PERIODE);
                if !est_demande(ms_depuis_le_depart(), DEMANDE_MS.load(Ordering::Relaxed)) {
                    // Panneau fermé : le prochain relevé repartira de zéro (pas de taux sur la pause).
                    releveur = Releveur::default();
                    continue;
                }
                numero = numero.wrapping_add(1);
                let liste = releveur.relever();
                // Relevées AVANT de verrouiller : le fil principal ne doit pas attendre sur Windows.
                let relevees = if VUE_PORTS.load(Ordering::Relaxed) { crate::win32::connexions::lister() } else { Vec::new() };
                if let Ok(mut connexions) = CONNEXIONS.lock() {
                    *connexions = relevees;
                }
                if let Ok(mut dernier) = DERNIER.lock() {
                    *dernier = Some((numero, liste));
                }
            }
        });
    });
}

/// La demande est-elle encore valable à `maintenant_ms` ? — PUR.
pub fn est_demande(maintenant_ms: u32, derniere_demande_ms: u32) -> bool {
    derniere_demande_ms != 0 && maintenant_ms.saturating_sub(derniere_demande_ms) <= DEMANDE_VALABLE.as_millis() as u32
}

/// Le relevé s'il est plus récent que `vu` (le numéro du dernier que la page a reçu).
pub fn depuis(vu: u32) -> Option<(u32, Vec<Processus>)> {
    let dernier = DERNIER.lock().ok()?;
    dernier.as_ref().filter(|(numero, _)| *numero != vu).cloned()
}

/// Oublie le dernier relevé (le panneau vient de s'ouvrir : il ne doit pas montrer l'ancien).
pub fn oublier() {
    if let Ok(mut dernier) = DERNIER.lock() {
        *dernier = None;
    }
}

/// Le processus `pid` du dernier relevé, tel que la page l'a vu.
pub fn retrouver(pid: u32) -> Option<Processus> {
    DERNIER.lock().ok()?.as_ref()?.1.iter().find(|p| p.pid == pid).cloned()
}

// ---------------------------------------------------------------------------
// TERMINER
// ---------------------------------------------------------------------------

/// Pourquoi on refuse de terminer `cible` — PUR : `moi` est NOTRE pid. `None` : permis.
/// Refusés : le pid 0 et le 4, les processus critiques de Windows, et NeuraDesk lui-même — notre
/// pid et TOUT processus qui porte le nom d'un de nos exécutables (`neuradesk*.exe`) : les
/// processus de CEF sont des copies de notre exécutable, et en tuer un fait tomber un panneau.
/// ⚠️ Un programme que NeuraDesk a lancé (un terminal, un client SSH) reste permis : c'est
/// précisément un cas où l'on vient ici.
pub fn refus(cible: &Processus, moi: u32) -> Option<String> {
    if cible.pid == 0 || cible.pid == 4 {
        return Some("Ce processus appartient à Windows : le terminer l'arrêterait.".into());
    }
    let nom = cible.nom.to_lowercase();
    if CRITIQUES.contains(&nom.as_str()) {
        return Some(format!("« {} » est un processus critique de Windows.", cible.nom));
    }
    if cible.pid == moi || nom.starts_with("neuradesk") {
        return Some("C'est NeuraDesk lui-même (ou l'un de ses processus) : il ne se termine pas d'ici.".into());
    }
    None
}

/// Un descripteur de processus, fermé à la sortie.
#[derive(Debug)]
pub struct Poignee(pub HANDLE);

impl Drop for Poignee {
    fn drop(&mut self) {
        // SAFETY : descripteur ouvert par `ouvrir_verifie`, fermé une seule fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Ouvre `pid` avec `droits` pour AGIR dessus — seulement s'il est permis (voir [`refus`], jugé sur
/// `liste`, fraîche) et s'il est TOUJOURS celui qu'on a vu (`creation`).
pub fn ouvrir_verifie(liste: &[Processus], pid: u32, creation: u64, droits: PROCESS_ACCESS_RIGHTS) -> Result<Poignee, String> {
    const AUTRE: &str = "Ce numéro désigne maintenant un autre processus : rien n'a été fait.";
    // SAFETY : sans argument pointeur.
    let moi = unsafe { GetCurrentProcessId() };
    let Some(cible) = liste.iter().find(|p| p.pid == pid) else {
        return Err("Ce processus n'existe plus.".into());
    };
    if let Some(raison) = refus(cible, moi) {
        return Err(raison);
    }
    if creation == 0 || cible.creation != creation {
        return Err(AUTRE.into());
    }
    // SAFETY : le descripteur est confié à `Poignee`, qui le ferme.
    unsafe {
        let processus = Poignee(
            OpenProcess(droits | PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                .map_err(|e| format!("Windows refuse d'ouvrir ce processus : {e}"))?,
        );
        // Une dernière vérification SUR LE DESCRIPTEUR : entre la liste et l'ouverture, le pid a pu changer.
        let (mut c, mut f, mut n, mut u) = Default::default();
        if GetProcessTimes(processus.0, &mut c, &mut f, &mut n, &mut u).is_err() || en_u64(c) != creation {
            return Err(AUTRE.into());
        }
        Ok(processus)
    }
}

/// Termine le processus `pid` — voir [`ouvrir_verifie`].
pub fn terminer(pid: u32, creation: u64) -> Result<(), String> {
    let processus = ouvrir_verifie(&liste_fraiche(), pid, creation, PROCESS_TERMINATE)?;
    // SAFETY : descripteur valide tant que `processus` vit.
    unsafe { TerminateProcess(processus.0, 1) }.map_err(|e| format!("Windows refuse de le terminer : {e}"))
}

/// La liste fraîche pour juger un refus : parentés, heures de création et priorités à jour.
pub fn liste_fraiche() -> Vec<Processus> {
    instantane()
        .into_iter()
        .map(|b| Processus {
            pid: b.pid,
            parent: b.parent,
            nom: b.nom,
            cpu: 0.0,
            memoire: 0,
            fils: b.fils,
            acces: b.compteurs.is_some(),
            creation: b.compteurs.map_or(0, |(c, _, _)| c),
            priorite: b.priorite,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, nom: &str) -> Processus {
        Processus { pid, parent, nom: nom.into(), cpu: 0.0, memoire: 0, fils: 1, acces: true, creation: u64::from(pid) * 10, priorite: 0 }
    }

    #[test]
    fn le_taux_est_une_difference_bornee_a_cent() {
        assert_eq!(taux(300, 100, 1000.0), 20.0);
        assert_eq!(taux(100, 300, 1000.0), 0.0, "un compteur qui recule ne donne pas un taux négatif");
        assert_eq!(taux(5000, 0, 1000.0), 100.0);
        assert_eq!(taux(10, 0, 0.0), 0.0, "capacité nulle (premier relevé)");
    }

    #[test]
    fn la_demande_expire() {
        assert!(est_demande(1000, 1000) && est_demande(1000 + 3000, 1000));
        assert!(!est_demande(1000 + 3001, 1000), "panneau fermé : le fil cesse de relever");
        assert!(!est_demande(5, 0), "jamais demandée");
    }

    #[test]
    fn windows_et_ses_processus_critiques_ne_se_terminent_pas() {
        let liste = [p(0, 0, "System Idle Process"), p(4, 0, "System"), p(600, 4, "csrss.exe"), p(900, 600, "notepad.exe")];
        assert!(refus(&liste[0], 99).is_some());
        assert!(refus(&liste[1], 99).is_some());
        assert!(refus(&liste[2], 99).unwrap().contains("critique"));
        assert_eq!(refus(&liste[3], 99), None, "un programme ordinaire se termine");
        assert!(refus(&p(601, 4, "LSASS.EXE"), 99).is_some(), "la casse ne compte pas");
    }

    #[test]
    fn neuradesk_et_ses_copies_ne_se_terminent_pas_mais_ses_programmes_oui() {
        assert!(refus(&p(100, 1, "chose.exe"), 100).is_some(), "notre pid, quel que soit le nom");
        assert!(refus(&p(200, 100, "neuradesk.exe"), 100).is_some(), "un processus de CEF");
        assert!(refus(&p(201, 1, "NeuraDesk-admin.exe"), 100).is_some());
        assert_eq!(refus(&p(300, 100, "ssh.exe"), 100), None, "un programme lancé par NeuraDesk reste permis");
    }

    #[test]
    fn terminer_un_processus_qui_n_existe_pas_dit_pourquoi() {
        assert!(terminer(0x7FFF_FFF0, 1).unwrap_err().contains("n'existe plus"));
    }

    #[test]
    fn terminer_refuse_notre_propre_processus() {
        // SAFETY : sans argument pointeur.
        let moi = unsafe { GetCurrentProcessId() };
        let creation = liste_fraiche().into_iter().find(|p| p.pid == moi).map_or(0, |p| p.creation);
        assert!(terminer(moi, creation).unwrap_err().contains("NeuraDesk"));
    }

    #[test]
    fn terminer_refuse_un_pid_dont_l_heure_de_creation_a_change() {
        // Un enfant que NOUS lançons : permis, mais avec une mauvaise heure de création, refusé.
        use std::os::windows::process::CommandExt;
        let mut enfant = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid = enfant.id();
        let creation = liste_fraiche().into_iter().find(|p| p.pid == pid).map(|p| p.creation).unwrap();
        let refuse = terminer(pid, creation + 1);
        assert!(refuse.unwrap_err().contains("autre processus"));
        assert!(enfant.try_wait().unwrap().is_none(), "le processus vit toujours");
        // Avec la bonne heure : il meurt.
        terminer(pid, creation).unwrap();
        assert!(enfant.wait().is_ok());
    }
}
