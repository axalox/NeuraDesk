//! **Panneau d'aperçus vivants des fenêtres** — DEMANDE EXPLICITE : « je
//! voudrais avoir plusieurs fenêtres réduites d'une taille ajustable dans les
//! réglages qui affichent le contenu des fenêtres du programme ouvert pour
//! pouvoir choisir quelle fenêtre du programme j'ouvre ou fait basculer ».
//!
//! Apparaît au **survol** de l'icône d'une application ouverte (comme les
//! aperçus de la barre des tâches Windows) : une vignette vivante par fenêtre,
//! cliquable pour activer celle-là. Le clic sur l'icône elle-même garde son
//! geste — mettre au premier plan, ou passer à la fenêtre suivante s'il y en a
//! plusieurs.
//!
//! **UNE SEULE fenêtre suffit** — le seuil de deux fenêtres qui existait ici a
//! été RETIRÉ : DEMANDE EXPLICITE, après avoir constaté que l'aperçu manquait
//! pour la plupart des applications (une seule fenêtre ouverte, c'est le cas
//! ordinaire). Windows fait de même : son aperçu de la barre des tâches
//! apparaît même pour une fenêtre unique.
//!
//! **Fenêtre À PART, pas un popup CEF.** L'infobulle (`win32::tooltip`) est le
//! gabarit le plus proche et fournit tout le matériel — topmost, sans prise de
//! focus, swapchain et `QuadRenderer` propres, coins arrondis par région,
//! positionnement borné au moniteur, fond flouté recapturé — mais deux écarts
//! imposent un module neuf plutôt qu'une généralisation :
//!
//! 1. l'infobulle est `WS_EX_TRANSPARENT` (insensible à la souris, exprès : elle
//!    ne doit jamais intercepter un clic destiné au dock) alors que ce panneau
//!    doit être CLIQUABLE — et ce style se pose à l'enregistrement de la CLASSE,
//!    pas par appel ;
//! 2. elle ne dessine qu'UNE texture en mode « glyphe », qui FORCE le blanc :
//!    une vignette y perdrait ses couleurs (`new_textured`, pas `new_glyph`).
//!
//! Le contenu des vignettes vient de `win32::wgc` (Windows.Graphics.Capture) —
//! voir sa doc de module, qui porte les mesures ayant validé la voie. Celui
//! d'une fenêtre RÉDUITE, que WGC ne livre pas, vient de `win32::apercu_reduit`.

use std::cell::RefCell;

use crate::win32::apercu_reduit::{self, choisir_source, Miniature, Source};
use crate::win32::glisser_apercu;
use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetWindowLongPtrW, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW,
    SC_CLOSE, WM_SYSCOMMAND,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE,
    HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::gfx::{backdrop, text, GfxDevice, QuadBatch, QuadInstance, QuadRenderer, SwapChain, Texture};
use crate::win32::menu;
use crate::win32::tooltip::monitor_bounds;
use crate::win32::wgc::CaptureSession;

/// Nombre maximal de vignettes. Plafond DUR : chaque vignette est une session de
/// capture, donc un moteur de capture et une copie GPU par frame à la
/// résolution SOURCE de la fenêtre. Au-delà, le coût n'est plus justifiable pour
/// un panneau qui ne vit que quelques secondes.
/// Durée par DÉFAUT du fondu d'apparition et de disparition du panneau (voir
/// `tick`) — DEMANDE EXPLICITE : « ajouter un effet de fondu […] », puis « l'effet
/// de fondu est trop rapide, donnes moi la possibilité de régler sa vitesse ».
/// La valeur de départ a donc été relevée : elle était de 160 ms.
pub const DEFAULT_FADE_MS: f32 = 300.0;
/// Bornes du curseur « Durée du fondu » des Réglages. Le minimum garde le fondu
/// perceptible (en dessous, il se lit comme un saut) ; le maximum reste court
/// devant un survol, sans quoi le panneau mettrait plus de temps à apparaître
/// qu'il n'en met à disparaître.
pub const MIN_FADE_MS: f32 = 0.0;
pub const MAX_FADE_MS: f32 = 1200.0;

thread_local! {
    /// Durée du fondu, en millisecondes — réglable dans les Réglages. Même
    /// mécanisme que `ui::dock::hover_scale` : une cellule lue par `tick` et
    /// bornée par son accesseur, plutôt qu'un champ de `PreviewPanel` qui
    /// obligerait le panneau Réglages à traverser `SettingsRefs`.
    static FADE_MS: std::cell::Cell<f32> = const { std::cell::Cell::new(DEFAULT_FADE_MS) };
}

/// Durée actuelle du fondu, en millisecondes — voir `FADE_MS`.
pub fn fade_ms() -> f32 {
    FADE_MS.with(std::cell::Cell::get)
}

/// Change la durée du fondu, bornée à [`MIN_FADE_MS`, `MAX_FADE_MS`] — le
/// BORNAGE est ici, comme `ui::dock::set_hover_scale`, pour qu'un fichier de
/// configuration corrompu ne puisse pas figer le panneau à l'opacité zéro.
pub fn set_fade_ms(ms: f32) {
    FADE_MS.with(|cell| cell.set(ms.clamp(MIN_FADE_MS, MAX_FADE_MS)));
}

pub const MAX_CELLS: usize = 6;
/// Taille par défaut d'une vignette (largeur, en pixels) — voir
/// `PreviewPanel::set_thumb_width`, réglable dans les Réglages.
pub const DEFAULT_THUMB_WIDTH: f32 = 240.0;
/// Bornes du curseur « taille des vignettes » des Réglages — DEMANDE EXPLICITE :
/// « je voudrais que la valeur max dans le curseur de la taille des aperçus soit
/// triplée » (480 -> 1440).
pub const MIN_THUMB_WIDTH: f32 = 120.0;
pub const MAX_THUMB_WIDTH: f32 = 1440.0;

/// Taille plancher d'une cellule quand le panneau ne tient pas sur le moniteur :
/// en dessous, la vignette ne montrerait plus rien d'utile (voir `fit_cell_width`).
const MIN_FIT_CELL_WIDTH: f32 = 96.0;

/// Où poser le panneau par rapport à l'icône survolée, **et comment ranger les
/// vignettes** — DEMANDE EXPLICITE : « les aperçus s'affichant à la vertical dans
/// le cas où l'icône du programme est dans une barre verticale et à l'horizontal
/// dans le cas où l'icône est dans une barre horizontale ».
///
/// Déduit par l'appelant de la BARRE qui porte l'icône (`Dock::icon_side`),
/// exactement comme `win32::tooltip::Anchor` l'est pour les infobulles — et pour
/// la même raison : le panneau doit s'écarter de la barre, jamais la recouvrir.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Icône de la barre du HAUT : vignettes en RANGÉE, sous l'icône.
    Below,
    /// Icône de la barre du BAS : vignettes en RANGÉE, AU-DESSUS de l'icône —
    /// le panneau s'écarte toujours de sa barre, et celle-ci est en bas de
    /// l'écran, donc la place est au-dessus (voir `show`).
    Above,
    /// Icône de la barre de GAUCHE : vignettes en COLONNE, à droite de l'icône.
    RightOf,
    /// Icône de la barre de DROITE : vignettes en COLONNE, à gauche de l'icône.
    LeftOf,
}

impl Placement {
    /// Vrai pour une barre LATÉRALE : les vignettes s'empilent alors
    /// verticalement.
    fn is_vertical(self) -> bool {
        !matches!(self, Placement::Below | Placement::Above)
    }
}

/// Marge intérieure du panneau et écart entre deux vignettes.
const PADDING: f32 = 10.0;
const CELL_GAP: f32 = 8.0;
/// Rayon des coins des vignettes (le panneau lui-même suit le rayon des menus).
/// `rayon_controle` du style actif (`ui::style`, 6 px pour « NeuraDesk »).
fn thumb_radius() -> f32 {
    crate::ui::style::rayon_controle()
}
/// Écart entre une vignette et son titre.
const TITLE_GAP: f32 = 4.0;
/// Écart entre l'icône survolée et le panneau.
const GAP: f32 = 12.0;
/// Opacité de la surbrillance de la cellule survolée.
const HOVER_ALPHA: f32 = 0.22;
/// Le rouge du bouton « Fermer » de Windows.
const CLOSE_COLOR: [f32; 4] = [0.77, 0.17, 0.11, 1.0];
/// Couleur des titres et de la surbrillance. Suit le mode clair (voir `ui::color::menu_fg`) : le fond, teinté par
/// l'accent des menus, y devient une surface claire.
fn title_color() -> [f32; 3] {
    crate::ui::color::menu_fg()
}

