//! **QUI RÉSERVE LA MÉMOIRE QUE L'ALLOCATEUR RUST NE VOIT PAS ?** — diagnostic, désactivé par
//! défaut : la fonctionnalité Cargo `trace-valloc` n'est pas dans le binaire livré.
//!
//! Écrit le 2026-12-06. La sonde `ou_va_la_memoire` montre des blocs de 30 à 128 Mo dans le
//! processus principal, et `alloc_trace` prouve (par l'adresse) que ~300 Mo résidents n'y
//! passent PAS : ils viennent d'un `VirtualAlloc` direct — Chromium (PartitionAlloc), le pilote
//! graphique ou une bibliothèque native. Ce module crochète `ntdll!NtAllocateVirtualMemory`
//! (le point où aboutissent `VirtualAlloc`, `HeapAlloc` et les pilotes) avec MinHook.
//!
//! **TROIS RÈGLES, TOUTES DE SÉCURITÉ** — un crochet sur l'allocation de pages est le pire
//! endroit où se tromper :
//! 1. Le détour **ne résout aucun symbole** et n'alloue pas de mémoire Rust : il copie des
//!    adresses dans un anneau STATIQUE. Résoudre un nom sous le verrou du chargeur peut bloquer.
//! 2. La réentrance est gardée par un tableau statique d identifiants de fil (PAS de `thread_local`).
//! 3. Un fil à part nomme les modules et écrit le journal.
//!
//! `NEURADESK_TRACE_VALLOC=1` (+ `NEURADESK_TRACE_VSEUIL`, en octets, 4 Mo par défaut), journal
//! `NEURADESK_DIAG=1`. Chaque ligne : taille, adresse, protection, puis la pile en `module+RVA`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

const PROFONDEUR: usize = 14;
const CAPACITE: usize = 3000;
const SEUIL_DEFAUT: usize = 4 * 1024 * 1024;
/// `ProcessHandle` du processus courant (`NtCurrentProcess()`).
const PROCESSUS_COURANT: isize = -1;

struct Evenement {
    pret: AtomicBool,
    taille: AtomicUsize,
    adresse: AtomicUsize,
    /// `type << 32 | protection`
    drapeaux: AtomicUsize,
    pile: [AtomicUsize; PROFONDEUR],
}

#[allow(clippy::declare_interior_mutable_const)]
const VIDE: Evenement = Evenement {
    pret: AtomicBool::new(false),
    taille: AtomicUsize::new(0),
    adresse: AtomicUsize::new(0),
    drapeaux: AtomicUsize::new(0),
    pile: [const { AtomicUsize::new(0) }; PROFONDEUR],
};
static ANNEAU: [Evenement; CAPACITE] = [VIDE; CAPACITE];
static SUIVANT: AtomicUsize = AtomicUsize::new(0);
static SEUIL: AtomicUsize = AtomicUsize::new(SEUIL_DEFAUT);
/// La fonction d'origine (la « trampoline » de MinHook).
static ORIGINALE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Celle de `NtAllocateVirtualMemoryEx` (`VirtualAlloc2`) : les blocs `PAGE_TARGETS_INVALID` (0x404)
/// n'apparaissaient PAS avec le seul premier crochet — mesuré.
static ORIGINALE_EX: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// ⛔ **PAS DE `thread_local!` ICI.** `NtAllocateVirtualMemoryEx` est aussi appelée par le CHARGEUR
/// pendant la création d'un fil, avant que son TLS statique soit prêt : lire un `thread_local` à ce
/// moment déréférence un pointeur nul (violation d'accès à 0,1 s du lancement, mesuré). Le garde de
/// réentrance est donc un tableau statique d'identifiants de fil.
const FILS_MAX: usize = 64;
static EN_COURS: [AtomicU32; FILS_MAX] = [const { AtomicU32::new(0) }; FILS_MAX];

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn RtlCaptureStackBackTrace(sauter: u32, nombre: u32, cadres: *mut *mut c_void, hachage: *mut u32) -> u16;
}

type FonctionNt = unsafe extern "system" fn(isize, *mut *mut c_void, usize, *mut usize, u32, u32) -> i32;

