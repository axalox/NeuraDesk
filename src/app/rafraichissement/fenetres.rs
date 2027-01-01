//! Rafraîchissement périodique : fenetres.

use super::*;

pub(in crate::app) fn rafraichir(
    gfx: &GfxDevice,
    tray_worker: &crate::win32::tray_worker::TrayWorker,
    open_windows: &mut Vec<app_identity::OpenWindow>,
    tray_flux_revision: &mut u64,
    tray_par_flux: &mut Vec<bool>,
    tray_flux_cases: &mut Vec<Option<(u32, u32)>>,
    tray_entries: &mut Vec<crate::win32::tray_icons::TrayIcon>,
    tray_icon_base: &mut Option<usize>,
    tray_icon_textures: &mut Vec<Option<Texture>>,
    tray_captured: &mut bool,
    snapshots: &mut Vec<crate::win32::tray_icons::TrayIconSnapshot>,
    tray_hidden_identified: &mut bool,
    tray_identity: &mut Vec<(String, String, usize)>,
    noms_identifies: &mut Vec<(CleIdentifiee, String)>,
    dock: &mut Dock,
) {

    // Applications OUVERTES mais NON ÉPINGLÉES — DEMANDE EXPLICITE.
    // Même cadence d'une seconde : leurs icônes apparaissent et
    // disparaissent avec les applications, ce que
    // `Dock::set_dynamic_apps` rend inoffensif pour la disposition
    // enregistrée (voir `Dock::icon_order`).
    // ---- ZONE DE NOTIFICATION (voir `win32::tray_icons`) -------------
    // **AVANT le bloc des applications ouvertes, et c'est une
    // CONTRAINTE** : `set_dynamic_apps` se termine par un `truncate` sur
    // SA base, donc la plage de notification doit vivre SOUS la sienne —
    // voir `Dock::set_tray_count`, qui porte la raison.
    if crate::win32::tray_icons::is_enabled() {
        // **LA LISTE VIENT DU FIL DE TRAVAIL.** `enumerate()` coûte **~64 ms
        // de médiane pour l'arbre entier** — mesuré, et non les 42 ms que la
        // doc annonçait — et les passait ici, sur le fil qui peint, à chaque
        // seconde : c'est la cause mesurée des saccades. Voir
        // `win32::tray_worker`, qui porte aussi la raison pour laquelle le
        // déplacement est possible sans état partagé.
        //
        // `None` = rien de neuf : la liste courante EST la bonne. On la
        // reprend telle quelle plutôt que de restructurer ce bloc — une
        // recopie de ~45 entrées coûte des microsecondes, contre les ~64 ms
        // qu'on vient de lui retirer, et elle évite de réindenter cent
        // cinquante lignes d'un chemin chaud.
        let detected = match tray_worker.poll() {
            Some(liste) => liste,
            None => tray_entries.clone(),
        };
        // ⚠️ **LA GARDE PORTE SUR UNE SIGNATURE STABLE, ET C'EST UN
        // CORRECTIF — L'APPLICATION GELAIT.**
        //
        // Elle portait sur `(classe, nom)`. Or **le nom d'une entrée
        // change TOUT SEUL, à chaque seconde** : le gestionnaire des tâches
        // y met son pourcentage de CPU (« … UC 26% », « … UC 33% » — mesuré
        // dans le journal). La garde était donc **toujours fausse**, et tout
        // ce qui suit se refaisait **chaque seconde** :
        //
        //   * `read_snapshots()` — ~570 lectures de registre ;
        //   * `enumerate_apps()` — un balayage du menu Démarrer ;
        //   * `tray_icon_texture` sur les 45 entrées — chacune pouvant
        //     décoder un PNG et créer une texture D3D11.
        //
        // `(classe, zone, from_shell)` ne bouge que si une **ICÔNE entre ou
        // sort** : c'est la seule chose qui justifie de tout reconstruire.
        //
        // **CE QUE ÇA COÛTE, ET QUI EST ASSUMÉ** : un nom d'ÉTAT (« Volume
        // … : 45 % », un SSID) ne se rafraîchit plus qu'au prochain
        // changement RÉEL de la liste. C'est le prix de la demande —
        // « ralentir les mises à jour de la zone de notification » — et il
        // porte sur un TEXTE, jamais sur la composition du miroir.
        let unchanged = same_composition(&tray_entries, &detected);
        if !unchanged {
            crate::diag!(
                "zone de notification {} -> {} : {:?}",
                tray_entries.len(),
                detected.len(),
                detected
                    .iter()
                    .map(|icon| icon.name.lines().next().unwrap_or("").trim())
                    .collect::<Vec<_>>()
            );
            *tray_icon_base = Some(dock.set_tray_count(detected.len()));
            // Le NOM affiché de chaque entrée : c'est lui qui rend une
            // icône de 27 px reconnaissable au survol (voir
            // `Dock::set_tray_names`).
            // Gardée à portée : l'identification par image, plus bas,
            // RÉÉCRIT le nom des entrées qu'elle reconnaît.
            let mut noms_affichage: Vec<String> = detected
                .iter()
                .enumerate()
                .map(|(offset, icon)| {
                    let nom = icon.name.lines().next().unwrap_or("").trim();
                    // **UNE ENTRÉE SANS NOM DOIT QUAND MÊME DIRE QUELQUE
                    // CHOSE.** MESURÉ : trois des trente et une entrées
                    // MASQUÉES n'ont aucun nom dans UI Automation —
                    // Windows n'en expose aucun. Un survol muet se lit
                    // comme une infobulle cassée ; ce texte dit que c'est
                    // l'ENTRÉE qui est anonyme, et pourquoi. Il peut être
                    // remplacé plus bas par un vrai nom, si l'image
                    // capturée permet de l'identifier.
                    if nom.is_empty() {
                        // **AVANT LE TEXTE DE REPLI, CE QU'UNE
                        // IDENTIFICATION A ÉTABLI.** Sans cette reprise,
                        // le nom trouvé par la voie par image était perdu
                        // au premier changement de liste — mesuré.
                        if let Some(cle) = cle_identifiee(&detected, offset) {
                            if let Some((_, garde)) =
                                noms_identifies.iter().find(|(candidate, _)| *candidate == cle)
                            {
                                // La ligne qui rend cette reprise VÉRIFIABLE :
                                // sans elle, rien ne distinguerait « le nom a
                                // survécu » de « le nom est encore perdu » —
                                // le relevé des provenances affiche le nom d'UI
                                // Automation, qui reste vide quoi qu'il arrive.
                                crate::diag!(
                                    "zone de notification : nom REPRIS de \
                                     l'identification (entrée anonyme) — {garde:?}"
                                );
                                return garde.clone();
                            }
                        }
                        "(sans nom — Windows n'en expose aucun)".to_string()
                    } else {
                        nom.to_string()
                    }
                })
                .collect();
            // **ON PURGE CE QUI N'A PLUS DE CELLULE.** Une clé anonyme est
            // une POSITION, et une position peut être réoccupée par une
            // autre application. Une entrée dont la clé ne correspond plus
            // à aucune entrée de la liste courante est donc retirée —
            // sans quoi elle nommerait un jour une icône qui n'est pas la
            // sienne. Le risque résiduel (une application qui quitte le
            // panneau et une autre qui prend sa place ET son rang, entre
            // deux lectures) est assumé : c'est ce que coûte une entrée
            // qui n'a aucun nom sur quoi s'appuyer.
            let cles_vivantes: Vec<CleIdentifiee> = (0..detected.len())
                .filter_map(|offset| cle_identifiee(&detected, offset))
                .collect();
            noms_identifies.retain(|(cle, _)| cles_vivantes.contains(cle));
            dock.set_tray_names(noms_affichage.clone());
            // Le registre est lu ICI, et pas à chaque frame : ~400
            // lectures pour 141 sous-clés (voir `read_snapshots`), ce qui
            // est acceptable quand la liste change et ne le serait pas à
            // 1 Hz.
            *snapshots = crate::win32::tray_icons::read_snapshots();
            // La liste des applications INSTALLÉES — c'est elle qui porte
            // la correspondance « nom affiché → AUMID » que ni UIA ni le
            // registre ne donnent (voir `tray_icons::match_installed_app`).
            // Lue ICI et pas à chaque frame : elle balaie le menu
            // Démarrer.
            let installed = crate::win32::apps::enumerate_apps();
            // Les cases ANONYMES, rattachées chevron fermé par l'ordre du
            // registre — voir `instantanes_des_anonymes`.
            let par_ordre = instantanes_des_anonymes(&detected, &snapshots, &tray_identity);
            let mut built: Vec<(Option<Texture>, String)> = detected
                .iter()
                .enumerate()
                .map(|(offset, icon)| {
                    // L'identité établie par GUID, si elle a déjà été
                    // relevée pour cette cellule — voir `tray_identity`.
                    let identifie = tray_identity
                        .iter()
                        .find(|(classe, nom, _)| {
                            *classe == icon.class && *nom == icon.name
                        })
                        .map(|(_, _, index)| *index)
                        .or(par_ordre[offset]);
                    tray_icon_texture(
                        &gfx.device,
                        icon,
                        &open_windows,
                        &snapshots,
                        &installed,
                        identifie,
                    )
                })
                .collect();
            // Journalise, POUR CHAQUE ENTRÉE, son nom et la provenance de
            // son image — au format `nom <- provenance`, pour qu'un
            // mauvais rapprochement se lise d'un coup d'œil dans le
            // journal au lieu de se chercher à l'écran.
            crate::diag!(
                "zone de notification, provenances :\n{}",
                detected
                    .iter()
                    .zip(built.iter())
                    .map(|(icon, (_, provenance))| format!(
                        "    {:<48} <- {provenance}",
                        icon.name.lines().next().unwrap_or("").trim()
                    ))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            // L'identification des icônes MASQUÉES sans nom ne se fait PAS
            // ici : elle exige le chevron OUVERT, et cette section ne
            // tourne qu'au changement de liste. Elle vit dans la capture
            // opportuniste, qui réessaie à la seconde (voir
            // `tray_hidden_identified`).
            // Et un NOM : l'exécutable de l'instantané, comme l'identité
            // par GUID (`name_from_executable`, qui refuse les noms qui
            // mentent). Seulement pour une case encore SANS nom.
            for (offset, index) in par_ordre.iter().enumerate() {
                let Some(index) = index else { continue };
                if !detected[offset].name.trim().is_empty() {
                    continue;
                }
                if let Some(nom) = crate::win32::tray_icons::name_from_executable(&snapshots[*index].executable) {
                    dock.set_tray_name(offset, nom);
                }
            }
            *tray_icon_textures = built.into_iter().map(|(texture, _)| texture).collect();
            if let Some(base) = *tray_icon_base {
                for (offset, texture) in tray_icon_textures.iter().enumerate() {
                    if let Some(slot) = dock.icons.get_mut(base + offset) {
                        // Comme les épingles et les applications : marquée
                        // « à texture externe » SEULEMENT si une texture
                        // existe — sinon le dock dessine son repli, qui se
                        // lit comme un emplacement VIDE (voir
                        // `set_tray_count`).
                        slot.external_texture = texture.is_some();
                    }
                }
            }
            // Nouvelle liste, donc nouvelles icônes à capturer.
            *tray_captured = false;
            *tray_hidden_identified = false;
            // Nouvelle liste : les textures viennent d'être reconstruites,
            // le flux doit être réappliqué par-dessus.
            *tray_flux_revision = u64::MAX;
            *tray_par_flux = vec![false; detected.len()];
            *tray_flux_cases = vec![None; detected.len()];
        }
        // **LA LISTE EST REPRISE À CHAQUE PASSAGE**, même quand rien n'a
        // changé — et pas seulement au changement de liste comme avant.
        // Ses RECTANGLES servent à DÉCOUPER des captures, et un rectangle
        // périmé découpe la mauvaise cellule : c'est la dérive mesurée le
        // 2026-09-21, où la cellule anonyme était nommée « CPUSetSetter »
        // — sa voisine d'une rangée — au lieu de « pCloud ». Ce n'est
        // qu'un déplacement de `Vec`, sans lecture ni appel système.
        *tray_entries = detected;

        // ---- LE FLUX : L'ICÔNE EXACTE, PAR-DESSUS LES SOURCES D'AVANT --
        // Voir `win32::tray_flux`. Réappliqué quand le flux a changé ou
        // quand la liste a été reconstruite — jamais à chaque frame.
        let revision = crate::win32::tray_flux::revision();
        if revision != *tray_flux_revision {
            *tray_flux_revision = revision;
            // SONDE TEMPORAIRE — les messages de rappel du flux, qui
            // permettraient de cliquer SANS simuler la souris.
            if std::env::var_os("NEURADESK_SONDE_RAPPEL").is_some() {
                crate::win32::tray_flux::journalise_les_rappels();
            }
            if let Some(base) = *tray_icon_base {
                appliquer_le_flux(&gfx.device, &mut *dock, base, &tray_entries, &snapshots, &tray_identity, &tray_flux_cases, &mut *tray_icon_textures, &mut *tray_par_flux);
            }
        }
    }
}
