//! **LA FENÊTRE DE L'AGENDA PARTAGÉ** (façon TimeTree) — calendriers colorés, événements,
//! commentaires par événement, mémos, import/export `.ics`. Le modèle est dans
//! `win32::agenda_partage`, la validation de ce que la page demande dans
//! `win32::agenda_actions` : ce fichier ne fait que le câblage (fenêtre, persistance, état).
//!
//! DEMANDE (2026-11-30) : « une applet comme TimeTree » — un calendrier PARTAGÉ avec d'autres
//! personnes (même réseau, via Tailscale), pour une famille peu technique.
//!
//! ⭐ **LA JUMELLE DE `cef_dns`** pour la chrome (une `fenetre: true` au centre de l'écran
//! PRIMAIRE, punaise, croix, bande de titre).
//!
//! ⚠️ **ÉTAPE ACTUELLE : AGENDA LOCAL.** Les données vivent dans `%APPDATA%\NeuraDesk\
//! agenda_partage.json` ; chaque objet porte déjà son identifiant, son horodatage et son
//! auteur, et `Magasin::a_pousser` suit ce qui reste à envoyer : la synchronisation avec le
//! serveur viendra se brancher ici sans changer le modèle.

use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetSystemMetrics, GetWindowRect, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE, WM_NCHITTEST,
};

use crate::gfx::GfxDevice;
use crate::win32::agenda_partage::{self as modele, Date, Evenement, Genre, Magasin, Objet};
use crate::win32::agenda_actions as actions;
use crate::win32::agenda_sync;
use crate::win32::ouvrir_agenda;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec, PART_ECRAN};
use crate::win32::{agenda_ics, file_dialog};

/// L'identifiant du calendrier « Famille » créé d'office (le même sur tous les PC).
const CALENDRIER_PAR_DEFAUT: &str = "00000000000000000000000000000001";
/// Le fichier de l'agenda, dans `%APPDATA%\NeuraDesk`.
const FICHIER: &str = "agenda_partage.json";
/// Le plus gros `.ics` lu (octets).
const ICS_MAX: u64 = 5 * 1024 * 1024;
/// La liste montre les événements des 60 prochains jours.
const JOURS_DE_LISTE: i64 = 60;
/// Les rappels se vérifient toutes les 20 secondes, pas à chaque image.
const PERIODE_RAPPELS: std::time::Duration = std::time::Duration::from_secs(20);
/// Le fichier d'une demande d'ouverture (clic sur un toast) est regardé deux fois par seconde.
const PERIODE_DEMANDE: std::time::Duration = std::time::Duration::from_millis(500);
/// Le fichier des rappels déjà sonnés (clé `<événement>@<jour>`).
const FICHIER_RAPPELS: &str = "agenda_rappels.json";

/// ⭐ **LA COPIE LOCALE, PARTAGÉE ENTRE LES FILS** : l'interface, le fil de synchro et l'écouteur
/// (`agenda_sync`) la touchent. ⛔ Jamais de verrou tenu pendant un appel réseau ; seul le fil de
/// l'interface écrit le fichier et pousse l'état à la page (voir `a_sauver`).
pub static MAGASIN: Mutex<Magasin> = Mutex::new(Magasin::new());

/// Verrouille la copie locale le temps de `f` (un verrou empoisonné par un fil tombé est repris :
/// mieux vaut un agenda lisible qu'une fenêtre morte).
pub fn avec_magasin<R>(f: impl FnOnce(&mut Magasin) -> R) -> R {
    let mut garde = MAGASIN.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut garde)
}

/// Un rappel sonné et pas encore vu : la cloche de la barre le montre jusqu'à ce qu'on ouvre l'agenda.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EnAttente {
    cle: String,
    titre: String,
    date: Date,
}

/// Lue par le fil de l'interface seulement (la barre et l'agenda), mais gardée dans un `Mutex` comme
/// la copie locale : un `static` ne peut pas être `thread_local` ET lu depuis `app`.
static EN_ATTENTE: Mutex<Vec<EnAttente>> = Mutex::new(Vec::new());

/// Garde les rappels d'aujourd'hui ou à venir : un rappel de la veille que personne n'a vu n'a plus de
/// raison de faire clignoter la cloche. PURE, donc testée.
fn garder_les_actuels(liste: &mut Vec<EnAttente>, auj: Date) {
    liste.retain(|r| r.date >= auj);
}

/// Ce que la cloche doit signaler pour l'agenda, au format de ses autres rappels.
pub fn rappels_en_attente() -> Vec<crate::win32::fetes::Rappel> {
    let mut liste = EN_ATTENTE.lock().unwrap_or_else(|e| e.into_inner());
    garder_les_actuels(&mut liste, aujourdhui());
    liste
        .iter()
        .map(|r| crate::win32::fetes::Rappel {
            nom: r.titre.clone(),
            raison: crate::win32::fetes::RaisonRappel::Agenda,
            precision: Some(r.cle.clone()),
        })
        .collect()
}

pub fn a_des_rappels_en_attente() -> bool {
    !rappels_en_attente().is_empty()
}

