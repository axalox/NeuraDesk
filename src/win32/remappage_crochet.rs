//! **LE CROCHET DU REMAPPAGE DE TOUCHES** (lot 2, 2026-12-04) : le tuyau entre Windows et le
//! moteur pur de `remappage_touches`. Il n'a AUCUNE logique de décision : il traduit un événement
//! Windows en `Touche`, interroge le moteur, et applique la réponse selon le MODE.
//!
//! # Les trois modes (`Mode`)
//! * `Eteint` : tout passe, le moteur ne voit rien.
//! * `Observation` ⭐ **le défaut des essais** : le moteur raisonne comme en vrai (état, secours,
//!   règles) mais le crochet **n'avale RIEN et n'envoie RIEN** ; il écrit au journal (`diag`) ce
//!   qu'il AURAIT fait. C'est ce qui permet de vérifier les règles sans risquer le clavier.
//! * `Actif` : avale et envoie pour de bon.
//!
//! # Les protections (chacune a son test)
//! * ⛔ **Sur son propre fil** (même raison que `clic_molette_bureau` : un rendu qui s'arrête 500 ms
//!   dépasse `LowLevelHooksTimeout` et Windows retirerait le crochet — pour TOUT le système).
//! * ⛔ **Panne ouverte** : le corps du rappel est dans `catch_unwind` ; une panique ou un moteur
//!   verrouillé = l'événement PASSE (`CallNextHookEx`). Jamais de verrou bloquant dans le rappel :
//!   le moteur appartient au fil du crochet (`thread_local`), les ordres de l'extérieur arrivent
//!   par une file lue avec `try_lock`.
//! * ⛔ **Aucune boucle** : un événement INJECTÉ (`LLKHF_INJECTED` / `LLMHF_INJECTED`) ne va JAMAIS
//!   au moteur — donc ni les nôtres, ni ceux d'un autre outil. Nos envois portent aussi `MARQUE`.
//! * ⛔ **Couper relâche tout** : passer à `Eteint` depuis `Actif` envoie les relâchements de ce
//!   qui était tenu (`Moteur::desactiver`), sinon un Ctrl resterait enfoncé.
//! * La combinaison de secours (Ctrl+Maj+Alt+Échap) est dans le moteur, avant toute règle.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PostThreadMessageW, SetTimer, SetWindowsHookExW, SystemParametersInfoW,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, SPI_GETKEYBOARDDELAY,
    SPI_GETKEYBOARDSPEED, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::win32::remappage_enregistrement::{Evenement, EVENEMENTS_MAX};
use crate::win32::remappage_touches::{delai_systeme, intervalle_systeme, Bouton, Decision, Moteur, Regle, Sortie, Touche};

/// Signe de nos envois (`dwExtraInfo`) : « NDRM ».
pub const MARQUE: usize = 0x4E44_524D;
/// Le message qui réveille le fil pour qu'il lise la file des ordres.
const WM_ORDRES: u32 = WM_APP + 0x52;
const XBUTTON1: u16 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Mode {
    Eteint = 0,
    Observation = 1,
    Actif = 2,
}

impl Mode {
    fn depuis(v: u8) -> Mode {
        match v {
            2 => Mode::Actif,
            1 => Mode::Observation,
            _ => Mode::Eteint,
        }
    }
}

enum Ordre {
    Regles(Vec<Regle>),
    Mode(Mode),
}

static FIL: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU8 = AtomicU8::new(Mode::Eteint as u8);
/// La combinaison de secours vient de couper le moteur ; la boucle principale le lit (`secours`).
/// L'essai en ligne de commande écrit sur la sortie standard.
static ECHO: AtomicBool = AtomicBool::new(false);
/// ⭐ LA CAPTURE (pour l'éditeur de règles) : la prochaine touche ou le prochain bouton ENFONCÉ est
/// pris, AVALÉ (avec son relâchement) et rendu à l'interface — c'est ce qui permet de désigner la
/// touche Win, PrintScreen, X1 ou X2, que la page web ne voit pas.
static CAPTURE_ARMEE: AtomicBool = AtomicBool::new(false);
/// La touche prise (`coder`), 0 = rien.
static CAPTURE_PRISE: AtomicU32 = AtomicU32::new(0);
/// La touche dont le RELÂCHEMENT doit aussi être avalé (`coder`), 0 = rien.
static CAPTURE_A_AVALER: AtomicU32 = AtomicU32::new(0);
static SECOURS: AtomicBool = AtomicBool::new(false);
static ORDRES: Mutex<Vec<Ordre>> = Mutex::new(Vec::new());

/// Le pas de la minuterie des répétitions (ms). Windows l'arrondit à son tic (~15 ms) : la rafale
/// la plus rapide tient donc autour de 60 par seconde, quelle que soit la période demandée.
const PAS_MINUTERIE_MS: u32 = 10;

