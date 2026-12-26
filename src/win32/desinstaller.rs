//! **DÉSINSTALLER DEPUIS LE DASH** — on lance le désinstalleur du programme
//! lui-même, après confirmation.
//!
//! D'après `fursonek/smooth` (GPL-3.0), `crates/core/src/removal.rs`. La règle
//! en vient telle quelle : **se tromper retire le mauvais programme, donc dans
//! le doute, rien** — on propose alors la liste de Windows.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONQUESTION, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, SW_SHOWNORMAL,
};

use crate::win32::registry_util::{enumerate_subkeys, read_dword_value, read_string_value};

/// Une ligne de la liste « Applications installées ».
#[derive(Clone, Debug, Default, PartialEq)]
struct Entree {
    nom: String,
    dossier: String,
    icone: String,
    commande: String,
}

/// Minuscules, `\`, sans guillemets, sans barre finale.
fn chemin(s: &str) -> String {
    s.trim().trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// `C:\Apps\Mail\mail.exe,0` → le chemin sans le numéro d'icône.
fn icone(s: &str) -> String {
    match s.rsplit_once(',') {
        Some((p, n)) if n.trim().parse::<i32>().is_ok() => chemin(p),
        _ => chemin(s),
    }
}

fn dans(fichier: &str, dossier: &str) -> bool {
    fichier.strip_prefix(dossier).is_some_and(|r| r.starts_with('\\'))
}

/// Un dossier que plusieurs programmes partagent ne dit rien d'aucun d'eux.
fn partage(dossier: &str) -> bool {
    const COMMUNS: [&str; 12] = [
        "program files", "program files (x86)", "programs", "programdata", "common files",
        "windows", "users", "appdata", "local", "roaming", "games", "package cache",
    ];
    let v: Vec<&str> = dossier.split('\\').collect();
    v.len() < 2 || v.len() == 3 && v[1] == "users" || v[1] == "windows" || v.last().is_some_and(|d| COMMUNS.contains(d))
}

/// `7-Zip 24.08 (x64)` → `7-zip`.
fn nom_nu(s: &str) -> String {
    let mut niveau = 0u32;
    let sans_parentheses: String = s
        .chars()
        .filter(|&c| {
            match c {
                '(' => niveau += 1,
                ')' => niveau = niveau.saturating_sub(1),
                _ => return niveau == 0,
            }
            false
        })
        .collect();
    let utile = |mot: &&str| {
        let m = mot.trim_start_matches('v');
        let numero = m.contains('.') && m.chars().all(|c| c.is_ascii_digit() || c == '.');
        !numero && !["x64", "x86", "64-bit", "32-bit", "version", "-"].contains(mot)
    };
    let bas = sans_parentheses.to_lowercase();
    bas.split_whitespace().filter(utile).collect::<Vec<_>>().join(" ")
}

/// L'unique entrée qui désigne ce programme. `exe` vide : le raccourci ne fait
/// qu'emprunter le programme d'un autre (appli web d'un navigateur, jeu d'un
/// lanceur) — seul le nom compte alors.
///
/// Chaque indice pèse : le nom, l'icône, le dossier le plus profond. Deux
/// premiers à égalité : aucun.
fn choisir<'a>(entrees: &'a [Entree], nom: &str, exe: &str) -> Option<&'a Entree> {
    let (exe, nom) = (chemin(exe), nom_nu(nom));
    let dossiers: Vec<String> = entrees.iter().map(|e| chemin(&e.dossier)).collect();
    let note = |e: &Entree, dossier: &str| {
        let mut n = if !nom.is_empty() && nom_nu(&e.nom) == nom { 1000 } else { 0 };
        if exe.is_empty() {
            return n;
        }
        if icone(&e.icone) == exe {
            n += 500;
        }
        // Un dossier où d'autres programmes s'installent aussi est vague.
        if !dossier.is_empty() {
            if !partage(dossier) && !dossiers.iter().any(|d| dans(d, dossier)) && dans(&exe, dossier) {
                n += 200 + dossier.len().min(250);
            }
        } else {
            let outil = chemin(&decouper(&e.commande).map(|c| c.0).unwrap_or_default());
            let chez_lui = outil.rsplit_once('\\').map_or("", |t| t.0);
            if !partage(chez_lui) && dans(&exe, chez_lui) {
                n += 200;
            }
        }
        n
    };
    let mut notees: Vec<(usize, &Entree)> =
        entrees.iter().zip(&dossiers).map(|(e, d)| (note(e, d), e)).filter(|(n, _)| *n > 0).collect();
    notees.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    match notees[..] {
        [] => None,
        [a, b, ..] if a.0 == b.0 && a.1.commande != b.1.commande => None,
        [a, ..] => Some(a.1),
    }
}

