//! La fin d’un glisser.

use super::*;

/// Après un glisser : ce qui a bougé est écrit sur le disque.
pub(super) fn persister_le_deplacement(c: &Contexte<'_>, elements: &mut Vec<config::ElementBarre>, emplacements_dossiers: &mut EmplacementsDossiers, secondary_screen_overrides: &mut SecondaryScreenOverrides, active_dock: &mut Dock) {
    let Contexte { target_device_name, primary_dock_clicked, gfx, bottom_thickness, .. } = *c;
    // `persist_icon_order` persiste l'ordre de la
    // barre PRIMAIRE ou, sur un dock SECONDAIRE, vers
    // `SecondaryScreenOverrides::icon_orders` — voir
    // sa doc, BUG RÉEL CORRIGÉ : "l'ordre des icones
    // de la barre secondaire ne semble pas être
    // sauvegarder" (cet ordre n'était auparavant
    // JAMAIS persisté nulle part).
    persist_icon_order(target_device_name.as_deref(), active_dock, &mut *secondary_screen_overrides);
    // ⭐ **LA BARRE DU BAS A SON PROPRE FICHIER, ET SON
    // PROPRE ORDRE.** `persist_icon_order` écrit
    // `icon_order.txt`, qui ne porte QUE les quatre autres
    // barres (voir `Dock::icon_order`) : un
    // réordonnancement du bas n'y apparaît pas, et
    // `set_dossiers` le reconstruirait depuis `elements`
    // au prochain appel. Sans ce bloc, le geste serait
    // VISIBLE puis PERDU.
    //
    // ⚠️ **IL NE FAIT RIEN QUAND RIEN N'A BOUGÉ** — le
    // cas des quatre autres barres, et le cas d'un
    // déplacement qui retombe sur place. C'est la règle
    // des gestes sans effet, ici gratuite : `nouvel`
    // égale alors `elements`, et on n'écrit pas.
    // ⛔ **ET LE RÉORDONNANCEMENT NE SE CONTENTE PAS DE RÉÉCRIRE LA
    // LISTE — C'EST LE DÉFAUT MESURÉ.** Le rang est la seule identité
    // d'un dossier, et il est lu à DEUX endroits : la liste
    // (`dossier_au_rang`) et les vignettes (`EmplacementsDossiers`,
    // indexées par le rang). Permuter l'une sans l'autre fait porter à
    // chaque icône **le chemin d'un autre** — « tous les chemins sont
    // mélangés entre les icônes ». Les deux passent donc par le MÊME
    // point d'étranglement que les neuf autres gestes (voir
    // `GesteDossier::Reordonner`).
    //
    // ⚠️ **LA BARRE DU BAS N'EXISTE QUE SUR LE DOCK PRIMAIRE** — seul
    // lui reçoit `set_dossiers` (voir `app::run`), et `elements` comme
    // `emplacements_dossiers` sont à lui. La garde est donc explicite
    // plutôt que déduite de `dossiers_base()`, qui ne dit pas *à qui*
    // appartient la plage.
    if primary_dock_clicked {
        if let (Some(base), Some(count)) =
            (active_dock.dossiers_base(), active_dock.dossiers_count())
        {
            let ordre = active_dock.orders().bottom;
            let nouvel = config::elements_selon_l_ordre_du_dock(&elements, base, count, ordre)
                .filter(|nouvel| *nouvel != *elements);
            // **LA PERMUTATION EST CALCULÉE AVANT TOUTE ÉCRITURE** : c'est
            // elle qui dit si le geste se traduit en une liste qu'on saura
            // réappliquer aux vignettes. Tant qu'elle n'a pas répondu,
            // RIEN n'est écrit — et `dossiers.toml` ne peut donc pas
            // gagner un ordre que la barre n'appliquerait pas.
            let permutation = nouvel
                .as_deref()
                .and_then(|nouvel| config::permutation_des_dossiers(&elements, nouvel));
            if let (Some(nouvel), Some(permutation)) = (nouvel, permutation) {
                if !config::save_barre_du_bas(&nouvel) {
                    // L'écriture a échoué : on REMET la
                    // rangée sur l'ancien ordre, comme
                    // tous les autres gestes de ce
                    // fichier (voir `ajouter_un_dossier`,
                    // `retirer_un_separateur_du_bas`).
                    // Sans ça, l'écran montrerait un ordre
                    // que le disque n'a pas — et le
                    // prochain `set_dossiers` le
                    // corrigerait tout seul, ce qui est
                    // pire : le geste semblerait avoir
                    // pris, puis se déferait.
                    crate::diag!("barre du bas : reordonnancement REFUSE, dossiers.toml n'a pas pu etre ecrit");
                    active_dock.set_dossiers(&elements);
                } else {
                    let applique = {
                        let mut vivants = vivants_dossiers(
                            active_dock,
                            &mut *emplacements_dossiers,
                            &gfx,
                            bottom_thickness,
                        );
                        vivants.appliquer(&nouvel, GesteDossier::Reordonner(permutation))
                    };
                    if applique {
                        crate::diag!("barre du bas : ordre reordonne par un glisser, dossiers.toml ecrit");
                        *elements = nouvel;
                    } else {
                        // ⚠️ **LE FICHIER PORTE DÉJÀ LE NOUVEL ORDRE, ET LA BARRE
                        // NE L'A PAS APPLIQUÉ** : il faut donc le REMETTRE. Le
                        // contrat habituel — « écrire d'abord, appliquer ensuite,
                        // et n'annuler que la liste » — ne suffit pas ici, parce
                        // qu'à ce stade la liste, elle, n'a pas encore bougé.
                        // Le laisser ferait repartir le prochain lancement sur un
                        // ordre que l'écran n'a jamais montré : un décalage
                        // durable, exactement ce que ce geste ne doit pas produire.
                        crate::diag!("barre du bas : reordonnancement NON APPLIQUE, dossiers.toml remis sur l'ancien ordre");
                        config::save_barre_du_bas(&elements);
                        active_dock.set_dossiers(&elements);
                    }
                }
            }
        }
    }
}
