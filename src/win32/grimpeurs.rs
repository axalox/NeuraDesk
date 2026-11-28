//! **LES GRIMPEURS** — DEMANDE EXPLICITE (2026-11-28) : « une douzaine
//! d'escaladeurs, hommes et femmes, avec du matériel d'escalade, qui apparaissent
//! en escaladant le bas de l'écran et continuent de monter en escaladant les barres
//! ou les bords d'écran pour finir par disparaître en haut ; ils pourraient faire
//! une pause en s'asseyant en bas de l'écran », « réaliste seulement »,
//! « déclenchement à l'inactivité », « je veux des animations ». Réglés dans la
//! section « Mascotte » des Réglages.
//!
//! - **Les images** : trois planches WebP par grimpeur, détourées, fabriquées hors
//!   de l'application par `tools/grimpeurs/` (Klein pour les poses, Wan 2.2 pour
//!   les clips, BiRefNet pour le détourage) :
//!   `grimpeur-NN-monte.webp` (une boucle de montée, vu de dos), `-assis.webp`
//!   (de la montée à l'assise, de face) et `-pause.webp` (la pause assise, en
//!   boucle), plus la fiche `grimpeur-NN.txt` (nombres d'images, taille d'une
//!   case, ligne d'assise). Le grimpeur monte SUR PLACE dans la vidéo : c'est cette
//!   fenêtre qui le fait avancer. Pour se relever, le clip « assis » est rejoué à
//!   l'envers.
//! - **Le parcours** (`planifier`) : il sort du bas de l'écran, monte le long du
//!   bord intérieur d'une barre latérale (ou du bord de l'écran si elle est
//!   masquée) et sort en haut. Une fois sur deux, il fait une pause : il monte
//!   jusqu'au bord haut de la barre du bas (le bas de l'aire de travail), s'y assoit
//!   la ligne d'assise de la case posée sur ce bord, reste quelques tours de
//!   pause, se relève et repart.
//! - **Pas de glissement de la montée** : la durée de la première montée est un
//!   nombre ENTIER de boucles, pour que le clip « assis » commence sur la première
//!   image de la boucle (la même pose), sans saut.
//! - **Le déclenchement** : comme les super-héros (`GetLastInputInfo`, sondé toutes
//!   les secondes) ; **toute entrée l'arrête net** ; jamais devant une application
//!   en plein écran ; jamais en même temps qu'un super-héros.
//! - **La fenêtre** : `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` à la
//!   taille d'une case, qui ne prend ni le clic ni le premier plan.
//! - **La mémoire** : seul le grimpeur en marche est décodé, dans un fil à part ;
//!   il est libéré à la fin du parcours.

use std::cell::RefCell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::win32::super_heros::{
    choisir_numero, decouper, derniere_entree, doit_partir, ecran_des_animations, hasard, hauteur_a_l_ecran, mettre_a_taille,
    miroir, poser_image, COLONNES,
};

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HTTRANSPARENT,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_NCHITTEST,
    WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

/// La cadence des clips d'origine (Wan, 16 images par seconde).
const IMAGES_PAR_SECONDE: f32 = 16.0;
/// Hauteur d'une case à l'écran, en pixels LOGIQUES (× l'échelle de l'écran) : le
/// grimpeur lui-même y fait un peu moins.
const HAUTEUR_LOGIQUE: u32 = 220;
/// La vitesse MOYENNE de montée, en hauteurs de case par seconde (une boucle de
/// montée compte deux pas, mais sa durée change d'un grimpeur à l'autre : la distance
/// par boucle en découle). La vitesse instantanée suit le profil de la fiche.
const MONTEE_PAR_SECONDE: f32 = 0.25;
/// Pour un grimpeur dont la fiche compte ses TRACTIONS (`tractions=N`, N phases « bras pliés,
/// jambes tendues » par boucle) : la distance gagnée à CHAQUE traction, en hauteurs de case.
/// DEMANDE EXPLICITE (2026-11-28) : « elle parcourt trop de distance à chaque pliage de bras,
/// réduis le déplacement de 66 % » — 0,56 hauteur par traction avant, 0,19 (= 34 %) maintenant.
const DISTANCE_PAR_TRACTION: f32 = 0.19;
/// La pause dure entre ces nombres de tours de la boucle « pause » (~3 s chacun).
const TOURS_PAUSE_MIN: u32 = 2;
const TOURS_PAUSE_MAX: u32 = 4;
/// Une fois sur combien (au tirage) le grimpeur fait une pause.
const CHANCE_DE_PAUSE: f32 = 0.5;

const MINUTERIE: usize = 1;
const SONDE_MS: u32 = 1000;
const ANIME_MS: u32 = 16;

// ---------------------------------------------------------------- calculs purs

/// La fiche d'un grimpeur (`grimpeur-NN.txt`, écrite par `tools/grimpeurs/sequence.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fiche {
    /// Images de la boucle de montée, de l'assise, de la boucle de pause.
    pub monte: u32,
    pub assis: u32,
    pub pause: u32,
    /// Taille d'une case de planche, en pixels.
    pub largeur: u32,
    pub hauteur: u32,
    /// La ligne d'assise, en pixels depuis le haut de la case.
    pub assise: u32,
    /// Phases de traction par boucle de montée (0 : non comptées, la distance suit alors
    /// `MONTEE_PAR_SECONDE`). Écrit par `tools/grimpeurs/sequence.py` d'après `phases.txt`.
    pub tractions: u32,
}

/// Lit une fiche `cle=valeur` ; `None` si une clé manque ou vaut zéro (une planche
/// sans image ne se joue pas).
pub fn lire_fiche(texte: &str) -> Option<Fiche> {
    let valeur = |cle: &str| -> Option<u32> {
        texte.lines().find_map(|l| l.strip_prefix(cle)?.strip_prefix('=')?.trim().parse().ok())
    };
    let f = Fiche {
        monte: valeur("monte")?,
        assis: valeur("assis")?,
        pause: valeur("pause")?,
        largeur: valeur("largeur")?,
        hauteur: valeur("hauteur")?,
        assise: valeur("assise")?,
        tractions: valeur("tractions").unwrap_or(0),
    };
    let sain = [f.monte, f.assis, f.pause, f.largeur, f.hauteur].iter().all(|&v| v > 0) && f.assise < f.hauteur;
    sain.then_some(f)
}

/// Les numéros des grimpeurs présents dans `noms` (`grimpeur-NN.txt`), triés.
pub fn grimpeurs_presents<'a>(noms: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut v: Vec<u32> = noms.filter_map(|n| n.strip_prefix("grimpeur-")?.strip_suffix(".txt")?.parse().ok()).collect();
    v.sort_unstable();
    v
}

