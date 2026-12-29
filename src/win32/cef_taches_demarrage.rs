//! La vue « Démarrage » du Gestionnaire de tâches : ce qui passe entre la page et
//! `win32::demarrage`. La page ne reçoit que des identifiants opaques, jamais réutilisés d'un
//! relevé à l'autre ; aucun chemin de registre ne vient d'elle.

use std::cell::{Cell, RefCell};

use serde_json::json;

use crate::win32::demarrage::{self, Entree, Etat};

thread_local! {
    static VUE: Cell<bool> = const { Cell::new(false) };
    static A_ENVOYER: Cell<bool> = const { Cell::new(false) };
    static DERNIER_ID: Cell<u64> = const { Cell::new(0) };
    /// Le dernier relevé MONTRÉ : `(identifiant, entrée)`.
    static MONTREES: RefCell<Vec<(u64, Entree)>> = const { RefCell::new(Vec::new()) };
}

/// La page a changé de vue.
pub fn montrer(voulu: bool) {
    VUE.with(|v| v.set(voulu));
    A_ENVOYER.with(|a| a.set(voulu));
}

/// Le panneau se rouvre : la page garde sa vue, sa liste est à relire.
pub fn rouvrir() {
    A_ENVOYER.with(|a| a.set(VUE.with(Cell::get)));
}

/// La liste à verser dans la page, si elle est demandée.
pub fn prendre_liste() -> Option<serde_json::Value> {
    if !A_ENVOYER.with(|a| a.replace(false)) {
        return None;
    }
    let (entrees, erreurs) = demarrage::lister(&demarrage::emplacements());
    Some(retenir(entrees, erreurs))
}

/// `{ entrees: [[id, nom, commande, emplacement, état, modifiable]], erreurs: [emplacement] }`.
fn retenir(entrees: Vec<Entree>, erreurs: Vec<String>) -> serde_json::Value {
    let montrees: Vec<(u64, Entree)> = entrees
        .into_iter()
        .map(|e| {
            let id = DERNIER_ID.with(|d| {
                d.set(d.get() + 1);
                d.get()
            });
            (id, e)
        })
        .collect();
    let lignes: Vec<serde_json::Value> = montrees
        .iter()
        .map(|(id, e)| {
            let etat = match e.etat {
                Etat::Actif => "actif",
                Etat::Inactif => "inactif",
                Etat::Illisible => "illisible",
            };
            json!([id.to_string(), e.nom, e.commande, e.libelle, etat, e.modifiable])
        })
        .collect();
    MONTREES.with(|m| *m.borrow_mut() = montrees);
    json!({ "entrees": lignes, "erreurs": erreurs })
}

fn retrouver(id: &str) -> Option<Entree> {
    let id: u64 = id.parse().ok()?;
    MONTREES.with(|m| m.borrow().iter().find(|(n, _)| *n == id).map(|(_, e)| e.clone()))
}

/// `demarrage/<id>/<activer|desactiver>` : le résultat à dire, et la liste sera relue.
pub fn regler(id: &str, voulu: &str) -> Result<&'static str, String> {
    A_ENVOYER.with(|a| a.set(true));
    let activer = match voulu {
        "activer" => true,
        "desactiver" => false,
        _ => return Err("Demande illisible : rien n'a été changé.".to_string()),
    };
    let entree = retrouver(id).ok_or("Cette entrée a changé ou disparu. La liste a été actualisée.")?;
    demarrage::regler(&demarrage::emplacements(), &entree, activer)?;
    Ok(if activer { "Programme activé au démarrage." } else { "Programme désactivé au démarrage." })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entree() -> Entree {
        Entree { emplacement: "hkcu", libelle: "Utilisateur", nom: "A".into(), commande: "a.exe".into(), etat: Etat::Actif, modifiable: true }
    }

    #[test]
    fn un_identifiant_d_un_ancien_releve_ne_designe_plus_rien() {
        let premier = retenir(vec![entree()], Vec::new())["entrees"][0][0].as_str().expect("id").to_string();
        assert!(retrouver(&premier).is_some());
        retenir(vec![entree()], Vec::new());
        assert!(retrouver(&premier).is_none());
        assert!(retrouver("HKLM\\Software").is_none());
    }
}
