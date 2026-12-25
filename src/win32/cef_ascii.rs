//! Le PANNEAU « ASCII art » (voir `assets/popups/ascii.html` et `assets/popups/ascii_conv.js`) : une image ou une
//! vidéo devient du texte, en noir et blanc ou en couleur, à la taille de caractères choisie.
//!
//! Un PANNEAU comme le Lecteur ou le client FTP. **LA CONVERSION VIT DANS LA PAGE** (canvas + `getImageData`) : Rust ne
//! fait que ce que la page ne peut pas faire — choisir un fichier, lire le presse-papiers, enregistrer, retenir les réglages.
//!
//! Trois chemins :
//! - page → Rust, commandes : `neuradesk://ascii/<verbe>/…` (segments ENCODÉS) ;
//! - page → Rust, contenus (texte copié, fichier à enregistrer, réglages) : le canal POST (`win32::cef_data`, routes
//!   `ascii/…`) — jamais dans une URL, qui plafonne vers 2 Mo ;
//! - Rust → page : `execute_js` (`window.ascii.*`) ; le fichier à convertir est PUBLIÉ (`cef_data::publier`) et la page le
//!   lit à `http://neuradesk-data.invalid/fichier/<n>` — **la même origine que la route, avec `Access-Control-Allow-Origin: *`,
//!   donc un `<img crossOrigin="anonymous">` ne SALIT PAS le canvas** (sans cela `getImageData` lèverait une `SecurityError`
//!   que rien ne montre : une exception de page CEF est invisible).
//!
//! Actions reçues (`"ascii/<verbe>/…"`) :
//! - `ready`, `close`
//! - `ouvrir` — boîte « Ouvrir » (images et vidéos), puis `window.ascii.charger({url, nom, genre})`
//! - `coller` — l'image du presse-papiers (CF_DIB/PNG), écrite en PNG temporaire puis publiée comme un fichier
//! - `copier` — texte déposé AVANT sur la route `ascii/copie`
//! - `enregistrer/<txt|html|png>` — contenu déposé AVANT sur la route `ascii/export`
//! - `enregistrer-video/<mp4|ogv>/<colonnes>` — l'enregistrement de la vidéo, HORS de la page (`win32::ascii_enreg`, un fil à lui) ;
//!   `annuler-enregistrement`. Rust → page : `avancement({pourcent, texte} | null)`
//! - `reglages` — réglages déposés AVANT sur la route `ascii/reglages` (JSON, assaini ici avant d'être écrit)
//! - `grille/<colonnes>/<ratio en millièmes>` — la grille que la page voudrait pour une vidéo lue par libVLC ; `pause` ;
//!   `position/<millième>` ; `arreter` (voir `win32::ascii_video`)
//! - `journal/<texte>` — une ligne au journal de diagnostic (la page n'a pas d'autre moyen de dire ce qu'elle mesure)

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{json, Value};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::{ascii_enreg, ascii_video, bandeau, cef_data, clipboard, file_dialog};

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// Le dernier état poussé : sans cette garde `setState` repartirait à chaque frame.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Les réglages, lus UNE fois sur le disque.
    static REGLAGES: RefCell<Option<Reglages>> = const { RefCell::new(None) };
    /// La vidéo ouverte (le fil d'enregistrement la relit sur le disque : il n'a besoin ni de la page ni du panneau).
    /// Le dernier avancement poussé à la page (`None` : jamais poussé depuis l'ouverture ; `Some(None)` : « rien en cours »).
    static AVANCEMENT_POUSSE: RefCell<Option<Option<ascii_enreg::Avancement>>> = const { RefCell::new(None) };
    static VIDEO_OUVERTE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefAsciiWindow"),
    window_title: w!("NeuraDesk — ASCII art"),
    html_file: "ascii.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// **LES PANNEAUX QUI PARTAGENT LA ZONE LIBRE** — la même liste que `cef_lecteur::masquer_les_voisins`, PLUS LUI
/// (chaque panneau masque ses voisins ; l'oublier ferait deux panneaux se superposer).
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
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("ascii")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    AVANCEMENT_POUSSE.with(|p| *p.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
}