thread_local! {
    /// L'origine des dates du moteur.
    static DEPART: std::time::Instant = std::time::Instant::now();
    /// Identifiant de la minuterie armée (0 = aucune).
    static MINUTERIE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// ⛔ Le moteur n'existe QUE sur le fil du crochet : aucun verrou à prendre dans le rappel.
    static MOTEUR: RefCell<Moteur> = RefCell::new(Moteur::nouveau());
}

// ─── Le pur : traduire, décider du mode, préparer l'envoi ────────────────────

/// Une touche en entier non nul (pour les `Atomic`). PURE.
pub fn coder(touche: Touche) -> u32 {
    match touche {
        Touche::Clavier(vk) => (1 << 16) | u32::from(vk),
        Touche::Souris(Bouton::Milieu) => 2 << 16,
        Touche::Souris(Bouton::X1) => (2 << 16) | 1,
        Touche::Souris(Bouton::X2) => (2 << 16) | 2,
        Touche::Souris(Bouton::Gauche) => (2 << 16) | 3,
        Touche::Souris(Bouton::Droit) => (2 << 16) | 4,
    }
}

/// L'inverse de `coder` ; `None` pour 0 et pour tout ce qui n'en vient pas. PURE.
pub fn decoder(code: u32) -> Option<Touche> {
    match (code >> 16, code & 0xFFFF) {
        (1, vk) if (1..=0xFE).contains(&vk) => Some(Touche::Clavier(vk as u16)),
        (2, 0) => Some(Touche::Souris(Bouton::Milieu)),
        (2, 1) => Some(Touche::Souris(Bouton::X1)),
        (2, 2) => Some(Touche::Souris(Bouton::X2)),
        (2, 3) => Some(Touche::Souris(Bouton::Gauche)),
        (2, 4) => Some(Touche::Souris(Bouton::Droit)),
        _ => None,
    }
}

/// L'enregistrement d'une séquence est-il en cours ?
static ENREG_ARME: AtomicBool = AtomicBool::new(false);

/// Ce que l'enregistrement a noté, et les touches enfoncées PENDANT lui (seules celles-là sont
/// avalées au relâchement : une touche déjà tenue avant le départ garde son relâchement normal).
struct Enregistrement {
    evenements: Vec<Evenement>,
    enfoncees: Vec<Touche>,
}

static ENREG: Mutex<Enregistrement> = Mutex::new(Enregistrement { evenements: Vec::new(), enfoncees: Vec::new() });

/// Démarre l'enregistrement : jusqu'à `arreter_enregistrement`, clavier et boutons latéraux/milieu
/// sont NOTÉS et AVALÉS (ils n'atteignent aucune application). ⛔ Jamais les clics gauche et droit :
/// ce sont ceux du bouton « Arrêter ».
pub fn armer_enregistrement() {
    {
        let mut e = ENREG.lock().unwrap_or_else(|p| p.into_inner());
        e.evenements.clear();
        e.enfoncees.clear();
    }
    ENREG_ARME.store(true, Ordering::SeqCst);
    demarrer();
}

pub fn enregistrement_arme() -> bool {
    ENREG_ARME.load(Ordering::SeqCst)
}

/// Arrête l'enregistrement et rend ce qu'il a noté, avec l'heure de son dernier événement.
pub fn arreter_enregistrement() -> (Vec<Evenement>, u64) {
    ENREG_ARME.store(false, Ordering::SeqCst);
    let mut e = ENREG.lock().unwrap_or_else(|p| p.into_inner());
    e.enfoncees.clear();
    let evenements = std::mem::take(&mut e.evenements);
    let fin = evenements.iter().map(|x| x.ms).max().unwrap_or(0);
    (evenements, fin)
}

/// Note l'événement pendant un enregistrement. `true` = l'avaler. Ne bloque jamais le crochet.
fn enregistrer_evenement(touche: Touche, bas: bool) -> bool {
    if !ENREG_ARME.load(Ordering::Relaxed) || touche.est_clic_principal() {
        return false;
    }
    let Ok(mut e) = ENREG.try_lock() else { return false };
    if bas {
        if !e.enfoncees.contains(&touche) {
            e.enfoncees.push(touche);
            if e.evenements.len() < EVENEMENTS_MAX {
                e.evenements.push(Evenement { ms: maintenant_ms(), touche, bas: true });
            }
        }
        return true;
    }
    let Some(i) = e.enfoncees.iter().position(|t| *t == touche) else { return false };
    e.enfoncees.remove(i);
    if e.evenements.len() < EVENEMENTS_MAX {
        e.evenements.push(Evenement { ms: maintenant_ms(), touche, bas: false });
    }
    true
}

/// Arme la capture (lance le fil du crochet au besoin) : la prochaine touche enfoncée est prise.
pub fn armer_capture() {
    CAPTURE_PRISE.store(0, Ordering::SeqCst);
    CAPTURE_ARMEE.store(true, Ordering::SeqCst);
    demarrer();
}

pub fn desarmer_capture() {
    CAPTURE_ARMEE.store(false, Ordering::SeqCst);
}