/// Ce que joue le grimpeur à un instant du parcours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etape {
    /// La boucle de montée, en boucle.
    Monte,
    /// De la montée à l'assise.
    Assis,
    /// La pause assise, en boucle.
    Pause,
    /// Il se relève : le clip « assis » à l'envers.
    Releve,
}

/// Un morceau du parcours : une étape, sa durée, et la hauteur (haut de la
/// fenêtre) au début et à la fin — interpolée linéairement entre les deux.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub etape: Etape,
    pub duree: f32,
    pub y0: f32,
    pub y1: f32,
    /// Distance parcourue par UNE boucle de montée (0 hors montée) : un nombre
    /// entier de boucles couvre exactement `y0 → y1`, quel que soit le profil.
    pub pas: f32,
}

/// Ce que le parcours doit savoir de l'écran et de la case.
#[derive(Clone, Copy, Debug)]
pub struct Geometrie {
    /// L'écran entier, et son aire de travail (le bas de celle-ci est le bord haut
    /// de la barre du bas : c'est là qu'il s'assoit).
    pub ecran: RECT,
    pub zone: RECT,
    /// La hauteur de la case à l'écran, et sa ligne d'assise, en pixels.
    pub hauteur: i32,
    pub assise: i32,
}

/// Le parcours : sortir du bas de l'écran, monter (avec ou sans pause assise sur le
/// bord de la barre du bas), sortir par le haut. `tours` : tours de la boucle de
/// pause (ignoré sans pause).
///
/// ⚠️ **LA PREMIÈRE MONTÉE DURE UN NOMBRE ENTIER DE BOUCLES** quand il y a une
/// pause : le clip « assis » commence sur la pose de la première image de la
/// boucle, et la montée doit s'arrêter à ce moment-là. La vitesse s'ajuste donc
/// (elle reste proche de `MONTEE_PAR_SECONDE`).
pub fn planifier(g: Geometrie, fiche: &Fiche, avec_pause: bool, tours: u32) -> Vec<Segment> {
    let boucle = fiche.monte as f32 / IMAGES_PAR_SECONDE;
    let par_hauteur = if fiche.tractions > 0 { fiche.tractions as f32 * DISTANCE_PAR_TRACTION } else { MONTEE_PAR_SECONDE * boucle };
    let pas = (par_hauteur * g.hauteur as f32).max(1.0);
    let depart = g.ecran.bottom as f32;
    let sortie = (g.ecran.top - g.hauteur) as f32;
    // Une montée de `a` à `b` : un nombre ENTIER de boucles (au plus près de la vitesse
    // voulue), donc elle finit exactement sur `b` — le profil de vitesse
    // (`avancement`) ne change que COMMENT chaque boucle est parcourue.
    let montee = |a: f32, b: f32| {
        let boucles = ((a - b).abs() / pas).round().max(1.0);
        Segment { etape: Etape::Monte, duree: boucles * boucle, y0: a, y1: b, pas: (a - b).abs() / boucles }
    };
    if !avec_pause {
        return vec![montee(depart, sortie)];
    }
    let assis_y = (g.zone.bottom - g.assise) as f32;
    let duree_assis = fiche.assis as f32 / IMAGES_PAR_SECONDE;
    let fixe = |etape, duree| Segment { etape, duree, y0: assis_y, y1: assis_y, pas: 0.0 };
    vec![
        montee(depart, assis_y),
        fixe(Etape::Assis, duree_assis),
        fixe(Etape::Pause, tours.max(1) as f32 * fiche.pause as f32 / IMAGES_PAR_SECONDE),
        fixe(Etape::Releve, duree_assis),
        montee(assis_y, sortie),
    ]
}

/// La durée totale d'un parcours.
pub fn duree_totale(plan: &[Segment]) -> f32 {
    plan.iter().map(|s| s.duree).sum()
}

/// Lit le profil de vitesse de la fiche (`profil=0,0.03,…`) : la FRACTION de la
/// distance d'une boucle déjà parcourue au début de chaque image. Mesuré par
/// `tools/grimpeurs/sequence.py` sur les mouvements des membres du clip — le grimpeur
/// avance quand il pousse et tire, pas à vitesse constante (DEMANDE EXPLICITE
/// 2026-11-28). Vide (donc vitesse régulière) si absent ou incohérent : une valeur
/// par image de la boucle, croissant de 0 à 1.
pub fn lire_profil(texte: &str, images: u32) -> Vec<f32> {
    let Some(ligne) = texte.lines().find_map(|l| l.strip_prefix("profil=")) else { return Vec::new() };
    let valeurs: Vec<f32> = ligne.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let croissant = valeurs.windows(2).all(|p| p[0] <= p[1]);
    let borne = valeurs.first() == Some(&0.0) && valeurs.iter().all(|v| (0.0..=1.0).contains(v));
    if valeurs.len() == images as usize && croissant && borne { valeurs } else { Vec::new() }
}

/// La fraction (0..1) de la distance d'une boucle parcourue quand on en a joué la
/// fraction `x` (0..1) ; interpolée entre deux images. Sans profil : `x`.
pub fn avancement(profil: &[f32], x: f32) -> f32 {
    if profil.len() < 2 {
        return x;
    }
    let position = x.clamp(0.0, 1.0) * profil.len() as f32;
    let i = (position as usize).min(profil.len() - 1);
    let fin = profil.get(i + 1).copied().unwrap_or(1.0);
    profil[i] + (fin - profil[i]) * (position - i as f32)
}

/// Ce qu'on voit à `t` secondes : `(étape, image dans le clip, hauteur de la
/// fenêtre)`, ou `None` quand le parcours est fini. `profil` : voir `lire_profil`.
pub fn etat_a(plan: &[Segment], fiche: &Fiche, profil: &[f32], t: f32) -> Option<(Etape, usize, f32)> {
    let mut debut = 0.0;
    for s in plan {
        if t < debut + s.duree {
            let u = (t - debut).max(0.0);
            let k = (u * IMAGES_PAR_SECONDE) as usize;
            let y = if s.etape == Etape::Monte {
                let tours = u / (fiche.monte as f32 / IMAGES_PAR_SECONDE);
                let entier = tours.floor();
                (s.y0 - s.pas * (entier + avancement(profil, tours - entier))).max(s.y1)
            } else {
                s.y0 + (s.y1 - s.y0) * (u / s.duree.max(f32::EPSILON))
            };
            let image = match s.etape {
                Etape::Monte => k % fiche.monte as usize,
                Etape::Pause => k % fiche.pause as usize,
                Etape::Assis => k.min(fiche.assis as usize - 1),
                Etape::Releve => fiche.assis as usize - 1 - k.min(fiche.assis as usize - 1),
            };
            return Some((s.etape, image, y));
        }
        debut += s.duree;
    }
    None
}