/// Repousse l'état si la fenêtre est visible — à chaque frame ; `PAYLOAD` rend l'appel gratuit tant que rien ne change.
pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
        pousser_l_avancement();
        envoyer_l_image_de_la_video();
    } else if ascii_video::en_cours() {
        // Panneau caché : la lecture n'a plus personne à qui parler.
        ascii_video::arreter();
    }
}

/// Pousse l'avancement de l'enregistrement à la page quand il change (et à chaque ouverture : `AVANCEMENT_POUSSE` est remis à zéro).
fn pousser_l_avancement() {
    let actuel = ascii_enreg::avancement();
    if AVANCEMENT_POUSSE.with(|p| p.borrow().as_ref() == Some(&actuel)) {
        return;
    }
    let valeur = actuel.as_ref().map_or(Value::Null, |a| json!({ "pourcent": a.pourcent, "texte": a.texte }));
    appeler("avancement", &[valeur]);
    AVANCEMENT_POUSSE.with(|p| *p.borrow_mut() = Some(actuel));
}

/// L'image que libVLC vient de décoder (voir `win32::ascii_video`), en RVB base64 : la page la convertit en caractères.
fn envoyer_l_image_de_la_video() {
    if let Some(image) = ascii_video::prochaine_image() {
        appeler(
            "imageVideo",
            &[json!(image.colonnes), json!(image.lignes), json!(image.rvb_base64), json!(image.temps_ms), json!(image.duree_ms)],
        );
    }
}

// ───────────────────────────── réglages ─────────────────────────────

/// Les jeux de caractères que la page sait dessiner (voir `ascii_conv.js`, `JEUX`). Une clé inconnue retombe sur le défaut.
const JEUX: [&str; 5] = ["standard", "detail", "blocs", "points", "simple"];
pub const TAILLE_MIN: f64 = 4.0;
pub const TAILLE_MAX: f64 = 32.0;
const FICHIER_REGLAGES: &str = "ascii_reglages.json";

/// Ce que l'utilisateur règle, ASSAINI : la page est une source qui ne se croit pas.
#[derive(Clone, Debug, PartialEq)]
pub struct Reglages {
    /// Hauteur d'un caractère, en pixels : c'est elle qui fixe le nombre de colonnes (plus petit = plus de détail).
    pub taille: f64,
    /// `true` : chaque caractère prend la couleur de sa zone ; `false` : noir et blanc.
    pub couleur: bool,
    /// Inverse clair et foncé (un caractère « plein » pour une zone claire).
    pub inverse: bool,
    pub jeu: String,
    pub contraste: i64,
    pub luminosite: i64,
    /// `sombre` ou `clair` : le fond de la sortie (et donc l'encre du mode noir et blanc).
    pub fond: String,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages { taille: 8.0, couleur: false, inverse: false, jeu: "standard".into(), contraste: 0, luminosite: 0, fond: "sombre".into() }
    }
}

impl Reglages {
    /// Lit un objet JSON venu de la page ; tout champ absent, mal typé ou hors bornes retombe sur le défaut / la borne.
    pub fn assainir(brut: &Value) -> Reglages {
        let defaut = Reglages::default();
        let nombre = |cle: &str| brut.get(cle).and_then(Value::as_f64).filter(|n| n.is_finite());
        let booleen = |cle: &str, par_defaut: bool| brut.get(cle).and_then(Value::as_bool).unwrap_or(par_defaut);
        let texte = |cle: &str| brut.get(cle).and_then(Value::as_str);
        Reglages {
            taille: nombre("taille").map_or(defaut.taille, |n| n.clamp(TAILLE_MIN, TAILLE_MAX)),
            couleur: booleen("couleur", defaut.couleur),
            inverse: booleen("inverse", defaut.inverse),
            jeu: texte("jeu").filter(|j| JEUX.contains(j)).map_or(defaut.jeu, str::to_string),
            contraste: nombre("contraste").map_or(0, |n| (n.round() as i64).clamp(-100, 100)),
            luminosite: nombre("luminosite").map_or(0, |n| (n.round() as i64).clamp(-100, 100)),
            fond: texte("fond").filter(|f| matches!(*f, "sombre" | "clair")).map_or(defaut.fond, str::to_string),
        }
    }

