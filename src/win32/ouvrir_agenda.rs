//! **CLIQUER LA NOTIFICATION WINDOWS D'UN RAPPEL OUVRE L'AGENDA.**
//!
//! DEMANDE (2026-12-01) : « le clic sur la notification Windows » d'un rappel d'agenda partagé.
//!
//! # Comment ça marche
//!
//! Un toast ne peut pas rappeler notre processus (pas d'activateur COM : voir `win32::bulle`). Il peut
//! seulement faire ouvrir une URL par Windows (« activation protocole »). Chaîne complète :
//!
//! 1. le toast porte `neuradesk-ouvrir:agenda` ;
//! 2. Windows lance `neuradesk.exe "neuradesk-ouvrir:agenda"` (protocole inscrit sous
//!    `HKCU\Software\Classes\neuradesk-ouvrir`, par `enregistrer_le_protocole`) ;
//! 3. ce nouveau processus voit l'argument et **dépose une demande datée** dans un fichier
//!    (`poser_la_demande`), avant d'initialiser CEF — puis la suite du lancement habituelle : si une
//!    instance tourne déjà, CEF refuse le second lancement et il s'arrête ; sinon il démarre
//!    normalement ;
//! 4. l'instance qui tourne (la même, ou l'ancienne) lit le fichier (`prendre_la_demande`) et ouvre
//!    l'agenda.
//!
//! ⭐ **POURQUOI UN FICHIER ET PAS LA LIGNE DE COMMANDE DE CEF** : un seul chemin sert le cas « déjà
//! lancé » et le cas « fermé, on démarre », et rien ne dépend d'un rappel de CEF.
//!
//! ⛔ **CE QUI ARRIVE PAR UNE URL N'EST JAMAIS CRU SUR PAROLE.** N'importe quelle page web ou appli de
//! la machine peut faire ouvrir `neuradesk-ouvrir:…`. Seul l'argument EXACT `agenda` est accepté, et il
//! ne fait qu'ouvrir une fenêtre : aucune donnée n'entre, rien n'est exécuté.
//!
//! ⛔ **LA DEMANDE PÉRIME** (`DUREE_DE_VIE_MS`) : un fichier oublié (lancement interrompu) n'ouvrirait
//! pas l'agenda au démarrage suivant, des heures plus tard.

use std::ffi::OsString;

use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// Le nom du protocole inscrit dans Windows. ⚠️ Distinct de `neuradesk://`, que les pages de l'appli
/// utilisent entre elles (interceptées par CEF, jamais envoyées à Windows).
const PROTOCOLE: &str = "neuradesk-ouvrir";
/// L'URL portée par le toast de l'agenda.
pub const URL_AGENDA: &str = "neuradesk-ouvrir:agenda";
/// Le fichier de la demande, dans le dossier des caches.
const FICHIER: &str = "ouvrir_agenda.txt";
/// Une demande plus vieille que cela est ignorée.
const DUREE_DE_VIE_MS: i64 = 2 * 60 * 1000;

/// `true` si l'un des arguments est EXACTEMENT l'URL de l'agenda (Windows peut ajouter une `/` finale).
/// PURE.
pub fn demande_dans(arguments: impl IntoIterator<Item = OsString>) -> bool {
    arguments.into_iter().any(|a| a.to_str().is_some_and(|a| a.trim_end_matches('/').eq_ignore_ascii_case(URL_AGENDA)))
}

/// Une demande lue est-elle encore valable ? PURE.
fn demande_valide(contenu: &str, maintenant_ms: i64) -> bool {
    contenu.trim().parse::<i64>().is_ok_and(|posee| (0..=DUREE_DE_VIE_MS).contains(&(maintenant_ms - posee)))
}

/// Dépose la demande (l'heure à laquelle elle a été posée).
pub fn poser_la_demande() {
    let Some(chemin) = crate::config::cache_path(FICHIER) else { return };
    if let Some(dossier) = chemin.parent() {
        let _ = std::fs::create_dir_all(dossier);
    }
    if std::fs::write(&chemin, crate::win32::agenda_partage::maintenant_ms().to_string()).is_err() {
        crate::diag!("[agenda] ⛔ la demande d'ouverture n'a pas pu être écrite");
    }
}