/// Le coin gauche de la case : contre le bord intérieur de la barre de gauche
/// (`a_gauche`) ou de droite — le bord de l'écran quand la barre est masquée.
pub fn colonne(zone: RECT, largeur: i32, a_gauche: bool) -> i32 {
    if a_gauche { zone.left } else { zone.right - largeur }
}

// ---------------------------------------------------------------- les images

fn dossier() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("assets/popups/mascottes"))
}

/// Le grimpeur prêt à monter : ses images BGRA prémultipliées, gardées à la taille
/// `source` (jamais plus grandes que la planche) et mises à la `taille` de l'écran
/// image par image.
struct Grimpeur {
    fiche: Fiche,
    /// Le profil de vitesse de la boucle de montée (`lire_profil`), ou vide.
    profil: Vec<f32>,
    monte: Vec<Vec<u8>>,
    assis: Vec<Vec<u8>>,
    pause: Vec<Vec<u8>>,
    source: (u32, u32),
    taille: (u32, u32),
    /// La ligne d'assise, en pixels d'écran depuis le haut de la case.
    assise: i32,
}

/// Décode une planche et la découpe en `combien` images prêtes (BGRA, éventuellement
/// retournées), à la taille `(nl, nh)`.
fn decoder_planche(chemin: &std::path::Path, fiche: &Fiche, combien: u32, retourner: bool, (nl, nh): (u32, u32)) -> Option<Vec<Vec<u8>>> {
    let octets = std::fs::read(chemin).map_err(|e| crate::diag!("[grimpeurs] {} illisible : {e}", chemin.display())).ok()?;
    let planche = image::load_from_memory_with_format(&octets, image::ImageFormat::WebP)
        .map_err(|e| crate::diag!("[grimpeurs] {} non décodée : {e}", chemin.display()))
        .ok()?
        .to_rgba8();
    let (l, h) = planche.dimensions();
    let lignes = combien.div_ceil(COLONNES);
    if l < fiche.largeur * COLONNES || h < fiche.hauteur * lignes {
        crate::diag!("[grimpeurs] {} : planche trop petite pour sa fiche", chemin.display());
        return None;
    }
    Some(
        decouper(planche.as_raw(), l, (fiche.largeur, fiche.hauteur), combien)
            .iter()
            .map(|rgba| {
                let bgra = crate::win32::epingle::premultiplier_bgra(rgba);
                let image = crate::win32::epingle::reechantillonner(&bgra, fiche.largeur, fiche.hauteur, nl, nh);
                if retourner { miroir(&image, nl) } else { image }
            })
            .collect(),
    )
}

/// Décode et prépare le grimpeur `n` à `hauteur` pixels physiques (dans un fil à part).
fn preparer(dossier: &std::path::Path, n: u32, hauteur: u32, retourner: bool) -> Option<Grimpeur> {
    let texte = std::fs::read_to_string(dossier.join(format!("grimpeur-{n:02}.txt"))).ok()?;
    let fiche = lire_fiche(&texte).or_else(|| {
        crate::diag!("[grimpeurs] fiche du grimpeur {n} illisible");
        None
    })?;
    // Gardées au plus à la taille de la planche ; agrandies à l'affichage.
    let nh = hauteur.min(fiche.hauteur).max(16);
    let nl = (fiche.largeur as u64 * nh as u64 / fiche.hauteur as u64).max(16) as u32;
    let taille = ((fiche.largeur as u64 * hauteur as u64 / fiche.hauteur as u64).max(16) as u32, hauteur.max(16));
    let planche = |nom: &str, combien: u32| {
        decoder_planche(&dossier.join(format!("grimpeur-{n:02}-{nom}.webp")), &fiche, combien, retourner, (nl, nh))
    };
    Some(Grimpeur {
        monte: planche("monte", fiche.monte)?,
        assis: planche("assis", fiche.assis)?,
        pause: planche("pause", fiche.pause)?,
        source: (nl, nh),
        profil: lire_profil(&texte, fiche.monte),
        taille,
        assise: (fiche.assise as u64 * hauteur as u64 / fiche.hauteur as u64) as i32,
        fiche,
    })
}

// ---------------------------------------------------------------- l'état

struct Vol {
    grimpeur: Grimpeur,
    plan: Vec<Segment>,
    debut: Instant,
    x: i32,
    /// L'entrée (`GetLastInputInfo`) au départ : si elle change, le parcours s'arrête.
    entree: u32,
    /// Lancé par « Essayer » : ne s'arrête pas à la première entrée.
    essai: bool,
    /// La clé de l'image peinte.
    image_peinte: Option<u64>,
}

/// Le parcours demandé, en préparation dans un autre fil.
struct Demande {
    ecran: RECT,
    zone: RECT,
    a_gauche: bool,
    avec_pause: bool,
    tours: u32,
    entree: u32,
    essai: bool,
}

struct Etat {
    hwnd: HWND,
    actif: bool,
    delai: Duration,
    /// Le grimpeur choisi, ou 0 : au hasard.
    choix: u32,
    /// La taille, en pour cent.
    taille: u32,
    vol: Option<Vol>,
    demande: Option<Demande>,
    /// Fin du dernier parcours et l'entrée d'alors (un nouveau parcours attend un
    /// délai de plus tant que cette entrée n'a pas changé).
    dernier_vol: Option<(Instant, u32)>,
}

thread_local! {
    static ETAT: RefCell<Option<Etat>> = const { RefCell::new(None) };
}

/// Le grimpeur préparé par le fil de chargement, en attente d'être pris par `tic`.
static PRET: Mutex<Option<Option<Grimpeur>>> = Mutex::new(None);

fn avec<R>(f: impl FnOnce(&mut Etat) -> R) -> Option<R> {
    ETAT.with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.as_mut().map(f)))
}

/// Un grimpeur est-il en marche, ou en préparation ? Les super-héros
/// (`win32::super_heros`) n'arrivent jamais en même temps.
pub fn en_cours() -> bool {
    avec(|e| e.vol.is_some() || e.demande.is_some()).unwrap_or(false)
}

// ---------------------------------------------------------------- l'interface

/// Au lancement : crée la fenêtre (cachée) et sa sonde d'inactivité.
pub fn demarrer() {
    let r = crate::win32::mascotte::reglages();
    let Some(hwnd) = creer_fenetre() else { return };
    crate::gfx::capture_visibility::apply_to_window(hwnd);
    let etat = Etat {
        hwnd,
        actif: r.grimpeurs,
        delai: Duration::from_secs(r.grimpeurs_delai as u64 * 60),
        choix: r.grimpeurs_choix,
        taille: r.grimpeurs_taille,
        vol: None,
        demande: None,
        dernier_vol: None,
    };
    ETAT.with(|e| {
        if let Ok(mut e) = e.try_borrow_mut() {
            *e = Some(etat);
        }
    });
    unsafe { SetTimer(Some(hwnd), MINUTERIE, SONDE_MS, None) };
}