    fn vers_json(&self) -> Value {
        json!({
            "taille": self.taille, "couleur": self.couleur, "inverse": self.inverse, "jeu": self.jeu,
            "contraste": self.contraste, "luminosite": self.luminosite, "fond": self.fond,
        })
    }
}

fn reglages() -> Reglages {
    REGLAGES.with(|r| {
        r.borrow_mut()
            .get_or_insert_with(|| {
                let lu = crate::config::config_path(FICHIER_REGLAGES)
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok());
                lu.map_or_else(Reglages::default, |v| Reglages::assainir(&v))
            })
            .clone()
    })
}

fn retenir_les_reglages() {
    let Some(octets) = cef_data::prendre("ascii/reglages") else { return };
    let Ok(brut) = serde_json::from_slice::<Value>(&octets) else {
        crate::diag!("[ascii] réglages illisibles ({} octets)", octets.len());
        return;
    };
    let nouveaux = Reglages::assainir(&brut);
    if REGLAGES.with(|r| r.borrow().as_ref() == Some(&nouveaux)) {
        return;
    }
    crate::config::write_config_atomique(FICHIER_REGLAGES, nouveaux.vers_json().to_string());
    REGLAGES.with(|r| *r.borrow_mut() = Some(nouveaux));
    // L'état changeant, `push_state` le repoussera à la frame suivante ; la page n'applique les réglages qu'au PREMIER
    // état reçu (sinon un curseur en cours de glissement sauterait), donc ce second envoi ne touche à rien.
}

fn push_state() {
    let etat = json!({
        "reglages": reglages().vers_json(),
        "tailleMin": TAILLE_MIN,
        "tailleMax": TAILLE_MAX,
        "contentScale": CONTENT_SCALE.with(Cell::get),
    });
    let payload = etat.to_string();
    if PAYLOAD.with(|p| p.borrow().as_deref() == Some(payload.as_str())) {
        return;
    }
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    PAYLOAD.with(|p| *p.borrow_mut() = Some(payload));
}

fn appeler(fonction: &str, arguments: &[Value]) {
    let arguments: Vec<String> = arguments.iter().map(Value::to_string).collect();
    cef_popup::execute_js(&SLOT, &format!("window.ascii && window.ascii.{fonction}({})", arguments.join(",")));
}

fn dire(message: &str) {
    appeler("message", &[json!(message)]);
}

// ───────────────────────────── fichiers ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Image,
    Video,
}

const IMAGES: [(&str, &str); 6] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("webp", "image/webp"),
];
const VIDEOS: [(&str, &str); 7] = [
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("mkv", "video/x-matroska"),
    ("avi", "video/x-msvideo"),
    ("ogv", "video/ogg"),
];

/// Une image ou une vidéo lisible ? Le genre et le type MIME se tirent de l'EXTENSION, jamais du contenu : un fichier est
/// publié sous un type fermé (`cef_data::publier` veut un `&'static str`).
pub fn type_du_fichier(chemin: &Path) -> Option<(Genre, &'static str)> {
    let extension = chemin.extension()?.to_str()?.to_ascii_lowercase();
    let cherche = |liste: &[(&'static str, &'static str)]| liste.iter().find(|(e, _)| *e == extension).map(|(_, m)| *m);
    cherche(&IMAGES).map(|m| (Genre::Image, m)).or_else(|| cherche(&VIDEOS).map(|m| (Genre::Video, m)))
}

/// Les vidéos que le `<video>` de CEF sait lire (VP8, VP9, AV1 en WebM) : le reste passe par libVLC.
pub fn lue_par_cef(chemin: &Path) -> bool {
    chemin.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("webm"))
}

fn filtre_du_selecteur() -> String {
    IMAGES.iter().chain(VIDEOS.iter()).map(|(e, _)| *e).collect::<Vec<_>>().join(";")
}

