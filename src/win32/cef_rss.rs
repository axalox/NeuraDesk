//! Le PANNEAU « Flux RSS » (voir `assets/popups/rss.html`) : un lecteur de flux RSS / Atom / JSON Feed à trois colonnes
//! (abonnements | articles | lecture).
//!
//! Un PANNEAU comme le Lecteur ou ASCII art. **LA LOGIQUE VIT EN RUST** (`rss_base` : abonnements, articles, requêtes ;
//! `rss_flux` : lecture des flux et de l'OPML ; `rss_reseau` : relevés sur des fils à part) ; la page ne fait que montrer et
//! envoyer des gestes. Le panneau n'a pas besoin d'être ouvert : `dispatch_actions` tourne à chaque image et relève les flux à la
//! période choisie, puis annonce les nouveaux articles par un bandeau.
//!
//! Trois chemins :
//! - page → Rust, commandes : `neuradesk://rss/<verbe>/…` (segments ENCODÉS ; un segment vide est envoyé sous la forme `~`) ;
//! - page → Rust, contenus (filtre, réglages, texte copié, lot d'articles, texte complet extrait) : le canal POST
//!   (`win32::cef_data`, routes `rss/…`) — jamais dans une URL ;
//! - Rust → page : `execute_js` (`window.setState` pour l'état léger, `window.rss.*` pour la liste, l'article et les messages).
//!
//! Actions reçues (`"rss/<verbe>/…"`) :
//! - `ready`, `close`
//! - `ajouter/<adresse>/<dossier>` — un flux, ou un site dont on cherche le flux ; `actualiser` ; `actualiser-flux/<id>`
//! - `filtre` — le filtre de la liste, déposé AVANT sur la route `rss/filtre` ; `article/<id>` — ouvre un article
//! - `lu/<id>/<0|1>` ; `favori/<id>` ; `etiqueter/<id>/<étiquette>/<0|1>` ; `tout-lu` ; `lot` — route `rss/lot`
//! - `renommer/<id>/<nom>` ; `deplacer/<id>/<dossier>` ; `activer/<id>/<0|1>` ; `supprimer/<id>` ; `dossier-renommer/<ancien>/<nouveau>`
//! - `opml-importer` ; `opml-exporter`
//! - `ouvrir-lien/<adresse>` (http et https seulement) ; `copier` — route `rss/copie` ; `lire-voix/<id>`
//! - `texte-complet/<id>` — la page de l'article est téléchargée ici, l'extraction (Readability) se fait dans la page, qui renvoie
//!   le résultat sur la route `rss/texte` puis dit `texte-enregistre/<id>`
//! - `sync` ; `sync-maintenant` (abonnements ↔ serveur : `rss_synchro`, `fichiers_sync`)
//! - `resumer/<id>/<rapide|ia>` ; `resumer-liste/<rapide|ia>` ; `ia-installer` ; `ia-annuler` ; `ia-desinstaller` (voir `rss_ia`, `rss_synthese`)
//! - `reglages` — route `rss/reglages` ; `journal/<texte>`

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

use crate::win32::cef_popup::{self, PopupSlot, PopupSpec};
use crate::win32::rss_base::{Base, Filtre, Portee, Requete};
use crate::win32::rss_reglages::{Reglages, PERIODES, TAILLE_MAX, TAILLE_MIN};
use crate::win32::rss_reseau::{self, Resultat, SortieAjout, Tache};
use crate::win32::rss_ia::{self, Langue};
use crate::win32::rss_synthese::{self, Cible, Entree, Mode};
use crate::win32::{rss_publication, rss_synchro};
use crate::win32::{appicon, bandeau, cef_data, clipboard, fichiers_sync, file_dialog, lecture_voix, rss_flux};

const FICHIER_BASE: &str = "rss_base.json";
const FICHIER_REGLAGES: &str = "rss_reglages.json";
/// La première actualisation automatique, après le lancement : l'application ne doit pas ralentir à son ouverture.
const DELAI_PREMIER_RELEVE: Duration = Duration::from_secs(20);
/// La base n'est réécrite qu'au plus toutes les 4 s (des gestes rapprochés — marquer dix articles lus — font UNE écriture).
const DELAI_ECRITURE: Duration = Duration::from_secs(4);
const ARTICLES_MAX_DANS_LA_LISTE: usize = 400;
const FICHIER_OPML_MAX: u64 = 8 * 1024 * 1024;
const LOT_MAX: usize = 1000;
const TEXTE_COMPLET_MAX: usize = 400_000;
/// Les articles de la liste que l'on résume d'un coup (le prompt d'un petit modèle reste court).
const LISTE_RESUMEE_MAX: usize = 12;

/// Les non lus de tous les abonnements actifs, pour qui voudrait les afficher ailleurs (le dock).
static NON_LUS: AtomicUsize = AtomicUsize::new(0);

pub fn non_lus() -> usize {
    NON_LUS.load(Ordering::Relaxed)
}

struct Etat {
    base: Option<Base>,
    reglages: Reglages,
    reglages_charges: bool,
    filtre: Filtre,
    version: u64,
    sale: bool,
    ecrit_le: Instant,
    demarrage: Instant,
    prochain_releve: Option<Instant>,
    serie_en_cours: bool,
    /// Les titres des articles nouveaux de la série en cours, pour le bandeau.
    nouveaux: Vec<String>,
    cle_etat: Option<String>,
    cle_liste: Option<String>,
}