thread_local! {
    /// Fenêtre cliquée, déposée par le wndproc et vidée par `app::run` : le
    /// wndproc n'a pas accès à l'état du panneau, d'où ce relais (même famille
    /// que `cef_popup::drain_actions`, en plus court).
    static CLICKED: RefCell<Option<HWND>> = const { RefCell::new(None) };
    /// Rectangles cliquables COURANTS (coordonnées FENÊTRE du panneau) avec la
    /// fenêtre qu'ils activent. Remplis à chaque rendu.
    static HIT_CELLS: RefCell<Vec<([f32; 4], HWND)>> = const { RefCell::new(Vec::new()) };
    /// Fermeture demandée depuis un chemin qui n'a PAS accès à l'instance —
    /// voir `request_hide`. Un drapeau plutôt qu'un `ShowWindow` direct : c'est
    /// `app::run` qui doit refermer l'état (sessions, cellules) en même temps
    /// que la fenêtre, sinon la machine à états croirait le panneau encore
    /// ouvert.
    static HIDE_REQUESTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Demande la fermeture du panneau — voir `HIDE_REQUESTED`. Appelée par
/// `app::hide_overlay_windows`, qui masque tous les menus et doit masquer
/// celui-ci comme les autres.
pub fn request_hide() {
    HIDE_REQUESTED.with(|flag| flag.set(true));
}

/// La demande de fermeture en attente, s'il y en a une.
pub fn take_hide_request() -> bool {
    HIDE_REQUESTED.with(|flag| flag.replace(false))
}

thread_local! {
    static CLIC_DROIT: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
    /// Les croix de fermeture AFFICHÉES, avec la fenêtre que chacune ferme.
    static HIT_CROIX: RefCell<Vec<([f32; 4], HWND)>> = const { RefCell::new(Vec::new()) };
    /// La fenêtre dont la croix a reçu l'appui du bouton, en attente du relâchement.
    static APPUI_CROIX: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
}

/// La fenêtre dont l'aperçu vient de recevoir un clic droit, une seule fois.
pub fn take_right_clicked_window() -> Option<HWND> {
    CLIC_DROIT.with(std::cell::Cell::take)
}

/// La fenêtre désignée par un clic depuis le dernier appel — à activer par
/// l'appelant (`appicon::focus_window`).
pub fn take_clicked_window() -> Option<HWND> {
    CLICKED.with(|c| c.borrow_mut().take())
}

/// Une fenêtre prévisualisée, vue du côté « réduite ou non ».
struct Reduction {
    hwnd: HWND,
    reduite: bool,
    /// Présente tant que la capture n'a pas d'image à montrer à sa place.
    miniature: Option<Miniature>,
}

/// Le panneau et l'état de ses vignettes.
pub struct PreviewPanel {
    hwnd: HWND,
    renderer: QuadRenderer,
    swapchain: Option<SwapChain>,
    /// Une session de capture par fenêtre prévisualisée, dans l'ordre
    /// d'affichage. **Conservées d'un rendu à l'autre** : les rouvrir à chaque
    /// frame relancerait un moteur de capture soixante fois par seconde.
    sessions: Vec<(HWND, CaptureSession)>,
    /// Les fenêtres prévisualisées, **dans l'ordre des cellules** — c'est la
    /// source de vérité de la disposition, pas la liste des sessions. Une
    /// cellule existe donc même si sa capture a échoué (fenêtre protégée) :
    /// elle reste CLIQUABLE.
    targets: Vec<(HWND, String)>,
    /// L'état réduit de chaque cible, et sa miniature DWM s'il en faut une.
    reductions: Vec<Reduction>,
    /// L'icône des programmes que ni WGC ni DWM ne montrent. `None` mémorisé :
    /// pas d'icône, inutile de la redemander à chaque image.
    icones: Vec<(HWND, Option<(Texture, f32, f32)>)>,
    /// « Fenêtre réduite », rendu une fois par taille de police.
    mention: Option<(i32, Texture, f32, f32)>,
    /// Titres rendus en bitmap, mémorisés par (texte, taille de police) — même
    /// garde-fou double que `tooltip_texture` dans `app::run`.
    titles: Vec<(String, i32, Texture, f32, f32)>,
    thumb_width: f32,
    /// Côté de l'icône ancrée, et donc sens de rangement des vignettes — voir
    /// `Placement`. Conservé pour pouvoir redessiner (`refresh`) sans que
    /// l'appelant ait à le repasser.
    placement: Placement,
    /// Rectangle FENÊTRE de la cellule survolée (voir `hover_cell`).
    hover: Option<[f32; 4]>,
    applied_region: Option<(i32, i32, u32)>,
    visible: bool,
    /// Un rendu présenté AVANT que la fenêtre soit montrée est perdu : elle
    /// apparaît blanche. Une capture qui arrive redessine et le cachait ; des
    /// fenêtres toutes réduites n'en livrent aucune.
    a_redessiner: bool,
    /// Opacité ANIMÉE du panneau (0.0 = invisible, 1.0 = pleine) — DEMANDE
    /// EXPLICITE : « ajouter un effet de fondu à l'apparition et à la disparition
    /// des fenêtres de prévisualisation ». Animée par `tick`.
    fade: f32,
    /// Opacité VISÉE : 1.0 tant que le panneau doit être là, 0.0 dès qu'il part
    /// — c'est `tick` qui décide de le cacher pour de bon quand le fondu de
    /// sortie est terminé, jamais `hide` directement.
    fade_target: f32,
    /// Dernière opacité réellement POSÉE sur la fenêtre — évite un appel Win32
    /// par frame alors que la valeur ne bouge pas.
    applied_fade: f32,
    /// Position et taille ÉCRAN du panneau — c'est ce qui permet de savoir si
    /// le curseur est dessus, donc s'il doit RESTER ouvert pendant que le
    /// pointeur va de l'icône vers lui.
    screen_rect: [f32; 4],
    /// Rectangle ÉCRAN de l'icône ancrée, conservé pour redessiner sans le
    /// recalculer (voir `refresh`).
    last_anchor: [f32; 4],
    /// Espace ENTRE les barres, en pixels écran `[gauche, haut, droite, bas]` :
    /// le panneau n'en sort jamais.
    libre: [f32; 4],
    /// La croix de fermeture, rendue une fois par taille de police.
    croix: Option<(i32, Texture, f32, f32)>,
}

impl PreviewPanel {
    pub fn new(gfx: &GfxDevice) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class_name = w!("NeuraDeskPreviewWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(preview_wndproc),
                hInstance: instance,
                // Curseur standard, explicitement : sans lui la classe n'en a
                // aucun et le curseur garde la forme de la fenêtre survolée
                // précédemment.
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            // `WS_EX_TRANSPARENT` VOLONTAIREMENT ABSENT (le panneau reçoit les
            // clics). `WS_EX_NOACTIVATE` est ESSENTIEL : sans lui, cliquer une
            // vignette prendrait le focus, ce qui casserait l'invariant
            // documenté de `appicon::focus_or` (« le dock ne prend jamais le
            // focus, donc `GetForegroundWindow` reste l'application visée »).
            // `WS_EX_LAYERED` : c'est ce qui autorise `SetLayeredWindowAttributes`
            // (`LWA_ALPHA`), donc le FONDU d'apparition et de disparition — voir
            // `tick`, et `fade` pour le pourquoi d'un fondu de FENÊTRE plutôt que
            // de contenu.
            let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                w!("NeuraDesk Previews"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            )?;

            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            // Même politique de capture que le reste de l'interface — les DEUX
            // attributs ensemble, jamais l'un sans l'autre (voir sa doc).
            crate::gfx::capture_visibility::apply_to_window(hwnd);

            Ok(Self {
                hwnd,
                renderer: QuadRenderer::new(&gfx.device)?,
                swapchain: None,
                sessions: Vec::new(),
                targets: Vec::new(),
                reductions: Vec::new(),
                icones: Vec::new(),
                mention: None,
                titles: Vec::new(),
                thumb_width: DEFAULT_THUMB_WIDTH,
                placement: Placement::Below,
                hover: None,
                applied_region: None,
                visible: false,
                a_redessiner: false,
                // Voir `fade` : un panneau neuf n'est pas encore là. `applied_fade`
                // démarre à une valeur IMPOSSIBLE, pour forcer la première pose.
                fade: 0.0,
                fade_target: 0.0,
                applied_fade: -1.0,
                screen_rect: [0.0; 4],
                last_anchor: [0.0; 4],
                libre: [0.0; 4],
                croix: None,
            })
        }
    }

    /// Largeur d'une vignette — réglage « taille des vignettes » des Réglages.
    pub fn set_thumb_width(&mut self, width: f32) {
        self.thumb_width = width.clamp(MIN_THUMB_WIDTH, MAX_THUMB_WIDTH);
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Repasse au PREMIER PLAN sans bouger ni prendre le focus. `refresh` ne
    /// redessine — donc ne repositionne — que si quelque chose change : sans ce
    /// rappel, le dock agrandi ou les ombres restent devant le panneau.
    pub fn reassert_on_top(&self) {
        // Pas pendant qu'il s'éteint : il repasserait devant le menu qui le remplace.
        // Seulement si quelque chose est passé DEVANT : replacer à chaque image
        // une fenêtre déjà en tête la dispute à l'infobulle, qui clignote.
        if !self.visible || self.fade_target == 0.0 || !crate::win32::window::un_voisin_visible_devant(self.hwnd) {
            return;
        }
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Vrai si le point (coordonnées ÉCRAN) est sur le panneau — voir la doc du
    /// champ `screen_rect`.
    pub fn contains_screen_point(&self, x: i32, y: i32) -> bool {
        if !self.visible {
            return false;
        }
        // Une vignette qu'on glisse hors du panneau : il reste ouvert.
        if glisser_apercu::en_cours(self.hwnd) {
            return true;
        }
        let [px, py, pw, ph] = self.screen_rect;
        (x as f32) >= px && (x as f32) < px + pw && (y as f32) >= py && (y as f32) < py + ph
    }

    /// Affiche le panneau pour `targets` (HWND + titre), ancré à `icon_rect`
    /// (coordonnées ÉCRAN de l'icône survolée). Ouvre — ou réutilise — une
    /// session de capture par fenêtre. Ne fait rien si la liste est vide.
    /// `placement` : côté de l'icône, donc sens de rangement des vignettes —
    /// voir `Placement`.
    pub fn show(
        &mut self,
        gfx: &GfxDevice,
        icon_rect: [f32; 4],
        targets: &[(HWND, String)],
        placement: Placement,
        libre: [f32; 4],
    ) -> Result<()> {
        if targets.is_empty() {
            self.hide();
            return Ok(());
        }
        self.placement = placement;
        self.libre = libre;
        self.targets = targets.iter().take(MAX_CELLS).cloned().collect();
        // FONDU D'APPARITION (voir `fade`) : on part de transparent pour que le
        // fondu ait quelque chose à animer — mais SEULEMENT à la première
        // apparition, sinon le panneau rejouerait un fondu à chaque changement
        // d'icône survolée alors qu'il est déjà là.
        if !self.visible {
            self.fade = 0.0;
            self.applied_fade = -1.0;
            self.a_redessiner = true;
        }
        self.fade_target = 1.0;
        self.set_click_through(false);
        self.sync_sessions(gfx);
        self.layout_and_render(gfx, icon_rect)
    }

    /// Sonde les captures et redessine si quelque chose a bougé. À appeler à
    /// chaque frame tant que le panneau est visible.
    pub fn refresh(&mut self, gfx: &GfxDevice) -> Result<()> {
        if !self.visible || self.targets.is_empty() {
            return Ok(());
        }
        // Une fenêtre fermée pendant l'aperçu : la retirer de la disposition, et
        // fermer sa session. S'il ne reste plus rien à montrer, plus de panneau.
        // `IsWindowVisible` : beaucoup d'applications « fermées » se cachent dans
        // la zone de notification sans détruire leur fenêtre.
        let avant = self.targets.len();
        self.targets.retain(|(hwnd, _)| unsafe { IsWindow(Some(*hwnd)).as_bool() && IsWindowVisible(*hwnd).as_bool() });
        self.sessions.retain(|(hwnd, _)| self.targets.iter().any(|(t, _)| t == hwnd));
        if self.targets.is_empty() {
            self.hide();
            return Ok(());
        }

        // Une cellule partie impose de redessiner : sa voisine prend sa place,
        // et les rectangles cliquables d'avant viseraient la mauvaise fenêtre.
        let mut changed = self.targets.len() != avant || std::mem::take(&mut self.a_redessiner);
        changed |= self.suivre_reductions(gfx);
        for (hwnd, session) in self.sessions.iter_mut() {
            // Réduite, elle ne livre plus rien : on garde sa dernière image.
            if !unsafe { IsIconic(*hwnd) }.as_bool() {
                changed |= session.poll(&gfx.device);
            }
        }
        // Ne redessiner que si une frame est arrivée ou si la surbrillance
        // change : présenter 144 fois par seconde un contenu à 30 Hz serait du
        // gaspillage, et un swapchain flip-model conserve la dernière image.
        let hover = self.hover_cell();
        if changed || hover != self.hover {
            self.hover = hover;
            self.layout_and_render(gfx, self.last_anchor)?;
        }
        Ok(())
    }

    /// Demande la DISPARITION du panneau — qui se fait en FONDU (voir `tick`) :
    /// la fenêtre reste affichée le temps qu'elle s'éteigne, et c'est `tick` qui
    /// la cachera pour de bon, jamais cette fonction. DEMANDE EXPLICITE :
    /// « ajouter un effet de fondu à l'apparition et à la disparition des
    /// fenêtres de prévisualisation ».
    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.fade_target = 0.0;
        // INSENSIBLE À LA SOURIS DÈS MAINTENANT, pas à la fin du fondu. La
        // fenêtre reste affichée le temps de s'éteindre (délai de grâce + fondu,
        // plus d'une demi-seconde) et elle est GRANDE — vignettes à 1440 px chez
        // l'utilisateur, soit ~973×576 à côté du dock. Un clic sur le bureau
        // juste après avoir quitté le dock tombait sur ce panneau presque
        // transparent, entre deux vignettes, et ne faisait RIEN — SIGNALÉ le
        // 2026-09-26 (« je n'ai plus d'interaction avec le bureau depuis les
        // clics de souris », intermittent). `show` rend les clics au panneau.
        self.set_click_through(true);
        // Les sessions, elles, se ferment TOUT DE SUITE : le panneau peut rester
        // caché longuement, et une session qui tourne dans le vide coûte une
        // copie GPU par frame ET empêche la fenêtre source de se throttler. La
        // dernière image DÉJÀ PRÉSENTÉE suffit au fondu — rien n'est redessiné
        // pendant la disparition.
        self.sessions.clear();
        self.targets.clear();
        self.titles.clear();
        self.icones.clear();
        // Les miniatures DWM, elles, restent jusqu'à `hide_now` : elles ne sont
        // pas dans l'image présentée, et leur cellule se viderait avant le fondu.
        HIT_CELLS.with(|cells| cells.borrow_mut().clear());
        HIT_CROIX.with(|croix| croix.borrow_mut().clear());
    }

    /// Pose ou retire `WS_EX_TRANSPARENT` — voir `hide` pour le pourquoi.
    fn set_click_through(&self, click_through: bool) {
        unsafe {
            let current = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let updated = click_through_applied(current, click_through);
            if updated != current {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, updated);
            }
        }
    }

    /// Cache la fenêtre POUR DE BON — appelé par `tick` à la fin du fondu de
    /// sortie, jamais par les appelants (voir `hide`).
    fn hide_now(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
        self.reductions.clear();
    }

    /// Avance le fondu — **À APPELER À CHAQUE FRAME, même quand le panneau est
    /// caché** : c'est ce qui termine un fondu de sortie.
    ///
    /// L'opacité est celle de la FENÊTRE ENTIÈRE (`WS_EX_LAYERED` +
    /// `LWA_ALPHA`) et non de son contenu : une seule valeur à animer, aucun
    /// travail de rendu par frame, et la dernière image présentée se fond
    /// d'elle-même — exactement ce qu'il faut pendant la disparition, où plus
    /// rien n'est redessiné.
    pub fn tick(&mut self, dt: f32) {
        // Durée RÉGLABLE (voir `fade_ms`) : le pas est ce qu'il faut parcourir
        // en `dt` secondes pour faire le trajet complet en `fade_ms`.
        let step = (dt / (fade_ms().max(1.0) / 1000.0)).max(0.0);
        self.fade += (self.fade_target - self.fade).clamp(-step, step);
        if self.fade != self.applied_fade {
            self.applied_fade = self.fade;
            unsafe {
                let _ = SetLayeredWindowAttributes(
                    self.hwnd,
                    COLORREF(0),
                    (self.fade.clamp(0.0, 1.0) * 255.0).round() as u8,
                    LWA_ALPHA,
                );
            }
        }
        if self.visible && self.fade_target == 0.0 && self.fade == 0.0 {
            self.hide_now();
        }
    }

    /// La cellule survolée, s'il y en a une.
    fn hover_cell(&self) -> Option<[f32; 4]> {
        let mut point = POINT::default();
        if unsafe { GetCursorPos(&mut point) }.is_err() || !self.contains_screen_point(point.x, point.y) {
            return None;
        }
        let (x, y) = (point.x as f32 - self.screen_rect[0], point.y as f32 - self.screen_rect[1]);
        HIT_CELLS.with(|cells| {
            cells.borrow().iter().map(|(rect, _)| *rect).find(|rect| {
                x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]
            })
        })
    }

    /// Ferme les sessions devenues inutiles et ouvre les manquantes, sans
    /// toucher aux autres — pour ne pas relancer un moteur de capture à chaque
    /// frame.
    fn sync_sessions(&mut self, gfx: &GfxDevice) {
        self.sessions.retain(|(hwnd, _)| self.targets.iter().any(|(t, _)| t == hwnd));
        self.icones.retain(|(hwnd, _)| self.targets.iter().any(|(t, _)| t == hwnd));
        // `hide` a fermé les sessions : une cible sans rien à montrer repart de
        // zéro, sinon son état inchangé la laisserait vide.
        let sessions = &self.sessions;
        self.reductions.retain(|r| r.miniature.is_some() || sessions.iter().any(|(h, _)| *h == r.hwnd));
        self.suivre_reductions(gfx);
    }

    /// Accorde chaque cible à son état réduit ou non : vrai si l'un a changé.
    ///
    /// ⛔ Jamais de session OUVERTE sur une fenêtre réduite : elle ne livre rien,
    /// et garde ses tampons à la taille de l'icône une fois la fenêtre restaurée.
    fn suivre_reductions(&mut self, gfx: &GfxDevice) -> bool {
        let targets = &self.targets;
        self.reductions.retain(|r| targets.iter().any(|(t, _)| *t == r.hwnd));
        let mut change = false;
        for (hwnd, _) in targets {
            let reduite = unsafe { IsIconic(*hwnd) }.as_bool();
            let connue = self.reductions.iter().position(|r| r.hwnd == *hwnd);
            if connue.is_some_and(|i| self.reductions[i].reduite == reduite) {
                continue;
            }
            change = true;
            let i = connue.unwrap_or_else(|| {
                self.reductions.push(Reduction { hwnd: *hwnd, reduite, miniature: None });
                self.reductions.len() - 1
            });
            self.reductions[i].reduite = reduite;
            if reduite {
                self.sessions.retain(|(h, session)| h != hwnd || session.srv().is_some());
                let a_une_image = self.sessions.iter().any(|(h, _)| h == hwnd);
                if !a_une_image && self.reductions[i].miniature.is_none() {
                    self.reductions[i].miniature = Miniature::new(self.hwnd, *hwnd);
                }
            } else if !self.sessions.iter().any(|(h, _)| h == hwnd) {
                // `None` : une fenêtre protégée, qui refuse la capture — voir la
                // doc de `CaptureSession::start`.
                if let Some(session) = CaptureSession::start(&gfx.device, *hwnd) {
                    self.sessions.push((*hwnd, session));
                }
            }
        }
        change
    }

    /// Ce que montre chaque cellule, les miniatures DWM posées à leur place. Une
    /// miniature que DWM refuse de poser est lâchée : sa cellule prend l'icône.
    fn sources(&mut self, vignettes: &[[f32; 4]]) -> Vec<Source> {
        let mut sources = Vec::with_capacity(vignettes.len());
        for ((hwnd, _), vignette) in self.targets.iter().zip(vignettes) {
            let a_une_image = self.sessions.iter().any(|(h, session)| h == hwnd && session.srv().is_some());
            let mut reduite = false;
            let mut a_une_miniature = false;
            if let Some(reduction) = self.reductions.iter_mut().find(|r| r.hwnd == *hwnd) {
                reduite = reduction.reduite;
                if a_une_image {
                    // Lâchée APRÈS l'image présentée (voir `layout_and_render`).
                    a_une_miniature = reduction.miniature.is_some();
                } else if let Some(miniature) = &mut reduction.miniature {
                    match miniature.poser(*vignette) {
                        Ok(()) => a_une_miniature = true,
                        Err(e) => {
                            crate::diag!("[apercus] miniature non posee : {e:?}");
                            reduction.miniature = None;
                        }
                    }
                }
            }
            sources.push(choisir_source(reduite, a_une_image, a_une_miniature));
        }
        sources
    }

    /// Prépare les textures du repli « Fenêtre réduite » des cellules qui en ont
    /// besoin.
    fn preparer_mentions(&mut self, gfx: &GfxDevice, sources: &[Source], font_px: i32) -> Result<()> {
        if !sources.contains(&Source::Mention) {
            return Ok(());
        }
        if self.mention.as_ref().map(|(px, ..)| *px) != Some(font_px) {
            let (texture, w, h) = text::render_text(&gfx.device, "Fenêtre réduite", font_px, &crate::ui::style::police(), false)?;
            self.mention = Some((font_px, texture, w as f32, h as f32));
        }
        for ((hwnd, _), source) in self.targets.iter().zip(sources) {
            if *source != Source::Mention || self.icones.iter().any(|(h, _)| h == hwnd) {
                continue;
            }
            let icone = apercu_reduit::icone_du_programme(*hwnd).and_then(|(w, h, rgba)| {
                Texture::from_rgba(&gfx.device, w, h, &rgba).ok().map(|texture| (texture, w as f32, h as f32))
            });
            self.icones.push((*hwnd, icone));
        }
        Ok(())
    }

    /// Calcule la disposition, (re)positionne la fenêtre et dessine — en UN SEUL
    /// appel à `QuadRenderer::render`, qui commence par un
    /// `ClearRenderTargetView` : deux appels s'effaceraient l'un l'autre.
    fn layout_and_render(&mut self, gfx: &GfxDevice, icon_rect: [f32; 4]) -> Result<()> {
        self.last_anchor = icon_rect;
        let count = self.targets.len().min(MAX_CELLS);
        if count == 0 {
            self.hide();
            return Ok(());
        }

        // Géométrie : une SEULE rangée de vignettes, comme les aperçus de la
        // barre des tâches. Chaque cellule est une vignette 16/9 et son titre.
        // Le moniteur QUI PORTE l'icône survolée (une icône de barre secondaire
        // peut être sur un autre écran) : il borne à la fois la taille des
        // cellules et la position du panneau.
        let [ix, iy, iw, ih] = icon_rect;
        let (mx, my, mw, mh) = monitor_bounds((ix + iw * 0.5) as i32, (iy + ih * 0.5) as i32);
        let vertical = self.placement.is_vertical();
        let ecran = [mx as f32, my as f32, (mx + mw) as f32, (my + mh) as f32];
        let (cell_w, [box_x, box_y, box_w, box_h]) =
            poser_panneau(self.placement, icon_rect, intersection(ecran, self.libre), count, self.thumb_width);
        let font_px = title_font_px(cell_w);
        let thumb_h = (cell_w * 9.0 / 16.0).round();
        let cell_h = cell_height_for(cell_w);
        let width = (box_w.round() as u32).max(1);
        let height = (box_h.round() as u32).max(1);
        self.screen_rect = [box_x, box_y, box_w, box_h];

        unsafe {
            // `HWND_TOPMOST` réaffirmé à chaque apparition — même remarque que
            // `tooltip::show` : entre fenêtres toutes topmost (dock, popups
            // CEF), l'ordre réel dépend de qui a été positionné en dernier.
            // Déjà affiché, son rang ne bouge pas : une vignette vivante redessine
            // trente fois par seconde (voir `reassert_on_top` pour le rang).
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                box_x.round() as i32,
                box_y.round() as i32,
                width as i32,
                height as i32,
                if self.visible { SWP_NOACTIVATE | SWP_NOZORDER } else { SWP_NOACTIVATE },
            )?;
        }

        match &mut self.swapchain {
            Some(sc) => sc.resize(&gfx.device, width, height)?,
            // BitBlt, donc alpha composé par DWM — même raison que les popups
            // CEF : au repli `sans_fond` (loupe indisponible, voir
            // `gfx::quad_renderer`) c'est cet alpha qui laisse voir le bureau à
            // travers le panneau ; en modèle *flip* il serait ignoré et le
            // panneau resterait un aplat opaque assombri.
            None => self.swapchain = Some(SwapChain::new(&gfx.device, self.hwnd, width, height, true)?),
        }

        let vignettes: Vec<[f32; 4]> = (0..count)
            .map(|i| {
                let cell = cell_rect(i, cell_w, cell_h, vertical);
                [cell[0], cell[1], cell_w, thumb_h]
            })
            .collect();
        let sources = self.sources(&vignettes);
        self.preparer_mentions(gfx, &sources, font_px)?;
        let swapchain = self.swapchain.as_ref().expect("swapchain créé/redimensionné juste au-dessus");

        // Coins vraiment arrondis par RÉGION, pas seulement par l'alpha du
        // shader — même remède que l'infobulle et les popups CEF pour le même
        // défaut (« derrière les arrondis des menus du noir apparaît »).
        let radius = menu::menu_corner_radius();
        let region_key = (width as i32, height as i32, radius.to_bits());
        if self.applied_region != Some(region_key) {
            self.applied_region = Some(region_key);
            unsafe {
                if radius > 0.0 {
                    let d = (radius * 2.0).round() as i32;
                    // `SetWindowRgn` prend possession de la région : pas de
                    // `DeleteObject` (voir `window::set_dock_region`).
                    let region = CreateRoundRectRgn(0, 0, width as i32, height as i32, d, d);
                    let _ = SetWindowRgn(self.hwnd, Some(region), true);
                } else {
                    let _ = SetWindowRgn(self.hwnd, None, true);
                }
            }
        }

        // Titres : rendus (et mémorisés) seulement quand le texte ou la taille
        // de police change — même garde-fou que les infobulles.
        let wanted: Vec<String> = self.targets.iter().take(count).map(|(_, name)| name.clone()).collect();
        self.titles
            .retain(|(text, px, ..)| wanted.contains(text) && *px == font_px);
        for text in wanted.iter() {
            if self.titles.iter().any(|(t, px, ..)| t == text && *px == font_px) {
                continue;
            }
            // Le titre d'une FENÊTRE : jamais traduit (voir `ui::langue`).
            let (texture, w, h) = crate::ui::langue::sans_traduction(|| text::render_text(&gfx.device, text, font_px, &crate::ui::style::police(), false))?;
            self.titles.push((text.clone(), font_px, texture, w as f32, h as f32));
        }

        // Fond flouté du bureau, teinté comme les popups « menu », recapturé à
        // chaque frame (le bureau bouge derrière un panneau qui reste affiché).
        let backdrop_tex = backdrop::capture_blurred_batch(
            &gfx.device,
            &[[box_x.round() as i32, box_y.round() as i32, width as i32, height as i32]],
        )
        .into_iter()
        .next()
        .and_then(Result::ok);
        let menu_rgb = menu::menu_accent_rgb();
        let tint = [menu_rgb[0], menu_rgb[1], menu_rgb[2], menu::menu_tint()];
        let background = QuadInstance::new_backdrop([0.0, 0.0, box_w, box_h], tint, radius);

        let mut batches: Vec<QuadBatch> = Vec::new();
        if let Some(backdrop_tex) = &backdrop_tex {
            batches.push(QuadBatch::new(Some(&backdrop_tex.srv), std::slice::from_ref(&background)));
        }

        // Cellules : rectangles cliquables, plus la surbrillance de celle qui
        // est survolée (un aplat, dessiné SOUS sa vignette).
        let mut cells: Vec<([f32; 4], HWND)> = Vec::with_capacity(count);
        let mut highlights: Vec<QuadInstance> = Vec::new();
        for (i, (hwnd, _)) in self.targets.iter().take(count).enumerate() {
            let cell = cell_rect(i, cell_w, cell_h, vertical);
            cells.push((cell, *hwnd));
            if self.hover == Some(cell) {
                let thumb = [cell[0], cell[1], cell_w, thumb_h];
                highlights.push({
                    let [r, g, b] = title_color();
                    QuadInstance::new(thumb, [r, g, b, HOVER_ALPHA], thumb_radius(), 1.0)
                });
            }
        }
        if !highlights.is_empty() {
            batches.push(QuadBatch::new(None, highlights.as_slice()));
        }

        // Les instances doivent VIVRE jusqu'à l'appel à `render` : elles sont
        // donc nommées ici plutôt que déclarées dans la boucle — même contrainte
        // d'emprunt que `app::run`, qui déclare ses `*_render_instance` avant de
        // construire ses lots.
        //
        // Une vignette par lot : chaque session a SA texture, et le pipeline ne
        // lie qu'une texture à la fois. Une session sans frame encore arrivée
        // n'a pas d'instance du tout.
        let mut thumb_instances: Vec<QuadInstance> = Vec::new();
        let mut thumb_srvs: Vec<&windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView> = Vec::new();
        for i in 0..count {
            // Une fenêtre SANS session est réduite (miniature DWM ou mention,
            // plus bas) ou protégée : la cellule reste alors vide, mais cliquable.
            let Some(session) =
                self.sessions.iter().find(|(hwnd, _)| *hwnd == self.targets[i].0).map(|(_, s)| s)
            else {
                continue;
            };
            let Some(srv) = session.srv() else {
                continue;
            };
            let (cw, ch) = session.size();
            let thumb = vignettes[i];
            // `fit_rect` : letterbox, le contenu garde son rapport d'aspect au
            // lieu d'être étiré.
            let rect = fit_rect(cw as f32, ch as f32, thumb);
            thumb_instances.push(QuadInstance::new_textured(rect, thumb_radius(), 1.0));
            thumb_srvs.push(srv);
        }
        for (srv, instance) in thumb_srvs.iter().zip(thumb_instances.iter()) {
            batches.push(QuadBatch::new(Some(srv), std::slice::from_ref(instance)));
        }

        // Le repli « Fenêtre réduite » : icône et texte, là où ni WGC ni DWM n'ont
        // d'image.
        let mut mention_instances: Vec<QuadInstance> = Vec::new();
        let mut mention_srvs: Vec<&windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView> = Vec::new();
        for (i, _) in sources.iter().enumerate().filter(|(_, source)| **source == Source::Mention) {
            let Some((_, texte, tw, th)) = &self.mention else { continue };
            let icone = self.icones.iter().find(|(h, _)| *h == self.targets[i].0).and_then(|(_, icone)| icone.as_ref());
            let taille = icone.map_or((1.0, 1.0), |(_, w, h)| (*w, *h));
            let (rect_icone, rect_texte) = apercu_reduit::poser_mention(vignettes[i], taille, (*tw, *th));
            if let Some((texture, ..)) = icone {
                mention_instances.push(QuadInstance::new_textured(rect_icone, 0.0, 1.0));
                mention_srvs.push(&texture.srv);
            }
            mention_instances.push(QuadInstance::new_glyph(rect_texte, title_color()));
            mention_srvs.push(&texte.srv);
        }
        for (srv, instance) in mention_srvs.iter().zip(mention_instances.iter()) {
            batches.push(QuadBatch::new(Some(srv), std::slice::from_ref(instance)));
        }

        // Titres, sous leur vignette — même contrainte de durée de vie.
        let mut title_instances: Vec<QuadInstance> = Vec::new();
        let mut title_srvs: Vec<&windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView> = Vec::new();
        for (i, (_, text)) in self.targets.iter().enumerate().take(count) {
            let Some((_, _, texture, w, h)) =
                self.titles.iter().find(|(t, px, ..)| t == text && *px == font_px)
            else {
                continue;
            };
            let cell = cell_rect(i, cell_w, cell_h, vertical);
            let rect = [cell[0] + 2.0, cell[1] + thumb_h + TITLE_GAP, *w, *h];
            title_instances.push(QuadInstance::new_glyph(rect, title_color()));
            title_srvs.push(&texture.srv);
        }
        for (srv, instance) in title_srvs.iter().zip(title_instances.iter()) {
            batches.push(QuadBatch::new(Some(srv), std::slice::from_ref(instance)));
        }

        // La CROIX de fermeture, sur la vignette survolée — APRÈS les vignettes,
        // qui la recouvriraient.
        let croix_visible: Option<([f32; 4], HWND)> = cells
            .iter()
            .find(|(cell, _)| self.hover == Some(*cell))
            .map(|(cell, hwnd)| (close_rect(*cell), *hwnd));
        let fond_croix;
        let glyphe_croix;
        if let Some((rect, _)) = croix_visible {
            let px = (rect[2] * 0.6).round() as i32;
            if self.croix.as_ref().map(|(taille, ..)| *taille) != Some(px) {
                let (texture, w, h) = text::render_text(&gfx.device, "✕", px, &crate::ui::style::police(), false)?;
                self.croix = Some((px, texture, w as f32, h as f32));
            }
            fond_croix = QuadInstance::new(rect, CLOSE_COLOR, thumb_radius(), 1.0);
            batches.push(QuadBatch::new(None, std::slice::from_ref(&fond_croix)));
            if let Some((_, texture, w, h)) = &self.croix {
                let centre = [(rect[0] + (rect[2] - w) * 0.5).round(), (rect[1] + (rect[3] - h) * 0.5).round(), *w, *h];
                glyphe_croix = QuadInstance::new_glyph(centre, [1.0, 1.0, 1.0]);
                batches.push(QuadBatch::new(Some(&texture.srv), std::slice::from_ref(&glyphe_croix)));
            }
        }

        self.renderer.render_at(
            &gfx.context,
            swapchain.rtv().expect("rtv toujours présente après resize/new"),
            box_w,
            box_h,
            &batches,
            crate::win32::window::hwnd_screen_origin(self.hwnd).unwrap_or((0, 0)),
        )?;
        swapchain.present()?;
        // La capture est à l'écran : la miniature qui l'attendait peut partir.
        for ((hwnd, _), _) in self.targets.iter().zip(&sources).filter(|(_, source)| **source == Source::Capture) {
            if let Some(reduction) = self.reductions.iter_mut().find(|r| r.hwnd == *hwnd) {
                reduction.miniature = None;
            }
        }

        HIT_CELLS.with(|hit| *hit.borrow_mut() = cells);
        HIT_CROIX.with(|hit| *hit.borrow_mut() = croix_visible.into_iter().collect());
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.visible = true;
        Ok(())
    }
}