pub fn choisir_actif(oui: bool) {
    let mut r = crate::win32::mascotte::reglages();
    r.grimpeurs = oui;
    crate::win32::mascotte::enregistrer(&r);
    avec(|e| e.actif = oui);
}

pub fn choisir_delai(minutes: u32) {
    let mut r = crate::win32::mascotte::reglages();
    r.grimpeurs_delai = minutes.clamp(crate::win32::mascotte::GRIMPEURS_DELAI_MIN, crate::win32::mascotte::GRIMPEURS_DELAI_MAX);
    let delai = Duration::from_secs(r.grimpeurs_delai as u64 * 60);
    crate::win32::mascotte::enregistrer(&r);
    avec(|e| e.delai = delai);
}

pub fn choisir_grimpeur(n: u32) {
    let mut r = crate::win32::mascotte::reglages();
    r.grimpeurs_choix = n;
    crate::win32::mascotte::enregistrer(&r);
    avec(|e| e.choix = n);
}

pub fn choisir_taille(pour_cent: u32) {
    let mut r = crate::win32::mascotte::reglages();
    r.grimpeurs_taille = pour_cent.clamp(crate::win32::mascotte::GRIMPEURS_TAILLE_MIN, crate::win32::mascotte::GRIMPEURS_TAILLE_MAX);
    let taille = r.grimpeurs_taille;
    crate::win32::mascotte::enregistrer(&r);
    avec(|e| e.taille = taille);
}

/// Les grimpeurs livrés, pour la grille des Réglages.
pub fn tous_les_grimpeurs() -> Vec<u32> {
    let noms: Vec<String> = dossier()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    grimpeurs_presents(noms.iter().map(String::as_str))
}

/// « Essayer » : un parcours tout de suite, avec une pause, qui ne s'arrête pas au
/// premier geste.
pub fn essayer() {
    let Some(hwnd) = avec(|e| e.hwnd) else { return };
    let (entree, _) = derniere_entree();
    lancer(hwnd, entree, true);
}

// ---------------------------------------------------------------- le parcours

/// Choisit un grimpeur, un côté, une pause ou non, et lance sa préparation.
fn lancer(hwnd: HWND, entree: u32, essai: bool) {
    if avec(|e| e.vol.is_some() || e.demande.is_some()).unwrap_or(true) {
        return;
    }
    let Some(dossier) = dossier() else { return };
    let noms: Vec<String> = std::fs::read_dir(&dossier)
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let presents = grimpeurs_presents(noms.iter().map(String::as_str));
    if presents.is_empty() {
        crate::diag!("[grimpeurs] aucune planche de grimpeur : pas de départ");
        return;
    }
    let (choix, pour_cent) = avec(|e| (e.choix, e.taille)).unwrap_or((0, 100));
    let n = choisir_numero(choix, &presents, hasard());
    let Some((ecran, rect, zone)) = ecran_des_animations(hwnd, !essai) else { return };
    let dpi = crate::win32::dpi::get_dpi_for_monitor(ecran);
    let hauteur = hauteur_a_l_ecran(HAUTEUR_LOGIQUE, pour_cent, dpi, zone.bottom - zone.top);
    let a_gauche = hasard() < 0.5;
    let retourner = hasard() < 0.5;
    // « Essayer » montre toujours la pause : c'est ce qu'on veut voir.
    let avec_pause = essai || hasard() < CHANCE_DE_PAUSE;
    let tours = TOURS_PAUSE_MIN + (hasard() * (TOURS_PAUSE_MAX - TOURS_PAUSE_MIN + 1) as f32) as u32;
    avec(|e| e.demande = Some(Demande { ecran: rect, zone, a_gauche, avec_pause, tours: tours.min(TOURS_PAUSE_MAX), entree, essai }));
    crate::diag!(
        "[grimpeurs] départ du grimpeur {n} ({hauteur} px, côté {}, {})",
        if a_gauche { "gauche" } else { "droit" },
        if avec_pause { "avec pause" } else { "sans pause" }
    );
    std::thread::spawn(move || {
        let grimpeur = preparer(&dossier, n, hauteur, retourner);
        if let Ok(mut p) = PRET.lock() {
            *p = Some(grimpeur);
        }
    });
    // Le fil répond vite : on le guette au rythme de l'animation.
    unsafe { SetTimer(Some(hwnd), MINUTERIE, ANIME_MS, None) };
}

enum Travail {
    Rien,
    Lancer(HWND),
    Peindre { hwnd: HWND, position: POINT, taille: (u32, u32), pixels: Vec<u8>, montrer: bool },
    Deplacer { hwnd: HWND, position: POINT },
    Terminer(HWND),
}

fn tic() {
    let maintenant = Instant::now();
    let (entree, inactif) = derniere_entree();

    // Un grimpeur vient d'être préparé : il part.
    let pret = PRET.lock().ok().and_then(|mut p| p.take());
    if let Some(grimpeur) = pret {
        avec(|e| {
            let d = e.demande.take();
            match (grimpeur, d) {
                (Some(grimpeur), Some(d)) => {
                    let g = Geometrie { ecran: d.ecran, zone: d.zone, hauteur: grimpeur.taille.1 as i32, assise: grimpeur.assise };
                    let plan = planifier(g, &grimpeur.fiche, d.avec_pause, d.tours);
                    let x = colonne(d.zone, grimpeur.taille.0 as i32, d.a_gauche);
                    e.vol = Some(Vol { grimpeur, plan, debut: maintenant, x, entree: d.entree, essai: d.essai, image_peinte: None });
                }
                _ => e.dernier_vol = Some((maintenant, entree)),
            }
        });
    }

    let Some(travail) = avec(|e| avancer(e, maintenant, entree, inactif)) else { return };
    match travail {
        Travail::Rien => {}
        Travail::Lancer(hwnd) => lancer(hwnd, entree, false),
        Travail::Peindre { hwnd, position, taille, pixels, montrer } => unsafe {
            poser_image(hwnd, position, taille, &pixels);
            if montrer {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOMOVE);
            }
        },
        Travail::Deplacer { hwnd, position } => unsafe {
            let _ = SetWindowPos(hwnd, None, position.x, position.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
        },
        Travail::Terminer(hwnd) => unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
            SetTimer(Some(hwnd), MINUTERIE, SONDE_MS, None);
        },
    }
}