/// Les rappels ont été vus (l'agenda s'ouvre) : la cloche n'a plus à les montrer.
pub fn acquitter_les_rappels() {
    EN_ATTENTE.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// `true` quand un clic sur un toast d'agenda a demandé l'ouverture (voir `ouvrir_agenda`). Le fichier
/// n'est regardé que deux fois par seconde : cette fonction est appelée à chaque image.
pub fn demande_d_ouverture() -> bool {
    let maintenant = std::time::Instant::now();
    if PROCHAINE_DEMANDE.with(|p| p.get()).is_some_and(|t| maintenant < t) {
        return false;
    }
    PROCHAINE_DEMANDE.with(|p| p.set(Some(maintenant + PERIODE_DEMANDE)));
    ouvrir_agenda::prendre_la_demande()
}

/// Ouvre l'agenda s'il ne l'est pas (contrairement à `toggle`, ne le referme jamais).
pub fn ouvrir(rect: [i32; 4], gfx: &GfxDevice) {
    if !cef_popup::is_visible(&SLOT) {
        toggle(rect, gfx);
    }
}

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    static RAFALE: Cell<u32> = const { Cell::new(0) };
    /// Les calendriers CACHÉS sur ce PC (un choix local, jamais partagé).
    static MASQUES: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    static MOIS: Cell<(i32, u32)> = const { Cell::new((2026, 1)) };
    static JOUR: Cell<Option<Date>> = const { Cell::new(None) };
    /// La dernière issue montrée par la page (`""` = aucune), plus un nombre éventuel.
    /// Les rappels déjà sonnés ; `None` tant que le fichier n'est pas lu.
    static DEJA_SONNES: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
    static PROCHAINE_DEMANDE: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static PROCHAINE_VERIF: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// Le code d'invitation montré (demandé par « Inviter »), jusqu'à ce qu'on quitte ou rejoigne.
    static INVITATION: RefCell<Option<String>> = const { RefCell::new(None) };
    static CHARGE: Cell<bool> = const { Cell::new(false) };
    static MESSAGE: RefCell<(String, usize)> = const { RefCell::new((String::new(), 0)) };
}

/// Le réglage « rester au premier plan » de CETTE fenêtre (voir `cef_dns`).
const PREMIER_PLAN: &str = "agenda_premier_plan";

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskAgendaWindow"),
    window_title: w!("NeuraDesk — Agenda partagé"),
    html_file: "agenda.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    // `fades: false` est OBLIGATOIRE pour une fenêtre (voir `cef_maths::SPEC`).
    fades: false,
    fenetre: true,
};

/// Unités de page → pixels physiques : le zoom `CONTENT_ZOOM_FACTOR` (3×).
const PX_PAR_UNITE: i32 = 3;
/// La taille VISÉE, en unités de page, plafonnée à `PART_ECRAN`.
const LARGEUR: i32 = 600;
const HAUTEUR: i32 = 740;

fn taille_pour_tout_le_contenu(largeur_ecran: i32, hauteur_ecran: i32) -> [i32; 2] {
    let plafond_l = (largeur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE;
    let plafond_h = (hauteur_ecran * PART_ECRAN / 100) / PX_PAR_UNITE;
    [LARGEUR.min(plafond_l) * PX_PAR_UNITE, HAUTEUR.min(plafond_h) * PX_PAR_UNITE]
}

/// **LE RECTANGLE D'OUVERTURE — AU CENTRE DE L'ÉCRAN PRIMAIRE** (voir `cef_jeu2048`).
pub fn rect_pour_ecran_primaire() -> [i32; 4] {
    let (largeur, hauteur) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let [l, h] = cef_popup::taille_aux_textes(largeur, hauteur, taille_pour_tout_le_contenu);
    [((largeur - l) / 2).max(0), ((hauteur - h) / 2).max(0), l, h]
}

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// Voir `cef_maths::recaler_si_il_ne_tient_plus` — ouverte sur la PRIMAIRE.
pub fn recaler_si_il_ne_tient_plus() {
    cef_popup::recaler_si_il_ne_tient_plus(&SLOT);
}

/// Ouvre ou referme la fenêtre. Appelée par le bras de clic de l'applet.
pub fn toggle(rect: [i32; 4], gfx: &GfxDevice) {
    if cef_popup::basculer_ou_cacher_si_ouvert(&SLOT) {
        return;
    }
    crate::diag!("[agenda] ouverture : rect {rect:?} (x,y,largeur,hauteur)");
    charger();
    let auj = aujourdhui();
    MOIS.with(|m| m.set((auj.an, auj.mois)));
    JOUR.with(|j| j.set(Some(auj)));
    MESSAGE.with(|m| *m.borrow_mut() = (String::new(), 0));
    PAYLOAD.with(|p| *p.borrow_mut() = None);
    cef_popup::regler_zoom_textes(&SLOT, crate::win32::taille_panneaux::global(crate::win32::taille_panneaux::TEXTES), rect);
    cef_popup::montrer_fenetre(&SLOT, &SPEC, rect, gfx);
    RAFALE.with(|r| r.set(6));
    push_state();
}

pub fn render_if_visible(tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

// ───────────────────────────── données ─────────────────────────────

fn aujourdhui() -> Date {
    let t = unsafe { GetLocalTime() };
    Date::nouvelle(t.wYear as i32, t.wMonth as u32, t.wDay as u32).unwrap_or(Date { an: 2026, mois: 1, jour: 1 })
}

/// Le nom de l'auteur des modifications faites ICI : l'utilisateur Windows.
fn auteur() -> String {
    std::env::var("USERNAME").unwrap_or_default().chars().take(40).collect::<String>()
}

/// Relit le fichier ; en l'absence de calendrier, en crée un (« Famille »).
fn charger() {
    let valeur: Value = crate::config::config_path(FICHIER)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null);
    let mut magasin = Magasin::depuis_json(&valeur);
    let masques: BTreeSet<String> = valeur
        .get("masques")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).filter(|id| modele::id_valide(id)).map(str::to_string).collect())
        .unwrap_or_default();
    // ⭐ Le calendrier par défaut a un identifiant FIXE et un horodatage minimal (1) : sur deux PC qui
    // rejoignent le même groupe, c'est le MÊME objet (pas deux « Famille »), et il ne l'emporte jamais
    // sur un renommage ni sur une suppression faits ensuite.
    let cree = magasin.vivants(Genre::Calendrier).next().is_none() && !magasin.objets.contains_key(CALENDRIER_PAR_DEFAUT) && {
        magasin.poser(Objet {
            id: CALENDRIER_PAR_DEFAUT.to_string(),
            genre: Genre::Calendrier,
            calendrier: String::new(),
            donnees: json!({ "nom": "Famille", "couleur": actions::COULEUR_DEFAUT }),
            modifie: 1,
            supprime: false,
            auteur: String::new(),
        });
        true
    };
    avec_magasin(|m| *m = magasin);
    CHARGE.with(|c| c.set(true));
    // ⛔ La synchro ne démarre QU'ICI, une fois la copie du disque en place (voir `agenda_sync`).
    agenda_sync::demarrer();
    // Le protocole du toast cliquable existe dès que l'agenda est chargé, avant tout rappel.
    ouvrir_agenda::enregistrer_le_protocole();
    MASQUES.with(|m| *m.borrow_mut() = masques);
    if cree {
        sauver();
    }
}

