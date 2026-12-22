//! **LA CAPTURE DÉFILANTE** — « Défilante » dans l'applet Capture d'écran : on choisit
//! une zone, puis on FAIT DÉFILER À LA MAIN la page qu'elle montre ; NeuraDesk
//! photographie la zone toutes les ~100 ms et recolle les photos en une seule
//! grande image, ouverte comme toute capture (idée d'OddSnap, 2026-12-22 ; rien
//! n'en est copié). Le recollage — la partie délicate — est pur et testé :
//! `win32::defilement_assemblage`.
//!
//! ⛔ **AUCUNE ENTRÉE SIMULÉE** : NeuraDesk ne fait pas défiler la page à la place
//! de l'utilisateur (ni molette, ni touche synthétique) — un défilement
//! automatique serait un lot à part, à faire valider.
//!
//! # Ce qui tourne où
//!
//! - **un fil de travail** photographie (`BitBlt` du bureau), recolle, et encode le
//!   PNG final — hors du fil de rendu, un recollage coûte quelques millisecondes ;
//! - **une petite barre** (fenêtre GDI, au premier plan, `WS_EX_NOACTIVATE` : elle ne
//!   vole pas le focus à la page qu'on fait défiler) affiche l'avancement et porte
//!   « Terminer » / « Annuler ». Elle est posée HORS de la zone quand il y a la
//!   place, et dans tous les cas `WDA_EXCLUDEFROMCAPTURE` : jamais dans l'image.
//!
//! # Les limites, dites et pas subies
//!
//! L'image est bornée (`PLAFOND_PIXELS`, `PLAFOND_LIGNES`) : Chromium limite une
//! toile à ≈ 268 Mpx, et l'éditeur en garde plusieurs copies. Au plafond, la capture
//! SE TERMINE d'elle-même et livre ce qu'elle a.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, InvalidateRect,
    MonitorFromPoint, SelectObject, SetBkMode, SetTextColor, ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_SEMIBOLD, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, RegisterClassExW, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_HAND, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_ERASEBKGND,
    WM_LBUTTONUP, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::win32::capture_ecran::Surface;
use crate::win32::defilement_assemblage::{Assembleur, Etape};

/// Le délai entre deux photos.
const PERIODE: Duration = Duration::from_millis(50);
/// Une toile Chromium ne dépasse pas ≈ 268 Mpx, et l'éditeur en garde plusieurs copies : on borne bien en dessous.
const PLAFOND_PIXELS: usize = 40_000_000;
/// Et jamais plus haut que ceci (limite de dimension d'une toile Chromium : 32 767).
const PLAFOND_LIGNES: usize = 32_000;

/// Dimensions de la barre, en pixels logiques (× DPI / 96).
const BARRE_L: i32 = 560;
const BARRE_H: i32 = 46;
const BARRE_MARGE: i32 = 8;
const BOUTON_L: i32 = 96;
const BOUTON_H: i32 = 30;

const COULEUR_FOND: u32 = 0x0028_2828;
const COULEUR_TEXTE: u32 = 0x00F0_F0F0;
const COULEUR_TERMINER: u32 = 0x0040_A040;
const COULEUR_ANNULER: u32 = 0x0050_50A0;

/// Ce que la barre et le fil se disent, sans verrou.
#[derive(Default)]
struct Partage {
    /// « Terminer » cliqué (ou plafond atteint) : le fil livre ce qu'il a.
    terminer: AtomicBool,
    /// « Annuler » cliqué : le fil jette tout.
    annuler: AtomicBool,
    /// La hauteur actuelle de l'image bâtie, pour la barre.
    lignes: AtomicUsize,
    /// Le nombre de photos que l'assembleur n'a pas su raccorder.
    perdues: AtomicUsize,
    /// Le plafond est atteint.
    plein: AtomicBool,
}