/// Lit ET efface la demande ; `true` si elle existait et n'avait pas péri. Appelée par le fil de
/// l'interface (le seul à pouvoir ouvrir une fenêtre).
pub fn prendre_la_demande() -> bool {
    let Some(chemin) = crate::config::cache_path(FICHIER) else { return false };
    let Ok(contenu) = std::fs::read_to_string(&chemin) else { return false };
    let _ = std::fs::remove_file(&chemin);
    demande_valide(&contenu, crate::win32::agenda_partage::maintenant_ms())
}

/// La commande que Windows lance pour `neuradesk-ouvrir:…` : cet exécutable, l'URL en argument.
/// PURE.
fn commande_pour(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// Inscrit le protocole sous `HKCU` (rien d'administrateur, réversible en supprimant la clé).
/// IDEMPOTENT, et réécrit le chemin à chaque lancement : une distribution portable déplacée garde
/// ainsi un toast fonctionnel. ⛔ Jamais sous test : un test ne touche pas au registre de l'utilisateur.
pub fn enregistrer_le_protocole() {
    if cfg!(test) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let ecrire = crate::win32::registry_util::write_string_value;
    let racine = format!(r"Software\Classes\{PROTOCOLE}");
    let ok = ecrire(HKEY_CURRENT_USER, &racine, "", "URL:NeuraDesk")
        && ecrire(HKEY_CURRENT_USER, &racine, "URL Protocol", "")
        && ecrire(HKEY_CURRENT_USER, &format!(r"{racine}\shell\open\command"), "", &commande_pour(&exe.to_string_lossy()));
    if !ok {
        crate::diag!("[agenda] ⛔ le protocole {PROTOCOLE}: n'a pas pu être inscrit : cliquer le toast n'ouvrira pas l'agenda");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(liste: &[&str]) -> Vec<OsString> {
        liste.iter().map(OsString::from).collect()
    }

    #[test]
    fn seule_l_url_exacte_de_l_agenda_est_reconnue() {
        assert!(demande_dans(args(&["neuradesk.exe", "neuradesk-ouvrir:agenda"])));
        assert!(demande_dans(args(&["neuradesk.exe", "NeuraDesk-Ouvrir:Agenda/"])), "casse et `/` finale tolérées");
        for refusee in ["neuradesk-ouvrir:agenda&x=1", "neuradesk-ouvrir:autre", "neuradesk-ouvrir:", "neuradesk://agenda", "--agenda", "agenda", "neuradesk-ouvrir:agenda/../x", " neuradesk-ouvrir:agenda x"] {
            assert!(!demande_dans(args(&["neuradesk.exe", refusee])), "{refusee}");
        }
        assert!(!demande_dans(args(&["neuradesk.exe"])));
    }

    #[test]
    fn une_demande_perime_et_une_demande_illisible_est_ignoree() {
        let t = 1_000_000_000_000;
        assert!(demande_valide(&t.to_string(), t));
        assert!(demande_valide(&format!("{}\n", t - DUREE_DE_VIE_MS), t), "pile à la limite");
        assert!(!demande_valide(&(t - DUREE_DE_VIE_MS - 1).to_string(), t), "périmée");
        assert!(!demande_valide(&(t + 5_000).to_string(), t), "datée du futur : horloge reculée, on ignore");
        for mauvaise in ["", "abc", "-1", "12 34"] {
            assert!(!demande_valide(mauvaise, t), "{mauvaise:?}");
        }
    }

    #[test]
    fn la_commande_du_protocole_cite_l_exe_et_l_url() {
        assert_eq!(commande_pour(r"C:\Program Files\ND\neuradesk.exe"), "\"C:\\Program Files\\ND\\neuradesk.exe\" \"%1\"");
    }
}
