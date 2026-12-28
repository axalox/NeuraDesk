//! Embarque l'icône de `neuradesk.exe` (voir `NeuraDeskIcon/NeuraDesk.rc`)
//! — celle que Windows affiche dans l'Explorateur/la barre des tâches/
//! Alt-Tab pour le FICHIER lui-même. Sans ressource `.rc` compilée ici,
//! `neuradesk.exe` porte l'icône générique Windows par défaut ; ceci est
//! DISTINCT du logo dessiné À L'INTÉRIEUR de l'application (voir
//! `gfx::texture::LOGO_PNG`), qui n'a besoin d'aucune étape de build — un
//! simple `include_bytes!` d'un PNG.
//!
//! `embed_resource::compile` est un no-op sur toute cible non-Windows (voir
//! sa doc) — pas besoin de `#[cfg(target_os = "windows")]` ici, ce projet
//! entier ne compile de toute façon que pour Windows (dépendances D3D11/
//! DXGI/Win32 partout).
fn main() {
    // `assets/popups` ci-dessous est le SEUL `rerun-if-changed` déclaré dans
    // tout ce build script avant cette ligne — dès qu'un premier est présent,
    // Cargo abandonne son comportement par défaut ("réexécuter si N'IMPORTE
    // QUOI dans le paquet change") et ne surveille plus QUE les chemins
    // listés explicitement. Sans ces deux lignes, changer l'icône ou le
    // `.rc` ne réexécute pas `embed_resource::compile` : l'exe garde
    // l'icône d'un précédent build (déjà vécu — voir historique de ce
    // fichier).
    println!("cargo:rerun-if-changed=NeuraDeskIcon/NeuraDesk.rc");
    println!("cargo:rerun-if-changed=NeuraDeskIcon/NeuraDeskIcon.ico");

    embed_resource::compile("NeuraDeskIcon/NeuraDesk.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();

    copy_popup_assets();
    emettre_la_revision();
    // Les sons de l'alarme de note — voir `copy_sound_assets`, qui porte le
    // pourquoi de l'absence de filtre.
    copy_sound_assets();
    // Les enregistrements des symboles phonétiques (bouton ▶ de la fenêtre Phonétique) — voir
    // `copy_sons_phonetiques_assets`.
    copy_sons_phonetiques_assets();
    // Les polices embarquées des terminaux — voir `copy_polices_de_terminal_assets`,
    // qui explique pourquoi ce dossier a son propre copieur.
    copy_polices_de_terminal_assets();
    // Les planches de la mascotte voir `copy_mascottes_assets`.
    copy_mascottes_assets();
}

/// Copie `assets/popups/*.{html,css}` à côté de l'exe compilé — les pages CEF
/// de `win32::cef_test_window` (voir `docs/plans/cef-web-ui-migration.md`)
/// sont chargées via `file:///.../assets/popups/...` RELATIF À
/// `std::env::current_exe()`, PAS `include_str!` (ce sont de vraies pages
/// HTML/CSS, pensées pour être éditées sans recompiler le binaire Rust —
/// tout l'intérêt de cette migration). `OUT_DIR` (voir Cargo, "Build
/// Scripts") ressemble à `target/<profil>/build/<pkg>-<hash>/out` : ses 3
/// ancêtres remontent exactement à `target/<profil>/`, le dossier où
/// atterrit l'exe final — pas de variable d'environnement Cargo qui donne
/// directement ce chemin à un build script.
///
/// BUG RÉEL trouvé en câblant `assets/popups/menu.css` sur le système de
/// palette (`ui::color::Palette`, voir `win32::cef_popup::push_menu_palette`) :
/// ce filtre ne retenait QUE `.html`, jamais copié depuis l'ajout de
/// `menu.css` (commit "feat: moteur de matériaux de flou + refonte des
/// popups CEF menu") — les 9 popups "menu" qui l'importent tournaient donc
/// tous SANS AUCUNE feuille de style commune (`<link>` pointant vers un
/// fichier absent du dossier de l'exe), reposant en pratique sur les styles
/// par défaut du navigateur pour `font-size`/`color`/`overflow`. `.css`
/// ajouté au filtre ci-dessous plutôt que de tout copier sans condition :
/// `assets/popups/` ne doit contenir QUE du HTML/CSS servi tel quel (voir la
/// doc de fonction), pas de fichiers `docs/`-style qui s'y glisseraient par
/// erreur.
/// **LA RÉVISION DU BUILD** pour la fenêtre « À propos » (`win32::cef_apropos`) :
/// `NEURADESK_REVISION` (commit court), `NEURADESK_DATE_REVISION` (date du commit,
/// `AAAA-MM-JJ`) et `NEURADESK_PUBLICATION` (le dernier tag, `portable-…`).
/// « inconnue » si `git` manque — le build ne doit jamais en dépendre.
///
/// ⚠️ **LES DEUX `rerun-if-changed` SONT INDISPENSABLES** : ce script ne surveille
/// QUE les chemins listés (voir l'en-tête de `main`). Sans eux, la révision
/// affichée resterait celle du premier build. `.git/logs/HEAD` change à chaque
/// commit et à chaque changement de branche.
fn emettre_la_revision() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/logs/HEAD");
    let git = |args: &[&str]| -> String {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|sortie| sortie.status.success())
            .map(|sortie| String::from_utf8_lossy(&sortie.stdout).trim().to_string())
            .filter(|texte| !texte.is_empty())
            .unwrap_or_else(|| "inconnue".to_string())
    };
    println!("cargo:rustc-env=NEURADESK_REVISION={}", git(&["rev-parse", "--short", "HEAD"]));
    println!("cargo:rustc-env=NEURADESK_DATE_REVISION={}", git(&["log", "-1", "--format=%cs"]));
    println!("cargo:rustc-env=NEURADESK_PUBLICATION={}", git(&["describe", "--tags", "--abbrev=0"]));
}