/// Le détour de `NtAllocateVirtualMemory` : appelle l'original, puis note les gros succès.
unsafe extern "system" fn detour(processus: isize, base: *mut *mut c_void, zeros: usize, taille: *mut usize, type_: u32, protection: u32) -> i32 {
    let originale = ORIGINALE.load(Ordering::Acquire);
    // SAFETY : `ORIGINALE` est posée AVANT l'activation du crochet (voir `init`).
    let appeler: FonctionNt = unsafe { std::mem::transmute(originale) };
    let etat = unsafe { appeler(processus, base, zeros, taille, type_, protection) };
    if etat >= 0 && processus == PROCESSUS_COURANT && !taille.is_null() && !base.is_null() {
        let octets = unsafe { *taille };
        if octets >= SEUIL.load(Ordering::Relaxed) {
            noter(unsafe { *base } as usize, octets, type_, protection);
        }
    }
    etat
}

type FonctionNtEx = unsafe extern "system" fn(isize, *mut *mut c_void, *mut usize, u32, u32, *mut c_void, u32) -> i32;

/// Le détour de `NtAllocateVirtualMemoryEx` : même rôle que [`detour`].
unsafe extern "system" fn detour_ex(processus: isize, base: *mut *mut c_void, taille: *mut usize, type_: u32, protection: u32, etendus: *mut c_void, nombre: u32) -> i32 {
    // SAFETY : `ORIGINALE_EX` est posée AVANT l'activation du crochet (voir `init`).
    let appeler: FonctionNtEx = unsafe { std::mem::transmute(ORIGINALE_EX.load(Ordering::Acquire)) };
    let etat = unsafe { appeler(processus, base, taille, type_, protection, etendus, nombre) };
    if etat >= 0 && processus == PROCESSUS_COURANT && !taille.is_null() && !base.is_null() {
        let octets = unsafe { *taille };
        if octets >= SEUIL.load(Ordering::Relaxed) {
            noter(unsafe { *base } as usize, octets, type_ | 0x8000_0000, protection);
        }
    }
    etat
}

fn noter(adresse: usize, octets: usize, type_: u32, protection: u32) {
    // SAFETY : lit le TEB, sans TLS ni allocation.
    let fil = unsafe { GetCurrentThreadId() };
    // Ce fil est déjà dedans (réentrance) : on laisse passer sans noter.
    if EN_COURS.iter().any(|c| c.load(Ordering::Relaxed) == fil) {
        return;
    }
    let Some(case) = EN_COURS.iter().find(|c| c.compare_exchange(0, fil, Ordering::AcqRel, Ordering::Relaxed).is_ok()) else {
        return;
    };
    let rang = SUIVANT.fetch_add(1, Ordering::Relaxed);
    if rang < CAPACITE {
        let e = &ANNEAU[rang];
        let mut cadres = [std::ptr::null_mut::<c_void>(); PROFONDEUR];
        // SAFETY : écrit au plus `PROFONDEUR` pointeurs dans `cadres`.
        let n = unsafe { RtlCaptureStackBackTrace(1, PROFONDEUR as u32, cadres.as_mut_ptr(), std::ptr::null_mut()) } as usize;
        for (i, c) in cadres.iter().enumerate() {
            e.pile[i].store(if i < n { *c as usize } else { 0 }, Ordering::Relaxed);
        }
        e.taille.store(octets, Ordering::Relaxed);
        e.adresse.store(adresse, Ordering::Relaxed);
        e.drapeaux.store(((type_ as usize) << 32) | protection as usize, Ordering::Relaxed);
        e.pret.store(true, Ordering::Release);
    }
    case.store(0, Ordering::Release);
}

/// Un module de la pile est-il « du système » (sans intérêt pour dire QUI a demandé) ? PUR.
fn est_systeme(chemin: &str) -> bool {
    let nom = chemin.rsplit(['\\', '/']).next().unwrap_or(chemin).to_ascii_lowercase();
    matches!(nom.as_str(), "ntdll.dll" | "kernelbase.dll" | "kernel32.dll")
}