thread_local! {
    static SLOT: PopupSlot = PopupSlot::new();
    static CONTENT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    static ETAT: RefCell<Option<Etat>> = const { RefCell::new(None) };
}

const SPEC: PopupSpec = PopupSpec {
    class_name: w!("NeuraDeskCefRssWindow"),
    window_title: w!("NeuraDesk — Flux RSS"),
    html_file: "rss.html",
    wndproc: Some(wndproc),
    above_a_magnified_dock: false,
    fades: false,
    fenetre: false,
};

fn maintenant() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// L'état, créé au premier besoin. La base, elle, n'est lue sur le disque que quand on en a besoin (`base_chargee`).
fn avec<R>(f: impl FnOnce(&mut Etat) -> R) -> R {
    ETAT.with(|e| {
        let mut garde = e.borrow_mut();
        let etat = garde.get_or_insert_with(|| Etat {
            base: None,
            reglages: Reglages::default(),
            reglages_charges: false,
            filtre: Filtre::default(),
            version: 1,
            sale: false,
            ecrit_le: Instant::now(),
            demarrage: Instant::now(),
            prochain_releve: None,
            serie_en_cours: false,
            nouveaux: Vec::new(),
            cle_etat: None,
            cle_liste: None,
        });
        f(etat)
    })
}

fn lire_un_fichier(nom: &str) -> Option<Value> {
    let chemin = crate::config::config_path(nom)?;
    serde_json::from_str(&std::fs::read_to_string(chemin).ok()?).ok()
}

fn reglages_charges(e: &mut Etat) {
    if !e.reglages_charges {
        e.reglages = lire_un_fichier(FICHIER_REGLAGES).map_or_else(Reglages::default, |v| Reglages::assainir(&v));
        e.reglages_charges = true;
    }
}

fn base_chargee(e: &mut Etat) -> &mut Base {
    reglages_charges(e);
    if e.base.is_none() {
        let base = lire_un_fichier(FICHIER_BASE).map_or_else(Base::default, |v| {
            Base::depuis_json(v.get("abonnements").unwrap_or(&Value::Null), v.get("articles").unwrap_or(&Value::Null))
        });
        NON_LUS.store(base.non_lus(), Ordering::Relaxed);
        e.base = Some(base);
    }
    e.base.get_or_insert_with(Base::default)
}

/// Modifie la base ET note le changement (la page sera mise à jour, le disque aussi).
fn modifier<R>(f: impl FnOnce(&mut Base) -> R) -> R {
    avec(|e| {
        let resultat = f(base_chargee(e));
        e.version += 1;
        e.sale = true;
        NON_LUS.store(e.base.as_ref().map_or(0, Base::non_lus), Ordering::Relaxed);
        resultat
    })
}

fn ecrire_si_besoin(force: bool) {
    let a_ecrire = avec(|e| {
        if !e.sale || !(force || e.ecrit_le.elapsed() >= DELAI_ECRITURE) {
            return None;
        }
        e.sale = false;
        e.ecrit_le = Instant::now();
        e.base.as_ref().map(|b| json!({ "version": 1, "abonnements": b.abonnements_en_json(), "articles": b.articles_en_json() }).to_string())
    });
    if let Some(texte) = a_ecrire {
        crate::config::write_config_atomique(FICHIER_BASE, texte);
    }
}

// ───────────────────────────── panneau ─────────────────────────────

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
    crate::win32::cef_ftp::hide_if_visible();
    crate::win32::cef_lecteur::hide_if_visible();
    crate::win32::cef_ascii::hide_if_visible();
    crate::win32::cef_taches::hide_if_visible();
    crate::win32::cef_equations::hide_if_visible();
}

pub fn toggle(rect: [i32; 4], gfx: &crate::gfx::device::GfxDevice, content_scale: f32) {
    CONTENT_SCALE.with(|c| c.set(content_scale * crate::win32::taille_panneaux::facteur("rss")));
    avec(|e| {
        e.cle_etat = None;
        e.cle_liste = None;
    });
    cef_popup::toggle_with(&SLOT, &SPEC, rect, gfx, masquer_les_voisins);
    pousser_l_etat();
}

/// Repousse ce qui a changé — à chaque image ; les clés rendent l'appel gratuit tant que rien ne bouge.
pub fn refresh_if_visible() {
    if cef_popup::is_visible(&SLOT) {
        pousser_l_etat();
        pousser_la_liste();
    }
}

fn appeler(fonction: &str, arguments: &[Value]) {
    let arguments: Vec<String> = arguments.iter().map(Value::to_string).collect();
    cef_popup::execute_js(&SLOT, &format!("window.rss && window.rss.{fonction}({})", arguments.join(",")));
}

fn dire(message: &str) {
    appeler("message", &[json!(message)]);
}