/// `cef_data::publier` lit le fichier ENTIER en mémoire à chaque requête (ni lecture partielle ni `Range`) : au-delà de ces
/// plafonds on refuse plutôt que de saturer le processus.
const IMAGE_MAX_OCTETS: u64 = 120 * 1024 * 1024;
const VIDEO_MAX_OCTETS: u64 = 400 * 1024 * 1024;

fn charger_le_fichier(chemin: &Path) {
    let Some((genre, mime)) = type_du_fichier(chemin) else {
        return dire("Ce type de fichier n'est pas pris en charge (images : PNG, JPEG, GIF, BMP, WebP ; vidéos : MP4, WebM, MOV, MKV, AVI, OGV).");
    };
    let Ok(taille) = std::fs::metadata(chemin).map(|m| m.len()) else { return dire("Fichier illisible.") };
    let nom = chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    ascii_video::arreter();
    VIDEO_OUVERTE.with(|v| *v.borrow_mut() = (genre == Genre::Video).then(|| chemin.to_path_buf()));
    if genre == Genre::Video && !lue_par_cef(chemin) {
        // ⛔ CEF n'a pas le H.264 : MP4, MKV, MOV et AVI passent par libVLC, qui lit le fichier sur le disque (pas de plafond).
        crate::diag!("[ascii] vidéo « {nom} » ({} Ko) lue par libVLC", taille / 1024);
        return match ascii_video::lancer(chemin) {
            Ok(()) => appeler("videoVlc", &[json!({ "nom": nom })]),
            Err(erreur) => dire(&erreur),
        };
    }
    let plafond = if genre == Genre::Image { IMAGE_MAX_OCTETS } else { VIDEO_MAX_OCTETS };
    if taille > plafond {
        return dire(&format!("Fichier trop gros ({} Mo, au plus {} Mo).", taille / 1024 / 1024, plafond / 1024 / 1024));
    }
    let url = cef_data::publier(chemin, mime);
    crate::diag!("[ascii] chargement de « {nom} » ({} Ko, {genre:?})", taille / 1024);
    appeler("charger", &[json!({ "url": url, "nom": nom, "genre": if genre == Genre::Image { "image" } else { "video" } })]);
}

fn choisir_un_fichier() {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::ouvrir(proprietaire, "Ouvrir une image ou une vidéo", &filtre_du_selecteur(), "Images et vidéos") else { return };
    charger_le_fichier(&chemin);
}

static COLLES: AtomicU32 = AtomicU32::new(0);

/// Le dossier des images collées : on n'en garde jamais plus que celle qu'on vient d'écrire.
fn dossier_des_collages() -> PathBuf {
    std::env::temp_dir().join("neuradesk-ascii")
}

fn coller_l_image() {
    let Some((largeur, hauteur, rgba)) = clipboard::read_image() else {
        return dire("Le presse-papiers ne contient pas d'image.");
    };
    let Some(png) = clipboard::encode_png(largeur, hauteur, &rgba) else { return dire("Image du presse-papiers illisible.") };
    ascii_video::arreter();
    VIDEO_OUVERTE.with(|v| *v.borrow_mut() = None);
    let dossier = dossier_des_collages();
    let _ = std::fs::remove_dir_all(&dossier);
    if std::fs::create_dir_all(&dossier).is_err() {
        return dire("Impossible d'écrire l'image collée.");
    }
    let chemin = dossier.join(format!("colle-{}.png", COLLES.fetch_add(1, Ordering::Relaxed)));
    if std::fs::write(&chemin, png).is_err() {
        return dire("Impossible d'écrire l'image collée.");
    }
    crate::diag!("[ascii] image collée {largeur}x{hauteur}");
    let url = cef_data::publier(&chemin, "image/png");
    appeler("charger", &[json!({ "url": url, "nom": "Presse-papiers", "genre": "image" })]);
}

