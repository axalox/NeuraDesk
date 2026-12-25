//! Le PANNEAU « FTP » (voir `win32::ftp`, le client, `win32::ftp_serveurs`,
//! les serveurs enregistrés, `assets/popups/ftp.html` et `docs/plans/ftp.md`).
//!
//! Un PANNEAU comme la Calculatrice. **LES ONGLETS VIVENT DANS LA PAGE** : c'est
//! elle qui numérote les connexions ; Rust ne fait que relayer. Masquer le
//! panneau ne ferme rien — le navigateur préchargé garde ses dossiers, et
//! [`dispatch_actions`] continue d'y verser les listes et les transferts.
//!
//! Modèle mot pour mot `cef_ssh`, MOINS ce que le protocole enlève : pas de
//! terminal (donc pas de `Sortie`, pas de `redimensionner`, pas de frappes),
//! pas de clé (`cle`, `choisir-cle`, `CleInconnue`), pas de `chmod` (`droits`),
//! `copier` seul (le chemin d'un fichier) sans `coller`, pas de sphère, pas de commandes.
//!
//! Trois chemins :
//! - page → Rust, commandes : `neuradesk://ftp/<verbe>/…` (segments ENCODÉS) ;
//! - page → Rust, formulaire / secret saisi : le canal POST
//!   (`win32::cef_data`, routes `ftp/…`) — ⛔ un secret ne passe JAMAIS par une
//!   URL, qui peut finir au journal ;
//! - Rust → page : `execute_js` (`window.ftp.*`).
//!
//! Actions reçues (`"ftp/<verbe>/…"`) :
//! - `ready`, `close`
//! - `connecter/<serveur>/<onglet>` — secret saisi éventuel déposé AVANT sur la
//!   route `ftp/secret/<onglet>`
//! - `copier` — texte déposé AVANT sur la route `ftp/copie`
//! - `fermer/<onglet>`
//! - `enregistrer` — fiche déposée AVANT sur la route `ftp/fiche`
//! - `supprimer/<serveur>`
//! - volet serveur (chemins DISTANTS absolus, ceux que rend `lister`) :
//!   `lister/<onglet>/<chemin>`,
//!   `telecharger/<onglet>/<dossier local>/<chemin>…`,
//!   `televerser/<onglet>/<dossier distant>/<chemin local>…`,
//!   `creer-dossier/<onglet>/<dossier>/<nom>`, `renommer/<onglet>/<chemin>/<nom>`,
//!   `effacer/<onglet>/<chemin>…`
//! - volet « ce PC » : `lister-local/<onglet>/<chemin>` (`*` = Ce PC, `~` =
//!   dossier personnel — le MÊME liseur que SSH, `ssh::local`)

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use serde_json::json;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::gfx::device::GfxDevice;
use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::ftp::{self, Etat, Evenement, Reponse, Requete};
use crate::win32::{cef_data, ftp_serveurs};

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// Le dernier état poussé — la même garde que partout ailleurs : sans elle,
    /// `setState` repartirait à chaque frame et la page se reconstruirait sous les
    /// doigts de l'utilisateur.
    static PAYLOAD: RefCell<Option<String>> = const { RefCell::new(None) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefFtpWindow"),
    window_title: w!("NeuraDesk — FTP"),
    html_file: "ftp.html",
    wndproc: Some(wndproc),
    // PANNEAU — même famille que la météo et le SSH.
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

pub fn preload(gfx: &GfxDevice) {
    cef_popup::preload(&SLOT, &SPEC, gfx);
}

/// **LES PANNEAUX QUI PARTAGENT LA ZONE LIBRE** — la même liste que
/// `cef_meteo::masquer_les_voisins`, PLUS CEUI-CI (chaque panneau masque ses
/// voisins ; l'oublier ferait deux panneaux se superposer).
fn masquer_les_voisins() {
    crate::win32::cef_dash::hide_if_visible();
    crate::win32::cef_settings::hide_if_visible();
    crate::win32::cef_notes::hide_if_visible();
    crate::win32::cef_image_editor::hide_if_visible();
    crate::win32::cef_calendar_applet::hide_if_visible();
    crate::win32::cef_clipboard::hide_if_visible();
    crate::win32::cef_surveillance::hide_if_visible();
    crate::win32::cef_scanner::hide_if_visible();
    crate::win32::cef_shaders::hide_if_visible();
    crate::win32::cef_lueurs::hide_if_visible();
    crate::win32::cef_textures::hide_if_visible();
    crate::win32::cef_moniteur::hide_if_visible();
    crate::win32::cef_ssh::hide_if_visible();
    crate::win32::cef_terminal::hide_if_visible();
    crate::win32::cef_minuteur::hide_if_visible();
    crate::win32::cef_calculatrice::hide_if_visible();
    crate::win32::cef_recherche::hide_if_visible();
    crate::win32::cef_automatisations::hide_if_visible();
    crate::win32::bandeau::hide_if_visible();
    crate::win32::cef_meteo::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_rss::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("ftp")));
    PAYLOAD.with(|c| *c.borrow_mut() = None);
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    push_state();
    // ⚠️ **ON NE PREND PAS LE FOCUS** — le panneau s'ouvre pour ager, pas pour
    // saisir d'emblée ; les champs de connexion prendront le focus au clic.
}