fn copy_popup_assets() {
    println!("cargo:rerun-if-changed=assets/popups");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR non fourni par Cargo");
    let Some(target_dir) = dossier_de_l_exe(&out_dir) else {
        eprintln!("cargo:warning=impossible de déduire target/<profil>/ depuis OUT_DIR={out_dir}");
        return;
    };

    let src = std::path::Path::new("assets/popups");
    let dst = target_dir.join("assets/popups");
    if let Err(err) = std::fs::create_dir_all(&dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        eprintln!("cargo:warning=dossier {} introuvable", src.display());
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // `.js` AJOUTÉ le 2026-09-19, POUR LA MÊME RAISON QUE `.css` JUSTE
        // AU-DESSUS — et c'est la deuxième fois que ce filtre oublie un type de
        // fichier : `assets/popups/menu.js` mesure la hauteur d'un menu et
        // l'annonce à Rust, et sans cette ligne les neuf pages le chargeaient
        // dans le VIDE (`<script src>` vers un fichier absent du dossier de
        // l'exe). **Le symptôme ne ressemble PAS à un fichier manquant** : aucune
        // erreur, aucun journal — simplement une fenêtre qui garde sa hauteur
        // d'estimation, comme si le mécanisme n'existait pas. Mesuré par capture :
        // le menu Contexte restait à 2397 px, sa hauteur de création.
        // `.png` AJOUTÉ le 2026-11-08 : le logo en tête de l'aide
        // (`logo_neuradesk.png`, chargé par `<img src>` — même symptôme muet
        // qu'au-dessus s'il manquait : une image cassée, aucun journal).
        if path.extension().is_some_and(|ext| ext == "html" || ext == "css" || ext == "js" || ext == "png") {
            if let Some(name) = path.file_name() {
                if let Err(err) = std::fs::copy(&path, dst.join(name)) {
                    eprintln!("cargo:warning=échec copie {}: {err}", path.display());
                }
            }
        }
    }
    // ⛔ **LE MOTEUR DE LECTURE VIT DANS UN SOUS-DOSSIER** (`lecteur/` : foliate-js, pdf.js, 210 fichiers) que le filtre ci-dessus,
    // à plat, ne voyait pas : l'applet Lecteur affichait « Failed to fetch dynamically imported module … view.js » (2026-12-13,
    // et le harnais ne l'avait pas vu : aucun livre n'y était ouvert). Troisième oubli de ce filtre : ici, PAS de filtre.
    copier_arbre(&src.join("lecteur"), &dst.join("lecteur"));
    // Les captures de l'onglet « Documentation » de l'Aide (`doc/*.jpg`).
    copier_arbre(&src.join("doc"), &dst.join("doc"));
}