struct Session {
    barre: HWND,
    zone: RECT,
    partage: Arc<Partage>,
    resultat: Receiver<Result<Vec<u8>, String>>,
    /// Un dessin déjà demandé pour cette hauteur : la barre ne se repeint que si ça change.
    affiche: usize,
    /// Le départ : pendant la première seconde, la fenêtre qu'on photographie est remise devant (voir `avancer`).
    debut: Instant,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// La barre est dans un thread-local de la fenêtre : le `wndproc` n'a que `partage` à joindre.
    static PARTAGE_BARRE: RefCell<Option<Arc<Partage>>> = const { RefCell::new(None) };
}

thread_local! {
    /// La prochaine zone choisie (`Resultat::Zone`) est pour ICI, pas pour l'enregistreur.
    static ATTENTE_ZONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// La prochaine sélection de zone démarrera une capture défilante.
pub fn attendre_une_zone() {
    ATTENTE_ZONE.with(|a| a.set(true));
}

/// ⛔ À appeler avant TOUTE autre demande de sélection : une sélection annulée laisserait sinon le drapeau levé, et la
/// zone choisie pour l'enregistreur déclencherait une capture défilante.
pub fn oublier_l_attente() {
    ATTENTE_ZONE.with(|a| a.set(false));
}

/// Vrai (une seule fois) si la zone qui vient d'être choisie est pour la capture défilante.
pub fn prendre_l_attente() -> bool {
    ATTENTE_ZONE.with(|a| a.replace(false))
}

/// Vrai tant qu'une capture défilante est ouverte.
pub fn est_en_cours() -> bool {
    SESSION.with(|s| s.try_borrow().map_or(true, |s| s.is_some()))
}

/// Démarre : `zone` en pixels PHYSIQUES d'écran. Sans effet si une capture défilante est déjà ouverte.
pub fn demarrer(zone: RECT) {
    if est_en_cours() {
        return;
    }
    let (largeur, hauteur) = (zone.right - zone.left, zone.bottom - zone.top);
    if largeur < 8 || hauteur < 8 {
        crate::diag!("[defilante] zone trop petite : {largeur}×{hauteur}");
        return;
    }
    let Some(barre) = creer_barre(zone) else { return };
    let partage = Arc::new(Partage::default());
    PARTAGE_BARRE.with(|p| *p.borrow_mut() = Some(Arc::clone(&partage)));
    let (tx, resultat) = mpsc::channel();
    let fil = Arc::clone(&partage);
    std::thread::spawn(move || {
        let _ = tx.send(travailler(zone, &fil));
    });
    SESSION.with(|s| *s.borrow_mut() = Some(Session { barre, zone, partage, resultat, affiche: usize::MAX, debut: Instant::now() }));
    // ⛔ La fermeture du sélecteur de zone redonne l'activation à la dernière fenêtre ACTIVE (Claude Code, un terminal…),
    // qui monte devant la page qu'on photographie : sa fenêtre ET son ombre entreraient dans les photos.
    crate::win32::capture_ecran::rendre_le_premier_plan();
    crate::diag!("[defilante] démarrée : {largeur}×{hauteur} à {},{}", zone.left, zone.top);
}

/// À appeler à chaque frame : rafraîchit la barre, et rend le PNG fini (`Ok`) ou l'échec (`Err`) — **une seule fois**.
/// Une capture annulée ne rend rien.
pub fn avancer() -> Option<Result<(Vec<u8>, RECT), String>> {
    let fin = SESSION.with(|s| {
        let mut s = s.try_borrow_mut().ok()?;
        let session = s.as_mut()?;
        // Windows réactive parfois l'ancienne fenêtre quelques images APRÈS la fermeture du sélecteur : on remet la bonne
        // devant pendant la première seconde seulement (au-delà, c'est l'utilisateur qui décide de ce qui est actif).
        if session.debut.elapsed() < Duration::from_millis(1200) {
            crate::win32::capture_ecran::rendre_le_premier_plan();
        }
        let lignes = session.partage.lignes.load(Ordering::Relaxed);
        if lignes != session.affiche {
            session.affiche = lignes;
            let _ = unsafe { InvalidateRect(Some(session.barre), None, false) };
        }
        match session.resultat.try_recv() {
            Err(TryRecvError::Empty) => None,
            Ok(r) => Some((r, session.zone, session.partage.annuler.load(Ordering::Relaxed))),
            Err(TryRecvError::Disconnected) => Some((Err("la capture défilante s'est arrêtée sans résultat".into()), session.zone, false)),
        }
    });
    let (resultat, zone, annulee) = fin?;
    // Le fil a fini : la barre se ferme, la session aussi.
    if let Some(session) = SESSION.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take())) {
        let _ = unsafe { DestroyWindow(session.barre) };
    }
    PARTAGE_BARRE.with(|p| *p.borrow_mut() = None);
    if annulee {
        crate::diag!("[defilante] annulée");
        return None;
    }
    Some(resultat.map(|png| (png, zone)))
}