/// Repousse l'état si la fenêtre est visible — à chaque frame (voir `app::run`) ;
/// `PAYLOAD` rend l'appel gratuit tant que rien ne change.
pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        push_state();
    }
}

/// L'état de la page : la liste des serveurs — ⛔ SANS le secret, seulement
/// `secretDefini`.
fn etat_json(serveurs: &ftp_serveurs::Serveurs) -> serde_json::Value {
    let liste: Vec<serde_json::Value> = serveurs
        .liste
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "nom": s.nom,
                "libelle": s.libelle(),
                "hote": s.hote,
                "port": s.port,
                "utilisateur": s.utilisateur,
                "tls": ftp_serveurs::nom_de_tls(s.tls),
                "ignorerCertificat": s.ignorer_certificat,
                "secretDefini": s.mot_de_passe_defini(),
            })
        })
        .collect();
    json!({
        "serveurs": liste,
        "contentScale": CONTENT_SCALE.with(Cell::get),
    })
}

fn push_state() {
    let payload = ftp_serveurs::lire(etat_json).to_string();
    if PAYLOAD.with(|p| p.borrow().as_deref() == Some(payload.as_str())) {
        return;
    }
    cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    PAYLOAD.with(|p| *p.borrow_mut() = Some(payload));
}

fn appeler(fonction: &str, arguments: &[serde_json::Value]) {
    let arguments: Vec<String> = arguments.iter().map(serde_json::Value::to_string).collect();
    cef_popup::execute_js(&SLOT, &format!("window.ftp && window.ftp.{fonction}({})", arguments.join(",")));
}

fn nom_etat(etat: &Etat) -> &'static str {
    match etat {
        Etat::Connexion => "connexion",
        Etat::Authentification => "authentification",
        Etat::Ouvert => "ouvert",
        Etat::Ferme => "ferme",
    }
}

/// Verse les évènements du client dans la page — **À CHAQUE FRAME, PANNEAU
/// VISIBLE OU NON** : un onglet masqué doit continuer de recevoir sa liste.
fn relayer_evenements() {
    for evenement in ftp::prendre_evenements() {
        match evenement {
            Evenement::Etat { onglet, etat } => appeler("etat", &[json!(onglet), json!(nom_etat(&etat))]),
            Evenement::Erreur { onglet, message } => appeler("erreur", &[json!(onglet), json!(message)]),
            Evenement::Ftp { onglet, reponse } => {
                let reponse = match reponse {
                    Reponse::Liste { chemin, entrees } => json!({
                        "chemin": chemin,
                        "entrees": entrees.iter().map(|e| json!({
                            "nom": e.nom, "dossier": e.dossier, "lien": e.lien,
                            "taille": e.taille, "modifie": e.modifie,
                        })).collect::<Vec<_>>(),
                    }),
                    Reponse::Fait { message, erreurs } => json!({ "fait": message, "erreurs": erreurs }),
                    Reponse::Progres { nom, fait, total } => {
                        json!({ "progres": { "nom": nom, "fait": fait, "total": total } })
                    }
                    Reponse::Erreur { message } => json!({ "erreur": message }),
                };
                appeler("ftp", &[json!(onglet), reponse]);
            }
            Evenement::Local { onglet, reponse } => {
                let reponse = match reponse {
                    Ok(liste) => json!({
                        "chemin": liste.chemin,
                        "parent": liste.parent,
                        "entrees": liste.entrees.iter().map(|e| json!({
                            "nom": e.nom, "chemin": e.chemin, "dossier": e.dossier, "lien": e.lien,
                            "taille": e.taille, "modifie": e.modifie,
                        })).collect::<Vec<_>>(),
                    }),
                    Err(message) => json!({ "erreur": message }),
                };
                appeler("local", &[json!(onglet), reponse]);
            }
        }
    }
}

