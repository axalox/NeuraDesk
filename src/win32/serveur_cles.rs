//! **LES CLÉS DU SERVEUR, À UN SEUL ENDROIT** (Réglages → Configuration du serveur) — DEMANDE EXPLICITE (2026-12-11) :
//! « que les clés pour le serveur se rentrent dans Système, pour centraliser ». Un seul champ : on y colle le code reçu,
//! et le préfixe dit de quoi il s'agit.
//!
//! - `NDNT1.…` : la clé PERSONNELLE — les notes, et par le même compte les scripts, les commandes et les configurations
//!   de touches (voir `notes_sync` et `fichiers_sync`) ;
//! - `NDAG1.…` : la clé du GROUPE — l'agenda partagé (voir `agenda_sync`).
//!
//! Les anciens champs (volet de synchro des Notes, « Partage » de l'agenda) restent : ils appellent les mêmes fonctions.
//! ⛔ Le code contient le jeton : il ne s'écrit JAMAIS dans le journal (voir `ACTIONS_SECRETES` de `cef_popup`).
use std::sync::Mutex;

use serde_json::{json, Value};

const PREFIXE_PERSONNELLE: &str = "NDNT1.";
const PREFIXE_GROUPE: &str = "NDAG1.";

/// Le dernier message pour la page (`""` : rien à dire).
static MESSAGE: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cle {
    Personnelle,
    Groupe,
}

/// De quelle clé s'agit-il ? Les espaces et retours à la ligne autour (un code collé depuis un message) sont ignorés.
pub fn reconnaitre(code: &str) -> Option<Cle> {
    let code = code.trim();
    if code.starts_with(PREFIXE_PERSONNELLE) {
        Some(Cle::Personnelle)
    } else if code.starts_with(PREFIXE_GROUPE) {
        Some(Cle::Groupe)
    } else {
        None
    }
}

fn dire(texte: &str) {
    *MESSAGE.lock().unwrap_or_else(|e| e.into_inner()) = texte.to_string();
}

/// Enregistre la clé collée. Le message dit ce qui s'est passé (la page l'affiche tel quel).
pub fn saisir(code: &str) {
    match reconnaitre(code) {
        Some(Cle::Personnelle) => {
            if crate::win32::notes_sync::rejoindre(code) {
                dire("Clé personnelle enregistrée : notes, scripts, commandes et touches se synchronisent.");
            } else {
                dire("Cette clé personnelle est illisible : recopiez le code en entier.");
            }
        }
        Some(Cle::Groupe) => {
            if crate::win32::agenda_reglages::Reglages::depuis_invitation(code).is_some() && crate::win32::agenda_sync::rejoindre(code, true) {
                dire("Clé du groupe enregistrée : l'agenda partagé se synchronise (vos événements actuels y sont ajoutés).");
            } else {
                dire("Cette clé de groupe est illisible : recopiez le code en entier.");
            }
        }
        None => dire("Code non reconnu : il doit commencer par NDNT1. (clé personnelle) ou NDAG1. (clé du groupe)."),
    }
}

/// Retire une clé (`personnelle` ou `groupe`) : ce qui est déjà ici reste ici, rien n'est supprimé sur le serveur.
pub fn quitter(quoi: &str) {
    match quoi {
        "personnelle" => {
            crate::win32::notes_sync::quitter();
            dire("Clé personnelle retirée : la synchronisation s'arrête, vos données restent ici.");
        }
        "groupe" => {
            crate::win32::agenda_sync::quitter();
            dire("Clé du groupe retirée : l'agenda reste ici, il n'est plus partagé.");
        }
        _ => {}
    }
}

/// L'état pour la page : jamais le code ni le jeton, seulement s'ils sont là et vers quel serveur.
pub fn etat_json() -> Value {
    let notes = crate::win32::notes_sync::etat_json();
    let agenda = crate::win32::agenda_sync::etat_json();
    json!({
        "personnelle": {
            "configuree": notes["configure"],
            "serveur": notes["serveur"],
            "erreur": notes["erreur"],
            "derniere_reussite": notes["derniere_reussite"],
        },
        "groupe": {
            "configuree": agenda["configure"],
            "serveur": agenda["cibles"].as_array().and_then(|c| c.first()).cloned().unwrap_or(Value::Null),
            "derniere_reussite": agenda["derniere_reussite"],
        },
        "message": MESSAGE.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_prefixe_dit_de_quelle_cle_il_s_agit() {
        assert_eq!(reconnaitre("NDNT1.abc"), Some(Cle::Personnelle));
        assert_eq!(reconnaitre("  \nNDAG1.abc\r\n"), Some(Cle::Groupe));
        for non in ["", "NDNT1", "ndnt1.abc", "NDAG2.abc", "https://x/#NDAG1.abc", "abc"] {
            assert_eq!(reconnaitre(non), None, "{non}");
        }
    }

    #[test]
    fn un_code_inconnu_est_refuse_avec_un_message_et_ne_change_rien() {
        saisir("pas un code");
        let etat = etat_json();
        assert!(etat["message"].as_str().unwrap().contains("NDNT1."));
        assert!(etat["message"].as_str().unwrap().contains("NDAG1."));
    }

    #[test]
    fn l_etat_ne_porte_jamais_le_jeton() {
        let texte = etat_json().to_string();
        assert!(!texte.contains("jeton") && !texte.contains("NDNT1.e") && !texte.contains("NDAG1.e"));
    }

    /// La page émet les verbes que le dispatch traite (sinon le bouton ne ferait RIEN, sans erreur), et le code collé n'est
    /// jamais écrit dans le journal.
    #[test]
    fn la_page_et_le_dispatch_connaissent_les_verbes_des_cles() {
        let page = include_str!("../../assets/popups/settings.html");
        let source = include_str!("cef_settings.rs").split("#[cfg(test)]").next().unwrap_or_default();
        for (appel, motif) in [
            ("go(\"serveur-code\", code)", "[\"serveur-code\", code]"),
            ("go(\"serveur-quitter\", quoi)", "[\"serveur-quitter\", quoi]"),
        ] {
            assert!(page.contains(appel), "la page n'émet pas {appel}");
            assert!(source.contains(motif), "le dispatch ne traite pas {motif}");
        }
        assert!(include_str!("cef_popup.rs").contains("\"settings/serveur-code/\""), "le code collé serait écrit dans le journal");
    }
}