/// Windows Installer note comment MODIFIER un programme ; on veut le retirer.
fn msi(programme: &str, arguments: String) -> String {
    let est_msi = programme.to_ascii_lowercase().contains("msiexec");
    match arguments.strip_prefix("/I{").or_else(|| arguments.strip_prefix("/i{")) {
        Some(reste) if est_msi => format!("/X{{{reste}"),
        _ => arguments,
    }
}

fn entrees() -> Vec<Entree> {
    const CLE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const CLE_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut liste = Vec::new();
    for (racine, base) in [(HKEY_LOCAL_MACHINE, CLE), (HKEY_LOCAL_MACHINE, CLE_32), (HKEY_CURRENT_USER, CLE)] {
        liste.extend(enumerate_subkeys(racine, base).iter().filter_map(|nom| lire(racine, &format!("{base}\\{nom}"))));
    }
    liste
}

fn lire(racine: HKEY, cle: &str) -> Option<Entree> {
    let texte = |valeur: &str| read_string_value(racine, cle, valeur).unwrap_or_default();
    if read_dword_value(racine, cle, "SystemComponent") == Some(1) || read_dword_value(racine, cle, "NoRemove") == Some(1) {
        return None;
    }
    let entree = Entree {
        nom: texte("DisplayName"),
        dossier: texte("InstallLocation"),
        icone: texte("DisplayIcon"),
        commande: texte("UninstallString"),
    };
    (!entree.nom.is_empty() && !entree.commande.is_empty()).then_some(entree)
}

/// `"C:\x\unins.exe" /S` → (programme, arguments). Sans guillemets, on coupe
/// après le premier `.exe`.
fn decouper(commande: &str) -> Option<(String, String)> {
    let c = commande.trim();
    if let Some(reste) = c.strip_prefix('"') {
        let (programme, args) = reste.split_once('"')?;
        return Some((programme.to_string(), args.trim().to_string()));
    }
    let fin = c.to_ascii_lowercase().find(".exe").map_or(c.len(), |i| i + 4);
    let (programme, args) = c.split_at(fin);
    (!programme.is_empty()).then(|| (programme.to_string(), args.trim().to_string()))
}

/// Deux phrases traduites chacune de son côté : le dictionnaire ne garde pas
/// les retours à la ligne.
fn en_deux(haut: &str, bas: &str) -> String {
    format!("{}\n\n{}", crate::ui::langue::traduire(haut), crate::ui::langue::traduire(bas))
}

fn oui(hwnd: HWND, message: &str, grave: bool) -> bool {
    let icone = if grave { MB_ICONWARNING } else { MB_ICONQUESTION };
    let drapeaux = MB_YESNO | icone | MB_TOPMOST | MB_SETFOREGROUND;
    unsafe { MessageBoxW(Some(hwnd), &HSTRING::from(message), w!("NeuraDesk"), drapeaux) == IDYES }
}

fn ouvrir(programme: &str, arguments: &str) {
    let resultat = unsafe {
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(programme), &HSTRING::from(arguments), PCWSTR::null(), SW_SHOWNORMAL)
    };
    if resultat.0 as usize <= 32 {
        crate::diag!("[desinstaller] lancement refuse ({}) : {programme}", resultat.0 as usize);
    }
}