fn nombre(texte: &str) -> Option<u32> {
    texte.parse().ok()
}

fn connecter(serveur: u32, onglet: u32) {
    let secret =
        cef_data::prendre(&format!("ftp/secret/{onglet}")).and_then(|octets| String::from_utf8(octets).ok());
    let cible = ftp_serveurs::lire(|s| s.trouver(serveur).map(|s| s.cible(secret)));
    match cible {
        Some(Ok(cible)) => {
            crate::diag!("[ftp] onglet {onglet} : connexion à {}:{}", cible.hote, cible.port);
            ftp::connecter(onglet, cible);
        }
        // Le client n'a pas démarré : c'est ICI qu'il faut dire « fermé »,
        // sinon l'onglet reste à « Connexion… » sans bouton pour réessayer.
        Some(Err(message)) => refuser(onglet, &message),
        None => refuser(onglet, "Ce serveur n'existe plus."),
    }
}

fn refuser(onglet: u32, message: &str) {
    appeler("erreur", &[json!(onglet), json!(message)]);
    appeler("etat", &[json!(onglet), json!(nom_etat(&Etat::Ferme))]);
}

fn enregistrer() {
    let resultat = cef_data::prendre("ftp/fiche")
        .ok_or_else(|| "Le formulaire n'est pas arrivé.".to_string())
        .and_then(|octets| ftp_serveurs::Fiche::depuis_json(&octets))
        .and_then(|fiche| ftp_serveurs::modifier(|s| s.enregistrer(fiche)));
    match resultat {
        Ok(id) => appeler("ficheEnregistree", &[json!(id), json!(null)]),
        Err(message) => appeler("ficheEnregistree", &[json!(null), json!(message)]),
    }
    push_state();
}

/// Une requête FTP de la page ; un onglet sans connexion n'a rien à dire.
fn demander_ftp(onglet: &str, requete: impl FnOnce() -> Option<Requete>) {
    match (nombre(onglet), requete()) {
        (Some(o), Some(requete)) => {
            if !ftp::ftp(o, requete) {
                refuser_ftp(o, "Cet onglet n'est plus connecté.");
            }
        }
        _ => crate::diag!("[ftp] requête de fichiers illisible (onglet {onglet:?})"),
    }
}

fn refuser_ftp(onglet: u32, message: &str) {
    appeler("ftp", &[json!(onglet), json!({ "erreur": message })]);
}

/// Un chemin de CE PC venu de la page : absolu, sinon rien (`*` et `~` ne
/// désignent pas un dossier où écrire).
fn chemin_local(texte: &str) -> Option<PathBuf> {
    Some(PathBuf::from(texte)).filter(|p| p.is_absolute())
}

/// Vers le dossier affiché dans le volet « ce PC ».
fn telecharger(onglet: &str, dossier_local: &str, distants: &[&str]) {
    let Some(dossier_local) = chemin_local(dossier_local).filter(|d| d.is_dir()) else {
        if let Some(o) = nombre(onglet) {
            refuser_ftp(o, "Ouvrez d'abord, à gauche, le dossier qui recevra les fichiers.");
        }
        return;
    };
    let distants = distants.iter().map(|d| d.to_string()).collect();
    demander_ftp(onglet, || Some(Requete::Telecharger { distants, dossier_local }));
}