fn pousser_l_etat() {
    let echelle = CONTENT_SCALE.with(Cell::get);
    let progression = rss_reseau::progression();
    let charge = avec(|e| {
        let etat_sync = fichiers_sync::etat_json(fichiers_sync::Famille::Rss);
        let etat_articles = fichiers_sync::etat_json(fichiers_sync::Famille::RssFlux);
        let cle = format!("{}|{progression:?}|{echelle}|{}|{etat_sync}|{etat_articles}", e.version, rss_ia::generation());
        if e.cle_etat.as_deref() == Some(cle.as_str()) {
            return None;
        }
        let reglages = {
            reglages_charges(e);
            e.reglages.vers_json()
        };
        let base = base_chargee(e);
        let abonnements: Vec<Value> = base
            .abonnements
            .iter()
            .map(|a| {
                json!({ "id": a.id, "titre": a.titre_affiche(), "nom": a.nom, "site": a.site, "dossier": a.dossier, "actif": a.actif,
                    "erreur": a.erreur, "releve": a.releve, "nonLus": base.non_lus_du_flux(&a.id), "url": a.url })
            })
            .collect();
        let etat = json!({
            "reglages": reglages,
            "tailleMin": TAILLE_MIN, "tailleMax": TAILLE_MAX, "periodes": PERIODES,
            "abonnements": abonnements, "dossiers": base.dossiers(), "etiquettes": base.etiquettes(),
            "compteurs": { "tout": base.articles.len(), "nonLus": base.non_lus(), "favoris": base.favoris() },
            "progression": progression.map(|(faites, total)| json!({ "faites": faites, "total": total })),
            "ia": etat_de_l_ia(),
            "sync": etat_sync,
            "sync_articles": etat_articles,
            "contentScale": echelle,
        });
        e.cle_etat = Some(cle);
        Some(etat.to_string())
    });
    if let Some(payload) = charge {
        cef_popup::execute_js(&SLOT, &format!("window.setState({payload})"));
    }
}

fn pousser_la_liste() {
    let maintenant = maintenant();
    let liste = avec(|e| {
        let cle = format!("{}|{:?}", e.version, e.filtre);
        if e.cle_liste.as_deref() == Some(cle.as_str()) {
            return None;
        }
        reglages_charges(e);
        let mut filtre = e.filtre.clone();
        filtre.croissant = e.reglages.croissant;
        let extraits = e.reglages.extraits;
        let base = base_chargee(e);
        let trouves = base.filtrer(&filtre, maintenant);
        let total = trouves.len();
        let articles: Vec<Value> = trouves
            .iter()
            .take(ARTICLES_MAX_DANS_LA_LISTE)
            .map(|a| {
                let corps = if a.resume.is_empty() { &a.contenu } else { &a.resume };
                json!({
                    "id": a.id, "titre": a.titre, "flux": a.flux, "fluxTitre": base.abonnement(&a.flux).map_or("", |f| f.titre_affiche()),
                    "date": a.date, "lu": a.lu, "favori": a.favori, "image": a.image, "auteur": a.auteur, "etiquettes": a.etiquettes,
                    "extrait": if extraits { rss_flux::extrait(corps, 170) } else { String::new() },
                })
            })
            .collect();
        e.cle_liste = Some(cle);
        Some(json!({ "articles": articles, "total": total }))
    });
    if let Some(l) = liste {
        appeler("liste", &[l]);
    }
}

// ───────────────────────────── relevés ─────────────────────────────

fn lancer_le_releve(seulement: Option<&str>) {
    let taches: Vec<Tache> = avec(|e| {
        base_chargee(e)
            .abonnements
            .iter()
            .filter(|a| a.actif && seulement.is_none_or(|id| a.id == id))
            .map(|a| Tache::Releve { id: a.id.clone(), url: a.url.clone() })
            .collect()
    });
    if taches.is_empty() {
        return;
    }
    avec(|e| e.serie_en_cours = true);
    rss_reseau::lancer(taches);
}

/// Le relevé automatique : le premier 20 s après le lancement, puis à chaque période.
fn planifier() {
    let a_lancer = avec(|e| {
        reglages_charges(e);
        let minutes = e.reglages.actualisation;
        if minutes == 0 || e.serie_en_cours {
            return false;
        }
        let maintenant = Instant::now();
        let echeance = e.prochain_releve.unwrap_or(e.demarrage + DELAI_PREMIER_RELEVE);
        if maintenant < echeance {
            return false;
        }
        e.prochain_releve = Some(maintenant + Duration::from_secs(u64::from(minutes) * 60));
        base_chargee(e).abonnements.iter().any(|a| a.actif)
    });
    if a_lancer {
        lancer_le_releve(None);
    }
}

