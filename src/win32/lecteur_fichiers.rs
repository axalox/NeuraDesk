//! **LES FICHIERS DU MOTEUR DE LECTURE, SERVIS À LA PAGE** (applet « Lecteur », `docs/plans/lecteur-livres.md`).
//!
//! ⭐ **LA PAGE DU LECTEUR N'EST PAS EN `file://`** — MESURÉ (Edge, 2026-12-13) : foliate-js pose chaque section d'un livre
//! dans une `<iframe>` dont l'adresse est un `blob:` ; créé depuis une page `file://` (origine opaque), ce `blob:` est d'une
//! autre origine que la page, `contentDocument` est `null`, et plus rien ne s'affiche (`paginator.js:978`).
//! La page est donc SERVIE PAR LE CANAL DES GROSSES DONNÉES (`cef_data`, déjà détourné par `cef_app`, et qui répond avec
//! `Access-Control-Allow-Origin: *`) : `http://neuradesk-data.invalid/lecteur/lecteur.html` est une vraie origine, où les `blob:`
//! et les modules ES fonctionnent — sans rien relâcher pour les autres pages (aucun drapeau `allow-file-access`).
//!
//! La route `lecteur/<chemin>` sert :
//! * `assets/popups/lecteur/<chemin>` — foliate-js (MIT) et pdf.js (Apache-2.0), voir `lecteur/foliate/PATCHES.md` ;
//! * trois fichiers de la RACINE des pages, par leur seul nom : `lecteur.html` (la page), `style.css`, `menu_contextuel.js`.
//!
//! ⛔ La route vient d'une page : elle n'est jamais crue. Chaque segment doit être un nom simple (ni `..`, ni `:`, ni `\`, ni
//! `%`), et l'extension doit être dans la liste fermée ci-dessous — un livre piégé qui ferait lire `win.ini` n'obtient rien.

use std::path::{Path, PathBuf};

/// Préfixe de la route (après `PREFIXE` de `cef_data`).
pub const ROUTE: &str = "lecteur/";

/// Les fichiers de la racine des pages que la page du lecteur peut lire, par leur nom. Liste FERMÉE.
const DE_LA_RACINE: [&str; 3] = ["lecteur.html", "style.css", "menu_contextuel.js"];

/// La page elle-même (sa langue peut changer le fichier lu : voir `ui::langue::page_traduite`).
pub const PAGE: &str = "lecteur.html";

/// L'adresse de la page, que `cef_popup` charge à la place d'un `file://`.
pub fn url_de_la_page() -> String {
    format!("{}{ROUTE}{PAGE}", crate::win32::cef_data::PREFIXE)
}

/// Extension → type MIME. Liste FERMÉE : tout le reste est refusé.
fn mime_de(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "html" => "text/html; charset=utf-8",
        "json" => "application/json",
        // Cartes de caractères et polices de pdf.js (binaires).
        "bcmap" | "pfb" => "application/octet-stream",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}

/// Le fichier désigné par `route` (`lecteur/foliate/view.js`), et son type ; `racine` est le dossier des pages
/// (`assets/popups`). `None` si la route sort de la liste.
pub fn resoudre(route: &str, racine: &Path) -> Option<(PathBuf, &'static str)> {
    let reste = route.strip_prefix(ROUTE)?;
    if DE_LA_RACINE.contains(&reste) {
        return Some((racine.join(reste), mime_de(reste.rsplit_once('.')?.1)?));
    }
    let mut chemin = racine.join("lecteur");
    let mut dernier = "";
    for segment in reste.split('/') {
        let simple = !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['\\', ':', '%', '\0']);
        if !simple {
            return None;
        }
        chemin.push(segment);
        dernier = segment;
    }
    let extension = dernier.rsplit_once('.')?.1.to_ascii_lowercase();
    // Le HTML n'est servi que par la liste de la racine ci-dessus : jamais depuis le dossier du moteur.
    if extension == "html" {
        return None;
    }
    Some((chemin, mime_de(&extension)?))
}

/// Le dossier des pages, à côté de l'exécutable.
pub fn racine() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("assets/popups"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(route: &str) -> Option<(PathBuf, &'static str)> {
        resoudre(route, Path::new("R"))
    }

    #[test]
    fn un_fichier_du_moteur_se_resout_avec_son_type() {
        assert_eq!(r("lecteur/foliate/view.js"), Some((Path::new("R").join("lecteur").join("foliate").join("view.js"), "text/javascript")));
        assert_eq!(r("lecteur/foliate/vendor/pdfjs/pdf.worker.mjs").unwrap().1, "text/javascript");
        assert_eq!(r("lecteur/foliate/vendor/pdfjs/text_layer_builder.css").unwrap().1, "text/css");
        assert_eq!(r("lecteur/foliate/vendor/pdfjs/cmaps/Adobe-Japan1-0.bcmap").unwrap().1, "application/octet-stream");
        assert_eq!(r("lecteur/foliate/vendor/pdfjs/standard_fonts/FoxitSans.pfb").unwrap().1, "application/octet-stream");
    }

    #[test]
    fn la_page_et_ses_deux_voisins_se_lisent_a_la_racine_par_leur_nom() {
        assert_eq!(r("lecteur/lecteur.html"), Some((Path::new("R").join("lecteur.html"), "text/html; charset=utf-8")));
        assert_eq!(r("lecteur/style.css"), Some((Path::new("R").join("style.css"), "text/css")));
        assert_eq!(r("lecteur/menu_contextuel.js"), Some((Path::new("R").join("menu_contextuel.js"), "text/javascript")));
        // Pas les autres pages, ni un autre nom, ni rien depuis un sous-dossier.
        assert_eq!(r("lecteur/dash.html"), None);
        assert_eq!(r("lecteur/settings.html"), None);
        assert_eq!(r("lecteur/foliate/lecteur.html"), None);
        assert_eq!(r("lecteur/foliate/index.html"), None);
    }

    #[test]
    fn l_adresse_de_la_page_est_dans_le_canal() {
        assert_eq!(url_de_la_page(), "http://neuradesk-data.invalid/lecteur/lecteur.html");
    }

    #[test]
    fn la_casse_de_l_extension_est_ignoree() {
        assert_eq!(r("lecteur/a/B.JS").unwrap().1, "text/javascript");
    }

    #[test]
    fn une_route_qui_sort_du_dossier_est_refusee() {
        assert_eq!(r("lecteur/../win.js"), None);
        assert_eq!(r("lecteur/foliate/../../x.js"), None);
        assert_eq!(r("lecteur/foliate/./view.js"), None);
        assert_eq!(r("lecteur//view.js"), None);
        assert_eq!(r("lecteur/C:/Windows/x.js"), None);
        assert_eq!(r("lecteur/a\\b.js"), None);
        assert_eq!(r("lecteur/%2e%2e/x.js"), None);
        assert_eq!(r("lecteur/"), None);
    }

    #[test]
    fn une_extension_hors_liste_est_refusee() {
        assert_eq!(r("lecteur/foliate/secret.exe"), None);
        assert_eq!(r("lecteur/foliate/win.ini"), None);
        assert_eq!(r("lecteur/foliate/sans_extension"), None);
        assert_eq!(r("lecteur/foliate/index.html"), None);
    }

    #[test]
    fn une_autre_route_n_est_pas_la_notre() {
        assert_eq!(r("fichier/3"), None);
        assert_eq!(r("lecteurs/view.js"), None);
    }
}
