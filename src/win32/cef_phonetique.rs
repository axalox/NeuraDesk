//! **LA FENÊTRE DES SYMBOLES PHONÉTIQUES** — deux onglets (français, anglais), et
//! un clic qui insère le symbole dans l'autre programme. La table est
//! `win32::phonetique`.
//!
//! DEMANDE EXPLICITE (2026-10-11) : « une applet qui ouvre une fenêtre pour les
//! symboles de phonétique en deux onglets […] il faut que les symboles soient
//! cliquables pour les insérer facilement dans un autre programme ».
//!
//! ⭐ **C'EST LA FAMILLE DES KAOMOJIS, ET ELLE EN SUIT LA FACTURE** : une
//! `fenetre: true` avec sa punaise et sa place, ouverte au centre de l'écran
//! PRIMAIRE, et la MÊME cible de frappe (`win32::cible_de_frappe`). ⛔ Les quatre
//! pièges de cette famille sont écrits dans `cef_caracteres` et s'appliquent ici —
//! surtout : sans `render_if_visible`, la fenêtre est INVISIBLE mais prend le focus.
//!
//! ⚠️ **CE QUI CHANGE, C'EST LA GÉOMÉTRIE** : les cases sont toutes de la même taille
//! (le symbole en grand, l'exemple dessous), donc une GRILLE, pas un emballage. La
//! fenêtre se taille sur l'onglet le PLUS HAUT, pour ne pas changer de taille quand
//! on passe de l'un à l'autre.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetSystemMetrics, GetWindowRect, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE, WM_NCHITTEST,
};

