//! Harnais de capture, groupe 2.

use super::*;

pub(super) fn ouvrir(c: &Harnais<'_>, room: [i32; 4], echelle_debug: f32) {
    let window = c.window;
    let gfx = c.gfx;
    let layout = c.layout;
    match c.debug_capture.open.as_deref() {
        // La confirmation : même famille que `cef-spacer-size`, mais
        // c'est `ask` (message + action) et non `toggle` — la fenêtre
        // ne montre rien sans eux.
        Some("cef-fenetre-bureau") => {
            // `NEURADESK_DEBUG_FENETRE=<HWND>` : une fenêtre d'essai, sinon celle au premier plan.
            let cible = std::env::var("NEURADESK_DEBUG_FENETRE")
                .ok()
                .and_then(|v| v.parse::<isize>().ok())
                .map_or_else(|| unsafe { GetForegroundWindow() }, |v| windows::Win32::Foundation::HWND(v as *mut _));
            crate::win32::cef_fenetre_bureau::demander(cible, [200, 200, 840, 900], 1.0);
        }
        Some("cef-confirm") => {
            let (bw, bh) = (840, crate::win32::cef_popup::button_list_height(2, 0, 1));
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_confirm::ask(
                menu_rect((100, 100), bw, bh, s, room),
                &gfx,
                s,
                "Supprimer cet espace ?",
                crate::win32::cef_confirm::Confirmed::RemoveSpacer { index: 0, target: None },
            )
        }
        // La question sur la taille des barres, qui s'ouvre en DASH (voir `cef_confirm::en_dash`).
        Some("cef-confirm-taille") => crate::win32::cef_confirm::ask(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            echelle_debug,
            "Garder cette taille de barre ? Retour automatique dans 10 secondes.",
            crate::win32::cef_confirm::Confirmed::GarderTaille,
        ),
        Some("cef-spacer-size") => {
            // Une COTE est fournie : c'est la forme la plus complète du
            // popup (cote, colonnes, verrou — trois lignes) et la seule
            // dont la capture prouve quelque chose de neuf — la ligne
            // « Hauteur de zone » n'existe que là (voir
            // `cef_spacer_size`, doc de module). **Le blanc est `None`,
            // comme pour un vrai séparateur** : sa ligne n'est plus
            // offerte à celui-ci. Le cas d'un espace ordinaire se lit par
            // différence : une seule ligne (le blanc), et pas de cote.
            let (bw, bh) = (840, crate::win32::cef_spacer_size::popup_height(3));
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_spacer_size::toggle(menu_rect((100, 100), bw, bh, s, room), &gfx, s, 0, None, Some(400.0), 800.0, Some(2), 4, Some(false), None, false, None)
        }
        // La forme d'un espace ORDINAIRE : une seule ligne. Variante
        // distincte plutôt qu'une constante à changer, parce que les
        // deux formes doivent rester capturables SANS recompiler — et
        // parce que c'est la seule façon de vérifier que la seconde
        // ligne est bien MASQUÉE (et non simplement vide) quand Rust
        // annonce `cote: null`.
        Some("cef-spacer-size-plain") => {
            let (bw, bh) = (840, crate::win32::cef_spacer_size::popup_height(1));
            let s = menu_scale_qui_tient(bw, bh, echelle_debug, room);
            crate::win32::cef_spacer_size::toggle(menu_rect((100, 100), bw, bh, s, room), &gfx, s, 0, Some(20.0), None, 800.0, None, 4, None, None, false, None)
        }
        Some("cef-bar-size") => {
            let s = menu_scale_qui_tient(840, 330, echelle_debug, room);
            crate::win32::cef_bar_size::toggle(menu_rect((100, 100), 840, 330, s, room), &gfx, s, Bar::Top, 80.0, None)
        }
        Some("cef-voicemeeter") => {
            let s = menu_scale_qui_tient(2460, 1440, echelle_debug, room);
            crate::win32::cef_voicemeeter::toggle(menu_rect((100, 100), 2460, 1440, s, room), &gfx, s)
        }
        // **LE DASH DOSSIER** — il n'a ni icône propre ni raccourci : il
        // s'ouvre au SURVOL d'une icône de dossier de la barre du bas.
        // `NEURADESK_DEBUG_HOVER` saurait le faire, mais il faudrait lui
        // donner un index d'icône qui **change avec la composition du
        // dock** — donc un run qui se casse le jour où l'on épingle un
        // dossier de plus, en silence. Ce levier-ci ouvre directement sur
        // un dossier, comme le survol le ferait.
        //
        // ⚠️ **ON CHOISIT UN DOSSIER DIFFÉRENT DU PERSONNEL QUAND C'EST
        // POSSIBLE** : deux moitiés montrant la MÊME grille ne
        // prouveraient rien — ni que chacune a son dossier, ni que la
        // droite a le sien. La capture doit pouvoir les distinguer à
        // l'œil.
        Some("sous-dock") => {
            let personnel = crate::win32::cef_sous_dock::dossier_personnel().actif;
            let epingles: Vec<std::path::PathBuf> = crate::config::load_barre_du_bas()
                .into_iter()
                .filter_map(|element| match element {
                    crate::config::ElementBarre::Dossier(d) => Some(d.chemin),
                    crate::config::ElementBarre::Separateur(_) => None,
                })
                .collect();
            let gauche = epingles
                .iter()
                .find(|chemin| **chemin != personnel)
                .or_else(|| epingles.first())
                .cloned()
                .unwrap_or_else(|| personnel.clone());
            crate::win32::cef_sous_dock::ouvrir(
                dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
                &gfx,
                Some(&gauche),
                &personnel,
            );
        }
        // **LA VISIONNEUSE** — une vraie fenêtre, ouverte sur un fichier.
        //
        // ⚠️ **LE FICHIER VIENT DE `NEURADESK_DEBUG_FICHIER`**, et à
        // défaut d'un fichier qui EXISTE TOUJOURS à côté de l'exe
        // (`assets/popups/style.css`, copié par `build.rs`). Un chemin en
        // dur vers un fichier de l'utilisateur ferait échouer le run sur
        // une autre machine, et l'échec serait muet : la fenêtre
        // s'ouvrirait sur « lecture impossible ». C'est justement ce que
        // cette page sait montrer — mais un run de capture doit
        // photographier le cas NORMAL.
        Some("visionneuse") => {
            let fichier = std::env::var("NEURADESK_DEBUG_FICHIER")
                .map(std::path::PathBuf::from)
                .ok()
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| exe.parent().map(|d| d.join("assets/popups/style.css")))
                });
            match fichier {
                Some(fichier) => {
                    // Le harnais ne vient d'aucune moitié du dash dossier :
                    // l'ordre par défaut, que la flèche suivra.
                    if let Err(raison) = crate::win32::cef_visionneuse::montrer(&gfx, &fichier, crate::win32::sous_dock::Tri::default()) {
                        eprintln!("[neuradesk][capture] visionneuse : {raison}");
                    }
                }
                None => eprintln!("[neuradesk][capture] visionneuse : aucun fichier a montrer"),
            }
        }
        // LA FENÊTRE DES CARACTÈRES — le levier existe AVANT l'applet, et
        // c'est délibéré : c'est la seule façon d'éprouver la frappe vers
        // une autre application sans avoir câblé quarante sites d'abord.
        // ⚠️ **LE RECT EST CELUI DE L'OUVERTURE RÉELLE**, jamais un rectangle
        // de commodité : une capture prise à une autre taille ne dirait rien
        // de ce que l'utilisateur voit. C'est ce rectangle qui a rendu le
        // défaut du 2026-10-06 visible — à 480×340 de commodité, la grille
        // était rognée au tiers et la capture le montrait.
        Some("caracteres") => crate::win32::cef_caracteres::toggle(
            crate::win32::cef_caracteres::rect_pour_ecran_primaire(),
            &gfx,
        ),
        // Idem pour les kaomojis : la MÊME ouverture réelle, jamais un
        // rectangle de commodité.
        Some("kaomoji") => crate::win32::cef_kaomoji::toggle(
            crate::win32::cef_kaomoji::rect_pour_ecran_primaire(),
            &gfx,
        ),
        // Les symboles phonétiques, même famille et même règle.
        Some("phonetique") => crate::win32::cef_phonetique::toggle(
            crate::win32::cef_phonetique::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("maths") => crate::win32::cef_maths::toggle(
            crate::win32::cef_maths::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("conjugaison") => crate::win32::cef_conjugaison::toggle(
            crate::win32::cef_conjugaison::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("enregistrer") => crate::win32::cef_enregistrer::toggle(
            crate::win32::cef_enregistrer::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("jeu2048") => crate::win32::cef_jeu2048::toggle(
            crate::win32::cef_jeu2048::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("cinq_ou_plus") => crate::win32::cef_cinq_ou_plus::toggle(
            crate::win32::cef_cinq_ou_plus::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("quadrapassel") => crate::win32::cef_quadrapassel::toggle(
            crate::win32::cef_quadrapassel::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("lightsoff") => crate::win32::cef_lightsoff::toggle(
            crate::win32::cef_lightsoff::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("reversi") => crate::win32::cef_reversi::toggle(
            crate::win32::cef_reversi::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("bovo") => crate::win32::cef_bovo::toggle(
            crate::win32::cef_bovo::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("patience") => crate::win32::cef_patience::toggle(
            crate::win32::cef_patience::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("mascotte") => crate::win32::mascotte::afficher(true),
        Some("etagere") => crate::win32::cef_etagere::toggle(&gfx),
        Some("dns") => crate::win32::cef_dns::toggle(
            crate::win32::cef_dns::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("agenda") => crate::win32::cef_agenda::toggle(
            crate::win32::cef_agenda::rect_pour_ecran_primaire(),
            &gfx,
        ),
        Some("fonctionnement") => crate::win32::cef_fonctionnement::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            1.0,
        ),
        // Harnais : le dossier à analyser vient de `NEURADESK_DEBUG_DOUBLONS`.
        Some("cef-doublons") => crate::win32::cef_doublons::ouvrir(
            std::env::var_os("NEURADESK_DEBUG_DOUBLONS").map(std::path::PathBuf::from),
            &gfx,
        ),
        Some("apropos") => crate::win32::cef_apropos::toggle(
            crate::win32::cef_apropos::rect_pour_ecran_primaire(),
            &gfx,
        ),
        // L'éditeur de shaders — un DASH, ouvert comme le scanner.
        Some("shaders") => crate::win32::cef_shaders::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // L'éditeur des lueurs — un DASH, ouvert comme l'éditeur de shaders.
        Some("lueurs") => crate::win32::cef_lueurs::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        // L'éditeur des textures — un DASH, ouvert comme l'éditeur des lueurs.
        Some("textures") => crate::win32::cef_textures::toggle(
            dash_rect(window.screen_origin().unwrap_or((0, 0)), &layout),
            &gfx,
            std::env::var("NEURADESK_DEBUG_ECHELLE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0),
        ),
        _ => {}
    }
}
