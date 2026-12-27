//! Le PANNEAU « Lecteur » (livres électroniques et documents ; voir `win32::lecteur`, le modèle,
//! `assets/popups/lecteur.html` et `docs/plans/lecteur-livres.md`).
//!
//! Un PANNEAU comme le client FTP. Rust choisit le fichier (sélecteur Windows), le PUBLIE sous une adresse du canal des
//! grosses données (`cef_data::publier`) et dit à la page de l'ouvrir ; la page, elle, fait tout le rendu (foliate-js,
//! pdf.js) et note où l'on en est.
//!
//! Trois chemins :
//! - page → Rust : `neuradesk://lecteur/<verbe>/…` (segments ENCODÉS un par un) ;
//! - Rust → page : `execute_js` (`window.setState`, `window.lecteur.ouvrir`, `window.lecteur.erreur`) ;
//! - la page lit le livre sur `http://neuradesk-data.invalid/fichier/<n>` (jamais un chemin : seuls les fichiers PUBLIÉS ici).
//!
//! Actions reçues (`"lecteur/<verbe>/…"`) :
//! - `ready`, `close`
//! - `ouvrir` — le sélecteur de fichiers, puis le livre choisi
//! - `ouvrir-livre/<id>` — un livre de la liste « lus récemment » (par son empreinte, jamais par son chemin)
//! - `position/<id>/<fraction>/<cfi>` — où l'on en est (voir `lecteur::Etat::noter`)
//! - `reglages/<taille>/<défilement 0|1>/<thème>/<moteur>` (le moteur est facultatif)
//! - `lire-texte/<n>/<texte>` — met un morceau de texte en file de lecture à voix haute (`n` = 0 : nouvelle lecture, coupe l'ancienne)
//! - `lire-stop` — coupe la lecture
//! - `chercher/<moteur>/<texte>` — ouvre la recherche sur le web dans le navigateur par défaut (voir `lecteur_recherche`)
//! - `oublier/<id>`
//! - `dossier-creer/<parent|->/<nom>`, `dossier-renommer/<id>/<nom>`, `dossier-deplacer/<id>/<parent|->`, `dossier-supprimer/<id>` (les dossiers de rangement : locaux)
//! - `livre-ranger/<id>/<dossier|->`, `livre-supprimer/<id>` (le fichier part À LA CORBEILLE, jamais définitivement)
//! - `annot-ajouter/<livre>/<id>/<genre>/<couleur>/<cfi>/<extrait>` — un surlignage ou un signet (voir `lecteur_annotations`)
//! - `annot-modifier/<livre>/<id>/<couleur>/<note>` et `annot-supprimer/<livre>/<id>`
//!
//! ⛔ **CE QUE LA PAGE ENVOIE N'EST JAMAIS CRU** : l'identifiant doit être une empreinte, un nombre illisible vaut 0, un thème
//! inconnu vaut `auto` (voir `lecteur`). Et le chemin d'un livre ne vient JAMAIS de la page : seulement du sélecteur de fichiers
//! ou de la liste que Rust garde.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::json;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::lecteur::{self, Etat, Reglages};
use crate::win32::lecteur_annotations::Carnet;
use crate::win32::{cef_data, file_dialog};

const FICHIER: &str = "lecteur.json";
const FICHIER_ANNOTATIONS: &str = "lecteur_annotations.json";

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// Le dernier état poussé — sans cette garde, `setState` repartirait à chaque frame.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Les réglages et les livres, lus de `lecteur.json` à la première utilisation.
    static ETAT: RefCell<Option<Etat>> = const { RefCell::new(None) };
    /// La lecture à voix haute : combien de morceaux la page nous a envoyés (0 = pas de lecture), et le dernier rapport rendu.
    static LECTURE_RECUS: Cell<u32> = const { Cell::new(0) };
    static LECTURE_RAPPORT: Cell<(u32, usize)> = const { Cell::new((0, 0)) };
    /// Les annotations de tous les livres, lues de `lecteur_annotations.json` à la première utilisation.
    static CARNET: RefCell<Option<Carnet>> = const { RefCell::new(None) };
}