fn appliquer_les_resultats() {
    for resultat in rss_reseau::prendre_les_resultats() {
        match resultat {
            Resultat::Releve { id, resultat: Ok(flux) } => {
                let (premier, notifier) = avec(|e| {
                    let premier = base_chargee(e).abonnement(&id).is_none_or(|a| a.releve == 0);
                    (premier, e.reglages.notifications)
                });
                let nouveaux = modifier(|b| b.fusionner(&id, &flux, maintenant()));
                if notifier && !premier {
                    avec(|e| e.nouveaux.extend(nouveaux.into_iter().map(|(_, t)| t)));
                }
            }
            Resultat::Releve { id, resultat: Err(erreur) } => {
                crate::diag!("[rss] relevé de {id} : {erreur}");
                modifier(|b| b.noter_l_erreur(&id, &erreur));
            }
            Resultat::Ajout { dossier, sortie } => match sortie {
                SortieAjout::Flux { url, flux } => {
                    let titre = flux.titre.clone();
                    let nombre = flux.articles.len();
                    let ajoute = modifier(|b| {
                        let id = b.ajouter(&url, &flux.titre, &flux.site, &dossier)?;
                        b.fusionner(&id, &flux, maintenant());
                        Ok::<(), String>(())
                    });
                    match ajoute {
                        Ok(()) => dire(&format!("Abonné à « {titre} » ({nombre} articles).")),
                        Err(erreur) => dire(&erreur),
                    }
                }
                SortieAjout::Choix(choix) => {
                    let liste: Vec<Value> = choix.iter().map(|(u, t)| json!({ "url": u, "titre": t })).collect();
                    appeler("choix", &[json!(liste), json!(dossier)]);
                }
                SortieAjout::Echec(message) => dire(&message),
            },
            Resultat::Page { id, resultat } => match resultat {
                Ok(html) => {
                    let lien = avec(|e| base_chargee(e).article(&id).map(|a| a.lien.clone())).unwrap_or_default();
                    let html: String = html.chars().take(1_500_000).collect();
                    appeler("pageComplete", &[json!({ "id": id, "html": html, "base": lien })]);
                }
                Err(erreur) => appeler("pageComplete", &[json!({ "id": id, "erreur": erreur })]),
            },
        }
    }
    annoncer_la_fin_de_la_serie();
}

fn annoncer_la_fin_de_la_serie() {
    if rss_reseau::progression().is_some() {
        return;
    }
    let titres = avec(|e| {
        if !e.serie_en_cours {
            return Vec::new();
        }
        e.serie_en_cours = false;
        std::mem::take(&mut e.nouveaux)
    });
    if titres.is_empty() || cef_popup::is_visible(&SLOT) {
        return;
    }
    let texte = if titres.len() == 1 {
        titres[0].clone()
    } else {
        let debut: Vec<&str> = titres.iter().take(2).map(String::as_str).collect();
        format!("{} nouveaux articles : {}…", titres.len(), debut.join(" · "))
    };
    bandeau::montrer("Flux RSS", &texte);
}

// ───────────────────────────── gestes ─────────────────────────────

/// `~` : le segment vide de la page (un segment vide disparaîtrait de l'URL).
fn segment(s: &str) -> &str {
    if s == "~" {
        ""
    } else {
        s
    }
}

fn retenir_le_filtre() {
    let Some(v) = cef_data::prendre("rss/filtre").and_then(|o| serde_json::from_slice::<Value>(&o).ok()) else { return };
    let texte = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").chars().take(300).collect::<String>();
    let cible = texte("cible");
    let portee = match v.get("portee").and_then(Value::as_str) {
        Some("flux") if !cible.is_empty() => Portee::Flux(cible),
        Some("dossier") if !cible.is_empty() => Portee::Dossier(cible),
        _ => Portee::Tout,
    };
    let filtre = Filtre {
        portee,
        non_lus: v.get("nonLus").and_then(Value::as_bool).unwrap_or(false),
        favoris: v.get("favoris").and_then(Value::as_bool).unwrap_or(false),
        requete: Requete::analyser(&texte("requete")),
        croissant: false,
    };
    avec(|e| {
        if e.filtre != filtre {
            e.filtre = filtre;
        }
    });
}

fn retenir_les_reglages() {
    let Some(brut) = cef_data::prendre("rss/reglages").and_then(|o| serde_json::from_slice::<Value>(&o).ok()) else { return };
    let nouveaux = Reglages::assainir(&brut);
    let change = avec(|e| {
        reglages_charges(e);
        if e.reglages == nouveaux {
            return false;
        }
        if e.reglages.actualisation != nouveaux.actualisation {
            e.prochain_releve = Some(Instant::now() + Duration::from_secs(u64::from(nouveaux.actualisation) * 60));
        }
        e.reglages = nouveaux.clone();
        e.version += 1;
        true
    });
    if change {
        crate::config::write_config_atomique(FICHIER_REGLAGES, nouveaux.vers_json().to_string());
    }
}

fn ouvrir_un_article(id: &str) {
    let (article, lu_a_l_ouverture, complet_auto) = avec(|e| {
        reglages_charges(e);
        let r = (e.reglages.lu_a_l_ouverture, e.reglages.texte_complet_auto);
        (base_chargee(e).article(id).cloned(), r.0, r.1)
    });
    let Some(a) = article else { return };
    if lu_a_l_ouverture && !a.lu {
        modifier(|b| b.marquer_lu(id, true));
    }
    let nom_du_flux = avec(|e| base_chargee(e).abonnement(&a.flux).map(|f| f.titre_affiche().to_string())).unwrap_or_default();
    let html = if a.contenu.is_empty() { &a.resume } else { &a.contenu };
    appeler(
        "article",
        &[json!({ "id": a.id, "titre": a.titre, "lien": a.lien, "auteur": a.auteur, "date": a.date, "flux": nom_du_flux, "html": html,
            "complet": !a.contenu.is_empty(), "media": a.media, "synthese": a.synthese, "favori": a.favori, "lu": true, "etiquettes": a.etiquettes, "completAuto": complet_auto })],
    );
}

fn lien_ouvrable(lien: &str) -> Option<String> {
    if lien.is_empty() || lien.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let minuscule = lien.to_ascii_lowercase();
    let reste = minuscule.strip_prefix("https://").or_else(|| minuscule.strip_prefix("http://"))?;
    (!reste.is_empty() && !reste.starts_with('/')).then(|| lien.to_string())
}

