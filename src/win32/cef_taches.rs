//! **LE DASH « GESTIONNAIRE DE TÂCHES »** — la liste des processus (voir `win32::gestionnaire_taches`,
//! qui relève, et `assets/popups/taches.html`). Idée venue de WinRust (`rtaskmgr-win32`,
//! <https://github.com/HuhDept/WinRust>, Apache-2.0).
//!
//! Un PANNEAU, comme la Recherche dont il reprend la structure : il remplit la zone libre du dock.
//!
//! Actions reçues (`"taches/<verbe>/…"`) :
//! - `ready` — la page a chargé ;
//! - `close` ;
//! - `terminer/<pid>` — **ne termine RIEN** : demande une CONFIRMATION (voir [`prendre_demande`],
//!   que `app::run` relève, puis `cef_confirm::Confirmed::TerminerProcessus`). La page n'envoie que
//!   le `pid` ; le nom et l'heure de création sont ceux du DERNIER RELEVÉ, côté Rust ;
//! - `arbre/<pid>` — de même pour l'arborescence (`Confirmed::TerminerArborescence`) ;
//! - `suspendre/<pid>/<création>`, `reprendre/<pid>/<création>`, `priorite/<pid>/<création>/<niveau>`
//!   — sans confirmation (réversibles) : la création affichée voyage EN CHAÎNE (elle dépasse 2^53) ;
//! - `vue/<processus|ports|demarrage>` ;
//! - `demarrage/<identifiant>/<activer|desactiver>` — voir `win32::cef_taches_demarrage`.
//!
//! ⛔ **LA LISTE N'EST RELEVÉE QUE PANNEAU OUVERT** : `refresh_if_visible` renouvelle la demande à
//! chaque frame, et le fil de `gestionnaire_taches` s'arrête quand elle expire.

use std::cell::{Cell, RefCell};

use serde_json::json;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::actions_processus;
use crate::win32::cef_taches_demarrage as vue_demarrage;
use crate::win32::connexions::Connexion;
use crate::win32::gestionnaire_taches::{self, Processus};