// ---------------------------------------------------------------------------
// LE FIL DE TRAVAIL
// ---------------------------------------------------------------------------

/// Photographie, recolle, encode. Rend le PNG, ou le message d'échec.
fn travailler(zone: RECT, partage: &Partage) -> Result<Vec<u8>, String> {
    let (largeur, hauteur) = ((zone.right - zone.left) as usize, (zone.bottom - zone.top) as usize);
    let mut surface = Surface::nouvelle(largeur as i32, hauteur as i32).ok_or("mémoire graphique insuffisante pour la zone")?;
    let plafond = PLAFOND_LIGNES.min(PLAFOND_PIXELS / largeur).max(hauteur);
    let mut assembleur = Assembleur::nouveau(largeur, hauteur, plafond);
    let (mut photos, mut raccordees) = (0usize, 0usize);
    let mut prochaine = Instant::now();
    let dossier_diag = preparer_le_dossier_de_diagnostic();
    let mut sauvees = 0usize;
    loop {
        if partage.annuler.load(Ordering::Relaxed) {
            return Err("annulée".into());
        }
        if partage.terminer.load(Ordering::Relaxed) {
            break;
        }
        let attente = prochaine.saturating_duration_since(Instant::now());
        if !attente.is_zero() {
            std::thread::sleep(attente.min(Duration::from_millis(20)));
            continue;
        }
        prochaine = Instant::now() + PERIODE;
        if !crate::win32::capture_ecran::copier_ecran_silencieux(&surface, zone.left, zone.top, largeur as i32, hauteur as i32) {
            return Err("la photo de l'écran a échoué".into());
        }
        photos += 1;
        match assembleur.ajouter(surface.octets(largeur * hauteur * 4)) {
            Etape::Premiere => raccordees += 1,
            Etape::Decale(dy) => {
                raccordees += 1;
                if let Some(d) = &dossier_diag {
                    journal_diag(d, &format!("photo {photos} : decalage {dy}"));
                }
            }
            Etape::Identique => {}
            Etape::Perdu => {
                partage.perdues.fetch_add(1, Ordering::Relaxed);
                // Les premières photos perdues sont gardées, avec leur référence : c'est la seule façon de voir POURQUOI
                // le recollage a décroché sur une vraie page.
                // ⭐ Les DERNIÈRES, en anneau : les premières perdues sont presque toujours des photos d'une page encore
                // immobile (MESURÉ), le décrochage qui nous intéresse vient après.
                if let Some(d) = &dossier_diag {
                    sauvees += 1;
                    let rang = (sauvees - 1) % PHOTOS_PERDUES_GARDEES + 1;
                    sauver_une_perdue(d, rang, surface.octets(largeur * hauteur * 4), assembleur.derniere_raccordee(), largeur, hauteur);
                    journal_diag(d, &format!("photo {photos} perdue (n°{sauvees}, fichier {rang}) : {}", assembleur.raison_du_dernier_echec()));
                }
            }
            Etape::Plein => {
                partage.plein.store(true, Ordering::Relaxed);
                partage.terminer.store(true, Ordering::Relaxed);
            }
        }
        partage.lignes.store(assembleur.lignes_actuelles(), Ordering::Relaxed);
    }
    crate::diag!(
        "[defilante] {photos} photo(s), {raccordees} raccordée(s), {} perdue(s), plafond atteint : {}",
        partage.perdues.load(Ordering::Relaxed),
        partage.plein.load(Ordering::Relaxed)
    );
    let jonctions = assembleur.jonctions().to_vec();
    let (bgra, lignes) = assembleur.terminer().ok_or("aucune photo prise")?;
    if let Some(d) = &dossier_diag {
        for ligne in analyser_les_jonctions(&bgra, largeur, lignes, &jonctions) {
            journal_diag(d, &ligne);
        }
    }
    encoder_png(&bgra, largeur, lignes)
}