/// `(extension, libellé du filtre)` d'un format d'export, ou `None` — la page n'est jamais crue sur ce qu'on écrit.
pub fn format_d_export(format: &str) -> Option<(&'static str, &'static str)> {
    match format {
        "txt" => Some(("txt", "Texte")),
        "html" => Some(("html", "Page web")),
        "png" => Some(("png", "Image PNG")),
        // Les deux formats vidéo sont écrits par `ascii_enreg` (hors page), pas par `enregistrer`.
        "mp4" => Some(("mp4", "Vidéo MP4")),
        "ogv" => Some(("ogv", "Vidéo OGV")),
        _ => None,
    }
}

fn enregistrer(format: &str) {
    let Some((extension, libelle)) = format_d_export(format) else { return crate::diag!("[ascii] format d'export inconnu : {format:?}") };
    let Some(contenu) = cef_data::prendre("ascii/export") else { return dire("Rien à enregistrer.") };
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::enregistrer_sous(proprietaire, "Enregistrer l'ASCII art", "ascii-art", extension, libelle) else { return };
    match std::fs::write(&chemin, &contenu) {
        Ok(()) => dire(&format!("Enregistré : {}", chemin.display())),
        Err(erreur) => {
            crate::diag!("[ascii] écriture de {} impossible : {erreur}", chemin.display());
            dire("Impossible d'enregistrer le fichier.");
        }
    }
}

/// ⭐ **L'ENREGISTREMENT DE LA VIDÉO, HORS DU PANNEAU** : le fichier est choisi ici, puis un fil refait tout (décodage, caractères,
/// pixels, encodage — voir `win32::ascii_enreg`). Fermer le panneau ne l'interrompt pas.
fn enregistrer_la_video(format: &str, colonnes: &str) {
    let Some((extension, libelle)) = format_d_export(format).filter(|_| matches!(format, "mp4" | "ogv")) else {
        return crate::diag!("[ascii] format vidéo inconnu : {format:?}");
    };
    let Some(source) = VIDEO_OUVERTE.with(|v| v.borrow().clone()) else { return dire("Ouvrez d'abord une vidéo.") };
    if ascii_enreg::en_cours() {
        return dire("Un enregistrement est déjà en cours.");
    }
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(destination) = file_dialog::enregistrer_sous(proprietaire, "Enregistrer la vidéo en caractères", "ascii-art", extension, libelle) else { return };
    let travail = ascii_enreg::Travail {
        source,
        destination,
        format: format.to_string(),
        reglages: reglages(),
        colonnes: colonnes.parse().unwrap_or(120),
    };
    match ascii_enreg::demarrer(travail) {
        Ok(()) => {
            dire("Enregistrement de la vidéo en arrière-plan : vous pouvez fermer ce panneau.");
        }
        Err(erreur) => dire(&erreur),
    }
}

/// Ce que dit le fil d'enregistrement : au panneau s'il est ouvert, et par un bandeau à la fin (le panneau a pu être fermé).
fn suivre_l_enregistrement() {
    for evenement in ascii_enreg::evenements() {
        match evenement {
            ascii_enreg::Evenement::Fini(texte) | ascii_enreg::Evenement::Echec(texte) => {
                dire(&texte);
                if !cef_popup::is_visible(&SLOT) {
                    bandeau::montrer("ASCII art", &texte);
                }
            }
        }
    }
}

fn copier() {
    let Some(texte) = cef_data::prendre("ascii/copie").and_then(|o| String::from_utf8(o).ok()) else { return };
    // Le texte brut seulement : un presse-papiers occupé est banal, la page a déjà dit « Copié ».
    let _ = clipboard::write_text(&texte);
}