fn sauver() {
    let mut valeur = avec_magasin(|m| m.en_json());
    valeur["masques"] = json!(MASQUES.with(|m| m.borrow().iter().cloned().collect::<Vec<_>>()));
    if !crate::config::write_config_atomique(FICHIER, valeur.to_string()) {
        crate::diag!("[agenda] ⛔ l'agenda n'a PAS pu être écrit");
    }
}

/// Applique une modification validée, la sauve, et montre son issue.
fn modifier(quoi: &str, f: impl FnOnce(&mut Magasin, &str, i64) -> actions::Resultat) {
    let (auteur, maintenant) = (auteur(), modele::maintenant_ms());
    let issue = avec_magasin(|m| f(m, &auteur, maintenant));
    match issue {
        Ok(()) => {
            sauver();
            agenda_sync::demander();
            MESSAGE.with(|m| *m.borrow_mut() = (String::new(), 0));
        }
        Err(code) => {
            crate::diag!("[agenda] demande refusée : {quoi} ({code})");
            MESSAGE.with(|m| *m.borrow_mut() = (code.to_string(), 0));
        }
    }
    push_state();
}

// ───────────────────────────── l'état de la page ─────────────────────────────

fn couleur_du_calendrier(m: &Magasin, id: &str) -> String {
    m.objets.get(id).and_then(|c| c.donnees.get("couleur")).and_then(Value::as_str).unwrap_or(actions::COULEUR_DEFAUT).to_string()
}

/// Un événement tel que la page le montre : ses données, son calendrier et le jour montré.
fn evenement_json(m: &Magasin, objet: &Objet, e: &Evenement, jour: Date) -> Value {
    let mut v = e.en_donnees();
    v["id"] = json!(objet.id);
    v["calendrier"] = json!(objet.calendrier);
    v["couleur"] = json!(couleur_du_calendrier(m, &objet.calendrier));
    v["jour"] = json!(jour.ecrire());
    v
}

fn jour_choisi() -> Date {
    JOUR.with(|j| j.get()).unwrap_or_else(aujourdhui)
}

/// Les événements VISIBLES (calendrier non masqué) d'un jour.
fn evenements_visibles<'a>(m: &'a Magasin, masques: &BTreeSet<String>, jour: Date) -> Vec<(&'a Objet, Evenement)> {
    modele::evenements_du_jour(m, jour).into_iter().filter(|(o, _)| !masques.contains(&o.calendrier)).collect()
}