/// Depuis la sélection du volet « ce PC ».
fn televerser(onglet: &str, dossier_distant: &str, locaux: &[&str]) {
    let locaux: Option<Vec<PathBuf>> = locaux.iter().map(|l| chemin_local(l)).collect();
    let dossier_distant = dossier_distant.to_string();
    demander_ftp(onglet, || Some(Requete::Televerser { locaux: locaux?, dossier_distant }));
}

pub fn dispatch_actions() {
    relayer_evenements();
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("ftp/") else {
            crate::diag!("[ftp] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            // La page vient de (re)charger : son cache d'état est vide, il faut
            // lui repousser le nôtre.
            ["ready"] => PAYLOAD.with(|c| *c.borrow_mut() = None),
            ["close"] => cef_popup::fermer_par_geste(&SLOT),
            ["connecter", serveur, onglet] => match (nombre(serveur), nombre(onglet)) {
                (Some(s), Some(o)) => connecter(s, o),
                _ => crate::diag!("[ftp] connexion illisible : {action:?}"),
            },
            ["fermer", onglet] => match nombre(onglet) {
                Some(o) => ftp::fermer(o),
                None => crate::diag!("[ftp] onglet illisible : {action:?}"),
            },
            // Le texte (un chemin) est déposé AVANT sur la route `ftp/copie`.
            ["copier"] => {
                if let Some(texte) = cef_data::prendre("ftp/copie").and_then(|o| String::from_utf8(o).ok()) {
                    // Le booléen est ignoré : le panneau n'a pas d'endroit où
                    // dire l'échec (un presse-papiers occupé est banal).
                    let _ = crate::win32::clipboard::write_text(&texte);
                }
            }
            ["enregistrer"] => enregistrer(),
            ["supprimer", serveur] => match nombre(serveur) {
                Some(id) => {
                    ftp_serveurs::modifier(|s| s.supprimer(id));
                    push_state();
                }
                None => crate::diag!("[ftp] serveur illisible : {action:?}"),
            },
            ["lister", onglet, chemin] => {
                demander_ftp(onglet, || Some(Requete::Lister { chemin: chemin.to_string() }))
            }
            // Un chemin VIDE n'arrive jamais : `on_before_browse` retire les `/`
            // finaux, donc `lister/<onglet>/` devient `lister/<onglet>`. Même
            // sens : le dossier courant du serveur (celui que rend `PWD`).
            ["lister", onglet] => demander_ftp(onglet, || Some(Requete::Lister { chemin: String::new() })),
            ["lister-local", onglet, chemin] => match nombre(onglet) {
                Some(o) => ftp::lister_local(o, chemin.to_string()),
                None => crate::diag!("[ftp] onglet illisible : {action:?}"),
            },
            ["telecharger", onglet, dossier, distants @ ..] if !distants.is_empty() => {
                telecharger(onglet, dossier, distants)
            }
            ["televerser", onglet, dossier, locaux @ ..] if !locaux.is_empty() => televerser(onglet, dossier, locaux),
            ["creer-dossier", onglet, dossier, nom] => demander_ftp(onglet, || {
                Some(Requete::CreerDossier { dossier: dossier.to_string(), nom: nom.to_string() })
            }),
            ["renommer", onglet, chemin, nom] => demander_ftp(onglet, || {
                Some(Requete::Renommer { chemin: chemin.to_string(), nom: nom.to_string() })
            }),
            ["effacer", onglet, chemins @ ..] if !chemins.is_empty() => demander_ftp(onglet, || {
                Some(Requete::Supprimer { chemins: chemins.iter().map(|c| c.to_string()).collect() })
            }),
            _ => crate::diag!("[ftp] action inconnue : {action:?}"),
        }
    }
}

pub fn hide_if_focus_elsewhere() {
    cef_popup::hide_if_focus_elsewhere(&SLOT);
}

