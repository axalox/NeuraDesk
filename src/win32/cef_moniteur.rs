//! Le PANNEAU du moniteur système — les courbes et les valeurs de l'instant
//! (voir `win32::moniteur_systeme`, qui porte les mesures, le fil et
//! l'historique, et `assets/popups/moniteur.html`).
//!
//! Un PANNEAU, pas un menu (voir la mémoire « panneau ou menu ») : même famille
//! que la Surveillance, il remplit la zone libre du dock.
//!
//! **LA PAGE NE REÇOIT QUE DES POINTS** : sept jours de minutes pèsent ~10 000
//! enregistrements ; Rust les range dans les points de la plage choisie (voir
//! `moniteur_systeme::regrouper`) et n'envoie que ceux-ci.
//!
//! Actions reçues (`"moniteur/<verbe>/…"`) :
//! - `ready` — la page a chargé (voir `PAYLOAD`)
//! - `close`
//! - `plage/<5min|1h|24h|7j>`
//! - `couleur/<série>/<#rrggbb>` — la couleur d'une courbe ; vide : celle par défaut

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use serde_json::json;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::moniteur_systeme::{self, Moniteur, Plage, Serie};
use crate::win32::moniteur_gourmands;
use crate::win32::moniteur_taches;

thread_local! {
    static SLOT: PopupSlot = const { PopupSlot::new() };
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// La clé du dernier `window.setState(...)` émis — voir `push_state`, et
    /// `cef_surveillance::PAYLOAD`, même raison de la vider au `ready`.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Les couleurs choisies des courbes, par série — lues au premier usage
    /// (voir `config::load_moniteur_couleurs`).
    static COULEURS: RefCell<Option<BTreeMap<String, String>>> = const { RefCell::new(None) };
    /// **L'INVITE UAC DES CAPTEURS A ÉTÉ VUE** — DEMANDE (2026-11-22) : « le
    /// retour sur le dash moniteur ne se fait plus automatiquement après avoir
    /// donné les droits ». L'invite prend le premier plan ; sans ce drapeau, la
    /// perte de focus cachait le panneau. Même remède que le Terminal
    /// (`cef_terminal::ATTENTE_UAC`).
    static ATTENTE_UAC: Cell<bool> = const { Cell::new(false) };
}

/// Ce que fait la règle « perte de focus » à cette image.
#[derive(Debug, PartialEq)]
enum ApresFocus {
    /// L'invite est à l'écran : la perte de focus est pardonnée.
    Pardonner,
    /// L'invite vient de finir (accordée ou refusée) : rendre le premier plan.
    RendreLeClavier,
    /// Règle ordinaire : cacher si le focus est ailleurs.
    RegleNormale,
}

/// PURE : la décision, selon l'invite EN COURS et l'invite VUE auparavant.
fn apres_focus(invite_en_cours: bool, attendait: bool) -> ApresFocus {
    match (invite_en_cours, attendait) {
        (true, _) => ApresFocus::Pardonner,
        (false, true) => ApresFocus::RendreLeClavier,
        (false, false) => ApresFocus::RegleNormale,
    }
}

fn couleurs<R>(f: impl FnOnce(&mut BTreeMap<String, String>) -> R) -> R {
    COULEURS.with(|c| f(c.borrow_mut().get_or_insert_with(crate::config::load_moniteur_couleurs)))
}

