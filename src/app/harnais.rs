//! Le harnais de capture (`NEURADESK_DEBUG_OPEN`), sorti d’`app::run`.

use super::*;

mod groupe_1;
mod groupe_2;
mod groupe_3;

pub(super) struct Harnais<'a> {
    pub(super) window: &'a Window,
    pub(super) gfx: &'a GfxDevice,
    pub(super) debug_capture: &'a DebugCapture,
    pub(super) debug_opened: &'a mut bool,
    pub(super) clipboard_history: &'a [clipboard::ClipboardEntry],
    pub(super) dates: &'a [config::DatePersonnalisee],
    pub(super) rappels_fetes: &'a [config::RappelFete],
    pub(super) notes: &'a [crate::win32::notes::Note],
    pub(super) layout: &'a DockLayout,
}

pub(super) fn traiter(etat: Harnais<'_>) {
    let c = etat;
    let window = c.window;
    let debug_capture = c.debug_capture;
    let layout = c.layout;
    *c.debug_opened = true;
    // La zone où ces menus peuvent s'ouvrir (voir `menu_room`) — calculée
    // UNE fois pour tout le bloc : tous ces popups visent la même barre.
    // **ET C'EST VOLONTAIRE** : le harnais doit passer par le MÊME chemin
    // de placement que les vrais sites d'ouverture, sinon une vérification
    // par capture mesurerait un autre code que la production — la leçon
    // est déjà payée dans ce dépôt, et ici elle porte sur le défaut même
    // qu'on cherche à corriger (un menu qui recouvre une barre).
    let room = menu_room(window.screen_origin().unwrap_or((0, 0)), &layout, hwnd_monitor_bounds(window.hwnd));
    // ⭐ **LE LEVIER D'ÉCHELLE, LU UNE SEULE FOIS.** Il valait `1.0` en dur
    // dans CHAQUE bras « menu » — le harnais ouvrait donc toujours à
    // l'échelle neutre, et **la correction de DPI de ce lot était
    // INCAPTURABLE** : aucune image ne pouvait distinguer l'ancien code du
    // nouveau. Le levier existait déjà (`NEURADESK_DEBUG_ECHELLE`, voir le
    // commentaire du bras `calendar-applet`) ; il manquait juste ici.
    let echelle_debug =
        std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
    match debug_capture.open.as_deref() {
        Some("settings") | Some("clipboard") | Some("dash") | Some("notes") | Some("calendar-applet") | Some("surveillance") | Some("scanner") | Some("minuteur") | Some("recherche") | Some("automatisations") | Some("meteo") | Some("aide") | Some("bandeau-carte") | Some("bandeau") | Some("calculatrice") | Some("ssh") | Some("ftp") | Some("lecteur") | Some("ascii") | Some("rss") | Some("taches") | Some("equations") | Some("terminal") | Some("fenetres") | Some("editeur-image") | Some("couleurs") | Some("cef-test") | Some("cef-calendar") | Some("cef-context") | Some("cef-network") | Some("cef-sound") | Some("cef-dossier-menu") => {
            groupe_1::ouvrir(&c, room, echelle_debug);
        }
        Some("cef-fenetre-bureau") | Some("cef-confirm") | Some("cef-confirm-taille") | Some("cef-spacer-size") | Some("cef-spacer-size-plain") | Some("cef-bar-size") | Some("cef-voicemeeter") | Some("sous-dock") | Some("visionneuse") | Some("caracteres") | Some("kaomoji") | Some("phonetique") | Some("maths") | Some("conjugaison") | Some("enregistrer") | Some("jeu2048") | Some("cinq_ou_plus") | Some("quadrapassel") | Some("lightsoff") | Some("reversi") | Some("bovo") | Some("patience") | Some("mascotte") | Some("etagere") | Some("dns") | Some("agenda") | Some("fonctionnement") | Some("cef-doublons") | Some("apropos") | Some("shaders") | Some("lueurs") | Some("textures") => {
            groupe_2::ouvrir(&c, room, echelle_debug);
        }
        Some("moniteur") | Some("couleurs-pip") | Some("page-scan") => {
            groupe_3::ouvrir(&c, echelle_debug);
        }
        Some(other) => eprintln!("[neuradesk][capture] NEURADESK_DEBUG_OPEN inconnu : {other:?}"),
        None => {}
    }
}