pub fn hide_if_visible() {
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX
/// listes à tenir (`NEURADESK_DEBUG_OPEN=ftp`).
pub fn debug_dump_backbuffer(path: &std::path::Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    const PAGE: &str = include_str!("../../assets/popups/ftp.html");

    /// Les verbes que `dispatch_actions` accepte — même lecture que
    /// `cef_meteo::tests`.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_ftp.rs");
        source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source)
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("//"))
            .filter_map(|l| {
                let reste = l.strip_prefix("[\"")?;
                let (verbe, fin) = reste.split_once('"')?;
                matches!(fin.chars().next(), Some(']') | Some(',')).then(|| verbe.to_string())
            })
            .collect()
    }

    fn verbes_de_la_page() -> Vec<String> {
        PAGE.match_indices("go(")
            .filter_map(|(i, _)| {
                let reste = &PAGE[i + 3..];
                let guillemet = reste.chars().next().filter(|c| *c == '"' || *c == '\'')?;
                reste[1..].split(guillemet).next().map(str::to_string)
            })
            .collect()
    }

    #[test]
    fn la_page_et_le_dispatch_acceptent_les_memes_verbes() {
        let mut page = verbes_de_la_page();
        let mut rust = verbes_du_dispatch();
        page.sort();
        page.dedup();
        rust.sort();
        rust.dedup();
        assert_eq!(page, rust);
    }

    /// ⛔ `on_before_browse` retire les `/` en fin d'URL : un DERNIER segment
    /// vide disparaît, et l'action arrive amputée (la vue restait sur « Lecture… »).
    /// La page ne doit donc jamais passer "" à `go(…)` ni à `lister(…)`.
    #[test]
    fn la_page_n_envoie_jamais_de_segment_vide() {
        let mut appels = 0;
        for debut in ["go(", "lister("] {
            for (i, _) in PAGE.match_indices(debut) {
                let arguments = PAGE[i + debut.len()..].split(')').next().unwrap_or_default();
                assert!(
                    !arguments.contains("\"\"") && !arguments.contains("''"),
                    "segment vide dans ftp.html : {debut}{arguments})"
                );
                appels += 1;
            }
        }
        assert!(appels > 15, "{appels} appels seulement : la lecture de la page a changé ?");
    }

    /// ⛔ Un clic de sélection qui RECONSTRUIT la table tue le double-clic : le
    /// 2ᵉ clic tombe sur une rangée neuve, Chromium n'émet pas `dblclick`, et
    /// aucun dossier ne s'ouvrait.
    #[test]
    fn choisir_une_rangee_ne_reconstruit_pas_la_table() {
        let debut = PAGE.find("function choisir(").expect("choisir absente de ftp.html");
        let corps = &PAGE[debut..];
        let corps = &corps[..corps.find("\n  }\n").expect("fin de choisir")];
        assert!(corps.contains("majChoix()"), "{corps}");
        for interdit in ["rendre()", "renderFichiers(", "renderLocal(", "renderTable("] {
            assert!(!corps.contains(interdit), "choisir appelle {interdit}");
        }
    }

    /// Les fonctions que Rust appelle dans la page (`appeler("…")`) doivent y
    /// exister — sinon une liste ou un transfert se perdrait EN SILENCE.
    #[test]
    fn la_page_definit_chaque_fonction_que_rust_appelle() {
        let source = include_str!("cef_ftp.rs");
        let rust = source.split("#[cfg(test)]").next().unwrap_or(source);
        let appelees: Vec<&str> =
            rust.match_indices("appeler(\"").filter_map(|(i, _)| rust[i + 9..].split('"').next()).collect();
        assert!(appelees.len() >= 5, "{appelees:?}");
        for fonction in appelees {
            assert!(PAGE.contains(&format!("{fonction}(")), "window.ftp.{fonction} absente de ftp.html");
        }
    }

    /// Les fonctions que Rust appelle doivent être DÉFINIES comme
    /// `window.ftp.<nom>` (pas seulement apparaître dans un texte).
    #[test]
    fn la_page_definit_ce_que_rust_appelle() {
        for fonction in ["window.setState", "function go", "window.ftp"] {
            assert!(PAGE.contains(fonction), "{fonction} absente de ftp.html");
        }
    }
}