fn lire_a_voix_haute(id: &str) {
    let Some(a) = avec(|e| base_chargee(e).article(id).cloned()) else { return };
    let corps = if a.contenu.is_empty() { &a.resume } else { &a.contenu };
    let texte: String = format!("{}. {}", a.titre, rss_flux::texte_brut(corps)).chars().take(20_000).collect();
    if !lecture_voix::lire_sur_demande(&texte) {
        dire("La lecture à voix haute n'est pas disponible (aucune voix installée ?).");
    }
}

fn demander_le_texte_complet(id: &str) {
    let Some(lien) = avec(|e| base_chargee(e).article(id).map(|a| a.lien.clone())) else { return };
    if !rss_reseau::hote_public(&lien) {
        return appeler("pageComplete", &[json!({ "id": id, "erreur": "Adresse refusée." })]);
    }
    rss_reseau::lancer(vec![Tache::Page { id: id.to_string(), url: lien }]);
}

fn enregistrer_le_texte_complet(id: &str) {
    let Some(octets) = cef_data::prendre("rss/texte") else { return };
    let texte: String = String::from_utf8_lossy(&octets).chars().take(TEXTE_COMPLET_MAX).collect();
    if texte.trim().is_empty() {
        return;
    }
    modifier(|b| {
        if let Some(a) = b.article_mut(id) {
            a.contenu = texte;
            a.index = String::new();
        }
    });
}

/// Une action sur plusieurs articles à la fois : `{ "action": …, "ids": […], "etiquette": … }` déposé sur `rss/lot`.
fn appliquer_un_lot() {
    let Some(v) = cef_data::prendre("rss/lot").and_then(|o| serde_json::from_slice::<Value>(&o).ok()) else { return };
    let ids: Vec<String> = v.get("ids").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).take(LOT_MAX).map(str::to_string).collect()).unwrap_or_default();
    let action = v.get("action").and_then(Value::as_str).unwrap_or("").to_string();
    let etiquette = v.get("etiquette").and_then(Value::as_str).unwrap_or("").to_string();
    modifier(|b| {
        for id in &ids {
            match action.as_str() {
                "lu" => b.marquer_lu(id, true),
                "non-lu" => b.marquer_lu(id, false),
                "favori" => {
                    if let Some(a) = b.article_mut(id) {
                        a.favori = true;
                    }
                }
                "defavori" => {
                    if let Some(a) = b.article_mut(id) {
                        a.favori = false;
                    }
                }
                "etiqueter" => b.etiqueter(id, &etiquette, true),
                "desetiqueter" => b.etiqueter(id, &etiquette, false),
                _ => {}
            }
        }
    });
}

fn importer_un_opml() {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let Some(chemin) = file_dialog::ouvrir(proprietaire, "Importer des abonnements (OPML)", "opml;xml", "Fichiers OPML") else { return };
    if std::fs::metadata(&chemin).map_or(true, |m| m.len() > FICHIER_OPML_MAX) {
        return dire("Fichier OPML illisible ou trop gros.");
    }
    let entrees = match std::fs::read(&chemin).map_err(|e| e.to_string()).and_then(|o| rss_flux::lire_opml(&o)) {
        Ok(e) => e,
        Err(e) => return dire(&e),
    };
    let nouveaux = importer_des_abonnements(&entrees);
    dire(&format!("{nouveaux} abonnement(s) importé(s) sur {}.", entrees.len()));
}

/// Ajoute les abonnements inconnus et lance leur relevé. Rend le nombre d'ajoutés.
fn importer_des_abonnements(entrees: &[rss_flux::EntreeOpml]) -> usize {
    let ids: Vec<String> = modifier(|b| {
        entrees.iter().filter_map(|e| b.ajouter(&e.url, &e.titre, &e.site, &e.dossier).ok()).collect()
    });
    for id in &ids {
        lancer_le_releve(Some(id));
    }
    ids.len()
}

fn exporter_en_opml() {
    let Some(proprietaire) = cef_popup::hwnd(&SLOT) else { return };
    let entrees: Vec<rss_flux::EntreeOpml> = avec(|e| {
        base_chargee(e)
            .abonnements
            .iter()
            .map(|a| rss_flux::EntreeOpml { titre: a.titre_affiche().to_string(), url: a.url.clone(), site: a.site.clone(), dossier: a.dossier.clone() })
            .collect()
    });
    if entrees.is_empty() {
        return dire("Aucun abonnement à exporter.");
    }
    let Some(chemin) = file_dialog::enregistrer_sous(proprietaire, "Exporter les abonnements (OPML)", "abonnements", "opml", "Fichier OPML") else { return };
    match std::fs::write(&chemin, rss_flux::ecrire_opml(&entrees)) {
        Ok(()) => dire(&format!("Enregistré : {}", chemin.display())),
        Err(e) => {
            crate::diag!("[rss] export OPML : {e}");
            dire("Impossible d'enregistrer le fichier.");
        }
    }
}

fn copier() {
    let Some(texte) = cef_data::prendre("rss/copie").and_then(|o| String::from_utf8(o).ok()) else { return };
    let _ = clipboard::write_text(&texte);
}