/// Combien de photos perdues (avec leur référence) sont écrites sur le disque pour le diagnostic.
const PHOTOS_PERDUES_GARDEES: usize = 4;

/// `%TEMP%\neuradesk_defilante_diag`, vidé à chaque capture défilante. ⚠️ Ce sont des photos de l'écran : elles ne
/// quittent jamais l'ordinateur, et la capture suivante les efface.
fn preparer_le_dossier_de_diagnostic() -> Option<std::path::PathBuf> {
    let dossier = std::env::temp_dir().join("neuradesk_defilante_diag");
    let _ = std::fs::remove_dir_all(&dossier);
    std::fs::create_dir_all(&dossier).ok()?;
    Some(dossier)
}

/// **MESURE DES JONCTIONS** (diagnostic, chiffres seulement) : à chaque jonction, de combien la luminance saute entre la
/// dernière ligne de l'ancienne photo et la première de la nouvelle, PAR RAPPORT aux sauts ordinaires de la page à cet
/// endroit. Dit si la jonction se voit partout (décalage de luminosité) ou seulement dans certaines colonnes (barre de
/// défilement, menu latéral qui change).
fn analyser_les_jonctions(bgra: &[u8], largeur: usize, hauteur: usize, jonctions: &[usize]) -> Vec<String> {
    let lum = |y: usize, x: usize| -> i32 {
        let p = &bgra[(y * largeur + x) * 4..(y * largeur + x) * 4 + 4];
        (i32::from(p[2]) * 3 + i32::from(p[1]) * 6 + i32::from(p[0])) / 10
    };
    let mut sortie = Vec::new();
    for (rang, &j) in jonctions.iter().enumerate().take(24) {
        if j < 8 || j + 8 >= hauteur {
            continue;
        }
        let mut en_exces: Vec<usize> = Vec::new();
        let mut somme_exces = 0i64;
        for x in 0..largeur {
            let saut = (lum(j, x) - lum(j - 1, x)).abs();
            let ordinaire = ((2..8).map(|k| (lum(j + k, x) - lum(j + k - 1, x)).abs()).sum::<i32>()
                + (2..8).map(|k| (lum(j - k, x) - lum(j - k - 1, x)).abs()).sum::<i32>())
                / 12;
            if saut - ordinaire > 12 {
                en_exces.push(x);
                somme_exces += i64::from(saut - ordinaire);
            }
        }
        let resume = match (en_exces.first(), en_exces.last()) {
            (Some(a), Some(b)) => format!("{} colonnes sur {largeur} (de {a} a {b}), exces moyen {}", en_exces.len(), somme_exces / en_exces.len() as i64),
            _ => "aucune colonne en exces".to_string(),
        };
        sortie.push(format!("jonction {rang} a la ligne {j} : {resume}"));
    }
    sortie
}