thread_local! {
    static SLOT: PopupSlot = const { PopupSlot::new() };
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// La clé du dernier `window.setState(...)` émis — vidée à l'ouverture ET au `ready`.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Le numéro du dernier relevé reçu par la PAGE (vidé à son `ready` : rechargée, elle a tout oublié).
    static VU: Cell<u32> = const { Cell::new(0) };
    /// La demande de terminaison en attente de CONFIRMATION : `(pid, heure de création, nom)`.
    static DEMANDE: RefCell<Option<(u32, u64, String)>> = const { RefCell::new(None) };
    /// De même pour une arborescence : `(question, cibles (pid, création))`.
    static DEMANDE_ARBRE: RefCell<Option<(String, Vec<(u32, u64)>)>> = const { RefCell::new(None) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefTachesWindow"),
    window_title: w!("NeuraDesk — Gestionnaire de tâches"),
    html_file: "taches.html",
    wndproc: Some(wndproc),
    // PANNEAU — même famille que la recherche.
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

fn masquer_les_voisins() {
    crate::win32::cef_dash::hide_if_visible();
    crate::win32::cef_settings::hide_if_visible();
    crate::win32::cef_notes::hide_if_visible();
    crate::win32::cef_image_editor::hide_if_visible();
    crate::win32::cef_calendar_applet::hide_if_visible();
    crate::win32::cef_clipboard::hide_if_visible();
    crate::win32::cef_surveillance::hide_if_visible();
    crate::win32::cef_scanner::hide_if_visible();
    crate::win32::cef_shaders::hide_if_visible();
    crate::win32::cef_lueurs::hide_if_visible();
    crate::win32::cef_textures::hide_if_visible();
    crate::win32::cef_moniteur::hide_if_visible();
    crate::win32::cef_ssh::hide_if_visible();
    crate::win32::cef_terminal::hide_if_visible();
    crate::win32::cef_minuteur::hide_if_visible();
    crate::win32::cef_calculatrice::hide_if_visible();
    crate::win32::cef_recherche::hide_if_visible();
    crate::win32::cef_automatisations::hide_if_visible();
    crate::win32::bandeau::hide_if_visible();
    crate::win32::cef_meteo::hide_if_visible();
    crate::win32::cef_aide::hide_if_visible();
    crate::win32::cef_fonctionnement::hide_if_visible();
    crate::win32::cef_ftp::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("taches")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    VU.with(|v| v.set(0));
    DEMANDE.with(|d| *d.borrow_mut() = None);
    DEMANDE_ARBRE.with(|d| *d.borrow_mut() = None);
    // Le panneau ne montre JAMAIS l'ancien relevé : le fil en fait un neuf dans la seconde.
    gestionnaire_taches::oublier();
    vue_demarrage::rouvrir();
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
}

/// À chaque frame : renouvelle la demande de relevé et verse dans la page ce qui est NOUVEAU.
pub fn refresh_if_visible() {
    if !cef_popup::is_visible(&SLOT) {
        return;
    }
    gestionnaire_taches::demander();
    push_state();
    if let Some(liste) = vue_demarrage::prendre_liste() {
        cef_popup::execute_js(&SLOT, &format!("window.taches && window.taches.demarrage({liste})"));
    }
    if let Some((numero, liste)) = gestionnaire_taches::depuis(VU.with(Cell::get)) {
        VU.with(|v| v.set(numero));
        cef_popup::execute_js(&SLOT, &format!("window.taches && window.taches.releve({})", vers_la_page(numero, &liste)));
        let connexions = gestionnaire_taches::connexions();
        if !connexions.is_empty() {
            cef_popup::execute_js(&SLOT, &format!("window.taches && window.taches.ports({})", ports_vers_la_page(&connexions, &liste)));
        }
    }
}

/// `[protocole, adresse, port, adresse distante, port distant, état, pid, nom]` par connexion.
fn ports_vers_la_page(connexions: &[Connexion], liste: &[Processus]) -> serde_json::Value {
    let noms: std::collections::HashMap<u32, &str> = liste.iter().map(|p| (p.pid, p.nom.as_str())).collect();
    connexions
        .iter()
        .map(|c| {
            let (distant, port_distant) = c.distant.map_or((String::new(), 0), |(a, p)| (a.to_string(), p));
            json!([c.protocole, c.local.to_string(), c.port, distant, port_distant, c.etat, c.pid, noms.get(&c.pid).copied().unwrap_or("")])
        })
        .collect()
}

/// Le relevé tel que la page le lit : une ligne par processus,
/// `[pid, nom, cpu, mémoire, fils, accès, création, priorité, suspendu]`.
/// Le JSON passe par `serde_json` (un nom de processus peut porter n'importe quoi).
fn vers_la_page(numero: u32, liste: &[Processus]) -> serde_json::Value {
    let lignes: Vec<serde_json::Value> = liste
        .iter()
        .map(|p| {
            json!([
                p.pid,
                p.nom,
                (f64::from(p.cpu) * 10.0).round() / 10.0,
                p.memoire,
                p.fils,
                p.acces,
                p.creation.to_string(),
                actions_processus::nom_de_priorite(p.priorite),
                actions_processus::est_suspendu(p.pid, p.creation),
            ])
        })
        .collect();
    json!({ "numero": numero, "processus": lignes })
}

fn push_state() {
    let payload = json!({ "contentScale": CONTENT_SCALE.with(Cell::get) }).to_string();
    if PAYLOAD.with(|p| p.borrow().as_deref() == Some(payload.as_str())) {
        return;
    }
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    PAYLOAD.with(|p| *p.borrow_mut() = Some(payload));
}

/// Dit quelque chose à l'utilisateur dans la page (un refus, ou le résultat d'une terminaison).
pub fn signaler(message: &str, erreur: bool) {
    let charge = json!({ "texte": message, "erreur": erreur });
    cef_popup::execute_js(&SLOT, &format!("window.taches && window.taches.message({charge})"));
}

/// La demande de terminaison posée par la page, UNE fois : `(pid, heure de création, nom)`.
/// `app::run` l'ouvre en confirmation.
pub fn prendre_demande() -> Option<(u32, u64, String)> {
    DEMANDE.with(|d| d.borrow_mut().take())
}

/// La page a demandé à terminer `pid` : refusé d'avance si c'est interdit, sinon mis en attente.
fn demander_la_terminaison(pid: u32) {
    let Some(processus) = gestionnaire_taches::retrouver(pid) else {
        signaler("Ce processus n'est plus dans la liste.", true);
        return;
    };
    // SAFETY : sans argument pointeur.
    let moi = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    if let Some(raison) = gestionnaire_taches::refus(&processus, moi) {
        signaler(&raison, true);
        return;
    }
    DEMANDE.with(|d| *d.borrow_mut() = Some((processus.pid, processus.creation, processus.nom)));
}

/// L'arbre de `pid` : refusé d'avance si interdit, sinon mis en attente de confirmation.
fn demander_l_arbre(pid: u32) {
    let Some(processus) = gestionnaire_taches::retrouver(pid) else {
        signaler("Ce processus n'est plus dans la liste.", true);
        return;
    };
    match actions_processus::preparer_arbre(pid, processus.creation) {
        Ok(arbre) => {
            let cibles = arbre.iter().map(|p| (p.pid, p.creation)).collect();
            DEMANDE_ARBRE.with(|d| *d.borrow_mut() = Some((actions_processus::question(&arbre), cibles)));
        }
        Err(raison) => signaler(&raison, true),
    }
}

pub fn prendre_demande_arbre() -> Option<(String, Vec<(u32, u64)>)> {
    DEMANDE_ARBRE.with(|d| d.borrow_mut().take())
}

/// Une action sans confirmation : faite tout de suite, son résultat dit dans la page.
fn agir(pid: &str, creation: &str, fait: &str, action: impl FnOnce(u32, u64) -> Result<(), String>) {
    let (Ok(pid), Ok(creation)) = (pid.parse::<u32>(), creation.parse::<u64>()) else {
        crate::diag!("[taches] processus illisible : {pid:?} {creation:?}");
        return;
    };
    match action(pid, creation) {
        Ok(()) => signaler(fait, false),
        Err(raison) => signaler(&raison, true),
    }
}

/// Harnais (`NEURADESK_DEBUG_TERMINER=<pid>`) : fait EXACTEMENT ce que fait le verbe `terminer/<pid>`
/// de la page — refus d'avance, sinon demande de confirmation. Aucune entrée réelle.
pub fn debug_demander_la_terminaison(pid: u32) {
    demander_la_terminaison(pid);
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("taches/") else {
            crate::diag!("[taches] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["ready"] => {
                // Page neuve : elle montre les processus. Sinon elle garde sa vue d'une ouverture à l'autre.
                gestionnaire_taches::montrer_les_ports(false);
                vue_demarrage::montrer(false);
                PAYLOAD.with(|c| *c.borrow_mut() = None);
                VU.with(|v| v.set(0));
            }
            ["close"] => cef_popup::fermer_par_geste(&SLOT),
            ["terminer", pid] => match pid.parse::<u32>() {
                Ok(pid) => demander_la_terminaison(pid),
                Err(_) => crate::diag!("[taches] pid illisible : {action:?}"),
            },
            ["arbre", pid] => match pid.parse::<u32>() {
                Ok(pid) => demander_l_arbre(pid),
                Err(_) => crate::diag!("[taches] pid illisible : {action:?}"),
            },
            ["suspendre", pid, creation] => agir(pid, creation, "Processus suspendu.", actions_processus::suspendre),
            ["reprendre", pid, creation] => agir(pid, creation, "Processus repris.", actions_processus::reprendre),
            ["priorite", pid, creation, niveau] => {
                agir(pid, creation, "Priorité changée.", |p, c| actions_processus::regler_priorite(p, c, niveau))
            }
            ["vue", vue] => {
                gestionnaire_taches::montrer_les_ports(*vue == "ports");
                vue_demarrage::montrer(*vue == "demarrage");
                VU.with(|v| v.set(0));
            }
            ["demarrage", id, voulu] => match vue_demarrage::regler(id, voulu) {
                Ok(fait) => signaler(fait, false),
                Err(raison) => signaler(&raison, true),
            },
            _ => crate::diag!("[taches] action inconnue : {action:?}"),
        }
    }
}

pub fn hide_if_focus_elsewhere() {
    cef_popup::hide_if_focus_elsewhere(&SLOT);
}

pub fn hide_if_visible() {
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX listes à tenir
/// (`NEURADESK_DEBUG_OPEN=taches`).
pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    const PAGE: &str = include_str!("../../assets/popups/taches.html");

    /// Les verbes que `dispatch_actions` accepte — même lecture que `cef_recherche::tests`.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_taches.rs");
        source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source)
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("//"))
            .filter_map(|l| {
                let reste = l.strip_prefix("[\"")?;
                let (verbe, fin) = reste.split_once('"')?;
                matches!(fin.chars().next(), Some(']') | Some(',')).then(|| verbe.to_string())
            })
            .collect()
    }

    fn verbes_de_la_page() -> Vec<String> {
        PAGE.match_indices("go(")
            .filter_map(|(i, _)| {
                let reste = &PAGE[i + 3..];
                let guillemet = reste.chars().next().filter(|c| *c == '"' || *c == '\'')?;
                reste[1..].split(guillemet).next().map(str::to_string)
            })
            .collect()
    }

    #[test]
    fn la_page_et_le_dispatch_acceptent_les_memes_verbes() {
        let mut page = verbes_de_la_page();
        let mut rust = verbes_du_dispatch();
        page.sort();
        page.dedup();
        rust.sort();
        rust.dedup();
        assert_eq!(page, rust);
        assert!(rust.contains(&"terminer".to_string()), "le test lit bien le dispatch : {rust:?}");
    }

    /// Les fonctions que Rust appelle dans la page doivent y exister — sinon la liste se perdrait EN SILENCE.
    #[test]
    fn la_page_definit_ce_que_rust_appelle() {
        for fonction in ["releve(", "ports(", "demarrage(", "message(", "window.setState"] {
            assert!(PAGE.contains(fonction), "{fonction} absente de taches.html");
        }
    }

    #[test]
    fn le_releve_part_en_lignes_compactes() {
        use crate::win32::gestionnaire_taches::Processus;
        let liste = [Processus { pid: 7, parent: 1, nom: "a\"b.exe".into(), cpu: 12.34, memoire: 2048, fils: 3, acces: true, creation: 9_007_199_254_740_993, priorite: 0x20 }];
        let v = super::vers_la_page(5, &liste);
        assert_eq!(v["numero"], 5);
        assert_eq!(v["processus"][0], serde_json::json!([7, "a\"b.exe", 12.3, 2048, 3, true, "9007199254740993", "normale", false]));
    }
}