/// Copie récursive, sans filtre d'extension (voir `copy_popup_assets`). Un dossier source absent est simplement sauté.
fn copier_arbre(src: &std::path::Path, dst: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    if let Err(err) = std::fs::create_dir_all(dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    for entry in entries.flatten() {
        let path = entry.path();
        let cible = dst.join(entry.file_name());
        if path.is_dir() {
            copier_arbre(&path, &cible);
        } else if let Err(err) = std::fs::copy(&path, &cible) {
            eprintln!("cargo:warning=échec copie {}: {err}", path.display());
        }
    }
}

/// Copie `son/` à côté de l'exe — les sons que l'alarme de note peut jouer (voir
/// `win32::son`, qui les énumère depuis `current_exe().parent()`).
///
/// ⚠️ **AUCUN FILTRE D'EXTENSION ICI, ET C'EST DÉLIBÉRÉ.** Le filtre de
/// `copy_popup_assets` ci-dessus a **déjà oublié un type de fichier deux fois**
/// (`.css` puis `.js`, voir les deux commentaires qui y sont écrits) — et les deux
/// fois le symptôme ne ressemblait pas à un fichier manquant. Ici les fichiers sont
/// ce que l'utilisateur a déposé : `.mp3`, `.wav`, et demain autre chose. **Un
/// filtre qui n'est pas tenu à jour donnerait une alarme silencieuse**, exactement
/// la classe de panne que ces deux commentaires racontent.
///
/// ⚠️ Le dossier N'EST PAS versionné (`son/` n'est pas suivi par git) : un dépôt
/// fraîchement cloné n'en a pas, et c'est normal — la copie est alors simplement
/// sautée, sans avertissement, parce qu'il n'y a rien à signaler.
/// Copie `assets/sons_phonetiques/*` (MP3 de Wikimedia Commons + `CREDITS.txt`, qui doit RESTER à côté : la licence
/// CC BY-SA demande de citer les auteurs) dans `<exe>/sons_phonetiques`, le dossier que lit `phonetique_sons`.
fn copy_sons_phonetiques_assets() {
    println!("cargo:rerun-if-changed=assets/sons_phonetiques");
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR non fourni par Cargo");
    let Some(target_dir) = dossier_de_l_exe(&out_dir) else {
        return;
    };
    let src = std::path::Path::new("assets/sons_phonetiques");
    let dst = target_dir.join("sons_phonetiques");
    if let Err(err) = std::fs::create_dir_all(&dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let (true, Some(name)) = (path.is_file(), path.file_name()) {
            if let Err(err) = std::fs::copy(&path, dst.join(name)) {
                eprintln!("cargo:warning=échec copie {}: {err}", path.display());
            }
        }
    }
}

fn copy_sound_assets() {
    println!("cargo:rerun-if-changed=son");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR non fourni par Cargo");
    let Some(target_dir) = dossier_de_l_exe(&out_dir) else {
        return;
    };

    let src = std::path::Path::new("son");
    if !src.is_dir() {
        return;
    }
    let dst = target_dir.join("son");
    if let Err(err) = std::fs::create_dir_all(&dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                if let Err(err) = std::fs::copy(&path, dst.join(name)) {
                    eprintln!("cargo:warning=échec copie {}: {err}", path.display());
                }
            }
        }
    }
}