/// `module+RVA` d'une adresse (hors du détour : le fil d'écriture seul l'appelle).
fn nommer(adresse: usize) -> String {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
    let mut module = HMODULE::default();
    let ok = unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(adresse as *const u16), &mut module) };
    if ok.is_err() || module.0.is_null() {
        return format!("?+{adresse:x}");
    }
    let mut tampon = [0u16; 260];
    let n = unsafe { GetModuleFileNameW(Some(module), &mut tampon) } as usize;
    let chemin = String::from_utf16_lossy(&tampon[..n.min(tampon.len())]);
    let nom = chemin.rsplit(['\\', '/']).next().unwrap_or("?");
    format!("{nom}{}+{:x}", if est_systeme(&chemin) { "(sys)" } else { "" }, adresse - module.0 as usize)
}

/// Le fil qui écrit : réveillé toutes les secondes, il journalise les événements prêts.
fn fil_d_ecriture() {
    let mut deja = 0usize;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let fin = SUIVANT.load(Ordering::Relaxed).min(CAPACITE);
        while deja < fin {
            let e = &ANNEAU[deja];
            if !e.pret.load(Ordering::Acquire) {
                break;
            }
            let pile: Vec<String> = e.pile.iter().map(|a| a.load(Ordering::Relaxed)).take_while(|a| *a != 0).map(nommer).collect();
            let d = e.drapeaux.load(Ordering::Relaxed);
            crate::diag!("[valloc] #{deja} {} octets @0x{:x} type=0x{:x} prot=0x{:x} : {}", e.taille.load(Ordering::Relaxed), e.adresse.load(Ordering::Relaxed), d >> 32, d & 0xffff_ffff, pile.join(" <- "));
            deja += 1;
        }
    }
}

/// À appeler tôt dans `main`, après `diag::init`. Sans `NEURADESK_TRACE_VALLOC`, ne fait rien.
pub fn init() {
    if std::env::var_os("NEURADESK_TRACE_VALLOC").is_none() {
        return;
    }
    if let Some(seuil) = std::env::var("NEURADESK_TRACE_VSEUIL").ok().and_then(|v| v.trim().parse::<usize>().ok()) {
        SEUIL.store(seuil, Ordering::Relaxed);
    }
    // SAFETY : `detour` a la signature exacte de `NtAllocateVirtualMemory`.
    let cible = unsafe { minhook::MinHook::create_hook_api("ntdll.dll", "NtAllocateVirtualMemory", detour as *mut c_void) };
    match cible {
        Ok(originale) => {
            ORIGINALE.store(originale, Ordering::Release);
            // Le crochet « Ex » est facultatif (absent des vieux Windows) : son échec n'arrête rien.
            match unsafe { minhook::MinHook::create_hook_api("ntdll.dll", "NtAllocateVirtualMemoryEx", detour_ex as *mut c_void) } {
                Ok(ex) => ORIGINALE_EX.store(ex, Ordering::Release),
                Err(e) => crate::diag!("[valloc] pas de crochet sur NtAllocateVirtualMemoryEx : {e:?}"),
            }
            // ⛔ `enable_hook(originale)` rend MH_ERROR_NOT_CREATED (mesuré) : il attend l'adresse de la
            // CIBLE, que `create_hook_api` ne rend pas. Un seul crochet existe : `enable_all_hooks`.
            if let Err(e) = unsafe { minhook::MinHook::enable_all_hooks() } {
                crate::diag!("[valloc] activation du crochet refusée : {e:?}");
                return;
            }
            let _ = std::thread::Builder::new().name("valloc-trace".into()).spawn(fil_d_ecriture);
            crate::diag!("[valloc] crochet posé sur NtAllocateVirtualMemory, seuil {} octets", SEUIL.load(Ordering::Relaxed));
        }
        Err(e) => crate::diag!("[valloc] crochet impossible : {e:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modules_du_systeme_sont_reconnus_par_leur_nom() {
        assert!(est_systeme(r"C:\Windows\System32\ntdll.dll"));
        assert!(est_systeme(r"C:\Windows\System32\KERNELBASE.dll"));
        assert!(!est_systeme(r"C:\ndwork\cef\libcef.dll"));
        assert!(!est_systeme(r"C:\Windows\System32\DriverStore\nvwgf2umx.dll"));
    }
}
