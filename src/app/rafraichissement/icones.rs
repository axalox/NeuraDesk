//! Rafraîchissement périodique : icones.

use super::*;

pub(in crate::app) fn rafraichir(
    window: &Window,
    gfx: &GfxDevice,
    open_windows: &mut Vec<app_identity::OpenWindow>,
    tray_flux_revision: &mut u64,
    tray_par_flux: &mut Vec<bool>,
    tray_flux_cases: &mut Vec<Option<(u32, u32)>>,
    tray_entries: &mut Vec<crate::win32::tray_icons::TrayIcon>,
    tray_icon_base: &mut Option<usize>,
    tray_icon_textures: &mut Vec<Option<Texture>>,
    snapshots: &mut Vec<crate::win32::tray_icons::TrayIconSnapshot>,
    tray_hidden_identified: &mut bool,
    tray_identity: &mut Vec<(String, String, usize)>,
    noms_identifies: &mut Vec<(CleIdentifiee, String)>,
    dock: &mut Dock,
) {

    // ---- IDENTIFIER LES ICÔNES MASQUÉES QUI N'ONT PAS DE NOM ---------
    //
    // MESURÉ : trois des trente et une entrées MASQUÉES n'ont AUCUN nom
    // dans UI Automation — ni aide, ni description, ni valeur, tout est
    // vide. Windows n'en expose aucun, donc le rapprochement par nom (voir
    // `match_snapshot`) ne peut rien pour elles : elles s'affichaient en
    // point gris, avec un survol muet.
    //
    // On ne devine pas : le PANNEAU DE DÉBORDEMENT est capturé quand le
    // chevron est ouvert — même motif que la capture des visibles
    // ci-dessus —, l'icône est découpée à son rectangle, et son IMAGE est
    // comparée aux instantanés du registre. Le plus ressemblant
    // l'identifie, et le registre porte alors son EXÉCUTABLE.
    //
    // ⚠️ **ON RÉESSAIE À LA SECONDE, ET C'EST INDISPENSABLE** : le panneau
    // n'est peint que chevron OUVERT, et l'utilisateur peut l'ouvrir
    // longtemps après le démarrage — une seule tentative au démarrage ne
    // verrait jamais rien. La liste des instantanés doit donc avoir été
    // lue, d'où `!snapshots.is_empty()`.
    if crate::win32::tray_icons::is_enabled()
        && !*tray_hidden_identified
        && !snapshots.is_empty()
    {
        if let Some(bande) = crate::win32::tray_icons::grab_overflow_panel() {
            dump_bande("panneau", bande.1.0, bande.1.1, &bande.1.2);
            // Une seule tentative : le panneau EST ouvert, et il se
            // referme dès que la souris s'en écarte — attendre le tour
            // suivant serait le perdre.
            *tray_hidden_identified = true;

            // ⚠️ **LES RECTANGLES DE `tray_entries` PEUVENT ÊTRE PÉRIMÉS, ET
            // C'EST MESURÉ.** La liste vient du dernier CHANGEMENT DE LISTE ;
            // le panneau, lui, peut avoir DÉFILÉ depuis. La découpe se fait
            // alors sur la mauvaise rangée — et le piège est vicieux :
            // l'écart mesuré est **MEILLEUR**, parce qu'une cellule voisine
            // ressemble parfaitement à l'instantané de l'application
            // voisine. MESURÉ le 2026-09-21 : la MÊME cellule anonyme était
            // nommée « pCloud » (écart 17) sur une passe et
            // « CPUSetSetter » (écart **8**) sur la suivante — « CPU Set
            // Setter » étant sa voisine d'une rangée.
            //
            // **LA CAPTURE EST DÉJÀ FAITE** (les pixels sont pris) : il ne
            // reste qu'à demander des rectangles FRAIS pour la découper.
            // C'est l'ORDRE du dépôt — capturer AVANT d'énumérer —, parce
            // que le panneau se referme dès que la souris s'en écarte et que
            // l'énumération, elle, prend du temps.
            let frais = crate::win32::tray_icons::enumerate();
            // ⛔ **PLUS DE `tray_entries = frais`, MÊME SI LES LISTES SONT
            // IDENTIQUES** : cela remplaçait AUSSI les rectangles de la
            // barre, qui pointent hors écran panneau ouvert — voir
            // `reprendre_les_rectangles_masques`, qui ne reprend que ceux
            // des masquées, et vérifie l'ordre lui-même.
            if reprendre_les_rectangles_masques(&frais, &mut *tray_entries) {
                // ⚠️ **PANNEAU OUVERT, UI AUTOMATION NE REND QUE LES
                // MASQUÉES** — mesuré le 2026-10-02 : 36 fraîches contre 47
                // (les 11 de la barre manquent). La comparaison complète
                // échouait donc à chaque fois, et les rectangles frais
                // étaient jetés — c'est ce qui faisait « 0 identifiée » à
                // l'identité par GUID. Ici, l'ordre est vérifié identique
                // sur les seules MASQUÉES, et seuls leurs rectangles sont
                // repris.
                crate::diag!(
                    "zone de notification : panneau ouvert — rectangles des {} masquee(s) repris",
                    frais.len()
                );
            } else {
                // On NE s'aligne PAS par index sur une composition qui a
                // changé : cela nommerait la mauvaise cellule, c'est-à-dire
                // exactement le défaut qu'on répare. On garde le
                // comportement d'aujourd'hui, et on le DIT — un silence ici
                // se lirait comme « les rectangles étaient frais ».
                crate::diag!(
                    "zone de notification : panneau ouvert, mais la composition de la \
                     liste a changé ({} fraîche(s) contre {}) — rectangles possiblement \
                     périmés, la mesure peut viser la mauvaise cellule",
                    frais.len(),
                    tray_entries.len()
                );
            }

            // ---- L'IDENTITÉ PAR GUID, ET ELLE PASSE EN PREMIER --------
            //
            // **C'EST ICI, ET NULLE PART AILLEURS.** Le panneau vient
            // d'être confirmé OUVERT, et c'est la seule fenêtre où les
            // entrées masquées ont un rectangle : panneau FERMÉ,
            // `enumerate()` les rend toutes à `0,0 0x0` — mesuré. Les
            // interroger ailleurs ne nommerait que les visibles, qui ont
            // déjà un nom.
            //
            // Et AVANT la boucle d'images : le panneau se referme dès que
            // la souris s'en écarte ; une capture d'écran et 142 lectures
            // de registre sont déjà derrière nous, 38 appels au shell ne
            // doivent pas attendre un tour de plus.
            //
            // Le chemin est SANS RISQUE : `Shell_NotifyIconGetRect`
            // interroge, elle ne modifie rien, n'installe aucune fenêtre
            // et ne demande aucun privilège.
            let (identifiees, situes) =
                crate::win32::tray_icons::identify_icons_by_guid(&tray_entries, &snapshots);
            let identifiees = garder_si_les_temoins_concordent(identifiees, &tray_entries, &snapshots);
            let guid_lus = snapshots.iter().filter(|i| i.guid.is_some()).count();
            let mut nommees = 0usize;
            let mut reappliquees = 0usize;
            // L'identité relevée REMPLACE celle de la passe précédente :
            // elle décrit la disposition courante.
            tray_identity.clear();
            for (index_icone, index_instantane) in &identifiees {
                let icone = &tray_entries[*index_icone];

                // **L'IDENTITÉ EST MÉMORISÉE POUR LES PASSES SUIVANTES**,
                // et l'icône en profite TOUT DE SUITE — sans quoi il
                // faudrait attendre un changement de liste qui peut ne
                // jamais venir.
                tray_identity.push((
                    icone.class.clone(),
                    icone.name.clone(),
                    *index_instantane,
                ));
                if let Some(base) = *tray_icon_base {
                    // ⚠️ **ON NE RÉÉCRIT QUE SI LA BRANCHE D'IDENTITÉ A
                    // SERVI** — la provenance le dit. Sans cette garde, un
                    // instantané dont le PNG ne se décode pas retomberait
                    // sur les rapprochements par nom **avec une liste
                    // d'applications installées VIDE** (`&[]`), donc sur un
                    // résultat PLUS PAUVRE que celui déjà à l'écran : une
                    // régression déguisée en correctif.
                    let (texture, provenance) = tray_icon_texture(
                        &gfx.device,
                        icone,
                        &open_windows,
                        &snapshots,
                        &[],
                        Some(*index_instantane),
                    );
                    // Le FLUX passe avant l'instantané du registre.
                    if provenance.starts_with("identité:") && tray_par_flux.get(*index_icone) != Some(&true) {
                        if let (Some(texture), Some(slot)) =
                            (texture, tray_icon_textures.get_mut(*index_icone))
                        {
                            *slot = Some(texture);
                            if let Some(icon_slot) = dock.icons.get_mut(base + *index_icone) {
                                icon_slot.external_texture = true;
                            }
                            reappliquees += 1;
                        }
                    }
                }

                // **LE COUPLE, JOURNALISÉ MÊME QUAND ON NE NOMME PAS.**
                //
                // C'est cette ligne qui rend la mesure VÉRIFIABLE : le
                // compte « 5 identifiée(s) » ne dit pas si ce sont les
                // BONNES. Le nom que UI Automation donne à la cellule, lu
                // À CÔTÉ de l'exécutable qu'on lui attribue, dit si
                // l'appariement est juste — et sans elle, un décalage
                // estimé de travers resterait invisible.
                crate::diag!(
                    "zone de notification : identité par GUID — cellule {:?} \
                     (rectangle {},{}) = {} — {}",
                    icone.name.lines().next().unwrap_or("").trim(),
                    icone.rect.left,
                    icone.rect.top,
                    snapshots[*index_instantane].executable,
                    if icone.name.trim().is_empty() {
                        "SANS NOM, à nommer"
                    } else {
                        "déjà nommée, on n'y touche pas"
                    }
                );

                // ⚠️ **L'INVARIANT, REVÉRIFIÉ AU MOMENT D'ÉCRIRE.** Le
                // `name` d'une entrée est son INFOBULLE VIVANTE, et elle
                // porte souvent une information utile (« Haut-parleurs :
                // 45 % », un SSID). L'écraser par un nom d'exécutable
                // serait une RÉGRESSION : cette voie est purement
                // ADDITIVE, et elle ne comble que le vide.
                //
                // `from_shell` en plus : une icône du shell n'a aucune
                // application dont prendre le nom.
                if icone.from_shell || !icone.name.trim().is_empty() {
                    continue;
                }
                let Some(nom) = crate::win32::tray_icons::name_from_executable(
                    &snapshots[*index_instantane].executable,
                ) else {
                    continue;
                };
                dock.set_tray_name(*index_icone, nom.clone());
                nommees += 1;
                // Mémorisé comme la voie par image : sans cela, le premier
                // changement de liste rendrait le nom au texte de repli.
                if let Some(cle) = cle_identifiee(&tray_entries, *index_icone) {
                    noms_identifies.retain(|(connue, _)| *connue != cle);
                    noms_identifies.push((cle, nom.clone()));
                }
            }
            // **LA LIGNE QUI REND LE SILENCE DÉCIDABLE** : elle sépare les
            // trois échecs qu'on ne saurait pas distinguer autrement — le
            // registre ne porte pas d'`IconGuid` (0 lu), le shell refuse
            // de situer (0 situé), ou il situe mais rien ne correspond
            // (situé > 0, nommée 0).
            crate::diag!(
                "zone de notification : identité par GUID — {guid_lus} GUID lu(s), \
                 {situes} situé(s) par le shell, {} identifiée(s), {nommees} nommée(s), \
                 {reappliquees} icône(s) reprise(s) de l'identité",
                identifiees.len()
            );

            // **LE FLUX, SITUÉ PAR LE SHELL** — même mécanique que les
            // GUID juste au-dessus (décalage estimé par vote, voir
            // `tray_icons::estimate_panel_offset`), mais avec l'identité
            // EXACTE de chaque icône du flux. Rien n'y dépend d'un nom.
            *tray_flux_cases = situer_le_flux(&tray_entries);
            if tray_flux_cases.iter().any(Option::is_some) {
                *tray_flux_revision = u64::MAX;
            }

            if let Some(base) = *tray_icon_base {
                for (offset, icon) in tray_entries.iter().enumerate() {
                    if icon.zone != crate::win32::tray_icons::TrayZone::Hidden
                        || !icon.name.trim().is_empty()
                    {
                        continue;
                    }
                    let Some(cropped) =
                        crate::win32::tray_icons::crop_icon(bande.0, &bande.1, icon)
                    else {
                        continue;
                    };
                    let Some((index, ecart)) =
                        crate::win32::tray_icons::match_snapshot_by_image(&cropped, &snapshots)
                    else {
                        continue;
                    };
                    // L'écart est journalisé AVANT de trancher : c'est lui
                    // qui calibre `ECART_IMAGE_MAX`, et un seuil qu'on ne
                    // mesure pas est un seuil qu'on devine.
                    let retenu = ecart <= crate::win32::tray_icons::ECART_IMAGE_MAX;
                    crate::diag!(
                        "zone de notification : icône SANS NOM — meilleur candidat {:?} \
                         (écart {ecart}, seuil {}), {}",
                        snapshots[index].executable,
                        crate::win32::tray_icons::ECART_IMAGE_MAX,
                        if retenu { "RETENU" } else { "rejeté" }
                    );
                    // Un écart trop grand n'est pas une identification :
                    // mieux vaut laisser le point que nommer au hasard.
                    if !retenu {
                        continue;
                    }
                    let nom = std::path::Path::new(&snapshots[index].executable)
                        .file_stem()
                        .map(|tige| tige.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if nom.is_empty() {
                        continue;
                    }
                    let (largeur, hauteur, rgba) = &cropped;
                    if let Ok(texture) =
                        Texture::from_rgba(&gfx.device, *largeur, *hauteur, rgba)
                    {
                        if let Some(slot) = tray_icon_textures.get_mut(offset) {
                            *slot = Some(texture);
                        }
                        if let Some(icon_slot) = dock.icons.get_mut(base + offset) {
                            icon_slot.external_texture = true;
                        }
                    }
                    dock.set_tray_name(offset, nom.clone());
                    // **LE NOM EST AUSSI MÉMORISÉ**, sans quoi le prochain
                    // changement de liste le remplacerait par le texte de
                    // repli (voir `CleIdentifiee`).
                    if let Some(cle) = cle_identifiee(&tray_entries, offset) {
                        noms_identifies.retain(|(connue, _)| *connue != cle);
                        noms_identifies.push((cle, nom.clone()));
                    }
                    crate::diag!(
                        "zone de notification : icône SANS NOM identifiée par son image — \
                         \"{nom}\" (écart {ecart})"
                    );
                }
                // ---- PUIS PAR ÉLIMINATION, QUAND L'IMAGE NE PEUT PAS ----
                //
                // MESURÉ : l'icône de Discord est un **cercle blanc**, son
                // instantané du registre **le logo** — aucune comparaison
                // d'images ne les rapproche, et le rejet est CORRECT. Reste
                // l'élimination, qui n'est PAS une mesure (voir sa doc) :
                // on ne nomme que s'il reste UN SEUL candidat ET UNE SEULE
                // entrée anonyme à nommer.
                let anonymes: Vec<usize> = tray_entries
                    .iter()
                    .enumerate()
                    .filter(|(_, icon)| {
                        icon.zone == crate::win32::tray_icons::TrayZone::Hidden
                            && icon.name.trim().is_empty()
                    })
                    .map(|(offset, _)| offset)
                    .filter(|offset| {
                        // Celles que l'image vient de nommer ne sont plus
                        // anonymes : `set_tray_name` a déjà corrigé le
                        // survol, mais `tray_entries` garde le nom d'UI
                        // Automation, vide. On les écarte par le dock.
                        dock.tray_name(*offset)
                            .is_some_and(|nom| nom.starts_with("(sans nom"))
                    })
                    .collect();
                let deja_pris: Vec<String> = tray_entries
                    .iter()
                    .enumerate()
                    .filter_map(|(offset, icon)| {
                        let nom = dock
                            .tray_name(offset)
                            .unwrap_or(icon.name.as_str())
                            .trim()
                            .to_string();
                        (!nom.is_empty() && !nom.starts_with("(sans nom")).then_some(nom)
                    })
                    .collect();
                let exes: Vec<String> =
                    open_windows.iter().map(|window| window.exe.clone()).collect();
                let (retenu, candidats) = crate::win32::tray_icons::identify_by_elimination(
                    &deja_pris,
                    &exes,
                    &snapshots,
                );
                crate::diag!(
                    "zone de notification : {anonymes:?} entrée(s) anonyme(s), candidats \
                     par élimination : {candidats:?} ; {}",
                    match (anonymes.len(), retenu) {
                        (1, Some(index)) => format!("RETENU {}", snapshots[index].executable),
                        _ => "rien retenu (ambigu ou aucun candidat)".to_string(),
                    }
                );
                if let (1, Some(index), Some(offset)) =
                    (anonymes.len(), retenu, anonymes.first())
                {
                    let nom = std::path::Path::new(&snapshots[index].executable)
                        .file_stem()
                        .map(|tige| tige.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if !nom.is_empty() {
                        dock.set_tray_name(*offset, nom.clone());
                        crate::diag!(
                            "zone de notification : icône SANS NOM identifiée par \
                             ÉLIMINATION — \"{nom}\" (rapprochement, pas une mesure)"
                        );
                    }
                }
            }
        }
    }
}