/// Les empreintes calculées HORS du fil UI (un livre de 300 Mo met une seconde à se lire) : `(chemin, empreinte)`.
static EMPREINTES: Mutex<Vec<(PathBuf, std::io::Result<String>)>> = Mutex::new(Vec::new());

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefLecteurWindow"),
    window_title: w!("NeuraDesk — Lecteur"),
    html_file: "lecteur.html",
    wndproc: Some(wndproc),
    // PANNEAU — même famille que le client FTP.
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// **LES PANNEAUX QUI PARTAGENT LA ZONE LIBRE** — la même liste que `cef_ftp::masquer_les_voisins`, PLUS LE FTP (chaque
/// panneau masque ses voisins ; l'oublier ferait deux panneaux se superposer).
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
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

// ───────────────────────────── l'état, sur disque ─────────────────────────────

fn charger() -> Etat {
    crate::config::config_path(FICHIER).and_then(|chemin| std::fs::read_to_string(chemin).ok()).map(|texte| Etat::depuis_json(&texte)).unwrap_or_default()
}

/// Lit l'état (chargé au premier appel).
fn lire<R>(f: impl FnOnce(&Etat) -> R) -> R {
    ETAT.with(|e| f(e.borrow_mut().get_or_insert_with(charger)))
}

/// Modifie l'état ; `true` (rendu par `f`) = à réécrire sur disque.
fn modifier(f: impl FnOnce(&mut Etat) -> bool) {
    let ecrire = ETAT.with(|e| f(e.borrow_mut().get_or_insert_with(charger)));
    if ecrire {
        ecrire_l_etat();
        crate::win32::lecteur_sync::signaler_un_changement_local();
    }
}

fn ecrire_l_etat() {
    let texte = lire(|etat| etat.en_json().to_string());
    if !crate::config::write_config_atomique(FICHIER, texte) {
        crate::diag!("[lecteur] {FICHIER} n'a pas pu être écrit");
    }
}

fn charger_carnet() -> Carnet {
    crate::config::config_path(FICHIER_ANNOTATIONS).and_then(|chemin| std::fs::read_to_string(chemin).ok()).map(|texte| Carnet::depuis_json(&texte)).unwrap_or_default()
}

fn lire_carnet<R>(f: impl FnOnce(&Carnet) -> R) -> R {
    CARNET.with(|c| f(c.borrow_mut().get_or_insert_with(charger_carnet)))
}

/// Modifie le carnet ; `f` rend `true` si quelque chose a changé (alors réécrit sur disque).
fn modifier_carnet(f: impl FnOnce(&mut Carnet) -> bool) {
    if CARNET.with(|c| f(c.borrow_mut().get_or_insert_with(charger_carnet))) {
        ecrire_le_carnet();
        crate::win32::lecteur_sync::signaler_un_changement_local();
    }
}

fn ecrire_le_carnet() {
    let texte = lire_carnet(|c| c.en_json().to_string());
    if !crate::config::write_config_atomique(FICHIER_ANNOTATIONS, texte) {
        crate::diag!("[lecteur] {FICHIER_ANNOTATIONS} n'a pas pu être écrit");
    }
}

/// Un transfert de fichier vient de finir : un téléchargement réussi donne son chemin au livre ; le reste est dit à la page.
fn terminer_le_transfert() {
    use crate::win32::lecteur_sync::{prendre_le_transfert_termine, Avancement, Sens};
    let Some(t) = prendre_le_transfert_termine() else { return };
    match (t.avancement, t.sens) {
        (Avancement::Fini(Some(chemin)), Sens::Telechargement) => {
            let chemin = chemin.to_string_lossy().into_owned();
            modifier(|e| e.poser_chemin(&t.livre, &chemin));
            appeler("info", &[json!("Livre téléchargé.")]);
        }
        (Avancement::Fini(_), _) => appeler("info", &[json!("Livre envoyé au serveur.")]),
        (Avancement::Echec(motif), _) => refuser(&motif),
        (Avancement::EnCours, _) => {}
    }
    PAYLOAD.with(|p| *p.borrow_mut() = None);
}