fn etat_json() -> String {
    let (an, mois) = MOIS.with(|m| m.get());
    let jour = jour_choisi();
    let masques = MASQUES.with(|m| m.borrow().clone());
    let (message, nombre) = MESSAGE.with(|m| m.borrow().clone());
    let corps = avec_magasin(|m| {
        let m: &Magasin = m;
        let calendriers: Vec<Value> = m
            .vivants(Genre::Calendrier)
            .map(|c| json!({ "id": c.id, "nom": c.donnees["nom"], "couleur": c.donnees["couleur"], "visible": !masques.contains(&c.id) }))
            .collect();
        // La grille du mois : six semaines, du lundi.
        let premier = Date::nouvelle(an, mois, 1).unwrap_or(jour);
        let debut = premier.plus_jours(-(premier.jour_de_semaine() as i64));
        let mut jours: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for i in 0..42 {
            let d = debut.plus_jours(i);
            let liste: Vec<Value> = evenements_visibles(&m, &masques, d)
                .iter()
                .map(|(o, e)| json!({ "id": o.id, "titre": e.titre, "couleur": couleur_du_calendrier(&m, &o.calendrier), "heure": e.en_donnees()["heure"] }))
                .collect();
            if !liste.is_empty() {
                jours.insert(d.ecrire(), liste);
            }
        }
        let du_jour: Vec<Value> = evenements_visibles(&m, &masques, jour).iter().map(|(o, e)| evenement_json(&m, o, e, jour)).collect();
        // La semaine du jour choisi : du lundi au dimanche, événements complets.
        let lundi = jour.plus_jours(-(jour.jour_de_semaine() as i64));
        let semaine: Vec<Value> = (0..7)
            .map(|i| {
                let d = lundi.plus_jours(i);
                let evenements: Vec<Value> = evenements_visibles(&m, &masques, d).iter().map(|(o, e)| evenement_json(&m, o, e, d)).collect();
                json!({ "date": d.ecrire(), "evenements": evenements })
            })
            .collect();
        // La liste : les 60 prochains jours à partir d'AUJOURD'HUI.
        let auj = aujourdhui();
        let liste: Vec<Value> = (0..JOURS_DE_LISTE)
            .filter_map(|i| {
                let d = auj.plus_jours(i);
                let evenements: Vec<Value> = evenements_visibles(&m, &masques, d).iter().map(|(o, e)| evenement_json(&m, o, e, d)).collect();
                (!evenements.is_empty()).then(|| json!({ "date": d.ecrire(), "evenements": evenements }))
            })
            .collect();
        // Les commentaires, groupés par événement, du plus ancien au plus récent.
        let mut commentaires: BTreeMap<String, Vec<&Objet>> = BTreeMap::new();
        let evenement_vivant = |id: &str| m.objets.get(id).is_some_and(|o| o.genre == Genre::Evenement && !o.supprime);
        for c in m.vivants(Genre::Commentaire) {
            if let Some(id) = c.donnees.get("evenement").and_then(Value::as_str).filter(|id| evenement_vivant(id)) {
                commentaires.entry(id.to_string()).or_default().push(c);
            }
        }
        let moi = auteur();
        let commentaires: BTreeMap<String, Vec<Value>> = commentaires
            .into_iter()
            .map(|(id, mut l)| {
                l.sort_by_key(|c| (c.modifie, c.id.clone()));
                let l = l
                    .iter()
                    .map(|c| json!({ "id": c.id, "texte": c.donnees["texte"], "auteur": c.auteur, "modifie": c.modifie, "mien": c.auteur == moi }))
                    .collect();
                (id, l)
            })
            .collect();
        // Les mémos : les non faits d'abord, du plus récent au plus ancien.
        let calendriers_vivants: BTreeSet<&str> = m.vivants(Genre::Calendrier).map(|c| c.id.as_str()).collect();
        let mut memos: Vec<&Objet> = m.vivants(Genre::Memo).filter(|o| calendriers_vivants.contains(o.calendrier.as_str())).collect();
        memos.sort_by_key(|o| (o.donnees.get("fait").and_then(Value::as_bool).unwrap_or(false), std::cmp::Reverse(o.modifie)));
        let memos: Vec<Value> = memos
            .iter()
            .map(|o| json!({ "id": o.id, "calendrier": o.calendrier, "couleur": couleur_du_calendrier(&m, &o.calendrier), "texte": o.donnees["texte"], "fait": o.donnees["fait"], "auteur": o.auteur }))
            .collect();
        json!({ "calendriers": calendriers, "jours": jours, "duJour": du_jour, "semaine": semaine, "liste": liste, "commentaires": commentaires, "memos": memos })
    });
    let mut etat = corps;
    etat["epingle"] = json!(crate::config::load_bool_setting_or(PREMIER_PLAN, false));
    etat["langue"] = json!(crate::ui::langue::courante().code());
    etat["auj"] = json!(aujourdhui().ecrire());
    etat["mois"] = json!(format!("{an:04}-{mois:02}"));
    etat["jour"] = json!(jour.ecrire());
    etat["message"] = json!(message);
    etat["nombre"] = json!(nombre);
    etat["partage"] = agenda_sync::etat_json();
    etat["contenu_local"] = json!(avec_magasin(|m| [Genre::Evenement, Genre::Memo, Genre::Commentaire].iter().any(|g| m.vivants(*g).next().is_some())));
    etat["invitation"] = json!(INVITATION.with(|i| i.borrow().clone()));
    etat.to_string()
}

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