pub fn capture_armee() -> bool {
    CAPTURE_ARMEE.load(Ordering::SeqCst)
}

/// La touche prise, UNE fois.
pub fn prendre_la_capture() -> Option<Touche> {
    decoder(CAPTURE_PRISE.swap(0, Ordering::SeqCst))
}

/// Un événement du clavier. `vk` : le code virtuel du crochet (gauche/droite distingués).
pub fn touche_du_clavier(vk: u32) -> Option<Touche> {
    (1..=0xFE).contains(&vk).then_some(Touche::Clavier(vk as u16))
}

/// Un événement de la souris : `Some((bouton, enfoncé))` pour gauche, droit, milieu, X1 et X2 — la
/// molette (rotation) et les déplacements ne sont jamais traduits. ⛔ Gauche et droit n'arrivent au
/// moteur que pour qu'il les refuse ou les remappe DANS un programme choisi (`Regle::verifier`) :
/// sans règle de clic, ils passent intacts.
pub fn bouton_de_souris(message: u32, mouse_data: u32) -> Option<(Touche, bool)> {
    let x = if (mouse_data >> 16) as u16 == XBUTTON1 { Bouton::X1 } else { Bouton::X2 };
    match message {
        WM_LBUTTONDOWN => Some((Touche::Souris(Bouton::Gauche), true)),
        WM_LBUTTONUP => Some((Touche::Souris(Bouton::Gauche), false)),
        WM_RBUTTONDOWN => Some((Touche::Souris(Bouton::Droit), true)),
        WM_RBUTTONUP => Some((Touche::Souris(Bouton::Droit), false)),
        WM_MBUTTONDOWN => Some((Touche::Souris(Bouton::Milieu), true)),
        WM_MBUTTONUP => Some((Touche::Souris(Bouton::Milieu), false)),
        WM_XBUTTONDOWN => Some((Touche::Souris(x), true)),
        WM_XBUTTONUP => Some((Touche::Souris(x), false)),
        _ => None,
    }
}

/// Le texte que le crochet écrit pour une décision : ⛔ jamais hors du mode `Actif` (en observation,
/// on note sans rien écrire). PURE.
pub fn texte_a_envoyer(mode: Mode, decision: &Decision) -> &str {
    match mode {
        Mode::Actif => &decision.texte,
        Mode::Eteint | Mode::Observation => "",
    }
}

/// Les événements d'un texte : pour chaque unité UTF-16 (un émoji en vaut deux), `(unité, relâché)`
/// appui puis relâchement. Le texte est écrit comme du Unicode, pas par des touches : il ne dépend pas
/// de la disposition du clavier. PURE.
pub fn evenements_du_texte(texte: &str) -> Vec<(u16, bool)> {
    texte.encode_utf16().flat_map(|unite| [(unite, false), (unite, true)]).collect()
}

/// Ce que le crochet FAIT d'une décision du moteur, selon le mode : `(avaler, à envoyer)`.
/// ⛔ Hors `Actif`, jamais d'avalement ni d'envoi. PURE.
pub fn appliquer(mode: Mode, decision: &Decision) -> (bool, Vec<Sortie>) {
    match mode {
        Mode::Actif => (decision.avaler, decision.sorties.clone()),
        Mode::Eteint | Mode::Observation => (false, Vec::new()),
    }
}

/// Les touches « étendues » : leur envoi doit porter `KEYEVENTF_EXTENDEDKEY`, sinon Windows prend
/// la touche du pavé numérique (Inser → Pav0, flèches → pavé…).
pub fn est_etendue(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D | 0x6F | 0x90 | 0xA3 | 0xA5)
}

/// Un envoi prêt à partir (sans appel Windows : testable).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Envoi {
    Clavier { vk: u16, etendue: bool, bas: bool },
    Souris { bouton: Bouton, bas: bool },
}

pub fn envoi_pour(sortie: Sortie) -> Envoi {
    match sortie.touche {
        Touche::Clavier(vk) => Envoi::Clavier { vk, etendue: est_etendue(vk), bas: sortie.bas },
        Touche::Souris(bouton) => Envoi::Souris { bouton, bas: sortie.bas },
    }
}

fn entree(envoi: Envoi) -> INPUT {
    match envoi {
        Envoi::Clavier { vk, etendue, bas } => {
            let mut flags = windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0);
            if etendue {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !bas {
                flags |= KEYEVENTF_KEYUP;
            }
            // SAFETY : appel Win32 pur, sans pointeur.
            let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
            let _ = KEYEVENTF_SCANCODE; // l'envoi se fait par code virtuel ET code de balayage
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARQUE },
                },
            }
        }
        Envoi::Souris { bouton, bas } => {
            let (flags, donnees) = match (bouton, bas) {
                (Bouton::Gauche, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (Bouton::Gauche, false) => (MOUSEEVENTF_LEFTUP, 0),
                (Bouton::Droit, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (Bouton::Droit, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (Bouton::Milieu, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (Bouton::Milieu, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (Bouton::X1, true) => (MOUSEEVENTF_XDOWN, u32::from(XBUTTON1)),
                (Bouton::X1, false) => (MOUSEEVENTF_XUP, u32::from(XBUTTON1)),
                (Bouton::X2, true) => (MOUSEEVENTF_XDOWN, 2),
                (Bouton::X2, false) => (MOUSEEVENTF_XUP, 2),
            };
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: donnees, dwFlags: flags, time: 0, dwExtraInfo: MARQUE },
                },
            }
        }
    }
}