fn etat_de_l_ia() -> Value {
    let (etat, detail) = match rss_ia::etat() {
        rss_ia::Etat::Absent => ("absent", json!({})),
        rss_ia::Etat::Installe => ("installe", json!({})),
        rss_ia::Etat::Echec(e) => ("echec", json!({ "erreur": e })),
        rss_ia::Etat::Installation { etape, recu, total } => ("installation", json!({ "etape": etape, "recu": recu, "total": total })),
    };
    json!({ "etat": etat, "detail": detail, "modele": rss_ia::NOM_MODELE, "octets": rss_ia::OCTETS_MODELE })
}

/// Le texte lisible d'un article (contenu complet sinon résumé du flux).
fn texte_de_l_article(a: &crate::win32::rss_base::Article) -> String {
    rss_flux::texte_brut(if a.contenu.is_empty() { &a.resume } else { &a.contenu })
}

fn langue_des_resumes() -> Langue {
    Langue::depuis(&avec(|e| {
        reglages_charges(e);
        e.reglages.langue_resume.clone()
    }))
}

/// `resumer/<id>/<mode>` : le résumé d'un article (rapide tout de suite ; IA sur un fil, ou depuis le cache).
fn resumer_un_article(id: &str, mode: Mode) {
    let Some(a) = avec(|e| base_chargee(e).article(id).cloned()) else { return };
    let cible = Cible::Article(id.to_string());
    let entree = Entree::Article { titre: a.titre.clone(), texte: texte_de_l_article(&a) };
    match mode {
        Mode::Rapide => rendre_le_resume(&cible, mode, &Ok(rss_synthese::resume_rapide(&entree))),
        Mode::Ia if !a.synthese.is_empty() => rendre_le_resume(&cible, mode, &Ok(a.synthese)),
        Mode::Ia => {
            if let Err(e) = rss_synthese::lancer_ia(cible.clone(), entree, langue_des_resumes()) {
                return rendre_le_resume(&cible, mode, &Err(e));
            }
            appeler("synthese", &[json!({ "id": id, "mode": "ia", "attente": true })]);
        }
    }
}

/// `resumer-liste/<mode>` : la liste AFFICHÉE (les 12 premiers articles du filtre courant).
fn resumer_la_liste(mode: Mode) {
    let maintenant = maintenant();
    let articles: Vec<(String, String)> = avec(|e| {
        let filtre = e.filtre.clone();
        let base = base_chargee(e);
        base.filtrer(&filtre, maintenant).iter().take(LISTE_RESUMEE_MAX).map(|a| (a.titre.clone(), rss_flux::extrait(&texte_de_l_article(a), 300))).collect()
    });
    if articles.is_empty() {
        return dire("Aucun article à résumer dans cette vue.");
    }
    let entree = Entree::Liste(articles);
    match mode {
        Mode::Rapide => rendre_le_resume(&Cible::Liste, mode, &Ok(rss_synthese::resume_rapide(&entree))),
        Mode::Ia => match rss_synthese::lancer_ia(Cible::Liste, entree, langue_des_resumes()) {
            Ok(()) => appeler("synthese", &[json!({ "id": "", "liste": true, "mode": "ia", "attente": true })]),
            Err(e) => rendre_le_resume(&Cible::Liste, mode, &Err(e)),
        },
    }
}

fn rendre_le_resume(cible: &Cible, mode: Mode, texte: &Result<String, String>) {
    let (id, liste) = match cible {
        Cible::Article(id) => (id.as_str(), false),
        Cible::Liste => ("", true),
    };
    let charge = match texte {
        Ok(t) => json!({ "id": id, "liste": liste, "mode": mode.nom(), "texte": t }),
        Err(e) => json!({ "id": id, "liste": liste, "mode": mode.nom(), "erreur": e }),
    };
    appeler("synthese", &[charge]);
}

fn appliquer_les_syntheses() {
    for fini in rss_synthese::prendre_les_resultats() {
        if let (Cible::Article(id), Ok(texte)) = (&fini.cible, &fini.texte) {
            modifier(|b| {
                if let Some(a) = b.article_mut(id) {
                    a.synthese = texte.clone();
                }
            });
        }
        rendre_le_resume(&fini.cible, fini.mode, &fini.texte);
    }
    rss_ia::arreter_si_inactif();
}

/// La liste d'abonnements reçue du serveur (déposée par le fil de synchro) est appliquée à la base, qui est à nous.
fn appliquer_la_synchro() {
    appliquer_l_etat_du_telephone();
    let Some(texte) = rss_synchro::prendre_l_entrant() else { return };
    let Some(recus) = rss_synchro::abonnements_de_synchro(&texte) else { return };
    let change = modifier(|b| b.appliquer_les_abonnements(&recus));
    if change {
        // Tout de suite sur le disque : la synchro lit le disque, elle ne doit pas y revoir l'ancienne liste.
        ecrire_si_besoin(true);
        lancer_le_releve(None);
    }
}

/// « Lu » et favoris écrits depuis la page web (déposés par le fil de synchro) sont appliqués à la base.
fn appliquer_l_etat_du_telephone() {
    let Some(texte) = rss_publication::prendre_l_etat() else { return };
    let Some((lus, favoris)) = rss_publication::etat_de_synchro(&texte) else { return };
    if modifier(|b| b.appliquer_l_etat(&lus, &favoris)) {
        // Tout de suite sur le disque : la synchro lit le disque, elle ne doit pas y revoir l'ancien état.
        ecrire_si_besoin(true);
    }
}