pub fn refresh_if_visible() {
    // Ce que le réseau a changé : le fil de l'interface est le seul à écrire le fichier.
    if agenda_sync::prendre_a_sauver() {
        sauver();
        push_state();
    }
    agenda_sync::fenetre_ouverte(cef_popup::is_visible(&SLOT));
    if agenda_sync::prendre_a_afficher() && cef_popup::is_visible(&SLOT) {
        push_state();
    }
    verifier_les_rappels();
    if !cef_popup::is_visible(&SLOT) {
        return;
    }
    appliquer_le_premier_plan();
    // L'agenda est sous les yeux : les rappels sont vus.
    acquitter_les_rappels();
    let restante = RAFALE.with(|r| r.get());
    if restante > 0 {
        RAFALE.with(|r| r.set(restante - 1));
        push_state();
    }
}

fn appliquer_le_premier_plan() {
    let Some(hwnd) = cef_popup::hwnd(&SLOT) else { return };
    let rang = if crate::config::load_bool_setting_or(PREMIER_PLAN, false) { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) };
    unsafe {
        let _ = SetWindowPos(hwnd, rang, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

// ───────────────────────────── les rappels ─────────────────────────────

fn heure_locale_en_minutes() -> u32 {
    let t = unsafe { GetLocalTime() };
    t.wHour as u32 * 60 + t.wMinute as u32
}

fn lire_deja_sonnes() -> BTreeSet<String> {
    crate::config::config_path(FICHIER_RAPPELS)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .map(|l| l.into_iter().filter(|c| c.len() < 64).collect())
        .unwrap_or_default()
}

/// Fait sonner (toast Windows) les rappels d'événements arrivés à échéance. Appelée à chaque
/// image mais ne travaille que toutes les 20 s ; l'agenda est lu au premier passage, même
/// fenêtre fermée.
fn verifier_les_rappels() {
    let maintenant = std::time::Instant::now();
    if PROCHAINE_VERIF.with(|p| p.get()).is_some_and(|t| maintenant < t) {
        return;
    }
    PROCHAINE_VERIF.with(|p| p.set(Some(maintenant + PERIODE_RAPPELS)));
    if !CHARGE.with(|c| c.get()) {
        charger();
    }
    let mut deja = DEJA_SONNES.with(|d| d.borrow_mut().take()).unwrap_or_else(lire_deja_sonnes);
    let auj = aujourdhui();
    let dus = avec_magasin(|m| modele::rappels_dus(m, auj, heure_locale_en_minutes(), &deja));
    for rappel in &dus {
        let quand = match rappel.heure {
            Some(h) if rappel.date == auj => format!("Aujourd'hui à {:02}:{:02}", h / 60, h % 60),
            Some(h) => format!("{} à {:02}:{:02}", rappel.date.ecrire(), h / 60, h % 60),
            None if rappel.date == auj => "Aujourd'hui".to_string(),
            None => rappel.date.ecrire(),
        };
        // ⭐ Le toast est CLIQUABLE : son corps et son bouton ouvrent l'agenda (voir `ouvrir_agenda`).
        ouvrir_agenda::enregistrer_le_protocole();
        let bouton = [crate::win32::bulle::Lien { libelle: "Ouvrir l'agenda", url: ouvrir_agenda::URL_AGENDA }];
        crate::win32::bulle::notifier_avec_liens(&rappel.titre, &quand, Some(ouvrir_agenda::URL_AGENDA), &bouton);
        deja.insert(rappel.cle.clone());
        // La cloche de la barre le montre aussi, jusqu'à ce qu'on ouvre l'agenda.
        EN_ATTENTE.lock().unwrap_or_else(|e| e.into_inner()).push(EnAttente { cle: rappel.cle.clone(), titre: rappel.titre.clone(), date: rappel.date });
    }
    if !dus.is_empty() {
        // On oublie les clés de plus d'une semaine : le fichier ne grossit pas indéfiniment.
        let limite = auj.plus_jours(-7).ecrire();
        deja.retain(|c| c.rsplit('@').next().is_some_and(|d| d >= limite.as_str()));
        let liste: Vec<&String> = deja.iter().collect();
        if !crate::config::write_config_atomique(FICHIER_RAPPELS, json!(liste).to_string()) {
            crate::diag!("[agenda] ⛔ les rappels sonnés n'ont PAS pu être écrits");
        }
    }
    DEJA_SONNES.with(|d| *d.borrow_mut() = Some(deja));
}

// ───────────────────────────── .ics ─────────────────────────────

fn exporter_ics() {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let liste: Vec<(String, Evenement)> = avec_magasin(|m| {
        let m: &Magasin = m;
        m.vivants(Genre::Evenement).filter_map(|o| Evenement::depuis_donnees(&o.donnees).map(|e| (o.id.clone(), e))).collect()
    });
    let Some(chemin) = file_dialog::enregistrer_sous(proprietaire, "Exporter l'agenda", "agenda", "ics", "Calendrier (.ics)") else { return };
    let ecrit = std::fs::write(&chemin, agenda_ics::exporter(&liste)).is_ok();
    crate::diag!("[agenda] export de {} événement(s) vers « {} » : {ecrit}", liste.len(), chemin.display());
    MESSAGE.with(|m| *m.borrow_mut() = (if ecrit { "exporte" } else { "echec" }.to_string(), liste.len()));
    push_state();
}

fn importer_ics(calendrier: &str) {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::ouvrir(proprietaire, "Importer un calendrier", "ics", "Calendrier (.ics)") else { return };
    let texte = std::fs::metadata(&chemin)
        .ok()
        .filter(|meta| meta.len() <= ICS_MAX)
        .and_then(|_| std::fs::read(&chemin).ok())
        .map(|octets| String::from_utf8_lossy(&octets).into_owned());
    let Some(texte) = texte else {
        MESSAGE.with(|m| *m.borrow_mut() = ("echec".to_string(), 0));
        push_state();
        return;
    };
    let (evenements, ignores) = agenda_ics::importer(&texte);
    let (auteur, maintenant) = (auteur(), modele::maintenant_ms());
    let issue = avec_magasin(|m| actions::importer_evenements(m, calendrier, &evenements, &auteur, maintenant));
    crate::diag!("[agenda] import : {issue:?} ({ignores} ignoré(s))");
    match issue {
        Ok(n) => {
            sauver();
            agenda_sync::demander();
            MESSAGE.with(|m| *m.borrow_mut() = ("importe".to_string(), n));
        }
        Err(code) => MESSAGE.with(|m| *m.borrow_mut() = (code.to_string(), 0)),
    }
    push_state();
}

// ───────────────────────────── ce que la page demande ─────────────────────────────

/// « Rejoindre » : `{ code, garder }`. Le code est vérifié AVANT de toucher à quoi que ce soit.
/// Sans `garder`, les événements, mémos et calendriers de ce PC (hors « Famille » d'office) sont
/// supprimés, pour ne pas les mêler à l'agenda des autres.
fn rejoindre_le_partage(v: &Value) {
    let code = v.get("code").and_then(Value::as_str).unwrap_or("");
    let garder = v.get("garder").and_then(Value::as_bool).unwrap_or(false);
    if crate::win32::agenda_reglages::Reglages::depuis_invitation(code).is_none() {
        MESSAGE.with(|m| *m.borrow_mut() = ("code_invalide".to_string(), 0));
        push_state();
        return;
    }
    if !garder {
        let (auteur, maintenant) = (auteur(), modele::maintenant_ms());
        avec_magasin(|m| {
            let a_retirer: Vec<String> = m.objets.values().filter(|o| !o.supprime && o.id != CALENDRIER_PAR_DEFAUT).map(|o| o.id.clone()).collect();
            for id in a_retirer {
                m.supprimer(&id, &auteur, maintenant);
            }
        });
        sauver();
    }
    agenda_sync::rejoindre(code, true);
    INVITATION.with(|i| *i.borrow_mut() = None);
    MESSAGE.with(|m| *m.borrow_mut() = (String::new(), 0));
    push_state();
}

/// Le JSON (encodé) d'un verbe.
fn json_de(reste: &str) -> Value {
    serde_json::from_str(&crate::win32::cef_dns::decoder(reste)).unwrap_or(Value::Null)
}

/// **CE QUE LA PAGE DEMANDE** : les gestes de la fenêtre, la navigation (`mois/<AAAA-MM>`,
/// `jour/<AAAA-MM-JJ>`, `aujourdhui`), puis les créations et modifications (un JSON encodé),
/// les suppressions (un identifiant) et l'import/export `.ics`.
pub fn dispatch_actions() {
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(verbe) = action.strip_prefix("agenda/") else { continue };
        let (nom, reste) = verbe.split_once('/').unwrap_or((verbe, ""));
        let id = crate::win32::cef_dns::decoder(reste);
        match nom {
            "deplacer" => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::deplacer_par_le_systeme(hwnd, "agenda");
                }
            }
            "fermer" => {
                if let Some(hwnd) = cef_popup::hwnd(&SLOT) {
                    cef_popup::cacher_fenetre(hwnd);
                }
            }
            "epingler" => {
                let actif = !crate::config::load_bool_setting_or(PREMIER_PLAN, false);
                crate::config::save_bool_setting(PREMIER_PLAN, actif);
                appliquer_le_premier_plan();
                push_state();
            }
            // La page est prête : l'état poussé AVANT son script a été perdu.
            "ready" => {
                PAYLOAD.with(|p| *p.borrow_mut() = None);
                push_state();
            }
            "actualiser" => {
                charger();
                push_state();
            }
            "mois" => {
                if let Some((an, mois)) = id.split_once('-').and_then(|(a, m)| Some((a.parse::<i32>().ok()?, m.parse::<u32>().ok()?))) {
                    if let Some(d) = Date::nouvelle(an, mois, 1) {
                        MOIS.with(|m| m.set((d.an, d.mois)));
                        push_state();
                    }
                }
            }
            "jour" => {
                if let Some(d) = Date::lire(&id) {
                    JOUR.with(|j| j.set(Some(d)));
                    MOIS.with(|m| m.set((d.an, d.mois)));
                    push_state();
                }
            }
            "aujourdhui" => {
                let auj = aujourdhui();
                JOUR.with(|j| j.set(Some(auj)));
                MOIS.with(|m| m.set((auj.an, auj.mois)));
                push_state();
            }
            "calendrier-enregistrer" => {
                let v = json_de(reste);
                modifier("calendrier-enregistrer", |m, a, t| actions::enregistrer_calendrier(m, &v, a, t));
            }
            "calendrier-supprimer" => modifier("calendrier-supprimer", |m, a, t| actions::supprimer_calendrier(m, &id, a, t)),
            // Montrer ou cacher un calendrier : un choix LOCAL, sans rien partager.
            "calendrier-voir" => {
                if modele::id_valide(&id) {
                    MASQUES.with(|m| {
                        let mut m = m.borrow_mut();
                        if !m.remove(&id) {
                            m.insert(id.clone());
                        }
                    });
                    sauver();
                    push_state();
                }
            }
            // « Dentiste demain 15h » (voir `win32::saisie_rapide`).
            "rapide" => {
                let v = json_de(reste);
                let texte = v.get("texte").and_then(Value::as_str).unwrap_or("");
                let compris = crate::win32::saisie_rapide::analyser(texte, aujourdhui());
                cef_popup::execute_js(&SLOT, &format!("if (window.rapideFait) window.rapideFait({})", compris.is_some()));
                if let Some(s) = compris {
                    let demande = json!({
                        "calendrier": v.get("calendrier"),
                        "titre": s.titre,
                        "debut": s.jour.ecrire(),
                        "heure": s.heure.map(|m| format!("{:02}:{:02}", m / 60, m % 60)),
                    });
                    JOUR.with(|j| j.set(Some(s.jour)));
                    MOIS.with(|m| m.set((s.jour.an, s.jour.mois)));
                    modifier("rapide", |m, a, t| actions::enregistrer_evenement(m, &demande, a, t));
                }
            }
            "evenement-enregistrer" => {
                let v = json_de(reste);
                modifier("evenement-enregistrer", |m, a, t| actions::enregistrer_evenement(m, &v, a, t));
            }
            "evenement-supprimer" => modifier("evenement-supprimer", |m, a, t| actions::supprimer_evenement(m, &id, a, t)),
            "commentaire-ajouter" => {
                let v = json_de(reste);
                modifier("commentaire-ajouter", |m, a, t| actions::ajouter_commentaire(m, &v, a, t));
            }
            "commentaire-supprimer" => modifier("commentaire-supprimer", |m, a, t| actions::supprimer_commentaire(m, &id, a, t)),
            "memo-enregistrer" => {
                let v = json_de(reste);
                modifier("memo-enregistrer", |m, a, t| actions::enregistrer_memo(m, &v, a, t));
            }
            "memo-fait" => modifier("memo-fait", |m, a, t| actions::basculer_memo(m, &id, a, t)),
            "memo-supprimer" => modifier("memo-supprimer", |m, a, t| actions::supprimer_memo(m, &id, a, t)),
            "partage-creer" => {
                agenda_sync::creer_le_groupe();
                INVITATION.with(|i| *i.borrow_mut() = None);
                push_state();
            }
            "partage-rejoindre" => rejoindre_le_partage(&json_de(reste)),
            "partage-quitter" => {
                agenda_sync::quitter();
                INVITATION.with(|i| *i.borrow_mut() = None);
                push_state();
            }
            "partage-ecoute" => {
                agenda_sync::regler_l_ecoute(id == "1");
                push_state();
            }
            "partage-synchroniser" => {
                agenda_sync::synchroniser_maintenant();
                push_state();
            }
            "partage-inviter" => {
                INVITATION.with(|i| *i.borrow_mut() = agenda_sync::code_d_invitation());
                push_state();
            }
            // « Pas de serveur ? Voir l'aide » : la section d'`aide.html` sur le partage par Tailscale.
            "aide" => crate::win32::cef_aide::demander(AIDE_ANCRE),
            "ics-exporter" => exporter_ics(),
            "ics-importer" => importer_ics(&id),
            autre => crate::diag!("[agenda] verbe inconnu : {autre:?}"),
        }
    }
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

