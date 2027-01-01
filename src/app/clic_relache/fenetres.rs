//! Les applets en fenêtre et les actions.

use super::*;

/// Clic sur l’icône : clavier.
pub(super) fn clavier() {
    // CLAVIER VISUEL (DEMANDE, 2026-11-07) — une ACTION :
    // basculer `osk.exe` (l'afficher s'il est absent,
    // le fermer s'il est ouvert).
    crate::win32::clavier_visuel::basculer();
}

/// Clic sur l’icône : enregistrer.
pub(super) fn enregistrer(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // ENREGISTRER (DEMANDES, 2026-10-31) — une FENÊTRE de la
    // famille des symboles mathématiques.
    let rect = crate::win32::cef_enregistrer::rect_pour_ecran_primaire();
    crate::win32::cef_enregistrer::toggle(rect, &gfx);
}

/// Clic sur l’icône : observateur evenements.
pub(super) fn observateur_evenements() {
    // OBSERVATEUR D'ÉVÉNEMENTS — une ACTION de la même famille :
    // une console MMC, donc le MÊME piège d'élévation (voir
    // `win32::observateur_evenements`, qui passe par le shell).
    crate::win32::observateur_evenements::ouvrir();
}

/// Clic sur l’icône : maths.
pub(super) fn maths(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // LES SYMBOLES MATHÉMATIQUES (DEMANDE EXPLICITE, 2026-10-12)
    // — la jumelle des symboles phonétiques.
    let rect = crate::win32::cef_maths::rect_pour_ecran_primaire();
    crate::win32::cef_maths::toggle(rect, &gfx);
}

/// Clic sur l’icône : phonetique.
pub(super) fn phonetique(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // LES SYMBOLES PHONÉTIQUES (DEMANDE EXPLICITE, 2026-10-11)
    // — une FENÊTRE de la famille des kaomojis, centrée sur
    // l'écran PRIMAIRE.
    let rect = crate::win32::cef_phonetique::rect_pour_ecran_primaire();
    crate::win32::cef_phonetique::toggle(rect, &gfx);
}

/// Clic sur l’icône : kaomoji.
pub(super) fn kaomoji(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // KAOMOJIS (DEMANDE EXPLICITE, 2026-10-06) — la MÊME
    // famille que les caractères : une FENÊTRE CEF qui prend
    // le focus, dont la frappe vise la dernière fenêtre
    // étrangère retenue (voir `win32::cible_de_frappe`).
    //
    // ⚠️ **DEUX FENÊTRES INDÉPENDANTES, ET C'EST UN CHOIX DE
    // L'UTILISATEUR** (2026-10-06) : les accents et les kaomojis
    // peuvent être ouverts ENSEMBLE, chacun avec sa punaise et
    // sa place. D'où un module et une page à part, plutôt qu'un
    // second jeu dans la fenêtre des caractères.
    //
    // Le reste — le centre sur l'écran PRIMAIRE, la taille
    // dérivée du contenu — est le même calcul, et
    // `cef_kaomoji::rect_pour_ecran_primaire` porte la mesure.
    let rect = crate::win32::cef_kaomoji::rect_pour_ecran_primaire();
    crate::win32::cef_kaomoji::toggle(rect, &gfx);
}

/// Clic sur l’icône : caracteres.
pub(super) fn caracteres(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // CARACTÈRES ACCENTUÉS (DEMANDE EXPLICITE, 2026-10-06)
    // — une FENÊTRE native, ni popup CEF ni dash.
    //
    // ⚠️ **ELLE PREND LE FOCUS, ET C'EST ASSUMÉ** — décision
    // de l'utilisateur, informé : il l'a voulue « comme la
    // visionneuse ». La frappe vise donc la dernière
    // fenêtre ÉTRANGÈRE retenue (voir
    // `cef_caracteres::frapper_dans_la_cible`), et le clic
    // droit reste la voie garantie.
    //
    // Taille FIXE et non `dash_rect` : une grille de lettres
    // centrée dans toute la zone libre ferait une fenêtre
    // énorme pour 48 touches.
    //
    // ⛔ **LE CENTRE EST CELUI DE L'ÉCRAN PRIMAIRE, JAMAIS
    // CELUI DE LA DISPOSITION.** Le calcul vit dans
    // `cef_caracteres::rect_pour_ecran_primaire`, avec la
    // mesure : `active_layout.total_width`/`total_height` est
    // la ZONE CLIENTE du dock (3840×2088, pas 3840×2160), et
    // l'oublier décalait la fenêtre de toute la largeur de
    // l'autre écran dès que l'applet était cliquée sur un
    // écran secondaire. « Toujours le primaire » est une
    // décision de l'utilisateur (2026-10-06), et c'est déjà
    // ce que fait la visionneuse, dont celle-ci est la
    // copie.
    let rect = crate::win32::cef_caracteres::rect_pour_ecran_primaire();
    crate::win32::cef_caracteres::toggle(rect, &gfx);
}

/// Clic sur l’icône : couleurs.
pub(super) fn couleurs(c: &Contexte<'_>) {
    let Contexte { gfx, .. } = *c;
    // SÉLECTEUR DE COULEURS — **UNE VRAIE FENÊTRE**, le
    // seul applet du dépôt dans ce cas. Donc `montrer`
    // et JAMAIS `toggle` (voir `cef_popup::
    // montrer_fenetre`) : cliquer cette icône pendant que
    // la fenêtre est ouverte la RAMÈNE DEVANT, elle ne la
    // ferme pas. Et pas de `dash_rect` : une fenêtre n'a
    // pas la géométrie du dock, elle a la sienne.
    // ⛔ **1.0, ET C'EST LE RATIO DE LA PRIMAIRE — PAS
    // CELUI DE L'ÉCRAN CLIQUÉ.** Cette fenêtre s'ouvre
    // TOUJOURS sur la primaire (`cef_couleurs::
    // rect_defaut` : `SM_CXSCREEN`), donc son échelle
    // n'a aucune raison de suivre le dock d'où on l'a
    // lancée. Le ratio du secondaire la rendait ~33 %
    // plus petite que ses voisines.
    //
    // ⚠️ **FAUTE TROUVÉE EN REVUE, ET ELLE EST DE MOI** :
    // avant ce lot elle valait 0.5 (faux aussi, mais dans
    // l'autre sens) ; j'avais remplacé une erreur par une
    // autre. Si `rect_defaut` suit un jour le clic, cette
    // ligne devra suivre.
    crate::win32::cef_couleurs::montrer(&gfx, 1.0);
}