/// La synchro serveur (`lecteur_sync`) : réconcilie ICI, sur le fil de l'interface, qui seul touche à l'état et au carnet.
/// Presque gratuit tant que rien n'a changé ni côté serveur ni côté page.
fn passe_de_synchro() {
    if !crate::win32::lecteur_sync::est_actif() {
        return;
    }
    let bilan = ETAT.with(|e| {
        CARNET.with(|c| {
            let (mut e, mut c) = (e.borrow_mut(), c.borrow_mut());
            crate::win32::lecteur_sync::passe_de_l_interface(e.get_or_insert_with(charger), c.get_or_insert_with(charger_carnet))
        })
    });
    if bilan.livres {
        ecrire_l_etat();
    }
    terminer_le_transfert();
    if bilan.carnet {
        ecrire_le_carnet();
    }
}

/// Le livre doit être UN DES NÔTRES (inscrit à l'ouverture) : la page ne crée pas de carnet pour un livre inventé.
fn livre_connu(id: &str) -> bool {
    lire(|e| e.trouver(id).is_some())
}

fn annotations_du_livre(id: &str) -> serde_json::Value {
    lire_carnet(|c| serde_json::Value::Array(c.pour_le_livre(id).iter().map(|a| a.en_json()).collect()))
}

fn maintenant_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ───────────────────────────── page ⇄ Rust ─────────────────────────────

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("lecteur")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
    // ⚠️ ON NE PREND PAS LE FOCUS : le panneau s'ouvre pour lire, les touches iront à la page au premier clic.
}

/// Repousse l'état si la fenêtre est visible — à chaque frame ; `PAYLOAD` rend l'appel gratuit tant que rien ne change.
pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
    }
}

fn etat_json() -> serde_json::Value {
    let mut v = lire(Etat::en_json);
    v["contentScale"] = json!(CONTENT_SCALE.with(Cell::get));
    v["sync"] = crate::win32::lecteur_sync::etat_json();
    v
}

fn push_state() {
    let payload = etat_json().to_string();
    if PAYLOAD.with(|p| p.borrow().as_deref() == Some(payload.as_str())) {
        return;
    }
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    PAYLOAD.with(|p| *p.borrow_mut() = Some(payload));
}

fn appeler(fonction: &str, arguments: &[serde_json::Value]) {
    let arguments: Vec<String> = arguments.iter().map(serde_json::Value::to_string).collect();
    cef_popup::execute_js(&SLOT, &format!("window.lecteur && window.lecteur.{fonction}({})", arguments.join(",")));
}

fn refuser(message: &str) {
    appeler("erreur", &[json!(message)]);
}

