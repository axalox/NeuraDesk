//! **LE DASH « ÉQUATIONS »** — un éditeur d'équations avec enregistrement en image (voir `assets/popups/equations.html`
//! et `assets/popups/equations_export.js`). La saisie est faite par MathLive (MIT), l'image par MathJax (Apache-2.0),
//! tous deux livrés dans `assets/popups/equations/`. Aucun code des autres éditeurs consultés n'est repris.
//!
//! Un PANNEAU, comme « ASCII art » : **tout le rendu vit dans la page**, Rust ne fait que ce qu'elle ne peut pas faire —
//! enregistrer un fichier, écrire le presse-papiers, retenir la dernière équation.
//!
//! Actions reçues (`"equations/<verbe>/…"`), les contenus étant déposés AVANT sur le canal POST (`win32::cef_data`) :
//! - `ready`, `close`
//! - `copier-texte` — LaTeX ou MathML (route `equations/copie`)
//! - `copier-image` — PNG (route `equations/image`)
//! - `tracer/<numero>/<xmin>/<xmax>/<fonction>…` — points calculés par le moteur de la calculatrice, en RADIANS
//! - `copier-svg` — image vectorielle (route `equations/svg`)
//! - `enregistrer/<png|svg>` — le fichier (route `equations/export`)
//! - `reglages` — `equations_reglages.json` (route `equations/reglages`, assaini ici)
//! - `journal/<texte>` — une ligne au journal de diagnostic

use std::cell::{Cell, RefCell};

use serde_json::{json, Value};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::calculatrice::{self, Angle};
use crate::win32::{cef_data, clipboard, file_dialog};

thread_local! {
    static SLOT: PopupSlot = const { PopupSlot::new() };
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// Le dernier état poussé : sans cette garde `setState` repartirait à chaque frame.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Les réglages, lus UNE fois sur le disque.
    static REGLAGES: RefCell<Option<Value>> = const { RefCell::new(None) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefEquationsWindow"),
    window_title: w!("NeuraDesk — Équations"),
    html_file: "equations.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

const FICHIER_REGLAGES: &str = "equations_reglages.json";
/// Au-delà, ce n'est plus une équation : le texte est coupé avant d'être retenu.
const LATEX_MAX: usize = 20_000;

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// Les panneaux qui partagent la zone libre (chaque panneau masque ses voisins).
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
    crate::win32::cef_ftp::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("equations")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
}

/// Repousse l'état si la fenêtre est visible — à chaque frame ; `PAYLOAD` rend l'appel gratuit tant que rien ne change.
pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
    }
}

// ───────────────────────────── réglages ─────────────────────────────

/// Ce que la page a le droit de retenir : des chaînes bornées et une taille finie. La page revérifie les couleurs, les
/// fonds et les bornes (`equations_export.js`) avant de les écrire dans un fichier.
fn assainir(brut: &Value) -> Value {
    let texte = |cle: &str, max: usize, defaut: &str| {
        brut.get(cle).and_then(Value::as_str).map_or_else(|| defaut.to_string(), |t| t.chars().take(max).collect())
    };
    let taille = brut.get("taille").and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(48.0, |n| n.clamp(16.0, 200.0));
    json!({
        "latex": texte("latex", LATEX_MAX, ""),
        "couleur": texte("couleur", 7, "#000000"),
        "fond": texte("fond", 11, "transparent"),
        "taille": taille,
        "categorie": texte("categorie", 20, "Bases"),
        // -1 : le fond du thème ; 0 à 11 : du blanc au noir (`courbes.js`).
        "carreCourbe": brut.get("carreCourbe").and_then(Value::as_bool).unwrap_or(false),
        "fondCourbe": brut.get("fondCourbe").and_then(Value::as_i64).filter(|n| (0..12).contains(n)).unwrap_or(-1),
    })
}

fn reglages() -> Value {
    REGLAGES.with(|r| {
        r.borrow_mut()
            .get_or_insert_with(|| {
                let lu = crate::config::config_path(FICHIER_REGLAGES)
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok());
                assainir(&lu.unwrap_or(Value::Null))
            })
            .clone()
    })
}