fn avancer(e: &mut Etat, maintenant: Instant, entree: u32, inactif: Duration) -> Travail {
    let Some(vol) = e.vol.as_mut() else {
        if e.demande.is_some() || !e.actif {
            return Travail::Rien;
        }
        let depuis_vol = e.dernier_vol.filter(|(_, ent)| *ent == entree).map(|(fin, _)| maintenant.duration_since(fin));
        if !doit_partir(inactif, e.delai, depuis_vol) {
            return Travail::Rien;
        }
        // Jamais en même temps qu'un super-héros.
        if crate::win32::super_heros::en_vol() {
            return Travail::Rien;
        }
        // Jamais devant un film ou un jeu.
        if ecran_des_animations(e.hwnd, true).is_none() {
            return Travail::Rien;
        }
        return Travail::Lancer(e.hwnd);
    };

    let ecoule = maintenant.duration_since(vol.debut).as_secs_f32();
    let interrompu = !vol.essai && entree != vol.entree;
    let cadre = if interrompu { None } else { cadre_du_vol(vol, ecoule) };
    let Some((cle, position, taille, pixels)) = cadre else {
        e.vol = None;
        e.dernier_vol = Some((maintenant, entree));
        return Travail::Terminer(e.hwnd);
    };
    // Copiés seulement s'ils changent ; la copie libère l'emprunt de `vol`.
    let meme_image = vol.image_peinte == Some(cle);
    if meme_image {
        return Travail::Deplacer { hwnd: e.hwnd, position };
    }
    let pixels = pixels.into_owned();
    let montrer = vol.image_peinte.is_none();
    vol.image_peinte = Some(cle);
    Travail::Peindre { hwnd: e.hwnd, position, taille, pixels, montrer }
}

/// L'image du parcours à `ecoule` secondes : `(clé, coin haut-gauche, taille,
/// pixels)`, ou `None` quand il est fini. La clé change avec les pixels.
fn cadre_du_vol(vol: &Vol, ecoule: f32) -> Option<(u64, POINT, (u32, u32), std::borrow::Cow<'_, [u8]>)> {
    let g = &vol.grimpeur;
    let (etape, image, y) = etat_a(&vol.plan, &g.fiche, &g.profil, ecoule)?;
    let (clip, numero) = match etape {
        Etape::Monte => (&g.monte, 0u64),
        Etape::Assis | Etape::Releve => (&g.assis, 1),
        Etape::Pause => (&g.pause, 2),
    };
    let px = &clip[image];
    let px = if g.source == g.taille {
        std::borrow::Cow::Borrowed(px.as_slice())
    } else {
        std::borrow::Cow::Owned(mettre_a_taille(px, g.source, g.taille))
    };
    Some((numero * 1000 + image as u64, POINT { x: vol.x, y: y.round() as i32 }, g.taille, px))
}

// ---------------------------------------------------------------- la fenêtre