/// Rectangle de la i-ème cellule — en COLONNE (barres latérales) ou en RANGÉE
/// (barre du haut), voir `Placement`.
fn cell_rect(i: usize, cell_w: f32, cell_h: f32, vertical: bool) -> [f32; 4] {
    let offset = i as f32 * (if vertical { cell_h + CELL_GAP } else { cell_w + CELL_GAP });
    if vertical {
        [PADDING, PADDING + offset, cell_w, cell_h]
    } else {
        [PADDING + offset, PADDING, cell_w, cell_h]
    }
}

/// Rectangle de la vignette DANS sa cellule — letterbox : le contenu garde son
/// rapport d'aspect et est centré, plutôt qu'étiré.
///
/// Fonction PURE, et testée : c'est la seule géométrie du panneau qui se trompe
/// silencieusement (une vignette étirée reste « une image », juste fausse).
pub(super) fn fit_rect(content_w: f32, content_h: f32, cell: [f32; 4]) -> [f32; 4] {
    let [cx, cy, cw, ch] = cell;
    if content_w <= 0.0 || content_h <= 0.0 || cw <= 0.0 || ch <= 0.0 {
        return cell;
    }
    let scale = (cw / content_w).min(ch / content_h);
    let (w, h) = (content_w * scale, content_h * scale);
    [cx + (cw - w) * 0.5, cy + (ch - h) * 0.5, w, h]
}