fn retenir_les_reglages() {
    let Some(octets) = cef_data::prendre("equations/reglages") else { return };
    let Ok(brut) = serde_json::from_slice::<Value>(&octets) else {
        crate::diag!("[equations] réglages illisibles ({} octets)", octets.len());
        return;
    };
    let nouveaux = assainir(&brut);
    if REGLAGES.with(|r| r.borrow().as_ref() == Some(&nouveaux)) {
        return;
    }
    crate::config::write_config_atomique(FICHIER_REGLAGES, nouveaux.to_string());
    REGLAGES.with(|r| *r.borrow_mut() = Some(nouveaux));
}

fn push_state() {
    let payload = json!({ "reglages": reglages(), "contentScale": CONTENT_SCALE.with(Cell::get) }).to_string();
    if PAYLOAD.with(|p| p.borrow().as_deref() == Some(payload.as_str())) {
        return;
    }
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    PAYLOAD.with(|p| *p.borrow_mut() = Some(payload));
}

fn dire(message: &str) {
    cef_popup::execute_js(&SLOT, &format!("window.equations && window.equations.message({})", json!(message)));
}

// ───────────────────────────── actions ─────────────────────────────

fn copier_le_texte() {
    let Some(texte) = cef_data::prendre("equations/copie").and_then(|o| String::from_utf8(o).ok()) else { return };
    if clipboard::write_text(&texte) {
        dire("Texte copié.");
    } else {
        dire("Le presse-papiers est occupé, réessayez.");
    }
}

fn copier_l_image() {
    let Some((largeur, hauteur, rgba)) = cef_data::prendre("equations/image").and_then(|o| clipboard::decode_png(&o)) else {
        return dire("Image illisible.");
    };
    clipboard::write_image(largeur, hauteur, &rgba);
    dire("Image copiée.");
}

fn copier_le_svg() {
    let Some(svg) = cef_data::prendre("equations/svg") else { return dire("Image illisible.") };
    if clipboard::write_svg(&svg) {
        dire("Image SVG copiée.");
    } else {
        dire("Le presse-papiers est occupé, réessayez.");
    }
}

/// Les fonctions sont écrites par la page (`equations_fonction.js`). La réponse porte `numero` : la page ignore les
/// tracés périmés. Radians et aucune définition : le réglage d'angle de la calculatrice ne change pas la courbe.
fn tracer(numero: &str, xmin: &str, xmax: &str, fonctions: &[&str]) {
    let (Ok(numero), Ok(a), Ok(b)) = (numero.parse::<u64>(), xmin.parse::<f64>(), xmax.parse::<f64>()) else { return };
    if !(a.is_finite() && b.is_finite() && a < b) {
        return;
    }
    let fonctions: Vec<String> = fonctions.iter().map(|f| f.to_string()).collect();
    let courbes: Vec<_> = calculatrice::courbes_de(Angle::Radians, &Default::default(), a, b, &fonctions)
        .iter()
        .map(|k| json!({ "x": k.x, "y": k.y, "poles": k.poles, "erreur": k.erreur }))
        .collect();
    let reponse = json!({ "numero": numero, "courbes": courbes });
    cef_popup::execute_js(&SLOT, &format!("window.equations && window.equations.trace({reponse})"));
}

/// `(extension, libellé du filtre)` — la page n'est jamais crue sur ce qu'on écrit.
fn format_d_export(format: &str) -> Option<(&'static str, &'static str)> {
    match format {
        "png" => Some(("png", "Image PNG")),
        "svg" => Some(("svg", "Image SVG")),
        _ => None,
    }
}

fn enregistrer(format: &str) {
    let Some((extension, libelle)) = format_d_export(format) else {
        return crate::diag!("[equations] format d'export inconnu : {format:?}");
    };
    let Some(contenu) = cef_data::prendre("equations/export") else { return dire("Rien à enregistrer.") };
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::enregistrer_sous(proprietaire, "Enregistrer l'équation", "equation", extension, libelle) else { return };
    match std::fs::write(&chemin, &contenu) {
        Ok(()) => dire(&format!("Enregistré : {}", chemin.display())),
        Err(erreur) => {
            crate::diag!("[equations] écriture de {} impossible : {erreur}", chemin.display());
            dire("Impossible d'enregistrer le fichier.");
        }
    }
}

pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("equations/") else {
            crate::diag!("[equations] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            // La page vient de (re)charger : il faut lui repousser l'état.
            ["capture-zone"] => crate::win32::cef_capture::demander_zone_sur_place(),
            ["ready"] => PAYLOAD.with(|c| *c.borrow_mut() = None),
            ["close"] => {
                // La page a déposé sa dernière saisie juste avant.
                retenir_les_reglages();
                cef_popup::fermer_par_geste(&SLOT);
            }
            ["copier-texte"] => copier_le_texte(),
            ["copier-image"] => copier_l_image(),
            ["copier-svg"] => copier_le_svg(),
            ["tracer", numero, xmin, xmax, fonctions @ ..] => tracer(numero, xmin, xmax, fonctions),
            ["enregistrer", format] => enregistrer(format),
            ["reglages"] => retenir_les_reglages(),
            ["journal", texte] => crate::diag!("[equations] page : {}", texte.chars().take(300).collect::<String>()),
            _ => crate::diag!("[equations] action inconnue : {action:?}"),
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

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX listes à tenir (`NEURADESK_DEBUG_OPEN=equations`).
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
    use super::*;

    const PAGE: &str = include_str!("../../assets/popups/equations.html");

    /// Les verbes que `dispatch_actions` accepte — même lecture que `cef_taches::tests`.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_equations.rs");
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
        assert!(rust.contains(&"copier-image".to_string()), "le test lit bien le dispatch : {rust:?}");
    }

    #[test]
    fn la_page_definit_ce_que_rust_appelle() {
        for fonction in ["window.equations", "message", "window.setState"] {
            assert!(PAGE.contains(fonction), "{fonction} absente de equations.html");
        }
    }

    #[test]
    fn les_reglages_de_la_page_sont_bornes() {
        let v = assainir(&json!({ "latex": "x".repeat(LATEX_MAX + 5), "taille": 9999.0, "couleur": 3 }));
        assert_eq!(v["latex"].as_str().map(str::len), Some(LATEX_MAX));
        assert_eq!(v["taille"], 200.0);
        assert_eq!(v["couleur"], "#000000");
    }

    #[test]
    fn seuls_png_et_svg_sont_ecrits() {
        assert!(format_d_export("png").is_some() && format_d_export("svg").is_some());
        assert!(format_d_export("exe").is_none());
    }

    /// Les bibliothèques sont livrées à côté de la page : sans elles le panneau s'ouvre vide.
    #[test]
    fn les_bibliotheques_citees_par_la_page_existent() {
        let racine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/popups");
        for fichier in ["equations/tex-svg-full.js", "equations/mathlive.min.js", "equations_export.js"] {
            assert!(PAGE.contains(fichier), "{fichier} n'est plus cité");
            assert!(racine.join(fichier).is_file(), "{fichier} manque");
        }
        assert!(racine.join("equations/fonts/KaTeX_Main-Regular.woff2").is_file());
    }

    /// Les fonctions que la page écrit sont lues par le moteur comme elle les entend : mêmes cas que
    /// `tools/equations_fonction_test.cjs`, évalués ici.
    #[test]
    fn le_fond_du_graphique_est_borne() {
        for (lu, attendu) in [(json!(11), 11), (json!(12), -1), (json!(-7), -1), (json!("5"), -1), (Value::Null, -1)] {
            assert_eq!(assainir(&json!({ "fondCourbe": lu }))["fondCourbe"], json!(attendu), "{lu}");
        }
    }

    #[test]
    fn le_moteur_lit_les_fonctions_de_la_page() {
        use crate::win32::calcul_eval::echantillonner;
        let cas: serde_json::Value = serde_json::from_str(include_str!("../../tools/equations_fonction_cas.json")).unwrap();
        for c in cas.as_array().unwrap() {
            let x = c["x"].as_f64().unwrap();
            for (f, y) in c["courbes"].as_array().unwrap().iter().zip(c["y"].as_array().unwrap()) {
                let f = f.as_str().unwrap();
                let e = echantillonner(f, Angle::Radians, &Default::default(), x, x + 1.0, 2).unwrap_or_else(|e| panic!("{f} : {e}"));
                let obtenu = e.y[0].unwrap_or_else(|| panic!("{f} : pas de valeur en {x}"));
                assert!((obtenu - y.as_f64().unwrap()).abs() < 1e-8, "{f} en {x} : {obtenu} au lieu de {y}");
            }
        }
    }
}