pub fn dispatch_actions() {
    appliquer_la_synchro();
    appliquer_les_syntheses();
    appliquer_les_resultats();
    planifier();
    ecrire_si_besoin(false);
    for action in cef_popup::drain_actions(&SLOT) {
        let Some(reste) = action.strip_prefix("rss/") else {
            crate::diag!("[rss] action inconnue : {action:?}");
            continue;
        };
        let parts: Vec<String> = reste.split('/').map(crate::win32::cef_app::percent_decode).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["ready"] => avec(|e| {
                e.cle_etat = None;
                e.cle_liste = None;
            }),
            ["close"] => {
                ecrire_si_besoin(true);
                cef_popup::fermer_par_geste(&SLOT);
            }
            ["ajouter", adresse, dossier] => rss_reseau::lancer(vec![Tache::Ajout { saisie: (*adresse).to_string(), dossier: segment(dossier).to_string() }]),
            ["actualiser"] => lancer_le_releve(None),
            ["actualiser-flux", id] => lancer_le_releve(Some(id)),
            ["filtre"] => retenir_le_filtre(),
            ["article", id] => ouvrir_un_article(id),
            ["lu", id, etat] => modifier(|b| b.marquer_lu(id, *etat == "1")),
            ["favori", id] => modifier(|b| b.basculer_favori(id)),
            ["etiqueter", id, etiquette, pose] => modifier(|b| b.etiqueter(id, etiquette, *pose == "1")),
            ["tout-lu"] => {
                let (filtre, maintenant) = (avec(|e| e.filtre.clone()), maintenant());
                let n = modifier(|b| b.tout_marquer_lu(&filtre, maintenant));
                dire(&format!("{n} article(s) marqué(s) comme lus."));
            }
            ["lot"] => appliquer_un_lot(),
            ["renommer", id, nom] => modifier(|b| b.renommer(id, segment(nom))),
            ["deplacer", id, dossier] => modifier(|b| b.deplacer(id, segment(dossier))),
            ["activer", id, etat] => modifier(|b| b.activer(id, *etat == "1")),
            ["supprimer", id] => modifier(|b| b.supprimer_l_abonnement(id)),
            ["dossier-renommer", ancien, nouveau] => modifier(|b| b.renommer_le_dossier(ancien, segment(nouveau))),
            ["opml-importer"] => importer_un_opml(),
            ["opml-exporter"] => exporter_en_opml(),
            ["ouvrir-lien", lien] => match lien_ouvrable(lien) {
                Some(url) => appicon::open(&url),
                None => crate::diag!("[rss] lien refusé : {lien:?}"),
            },
            ["copier"] => copier(),
            ["lire-voix", id] => lire_a_voix_haute(id),
            ["texte-complet", id] => demander_le_texte_complet(id),
            ["texte-enregistre", id] => enregistrer_le_texte_complet(id),
            ["reglages"] => retenir_les_reglages(),
            ["resumer", id, mode] => match Mode::depuis(mode) {
                Some(m) => resumer_un_article(id, m),
                None => crate::diag!("[rss] mode de résumé inconnu : {mode:?}"),
            },
            ["resumer-liste", mode] => match Mode::depuis(mode) {
                Some(m) => resumer_la_liste(m),
                None => crate::diag!("[rss] mode de résumé inconnu : {mode:?}"),
            },
            ["ia-installer"] => {
                if !rss_ia::installer() {
                    dire("Une installation est déjà en cours.");
                }
            }
            ["ia-annuler"] => rss_ia::annuler(),
            ["sync"] => fichiers_sync::basculer(fichiers_sync::Famille::Rss),
            ["sync-articles"] => fichiers_sync::basculer(fichiers_sync::Famille::RssFlux),
            ["sync-maintenant"] => fichiers_sync::synchroniser_maintenant(),
            ["ia-desinstaller"] => match rss_ia::desinstaller() {
                Ok(()) => dire("L'IA locale a été désinstallée."),
                Err(e) => dire(&e),
            },
            ["journal", texte] => crate::diag!("[rss] page : {}", texte.chars().take(300).collect::<String>()),
            _ => crate::diag!("[rss] action inconnue : {action:?}"),
        }
    }
}

pub fn hide_if_visible() {
    cef_popup::hide_if_visible(&SLOT);
}

pub fn render_if_visible(rect: [i32; 4], tint_rgba: [f32; 4], accent_rgb: [f32; 3], dark_mode: bool) {
    cef_popup::resize_if_needed(&SLOT, rect);
    cef_popup::render_if_visible(&SLOT, tint_rgba, cef_popup::rayon_d_applet(), cef_popup::PopupPalette::Window { accent_rgb, dark_mode });
}

/// Voir `win32::cef_calendar_applet::debug_dump_backbuffer` — le harnais a DEUX listes à tenir (`NEURADESK_DEBUG_OPEN=rss`).
pub fn debug_dump_backbuffer(path: &Path) -> bool {
    cef_popup::debug_dump_backbuffer(&SLOT, path)
}