/// Taille de police des titres, pour une largeur de vignette donnée.
fn title_font_px(thumb_width: f32) -> i32 {
    (thumb_width / 14.0).round().clamp(11.0, 22.0) as i32
}

/// Hauteur de la bande de titre d'une cellule — **la seule formule**, utilisée
/// aussi bien par la disposition que par `fit_cell_width` : deux formules
/// divergentes feraient osciller la taille des vignettes d'un rendu à l'autre.
fn title_height_for(cell_w: f32) -> f32 {
    title_font_px(cell_w) as f32 * 1.35 + TITLE_GAP
}

/// Hauteur d'une cellule (vignette 16/9 + son titre).
fn cell_height_for(cell_w: f32) -> f32 {
    (cell_w * 9.0 / 16.0).round() + title_height_for(cell_w)
}

/// Taille (largeur, hauteur) du panneau pour `count` cellules de largeur
/// `cell_w` — fonction PURE, et testée : c'est la géométrie qui décide si le
/// panneau tient sur l'écran.
fn panel_size_for(cell_w: f32, count: usize, vertical: bool) -> (f32, f32) {
    let count = count as f32;
    let cell_h = cell_height_for(cell_w);
    if vertical {
        (PADDING * 2.0 + cell_w, PADDING * 2.0 + cell_h * count + CELL_GAP * (count - 1.0))
    } else {
        (PADDING * 2.0 + cell_w * count + CELL_GAP * (count - 1.0), PADDING * 2.0 + cell_h)
    }
}