use crate::gfx::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec, PART_ECRAN};
use crate::win32::phonetique::{self, Symbole, LANGUES};
use crate::win32::phonetique_sons;
use crate::win32::{lecture_voix, tts_catalogue as catalogue, tts_installation as installation};

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    /// Le dernier état poussé (voir `cef_caracteres::PAYLOAD`, même garde).
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// La rafale de poussée — la page n'a pas fini de charger à l'ouverture.
    static RAFALE: Cell<u32> = const { Cell::new(0) };
    /// La génération de l'installation des voix que la page a reçue : quand elle bouge (un
    /// téléchargement avance, finit, échoue), l'état est repoussé — sinon la page ne saurait jamais
    /// qu'une voix vient d'arriver, `push_state` ne partant que pendant `RAFALE`.
    static GENERATION_VUE: Cell<u64> = const { Cell::new(u64::MAX) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskPhonetiqueWindow"),
    window_title: w!("NeuraDesk — Symboles phonétiques"),
    html_file: "phonetique.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    // `fades: false` est OBLIGATOIRE pour une fenêtre (voir `cef_kaomoji::SPEC`).
    fades: false,
    fenetre: true,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// Voir `cef_kaomoji::recaler_si_il_ne_tient_plus` — ouverte sur la PRIMAIRE.
pub fn recaler_si_il_ne_tient_plus() {
    cef_popup::recaler_si_il_ne_tient_plus(&SLOT);
}

/// ⛔ **CES CHIFFRES SONT AUSSI ÉCRITS DANS `phonetique.html`**, et un écart fait une
/// fenêtre trop courte en silence : `.case` (largeur, hauteur), le `gap` de `.grille`,
/// `.titre-groupe` (18 de ligne + 6 de marge), la `margin-bottom` de `.groupe`, la
/// bande de titre, la rangée d'onglets et la ligne de source.
const LARGEUR_CASE: i32 = 112;
const HAUTEUR_CASE: i32 = 50;
const ESPACE: i32 = 6;
const HAUTEUR_TITRE: i32 = 24;
const ESPACE_GROUPE: i32 = 10;
const BANDE: i32 = 40;
const ONGLETS: i32 = 38;
const SOURCE: i32 = 22;
/// Les colonnes VISÉES — neuf cases par ligne tiennent les consonnes anglaises en
/// trois lignes, et la fenêtre reste plus large que haute.
const COLONNES_CIBLE: i32 = 9;
const MARGE: i32 = 8;
/// ⛔ **LA BARRE DE DÉFILEMENT PREND SA LARGEUR À LA GRILLE** (10 px dans la page) :
/// sans elle, la capture du 2026-10-11 montrait HUIT colonnes au lieu de neuf — la
/// fenêtre est plafonnée en hauteur, donc la barre est presque toujours là.
const DEFILEMENT: i32 = 10;
const SOUPLESSE: i32 = 2;
/// Unités de page → pixels physiques : le zoom `CONTENT_ZOOM_FACTOR` (3×).
const PX_PAR_UNITE: i32 = 3;

/// **LES COLONNES QUE L'ÉCRAN PORTE** — au plus `COLONNES_CIBLE`, au moins deux.
/// Même règle que `cef_kaomoji::largeur_unites` : la fenêtre FINIE tient dans
/// `PART_ECRAN`, sinon le `✕` sort à droite d'un écran étroit.
fn colonnes(largeur_ecran: i32) -> i32 {
    let budget = (largeur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE - 2 * (MARGE + SOUPLESSE) - DEFILEMENT;
    ((budget + ESPACE) / (LARGEUR_CASE + ESPACE)).clamp(2, COLONNES_CIBLE)
}

/// La hauteur d'un onglet, en unités de page, pour `colonnes` colonnes.
fn hauteur_onglet(langue: &phonetique::Langue, colonnes: i32) -> i32 {
    langue
        .groupes
        .iter()
        .map(|g| {
            let lignes = (g.symboles.len() as i32 + colonnes - 1) / colonnes;
            HAUTEUR_TITRE + lignes * HAUTEUR_CASE + (lignes - 1).max(0) * ESPACE + ESPACE_GROUPE
        })
        .sum()
}

/// **LA TAILLE DE LA FENÊTRE**, en pixels physiques : la grille de l'onglet le plus
/// haut, plafonnée à `PART_ECRAN` dans les deux sens — la page défile au-delà.
fn taille_pour_tout_le_contenu(largeur_ecran: i32, hauteur_ecran: i32) -> [i32; 2] {
    let n = colonnes(largeur_ecran);
    let largeur = n * LARGEUR_CASE + (n - 1) * ESPACE + 2 * (MARGE + SOUPLESSE) + DEFILEMENT;
    let contenu = LANGUES.iter().map(|l| hauteur_onglet(l, n)).max().unwrap_or(0);
    let hauteur = BANDE + ONGLETS + contenu + SOURCE + 2 * (MARGE + SOUPLESSE);
    let plafond = (hauteur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE;
    [largeur * PX_PAR_UNITE, hauteur.min(plafond) * PX_PAR_UNITE]
}

/// **LE RECTANGLE D'OUVERTURE — AU CENTRE DE L'ÉCRAN PRIMAIRE**, comme les kaomojis.
pub fn rect_pour_ecran_primaire() -> [i32; 4] {
    let (largeur, hauteur) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let [l, h] = cef_popup::taille_aux_textes(largeur, hauteur, taille_pour_tout_le_contenu);
    [((largeur - l) / 2).max(0), ((hauteur - h) / 2).max(0), l, h]
}

/// Ouvre ou referme la fenêtre. Appelée par le bras de clic de l'applet.
pub fn toggle(rect: [i32; 4], gfx: &GfxDevice) {
    // Déjà ouverte : la remonter au premier plan si elle est enterrée, la cacher
    // si elle y est déjà (voir `cef_popup::basculer_ou_cacher_si_ouvert`).
    if cef_popup::basculer_ou_cacher_si_ouvert(&SLOT) {
        return;
    }
    crate::diag!("[phonetique] ouverture : rect {rect:?} (x,y,largeur,hauteur)");
    oublier_l_etat_pousse();
    // Le zoom de la page suit la taille que `rect_pour_ecran_primaire` a donnée.
    cef_popup::regler_zoom_textes(&SLOT, crate::win32::taille_panneaux::global(crate::win32::taille_panneaux::TEXTES), rect);
    cef_popup::montrer_fenetre(&SLOT, &SPEC, rect, gfx);
    RAFALE.with(|r| r.set(6));
    push_state();
}

/// **LE DESSIN — SANS LUI, LA FENÊTRE EST INVISIBLE.** ⛔ Et surtout PAS
/// `resize_if_needed` (voir `cef_caracteres`).
pub fn render_if_visible(tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// La copie du back buffer pour le harnais (voir `cef_kaomoji::debug_dump_backbuffer`).
pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

/// **OUBLIE LE DERNIER ÉTAT POUSSÉ** : le prochain `push_state` repart pour de bon. Appelé à l'ouverture, ET quand la
/// page dit `ready` — sans quoi l'état poussé à la PREMIÈRE ouverture, avant la fin du chargement, était perdu
/// (la fenêtre restait VIDE) et la rafale ne le renvoyait pas, l'état étant identique.
fn oublier_l_etat_pousse() {
    PAYLOAD.with(|p| *p.borrow_mut() = None);
}

/// L'état de la page : les deux onglets, leurs groupes et leurs symboles. ⚠️ **LA
/// TABLE VIENT D'ICI, PAS DE LA PAGE** — une seconde copie dans `phonetique.html`
/// divergerait au premier symbole ajouté.
fn etat_json() -> String {
    let langues: Vec<serde_json::Value> = LANGUES
        .iter()
        .map(|l| {
            let groupes: Vec<serde_json::Value> = l
                .groupes
                .iter()
                .map(|g| {
                    let symboles: Vec<serde_json::Value> = g
                        .symboles
                        .iter()
                        .map(|e| serde_json::json!({ "s": e.symbole, "ex": e.exemple, "note": e.note, "lire": phonetique::texte_a_lire(e).is_some(), "seul": phonetique_sons::fichier_du_son(l.code, e.symbole).is_some() }))
                        .collect();
                    serde_json::json!({ "nom": g.nom, "symboles": symboles })
                })
                .collect();
            serde_json::json!({ "nom": l.nom, "code": l.code, "source": l.source, "groupes": groupes, "voix": voix_json(l.code) })
        })
        .collect();
    serde_json::json!({ "langues": langues, "epingle": crate::config::load_phonetique_premier_plan() }).to_string()
}

/// **L'ÉCOUTE D'UNE LANGUE** pour la page : une voix de CETTE langue est-elle installée ? Sinon,
/// laquelle proposer (la voix par défaut de la langue, sa taille de téléchargement, le moteur
/// compris s'il manque) et où en est son installation. ⚠️ Jamais installé d'office : c'est la
/// décision de l'utilisateur pour la lecture à voix haute, et la page ne fait que PROPOSER.
fn voix_json(code: &str) -> serde_json::Value {
    if lecture_voix::voix_disponible(code) {
        return serde_json::json!({ "dispo": true });
    }
    let offre = installation::voix_par_defaut_pour(code);
    if offre.langue != code {
        return serde_json::json!({ "dispo": false, "offre": null });
    }
    let moteur_manque = installation::etat(installation::CLE_MOTEUR) != installation::Etat::Installe;
    let octets = offre.octets + if moteur_manque { catalogue::OCTETS_MOTEUR } else { 0 };
    let progression = match (installation::etat(installation::CLE_MOTEUR), installation::etat(offre.id)) {
        (installation::Etat::Echec(m), _) | (_, installation::Etat::Echec(m)) => serde_json::json!({ "etat": "echec", "message": m }),
        _ if installation::une_installation_est_en_cours() => {
            let pourcent = match installation::etat(offre.id) {
                installation::Etat::Telechargement { recu, total: Some(total) } if total > 0 => Some(recu * 100 / total),
                _ => None,
            };
            serde_json::json!({ "etat": "encours", "pourcent": pourcent })
        }
        _ => serde_json::json!({ "etat": "absent" }),
    };
    serde_json::json!({ "dispo": false, "offre": { "nom": offre.nom, "octets": octets }, "installation": progression })
}

/// Repousse l'état si la page ne l'a pas encore reçu (voir `RAFALE`).
pub fn push_state() {
    let json = etat_json();
    let change = PAYLOAD.with(|p| {
        let mut p = p.borrow_mut();
        if p.as_deref() == Some(json.as_str()) {
            false
        } else {
            *p = Some(json.clone());
            true
        }
    });
    if change {
        cef_popup::execute_js(&SLOT, &format!("if (window.setState) window.setState({json})"));
    }
}

/// **À APPELER À CHAQUE FRAME** — entretient la rafale et applique le premier plan.
pub fn refresh_if_visible() {
    if !cef_popup::is_visible(&SLOT) {
        return;
    }
    appliquer_le_premier_plan();
    let generation = installation::generation();
    if GENERATION_VUE.with(|g| g.replace(generation)) != generation {
        push_state();
    }
    let restante = RAFALE.with(|r| r.get());
    if restante > 0 {
        RAFALE.with(|r| r.set(restante - 1));
        push_state();
    }
}

/// La punaise — le réglage est le nôtre (une `fenetre: true` porte la sienne).
fn appliquer_le_premier_plan() {
    let Some(hwnd) = cef_popup::hwnd(&SLOT) else { return };
    let rang = if crate::config::load_phonetique_premier_plan() { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) };
    unsafe {
        let _ = SetWindowPos(hwnd, rang, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// **CE QUE LA PAGE DEMANDE** : les trois gestes de la fenêtre, les deux de la grille.
pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("phonetique/") else { continue };
        let mut morceaux = reste.split('/');
        let (Some(verbe), index) = (morceaux.next(), morceaux.next()) else { continue };
        match verbe {
            "ready" => {
                oublier_l_etat_pousse();
                push_state();
            }
            "deplacer" => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::deplacer_par_le_systeme(hwnd, "phonetique");
                }
            }
            "fermer" => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::cacher_fenetre(hwnd);
                }
            }
            "epingler" => {
                let actif = !crate::config::load_phonetique_premier_plan();
                crate::config::save_phonetique_premier_plan(actif);
                crate::diag!("[phonetique] premier plan = {actif}");
                appliquer_le_premier_plan();
                push_state();
            }
            "ecouter" => {
                let Some(index) = index.and_then(|i| i.parse::<usize>().ok()) else {
                    crate::diag!("[phonetique] index illisible");
                    continue;
                };
                let Some((code, texte)) = texte_a_lire_par_index(index) else {
                    crate::diag!("[phonetique] rien à lire à l'index {index}");
                    continue;
                };
                if !lecture_voix::dire_un_mot(&texte, code) {
                    crate::diag!("[phonetique] écoute impossible ({code}) : pas de voix, ou synthèse refusée");
                }
            }
            "ecouter-seul" => {
                let Some(index) = index.and_then(|i| i.parse::<usize>().ok()) else {
                    crate::diag!("[phonetique] index illisible");
                    continue;
                };
                let Some(chemin) = son_par_index(index) else {
                    crate::diag!("[phonetique] pas de son seul à l'index {index}");
                    continue;
                };
                // Un VRAI enregistrement (Wikipédia), joué par MCI : aucune voix à installer.
                if let Err(e) = crate::win32::son::jouer_ecoute(&chemin) {
                    crate::diag!("[phonetique] ⛔ son seul illisible ({}) : {e}", chemin.display());
                }
            }
            "installer" => {
                // ⛔ Le code vient de la page : il ne sert qu'à CHERCHER dans nos deux onglets.
                let Some(langue) = LANGUES.iter().find(|l| Some(l.code) == index) else {
                    crate::diag!("[phonetique] installation d'une langue inconnue : {index:?}");
                    continue;
                };
                let voix = installation::voix_par_defaut_pour(langue.code);
                if voix.langue == langue.code && installation::lancer_voix(voix.id) {
                    crate::diag!("[phonetique] installation de la voix {} demandée", voix.id);
                    push_state();
                }
            }
            "frapper" | "copier" => {
                // ⚠️ **L'INDEX, PAS LE SYMBOLE** — même raison que les kaomojis : `ˈ`,
                // `.` ou `'` dans une URL demanderaient un échappement, et une erreur
                // d'échappement serait SILENCIEUSE.
                let Some(index) = index.and_then(|i| i.parse::<usize>().ok()) else {
                    crate::diag!("[phonetique] index illisible");
                    continue;
                };
                let Some(symbole) = symbole_par_index(index) else {
                    crate::diag!("[phonetique] index hors table : {index}");
                    continue;
                };
                if verbe == "frapper" {
                    crate::win32::cible_de_frappe::frapper_dans_la_cible(symbole);
                } else {
                    crate::win32::clipboard::write_text(symbole);
                    crate::diag!("[phonetique] copie : {symbole:?}");
                }
            }
            autre => crate::diag!("[phonetique] verbe inconnu : {autre:?}"),
        }
    }
}