/// Une ligne de plus dans `etapes.txt` : ce qui s'est passé photo par photo (aucune image, aucun texte de la page).
fn journal_diag(dossier: &std::path::Path, ligne: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dossier.join("etapes.txt")) {
        let _ = writeln!(f, "{ligne}");
    }
}

fn sauver_une_perdue(dossier: &std::path::Path, n: usize, nouvelle: &[u8], reference: &[u8], largeur: usize, hauteur: usize) {
    for (nom, octets) in [("nouvelle", nouvelle), ("reference", reference)] {
        if let Ok(png) = encoder_png(octets, largeur, hauteur) {
            let _ = std::fs::write(dossier.join(format!("perdue{n}_{nom}.png")), png);
        }
    }
    crate::diag!("[defilante] photo perdue n°{n} gardee dans {}", dossier.display());
}

/// BGRA (alpha à 0 : GDI ne le remplit pas) → PNG RVBA opaque.
fn encoder_png(bgra: &[u8], largeur: usize, hauteur: usize) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for p in bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    let image = image::RgbaImage::from_raw(largeur as u32, hauteur as u32, rgba).ok_or("image incohérente")?;
    let mut sortie = std::io::Cursor::new(Vec::new());
    image.write_to(&mut sortie, image::ImageFormat::Png).map_err(|e| format!("PNG non encodable : {e}"))?;
    Ok(sortie.into_inner())
}

// ---------------------------------------------------------------------------
// LA BARRE
// ---------------------------------------------------------------------------

/// Où poser la barre (en pixels d'écran) : au-dessus de la zone s'il y a la place, sinon en dessous, sinon en haut de
/// l'écran de la zone — dans la zone, alors, la fenêtre étant exclue des captures. Pure, donc testable.
fn place_de_la_barre(zone: RECT, ecran: RECT, largeur: i32, hauteur: i32, marge: i32) -> (i32, i32) {
    let centre = (zone.left + zone.right) / 2;
    let x = (centre - largeur / 2).clamp(ecran.left, (ecran.right - largeur).max(ecran.left));
    if zone.top - ecran.top >= hauteur + 2 * marge {
        (x, zone.top - hauteur - marge)
    } else if ecran.bottom - zone.bottom >= hauteur + 2 * marge {
        (x, zone.bottom + marge)
    } else {
        (x, ecran.top + marge)
    }
}

fn rect_bouton(client: RECT, dpi: i32, rang_depuis_la_droite: i32) -> RECT {
    let (l, h) = (BOUTON_L * dpi / 96, BOUTON_H * dpi / 96);
    let marge = BARRE_MARGE * dpi / 96;
    let droite = client.right - marge - rang_depuis_la_droite * (l + marge);
    let haut = (client.bottom - client.top - h) / 2;
    RECT { left: droite - l, top: haut, right: droite, bottom: haut + h }
}

fn dans(p: POINT, r: RECT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

fn creer_barre(zone: RECT) -> Option<HWND> {
    static CLASSE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        CLASSE.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                lpszClassName: w!("NeuraDeskCaptureDefilante"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("NeuraDeskCaptureDefilante"),
            w!("NeuraDesk — Capture défilante"),
            WS_POPUP,
            0,
            0,
            BARRE_L,
            BARRE_H,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| crate::diag!("[defilante] CreateWindowExW a échoué : {e}"))
        .ok()?;
        // ⛔ TOUJOURS exclue des captures — même si le réglage « interface capturable » est actif : cette barre est un
        // OUTIL, elle n'a rien à faire dans l'image qu'elle fabrique.
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let (largeur, hauteur) = (BARRE_L * dpi / 96, BARRE_H * dpi / 96);
        let centre = POINT { x: (zone.left + zone.right) / 2, y: (zone.top + zone.bottom) / 2 };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(centre, MONITOR_DEFAULTTONEAREST), &mut info);
        let (x, y) = place_de_la_barre(zone, info.rcMonitor, largeur, hauteur, BARRE_MARGE * dpi / 96);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, largeur, hauteur, SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Some(hwnd)
    }
}

