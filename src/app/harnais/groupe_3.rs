//! Harnais de capture, groupe 3.

use super::*;

pub(super) fn ouvrir(c: &Harnais<'_>, echelle_debug: f32) {
    let window = c.window;
    let gfx = c.gfx;
    let layout = c.layout;
    match c.debug_capture.open.as_deref() {
        // Le moniteur système — un DASH, ouvert comme l'éditeur des textures.
        Some("moniteur") => crate::win32::cef_moniteur::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // **LA FENÊTRE RÉDUITE DU MODE PIPETTE.** ⛔ **ET SANS ARMER LA
        // PIPETTE** : `debug_montrer_pip` ouvre la fenêtre seule. Armer
        // installe un crochet souris GLOBAL qui avale tous les clics
        // gauches du bureau — le faire pendant les 600 frames d'un run de
        // capture gelerait le poste de la personne, sans aucune interface
        // pour l'arrêter (voir la mémoire « jamais d'entrée simulée en
        // session vivante »). La capture prouve donc que la page
        // **s'affiche** avec ses teintes ; que le bouton « Sortir »
        // désarme se prouve en cliquant, à la main.
        Some("couleurs-pip") => {
            let _ = crate::win32::cef_couleurs::debug_montrer_pip(&gfx, echelle_debug);
        }
        // CE BRAS EST CELUI QUI ECHOUE EN SILENCE : sans lui, le harnais
        // ne peut pas ouvrir cette fenetre, et aucune capture ne la
        // montrerait — sans un mot dans le journal.
        Some("page-scan") => {
            let page = crate::win32::cef_page_scan::page_de_debug();
            // Le réglage d'amélioration est posé AVANT la fenêtre : la page
            // part de l'état commun, donc la barre d'outils se photographierait
            // autrement avec ses trois curseurs à zéro et le filtre à `none`.
            crate::win32::cef_page_scan::preset_depuis_levier(&page);
            let _ = crate::win32::cef_page_scan::montrer(&gfx, echelle_debug, page);
        }
        _ => {}
    }
}