/// Copie `assets/popups/fonts/` à côté de l'exe — les **polices embarquées des
/// terminaux** (Nordwand Mono, SIL OFL 1.1), que les deux pages de terminal
/// déclarent par `@font-face` dans `fonts/polices.css` et chargent par
/// `url("fonts/…")`.
///
/// ⛔ **CE DOSSIER A SON PROPRE COPIEUR PARCE QUE `copy_popup_assets` NE COPIE
/// QUE DES FICHIERS À PLAT** : son `read_dir` ne descend pas dans les
/// sous-dossiers et son filtre d'extension ignore `.woff2`. Le défaut qui en
/// découle est exactement celui des deux oublis déjà écrits dans
/// `copy_popup_assets` (`.css` puis `.js`) : **aucune erreur, aucun journal**,
/// seulement le terminal qui retombe sur la police suivante de sa pile — mesuré
/// le 2026-10-28, une cellule de 11,55 px au lieu de 12,60, donc des glyphes
/// d'une autre graisse que les lettres, que la capture seule révèle.
///
/// Aucun filtre d'extension, comme `copy_sound_assets` juste au-dessus : le
/// dossier porte ce qu'on y dépose (`.woff2`, `.ttf`, et la licence qui va avec).
/// Absent (dépôt fraîchement cloné sans les polices), la copie est sautée — la
/// pile des terminaux a des replis installés (DejaVu, Consolas).
fn copy_polices_de_terminal_assets() {
    println!("cargo:rerun-if-changed=assets/popups/fonts");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR non fourni par Cargo");
    let Some(target_dir) = dossier_de_l_exe(&out_dir) else {
        return;
    };

    let src = std::path::Path::new("assets/popups/fonts");
    if !src.is_dir() {
        return;
    }
    let dst = target_dir.join("assets/popups/fonts");
    if let Err(err) = std::fs::create_dir_all(&dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                if let Err(err) = std::fs::copy(&path, dst.join(name)) {
                    eprintln!("cargo:warning=échec copie {}: {err}", path.display());
                }
            }
        }
    }
}

/// Copie `assets/popups/mascottes/` à côté de l'exe — les planches des
/// personnages de la mascotte (`win32::mascotte`, page-mascot, licence MIT jointe),
/// lues par la fenêtre ET par la page des Réglages pour ses vignettes.
///
/// Son propre copieur pour la même raison que les polices : `copy_popup_assets`
/// ne descend pas dans les sous-dossiers et ignore `.webp`. Aucun filtre
/// d'extension (la licence voyage avec les images).
fn copy_mascottes_assets() {
    println!("cargo:rerun-if-changed=assets/popups/mascottes");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR non fourni par Cargo");
    let Some(target_dir) = dossier_de_l_exe(&out_dir) else {
        return;
    };

    let src = std::path::Path::new("assets/popups/mascottes");
    if !src.is_dir() {
        return;
    }
    let dst = target_dir.join("assets/popups/mascottes");
    if let Err(err) = std::fs::create_dir_all(&dst) {
        eprintln!("cargo:warning=échec création {}: {err}", dst.display());
        return;
    }
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                if let Err(err) = std::fs::copy(&path, dst.join(name)) {
                    eprintln!("cargo:warning=échec copie {}: {err}", path.display());
                }
            }
        }
    }
}

/// Le dossier de l'exe compilé (`<cible>/<profil>/`), déduit d'`OUT_DIR`.
///
/// ⛔ **PAS UN NOMBRE FIXE D'ANCÊTRES** : avant Cargo 1.100, `OUT_DIR` valait
/// `<profil>/build/<paquet>-<empreinte>/out` (le 3ᵉ ancêtre était le profil) ;
/// depuis, c'est `<profil>/build/<paquet>/<empreinte>/out` — un niveau de plus.
/// L'ancien `ancestors().nth(3)` copiait alors TOUTES les pages, sons et polices
/// dans `<profil>/build/`, à côté de rien : l'exe lisait des pages périmées sans
/// aucun journal (mesuré le 2026-11-14). On remonte jusqu'au dossier `build`
/// et on prend son parent, ce qui vaut pour les deux dispositions.
fn dossier_de_l_exe(out_dir: &str) -> Option<&std::path::Path> {
    let chemin = std::path::Path::new(out_dir);
    match chemin.ancestors().find(|a| a.file_name().is_some_and(|n| n == "build")) {
        Some(build) => build.parent(),
        None => chemin.ancestors().nth(3),
    }
}