/// Le geste complet. `exe` : le programme du raccourci, vide s'il n'est pas à lui.
/// ⚠️ Sur un fil : la boîte de dialogue ne doit pas arrêter le dock.
pub fn demander(nom: String, exe: String) {
    let lance = std::thread::Builder::new().name("desinstaller".into()).spawn(move || {
        let entrees = entrees();
        let trouvee = choisir(&entrees, &nom, &exe);
        let hwnd = HWND::default();
        match trouvee.and_then(|e| decouper(&e.commande).map(|c| (e, c))) {
            Some((entree, (programme, arguments))) => {
                let question = en_deux(&format!("Désinstaller « {} » ?", entree.nom), "Son programme de désinstallation va s'ouvrir.");
                if oui(hwnd, &question, true) {
                    ouvrir(&programme, &msi(&programme, arguments));
                }
            }
            None => {
                let question = en_deux(&format!("Aucun désinstalleur sûr pour « {nom} »."), "Ouvrir la liste des applications de Windows ?");
                if oui(hwnd, &question, false) {
                    ouvrir("ms-settings:appsfeatures", "");
                }
            }
        }
    });
    if let Err(e) = lance {
        crate::diag!("[desinstaller] fil non lance : {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(nom: &str, dossier: &str, icone: &str) -> Entree {
        Entree { nom: nom.into(), dossier: dossier.into(), icone: icone.into(), commande: format!("desinstaller {nom}") }
    }

    #[test]
    fn dans_le_doute_aucun_programme() {
        let liste = [
            e("7-Zip 24.08 (x64)", r"C:\Program Files\7-Zip\", ""),
            e("Suite Outils", r"C:\Program Files\Suite", ""),
            e("Suite Options", r"C:\Program Files\Suite", ""),
            e("Fouillis", r"C:\Program Files", ""),
            e("Courrier", "", r"C:\Apps\Mail\mail.exe,0"),
            e("Navigateur", r"C:\Program Files\N\Application", r"C:\Program Files\N\Application\n.exe,0"),
            e("Lanceur", r"D:\Trucs", ""),
            e("Editeur", r"D:\Trucs\Editeur", ""),
            e("Profil", r"C:\Users\a", ""),
        ];
        let nom = |n: &str, exe: &str| choisir(&liste, n, exe).map(|e| e.nom.as_str());
        assert_eq!(nom("Gestionnaire", r"C:\Program Files\7-Zip\7zFM.exe"), Some("7-Zip 24.08 (x64)"));
        assert_eq!(nom("Mail", r"C:\Apps\Mail\mail.exe"), Some("Courrier"));
        assert_eq!(nom("7-zip", r"D:\ailleurs\7z.exe"), Some("7-Zip 24.08 (x64)"));
        assert_eq!(nom("Outils", r"C:\Program Files\Suite\o.exe"), None, "deux programmes dans le dossier");
        assert_eq!(nom("Inconnu", r"C:\Program Files\Inconnu\x.exe"), None, "un dossier commun ne dit rien");
        assert_eq!(nom("YouTube", ""), None, "une appli web n'est pas son navigateur");
        assert_eq!(nom("Portable", r"D:\Trucs\Portable\p.exe"), None, "le dossier des autres");
        assert_eq!(nom("Editeur", r"D:\Trucs\Editeur\e.exe"), Some("Editeur"));
        assert_eq!(nom("Jeu", r"C:\Users\a\jeu\j.exe"), None, "le profil n'est à personne");
    }

    #[test]
    fn windows_installer_retire_au_lieu_de_modifier() {
        assert_eq!(msi("MsiExec.exe", "/I{AB}".into()), "/X{AB}");
        assert_eq!(msi("MsiExec.exe", "/X{AB}".into()), "/X{AB}");
        assert_eq!(msi(r"C:\a.exe", "/I{AB}".into()), "/I{AB}");
    }

    #[test]
    fn decoupe_une_commande_de_desinstallation() {
        for (commande, programme, args) in [
            (r#""C:\P F\x\unins000.exe" /SILENT"#, r"C:\P F\x\unins000.exe", "/SILENT"),
            (r"C:\Program Files\y\Uninstall.EXE /S", r"C:\Program Files\y\Uninstall.EXE", "/S"),
            ("MsiExec.exe /X{ABC}", "MsiExec.exe", "/X{ABC}"),
        ] {
            assert_eq!(decouper(commande), Some((programme.to_string(), args.to_string())), "{commande}");
        }
    }
}