pub fn dispatch_actions() {
    suivre_l_enregistrement();
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("ascii/") else {
            crate::diag!("[ascii] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            // La page vient de (re)charger : son cache d'état est vide, il faut lui repousser le nôtre.
            ["ready"] => {
                PAYLOAD.with(|c| *c.borrow_mut() = None);
                AVANCEMENT_POUSSE.with(|p| *p.borrow_mut() = None);
            }
            ["close"] => {
                ascii_video::arreter();
                cef_popup::fermer_par_geste(&SLOT);
            }
            ["ouvrir"] => choisir_un_fichier(),
            ["coller"] => coller_l_image(),
            ["copier"] => copier(),
            ["enregistrer", format] => enregistrer(format),
            ["enregistrer-video", format, colonnes] => enregistrer_la_video(format, colonnes),
            ["annuler-enregistrement"] => ascii_enreg::annuler(),
            ["reglages"] => retenir_les_reglages(),
            ["grille", colonnes, ratio_milli] => {
                if let (Ok(colonnes), Ok(milli)) = (colonnes.parse::<u32>(), ratio_milli.parse::<u32>()) {
                    ascii_video::demander_la_grille(ascii_video::Demande { colonnes, ratio: milli as f32 / 1000.0 });
                }
            }
            ["pause"] => ascii_video::basculer_pause(),
            ["arreter"] => ascii_video::arreter(),
            ["position", millieme] => {
                if let Ok(m) = millieme.parse::<i64>() {
                    ascii_video::aller_a(m);
                }
            }
            ["journal", texte] => crate::diag!("[ascii] page : {}", texte.chars().take(300).collect::<String>()),
            _ => crate::diag!("[ascii] action inconnue : {action:?}"),
        }
    }
}

pub fn hide_if_focus_elsewhere() {
    cef_popup::hide_if_focus_elsewhere(&SLOT);
}