fn peindre(hwnd: HWND, hdc: HDC) {
    let (lignes, perdues, plein) = PARTAGE_BARRE.with(|p| {
        p.borrow().as_ref().map_or((0, 0, false), |p| {
            (p.lignes.load(Ordering::Relaxed), p.perdues.load(Ordering::Relaxed), p.plein.load(Ordering::Relaxed))
        })
    });
    unsafe {
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let fond = CreateSolidBrush(COLORREF(COULEUR_FOND));
        FillRect(hdc, &client, fond);
        let _ = DeleteObject(fond.into());
        let police = CreateFontW(
            -(14 * dpi / 96),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            (DEFAULT_PITCH.0 as u32) | (FF_DONTCARE.0 as u32),
            w!("Segoe UI"),
        );
        let ancienne = SelectObject(hdc, police.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(COULEUR_TEXTE));
        let terminer = rect_bouton(client, dpi, 1);
        let annuler = rect_bouton(client, dpi, 0);
        let mut texte_rc = RECT { left: BARRE_MARGE * dpi / 96, top: 0, right: terminer.left - BARRE_MARGE * dpi / 96, bottom: client.bottom };
        let etat = if plein { "limite atteinte" } else { "défilez la page à la main" };
        let perdues_txt = if perdues > 0 { format!("  ·  {perdues} perdue(s)") } else { String::new() };
        let mut texte: Vec<u16> = format!("{etat}  ·  {lignes} px{perdues_txt}").encode_utf16().collect();
        DrawTextW(hdc, &mut texte, &mut texte_rc, DT_SINGLELINE | DT_VCENTER);
        for (rc, couleur, libelle) in [(terminer, COULEUR_TERMINER, "Terminer"), (annuler, COULEUR_ANNULER, "Annuler")] {
            let pinceau = CreateSolidBrush(COLORREF(couleur));
            FillRect(hdc, &rc, pinceau);
            let _ = DeleteObject(pinceau.into());
            let mut l: Vec<u16> = libelle.encode_utf16().collect();
            let mut r = rc;
            DrawTextW(hdc, &mut l, &mut r, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
        }
        SelectObject(hdc, ancienne);
        let _ = DeleteObject(police.into());
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            peindre(hwnd, hdc);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let p = POINT { x: (lparam.0 & 0xFFFF) as u16 as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32 };
            let mut client = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut client) };
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
            PARTAGE_BARRE.with(|s| {
                let Ok(s) = s.try_borrow() else { return };
                let Some(partage) = s.as_ref() else { return };
                if dans(p, rect_bouton(client, dpi, 1)) {
                    partage.terminer.store(true, Ordering::Relaxed);
                } else if dans(p, rect_bouton(client, dpi, 0)) {
                    partage.annuler.store(true, Ordering::Relaxed);
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    let _ = wparam;
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

// ---------------------------------------------------------------------------
// LE LEVIER DE TEST (`NEURADESK_DEBUG_DEFILANTE=<chemin du PNG>`)
// ---------------------------------------------------------------------------
//
// Sans entrée simulée (règle du projet), on ne peut pas faire défiler la page d'un tiers. Le levier ouvre donc UNE
// FENÊTRE À NOUS, qui se REPEINT toute seule avec un décalage croissant (comme une page qui défile), lance la vraie
// capture défilante sur elle, la termine à la fin du défilement, et écrit le PNG recollé à `chemin`.
// Rien n'est cliqué, rien n'est injecté : seule la peinture est pilotée.

mod essai {
    use super::*;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer, WM_TIMER};

    const L: i32 = 420;
    const H: i32 = 360;
    /// Pas de défilement (volontairement pas un multiple de la hauteur des bandes).
    const PAS: i32 = 13;
    const DEFILEMENT_TOTAL: i32 = 1300;
    const BANDE: i32 = 4;

    thread_local! {
        static OFFSET: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    }

    /// Couleur de la bande absolue `b` : pseudo-aléatoire, donc sans ambiguïté de recollage.
    fn couleur(b: i32) -> u32 {
        let mut h = (b as u32).wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h & 0x00FF_FFFF
    }

    pub fn fenetre() -> Option<(HWND, RECT)> {
        static CLASSE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            CLASSE.get_or_init(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(proc_essai),
                    hInstance: instance,
                    lpszClassName: w!("NeuraDeskEssaiDefilement"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
            });
            let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("NeuraDeskEssaiDefilement"), w!("essai"), WS_POPUP, 200, 150, L, H, None, None, Some(instance), None).ok()?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetTimer(Some(hwnd), 1, 60, None);
            let mut coin = POINT { x: 0, y: 0 };
            let _ = ClientToScreen(hwnd, &mut coin);
            Some((hwnd, RECT { left: coin.x, top: coin.y, right: coin.x + L, bottom: coin.y + H }))
        }
    }

    pub fn fini() -> bool {
        OFFSET.with(|o| o.get()) >= DEFILEMENT_TOTAL
    }

    pub fn fermer(hwnd: HWND) {
        let _ = unsafe { DestroyWindow(hwnd) };
    }

    unsafe extern "system" fn proc_essai(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_TIMER => {
                OFFSET.with(|o| o.set((o.get() + PAS).min(DEFILEMENT_TOTAL)));
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                if fini() {
                    let _ = unsafe { KillTimer(Some(hwnd), 1) };
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                let decalage = OFFSET.with(|o| o.get());
                let (premiere, derniere) = (decalage / BANDE, (decalage + H) / BANDE + 1);
                for b in premiere..=derniere {
                    let y = b * BANDE - decalage;
                    // Des blocs de 30 px, chacun d'une couleur propre à (bande, colonne) : une ligne n'est JAMAIS uniforme.
                    for colonne in 0..L / 30 + 1 {
                        let rc = RECT { left: colonne * 30, top: y, right: ((colonne + 1) * 30).min(L), bottom: y + BANDE };
                        let pinceau = unsafe { CreateSolidBrush(COLORREF(couleur(b * 64 + colonne))) };
                        unsafe { FillRect(hdc, &rc, pinceau) };
                        let _ = unsafe { DeleteObject(pinceau.into()) };
                    }
                }
                let _ = unsafe { EndPaint(hwnd, &ps) };
                return LRESULT(0);
            }
            _ => {}
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

struct Essai {
    fenetre: HWND,
    debut: Instant,
    lancee: bool,
    termine_a: Option<Instant>,
}

thread_local! {
    static ESSAI: RefCell<Option<Essai>> = const { RefCell::new(None) };
    static ESSAI_INIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Le chemin du PNG à écrire quand le levier est actif.
pub fn chemin_de_l_essai() -> Option<String> {
    std::env::var("NEURADESK_DEBUG_DEFILANTE").ok().filter(|c| !c.is_empty())
}

/// Pilote le levier, une fois par frame : ouvre la fenêtre, lance la capture, la termine. Sans effet sans la variable.
pub fn essai_pas() {
    if chemin_de_l_essai().is_none() {
        return;
    }
    if !ESSAI_INIT.with(|i| i.replace(true)) {
        if let Some((fenetre, _)) = essai::fenetre() {
            ESSAI.with(|e| *e.borrow_mut() = Some(Essai { fenetre, debut: Instant::now(), lancee: false, termine_a: None }));
        }
        return;
    }
    ESSAI.with(|e| {
        let mut e = e.borrow_mut();
        let Some(essai) = e.as_mut() else { return };
        if !essai.lancee && essai.debut.elapsed() > Duration::from_millis(400) {
            // La zone = tout le client de la fenêtre d'essai, relue (elle ne bouge pas).
            let mut coin = POINT { x: 0, y: 0 };
            let _ = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(essai.fenetre, &mut coin) };
            demarrer(RECT { left: coin.x, top: coin.y, right: coin.x + 420, bottom: coin.y + 360 });
            essai.lancee = true;
        }
        if essai.lancee && essai::fini() && essai.termine_a.is_none() {
            essai.termine_a = Some(Instant::now() + Duration::from_millis(500));
        }
        if let Some(a) = essai.termine_a {
            if Instant::now() >= a {
                // Même effet que le clic sur « Terminer ».
                PARTAGE_BARRE.with(|p| {
                    if let Some(p) = p.borrow().as_ref() {
                        p.terminer.store(true, Ordering::Relaxed);
                    }
                });
                essai::fermer(essai.fenetre);
                *e = None;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, rt: i32, b: i32) -> RECT {
        RECT { left: l, top: t, right: rt, bottom: b }
    }

    #[test]
    fn la_barre_se_pose_au_dessus_de_la_zone_quand_il_y_a_la_place() {
        let ecran = r(0, 0, 1920, 1080);
        let (x, y) = place_de_la_barre(r(400, 300, 1000, 900), ecran, 560, 46, 8);
        assert_eq!((x, y), (700 - 280, 300 - 46 - 8));
    }

    #[test]
    fn faute_de_place_au_dessus_elle_se_pose_en_dessous() {
        let ecran = r(0, 0, 1920, 1080);
        let (_, y) = place_de_la_barre(r(400, 20, 1000, 900), ecran, 560, 46, 8);
        assert_eq!(y, 900 + 8);
    }

    #[test]
    fn une_zone_plein_ecran_met_la_barre_en_haut_de_l_ecran_dans_la_zone() {
        let ecran = r(0, 0, 1920, 1080);
        let (x, y) = place_de_la_barre(ecran, ecran, 560, 46, 8);
        assert_eq!((x, y), (960 - 280, 8));
    }

    #[test]
    fn la_barre_ne_sort_pas_de_l_ecran_a_droite_ni_a_gauche() {
        let ecran = r(0, 0, 1920, 1080);
        let (x, _) = place_de_la_barre(r(1800, 300, 1920, 900), ecran, 560, 46, 8);
        assert_eq!(x, 1920 - 560);
        let (x, _) = place_de_la_barre(r(0, 300, 100, 900), ecran, 560, 46, 8);
        assert_eq!(x, 0);
    }

    #[test]
    fn sur_un_second_ecran_a_gauche_les_coordonnees_negatives_tiennent() {
        let ecran = r(-1920, 0, 0, 1080);
        let (x, y) = place_de_la_barre(r(-1500, 200, -900, 800), ecran, 560, 46, 8);
        assert_eq!((x, y), (-1200 - 280, 200 - 54));
    }

    #[test]
    fn les_deux_boutons_sont_distincts_et_dans_la_barre() {
        let client = r(0, 0, 560, 46);
        let (t, a) = (rect_bouton(client, 96, 1), rect_bouton(client, 96, 0));
        assert!(t.right < a.left, "« Terminer » à gauche de « Annuler »");
        assert!(a.right <= 560 && t.left > 0);
        assert!(dans(POINT { x: a.left + 2, y: 20 }, a) && !dans(POINT { x: a.left + 2, y: 20 }, t));
    }

    #[test]
    fn l_encodage_met_l_alpha_a_opaque_et_remet_les_canaux_dans_l_ordre() {
        // Un pixel BGRA (b=10, v=20, r=30, a=0 comme GDI le laisse) → RVBA (30, 20, 10, 255).
        let png = encoder_png(&[10, 20, 30, 0, 10, 20, 30, 0], 2, 1).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (2, 1));
        assert_eq!(image.get_pixel(0, 0).0, [30, 20, 10, 255]);
    }
}