/// **LE MOT À DIRE D'UN INDEX GLOBAL**, avec la langue de SON onglet (pas celle de la détection).
fn texte_a_lire_par_index(index: usize) -> Option<(&'static str, String)> {
    let (code, e) = entree_par_index(index)?;
    phonetique::texte_a_lire(e).map(|texte| (code, texte))
}

/// **LE SON SEUL D'UN INDEX GLOBAL** : le chemin du MP3 de son symbole, `None` s'il n'a pas d'enregistrement
/// (voir `phonetique_sons`). L'index est celui des onglets : la langue vient de l'onglet où l'on a cliqué.
fn son_par_index(index: usize) -> Option<PathBuf> {
    let (code, e) = entree_par_index(index)?;
    let fichier = phonetique_sons::fichier_du_son(code, e.symbole)?;
    let dossier = std::env::current_exe().ok()?.parent()?.to_path_buf();
    Some(phonetique_sons::chemin_du_son(&dossier, fichier))
}

/// **L'ENTRÉE D'UN INDEX GLOBAL** et le code de la langue de son onglet — onglets puis groupes, dans l'ordre de
/// la page. L'ÉCOUTE DES MOTS et celle du SON SEUL partent de là : une seule règle pour « quel symbole ».
fn entree_par_index(index: usize) -> Option<(&'static str, &'static Symbole)> {
    let mut reste = index;
    for langue in LANGUES {
        let n: usize = langue.groupes.iter().map(|g| g.symboles.len()).sum();
        if reste < n {
            return langue.groupes.iter().flat_map(|g| g.symboles.iter()).nth(reste).map(|e| (langue.code, e));
        }
        reste -= n;
    }
    None
}