pub fn hide_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        ascii_video::arreter();
    }
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX listes à tenir (`NEURADESK_DEBUG_OPEN=ascii`).
pub fn debug_dump_backbuffer(path: &Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

/// Harnais seulement (`NEURADESK_DEBUG_FICHIER`) : charge un fichier comme le ferait « Ouvrir… ».
pub fn debug_ouvrir(chemin: PathBuf) {
    charger_le_fichier(&chemin);
    // `NEURADESK_DEBUG_ENREGISTRER=<mp4|ogv>` : lance aussi une prise vers le dossier temporaire (pour voir la barre d'avancement).
    if let Ok(format) = std::env::var("NEURADESK_DEBUG_ENREGISTRER") {
        let destination = std::env::temp_dir().join(format!("ascii-debug.{format}"));
        let travail = ascii_enreg::Travail { source: chemin, destination, format, reglages: reglages(), colonnes: 120 };
        if let Err(erreur) = ascii_enreg::demarrer(travail) {
            crate::diag!("[ascii] enregistrement de harnais : {erreur}");
        }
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
    use super::*;

    const PAGE: &str = include_str!("../../assets/popups/ascii.html");
    const CONVERSION: &str = include_str!("../../assets/popups/ascii_conv.js");

    /// Les verbes que `dispatch_actions` accepte — même lecture que `cef_ftp::tests`.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_ascii.rs");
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

    /// ⛔ `on_before_browse` retire les `/` en fin d'URL : un DERNIER segment vide disparaît et l'action arrive amputée.
    #[test]
    fn la_page_n_envoie_jamais_de_segment_vide() {
        let mut appels = 0;
        for (i, _) in PAGE.match_indices("go(") {
            let arguments = PAGE[i + 3..].split(')').next().unwrap_or_default();
            assert!(!arguments.contains("\"\"") && !arguments.contains("''"), "segment vide dans ascii.html : go({arguments})");
            appels += 1;
        }
        assert!(appels >= 6, "{appels} appels seulement : la lecture de la page a changé ?");
    }

    /// Les fonctions que Rust appelle dans la page (`appeler("…")`) doivent y exister, sinon un fichier à convertir ou un
    /// message se perdrait EN SILENCE (une exception de page CEF ne se voit nulle part).
    #[test]
    fn la_page_definit_chaque_fonction_que_rust_appelle() {
        let source = include_str!("cef_ascii.rs");
        let rust = source.split("#[cfg(test)]").next().unwrap_or(source);
        let appelees: Vec<&str> = rust.match_indices("appeler(\"").filter_map(|(i, _)| rust[i + 9..].split('"').next()).collect();
        assert!(appelees.len() >= 2, "{appelees:?}");
        for fonction in appelees {
            assert!(PAGE.contains(&format!("{fonction}(")) || PAGE.contains(&format!("{fonction}:")), "window.ascii.{fonction} absente de ascii.html");
        }
        for fonction in ["window.setState", "function go", "window.ascii"] {
            assert!(PAGE.contains(fonction), "{fonction} absente de ascii.html");
        }
    }

    /// Chaque jeu de caractères que Rust accepte est dessiné par la page, et réciproquement.
    #[test]
    fn les_jeux_de_caracteres_sont_ceux_de_la_page() {
        for jeu in JEUX {
            assert!(CONVERSION.contains(&format!("{jeu}:")), "le jeu {jeu:?} n'est pas défini dans ascii_conv.js");
        }
    }

    /// Le canvas doit rester NON salissable : l'image est lue avec `crossOrigin="anonymous"`.
    #[test]
    fn la_page_lit_les_medias_sans_salir_le_canvas() {
        assert!(PAGE.contains("crossOrigin"), "sans crossOrigin, getImageData lève une SecurityError muette");
    }

    #[test]
    fn les_reglages_hors_bornes_sont_ramenes_dans_les_bornes() {
        let r = Reglages::assainir(&json!({ "taille": 1000, "contraste": -900, "luminosite": 55.4, "jeu": "inconnu", "fond": "rouge", "couleur": true }));
        assert_eq!(r.taille, TAILLE_MAX);
        assert_eq!(r.contraste, -100);
        assert_eq!(r.luminosite, 55);
        assert_eq!(r.jeu, "standard", "une clé de jeu inconnue retombe sur le défaut");
        assert_eq!(r.fond, "sombre");
        assert!(r.couleur);
        assert_eq!(Reglages::assainir(&json!({ "taille": 0.1 })).taille, TAILLE_MIN);
    }

    #[test]
    fn des_reglages_absents_ou_mal_types_donnent_le_defaut() {
        assert_eq!(Reglages::assainir(&json!({})), Reglages::default());
        assert_eq!(Reglages::assainir(&json!("n'importe quoi")), Reglages::default());
        assert_eq!(Reglages::assainir(&json!({ "taille": "gros", "couleur": 1, "inverse": "oui" })), Reglages::default());
    }

    #[test]
    fn des_reglages_valides_font_l_aller_retour() {
        let r = Reglages { taille: 12.5, couleur: true, inverse: true, jeu: "blocs".into(), contraste: 20, luminosite: -10, fond: "clair".into() };
        assert_eq!(Reglages::assainir(&r.vers_json()), r);
    }

    #[test]
    fn le_genre_et_le_type_viennent_de_l_extension() {
        assert_eq!(type_du_fichier(Path::new("C:/x/Photo.JPG")), Some((Genre::Image, "image/jpeg")));
        assert_eq!(type_du_fichier(Path::new("film.mp4")), Some((Genre::Video, "video/mp4")));
        assert_eq!(type_du_fichier(Path::new("clip.OGV")), Some((Genre::Video, "video/ogg")));
        assert_eq!(type_du_fichier(Path::new("notes.txt")), None);
        assert_eq!(type_du_fichier(Path::new("sans_extension")), None);
        assert!(filtre_du_selecteur().contains("webp;") && filtre_du_selecteur().ends_with("ogv"));
    }

    #[test]
    fn seul_le_webm_reste_a_cef() {
        assert!(lue_par_cef(Path::new("a.WEBM")));
        for f in ["a.mp4", "a.mkv", "a.mov", "a.avi", "a.m4v", "a.ogv", "sans"] {
            assert!(!lue_par_cef(Path::new(f)), "{f}");
        }
    }

    #[test]
    fn la_page_ne_choisit_pas_l_extension_de_l_export() {
        assert_eq!(format_d_export("txt"), Some(("txt", "Texte")));
        assert_eq!(format_d_export("png").map(|f| f.0), Some("png"));
        assert_eq!(format_d_export("webm"), None, "pas de .webm : VLC ne sait pas l'écrire");
        assert_eq!(format_d_export("mp4"), Some(("mp4", "Vidéo MP4")));
        assert_eq!(format_d_export("ogv").map(|f| f.0), Some("ogv"));
        assert_eq!(format_d_export("exe"), None);
        assert_eq!(format_d_export("../../x"), None);
    }
}