/// Largeur de cellule RÉELLEMENT utilisable : celle demandée, **réduite** si la
/// rangée (ou la colonne) ne tient pas sur le moniteur.
///
/// Le curseur des Réglages monte à 1440 px (DEMANDE EXPLICITE) : à cette taille,
/// six vignettes en rangée feraient plus de 8000 px de large, donc un panneau
/// majoritairement hors de l'écran. Réduire est ici préférable à déborder — et
/// c'est la seule réduction appliquée : la valeur du réglage, elle, n'est pas
/// touchée, donc remettre une taille plus petite restaure exactement ce qui a
/// été choisi.
fn fit_cell_width(requested: f32, count: usize, vertical: bool, monitor_w: f32, monitor_h: f32) -> f32 {
    let mut cell_w = requested;
    while cell_w > MIN_FIT_CELL_WIDTH {
        let (w, h) = panel_size_for(cell_w, count, vertical);
        if w <= monitor_w && h <= monitor_h {
            break;
        }
        cell_w -= 4.0;
    }
    cell_w.max(MIN_FIT_CELL_WIDTH)
}

fn intersection(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// Largeur de cellule et rectangle `[x, y, l, h]` du panneau. ⛔ Il ne sort
/// jamais de `libre` (`[gauche, haut, droite, bas]`, l'espace entre les barres) :
/// quand il ne tient pas, ce sont les vignettes qui rétrécissent.
fn poser_panneau(placement: Placement, icon: [f32; 4], libre: [f32; 4], count: usize, thumb_width: f32) -> (f32, [f32; 4]) {
    let [ix, iy, iw, ih] = icon;
    // Une marge sur les QUATRE côtés : collé à une barre, le cadre du panneau
    // se confond avec elle et paraît caché dessous.
    let [mut gauche, mut haut, mut droite, mut bas] = [libre[0] + GAP, libre[1] + GAP, libre[2] - GAP, libre[3] - GAP];
    // Le côté de l'icône : le panneau s'en écarte.
    match placement {
        Placement::Below => haut = haut.max(iy + ih + GAP),
        Placement::Above => bas = bas.min(iy - GAP),
        Placement::RightOf => gauche = gauche.max(ix + iw + GAP),
        Placement::LeftOf => droite = droite.min(ix - GAP),
    }
    let vertical = placement.is_vertical();
    let cell_w = fit_cell_width(thumb_width, count, vertical, droite - gauche, bas - haut);
    let (w, h) = panel_size_for(cell_w, count, vertical);
    let centre_x = ix + iw * 0.5 - w * 0.5;
    let centre_y = iy + ih * 0.5 - h * 0.5;
    let (x, y) = match placement {
        Placement::Below => (centre_x, haut),
        Placement::Above => (centre_x, bas - h),
        Placement::RightOf => (gauche, centre_y),
        Placement::LeftOf => (droite - w, centre_y),
    };
    let borne = |v: f32, min: f32, max: f32| v.clamp(min, max.max(min));
    (cell_w, [borne(x, gauche, droite - w), borne(y, haut, bas - h), w, h])
}

/// La croix de fermeture d'une cellule : son coin haut droit.
pub(super) fn close_rect(cell: [f32; 4]) -> [f32; 4] {
    let cote = (cell[2] / 6.0).round().clamp(28.0, 56.0);
    [cell[0] + cell[2] - cote - 4.0, cell[1] + 4.0, cote, cote]
}

/// La fenêtre dont la croix est sous ce point (coordonnées CLIENT).
fn croix_sous(lparam: LPARAM) -> Option<HWND> {
    HIT_CROIX.with(|croix| sous_le_point(&croix.borrow(), lparam))
}

/// Demande à la fenêtre de se fermer, comme la barre des tâches : elle peut
/// encore proposer d'enregistrer. Posté, donc sans attendre sa réponse.
fn fermer_fenetre(cible: HWND) {
    if let Err(e) = unsafe { PostMessageW(Some(cible), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) } {
        // Une fenêtre élevée refuse le message d'un programme qui ne l'est pas.
        crate::diag!("[apercus] fermeture refusee : {e:?}");
    }
}

/// `current` avec `WS_EX_TRANSPARENT` posé ou retiré, le reste intact — extrait
/// de `PreviewPanel::set_click_through` pour être testable sans fenêtre.
fn click_through_applied(current: isize, click_through: bool) -> isize {
    let bit = WS_EX_TRANSPARENT.0 as isize;
    if click_through {
        current | bit
    } else {
        current & !bit
    }
}

/// La vignette sous ce point, en coordonnées CLIENT (le repère de `HIT_CELLS`).
fn vignette_sous(lparam: LPARAM) -> Option<HWND> {
    HIT_CELLS.with(|cells| sous_le_point(&cells.borrow(), lparam))
}

fn sous_le_point(rects: &[([f32; 4], HWND)], lparam: LPARAM) -> Option<HWND> {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    rects
        .iter()
        .find(|(rect, _)| x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3])
        .map(|(_, target)| *target)
}