fn entree_unicode((unite, relache): (u16, bool)) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if relache {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unite, dwFlags: flags, time: 0, dwExtraInfo: MARQUE },
        },
    }
}

/// Écrit `texte` (rien si vide) en une seule rafale d'envoi : les caractères restent dans l'ordre.
fn envoyer_texte(texte: &str) {
    if texte.is_empty() {
        return;
    }
    let entrees: Vec<INPUT> = evenements_du_texte(texte).into_iter().map(entree_unicode).collect();
    // SAFETY : le tableau vit pendant l'appel ; la taille est celle de `INPUT`.
    let envoyes = unsafe { SendInput(&entrees, std::mem::size_of::<INPUT>() as i32) };
    if (envoyes as usize) != entrees.len() {
        crate::diag!("[touches] SendInput (texte) : {envoyes} sur {}", entrees.len());
    }
}

fn envoyer(sorties: &[Sortie]) {
    if sorties.is_empty() {
        return;
    }
    let entrees: Vec<INPUT> = sorties.iter().map(|&s| entree(envoi_pour(s))).collect();
    // SAFETY : le tableau vit pendant l'appel ; la taille est celle de `INPUT`.
    let envoyes = unsafe { SendInput(&entrees, std::mem::size_of::<INPUT>() as i32) };
    if (envoyes as usize) != entrees.len() {
        crate::diag!("[touches] SendInput : {envoyes} sur {} (une fenêtre élevée bloque l'envoi ?)", entrees.len());
    }
}

// ─── L'API vers le reste de l'application ────────────────────────────────────

/// Remplace les règles du moteur (le chargement d'une configuration). Sans effet tant que le fil
/// n'est pas lancé : il les reçoit au démarrage.
pub fn definir_regles(regles: Vec<Regle>) {
    poster(Ordre::Regles(regles));
}

/// Change de mode. Lance le fil au premier passage hors de `Eteint`.
pub fn definir_mode(mode: Mode) {
    MODE.store(mode as u8, Ordering::SeqCst);
    if mode != Mode::Eteint {
        demarrer();
    }
    poster(Ordre::Mode(mode));
}

pub fn mode() -> Mode {
    Mode::depuis(MODE.load(Ordering::SeqCst))
}

/// `true` UNE fois après que la combinaison de secours a coupé le remappage (à prendre par frame).
pub fn secours() -> bool {
    SECOURS.swap(false, Ordering::SeqCst)
}

fn poster(ordre: Ordre) {
    ORDRES.lock().unwrap_or_else(|e| e.into_inner()).push(ordre);
    let fil = FIL.load(Ordering::SeqCst);
    if fil != 0 {
        // SAFETY : message sans pointeur vers un fil qui tourne.
        let _ = unsafe { PostThreadMessageW(fil, WM_ORDRES, WPARAM(0), LPARAM(0)) };
    }
}

fn demarrer() {
    if FIL.load(Ordering::SeqCst) != 0 {
        return;
    }
    let lance = std::thread::Builder::new().name("remappage-touches".into()).spawn(|| unsafe {
        FIL.store(GetCurrentThreadId(), Ordering::SeqCst);
        let clavier = SetWindowsHookExW(WH_KEYBOARD_LL, Some(rappel_clavier), None, 0);
        let souris = SetWindowsHookExW(WH_MOUSE_LL, Some(rappel_souris), None, 0);
        if clavier.is_err() || souris.is_err() {
            crate::diag!("[touches] crochet impossible : clavier {clavier:?}, souris {souris:?}");
        }
        poser_la_cadence();
        lire_les_ordres();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_ORDRES {
                lire_les_ordres();
            } else if msg.message == WM_TIMER {
                au_tic();
            }
        }
        if let Ok(c) = clavier {
            let _ = UnhookWindowsHookEx(c);
        }
        if let Ok(s) = souris {
            let _ = UnhookWindowsHookEx(s);
        }
    });
    if let Err(e) = lance {
        crate::diag!("[touches] fil impossible : {e}");
    }
}

/// Les millisecondes écoulées depuis le départ du fil.
fn maintenant_ms() -> u64 {
    DEPART.with(|d| d.elapsed().as_millis() as u64)
}