/// Harnais seulement (`NEURADESK_DEBUG_FICHIER`) : lit ce fichier de flux (RSS/Atom) comme s'il venait de `https://debug.invalid/flux`,
/// l'ajoute à la base et ouvre le premier article — de quoi voir la page sans réseau.
pub fn debug_ouvrir(chemin: PathBuf) {
    let Ok(octets) = std::fs::read(&chemin) else { return crate::diag!("[rss] harnais : {} illisible", chemin.display()) };
    let flux = match rss_flux::analyser(&octets) {
        Ok(f) => f,
        Err(e) => return crate::diag!("[rss] harnais : {e}"),
    };
    let premier = modifier(|b| {
        let id = b.ajouter("https://debug.invalid/flux", &flux.titre, &flux.site, "Essais").unwrap_or_else(|_| crate::win32::rss_base::id_de_l_abonnement("https://debug.invalid/flux"));
        b.fusionner(&id, &flux, maintenant());
        b.filtrer(&Filtre::default(), maintenant()).first().map(|a| a.id.clone())
    });
    if let Some(id) = premier {
        ouvrir_un_article(&id);
        // Harnais : `NEURADESK_DEBUG_RESUME=rapide|ia` demande aussi le résumé de ce premier article.
        if let Some(mode) = std::env::var("NEURADESK_DEBUG_RESUME").ok().as_deref().and_then(Mode::depuis) {
            resumer_un_article(&id, mode);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = cef_popup::dispatch_input(&SLOT, msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    #![allow(non_snake_case)]
    use super::*;

    const PAGE_HTML: &str = include_str!("../../assets/popups/rss.html");
    const SCRIPT_IA: &str = include_str!("../../assets/popups/rss_ia.js");
    /// La page = rss.html + le script des résumés (ils partagent leurs globales et leurs verbes).
    fn page() -> String {
        format!("{PAGE_HTML}\n{SCRIPT_IA}")
    }

    /// Les verbes que `dispatch_actions` accepte — même lecture que `cef_ascii::tests`.
    fn verbes_du_dispatch() -> Vec<String> {
        let source = include_str!("cef_rss.rs");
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
        let page = page();
        let PAGE = page.as_str();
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
        let (mut page, mut rust) = (verbes_de_la_page(), verbes_du_dispatch());
        page.sort();
        page.dedup();
        rust.sort();
        rust.dedup();
        assert_eq!(page, rust);
    }

    /// ⛔ `on_before_browse` retire les `/` en fin d'URL : un DERNIER segment vide disparaît et l'action arrive amputée.
    #[test]
    fn la_page_n_envoie_jamais_de_segment_vide() {
        let mut appels = 0;
        let page = page();
        let PAGE = page.as_str();
        for (i, _) in PAGE.match_indices("go(") {
            let arguments = PAGE[i + 3..].split(')').next().unwrap_or_default();
            assert!(!arguments.contains("\"\"") && !arguments.contains("''"), "segment vide dans rss.html : go({arguments})");
            appels += 1;
        }
        assert!(appels >= 10, "{appels} appels seulement : la lecture de la page a changé ?");
    }

    /// Les fonctions que Rust appelle dans la page (`appeler("…")`) doivent y exister (une exception de page CEF ne se voit nulle part).
    #[test]
    fn la_page_definit_chaque_fonction_que_rust_appelle() {
        let source = include_str!("cef_rss.rs");
        let rust = source.split("#[cfg(test)]").next().unwrap_or(source);
        let page = page();
        let PAGE = page.as_str();
        let appelees: Vec<&str> = rust.match_indices("appeler(\"").filter_map(|(i, _)| rust[i + 9..].split('"').next()).collect();
        assert!(appelees.len() >= 4, "{appelees:?}");
        for fonction in appelees {
            assert!(PAGE.contains(&format!("{fonction}(")) || PAGE.contains(&format!("{fonction}:")), "window.rss.{fonction} absente de rss.html");
        }
        for fonction in ["window.setState", "function go", "window.rss"] {
            assert!(PAGE.contains(fonction), "{fonction} absente de rss.html");
        }
    }

    /// ⛔ Le texte d'un flux est un contenu de TIERS : la page l'affiche dans un cadre sans script et sous une CSP stricte.
    #[test]
    fn la_page_isole_le_contenu_des_flux() {
        let PAGE = PAGE_HTML;
        assert!(PAGE.contains("sandbox"), "le contenu d'un article doit être dans un iframe sandbox");
        assert!(PAGE.contains("Content-Security-Policy"), "le contenu d'un article doit porter une CSP");
        assert!(PAGE.contains("script-src 'none'") || PAGE.contains("default-src 'none'"), "aucun script permis dans l'article");
    }

    #[test]
    fn seuls_http_et_https_s_ouvrent() {
        assert_eq!(lien_ouvrable("https://exemple.fr/a?b=1").as_deref(), Some("https://exemple.fr/a?b=1"));
        assert_eq!(lien_ouvrable("HTTP://exemple.fr").as_deref(), Some("HTTP://exemple.fr"));
        for refuse in ["file:///C:/Windows/System32/cmd.exe", "javascript:alert(1)", "calc.exe", "C:\\x.exe", "https://", "https:///x", "https://a b.fr", "", "ms-settings:network"] {
            assert_eq!(lien_ouvrable(refuse), None, "{refuse:?}");
        }
    }

    #[test]
    fn le_segment_tilde_est_un_segment_vide() {
        assert_eq!(segment("~"), "");
        assert_eq!(segment("Tech"), "Tech");
    }
}