/// **LE SYMBOLE D'UN INDEX GLOBAL** — onglets, puis groupes, dans l'ordre de la page.
fn symbole_par_index(index: usize) -> Option<&'static str> {
    phonetique::entrees().nth(index).map(|e| e.symbole)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut cadre = windows::Win32::Foundation::RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut cadre) }.is_ok() {
            let rect = [cadre.left, cadre.top, cadre.right - cadre.left, cadre.bottom - cadre.top];
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            return LRESULT(code_pour_point(rect, (x, y)) as isize);
        }
    }
    if msg == WM_CLOSE {
        cef_popup::cacher_fenetre(hwnd);
        return LRESULT(0);
    }
    if let Some(resultat) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return resultat;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Le code de `WM_NCHITTEST` : les huit bords et coins, sinon le client. ⚠️ La
/// CINQUIÈME copie (voir `cef_kaomoji::code_pour_point`, qui dit pourquoi elle
/// n'est pas encore factorisée).
fn code_pour_point(rect: [i32; 4], (x, y): (i32, i32)) -> i32 {
    const BORD: i32 = 12;
    let (gauche, haut) = (x < rect[0] + BORD, y < rect[1] + BORD);
    let (droite, bas) = (x >= rect[0] + rect[2] - BORD, y >= rect[1] + rect[3] - BORD);
    match (gauche, droite, haut, bas) {
        (true, _, true, _) => 13,
        (_, true, true, _) => 14,
        (true, _, _, true) => 16,
        (_, true, _, true) => 17,
        (true, _, _, _) => 10,
        (_, true, _, _) => 11,
        (_, _, true, _) => 12,
        (_, _, _, true) => 15,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verbes_connus() -> [&'static str; 9] {
        ["frapper", "copier", "deplacer", "epingler", "fermer", "ecouter", "ecouter-seul", "installer", "ready"]
    }

    /// ⭐ **LA PAGE ET RUST PARLENT LE MÊME LANGAGE** — même contrat que
    /// `cef_kaomoji` : l'URL entière pour la grille, `go("…")` pour la fenêtre.
    #[test]
    fn les_verbes_de_la_page_sont_exactement_ceux_du_dispatch() {
        let page = include_str!("../../assets/popups/phonetique.html");
        const PREFIXE: &str = "neuradesk://phonetique/";
        let mut vus: Vec<&str> = Vec::new();
        for (i, _) in page.match_indices(PREFIXE) {
            let reste = &page[i + PREFIXE.len()..];
            let verbe = reste.split('/').next().unwrap_or("");
            if verbes_connus().contains(&verbe) {
                vus.push(verbe);
            } else {
                assert!(reste.starts_with("\" +"), "verbe inconnu dans la page : {verbe:?}");
            }
        }
        for morceau in page.split("go(\"").skip(1) {
            let verbe = morceau.split('"').next().unwrap_or("");
            assert!(verbes_connus().contains(&verbe), "verbe inconnu passé à `go` : {verbe:?}");
            vus.push(verbe);
        }
        for attendu in verbes_connus() {
            assert!(vus.contains(&attendu), "la page n'appelle jamais `{attendu}`");
        }
    }

    /// **L'INDEX GLOBAL DÉSIGNE EXACTEMENT CE QUE LA PAGE AFFICHE AU MÊME RANG** —
    /// onglets puis groupes, dans l'ordre du JSON. Sinon un clic écrirait le symbole
    /// du voisin, ce qui ne se verrait qu'à l'usage.
    #[test]
    fn l_etat_porte_les_deux_onglets_et_l_index_designe_le_bon() {
        let json: serde_json::Value = serde_json::from_str(&etat_json()).expect("un JSON valide");
        let langues = json["langues"].as_array().expect("un tableau d'onglets");
        assert_eq!(langues.len(), 2);
        assert_eq!(langues[0]["nom"], "Français");
        assert_eq!(langues[1]["nom"], "Anglais");
        let mut rang = 0;
        for langue in langues {
            for groupe in langue["groupes"].as_array().expect("des groupes") {
                for symbole in groupe["symboles"].as_array().expect("des symboles") {
                    assert_eq!(symbole_par_index(rang), symbole["s"].as_str(), "l'index {rang} ne désigne pas le bon");
                    rang += 1;
                }
            }
        }
        assert_eq!(rang, 105);
        assert_eq!(symbole_par_index(rang), None, "au-delà de la table, on le DIT");
    }

    /// ⭐ **LA FENÊTRE TIENT SUR L'ÉCRAN** — en largeur comme en hauteur — et sur un
    /// grand écran elle a ses neuf colonnes.
    #[test]
    fn la_fenetre_tient_sur_l_ecran() {
        for (l_ecran, h_ecran) in [(3840, 2160), (2560, 1440), (1920, 1080), (1366, 768)] {
            let [l, h] = taille_pour_tout_le_contenu(l_ecran, h_ecran);
            assert!(l <= l_ecran * PART_ECRAN / 100, "déborde en largeur : {l} sur {l_ecran}");
            assert!(h <= h_ecran * PART_ECRAN / 100, "déborde en hauteur : {h} sur {h_ecran}");
            assert!(h > (BANDE + ONGLETS) * PX_PAR_UNITE, "et elle a sa bande et ses onglets");
        }
        assert_eq!(colonnes(3840), COLONNES_CIBLE);
        // 1920 × 85 % / 3 = 544 unités, moins 30 de marges et de barre : quatre cases.
        assert_eq!(colonnes(1920), 4);
    }

    /// La hauteur d'un onglet compte ses titres et ses lignes — l'anglais, le plus
    /// long, à huit colonnes : 2 + 2 + 4 + 2 + 1 lignes, cinq titres.
    #[test]
    fn la_hauteur_d_un_onglet_compte_titres_et_lignes() {
        let lignes = 2 + 2 + 4 + 2 + 1;
        let espaces_internes = (1 + 1 + 3 + 1) * ESPACE;
        let attendu = 5 * (HAUTEUR_TITRE + ESPACE_GROUPE) + lignes * HAUTEUR_CASE + espaces_internes;
        assert_eq!(hauteur_onglet(&LANGUES[1], 8), attendu);
    }

    #[test]
    fn le_facteur_de_la_page_est_bien_celui_du_zoom() {
        assert_eq!(PX_PAR_UNITE as f64, cef_popup::CONTENT_ZOOM_FACTOR);
    }

    /// Les chiffres de la géométrie sont ceux de la page — un écart y ferait une
    /// fenêtre trop courte en silence.
    #[test]
    fn la_page_porte_les_memes_chiffres() {
        let page = include_str!("../../assets/popups/phonetique.html");
        for attendu in [
            format!("width: {LARGEUR_CASE}px"),
            format!("height: {HAUTEUR_CASE}px"),
            format!("gap: {ESPACE}px"),
            format!("margin-bottom: {ESPACE_GROUPE}px"),
            format!("repeat(auto-fill, {LARGEUR_CASE}px)"),
        ] {
            assert!(page.contains(&attendu), "la page ne porte pas « {attendu} »");
        }
        // L'ascenseur est celui de toute l'application, dans `style.css`.
        let style = include_str!("../../assets/popups/style.css");
        assert!(page.contains(r#"href="style.css""#));
        assert!(style.contains(&format!("\n::-webkit-scrollbar {{ width: {DEFILEMENT}px")));
    }

    /// ⭐ **L'INDEX D'ÉCOUTE DÉSIGNE LE BON MOT, DANS LA BONNE LANGUE** : « épi » en `fr`, « sheep » en
    /// `en` — jamais l'inverse, sinon un mot anglais serait lu par une voix française.
    #[test]
    fn l_index_d_ecoute_porte_la_langue_de_son_onglet() {
        assert_eq!(texte_a_lire_par_index(0), Some(("fr", "épi, il, lyre, midi".to_string())));
        let premier_anglais = LANGUES[0].groupes.iter().map(|g| g.symboles.len()).sum::<usize>();
        assert_eq!(texte_a_lire_par_index(premier_anglais), Some(("en", "sheep, see, team, green".to_string())));
        assert_eq!(texte_a_lire_par_index(105), None, "au-delà de la table");
        let ar = phonetique::entrees().position(|e| e.symbole == "ʀ").unwrap();
        assert_eq!(texte_a_lire_par_index(ar), None, "pas de mot à dire pour ʀ");
    }

    /// ⭐ **LA PREMIÈRE OUVERTURE** (même défaut que les kaomojis, mesuré le 2026-12-18 : fenêtre VIDE) — l'état
    /// poussé avant la fin du chargement de la page est perdu, et `PAYLOAD` empêche la rafale de le renvoyer.
    /// La page dit `ready` quand `setState` existe ; Rust oublie alors ce qu'il croit avoir poussé.
    #[test]
    fn le_ready_de_la_page_fait_oublier_l_etat_deja_pousse() {
        PAYLOAD.with(|p| *p.borrow_mut() = Some("etat deja pousse".to_string()));
        oublier_l_etat_pousse();
        assert_eq!(PAYLOAD.with(|p| p.borrow().clone()), None);
    }

    #[test]
    fn la_page_annonce_qu_elle_est_prete_apres_avoir_defini_set_state() {
        let page = include_str!("../../assets/popups/phonetique.html");
        let definition = page.find("window.setState = function").expect("la page définit setState");
        let annonce = page.find("go(\"ready\")").expect("la page annonce `ready`");
        assert!(annonce > definition, "`ready` doit venir APRÈS la définition de `setState`");
    }

    /// ⭐ **LE SON SEUL DÉSIGNÉ PAR L'INDEX PORTE LA LANGUE DE SON ONGLET** : « ʃ » existe dans les deux
    /// tables et se dit avec la voix de l'onglet où l'on a cliqué (un seul enregistrement par symbole).
    #[test]
    fn l_index_du_son_seul_porte_la_langue_de_son_onglet() {
        let rang = |code: &str, symbole: &str| {
            let debut: usize = LANGUES.iter().take_while(|l| l.code != code).map(|l| l.groupes.iter().map(|g| g.symboles.len()).sum::<usize>()).sum();
            let langue = LANGUES.iter().find(|l| l.code == code).unwrap();
            debut + langue.groupes.iter().flat_map(|g| g.symboles.iter()).position(|e| e.symbole == symbole).unwrap()
        };
        let nom = |i: usize| son_par_index(i).and_then(|c| c.file_stem().map(|n| n.to_string_lossy().into_owned()));
        assert_eq!(nom(rang("fr", "ʃ")).as_deref(), Some("voiceless-palato-alveolar-sibilant"));
        assert_eq!(nom(rang("en", "ʃ")), nom(rang("fr", "ʃ")), "le même enregistrement dans les deux onglets");
        assert_eq!(nom(rang("fr", "i")).as_deref(), Some("close-front-unrounded-vowel"));
        assert!(son_par_index(rang("fr", "ʃ")).unwrap().to_string_lossy().ends_with(".mp3"));
        assert_eq!(son_par_index(rang("fr", "'")), None, "l'apostrophe n'a pas de son");
        assert_eq!(son_par_index(rang("en", "ˈ")), None, "l'accent non plus");
        assert_eq!(son_par_index(105), None, "au-delà de la table");
    }

    /// La page ne montre le bouton « son seul » que pour les symboles qui en ont un : `seul` suit la table.
    #[test]
    fn l_etat_dit_quels_symboles_ont_un_son_seul() {
        let json: serde_json::Value = serde_json::from_str(&etat_json()).expect("un JSON valide");
        let mut rang = 0;
        for langue in json["langues"].as_array().unwrap() {
            for symbole in langue["groupes"].as_array().unwrap().iter().flat_map(|g| g["symboles"].as_array().unwrap()) {
                assert_eq!(symbole["seul"].as_bool(), Some(son_par_index(rang).is_some()), "« {} » (rang {rang})", symbole["s"]);
                rang += 1;
            }
        }
        let muets = json["langues"].as_array().unwrap().iter().flat_map(|l| l["groupes"].as_array().unwrap()).flat_map(|g| g["symboles"].as_array().unwrap()).filter(|s| s["seul"] == false).count();
        assert_eq!(muets, 29, "5 symboles français (apostrophe, 4 nasales) et 24 anglais (signes, diphtongues, syllabiques)");
    }

    /// Une langue sans voix propose la voix PAR DÉFAUT de cette langue, avec sa taille.
    #[test]
    fn l_etat_porte_l_offre_ou_la_disponibilite_de_chaque_langue() {
        let json: serde_json::Value = serde_json::from_str(&etat_json()).expect("un JSON valide");
        for langue in json["langues"].as_array().unwrap() {
            let voix = &langue["voix"];
            assert!(voix["dispo"].is_boolean(), "{langue}");
            if voix["dispo"] == false {
                assert!(voix["offre"]["octets"].as_u64().unwrap() > 1_000_000, "l'offre dit sa taille : {voix}");
                assert!(["absent", "encours", "echec"].contains(&voix["installation"]["etat"].as_str().unwrap()));
            }
        }
    }

    #[test]
    fn les_huit_bords_sont_reconnus() {
        let rect = [100, 200, 400, 300];
        assert_eq!(code_pour_point(rect, (101, 201)), 13, "coin haut-gauche");
        assert_eq!(code_pour_point(rect, (499, 499)), 17, "coin bas-droit");
        assert_eq!(code_pour_point(rect, (300, 350)), 1, "le CLIENT, pas un bord");
    }
}