/// Lit le délai et la cadence de répétition du clavier dans Windows et les donne au moteur.
fn poser_la_cadence() {
    let (mut delai, mut vitesse) = (1u32, 31u32);
    // SAFETY : `delai` et `vitesse` vivent pendant l'appel et ont la taille d'un `u32` attendue.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETKEYBOARDDELAY,
            0,
            Some(&mut delai as *mut u32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SystemParametersInfoW(
            SPI_GETKEYBOARDSPEED,
            0,
            Some(&mut vitesse as *mut u32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    MOTEUR.with(|m| m.borrow_mut().definir_cadence(delai_systeme(delai), intervalle_systeme(vitesse)));
}

/// Arme la minuterie tant qu'une source tenue attend une répétition, la coupe sinon : un fil au
/// repos ne se réveille pas pour rien.
fn ajuster_la_minuterie() {
    let voulue = MOTEUR.with(|m| m.borrow().a_des_repetitions());
    let actuelle = MINUTERIE.with(|t| t.get());
    // SAFETY : minuterie de fil (sans fenêtre), créée et détruite sur CE fil.
    unsafe {
        if voulue && actuelle == 0 {
            MINUTERIE.with(|t| t.set(SetTimer(None, 0, PAS_MINUTERIE_MS, None)));
        } else if !voulue && actuelle != 0 {
            let _ = KillTimer(None, actuelle);
            MINUTERIE.with(|t| t.set(0));
        }
    }
}

/// Un tic de la minuterie : les répétitions dues, envoyées seulement en mode `Actif`.
fn au_tic() {
    lire_les_ordres();
    let sorties = MOTEUR.with(|m| m.borrow_mut().tic(maintenant_ms()));
    if mode() == Mode::Actif {
        envoyer(&sorties);
    }
    ajuster_la_minuterie();
}

/// Applique les ordres en attente. Appelée sur le fil du crochet, hors rappel, ET en tête de
/// rappel avec `try_lock` (jamais bloquante là).
fn lire_les_ordres() {
    let ordres: Vec<Ordre> = {
        let Ok(mut file) = ORDRES.try_lock() else { return };
        std::mem::take(&mut *file)
    };
    for ordre in ordres {
        match ordre {
            Ordre::Regles(regles) => MOTEUR.with(|m| m.borrow_mut().remplacer_regles(&regles)),
            Ordre::Mode(nouveau) => {
                let (relacher, activer) = transition(ENVOYAIT.load(Ordering::SeqCst), nouveau);
                // ⛔ Quitter `Actif` relâche ce qu'on a RÉELLEMENT pressé (jamais en observation :
                // rien n'y a été envoyé, un relâchement serait un envoi de trop).
                let sorties = MOTEUR.with(|m| m.borrow_mut().desactiver());
                if relacher {
                    envoyer(&sorties);
                }
                if activer {
                    MOTEUR.with(|m| m.borrow_mut().activer());
                }
                ENVOYAIT.store(nouveau == Mode::Actif, Ordering::SeqCst);
            }
        }
    }
    ajuster_la_minuterie();
}

/// Ce qu'un changement de mode demande : `(relâcher ce qui est tenu, rallumer le moteur)`. PURE.
/// On relâche seulement si on ENVOYAIT pour de bon (`etait_actif`) et qu'on cesse de le faire.
pub fn transition(etait_actif: bool, nouveau: Mode) -> (bool, bool) {
    (etait_actif && nouveau != Mode::Actif, nouveau != Mode::Eteint)
}

/// Le fil envoyait-il pour de bon (mode `Actif`) ? Sert à savoir si un changement doit relâcher.
static ENVOYAIT: AtomicBool = AtomicBool::new(false);

// ─── L'essai en ligne de commande ────────────────────────────────────────────

/// `neuradesk.exe --touches-observer <configuration> [secondes]`.
pub const DRAPEAU_OBSERVER: &str = "--touches-observer";
const SECONDES_PAR_DEFAUT: u64 = 30;
const SECONDES_MAX: u64 = 300;

/// La durée demandée, bornée. PURE.
pub fn secondes_demandees(texte: Option<&str>) -> u64 {
    texte.and_then(|t| t.trim().parse::<u64>().ok()).map_or(SECONDES_PAR_DEFAUT, |s| s.clamp(1, SECONDES_MAX))
}

/// ⭐ **L'ESSAI SANS RISQUE** : charge une configuration, pose le crochet en OBSERVATION (rien n'est
/// avalé ni envoyé) et affiche, pendant quelques secondes, ce que le moteur ferait de chaque
/// touche. S'exécute dans un processus à part, avant tout CEF : le dock n'est pas touché.
pub fn executer_si_demande() {
    let arguments: Vec<_> = std::env::args_os().collect();
    if arguments.get(1).and_then(|a| a.to_str()) != Some(DRAPEAU_OBSERVER) {
        return;
    }
    let texte = |i: usize| arguments.get(i).and_then(|a| a.to_str());
    let code = match texte(2) {
        Some(nom) => observer_en_ligne_de_commande(nom, secondes_demandees(texte(3))),
        None => {
            println!("usage : neuradesk.exe {DRAPEAU_OBSERVER} <configuration> [secondes]");
            2
        }
    };
    std::process::exit(code);
}

fn observer_en_ligne_de_commande(nom: &str, secondes: u64) -> i32 {
    let Some(dossier) = crate::win32::remappage_configs::dossier_ici() else {
        println!("dossier de configuration introuvable");
        return 2;
    };
    let config = match crate::win32::remappage_configs::charger(&dossier, nom) {
        Ok(c) => c,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    println!("configuration « {} » : {} règle(s), {} écartée(s)", config.nom, config.regles.len(), config.ecartees.len());
    for e in &config.ecartees {
        println!("  écartée : {e}");
    }
    println!("OBSERVATION pendant {secondes} s — rien n'est avalé ni envoyé. Secours : Ctrl+Maj+Alt+Échap.");
    ECHO.store(true, Ordering::Relaxed);
    definir_regles(config.regles);
    definir_mode(Mode::Observation);
    std::thread::sleep(std::time::Duration::from_secs(secondes));
    definir_mode(Mode::Eteint);
    std::thread::sleep(std::time::Duration::from_millis(200));
    println!("terminé");
    0
}

// ─── Les rappels ─────────────────────────────────────────────────────────────

/// Passe l'événement au suivant. TOUS les chemins du rappel finissent ici, sauf l'avalement.
unsafe fn suite(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Journalise : sur la sortie standard pour l'essai en ligne de commande, sinon au journal `diag`.
fn journaliser(message: &str) {
    if ECHO.load(Ordering::Relaxed) {
        println!("{message}");
    } else {
        crate::diag!("[touches] {message}");
    }
}

/// Le cœur commun aux deux rappels : `true` = avaler l'événement.
fn traiter(touche: Touche, bas: bool) -> bool {
    lire_les_ordres();
    // ⭐ L'enregistrement d'une séquence passe avant tout : il note et avale.
    if enregistrer_evenement(touche, bas) {
        return true;
    }
    // ⭐ La capture passe AVANT le moteur : la touche prise n'est ni remappée ni comptée.
    // ⛔ Jamais un clic gauche/droit : ce sont ceux de la page elle-même (« Annuler », un autre champ…).
    if bas && !touche.est_clic_principal() && CAPTURE_ARMEE.swap(false, Ordering::SeqCst) {
        CAPTURE_PRISE.store(coder(touche), Ordering::SeqCst);
        CAPTURE_A_AVALER.store(coder(touche), Ordering::SeqCst);
        return true;
    }
    if !bas && CAPTURE_A_AVALER.compare_exchange(coder(touche), 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        return true;
    }
    let mode = mode();
    if mode == Mode::Eteint {
        return false;
    }
    // ⭐ Le programme au premier plan, SEULEMENT si une règle en dépend (gardé tant que la fenêtre
    // ne change pas : voir `remappage_programme`).
    if MOTEUR.with(|m| m.borrow().a_des_portees()) {
        let programme = crate::win32::remappage_programme::au_premier_plan();
        MOTEUR.with(|m| m.borrow_mut().definir_programme(&programme));
    }
    MOTEUR.with(|m| m.borrow_mut().definir_temps(maintenant_ms()));
    let decision = MOTEUR.with(|m| m.borrow_mut().evenement(touche, bas));
    ajuster_la_minuterie();
    if decision.secours {
        SECOURS.store(true, Ordering::SeqCst);
        MODE.store(Mode::Eteint as u8, Ordering::SeqCst);
        ENVOYAIT.store(false, Ordering::SeqCst);
        journaliser("COMBINAISON DE SECOURS : remappage coupé");
    }
    if mode == Mode::Observation && (decision.avaler || !decision.sorties.is_empty() || !decision.texte.is_empty()) {
        journaliser(&format!(
            "observation : {} {} → avalerait={} enverrait={:?} texte={:?}",
            touche.nom(),
            if bas { "bas" } else { "haut" },
            decision.avaler,
            decision.sorties.iter().map(|s| format!("{}{}", s.touche.nom(), if s.bas { "↓" } else { "↑" })).collect::<Vec<_>>(),
            decision.texte
        ));
    }
    let (avaler, sorties) = appliquer(mode, &decision);
    // Le texte d'abord (« écris ceci, puis appuie sur Entrée ») : les touches suivent.
    envoyer_texte(texte_a_envoyer(mode, &decision));
    envoyer(&sorties);
    avaler
}

unsafe extern "system" fn rappel_clavier(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let avale = catch_unwind(AssertUnwindSafe(|| {
        if code < 0 {
            return false;
        }
        // SAFETY : pour un `code` ≥ 0, `lparam` pointe un `KBDLLHOOKSTRUCT` valide.
        let donnees = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if donnees.flags.0 & LLKHF_INJECTED.0 != 0 || donnees.dwExtraInfo == MARQUE {
            return false;
        }
        let bas = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => true,
            WM_KEYUP | WM_SYSKEYUP => false,
            _ => return false,
        };
        touche_du_clavier(donnees.vkCode).is_some_and(|t| traiter(t, bas))
    }))
    .unwrap_or(false);
    if avale {
        return LRESULT(1);
    }
    unsafe { suite(code, wparam, lparam) }
}

unsafe extern "system" fn rappel_souris(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let avale = catch_unwind(AssertUnwindSafe(|| {
        if code < 0 {
            return false;
        }
        // SAFETY : pour un `code` ≥ 0, `lparam` pointe un `MSLLHOOKSTRUCT` valide.
        let donnees = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if donnees.flags & LLMHF_INJECTED != 0 || donnees.dwExtraInfo == MARQUE {
            return false;
        }
        bouton_de_souris(wparam.0 as u32, donnees.mouseData).is_some_and(|(t, bas)| traiter(t, bas))
    }))
    .unwrap_or(false);
    if avale {
        return LRESULT(1);
    }
    unsafe { suite(code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::remappage_touches::lire_combinaison;

    fn k(nom: &str) -> Touche {
        Touche::depuis_nom(nom).unwrap()
    }

    fn decision_avalee() -> Decision {
        Decision {
            avaler: true,
            sorties: lire_combinaison("Ctrl").unwrap().into_iter().map(|touche| Sortie { touche, bas: true }).collect(),
            secours: false,
            ..Decision::default()
        }
    }

    /// ⛔ La garantie de l'observation : RIEN n'est avalé ni envoyé.
    #[test]
    fn hors_du_mode_actif_rien_n_est_avale_ni_envoye() {
        for mode in [Mode::Eteint, Mode::Observation] {
            assert_eq!(appliquer(mode, &decision_avalee()), (false, Vec::new()), "{mode:?}");
        }
        let (avaler, sorties) = appliquer(Mode::Actif, &decision_avalee());
        assert!(avaler && sorties.len() == 1);
    }

    #[test]
    fn un_texte_s_ecrit_en_unicode_et_jamais_hors_du_mode_actif() {
        // « é » : une unité ; « 😀 » : deux unités (paire de substitution) ; chaque unité, appui puis relâchement.
        assert_eq!(evenements_du_texte("é"), vec![(0xE9, false), (0xE9, true)]);
        assert_eq!(evenements_du_texte("😀").len(), 4);
        assert_eq!(evenements_du_texte("😀")[0].0, 0xD83D);
        assert!(evenements_du_texte("").is_empty());
        let d = Decision { texte: "ツ".to_string(), ..Decision::default() };
        assert_eq!(texte_a_envoyer(Mode::Actif, &d), "ツ");
        assert_eq!(texte_a_envoyer(Mode::Observation, &d), "");
        assert_eq!(texte_a_envoyer(Mode::Eteint, &d), "");
    }

    #[test]
    fn seuls_milieu_x1_et_x2_sont_traduits() {
        assert_eq!(bouton_de_souris(WM_MBUTTONDOWN, 0), Some((Touche::Souris(Bouton::Milieu), true)));
        assert_eq!(bouton_de_souris(WM_MBUTTONUP, 0), Some((Touche::Souris(Bouton::Milieu), false)));
        assert_eq!(bouton_de_souris(WM_XBUTTONDOWN, 1 << 16), Some((Touche::Souris(Bouton::X1), true)));
        assert_eq!(bouton_de_souris(WM_XBUTTONUP, 2 << 16), Some((Touche::Souris(Bouton::X2), false)));
        assert_eq!(bouton_de_souris(WM_LBUTTONDOWN, 0), Some((Touche::Souris(Bouton::Gauche), true)));
        assert_eq!(bouton_de_souris(WM_RBUTTONUP, 0), Some((Touche::Souris(Bouton::Droit), false)));
        // WM_MOUSEMOVE (0x200), WM_MOUSEWHEEL (0x20A), WM_MOUSEHWHEEL (0x20E)
        for autre in [0x200, 0x20A, 0x20E] {
            assert_eq!(bouton_de_souris(autre, 0), None, "{autre:#x}");
        }
    }

    #[test]
    fn les_touches_etendues_portent_le_drapeau() {
        for nom in ["Inser", "Suppr", "Gauche", "Haut", "RCtrl", "RAlt", "LWin", "Menu", "PageBas", "Fin"] {
            let Touche::Clavier(vk) = k(nom) else { unreachable!() };
            assert!(est_etendue(vk), "{nom}");
        }
        for nom in ["A", "LCtrl", "LMaj", "Espace", "F5", "Pav0", "Entrée"] {
            let Touche::Clavier(vk) = k(nom) else { unreachable!() };
            assert!(!est_etendue(vk), "{nom}");
        }
    }

    #[test]
    fn un_envoi_dit_ce_qu_il_est() {
        assert_eq!(envoi_pour(Sortie { touche: k("RCtrl"), bas: true }), Envoi::Clavier { vk: 0xA3, etendue: true, bas: true });
        assert_eq!(envoi_pour(Sortie { touche: k("X2"), bas: false }), Envoi::Souris { bouton: Bouton::X2, bas: false });
        assert_eq!(touche_du_clavier(0), None);
        assert_eq!(touche_du_clavier(0xFF), None);
        assert_eq!(touche_du_clavier(0x41), Some(Touche::Clavier(0x41)));
    }

    /// Les deux rappels doivent : être dans `catch_unwind`, ignorer l'injecté et leur marque, et
    /// finir par `CallNextHookEx` (l'avalement est le SEUL autre chemin).
    #[test]
    fn les_rappels_tombent_ouverts_et_ignorent_l_injecte() {
        let source = include_str!("remappage_crochet.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        for rappel in ["unsafe extern \"system\" fn rappel_clavier", "unsafe extern \"system\" fn rappel_souris"] {
            let debut = code.find(rappel).unwrap();
            let fin = code[debut..].find("\n}\n").unwrap() + debut;
            let corps = &code[debut..fin];
            assert!(corps.contains("catch_unwind"), "{rappel} : pas de catch_unwind");
            assert!(corps.contains("unwrap_or(false)"), "{rappel} : une panique doit laisser passer");
            assert!(corps.contains("INJECTED") && corps.contains("MARQUE"), "{rappel} : l'injecté doit passer");
            assert!(corps.trim_end().ends_with("unsafe { suite(code, wparam, lparam) }"), "{rappel} : doit finir par la suite");
            assert_eq!(corps.matches("LRESULT(1)").count(), 1, "{rappel} : un seul avalement");
        }
        // Aucun verrou bloquant dans le chemin du rappel.
        let traiter = &code[code.find("fn traiter").unwrap()..code.find("unsafe extern \"system\" fn rappel_clavier").unwrap()];
        assert!(!traiter.contains(".lock()"), "verrou bloquant dans le rappel");
    }

    #[test]
    fn quitter_le_mode_actif_relache_et_jamais_en_observation() {
        assert_eq!(transition(true, Mode::Eteint), (true, false));
        assert_eq!(transition(true, Mode::Observation), (true, true));
        assert_eq!(transition(true, Mode::Actif), (false, true));
        // Rien n'a été envoyé en observation : aucun relâchement à inventer.
        assert_eq!(transition(false, Mode::Eteint), (false, false));
        assert_eq!(transition(false, Mode::Observation), (false, true));
        assert_eq!(transition(false, Mode::Actif), (false, true));
    }

    #[test]
    fn la_duree_de_l_essai_est_bornee() {
        assert_eq!(secondes_demandees(None), 30);
        assert_eq!(secondes_demandees(Some("abc")), 30);
        assert_eq!(secondes_demandees(Some("0")), 1);
        assert_eq!(secondes_demandees(Some("10")), 10);
        assert_eq!(secondes_demandees(Some("99999")), 300);
    }

    /// L'essai en ligne de commande ne peut JAMAIS envoyer ni avaler : il ne pose que `Observation`.
    #[test]
    fn l_essai_en_ligne_de_commande_reste_en_observation() {
        let source = include_str!("remappage_crochet.rs");
        let essai = &source[source.find("fn observer_en_ligne_de_commande").unwrap()..source.find("// ─── Les rappels").unwrap()];
        assert!(essai.contains("Mode::Observation") && !essai.contains("Mode::Actif"));
    }

    #[test]
    fn le_codage_des_touches_fait_l_aller_retour() {
        for nom in ["A", "F13", "RCtrl", "Échap", "X1", "X2", "Milieu", "ClicGauche", "ClicDroit", "VK3F"] {
            let t = k(nom);
            assert_ne!(coder(t), 0, "{nom}");
            assert_eq!(decoder(coder(t)), Some(t), "{nom}");
        }
        for invalide in [0, 1, 0xFFFF, 3 << 16, (1 << 16) | 0xFF, 1 << 16, (2 << 16) | 9] {
            assert_eq!(decoder(invalide), None, "{invalide:#x}");
        }
    }

    /// La capture prend la touche AVANT le moteur et avale aussi son relâchement.
    #[test]
    fn la_capture_passe_avant_le_moteur() {
        let source = include_str!("remappage_crochet.rs");
        let traiter = &source[source.find("fn traiter").unwrap()..source.find("unsafe extern \"system\" fn rappel_clavier").unwrap()];
        let capture = traiter.find("CAPTURE_ARMEE").unwrap();
        assert!(capture < traiter.find("MOTEUR.with").unwrap(), "la capture doit précéder le moteur");
        assert!(traiter.contains("CAPTURE_A_AVALER"), "le relâchement de la touche prise doit être avalé");
    }

    #[test]
    fn la_marque_est_stable() {
        assert_eq!(MARQUE, 0x4E44_524D);
        assert_eq!(Mode::depuis(Mode::Actif as u8), Mode::Actif);
        assert_eq!(Mode::depuis(99), Mode::Eteint);
    }
}
