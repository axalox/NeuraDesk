//! Rafraîchissement périodique : notifications.

use super::*;

pub(in crate::app) fn rafraichir(
    gfx: &GfxDevice,
    tray_par_flux: &mut Vec<bool>,
    tray_entries: &mut Vec<crate::win32::tray_icons::TrayIcon>,
    tray_icon_base: &mut Option<usize>,
    tray_icon_textures: &mut Vec<Option<Texture>>,
    tray_captured: &mut bool,
    tray_bande_couverte: &mut bool,
    dock: &mut Dock,
) {

    // ---- CAPTURE OPPORTUNISTE DES ICÔNES VISIBLES -------------------
    // **LE SEUL CHEMIN VERS L'ÉTAT COURANT.** Tant que la barre est
    // masquée, rien n'est peint nulle part — MESURÉ : une session
    // `Windows.Graphics.Capture` sur `Shell_TrayWnd` s'ouvre et livre une
    // frame INTÉGRALEMENT NOIRE. Mais dès que l'utilisateur amène la barre
    // au bord, ses icônes SONT dessinées, et une capture d'écran ordinaire
    // donne alors leur état exact — celui que le registre ne connaît pas
    // (son instantané est pris à l'enregistrement) et qu'UI Automation ne
    // donne jamais (aucun pixel).
    //
    // Rien à faire tant qu'elle est masquée : c'est un contrôle de
    // position, pas une session de capture permanente. On réessaie à la
    // seconde suivante, et une seule fois par liste.
    if crate::win32::tray_icons::is_enabled() && !*tray_captured {
        if let Some(band) = crate::win32::tray_icons::revealed_taskbar_rect() {
            // ⛔⛔ **SI NOTRE PROPRE DOCK EST PEINT LÀ, ON NE CAPTURE RIEN.**
            // Mesuré le 2026-10-06 : la barre des tâches de Windows et notre
            // barre du bas occupent le MÊME bas d'écran, et la nôtre est
            // au-dessus — la bande capturée contenait donc nos dossiers,
            // notre `+` et notre fond violet, et chaque « icône » découpée
            // était un CARRÉ de notre propre fond. Ça écrasait le glyphe
            // correct que le dock venait de calculer.
            let couverte = crate::win32::tray_icons::bande_couverte_par_notre_dock(band);
            if couverte && !*tray_bande_couverte {
                crate::diag!(
                    "zone de notification : capture ABANDONNEE — notre propre dock est peint sur la bande de la barre des taches (la prise photographierait nos icones, pas celles de Windows) ; reessayee a chaque seconde, journalisee une fois"
                );
            }
            *tray_bande_couverte = couverte;
            if couverte {
                // `tray_captured` reste FAUX : si l'utilisateur masque sa
                // barre du bas, la capture redeviendra possible au tour
                // suivant — sans quoi le dock garderait un état figé.
            } else if let Some(band_pixels) = crate::win32::tray_icons::grab_screen(band) {
                dump_bande("barre", band_pixels.0, band_pixels.1, &band_pixels.2);
                let mut captured = 0usize;
                if let Some(base) = *tray_icon_base {
                    let mut captured_names: Vec<String> = Vec::new();
                    for (offset, icon) in tray_entries.iter().enumerate() {
                        // Seules les VISIBLES sont dans cette bande : les
                        // masquées vivent dans une autre fenêtre, jamais
                        // peinte tant que le chevron n'est pas ouvert.
                        if icon.zone != crate::win32::tray_icons::TrayZone::Visible {
                            continue;
                        }
                        // L'icône du FLUX est l'image exacte : une capture
                        // (rognée sur un fond flouté) ne la remplace pas.
                        if tray_par_flux.get(offset) == Some(&true) {
                            continue;
                        }
                        let Some((width, height, rgba)) =
                            crate::win32::tray_icons::crop_icon(band, &band_pixels, icon)
                        else {
                            continue;
                        };
                        let Ok(texture) = Texture::from_rgba(&gfx.device, width, height, &rgba) else {
                            continue;
                        };
                        if let Some(slot) = tray_icon_textures.get_mut(offset) {
                            *slot = Some(texture);
                        }
                        if let Some(icon_slot) = dock.icons.get_mut(base + offset) {
                            icon_slot.external_texture = true;
                        }
                        captured_names
                            .push(icon.name.lines().next().unwrap_or("").trim().to_string());
                    }
                    captured = captured_names.len();
                    if captured > 0 {
                        *tray_captured = true;
                        // Les NOMS des entrées capturées, et pas seulement
                        // leur nombre : la capture REMPLACE une texture
                        // sans réécrire la provenance enregistrée plus
                        // haut — le journal des provenances date donc
                        // d'avant, et sans cette ligne il mentirait sur
                        // l'origine de ce qui est à l'écran.
                        crate::diag!(
                            "zone de notification : {captured} icône(s) VISIBLE(s) capturée(s) sur la barre révélée (état courant) : {captured_names:?}"
                        );
                    }
                }
            }
        }
    }
}
