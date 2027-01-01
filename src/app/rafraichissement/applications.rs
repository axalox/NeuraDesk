//! Rafraîchissement périodique : applications.

use super::*;

pub(in crate::app) fn rafraichir(
    window: &Window,
    gfx: &GfxDevice,
    open_windows: &mut Vec<app_identity::OpenWindow>,
    dynamic_apps: &mut Vec<String>,
    dynamic_notified: &mut Vec<Vec<String>>,
    dynamic_icon_base: &mut Option<usize>,
    dynamic_icon_textures: &mut Vec<Option<Texture>>,
    own_exe_name: &String,
    media_is_playing: &mut bool,
    media_title_text: &mut String,
    media_title_texture: &mut Option<(Texture, f32, f32)>,
    media_title_font_px: &mut i32,
    features: &mut Features,
    pinned_process_names: &mut Vec<String>,
    winpins: &[taskbar_pins::TaskbarPin],
    dock: &mut Dock,
    winpin_icon_base: &mut usize,
    pinned_notified: &mut Vec<Vec<String>>,
    winpin_notified: &mut Vec<Vec<String>>,
    layout: &DockLayout,
) -> Result<(), Box<dyn Error>> {

    let mut pinned_targets: Vec<WindowTarget> = pinned_process_names
        .iter()
        .map(|name| WindowTarget::process(name.as_str()))
        .collect();
    pinned_targets.extend(winpins.iter().filter_map(|pin| pin.target.clone()));
    let detected = unlisted_open_apps(&open_windows, &pinned_targets, &own_exe_name);
    // L'ORDRE AFFICHÉ est celui de la session, PAS celui de la
    // détection : `open_windows` énumère par `EnumWindows`, donc en
    // ordre Z, et la liste changerait d'ordre à chaque bascule
    // d'application — voir `merge_dynamic_order`.
    let dynamic_exes = merge_dynamic_order(&dynamic_apps, &detected);

    // Comparaison SANS LA CASSE, comme partout dans ce module — la casse
    // de `detected` est celle de la PREMIÈRE fenêtre rencontrée (voir
    // `unlisted_open_apps`), donc du Z-order : deux fenêtres du même
    // exécutable peuvent la faire varier d'une seconde à l'autre, et une
    // comparaison exacte prendrait ce simple changement de casse pour un
    // changement d'ensemble — reconstruction des icônes et rechargement
    // de TOUTES leurs textures, une fois par seconde.
    //
    // Les icônes ne sont RECRÉÉES que quand la LISTE change : les
    // refaire à chaque seconde jetterait leurs textures et ferait
    // clignoter la barre.
    let unchanged = dynamic_exes.len() == dynamic_apps.len()
        && dynamic_exes.iter().zip(dynamic_apps.iter()).all(|(new, old)| new.eq_ignore_ascii_case(old));
    if !unchanged {
        // Journal de diagnostic (voir `diag`, doc de module) : c'est LE
        // changement d'état de ce bloc — la liste des applications
        // ouvertes non épinglées, dont dépendent les trois listes
        // parallèles ci-dessous. Inerte sans `NEURADESK_DIAG`.
        // ⭐ Quelles FENÊTRES ont été retenues, pas seulement quelles
        // applications en sont sorties (2026-10-29 : l'Explorateur a des
        // fenêtres visibles, titrées et retenues par l'énumération, et
        // n'apparaît pas ici — il faut savoir laquelle des deux étapes le
        // perd). Écrit seulement quand la liste CHANGE.
        crate::diag!(
            "fenetres retenues ({}) : {:?}",
            open_windows.len(),
            open_windows.iter().map(|w| w.exe.as_str()).collect::<Vec<_>>()
        );
        crate::diag!(
            "apps ouvertes {} -> {} : {:?}",
            dynamic_apps.len(),
            dynamic_exes.len(),
            dynamic_exes
        );                *dynamic_icon_base = Some(dock.set_dynamic_apps(dynamic_exes.len()));                dock.set_dynamic_exes(dynamic_exes.clone());
        if let Some(base) = *dynamic_icon_base {
            let winpin_targets: Vec<Option<WindowTarget>> = winpins.iter().map(|pin| pin.target.clone()).collect();
            for (index, parent) in profile_parents(
                &dynamic_exes,
                &open_windows,
                &pinned_process_names,
                &winpin_targets,
                *winpin_icon_base,
                base,
            ) {
                dock.place_after(index, parent);
            }
        }
        // Icône prise sur l'EXÉCUTABLE, par `SHGetFileInfoW` — l'API
        // éprouvée pour les épingles, et non `ExtractIconExW`, qui rate
        // des cas (voir `taskbar_pins::shell_icon_rgba`, doc).
        *dynamic_icon_textures = dynamic_exes
            .iter()
            .map(|key| {
                let window = open_windows.iter().find(|w| w.has_dynamic_key(key))?;
                // **Un profil de navigateur : son `Google Profile.ico`**,
                // que Chrome compose LUI-MÊME — le logo du navigateur
                // badgé de l'avatar du profil (vu le 2026-09-25), celle
                // de la barre des tâches. Firefox n'en a pas : son
                // icône est composée ici, avec l'avatar du profil (voir
                // `win32::firefox_profiles`). Repli sur l'exécutable.
                let profile_icon = window.profile.as_ref().and_then(|profile| {
                    profile
                        .icon
                        .as_deref()
                        .and_then(|icon| taskbar_pins::ico_file_rgba(std::path::Path::new(icon)))
                        .or_else(|| {
                            profile.badge.as_ref().and_then(|badge| {
                                crate::win32::firefox_profiles::badged_icon_rgba(
                                    std::path::Path::new(&window.exe_path),
                                    badge,
                                )
                            })
                        })
                });
                // **Application EMPAQUETÉE : l'icône vient de son
                // identité de PAQUET, pas de son exécutable** — DÉFAUT
                // RÉEL SIGNALÉ : « WhatsApp n'a pas son icône ».
                // MESURÉ : `WhatsApp.Root.exe` est un stub dont le
                // fichier ne porte aucune icône, alors que son processus
                // annonce `5319275A.WhatsAppDesktop_…!App`. C'est le
                // même chemin que les épingles UWP du Store (voir
                // `taskbar_pins::shell_item_info`).
                let rgba = profile_icon.or_else(|| match window.process_aumid.as_deref() {
                    Some(aumid) => taskbar_pins::shell_item_info(&format!(r"shell:AppsFolder\{aumid}"))
                        .and_then(|(_, icon)| icon),
                    None => taskbar_pins::shell_icon_rgba(std::path::Path::new(&window.exe_path)),
                });
                rgba.and_then(|(w, h, rgba)| Texture::from_rgba(&gfx.device, w, h, &rgba).ok())
            })
            .collect();
        if let Some(base) = *dynamic_icon_base {
            for (i, texture) in dynamic_icon_textures.iter().enumerate() {
                if let Some(icon) = dock.icons.get_mut(base + i) {
                    // Comme les épingles : marquée « à texture externe »
                    // SEULEMENT si elle existe — sinon le dock dessine
                    // son repli, qui se lit maintenant comme un
                    // emplacement vide (voir `set_dynamic_apps`).
                    icon.external_texture = texture.is_some();
                }
            }
        }
        *dynamic_apps = dynamic_exes;
    }

    // NOTIFICATIONS (voir `win32::notification`) — même cadence d'une
    // seconde que le reste de ce bloc, et c'est le bon endroit : la
    // résolution a besoin de `open_windows`, rafraîchi juste au-dessus.
    //
    // Elle confronte chaque identifiant non lu aux identités que le dock
    // sait déjà reconnaître, par DEUX chemins complémentaires, et sans
    // jamais deviner :
    // - l'identifiant qui NOMME un exécutable — MESURÉ : une
    //   notification d'application de bureau porte un chemin terminé par
    //   son `.exe` (`win32::notification::exe_named_by` ne rend un nom que
    //   dans ce cas, et se tait sur tout identifiant opaque) ;
    // - l'identifiant qu'une fenêtre OUVERTE déclare, par l'une ou
    //   l'autre de ses deux identités (voir `OpenWindow::matches_aumid`)
    //   — le cas des applications du Store.
    notification::poll();
    // ⭐ **LES NOTIFICATIONS DE WINDOWS DANS LE BANDEAU** — voir
    // `win32::toast_veille`. Gratuit quand la fonctionnalité est
    // éteinte (elle est désactivée par défaut) : la première chose que
    // fait `surveiller` est de le constater.
    crate::win32::toast_veille::surveiller();
    // La demande de droits que Windows garde en attente (voir `win32::demande_droits`).
    crate::win32::demande_droits::surveiller();
    crate::win32::lecture_voix::surveiller_notifications();
    // REMAPPAGE DE TOUCHES : visibilité de l'applet PRIMAIRE, secours, capture (voir `win32::remappage`).
    crate::win32::remappage::suivre(features.remappage_touches);
    let unread = notification::unread_aumids();
    let aumids_of = |exe: &str| -> Vec<String> {
        unread
            .iter()
            .filter(|aumid| {
                notification::exe_named_by(aumid).is_some_and(|named| named.eq_ignore_ascii_case(exe))
                    || open_windows.iter().any(|w| w.matches_aumid(aumid) && w.exe.eq_ignore_ascii_case(exe))
            })
            .cloned()
            .collect()
    };
    *pinned_notified = pinned_process_names.iter().map(|name| aumids_of(name)).collect();
    // Un profil de navigateur n'a pas d'exécutable à lui : seules ses
    // fenêtres le désignent.
    *dynamic_notified = dynamic_apps
        .iter()
        .map(|key| {
            if app_identity::is_profile_key(key) {
                unread
                    .iter()
                    .filter(|aumid| open_windows.iter().any(|w| w.has_dynamic_key(key) && w.matches_aumid(aumid)))
                    .cloned()
                    .collect()
            } else {
                aumids_of(key)
            }
        })
        .collect();
    *winpin_notified = winpins
        .iter()
        .map(|pin| match &pin.target {
            Some(WindowTarget::Process(name)) => aumids_of(name),
            // Une épingle du Store porte son identité de paquet : c'est
            // la SEULE façon d'attraper une application sans fenêtre
            // ouverte, donc sans exécutable à confronter.
            Some(WindowTarget::Aumid(aumid)) => {
                unread.iter().filter(|n| n.eq_ignore_ascii_case(aumid)).cloned().collect()
            }
            Some(WindowTarget::Profile(_)) | None => Vec::new(),
        })
        .collect();
    // Ce que des icônes ont PRIS EN CHARGE — ce que personne ne réclame
    // finit acquitté d'office, sinon une notification dont l'application
    // n'a pas d'icône au dock serait impossible à éteindre (voir
    // `win32::notification::UNCLAIMED_POLLS_BEFORE_ACK`).
    let mut claimed: Vec<String> = Vec::new();
    claimed.extend(pinned_notified.iter().flatten().cloned());
    claimed.extend(winpin_notified.iter().flatten().cloned());
    claimed.extend(dynamic_notified.iter().flatten().cloned());
    notification::report_claimed(&claimed);

    // Contrôles multimédias (voir `win32::media`) : même cadence
    // que le reste de ce bloc, `None` masque le widget plutôt que
    // d'afficher un titre obsolète/inventé.
    let now_playing = media::now_playing();
    *media_is_playing = now_playing.as_ref().map(|n| n.is_playing).unwrap_or(false);
    let title_text = now_playing
        .map(|n| if n.artist.is_empty() { n.title } else { format!("{} — {}", n.title, n.artist) })
        .map(|t| truncate_with_ellipsis(&t, MEDIA_TITLE_MAX_CHARS))
        .unwrap_or_default();
    let now_font_px = topbar::media_title_font_px(&layout, dock.topbar_text_size());
    if title_text != *media_title_text || now_font_px != *media_title_font_px {
        *media_title_text = title_text;
        *media_title_font_px = now_font_px;
        *media_title_texture = if media_title_text.is_empty() {
            None
        } else {
            let (texture, w, h) =
                // Le titre d'une VIDÉO ou d'un morceau : jamais traduit.
                crate::ui::langue::sans_traduction(|| text::render_text(&gfx.device, &media_title_text, *media_title_font_px, topbar::MEDIA_TITLE_FONT_NAME, false))?;
            Some((texture, w as f32, h as f32))
        };
    }

    Ok(())
}