fn creer_fenetre() -> Option<HWND> {
    static CLASSE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        CLASSE.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("NeuraDeskGrimpeurs"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("NeuraDeskGrimpeurs"),
            w!("NeuraDesk — Grimpeurs"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|err| crate::diag!("[grimpeurs] CreateWindowExW a échoué : {err}"))
        .ok()
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            tic();
            LRESULT(0)
        }
        // Le clic passe au travers, même hors de `WS_EX_TRANSPARENT`.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    const FICHE: Fiche = Fiche { monte: 32, assis: 81, pause: 48, largeur: 211, hauteur: 423, assise: 236, tractions: 0 };

    fn ecran() -> RECT {
        RECT { left: 0, top: 0, right: 2560, bottom: 1440 }
    }

    /// Un écran avec des barres : 60 px à gauche et à droite, 40 en haut, 50 en bas.
    fn zone() -> RECT {
        RECT { left: 60, top: 40, right: 2500, bottom: 1390 }
    }

    fn geometrie() -> Geometrie {
        Geometrie { ecran: ecran(), zone: zone(), hauteur: 220, assise: 124 }
    }

    #[test]
    fn la_fiche_se_lit_et_refuse_une_planche_vide() {
        let texte = "monte=32\nassis=81\npause=48\nlargeur=211\nhauteur=423\nassise=236\nfigure=400\n";
        assert_eq!(lire_fiche(texte), Some(FICHE));
        assert_eq!(lire_fiche("monte=32\nassis=81\n"), None, "une clé manque");
        assert_eq!(lire_fiche(&texte.replace("monte=32", "monte=0")), None, "une boucle sans image ne se joue pas");
        assert_eq!(lire_fiche(&texte.replace("assise=236", "assise=999")), None, "l'assise doit tomber dans la case");
        assert_eq!(lire_fiche(&texte.replace("pause=48", "pause=beaucoup")), None);
    }

    #[test]
    fn les_grimpeurs_se_reconnaissent_a_leur_fiche() {
        let noms = ["grimpeur-02.txt", "grimpeur-01.txt", "grimpeur-01-monte.webp", "heros-03.webp", "grimpeur-x.txt"];
        assert_eq!(grimpeurs_presents(noms.into_iter()), vec![1, 2]);
    }

    #[test]
    fn le_parcours_sort_du_bas_de_l_ecran_et_finit_au_dessus_du_haut() {
        for avec_pause in [false, true] {
            let plan = planifier(geometrie(), &FICHE, avec_pause, 3);
            let premier = plan.first().unwrap();
            let dernier = plan.last().unwrap();
            assert_eq!(premier.etape, Etape::Monte);
            assert_eq!(premier.y0, 1440.0, "il part juste sous le bas de l'écran, entièrement caché");
            assert_eq!(dernier.etape, Etape::Monte);
            assert_eq!(dernier.y1, -220.0, "il finit entièrement au-dessus du haut de l'écran");
            for s in &plan {
                assert!(s.duree > 0.0, "{s:?}");
            }
            for deux in plan.windows(2) {
                assert_eq!(deux[0].y1, deux[1].y0, "il ne saute pas entre deux segments : {deux:?}");
            }
        }
    }

    /// ⭐ **LA POSE DOIT TOMBER SUR LE BORD DE LA BARRE** : la ligne d'assise de la
    /// case, posée à la hauteur de la fenêtre, est exactement le bas de l'aire de
    /// travail.
    #[test]
    fn la_pause_pose_la_ligne_d_assise_sur_le_bord_de_la_barre_du_bas() {
        let g = geometrie();
        let plan = planifier(g, &FICHE, true, 3);
        let etapes: Vec<Etape> = plan.iter().map(|s| s.etape).collect();
        assert_eq!(etapes, [Etape::Monte, Etape::Assis, Etape::Pause, Etape::Releve, Etape::Monte]);
        for s in &plan[1..4] {
            assert_eq!(s.y0 + g.assise as f32, g.zone.bottom as f32, "{s:?}");
            assert_eq!(s.y0, s.y1, "assis, il ne bouge pas");
        }
    }

    /// ⭐ **LA MONTÉE JUSQU'À L'ASSISE DURE UN NOMBRE ENTIER DE BOUCLES** : sinon le
    /// clip « assis » commencerait sur une autre pose que celle où la montée s'arrête.
    #[test]
    fn la_premiere_montee_dure_un_nombre_entier_de_boucles() {
        let boucle = FICHE.monte as f32 / IMAGES_PAR_SECONDE;
        for assise in [60, 124, 200] {
            let plan = planifier(Geometrie { assise, ..geometrie() }, &FICHE, true, 2);
            let boucles = plan[0].duree / boucle;
            assert!((boucles - boucles.round()).abs() < 1e-4 && boucles >= 1.0, "assise {assise} : {boucles} boucles");
        }
        // Et à la vitesse voulue en moyenne, à une boucle près, pour des boucles courtes ou longues.
        let g = geometrie();
        for monte in [32, 64] {
            let fiche = Fiche { monte, ..FICHE };
            let plan = planifier(g, &fiche, true, 2);
            let vitesse = (plan[0].y0 - plan[0].y1) / plan[0].duree / g.hauteur as f32;
            assert!((vitesse - MONTEE_PAR_SECONDE).abs() < 0.1, "{vitesse} hauteurs par seconde ({monte} images)");
        }
    }

    /// ⭐ **LA DISTANCE SE COMPTE PAR TRACTION** (DEMANDE EXPLICITE 2026-11-28) : avec `tractions=N`,
    /// une boucle de montée gagne N × `DISTANCE_PAR_TRACTION` hauteurs de case, quelle que soit sa durée.
    #[test]
    fn la_distance_se_compte_par_traction() {
        let texte = "monte=72
assis=81
pause=48
largeur=206
hauteur=434
assise=236
tractions=2
";
        let fiche = lire_fiche(texte).unwrap();
        assert_eq!(fiche.tractions, 2);
        assert_eq!(lire_fiche(&texte.replace("tractions=2
", "")).unwrap().tractions, 0, "absent : la vitesse moyenne");
        // Un grand parcours (sans pause) : beaucoup de boucles, la distance de chacune est celle de la fiche.
        let g = Geometrie { hauteur: 400, ..geometrie() };
        let plan = planifier(g, &fiche, false, 1);
        let par_boucle = plan[0].pas / g.hauteur as f32;
        assert!((par_boucle - 2.0 * DISTANCE_PAR_TRACTION).abs() < 0.08, "{par_boucle} hauteurs par boucle");
        // Même durée de boucle, mais une fiche à 4 tractions : le double.
        let plan4 = planifier(g, &Fiche { tractions: 4, ..fiche }, false, 1);
        assert!(plan4[0].pas > plan[0].pas * 1.8);
        // Les anciennes fiches (sans tractions) gardent leur distance.
        let sans = planifier(g, &Fiche { tractions: 0, ..fiche }, false, 1);
        let attendu = MONTEE_PAR_SECONDE * (fiche.monte as f32 / IMAGES_PAR_SECONDE);
        assert!((sans[0].pas / g.hauteur as f32 - attendu).abs() < 0.1);
    }

    #[test]
    fn les_images_s_enchainent_sans_saut() {
        let plan = planifier(geometrie(), &FICHE, true, 3);
        let image = |t: f32| etat_a(&plan, &FICHE, &[], t).unwrap();
        let fin_monte = plan[0].duree;
        // La montée finit sur la dernière image de la boucle, l'assise commence sur la
        // première : la même pose.
        assert_eq!(image(fin_monte - 0.001).1, FICHE.monte as usize - 1);
        assert_eq!(image(fin_monte + 0.001), (Etape::Assis, 0, plan[1].y0));
        // L'assise finit sur sa dernière image, la pause commence sur la première de sa boucle.
        let fin_assis = fin_monte + plan[1].duree;
        assert_eq!(image(fin_assis - 0.001).1, FICHE.assis as usize - 1);
        assert_eq!(image(fin_assis + 0.001).1, 0);
        assert_eq!(image(fin_assis + 0.001).0, Etape::Pause);
        // La pause finit au bout d'un tour entier ; il se relève en rejouant l'assise
        // à l'envers : de la dernière image à la première.
        let fin_pause = fin_assis + plan[2].duree;
        assert_eq!(image(fin_pause - 0.001).1, FICHE.pause as usize - 1);
        assert_eq!(image(fin_pause + 0.001), (Etape::Releve, FICHE.assis as usize - 1, plan[3].y0));
        let fin_releve = fin_pause + plan[3].duree;
        assert_eq!(image(fin_releve - 0.001).1, 0, "il se relève sur la pose de montée");
        assert_eq!(image(fin_releve + 0.001).0, Etape::Monte);
        assert_eq!(image(fin_releve + 0.001).1, 0);
    }

    /// Un profil « par à-coups » : toute l'avancée se fait dans la première moitié de la boucle.
    fn profil_a_coups() -> Vec<f32> {
        (0..FICHE.monte).map(|k| (k as f32 / (FICHE.monte as f32 / 2.0)).min(1.0)).collect()
    }

    #[test]
    fn le_profil_se_lit_et_refuse_l_incoherent() {
        let bon = "profil=0,0.1,0.5,1\n";
        assert_eq!(lire_profil(bon, 4), vec![0.0, 0.1, 0.5, 1.0]);
        assert!(lire_profil(bon, 5).is_empty(), "une valeur par image de la boucle");
        assert!(lire_profil("profil=0,0.6,0.5,1\n", 4).is_empty(), "il ne recule jamais");
        assert!(lire_profil("profil=0.2,0.3,0.5,1\n", 4).is_empty(), "il part de zéro");
        assert!(lire_profil("profil=0,0.3,0.5,1.5\n", 4).is_empty(), "il reste dans 0..1");
        assert!(lire_profil("monte=4\n", 4).is_empty(), "absent : vitesse régulière");
        assert_eq!(avancement(&[], 0.25), 0.25);
        assert_eq!(avancement(&[0.0, 0.5], 0.5), 0.5, "à mi-boucle, la 2e image commence");
        assert!((avancement(&[0.0, 0.5], 0.999) - 1.0).abs() < 0.01, "la boucle finit sur 1");
    }

    /// ⭐ **LA VITESSE SUIT LES MOUVEMENTS** (DEMANDE EXPLICITE 2026-11-28) : avec un profil,
    /// la hauteur ne baisse jamais, avance PAR À-COUPS dans la boucle, et chaque boucle
    /// entière couvre exactement la même distance.
    #[test]
    fn avec_un_profil_la_montee_avance_par_a_coups_et_retombe_juste() {
        let profil = profil_a_coups();
        let plan = planifier(geometrie(), &FICHE, true, 2);
        let boucle = FICHE.monte as f32 / IMAGES_PAR_SECONDE;
        let y = |t: f32| etat_a(&plan, &FICHE, &profil, t).unwrap().2;
        let pas = plan[0].pas;
        assert!(pas > 0.0);
        for tour in 1..=2 {
            let attendu = plan[0].y0 - pas * tour as f32;
            assert!((y(tour as f32 * boucle - 0.0005) - attendu).abs() < 0.5, "tour {tour}");
        }
        let moitie = plan[0].y0 - y(boucle * 0.5);
        let reste = y(boucle * 0.5) - y(boucle - 0.0005);
        assert!(moitie > pas * 0.9 && reste < pas * 0.1, "{moitie} puis {reste} sur {pas}");
        let mut dernier = f32::MAX;
        let mut t = 0.0;
        while t < plan[0].duree {
            let h = y(t);
            assert!(h <= dernier + 1e-3, "recul à {t} s");
            dernier = h;
            t += 0.01;
        }
        assert!((y(plan[0].duree - 0.0005) - plan[0].y1).abs() < 0.5, "le raccord avec l'assise tombe juste");
    }

    #[test]
    fn le_parcours_se_termine() {
        for avec_pause in [false, true] {
            let plan = planifier(geometrie(), &FICHE, avec_pause, 2);
            let total = duree_totale(&plan);
            assert!(total > 5.0 && total < 120.0, "{total} s");
            assert!(etat_a(&plan, &FICHE, &[], total - 0.01).is_some());
            assert!(etat_a(&plan, &FICHE, &[], total + 0.01).is_none());
            assert_eq!(etat_a(&plan, &FICHE, &[], 0.0).map(|(e, i, _)| (e, i)), Some((Etape::Monte, 0)));
        }
    }

    #[test]
    fn sans_barre_il_s_assoit_sur_le_bas_de_l_ecran() {
        let g = Geometrie { zone: ecran(), ..geometrie() };
        let plan = planifier(g, &FICHE, true, 2);
        assert_eq!(plan[1].y0 + g.assise as f32, 1440.0);
    }

    #[test]
    fn le_grimpeur_longe_le_bord_interieur_de_la_barre() {
        assert_eq!(colonne(zone(), 211, true), 60);
        assert_eq!(colonne(zone(), 211, false), 2500 - 211);
        assert_eq!(colonne(ecran(), 211, true), 0, "barre masquée : le bord de l'écran");
    }

    /// ⭐ **LES RÉGLAGES SONT CÂBLÉS DE LA PAGE À LA FENÊTRE**, et chaque maillon seul
    /// donne une case qui a l'air de marcher sans rien changer : la page envoie le
    /// verbe ET Rust le reçoit, Rust pousse chaque clé que la page lit, et les curseurs
    /// sont rafraîchis. Les sources sont coupées avant leurs propres tests pour ne
    /// pas se lire elles-mêmes.
    #[test]
    fn les_reglages_des_grimpeurs_sont_cables_de_la_page_a_la_fenetre() {
        let page = include_str!("../../assets/popups/settings.html");
        let reglages = include_str!("cef_settings.rs").split("#[cfg(test)]").next().unwrap();
        for verbe in ["mascotte-grimpeurs", "mascotte-grimpeurs-delai", "mascotte-grimpeurs-choix", "mascotte-grimpeurs-taille", "mascotte-grimpeurs-essai"] {
            assert!(page.contains(&format!("go(\"{verbe}\"")), "la page n'envoie plus {verbe}");
            assert!(reglages.contains(&format!("[\"{verbe}\"")), "le dispatch ne reçoit plus {verbe}");
        }
        for cle in [
            "mascotteGrimpeurs", "mascotteGrimpeursDelai", "mascotteGrimpeursChoix", "mascotteGrimpeursTaille",
            "mascotteGrimpeursDelaiMin", "mascotteGrimpeursDelaiMax", "mascotteGrimpeursTailleMin", "mascotteGrimpeursTailleMax",
            "grimpeursListe",
        ] {
            assert!(page.contains(&format!("state.{cle}")), "la page ne lit plus {cle}");
            assert!(reglages.contains(&format!("\"{cle}\"")), "Rust ne pousse plus {cle} : la page l'affichera vide");
        }
        for curseur in ["mascotte-grimpeurs-delai", "mascotte-grimpeurs-taille"] {
            assert!(page.contains(&format!("updateSlider(\"{curseur}\"")), "le curseur {curseur} n'est pas rafraîchi");
        }
        // Jamais en même temps qu'un super-héros : chacun regarde l'autre.
        assert!(include_str!("super_heros.rs").contains("grimpeurs::en_cours()"), "les héros ne regardent plus les grimpeurs");
        assert!(include_str!("grimpeurs.rs").contains("super_heros::en_vol()"), "les grimpeurs ne regardent plus les héros");
    }

    /// ⭐ L'ÉCRAN DES ANIMATIONS (DEMANDE EXPLICITE 2026-11-28) : la page envoie `mascotte-ecran`, Rust le reçoit,
    /// et les DEUX animations passent par `ecran_des_animations` (plus jamais directement par le pointeur).
    #[test]
    fn l_ecran_des_animations_est_cable_pour_les_deux_animations() {
        let page = include_str!("../../assets/popups/settings.html");
        let reglages = include_str!("cef_settings.rs").split("#[cfg(test)]").next().unwrap();
        assert!(page.contains("go(\"mascotte-ecran\""));
        assert!(include_str!("insectes.rs").contains("ecran_precis()"), "les insectes ignorent le réglage d'écran");
        // Le réglage est EN TÊTE de la section Mascotte (demande explicite) : avant la case « Afficher la mascotte ».
        let h2 = page.find("[\"Mascotte\"]));").unwrap();
        let reglage = page.find("dataKey: \"mascotte-ecran\"").unwrap();
        let premiere_case = page.find("Afficher la mascotte à l'écran").unwrap();
        assert!(h2 < reglage && reglage < premiere_case, "le réglage d'écran n'est plus en début de section");
        assert!(reglages.contains("[\"mascotte-ecran\""));
        for cle in ["animationsEcran", "animationsEcrans"] {
            assert!(page.contains(&format!("state.{cle}")), "la page ne lit plus {cle}");
            assert!(reglages.contains(&format!("\"{cle}\"")), "Rust ne pousse plus {cle}");
        }
        for source in [include_str!("super_heros.rs"), include_str!("grimpeurs.rs")] {
            let code = source.split("#[cfg(test)]").next().unwrap();
            let lancer = code.split("fn lancer(").nth(1).unwrap();
            assert!(lancer.contains("ecran_des_animations("), "un lancement ignore le réglage d'écran");
        }
        use crate::win32::super_heros::indice_au_hasard;
        assert_eq!(indice_au_hasard(3, 0.0), 0);
        assert_eq!(indice_au_hasard(3, 0.5), 1);
        assert_eq!(indice_au_hasard(3, 0.999_999_9), 2);
        assert_eq!(indice_au_hasard(3, 1.0), 2, "jamais hors borne");
    }

    /// Le grimpeur n'est lancé qu'avec ses trois planches : si l'une manque, rien ne part.
    #[test]
    fn un_grimpeur_livre_a_ses_trois_planches_et_sa_fiche() {
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/popups/mascottes");
        let noms: Vec<String> = std::fs::read_dir(&dossier).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let presents = grimpeurs_presents(noms.iter().map(String::as_str));
        assert!(presents.len() >= 2, "les deux premiers grimpeurs sont livrés : {presents:?}");
        for n in presents {
            let texte = std::fs::read_to_string(dossier.join(format!("grimpeur-{n:02}.txt"))).unwrap();
            let fiche = lire_fiche(&texte).unwrap_or_else(|| panic!("fiche {n} illisible"));
            for (nom, combien) in [("monte", fiche.monte), ("assis", fiche.assis), ("pause", fiche.pause)] {
                let chemin = dossier.join(format!("grimpeur-{n:02}-{nom}.webp"));
                let octets = std::fs::read(&chemin).unwrap_or_else(|e| panic!("{} : {e}", chemin.display()));
                let image = image::load_from_memory_with_format(&octets, image::ImageFormat::WebP).unwrap();
                assert_eq!(image.width(), fiche.largeur * COLONNES, "{}", chemin.display());
                assert_eq!(image.height(), fiche.hauteur * combien.div_ceil(COLONNES), "{}", chemin.display());
            }
            assert!(dossier.join(format!("grimpeur-{n:02}-vignette.webp")).is_file(), "vignette du grimpeur {n}");
            // La vitesse suit les mouvements : un profil, et il n'est pas régulier.
            let profil = lire_profil(&texte, fiche.monte);
            assert_eq!(profil.len(), fiche.monte as usize, "grimpeur {n} : profil de vitesse absent ou incohérent");
            // Vitesse INSTANTANÉE relative à la moyenne (et non l'écart de la distance cumulée à une droite : une boucle faite de
            // deux pas identiques repasse sur la droite à chaque pas et paraîtrait plate).
            let vitesses: Vec<f32> = (0..profil.len())
                .map(|k| (profil.get(k + 1).copied().unwrap_or(1.0) - profil[k]) * profil.len() as f32)
                .collect();
            let (min, max) = vitesses.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
            assert!(max - min > 0.8, "grimpeur {n} : vitesse presque constante ({min:.2} à {max:.2} fois la moyenne)");
        }
    }

    /// SONDE (ignorée) : joue un parcours complet de chaque grimpeur sur un FAUX écran
    /// 1920×1080 à barres, par le vrai chemin (`preparer`, `planifier`, `cadre_du_vol`),
    /// et écrit une planche de revue — rien n'est affiché à l'écran, aucune entrée simulée.
    ///   NEURADESK_REVUE_GRIMPEURS=<dossier> cargo test --bins sonde_du_parcours -- --ignored --nocapture
    #[test]
    #[ignore]
    fn sonde_du_parcours() {
        let Some(sortie) = std::env::var_os("NEURADESK_REVUE_GRIMPEURS") else { return };
        let sortie = std::path::PathBuf::from(sortie);
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/popups/mascottes");
        let noms: Vec<String> = std::fs::read_dir(&dossier).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let (l, h) = (1920u32, 1080u32);
        let ecran = RECT { left: 0, top: 0, right: l as i32, bottom: h as i32 };
        let zone = RECT { left: 50, top: 40, right: l as i32 - 50, bottom: h as i32 - 50 };
        for n in grimpeurs_presents(noms.iter().map(String::as_str)) {
            let g = preparer(&dossier, n, 220, n % 2 == 0).expect("grimpeur préparé");
            let geo = Geometrie { ecran, zone, hauteur: g.taille.1 as i32, assise: g.assise };
            let plan = planifier(geo, &g.fiche, true, 2);
            let x = colonne(zone, g.taille.0 as i32, n % 2 == 1);
            let total = duree_totale(&plan);
            let mut debuts = vec![0.0f32];
            for s in &plan {
                debuts.push(debuts.last().unwrap() + s.duree);
            }
            let instants = [
                1.0,
                plan[0].duree * 0.6,
                plan[0].duree - 0.2,
                debuts[1] + 2.5,
                debuts[2] + 2.0,
                debuts[3] + 2.5,
                debuts[4] + plan[4].duree * 0.35,
                total - 1.0,
            ];
            let vol = Vol { grimpeur: g, plan, debut: Instant::now(), x, entree: 0, essai: true, image_peinte: None };
            let (cl, ch) = (960u32, 540u32);
            let mut feuille = image::RgbaImage::new(cl * 2, ch * 4);
            for (k, t) in instants.iter().enumerate() {
                let mut toile = image::RgbaImage::from_fn(l, h, |px, py| {
                    let barre = (px as i32) < zone.left || (px as i32) >= zone.right || (py as i32) < zone.top || (py as i32) >= zone.bottom;
                    if barre { image::Rgba([86, 96, 118, 255]) } else { image::Rgba([28 + (py / 24) as u8, 34 + (py / 30) as u8, 52, 255]) }
                });
                let (_, pos, (w, hh), px) = cadre_du_vol(&vol, *t).expect("dans le parcours");
                for sy in 0..hh as i32 {
                    for sx in 0..w as i32 {
                        let (dx, dy) = (pos.x + sx, pos.y + sy);
                        if dx < 0 || dy < 0 || dx >= l as i32 || dy >= h as i32 {
                            continue;
                        }
                        let i = ((sy as u32 * w + sx as u32) * 4) as usize;
                        let a = px[i + 3] as u32;
                        let dessous = *toile.get_pixel(dx as u32, dy as u32);
                        let mel = |src: u8, dst: u8| (src as u32 + dst as u32 * (255 - a) / 255).min(255) as u8;
                        toile.put_pixel(dx as u32, dy as u32, image::Rgba([mel(px[i + 2], dessous[0]), mel(px[i + 1], dessous[1]), mel(px[i], dessous[2]), 255]));
                    }
                }
                let petite = image::imageops::resize(&toile, cl, ch, image::imageops::FilterType::Triangle);
                image::imageops::replace(&mut feuille, &petite, (k as i64 % 2) * cl as i64, (k as i64 / 2) * ch as i64);
            }
            let chemin = sortie.join(format!("grimpeur-{n:02}-parcours.png"));
            feuille.save(&chemin).unwrap();
            eprintln!("grimpeur {n} : {total:.1} s, planche {}", chemin.display());
        }
    }
}
