//! « Tout à zéro » : le bouton des Réglages qui ramène à 0 toutes les
//! temporisations de l'interface — fondus (menus, infobulles, aperçus,
//! fenêtres, sphères), délais de survol et durée du dépliement des icônes.
//!
//! Chaque réglage passe par SON setter et SON fichier de config, comme si
//! l'utilisateur avait poussé le curseur au minimum : le bornage reste dans
//! les modules (ils acceptent 0 pour ces grandeurs).
//!
//! Ne touche PAS aux animations décoratives en boucle du logo (couleur,
//! rotation, zoom) : ce sont des périodes, pas des attentes, et 0 n'y a pas de
//! sens.

use crate::config;

/// Pose toutes les temporisations à 0 et les enregistre.
pub fn tout_mettre_a_zero() {
    crate::win32::window_previews::set_fade_ms(0.0);
    config::save_preview_fade_ms(crate::win32::window_previews::fade_ms());

    crate::win32::fade::set_menu_fade_ms(0.0);
    config::save_menu_fade_ms(crate::win32::fade::menu_fade_ms());
    crate::win32::fade::set_tooltip_fade_ms(0.0);
    config::save_tooltip_fade_ms(crate::win32::fade::tooltip_fade_ms());

    crate::win32::desktop_previews::set_fade_ms(0.0);
    config::save_desktop_preview_fade_ms(crate::win32::desktop_previews::fade_ms());
    crate::win32::desktop_previews::set_hover_delay_ms(0.0);
    config::save_desktop_preview_hover_delay_ms(crate::win32::desktop_previews::hover_delay_ms());

    crate::win32::tooltip::set_hover_delay_secs(0.0);
    config::save_tooltip_delay_secs(crate::win32::tooltip::hover_delay().as_secs_f32());

    let reglages = crate::ui::empilement::modifier(|r| {
        crate::ui::empilement::regler(r, "duree", "0");
    });
    config::save_empilement(&reglages);

    crate::win32::fondu_fenetres::regler_duree_fondu_ouverture(0);
    crate::win32::fondu_fenetres::regler_duree_fondu_fermeture(0);
    config::save_fondu_neuradesk_durees(
        crate::win32::fondu_fenetres::duree_fondu_ouverture_ms(),
        crate::win32::fondu_fenetres::duree_fondu_fermeture_ms(),
    );

    for sens in ["ouverture", "fermeture"] {
        crate::win32::cef_sphere::regler_fondu(sens, "0");
        crate::win32::cef_fenetres::regler_fondu(sens, "0");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_bornes_acceptent_zero() {
        assert_eq!(crate::win32::window_previews::MIN_FADE_MS, 0.0);
        assert_eq!(crate::win32::tooltip::MIN_HOVER_DELAY_SECS, 0.0);
        assert_eq!(crate::win32::fondu_fenetres::DUREE_FONDU_MIN_MS, 0);
        assert_eq!(crate::win32::cef_fenetres::FONDU_MIN_MS, 0);
        assert_eq!(crate::win32::cef_sphere::FONDU_MIN_MS, 0);
        assert_eq!(crate::ui::empilement::DUREE_MIN_MS, 0);
    }

    #[test]
    fn zero_est_accepte_par_les_setters_sans_ecrire_la_config() {
        // Les setters seuls (sans `config::save_*`) : on vérifie que 0 tient.
        crate::win32::window_previews::set_fade_ms(0.0);
        assert_eq!(crate::win32::window_previews::fade_ms(), 0.0);
        crate::win32::tooltip::set_hover_delay_secs(0.0);
        assert_eq!(crate::win32::tooltip::hover_delay().as_secs_f32(), 0.0);
        let mut e = crate::ui::empilement::Empilement::DEFAUT;
        assert!(crate::ui::empilement::regler(&mut e, "duree", "0"));
        assert_eq!(e.duree_ms, 0);
        let _ = tout_mettre_a_zero as fn();
    }
}