/// L'`id` de la section d'`aide.html` (et `aide.en.html`) que « Voir l'aide » ouvre.
const AIDE_ANCRE: &str = "agenda-partage";

#[cfg(test)]
mod tests {
    use super::*;

    /// Le renvoi de l'agenda tombe sur une section qui existe, dans les DEUX langues.
    #[test]
    fn le_renvoi_vers_l_aide_vise_une_section_existante() {
        let cible = format!("id=\"{AIDE_ANCRE}\"");
        for (nom, aide) in [
            ("aide.html", include_str!("../../assets/popups/aide.html")),
            ("aide.en.html", include_str!("../../assets/popups/aide.en.html")),
        ] {
            assert!(aide.contains(&cible), "{nom} n'a pas de section {AIDE_ANCRE}");
            assert!(aide.contains("tailscale.com/download") && aide.contains("NDAG1."), "{nom} : marche à suivre incomplète");
        }
    }

    fn verbes_connus() -> [&'static str; 28] {
        [
            "deplacer", "epingler", "fermer", "ready", "actualiser", "mois", "jour", "aujourdhui", "calendrier-enregistrer", "calendrier-supprimer",
            "calendrier-voir", "evenement-enregistrer", "evenement-supprimer", "commentaire-ajouter", "commentaire-supprimer", "memo-enregistrer",
            "memo-fait", "memo-supprimer", "ics-exporter", "ics-importer", "partage-creer", "partage-rejoindre", "partage-quitter", "partage-ecoute",
            "partage-synchroniser", "partage-inviter", "aide", "rapide",
        ]
    }

