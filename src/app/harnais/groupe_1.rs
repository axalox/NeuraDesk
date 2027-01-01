//! Harnais de capture, groupe 1.

use super::*;

pub(super) fn ouvrir(c: &Harnais<'_>, room: [i32; 4], echelle_debug: f32) {
    let window = c.window;
    let gfx = c.gfx;
    let debug_capture = c.debug_capture;
    let clipboard_history = c.clipboard_history;
    let dates = c.dates;
    let rappels_fetes = c.rappels_fetes;
    let notes = c.notes;
    let layout = c.layout;
    match c.debug_capture.open.as_deref() {
        // ⛔ **CES TROIS BRAS DOIVENT APPELER LE SETTER, COMME LA
        // PRODUCTION.** Ils ne le faisaient pas : la cellule gardait son
        // défaut `(None, 1.0)`, donc le chemin du ratio de DPI n'était
        // jamais parcouru — et le harnais ne mesurait plus le même code
        // que les vrais sites, ce que la doc de `menu_rect` interdit.
        Some("settings") => {
            crate::win32::cef_settings::set_screen_scale_override(None, echelle_debug);
            crate::win32::cef_settings::toggle(dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout), &gfx)
        }
        Some("clipboard") => {
            crate::win32::cef_clipboard::set_screen_scale_override(None, echelle_debug);
            crate::win32::cef_clipboard::toggle(dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout), &gfx, &clipboard_history)
        }
        Some("dash") => {
            crate::win32::cef_dash::set_screen_scale_override(None, echelle_debug);
            crate::win32::cef_dash::toggle(dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout), &gfx)
        }
        Some("notes") => crate::win32::cef_notes::toggle(dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout), &gfx, &notes),
        // L'applet calendrier — `calendar-applet` et NON `calendar` :
        // ce dernier nommerait le mini calendrier du clic sur l'horloge,
        // qui est une AUTRE fenêtre (`win32::cef_calendar`, ouverte par
        // `cef-calendar`). Deux noms voisins pour deux choses voisines,
        // d'où la précision.
        // ⚠️ **L'ÉCHELLE EST FORCÉE À 1.0 SAUF PAR `NEURADESK_DEBUG_ECHELLE`** —
        // sans ce levier, le grossissement du panneau n'est PAS vérifiable
        // par capture : le harnais ouvre toujours à 1.0, donc tout ce qui
        // suit `--text-scale` reste invisible, y compris ses défauts.
        Some("calendar-applet") => crate::win32::cef_calendar_applet::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            &dates,
            &rappels_fetes,
        ),
        Some("surveillance") => crate::win32::cef_surveillance::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // ⛔ **CE BRAS EST CELUI QUI ÉCHOUE EN SILENCE** : sans lui, le
        // harnais ne peut pas ouvrir ce panneau, et aucune capture ne le
        // montrera — sans un mot dans le journal.
        Some("scanner") => {
            crate::win32::cef_scanner::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
            // Peuple une session et, si `NEURADESK_DEBUG_MODE` est posee,
            // bascule sur la vue en grand : sans ca, ni la vignette ni le
            // clic sur la vignette ne sont observables.
            crate::win32::cef_scanner::preparer_en_debug();
        }
        Some("minuteur") => crate::win32::cef_minuteur::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("recherche") => crate::win32::cef_recherche::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("automatisations") => crate::win32::cef_automatisations::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("meteo") => crate::win32::cef_meteo::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("aide") => {
            // ⚠️ UNE SECTION BASSE DE L'AIDE EST HORS CHAMP SANS ANCRE :
            // `#corps` est un ascenseur interne et la molette du harnais ne le
            // fait pas défiler. `ouvrir_a` est le CHEMIN DES BOUTONS DES
            // RÉGLAGES — lui seul fait monter la `demande` que la page compare
            // à sa `derniereDemande` pour déclencher `scrollIntoView`.
            let rect = dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout);
            match debug_capture.open_ancre.as_deref() {
                Some(ancre) => crate::win32::cef_aide::ouvrir_a(rect, &gfx, echelle_debug, ancre),
                None => crate::win32::cef_aide::toggle(rect, &gfx, echelle_debug),
            }
        }
        // Le BANDEAU n'a pas de `toggle` : il s'ouvre par `poll` quand un
        // message arrive. Le harnais ouvre donc son AUTRE mode — la liste
        // — qui est celui qu'on veut photographier de toute façon.
        //
        // ⛔ **IL PASSE PAR `rect_historique`, COMME LE VRAI CLIC DROIT**
        // (mesuré le 2026-10-09) : ce bras ouvrait par
        // `menu_rect(…, 540, 600, …)`, qui rend 540 × `menu_scale` PIXELS
        // au lieu des `540 × 3 × menu_scale` du clic droit — une fenêtre au
        // TIERS de sa taille, et toute capture de l'historique mesurait
        // donc une géométrie que personne ne voit. Voir la doc de
        // `rect_historique`.
        // La CARTE du bandeau : rien à ouvrir ici, elle se pose quand un
        // message arrive — avec `NEURADESK_DEBUG_NOTIFS_ANIMEES=1`, c'est ce
        // levier qui la montre ; ce nom ne sert qu'à la photographier.
        Some("bandeau-carte") => {}
        Some("bandeau") => crate::win32::bandeau::basculer_l_historique(
            rect_historique(window.hwnd, &layout, echelle_debug),
            &gfx,
            echelle_debug,
        ),
        Some("calculatrice") => crate::win32::cef_calculatrice::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("ssh") => crate::win32::cef_ssh::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("ftp") => crate::win32::cef_ftp::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        Some("lecteur") => {
            crate::win32::cef_lecteur::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("ascii") => {
            crate::win32::cef_ascii::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("rss") => {
            crate::win32::cef_rss::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("taches") => {
            crate::win32::cef_taches::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("equations") => {
            crate::win32::cef_equations::toggle(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("terminal") => crate::win32::cef_terminal::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // La sphère des fenêtres, dans la ZONE CENTRALE de l'écran
        // PRINCIPAL (voir `zone_centrale_pour_dock`).
        Some("fenetres") => crate::win32::cef_fenetres::ouvrir_ou_fermer(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // L'éditeur d'image — le MÊME appel que le clic sur son applet.
        Some("editeur-image") => {
            crate::win32::cef_image_editor::toggle(dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout), &gfx)
        }
        // Le sélecteur de couleurs — le MÊME appel que le clic sur son
        // applet : une VRAIE FENÊTRE, donc `montrer` et jamais `toggle`
        // (voir `win32::cef_couleurs`). Elle ne prend pas `dash_rect` :
        // une fenêtre n'occupe pas la zone libre du dock.
        Some("couleurs") => {
            crate::win32::cef_couleurs::montrer(
                &gfx,
                std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
            );
        }
        Some("cef-test") => {
            let (bw, bh) = (660, crate::win32::cef_test_window::hauteur());
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_test_window::toggle(menu_rect((100, 100), bw, bh, s, room), &gfx, s)
        }
        // `menu_rect`/`menu_rect_centre` — voir leur doc : c'est LE chemin
        // de placement d'un menu, et le harnais s'y soumet comme les vraies
        // ouvertures, sinon une vérification par capture ne verrait jamais ni
        // la mise à l'échelle du curseur « Taille des menus », ni la règle
        // « ne jamais recouvrir une barre », ni le CENTRAGE HORIZONTAL
        // demandé pour ce panneau (2026-10-04).
        Some("cef-calendar") => {
            let s = menu_scale_qui_tient(1400, 900, echelle_debug, room);
            crate::win32::cef_calendar::toggle(menu_rect_centre(100, 1400, 900, s, room), &gfx, s, &dates, &rappels_fetes, &notes)
        }
        // `button_list_height(COLLAPSED_BUTTON_COUNT, 0, 0)` : la fenêtre
        // naît à la hauteur estimée, puis la page se mesure elle-même.
        Some("cef-context") => {
            let (bw, bh) = (
                960,
                crate::win32::cef_popup::button_list_height(crate::win32::cef_context::COLLAPSED_BUTTON_COUNT, 0, 0),
            );
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_context::toggle(menu_rect((100, 100), bw, bh, s, room), &gfx, s)
        }
        Some("cef-network") => {
            let (bw, bh) = (1380, crate::win32::cef_popup::button_list_height(2, 0, 0));
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_network::toggle(menu_rect((100, 100), bw, bh, s, room), &gfx, s)
        }
        Some("cef-sound") => {
            let s = menu_scale_qui_tient(1380, 1680, echelle_debug, room);
            crate::win32::cef_sound::toggle(menu_rect((100, 100), 1380, 1680, s, room), &gfx, s)
        }
        // LE MENU D'UNE VIGNETTE DE DOSSIER — même `menu_rect` que le
        // site réel (voir sa doc : le harnais doit passer par le MÊME
        // chemin de placement, sinon une capture mesurerait un autre
        // code que la production).
        //
        // ⚠️ Un chemin RÉEL et LONG, et un nom qui porte une apostrophe :
        // c'est ce qui éprouve l'échappement de l'expression JS (voir
        // `cef_dossier_menu::expression_js`) et le retour à la ligne du
        // chemin dans la page. Un chemin court ne prouverait rien de tout
        // ça.
        Some("cef-dossier-menu") => {
            let (bw, bh) = (960, crate::win32::cef_dossier_menu::HAUTEUR_ESTIMEE);
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_dossier_menu::toggle(
                menu_rect((100, 100), bw, bh, s, room),
                &gfx,
                s,
                std::path::Path::new("C:\\Users\\utilisateur\\OneDrive\\Documents\\00-a-garder-00\\NeuraDesk"),
                "l'école \"2026\"".to_string(),
            )
        }
        // **LE LECTEUR DE VIDÉOS** — la fenêtre native (GDI + libVLC), ouverte
        // sur `NEURADESK_DEBUG_FICHIER`. ⚠️ **ELLE N'EST PAS PHOTOGRAPHIABLE** :
        // toute la fenêtre est exclue de la capture externe
        // (`WDA_EXCLUDEFROMCAPTURE`) et le harnais ne relire que les surfaces
        // D3D11. Ce qui se vérifie ici est donc le VOISINAGE, dont la preuve
        // est dans le journal (voir `win32::lecteur_video::debug_fleche`).
        Some("lecteur") => {
            match std::env::var("NEURADESK_DEBUG_FICHIER").ok().map(std::path::PathBuf::from) {
                Some(fichier) => {
                    // Comme la visionneuse : le harnais ne vient d'aucune
                    // moitié du dash, l'ordre par défaut.
                    if let Err(raison) = crate::win32::lecteur_video::ouvrir(&fichier, crate::win32::sous_dock::Tri::default()) {
                        eprintln!("[neuradesk][capture] lecteur : {raison}");
                    }
                }
                None => eprintln!("[neuradesk][capture] lecteur : NEURADESK_DEBUG_FICHIER est vide"),
            }
        }
        // **LE SÉLECTEUR DE COULEURS** — le TROISIÈME de la même famille,
        // et pour la même raison que les deux ci-dessus : c'est une
        // fenêtre qui taille son contenu, et son défaut du 2026-10-08
        // (« la fenêtre ne montre pas tout son contenu ») ne se voyait
        // que sur le RECT D'OUVERTURE RÉEL — à une taille de commodité,
        // il aurait fallu recalculer de tête ce que la capture devait
        // montrer. Elle s'ouvre ici à sa vraie taille, puis se
        // redimensionne elle-même sur la mesure de son contenu (voir
        // `cef_couleurs::appliquer_hauteur`).
        // (`montrer` rend « vient d'être créée », qui ne sert pas ici —
        // les autres bras de ce `match` rendent `()`.)
        Some("couleurs") => {
            let _ = crate::win32::cef_couleurs::montrer(&gfx, echelle_debug);
        }
        _ => {}
    }
}