/// Chemin du wndproc du panneau : relais pour tout, sauf la souris — un clic
/// désigne la fenêtre à activer, un glissement la déplace.
unsafe extern "system" fn preview_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            // La croix passe d'abord : l'appui n'y saisit pas la vignette.
            let croix = croix_sous(lparam);
            APPUI_CROIX.with(|c| c.set(croix));
            if croix.is_some() {
                return LRESULT(0);
            }
            if let Some(cible) = vignette_sous(lparam) {
                glisser_apercu::saisir(hwnd, cible);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            glisser_apercu::oublier();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            glisser_apercu::bouger();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(cible) = APPUI_CROIX.with(std::cell::Cell::take) {
                // Relâché ailleurs : on a renoncé.
                if croix_sous(lparam) == Some(cible) {
                    fermer_fenetre(cible);
                }
                return LRESULT(0);
            }
            let clicked = match glisser_apercu::lacher(hwnd) {
                glisser_apercu::Fin::Clic => vignette_sous(lparam),
                glisser_apercu::Fin::Deplacee(cible) => Some(cible),
                glisser_apercu::Fin::Abandon => return LRESULT(0),
            };
            if clicked.is_some() {
                CLICKED.with(|c| *c.borrow_mut() = clicked);
            } else {
                // Un clic ENTRE les vignettes visait ce qu'il y a dessous (le
                // bureau, le plus souvent) : fermer le panneau, pour que ce clic
                // soit le seul perdu.
                request_hide();
            }
            LRESULT(0)
        }
        // CLIC DROIT sur une vignette : le menu des bureaux (voir `win32::cef_fenetre_bureau`).
        // La demande est seulement NOTÉE ici : ouvrir une fenêtre depuis une wndproc
        // réentrerait la boucle.
        WM_RBUTTONDOWN => LRESULT(0),
        WM_RBUTTONUP => {
            if GetCapture() != hwnd {
                if let Some(cible) = vignette_sous(lparam) {
                    CLIC_DROIT.with(|c| c.set(Some(cible)));
                }
            }
            LRESULT(0)
        }
        // Sans ça, le curseur garde la forme de la fenêtre survolée avant.
        WM_SETCURSOR => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⛔ Le panneau ne recouvre JAMAIS une barre, quel que soit son côté.
    #[test]
    fn le_panneau_reste_entre_les_barres() {
        // Barres : 72 en haut (ou masquée), 140 à gauche et à droite, 80 en bas.
        for haut in [72.0, 0.0] {
            let libre = [140.0, haut, 1780.0, 1000.0];
            for (placement, icon) in [
                (Placement::Below, [900.0, 8.0, 56.0, 56.0]),
                (Placement::Above, [900.0, 1012.0, 56.0, 56.0]),
                (Placement::RightOf, [40.0, 90.0, 60.0, 60.0]),
                (Placement::LeftOf, [1820.0, 920.0, 60.0, 60.0]),
            ] {
                for count in [1, MAX_CELLS] {
                    let (_, [x, y, w, h]) = poser_panneau(placement, icon, libre, count, MAX_THUMB_WIDTH);
                    assert!(x >= libre[0] + GAP && y >= libre[1] + GAP, "{count} {libre:?} : {x},{y}");
                    assert!(x + w <= libre[2] - GAP && y + h <= libre[3] - GAP, "{count} {libre:?} : {x},{y} {w}x{h}");
                }
            }
        }
    }

    #[test]
    fn la_croix_reste_dans_sa_cellule() {
        for largeur in [MIN_FIT_CELL_WIDTH, DEFAULT_THUMB_WIDTH, MAX_THUMB_WIDTH] {
            let cell = [10.0, 10.0, largeur, cell_height_for(largeur)];
            let [x, y, w, h] = close_rect(cell);
            assert!(x >= cell[0] && y >= cell[1] && x + w <= cell[0] + cell[2] && y + h <= cell[1] + cell[3]);
        }
    }

    /// Le panneau qui disparaît laisse passer les clics, et les reprend en
    /// réapparaissant — sans toucher aux autres styles (`NOACTIVATE` surtout).
    #[test]
    fn click_through_toggles_only_transparent() {
        let base = (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED).0 as isize;
        let through = click_through_applied(base, true);
        assert_eq!(through, base | WS_EX_TRANSPARENT.0 as isize);
        assert_eq!(click_through_applied(through, false), base);
        assert_eq!(click_through_applied(base, false), base);
    }

    /// Le contenu plus LARGE que la cellule est bridé par la largeur, et centré
    /// verticalement : c'est le cas ordinaire d'une fenêtre 16/9.
    #[test]
    fn fit_rect_letterboxes_a_wider_content() {
        let cell = [10.0, 20.0, 200.0, 100.0];
        let rect = fit_rect(400.0, 200.0, cell);
        assert_eq!(rect, [10.0, 20.0, 200.0, 100.0]); // même rapport 2:1
    }

    /// Le contenu plus HAUT que la cellule est bridé par la hauteur, et centré
    /// horizontalement — les bandes vides vont sur les côtés.
    #[test]
    fn fit_rect_centers_a_taller_content() {
        let cell = [0.0, 0.0, 200.0, 100.0];
        let rect = fit_rect(100.0, 200.0, cell);
        assert_eq!(rect, [75.0, 0.0, 50.0, 100.0]);
    }

    /// Une rangée s'élargit avec le nombre de vignettes, une colonne s'allonge :
    /// c'est toute la différence entre les deux orientations demandées.
    #[test]
    fn panel_size_grows_along_the_layout_axis() {
        let (row_w, row_h) = panel_size_for(200.0, 4, false);
        let (col_w, col_h) = panel_size_for(200.0, 4, true);
        assert!(row_w > col_w, "la rangée est plus large que la colonne");
        assert!(col_h > row_h, "la colonne est plus haute que la rangée");
        // La colonne fait exactement la largeur d'UNE cellule (+ marges).
        assert_eq!(col_w, 200.0 + PADDING * 2.0);
    }

    /// Le curseur monte à 1440 px (DEMANDE EXPLICITE) : à cette taille, six
    /// vignettes ne tiennent sur aucun écran — la taille est donc RÉDUITE
    /// jusqu'à ce que le panneau rentre, plutôt que de le laisser déborder.
    #[test]
    fn fit_cell_width_shrinks_a_row_that_would_not_fit() {
        let fitted = fit_cell_width(1440.0, 6, false, 1920.0, 1080.0);
        assert!(fitted < 1440.0);
        let (w, _) = panel_size_for(fitted, 6, false);
        assert!(w <= 1920.0, "le panneau doit rentrer dans le moniteur, w = {w}");
    }

    /// Une taille qui tient déjà n'est JAMAIS touchée : le réglage de
    /// l'utilisateur est respecté tant que c'est possible.
    #[test]
    fn fit_cell_width_keeps_a_size_that_fits() {
        let requested = 300.0;
        assert_eq!(fit_cell_width(requested, 2, false, 3840.0, 2160.0), requested);
    }

    /// Les cellules s'empilent dans le bon axe, sans recouvrement.
    #[test]
    fn cell_rect_stacks_along_the_layout_axis() {
        let first = cell_rect(0, 200.0, 150.0, false);
        let second = cell_rect(1, 200.0, 150.0, false);
        assert_eq!(first, [PADDING, PADDING, 200.0, 150.0]);
        assert_eq!(second[0], PADDING + 200.0 + CELL_GAP, "décalage horizontal en rangée");
        assert_eq!(second[1], PADDING, "même hauteur en rangée");

        let below = cell_rect(1, 200.0, 150.0, true);
        assert_eq!(below[0], PADDING, "même colonne en colonne");
        assert_eq!(below[1], PADDING + 150.0 + CELL_GAP, "décalage vertical en colonne");
    }

    /// Contenu ou cellule dégénérés : on rend la cellule telle quelle plutôt
    /// qu'une géométrie inventée (une session de capture sans frame, ou une
    /// fenêtre d'une taille nulle pendant sa fermeture).
    #[test]
    fn fit_rect_leaves_degenerate_input_alone() {
        let cell = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(fit_rect(0.0, 100.0, cell), cell);
        assert_eq!(fit_rect(100.0, 0.0, cell), cell);
        assert_eq!(fit_rect(100.0, 100.0, [1.0, 2.0, 0.0, 4.0]), [1.0, 2.0, 0.0, 4.0]);
    }

    /// Le VRAI panneau, photographié à l'écran, dans chaque état de la fenêtre —
    /// voir `apercu_reduit_sonde`, qui explique le lancement.
    #[test]
    #[ignore = "ouvre des fenetres de test a l'ecran"]
    fn sonde_apercu_reduit_du_panneau() {
        use crate::win32::apercu_reduit_sonde::{attendre, ecran, fenetre_source, part_magenta, preparer};
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SW_SHOWMINNOACTIVE};
        preparer();
        // Sans cela, nos fenêtres sont absentes de toute capture d'écran.
        crate::gfx::capture_visibility::forcer_capturable(true);
        let gfx = GfxDevice::new().expect("device");
        let mut panneau = PreviewPanel::new(&gfx).expect("panneau");
        panneau.set_thumb_width(360.0);
        let reduite = fenetre_source([120, 700, 720, 440], SW_SHOWNOACTIVATE);
        let nee = fenetre_source([200, 760, 720, 440], SW_SHOWMINNOACTIVE);
        attendre(500);
        unsafe {
            let _ = ShowWindow(reduite, SW_SHOWMINNOACTIVE);
        }
        attendre(800);
        let cibles = [(reduite, "Réduite".to_string()), (nee, "Née réduite".to_string())];
        let ancre = [900.0, 100.0, 60.0, 60.0];
        panneau.show(&gfx, ancre, &cibles, Placement::Below, [0.0, 0.0, 3000.0, 1600.0]).expect("show");

        let photo = |panneau: &mut PreviewPanel, nom: &str, i: usize| {
            attendre(200);
            ecran(panneau.screen_rect.map(|v| v.round() as i32), nom);
            let [px, py, ..] = panneau.screen_rect;
            let [x, y, w, h] = cell_rect(i, 360.0, cell_height_for(360.0), false);
            let cellule = [(px + x) as i32, (py + y) as i32, w as i32, (h * 0.85) as i32];
            let part = part_magenta(&ecran(cellule, &format!("{nom}_cellule")));
            println!("== {nom} : magenta {:.1} %, sessions {}, miniatures {}", part * 100.0, panneau.sessions.len(),
                panneau.reductions.iter().filter(|r| r.miniature.is_some()).count());
            part
        };
        // Quelques images de la boucle : `refresh` et `tick`, comme `app::run`.
        let boucler = |panneau: &mut PreviewPanel, tours: usize| {
            for _ in 0..tours {
                attendre(16);
                panneau.tick(0.05);
                panneau.refresh(&gfx).expect("refresh");
            }
        };
        boucler(&mut panneau, 20);
        assert!(photo(&mut panneau, "p1_reduite", 0) > 0.3);

        panneau.hover = Some(HIT_CELLS.with(|c| c.borrow()[0].0));
        panneau.layout_and_render(&gfx, ancre).expect("rendu");
        assert!(photo(&mut panneau, "p2_survol", 0) > 0.3);

        // DWM n'a rien : l'icône et la mention.
        panneau.hover = None;
        panneau.reductions.iter_mut().for_each(|r| r.miniature = None);
        panneau.layout_and_render(&gfx, ancre).expect("rendu");
        assert!(photo(&mut panneau, "p3_mention", 0) < 0.01);

        unsafe {
            let _ = ShowWindow(reduite, SW_SHOWNOACTIVATE);
        }
        boucler(&mut panneau, 60);
        assert!(photo(&mut panneau, "p4_restauree", 0) > 0.3);
        assert_eq!(panneau.sessions.len(), 1, "retour à la capture");

        unsafe {
            let _ = ShowWindow(reduite, SW_SHOWMINNOACTIVE);
        }
        boucler(&mut panneau, 60);
        assert!(photo(&mut panneau, "p5_reduite_pendant", 0) > 0.3, "dernière image gardée");

        // À mi-fondu de sortie, sur une cellule tenue par DWM.
        panneau.sessions.clear();
        panneau.reductions.clear();
        panneau.suivre_reductions(&gfx);
        panneau.layout_and_render(&gfx, ancre).expect("rendu");
        photo(&mut panneau, "p6_avant_fondu", 0);
        panneau.hide();
        panneau.fade = 0.5;
        panneau.tick(0.0);
        photo(&mut panneau, "p7_mi_fondu", 0);
        panneau.tick(10.0);
        assert!(!panneau.visible && panneau.reductions.is_empty(), "miniatures rendues à DWM");
        unsafe {
            let _ = DestroyWindow(reduite);
            let _ = DestroyWindow(nee);
        }
    }
}