    #[test]
    fn les_verbes_de_la_page_sont_exactement_ceux_du_dispatch() {
        let page = include_str!("../../assets/popups/agenda.html");
        let mut vus: Vec<&str> = Vec::new();
        for morceau in page.split("go(\"").skip(1) {
            let verbe = morceau.split(['"', '/']).next().unwrap_or("");
            assert!(verbes_connus().contains(&verbe), "verbe inconnu passé à `go` : {verbe:?}");
            vus.push(verbe);
        }
        for attendu in verbes_connus() {
            assert!(vus.contains(&attendu), "la page n'appelle jamais `{attendu}`");
        }
        assert!(page.contains("neuradesk://agenda/"), "la page ne parle pas à `agenda/`");
    }

    /// Chaque verbe du dispatch a son bras : un verbe ajouté à la liste sans bras
    /// tomberait dans « verbe inconnu ».
    #[test]
    fn chaque_verbe_connu_a_son_bras() {
        let source = include_str!("cef_agenda.rs");
        for verbe in verbes_connus() {
            assert!(source.contains(&format!("\"{verbe}\" =>")), "pas de bras pour `{verbe}`");
        }
    }

    #[test]
    fn la_fenetre_tient_sur_l_ecran() {
        for (l_ecran, h_ecran) in [(3840, 2160), (2560, 1440), (1920, 1080), (1366, 768)] {
            let [l, h] = taille_pour_tout_le_contenu(l_ecran, h_ecran);
            assert!(l <= l_ecran * PART_ECRAN / 100, "déborde en largeur : {l} sur {l_ecran}");
            assert!(h <= h_ecran * PART_ECRAN / 100, "déborde en hauteur : {h} sur {h_ecran}");
            assert!(l > 0 && h > 0, "une taille positive");
        }
    }