/// `couleur/<série>/<#rrggbb>` : retient la couleur, ou l'oublie si elle est vide.
fn choisir_couleur(serie: &str, couleur: &str) {
    if !crate::config::serie_de_moniteur_valide(serie) || !(couleur.is_empty() || crate::config::couleur_hex_valide(couleur)) {
        crate::diag!("[moniteur] couleur refusée : {serie:?} {couleur:?}");
        return;
    }
    couleurs(|c| {
        if couleur.is_empty() {
            c.remove(serie);
        } else {
            c.insert(serie.to_string(), couleur.to_ascii_lowercase());
        }
        crate::config::save_moniteur_couleurs(c);
    });
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    push_state();
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefMoniteurWindow"),
    window_title: w!("NeuraDesk — Moniteur système"),
    html_file: "moniteur.html",
    wndproc: Some(wndproc),
    // PANNEAU — même famille que la Surveillance.
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

fn masquer_les_voisins() {
    // Même « zone libre » que le Dash — la liste de `cef_surveillance`, plus
    // la Surveillance elle-même.
    crate::win32::cef_dash::hide_if_visible();
    crate::win32::cef_settings::hide_if_visible();
    crate::win32::cef_notes::hide_if_visible();
    crate::win32::cef_image_editor::hide_if_visible();
    crate::win32::cef_calendar_applet::hide_if_visible();
    crate::win32::cef_clipboard::hide_if_visible();
    crate::win32::cef_minuteur::hide_if_visible();
    crate::win32::cef_calculatrice::hide_if_visible();
    crate::win32::cef_recherche::hide_if_visible();
    crate::win32::cef_scanner::hide_if_visible();
    crate::win32::cef_shaders::hide_if_visible();
    crate::win32::cef_lueurs::hide_if_visible();
    crate::win32::cef_textures::hide_if_visible();
    crate::win32::cef_automatisations::hide_if_visible();
    crate::win32::cef_meteo::hide_if_visible();
    crate::win32::cef_aide::hide_if_visible();
    crate::win32::cef_fonctionnement::hide_if_visible();
    crate::win32::bandeau::hide_if_visible();
    crate::win32::cef_ssh::hide_if_visible();
    crate::win32::cef_terminal::hide_if_visible();
    crate::win32::cef_surveillance::hide_if_visible();
    crate::win32::cef_ftp::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    // L'échelle d'écran × le réglage « Taille du contenu » du panneau.
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("moniteur")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
}

/// Recueille les mesures — à chaque frame (voir `app::run`), MÊME panneau
/// fermé : un canal qu'on ne vide pas garde tout en mémoire — et repousse
/// l'état si la fenêtre est visible ; `PAYLOAD` rend l'appel gratuit tant que
/// rien ne change.
pub fn refresh_if_visible() {
    moniteur_systeme::avancer();
    if cef_popup::is_visible(&SLOT) {
        moniteur_taches::demander(moniteur_systeme::maintenant_s());
        push_state();
    }
}

/// Une valeur pour la page : arrondie (des pourcentages au dixième, des octets
/// à l'unité), `null` sans mesure.
///
/// ⛔ **L'ARRONDI SE FAIT EN `f64`** : `12.3_f32` n'existe pas exactement, et
/// sérialisé il s'écrit `12.300000190734863` (vu par le test).
fn arrondi(serie: Serie, v: f32) -> serde_json::Value {
    if !v.is_finite() {
        return serde_json::Value::Null;
    }
    let v = f64::from(v);
    match serie {
        Serie::Cpu | Serie::Ram | Serie::Disque | Serie::Gpu => json!((v * 10.0).round() / 10.0),
        _ => json!(v.round() as u64),
    }
}

/// `{ <nom>: { actuel, moy, max } }` pour `series`, d'après les points d'une source.
fn series_json(series: &[Serie], plage: Plage, points: &[moniteur_systeme::Point], actuel: &moniteur_systeme::Valeurs) -> serde_json::Value {
    let series: serde_json::Map<String, serde_json::Value> = series
        .iter()
        .map(|&serie| {
            let s = serie as usize;
            let moyennes: Vec<_> = points.iter().map(|p| arrondi(serie, p.moyennes[s])).collect();
            // Le maximum n'apprend rien quand un point est une seule seconde.
            let max: Option<Vec<_>> = plage.lit_les_minutes().then(|| points.iter().map(|p| arrondi(serie, p.max[s])).collect());
            (serie.nom().to_string(), json!({ "actuel": arrondi(serie, actuel[s]), "moy": moyennes, "max": max }))
        })
        .collect();
    serde_json::Value::Object(series)
}

/// La température et la puissance du processeur : `etat` dit au panneau quoi
/// montrer (`mesure`, `attente`, `aActiver` = le bouton d'invite,
/// `indisponible` = pas de PawnIO : le bouton qui l'installe).
fn capteurs_cpu_json(e: crate::win32::capteurs_cpu::Etat) -> serde_json::Value {
    use crate::win32::capteurs_cpu::Etat;
    // En f64 : un f32 arrondi au dixième s'écrirait 54.099998 dans le JSON.
    let un = |v: Option<f32>| v.map(|v| (f64::from(v) * 10.0).round() / 10.0);
    match e {
        Etat::Mesure { temperature_c, puissance_w } => {
            json!({ "etat": "mesure", "temperature": un(temperature_c), "puissance": un(puissance_w) })
        }
        Etat::Attente => json!({ "etat": "attente" }),
        Etat::AActiver => json!({ "etat": "aActiver" }),
        Etat::Indisponible => json!({
            "etat": "indisponible",
            "installationLancee": crate::win32::capteurs_cpu::installation_lancee(),
        }),
    }
}

/// Les capteurs et les tâches d'une carte graphique (voir `moniteur_gpu`) ;
/// une mesure absente vaut `null`.
fn gpu_json(c: &crate::win32::moniteur_gpu::Capteurs, taches: &[crate::win32::moniteur_gpu::TacheGpu]) -> serde_json::Value {
    let un = |v: Option<f32>| v.map(|v| (v * 10.0).round() / 10.0);
    json!({
        "temperature": un(c.temperature_c),
        "frequence": c.frequence_mhz.map(f32::round),
        "frequenceMax": c.frequence_max_mhz.map(f32::round),
        "frequenceMemoire": c.frequence_memoire_mhz.map(f32::round),
        "puissance": un(c.puissance_w),
        "puissancePct": un(c.puissance_pct),
        "puissancePuce": c.puissance_puce,
        "ventilateurTrMin": c.ventilateur_tr_min,
        "ventilateurPct": c.ventilateur_pct,
        "sources": c.sources,
        "taches": taches.iter().map(|t| json!({ "nom": t.nom, "instances": t.instances, "gpu": un(Some(t.gpu)), "memoire": t.memoire })).collect::<Vec<_>>(),
    })
}

/// L'état envoyé à la page. `fin_s` est la fin (exclue) de la plage.
fn etat_json(m: &Moniteur, fin_s: u32) -> serde_json::Value {
    let plage = m.plage();
    let (duree_s, nb) = plage.decoupage();
    let appareils: Vec<_> = m
        .appareils_presents(fin_s.saturating_sub(1))
        .into_iter()
        .map(|a| {
            json!({
                "cle": a.info.cle,
                "sorte": a.info.sorte.nom(),
                "nom": a.info.nom,
                "precision": a.info.precision,
                "memoireTotale": a.info.memoire_totale,
                "series": series_json(a.info.sorte.series(), plage, &a.historique.points(plage, fin_s), &a.historique.actuel()),
                "gpu": m.detail.gpus.iter().find(|(cle, ..)| *cle == a.info.cle).map(|(_, c, taches)| gpu_json(c, taches)),
            })
        })
        .collect();
    json!({
        "plage": plage.nom(),
        "debutS": fin_s.saturating_sub(duree_s),
        "pasS": duree_s / nb as u32,
        "series": series_json(&Serie::TOUTES, plage, &m.points(fin_s), &m.actuel()),
        "appareils": appareils,
        "coeurs": m.detail.coeurs.iter().map(|&c| arrondi(Serie::Cpu, c)).collect::<Vec<_>>(),
        "capteursCpu": capteurs_cpu_json(m.detail.capteurs_cpu),
        "frequenceCpu": m.detail.frequence_cpu.map(|f| json!({
            "moyenne": f.moyenne_mhz.round(),
            "maxCoeur": f.max_coeur_mhz.round(),
            "base": f.base_mhz.round(),
        })),
        "ramUtilisee": m.detail.ram_utilisee,
        "ramTotale": m.detail.ram_totale,
        "taches": m.detail.taches.iter().map(|t| json!({ "nom": t.nom, "instances": t.instances, "cpu": arrondi(Serie::Cpu, t.cpu) })).collect::<Vec<_>>(),
        "contentScale": CONTENT_SCALE.with(Cell::get),
        "couleurs": couleurs(|c| c.clone()),
    })
}

fn push_state() {
    let fin_s = moniteur_systeme::maintenant_s() + 1;
    let cle = moniteur_systeme::lire(|m| format!("{}|{}|{}", m.version, m.plage().nom(), CONTENT_SCALE.with(Cell::get)));
    if PAYLOAD.with(|c| c.borrow().as_deref() == Some(cle.as_str())) {
        return;
    }
    let payload = moniteur_systeme::lire(|m| etat_json(m, fin_s));
    PAYLOAD.with(|c| *c.borrow_mut() = Some(cle));
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
}

/// Les programmes les plus gourmands de la portion de courbe cliquée (voir `moniteur_gourmands`) :
/// lus au clic, seule la sélection part vers la page.
fn montrer_les_gourmands(debut_s: u32, fin_s: u32) {
    let resume = moniteur_gourmands::resumer(&moniteur_gourmands::relire(), debut_s, fin_s);
    let charge = gourmands_json(debut_s, fin_s, &resume);
    cef_popup::execute_js(&SLOT, &format!("window.processus && window.processus({charge})"));
}

fn gourmands_json(debut_s: u32, fin_s: u32, resume: &moniteur_gourmands::Resume) -> serde_json::Value {
    let un = |v: f32| (f64::from(v) * 10.0).round() / 10.0;
    let liste: Vec<_> = resume.programmes.iter().map(|(nom, moyenne, max)| json!([nom, un(*moyenne), un(*max)])).collect();
    json!({ "debut": debut_s, "fin": fin_s, "minutes": resume.minutes, "liste": liste })
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("moniteur/") else {
            crate::diag!("[moniteur] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["ready"] => PAYLOAD.with(|c| *c.borrow_mut() = None),
            ["close"] => cef_popup::fermer_par_geste(&SLOT),
            ["plage", nom] => match Plage::depuis_nom(nom) {
                Some(plage) => moniteur_systeme::choisir_plage(plage),
                None => crate::diag!("[moniteur] plage inconnue : {nom:?}"),
            },
            ["couleur", serie, couleur] => choisir_couleur(serie, couleur),
            ["capteurs-cpu"] => crate::win32::capteurs_cpu::activer(),
            // Sans winget, l'aide dit comment l'installer à la main.
            ["installer-pawnio"] => {
                if let Err(e) = crate::win32::capteurs_cpu::installer_pawnio() {
                    crate::diag!("[moniteur] {e}");
                    crate::win32::cef_aide::demander("pawnio");
                }
            }
            ["aide-pawnio"] => crate::win32::cef_aide::demander("pawnio"),
            ["processus", debut, fin] => match (debut.parse::<u32>(), fin.parse::<u32>()) {
                (Ok(debut), Ok(fin)) => montrer_les_gourmands(debut, fin),
                _ => crate::diag!("[moniteur] portion illisible : {action:?}"),
            },
            _ => crate::diag!("[moniteur] action inconnue : {action:?}"),
        }
    }
}

pub fn hide_if_focus_elsewhere() {
    let invite = crate::win32::capteurs_cpu::invite_en_cours();
    match apres_focus(invite, ATTENTE_UAC.with(Cell::get)) {
        ApresFocus::Pardonner => {
            // Panneau caché : l'invite ne le concerne pas (première
            // ouverture d'office alors qu'il est déjà fermé).
            ATTENTE_UAC.with(|a| a.set(cef_popup::is_visible(&SLOT)));
        }
        ApresFocus::RendreLeClavier => {
            ATTENTE_UAC.with(|a| a.set(false));
            let obtenu = cef_popup::donner_le_clavier(&SLOT);
            crate::diag!("[moniteur] fin de l'invite UAC : premier plan rendu = {obtenu}");
        }
        ApresFocus::RegleNormale => cef_popup::hide_if_focus_elsewhere(&SLOT),
    }
}

pub fn hide_if_visible() {
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a
/// DEUX listes à tenir (`NEURADESK_DEBUG_OPEN=moniteur`).
pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

/// **LEVIER DE VÉRIFICATION** — `NEURADESK_DEBUG_DEFILER=<y>` (lu dans
/// `app::run`), comme `cef_calendar_applet::debug_defiler` : sans lui les
/// cartes graphiques, sous le processeur, la mémoire et les disques, ne
/// sont jamais dans une capture. Une position ABSOLUE, donc répétable à
/// chaque frame (`execute_js` ne fait rien tant que la page n'a pas d'état).
pub fn debug_defiler(y: f64) {
    if cef_popup::is_visible(&SLOT) {
        // Seule `#defile` défile : la barre du haut reste fixe (voir `moniteur.html`).
        cef_popup::execute_js(&SLOT, &format!("document.getElementById('defile').scrollTop = {y}"));
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    /// L'invite UAC des capteurs ne CACHE plus le Moniteur, et sa fin (accordée
    /// OU refusée) lui rend le premier plan. Sur l'ancien code, la perte de
    /// focus le cachait aussitôt.
    #[test]
    fn l_invite_uac_ne_cache_pas_le_moniteur_et_sa_fin_rend_le_premier_plan() {
        use super::{apres_focus, ApresFocus};
        assert_eq!(apres_focus(true, false), ApresFocus::Pardonner);
        assert_eq!(apres_focus(true, true), ApresFocus::Pardonner);
        assert_eq!(apres_focus(false, true), ApresFocus::RendreLeClavier);
        assert_eq!(apres_focus(false, false), ApresFocus::RegleNormale);
        let rust = include_str!("cef_moniteur.rs");
        let corps = rust.split("pub fn hide_if_focus_elsewhere() {").nth(1).unwrap_or("");
        let corps = corps.split("
}").next().unwrap_or("");
        assert!(corps.contains("invite_en_cours()"), "la perte de focus ne consulte pas l'invite");
        assert!(corps.contains("donner_le_clavier(&SLOT)"), "la fin de l'invite ne rend pas le premier plan");
    }

    use super::*;

    const PAGE: &str = include_str!("../../assets/popups/moniteur.html");

    /// Les verbes que `dispatch_actions` accepte — voir
    /// `cef_surveillance::tests::verbes_du_dispatch`, même lecture.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_moniteur.rs");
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
    }

    #[test]
    fn la_page_propose_les_plages_de_rust() {
        for plage in Plage::TOUTES {
            assert!(PAGE.contains(&format!("data-plage=\"{}\"", plage.nom())), "{}", plage.nom());
        }
    }

    /// Chaque série que Rust envoie a sa carte dans la page — celles d'un disque
    /// ou d'une carte graphique dans la carte de CHAQUE appareil (depuis le
    /// 2026-10-20 : elles y remplacent les totaux).
    #[test]
    fn la_page_dessine_chaque_serie() {
        use crate::win32::moniteur_peripheriques::Sorte;
        for serie in Serie::TOUTES {
            let nom = serie.nom();
            let d_appareil = [Sorte::Disque, Sorte::Gpu].iter().any(|s| s.series().contains(&serie));
            let lue = PAGE.contains(&format!("\"{nom}\"")) || (d_appareil && PAGE.contains(&format!("a.series.{nom}")));
            assert!(lue, "{nom}");
        }
    }

    #[test]
    fn l_etat_porte_un_point_par_tranche_et_null_sans_mesure() {
        let m = Moniteur::default();
        let etat = etat_json(&m, 100_000);
        assert_eq!(etat["plage"], "5min");
        assert_eq!(etat["pasS"], 1);
        assert_eq!(etat["series"]["cpu"]["moy"].as_array().map(Vec::len), Some(300));
        assert_eq!(etat["series"]["cpu"]["actuel"], serde_json::Value::Null, "rien de mesuré : null, pas zéro");
        assert_eq!(etat["series"]["cpu"]["max"], serde_json::Value::Null, "une seconde n'a pas de maximum à montrer");
        assert_eq!(etat["debutS"], 100_000 - 300);
    }

    #[test]
    fn une_couleur_de_courbe_n_accepte_que_du_hex() {
        assert!(crate::config::couleur_hex_valide("#A1b2C3"));
        for mauvaise in ["", "#abc", "a1b2c3d", "#12345g", "red;x", "#1234567"] {
            assert!(!crate::config::couleur_hex_valide(mauvaise), "{mauvaise:?}");
        }
        assert!(crate::config::serie_de_moniteur_valide("memoirePct"));
        assert!(!crate::config::serie_de_moniteur_valide("../x"));
    }

    /// Chaque série que la page colore est un nom que Rust accepte.
    #[test]
    fn la_page_colore_des_series_que_rust_accepte() {
        for nom in ["cpu", "ram", "disque", "reception", "envoi", "gpu", "memoirePct"] {
            assert!(PAGE.contains(&format!("\"{nom}\"")), "{nom}");
            assert!(crate::config::serie_de_moniteur_valide(nom), "{nom}");
        }
    }

    #[test]
    fn un_pourcentage_garde_une_decimale_et_un_debit_aucune() {
        assert_eq!(arrondi(Serie::Cpu, 12.345), json!(12.3));
        assert_eq!(arrondi(Serie::Envoi, 1234.6), json!(1235));
        assert_eq!(arrondi(Serie::Gpu, f32::NAN), serde_json::Value::Null);
    }

    #[test]
    fn un_appareil_n_envoie_que_les_series_de_sa_sorte() {
        let disque = moniteur_systeme::Serie::Disque;
        let series = series_json(crate::win32::moniteur_peripheriques::Sorte::Disque.series(), Plage::CinqMinutes, &[], &moniteur_systeme::VIDE);
        let noms: Vec<_> = series.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        assert_eq!(noms, ["disque", "ecriture", "lecture"], "{noms:?}");
        assert_eq!(series[disque.nom()]["actuel"], serde_json::Value::Null);
        for champ in ["state.appareils", "a.memoireTotale", "a.precision", "a.series", "gpuMemoire", "memoirePct"] {
            assert!(PAGE.contains(champ), "la page ne lit pas `{champ}`");
        }
    }

    /// Écrit l'état de la page pour chaque cas des capteurs du processeur
    /// (`NEURADESK_ETATS_CPU=<dossier>`) — de quoi la photographier sans CEF
    /// (Edge headless), et SANS déclencher l'invite UAC du vrai panneau.
    #[test]
    #[ignore = "outil : écrit des états de page"]
    fn ecrit_les_etats_des_capteurs_cpu() {
        use crate::win32::capteurs_cpu::Etat;
        let dossier = std::env::var("NEURADESK_ETATS_CPU").expect("NEURADESK_ETATS_CPU");
        for (nom, e) in [
            ("mesure", Etat::Mesure { temperature_c: Some(54.1), puissance_w: Some(71.4) }),
            ("attente", Etat::Attente),
            ("a-activer", Etat::AActiver),
            ("indisponible", Etat::Indisponible),
        ] {
            let mut m = Moniteur::default();
            m.detail.capteurs_cpu = e;
            m.detail.coeurs = vec![12.0, 30.0, 5.0, 8.0];
            m.detail.frequence_cpu =
                Some(moniteur_systeme::FrequenceCpu { moyenne_mhz: 5410.0, max_coeur_mhz: 5423.0, base_mhz: 4700.0 });
            std::fs::write(format!("{dossier}/{nom}.json"), etat_json(&m, 100_000).to_string()).unwrap();
        }
    }

    #[test]
    fn sans_pawnio_le_panneau_propose_de_l_installer_et_l_aide_en_parle() {
        use crate::win32::capteurs_cpu::Etat;
        let j = capteurs_cpu_json(Etat::Indisponible);
        assert_eq!(j["etat"], "indisponible");
        assert!(j["installationLancee"].is_boolean());
        let j = capteurs_cpu_json(Etat::Mesure { temperature_c: Some(54.13), puissance_w: None });
        assert_eq!(j["temperature"].as_f64(), Some(54.1));
        assert!(j["puissance"].is_null());
        for champ in ["c.installationLancee", "\"installer-pawnio\"", "\"aide-pawnio\"", "\"capteurs-cpu\"", "c.temperature", "c.puissance"] {
            assert!(PAGE.contains(champ), "la page lit {champ}");
        }
        let aide = include_str!("../../assets/popups/aide.html");
        assert!(aide.contains(r#"<h2 id="pawnio">"#), "la section que le verbe ouvre existe");
        assert!(aide.contains(crate::win32::capteurs_cpu::ARGUMENTS_WINGET.split("--id ").nth(1).unwrap().split(' ').next().unwrap()));
    }

    #[test]
    fn les_taches_arrivent_a_la_page_avec_les_champs_qu_elle_lit() {
        let mut m = Moniteur::default();
        m.detail.taches = vec![moniteur_taches::Tache { nom: "brave".into(), instances: 17, cpu: 2.14 }];
        let etat = etat_json(&m, 100_000);
        assert_eq!(etat["taches"], json!([{ "nom": "brave", "instances": 17, "cpu": 2.1 }]));
        for champ in ["state.taches", "t.nom", "t.instances", "t.cpu"] {
            assert!(PAGE.contains(champ), "la page ne lit pas `{champ}`");
        }
    }

    /// ⛔ **LES VOISINS, DANS LES DEUX SENS** — voir `cef_textures`, même test.
    #[test]
    fn chaque_voisin_nous_masque_en_retour() {
        let voisins: [(&str, &str); 20] = [
            ("cef_dash", include_str!("cef_dash.rs")),
            ("cef_settings", include_str!("cef_settings.rs")),
            ("cef_notes", include_str!("cef_notes.rs")),
            ("cef_image_editor", include_str!("cef_image_editor.rs")),
            ("cef_calendar_applet", include_str!("cef_calendar_applet.rs")),
            ("cef_clipboard", include_str!("cef_clipboard.rs")),
            ("cef_surveillance", include_str!("cef_surveillance.rs")),
            ("cef_scanner", include_str!("cef_scanner.rs")),
            ("cef_shaders", include_str!("cef_shaders.rs")),
            ("cef_lueurs", include_str!("cef_lueurs.rs")),
            ("cef_textures", include_str!("cef_textures.rs")),
            ("cef_ssh", include_str!("cef_ssh.rs")),
            ("cef_terminal", include_str!("cef_terminal.rs")),
            ("cef_minuteur", include_str!("cef_minuteur.rs")),
            ("cef_calculatrice", include_str!("cef_calculatrice.rs")),
            ("cef_recherche", include_str!("cef_recherche.rs")),
            ("cef_automatisations", include_str!("cef_automatisations.rs")),
            ("cef_meteo", include_str!("cef_meteo.rs")),
            ("cef_aide", include_str!("cef_aide.rs")),
            ("bandeau", include_str!("bandeau.rs")),
        ];
        let nous = include_str!("cef_moniteur.rs");
        for (nom, source) in voisins {
            assert!(nous.contains(&format!("crate::win32::{nom}::hide_if_visible();")), "nous ne masquons pas {nom}");
            assert!(source.contains("crate::win32::cef_moniteur::hide_if_visible()"), "{nom} ne nous masque pas");
        }
    }
}