/// Le nom sous lequel un fichier s'affiche (et que la page donne au `File` : foliate lit l'extension).
fn nom_du_fichier(chemin: &Path) -> String {
    chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Commence l'ouverture d'un fichier : vérifie format et taille, puis calcule l'empreinte sur un fil (voir [`EMPREINTES`]) ;
/// [`terminer_les_ouvertures`] fait la suite.
fn ouvrir_le_fichier(chemin: PathBuf) {
    let taille = std::fs::metadata(&chemin).ok().filter(|m| m.is_file()).map(|m| m.len());
    if let Some(refus) = lecteur::refus_d_ouverture(&chemin, taille) {
        refuser(&refus);
        return;
    }
    std::thread::spawn(move || {
        let empreinte = lecteur::empreinte_du_fichier(&chemin);
        EMPREINTES.lock().unwrap_or_else(|e| e.into_inner()).push((chemin, empreinte));
    });
}

/// Termine les ouvertures dont l'empreinte est prête : note le livre, le publie, dit à la page de l'ouvrir.
fn terminer_les_ouvertures() {
    let prets: Vec<_> = std::mem::take(&mut *EMPREINTES.lock().unwrap_or_else(|e| e.into_inner()));
    for (chemin, empreinte) in prets {
        let id = match empreinte {
            Ok(id) => id,
            Err(erreur) => {
                crate::diag!("[lecteur] « {} » illisible : {erreur}", chemin.display());
                refuser("Le fichier n'a pas pu être lu.");
                continue;
            }
        };
        let nom = nom_du_fichier(&chemin);
        let chemin_texte = chemin.to_string_lossy().into_owned();
        let (position, fraction) = lire(|e| e.trouver(&id).map(|l| (l.position.clone(), l.fraction)).unwrap_or_default());
        modifier(|e| e.noter(&id, &nom, Some(&chemin_texte), &position, fraction, maintenant_ms()));
        let url = cef_data::publier(&chemin, "application/octet-stream");
        crate::diag!("[lecteur] ouverture de « {nom} » ({} Mo)", std::fs::metadata(&chemin).map(|m| m.len() / 1024 / 1024).unwrap_or(0));
        let annotations = annotations_du_livre(&id);
        appeler("ouvrir", &[json!({ "url": url, "id": id, "nom": nom, "position": position, "annotations": annotations })]);
        push_state();
    }
}

fn choisir_un_livre() {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::ouvrir(proprietaire, "Ouvrir un livre", &lecteur::filtre_du_selecteur(), "Livres et documents") else { return };
    ouvrir_le_fichier(chemin);
}

/// Un livre de la liste : son chemin vient de NOTRE liste, jamais de la page.
/// Envoi ou téléchargement du FICHIER d'un livre, sur clic seulement (jamais automatique) ; la suite arrive par [`passe_de_synchro`].
fn transferer(id: &str, sens: crate::win32::lecteur_sync::Sens) {
    use crate::win32::lecteur_sync::{lancer_un_transfert, Sens};
    let Some(livre) = lire(|e| e.trouver(id).cloned()) else { return refuser("Livre inconnu.") };
    let issue = match (sens, livre.chemin) {
        (Sens::Envoi, Some(chemin)) => lancer_un_transfert(id, &livre.nom, Sens::Envoi, Some(PathBuf::from(chemin))),
        (Sens::Envoi, None) => Err("Ce livre n'est pas sur ce PC.".to_string()),
        (Sens::Telechargement, None) => lancer_un_transfert(id, &livre.nom, Sens::Telechargement, None),
        (Sens::Telechargement, Some(_)) => Err("Ce livre est déjà sur ce PC.".to_string()),
    };
    match issue {
        Ok(()) => push_state(),
        Err(motif) => refuser(&motif),
    }
}

/// Harnais seulement (`NEURADESK_DEBUG_LIVRE`) : ouvre un fichier comme le ferait « Ouvrir… ».
pub fn debug_ouvrir(chemin: PathBuf) {
    ouvrir_le_fichier(chemin);
}

fn rouvrir(id: &str) {
    match lire(|e| e.trouver(id).and_then(|l| l.chemin.clone())) {
        Some(chemin) => ouvrir_le_fichier(PathBuf::from(chemin)),
        None => refuser("Ce livre n'est pas sur ce PC."),
    }
}

/// `-` (la page n'envoie pas de segment vide : `on_before_browse` retire les `/` finaux) désigne « la racine ».
fn dossier_ou_racine(segment: &str) -> Option<&str> {
    (segment != "-" && !segment.is_empty()).then_some(segment)
}

/// ⛔ **SUPPRIMER UN LIVRE DE L'ORDINATEUR : LE FICHIER PART À LA CORBEILLE** (`FOF_ALLOWUNDO`, voir
/// `actions_fichiers::supprimer_vers_la_corbeille`), puis le livre est oublié ici. La page a déjà demandé confirmation ; ici on ne croit
/// pourtant PAS qu'elle ait visé juste : le fichier doit encore avoir EXACTEMENT l'empreinte du livre (sinon quelqu'un l'a remplacé
/// depuis, et ce n'est plus le livre qu'on croit supprimer). Un fichier déjà absent n'est pas une erreur : on oublie simplement.
fn supprimer_le_livre(id: &str) {
    let Some((chemin, nom)) = lire(|e| e.trouver(id).map(|l| (l.chemin.clone(), l.nom.clone()))) else { return };
    let Some(chemin) = chemin else {
        refuser("Ce livre n'est pas sur ce PC.");
        return;
    };
    let fichier = PathBuf::from(&chemin);
    if fichier.exists() {
        match lecteur::empreinte_du_fichier(&fichier) {
            Ok(empreinte) if empreinte == id => {}
            Ok(_) => {
                refuser("Ce fichier n'est plus celui du livre (il a été remplacé) : je ne le supprime pas.");
                return;
            }
            Err(erreur) => {
                refuser(&format!("Impossible de relire le fichier : {erreur}"));
                return;
            }
        }
        if let Err(erreur) = crate::win32::actions_fichiers::supprimer_vers_la_corbeille(cef_popup::hwnd(&SLOT).unwrap_or_default(), &fichier) {
            refuser(&format!("Suppression impossible : {erreur}"));
            return;
        }
        crate::diag!("[lecteur] « {nom} » supprimé");
    }
    modifier(|e| {
        e.oublier(id);
        true
    });
    push_state();
    appeler("info", &[json!(format!("« {nom} » est supprimé."))]);
}

fn creer_un_dossier(parent: &str, nom: &str) {
    let parent = dossier_ou_racine(parent);
    let mut cree = false;
    modifier(|e| {
        cree = e.creer_dossier(parent, nom).is_some();
        cree
    });
    if cree {
        push_state();
    } else {
        refuser("Dossier non créé : nom vide ou déjà pris ici, ou trop de niveaux.");
    }
}

fn renommer_un_dossier(id: &str, nom: &str) {
    let mut fait = false;
    modifier(|e| {
        fait = e.renommer_dossier(id, nom);
        fait
    });
    if fait {
        push_state();
    } else {
        refuser("Dossier non renommé : nom vide ou déjà pris ici.");
    }
}

fn deplacer_un_dossier(id: &str, parent: &str) {
    let parent = dossier_ou_racine(parent);
    let mut fait = false;
    modifier(|e| {
        fait = e.deplacer_dossier(id, parent);
        fait
    });
    if fait {
        push_state();
    } else {
        refuser("Dossier non déplacé : il ne peut pas entrer dans lui-même ni dans l'un de ses sous-dossiers, un dossier du même nom existe déjà là, ou ce serait trop de niveaux.");
    }
}

fn noter_la_position(id: &str, fraction: &str, cfi: &str) {
    let fraction = fraction.parse().unwrap_or(0.0);
    // Le nom et le chemin déjà connus survivent (voir `Etat::noter`). Un livre inconnu est ignoré : la page ne note que ce
    // qu'elle vient d'ouvrir par `ouvrir`, qui l'a déjà inscrit.
    if lire(|e| e.trouver(id).is_none()) {
        return;
    }
    modifier(|e| e.noter(id, "", None, cfi, fraction, maintenant_ms()));
    // Pas de `push_state` : la page connaît sa position, et la liste ne s'affiche pas pendant la lecture.
    PAYLOAD.with(|p| *p.borrow_mut() = None);
}

fn regler(taille: &str, defilement: &str, theme: &str, moteur: &str) {
    // Sans moteur (l'ancienne forme du verbe), on garde celui qui est réglé.
    let moteur = if moteur.is_empty() { lire(|e| e.reglages.moteur.clone()) } else { moteur.to_string() };
    let reglages = Reglages::nettoyes(taille.parse().unwrap_or(100), defilement == "1", theme, &moteur);
    modifier(|e| {
        let change = e.reglages != reglages;
        e.reglages = reglages;
        change
    });
    PAYLOAD.with(|p| *p.borrow_mut() = None);
}

/// Un morceau de texte à lire. `n` est son rang : le rapport rendu à la page porte « reçus » (le dernier rang + 1) pour qu'elle
/// ne prenne pas une file pas encore remplie pour une lecture terminée.
fn lire_un_morceau(n: &str, texte: &str) {
    let Ok(n) = n.parse::<u32>() else { return };
    if n == 0 {
        crate::win32::lecture_voix::faire_taire();
        LECTURE_RECUS.with(|c| c.set(0));
    } else if LECTURE_RECUS.with(Cell::get) != n {
        return; // un morceau d'une lecture coupée entre-temps
    }
    if !crate::win32::lecture_voix::lire_sur_demande(texte) {
        LECTURE_RECUS.with(|c| c.set(0));
        refuser("Aucune voix de lecture n'est installée (Réglages, Lecture à voix haute).");
        return;
    }
    LECTURE_RECUS.with(|c| c.set(n + 1));
}

fn arreter_la_lecture() {
    crate::win32::lecture_voix::faire_taire();
    LECTURE_RECUS.with(|c| c.set(0));
    LECTURE_RAPPORT.with(|c| c.set((0, 0)));
}

/// Dit à la page où en est la lecture — à chaque image, mais seulement quand le rapport change.
fn rapporter_la_lecture() {
    let recus = LECTURE_RECUS.with(Cell::get);
    if recus == 0 {
        return;
    }
    let rapport = (recus, crate::win32::lecture_voix::restants());
    if LECTURE_RAPPORT.with(|c| c.replace(rapport)) != rapport {
        appeler("lecture", &[json!({ "recus": rapport.0, "restants": rapport.1 })]);
    }
}

fn annoter(livre: &str, id: &str, genre: &str, couleur: &str, cfi: &str, extrait: &str) {
    if !livre_connu(livre) {
        return;
    }
    let maintenant = maintenant_ms();
    modifier_carnet(|c| c.ajouter(livre, id, genre, couleur, cfi, extrait, maintenant));
}

pub fn dispatch_actions() {
    terminer_les_ouvertures();
    rapporter_la_lecture();
    passe_de_synchro();
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("lecteur/") else {
            crate::diag!("[lecteur] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            // La page vient de (re)charger : son cache d'état est vide, il faut lui repousser le nôtre.
            ["ready"] => PAYLOAD.with(|c| *c.borrow_mut() = None),
            // Fermer le panneau coupe la lecture : la page, masquée, ne pourrait plus nourrir la file.
            ["close"] => {
                arreter_la_lecture();
                cef_popup::fermer_par_geste(&SLOT)
            }
            ["lire-texte", n, texte] => lire_un_morceau(n, texte),
            ["lire-stop"] => arreter_la_lecture(),
            ["fichier-envoyer", id] => transferer(id, crate::win32::lecteur_sync::Sens::Envoi),
            ["fichier-telecharger", id] => transferer(id, crate::win32::lecteur_sync::Sens::Telechargement),
            ["sync-basculer"] => crate::win32::lecteur_sync::basculer(),
            ["sync-maintenant"] => crate::win32::lecteur_sync::synchroniser_maintenant(),
            ["ouvrir"] => choisir_un_livre(),
            ["ouvrir-livre", id] => rouvrir(id),
            ["position", id, fraction, cfi] => noter_la_position(id, fraction, cfi),
            // Une position vide (début du livre) arrive sans dernier segment : `on_before_browse` retire les `/` finaux.
            ["position", id, fraction] => noter_la_position(id, fraction, ""),
            ["reglages", taille, defilement, theme] => regler(taille, defilement, theme, ""),
            ["reglages", taille, defilement, theme, moteur] => regler(taille, defilement, theme, moteur),
            // L'ADRESSE est construite ici, jamais reçue de la page ; seul le texte (nettoyé, borné) et un identifiant de moteur voyagent.
            ["chercher", moteur, texte] => {
                if let Some(adresse) = crate::win32::lecteur_recherche::adresse(moteur, texte) {
                    crate::win32::appicon::open(&adresse);
                }
            }
            // Un extrait vide (signet) arrive sans dernier segment : même raison que pour `position`.
            ["annot-ajouter", livre, id, genre, couleur, cfi, extrait] => annoter(livre, id, genre, couleur, cfi, extrait),
            ["annot-ajouter", livre, id, genre, couleur, cfi] => annoter(livre, id, genre, couleur, cfi, ""),
            ["annot-modifier", livre, id, couleur, note] if livre_connu(livre) => {
                let maintenant = maintenant_ms();
                modifier_carnet(|c| c.modifier(livre, id, couleur, note, maintenant));
            }
            ["annot-modifier", livre, id, couleur] if livre_connu(livre) => {
                let maintenant = maintenant_ms();
                modifier_carnet(|c| c.modifier(livre, id, couleur, "", maintenant));
            }
            ["annot-supprimer", livre, id] if livre_connu(livre) => {
                let maintenant = maintenant_ms();
                modifier_carnet(|c| c.supprimer(livre, id, maintenant));
            }
            ["dossier-creer", parent, nom] => creer_un_dossier(parent, nom),
            ["dossier-renommer", id, nom] => renommer_un_dossier(id, nom),
            ["dossier-deplacer", id, parent] => deplacer_un_dossier(id, parent),
            ["dossier-supprimer", id] => {
                modifier(|e| e.supprimer_dossier(id));
                push_state();
            }
            ["livre-ranger", id, dossier] => {
                modifier(|e| e.ranger(id, dossier_ou_racine(dossier)));
                push_state();
            }
            ["livre-supprimer", id] => supprimer_le_livre(id),
            ["oublier", id] => {
                modifier(|e| {
                    let avant = e.livres.len();
                    e.oublier(id);
                    e.livres.len() != avant
                });
                push_state();
            }
            _ => crate::diag!("[lecteur] action inconnue : {action:?}"),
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

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX listes à tenir (`NEURADESK_DEBUG_OPEN=lecteur`).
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

    const PAGE: &str = include_str!("../../assets/popups/lecteur.html");

    /// ⭐ **LA LECTURE NE RECULE PAS À LA MOLETTE** : chaque cran envoie la position, Rust
    /// repousse l'état, `setState` rappelle `appliquerReglages`. `setAttribute("flow")`
    /// refait la mise en page de foliate MÊME à valeur identique : la page ne le pose donc
    /// que si le flux a changé (et ne rapplique les styles que s'ils ont changé).
    #[test]
    fn les_reglages_ne_refont_pas_la_mise_en_page_a_chaque_etat_pousse() {
        assert!(
            PAGE.contains(r#"if (vue.renderer.getAttribute("flow") !== flux) vue.renderer.setAttribute("flow", flux);"#),
            "le flux ne doit être posé que s'il change"
        );
        assert!(PAGE.contains("vue.renderer.__ndCss !== css"), "les styles ne doivent être reposés que s'ils changent");
        let appels = PAGE.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(r#"setAttribute("flow""#)).count();
        assert_eq!(appels, 1, "un seul endroit pose le flux");
    }

    #[test]
    fn le_nom_affiche_est_celui_du_fichier() {
        assert_eq!(nom_du_fichier(Path::new("C:\\livres\\Le Rouge et le Noir.epub")), "Le Rouge et le Noir.epub");
        assert_eq!(nom_du_fichier(Path::new("")), "");
    }

    /// Chaque verbe que la page envoie (`go("…")`) a son bras dans `dispatch_actions`, et inversement.
    #[test]
    fn la_page_et_rust_parlent_des_memes_verbes() {
        let source = include_str!("cef_lecteur.rs");
        let corps = &source[source.find("pub fn dispatch_actions").unwrap()..source.find("pub fn hide_if_focus_elsewhere").unwrap()];
        for verbe in ["ready", "close", "ouvrir", "ouvrir-livre", "position", "reglages", "oublier", "chercher", "lire-texte", "lire-stop", "annot-ajouter", "annot-modifier", "annot-supprimer", "sync-basculer", "sync-maintenant", "fichier-envoyer", "fichier-telecharger", "dossier-creer", "dossier-renommer", "dossier-deplacer", "dossier-supprimer", "livre-ranger", "livre-supprimer"] {
            assert!(corps.contains(&format!("[\"{verbe}\"")), "le verbe « {verbe} » n'a pas de bras dans dispatch_actions");
            assert!(PAGE.contains(&format!("go(\"{verbe}\"")), "le verbe « {verbe} » n'est envoyé nulle part par lecteur.html");
        }
    }

    /// Les appels de Rust vers la page existent dans `window.lecteur`.
    #[test]
    fn les_fonctions_appelees_existent_dans_la_page() {
        for fonction in ["ouvrir", "erreur", "lecture"] {
            assert!(PAGE.contains(&format!("{fonction}:")), "window.lecteur.{fonction} absente de lecteur.html");
        }
        assert!(PAGE.contains("window.setState"));
    }

    /// La page est servie par le canal, pas lue en `file://` : une page qui retrouverait `file:` casserait les iframes de foliate.
    #[test]
    fn la_page_derive_son_origine_de_l_endroit_ou_elle_est_servie() {
        assert!(PAGE.contains("location.origin"));
        assert!(!PAGE.contains("file:///"));
    }
}