    #[test]
    fn le_facteur_de_la_page_est_bien_celui_du_zoom() {
        assert_eq!(PX_PAR_UNITE as f64, cef_popup::CONTENT_ZOOM_FACTOR);
    }

    fn en_attente(titre: &str, an: i32, mois: u32, jour: u32) -> EnAttente {
        EnAttente { cle: format!("{titre}@{an}-{mois:02}-{jour:02}"), titre: titre.to_string(), date: Date::nouvelle(an, mois, jour).unwrap() }
    }

    #[test]
    fn un_rappel_de_la_veille_ne_fait_plus_clignoter_la_cloche() {
        let auj = Date::nouvelle(2026, 12, 2).unwrap();
        let mut liste = vec![en_attente("hier", 2026, 12, 1), en_attente("aujourd'hui", 2026, 12, 2), en_attente("demain", 2026, 12, 3)];
        garder_les_actuels(&mut liste, auj);
        assert_eq!(liste.iter().map(|r| r.titre.as_str()).collect::<Vec<_>>(), ["aujourd'hui", "demain"]);
    }

    /// ⛔ La cloche doit s'allumer pour un rappel d'agenda même quand il n'y a ni fête ni anniversaire,
    /// et s'éteindre quand on l'a vu : sinon « afficher la cloche » ne marche que les jours de fête.
    #[test]
    fn un_rappel_d_agenda_allume_la_cloche_et_son_acquittement_l_eteint() {
        use crate::win32::fetes::{self, Date as DateFete, RaisonRappel};
        let jour = DateFete { annee: 2026, mois: 12, jour: 2 };
        assert!(!fetes::cloche_clignote_pour(jour, &[]), "rien à signaler : la cloche est éteinte");
        let rappel = crate::win32::fetes::Rappel { nom: "Dentiste".into(), raison: RaisonRappel::Agenda, precision: Some("a@2026-12-02".into()) };
        assert!(fetes::cloche_clignote_pour(jour, std::slice::from_ref(&rappel)), "un rappel d'agenda allume la cloche");
        // Deux rappels différents ont deux empreintes : un second rappel RALLUME la cloche après acquittement.
        let autre = crate::win32::fetes::Rappel { nom: "Dentiste".into(), raison: RaisonRappel::Agenda, precision: Some("a@2026-12-03".into()) };
        assert_ne!(fetes::empreinte_des_rappels(jour, std::slice::from_ref(&rappel)), fetes::empreinte_des_rappels(jour, &[rappel, autre]));
    }

    #[test]
    fn la_grille_du_mois_commence_un_lundi() {
        // Décembre 2026 commence un mardi : la grille remonte au lundi 30 novembre.
        let premier = Date::nouvelle(2026, 12, 1).unwrap();
        assert_eq!(premier.plus_jours(-(premier.jour_de_semaine() as i64)), Date::nouvelle(2026, 11, 30).unwrap());
    }
}
