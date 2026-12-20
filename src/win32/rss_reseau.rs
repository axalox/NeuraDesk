//! LE RÉSEAU DE L'APPLET « FLUX RSS » : télécharger un flux, trouver le flux d'un site, télécharger la page d'un article. Des fils
//! à part (au plus `FILS` à la fois), jamais le fil de l'interface : le résultat est posé dans une boîte que `win32::cef_rss`
//! vide à chaque image (`prendre_les_resultats`).
//!
//! ⚠️ **PAS DE REQUÊTE CONDITIONNELLE** (ETag / If-Modified-Since) : le client WinHTTP de NeuraDesk (`meteo::Client`) ne rend que
//! le statut et le corps, pas les en-têtes de réponse. Un relevé retélécharge donc le flux entier ; le plafond de taille et le
//! petit nombre de fils bornent le coût.
//!
//! ⛔ **LA PAGE D'UN ARTICLE VIENT D'UN FLUX, DONC D'UN TIERS** : avant de la télécharger, `hote_public` refuse `localhost`, les
//! noms en `.local`/`.internal` et les adresses IP privées, de bouclage ou locales au lien — un flux ne doit pas pouvoir faire
//! interroger le réseau de l'utilisateur. (Les flux saisis par l'utilisateur lui-même, eux, peuvent être locaux.)

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::win32::meteo::Client;
use crate::win32::rss_flux::{self, FluxBrut};

const FILS: usize = 4;
/// Un flux ou une page plus gros que cela est refusé (un serveur qui ne finit pas de répondre remplirait la mémoire).
const REPONSE_MAX: usize = 8 * 1024 * 1024;
const ACCEPT_FLUX: &str = "application/rss+xml, application/atom+xml, application/feed+json, application/xml;q=0.9, text/xml;q=0.8, */*;q=0.5";
/// Les adresses qu'on essaie quand un site n'annonce aucun flux.
const CHEMINS_USUELS: [&str; 6] = ["/feed", "/rss", "/atom.xml", "/feed.xml", "/rss.xml", "/index.xml"];

pub enum Tache {
    Releve { id: String, url: String },
    Ajout { saisie: String, dossier: String },
    Page { id: String, url: String },
}

pub enum SortieAjout {
    /// Le flux, à l'adresse finale.
    Flux { url: String, flux: FluxBrut },
    /// Plusieurs flux annoncés par la page : `(adresse, titre)`.
    Choix(Vec<(String, String)>),
    Echec(String),
}

pub enum Resultat {
    Releve { id: String, resultat: Result<FluxBrut, String> },
    Ajout { dossier: String, sortie: SortieAjout },
    Page { id: String, resultat: Result<String, String> },
}

static FILE: Mutex<VecDeque<Tache>> = Mutex::new(VecDeque::new());
static RESULTATS: Mutex<Vec<Resultat>> = Mutex::new(Vec::new());
/// Les tâches pas encore finies (en file ou en cours) et le total de la série : de quoi montrer « 3 / 12 ».
static RESTANTES: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static FILS_VIVANTS: AtomicUsize = AtomicUsize::new(0);

fn verrou<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `(faites, total)` de la série en cours ; `None` quand rien ne tourne.
pub fn progression() -> Option<(usize, usize)> {
    let restantes = RESTANTES.load(Ordering::Acquire);
    (restantes > 0).then(|| {
        let total = TOTAL.load(Ordering::Acquire).max(restantes);
        (total - restantes, total)
    })
}

pub fn prendre_les_resultats() -> Vec<Resultat> {
    std::mem::take(&mut *verrou(&RESULTATS))
}

/// Met des tâches en file et réveille les fils. Les tâches s'ajoutent à la série en cours.
pub fn lancer(taches: Vec<Tache>) {
    if taches.is_empty() {
        return;
    }
    if RESTANTES.load(Ordering::Acquire) == 0 {
        TOTAL.store(0, Ordering::Release);
    }
    RESTANTES.fetch_add(taches.len(), Ordering::AcqRel);
    TOTAL.fetch_add(taches.len(), Ordering::AcqRel);
    let nombre = taches.len();
    // La file et le compte des fils bougent SOUS LE MÊME VERROU : un fil qui n'a plus rien à faire se retire dans ce verrou, et
    // `lancer` voit alors exactement combien il en reste (sinon une tâche arrivée à cet instant n'aurait personne).
    let a_lancer = {
        let mut file = verrou(&FILE);
        file.extend(taches);
        let manquants = nombre.min(FILS).saturating_sub(FILS_VIVANTS.load(Ordering::Acquire));
        FILS_VIVANTS.fetch_add(manquants, Ordering::AcqRel);
        manquants
    };
    for _ in 0..a_lancer {
        if std::thread::Builder::new().name("rss-reseau".into()).spawn(travailler).is_err() {
            FILS_VIVANTS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

fn travailler() {
    let client = Client::ouvrir("rss");
    loop {
        let tache = {
            let mut file = verrou(&FILE);
            match file.pop_front() {
                Some(t) => t,
                None => {
                    FILS_VIVANTS.fetch_sub(1, Ordering::AcqRel);
                    return;
                }
            }
        };
        let resultat = match &client {
            Ok(c) => executer(c, tache),
            Err(e) => erreur_de(tache, e),
        };
        verrou(&RESULTATS).push(resultat);
        RESTANTES.fetch_sub(1, Ordering::AcqRel);
    }
}

fn erreur_de(tache: Tache, e: &str) -> Resultat {
    match tache {
        Tache::Releve { id, .. } => Resultat::Releve { id, resultat: Err(e.to_string()) },
        Tache::Ajout { dossier, .. } => Resultat::Ajout { dossier, sortie: SortieAjout::Echec(e.to_string()) },
        Tache::Page { id, .. } => Resultat::Page { id, resultat: Err(e.to_string()) },
    }
}

fn executer(client: &Client, tache: Tache) -> Resultat {
    match tache {
        Tache::Releve { id, url } => Resultat::Releve { id, resultat: telecharger(client, &url).and_then(|o| rss_flux::analyser(&o)) },
        Tache::Ajout { saisie, dossier } => Resultat::Ajout { dossier, sortie: ajouter(client, &saisie) },
        Tache::Page { id, url } => Resultat::Page { id, resultat: page(client, &url) },
    }
}

fn telecharger(client: &Client, url: &str) -> Result<Vec<u8>, String> {
    let (statut, corps) = client.envoyer_borne("GET", url, &[format!("Accept: {ACCEPT_FLUX}")], &[], REPONSE_MAX)?;
    match statut {
        200 => Ok(corps),
        404 | 410 => Err("Adresse introuvable (404).".into()),
        401 | 403 => Err(format!("Accès refusé ({statut}) : flux privé ou protégé.")),
        429 => Err("Trop de requêtes (429) : le site demande de patienter.".into()),
        s => Err(format!("Le site a répondu {s}.")),
    }
}

/// Une adresse saisie → un flux : le flux lui-même, sinon ceux que la page annonce, sinon les chemins usuels.
fn ajouter(client: &Client, saisie: &str) -> SortieAjout {
    let source = rss_flux::adresse_de_source(saisie);
    let Some(url) = source.or_else(|| rss_flux::adresse_valide(saisie)) else {
        return SortieAjout::Echec("Adresse invalide : saisissez celle d'un flux ou d'un site (exemple.fr).".into());
    };
    let octets = match telecharger(client, &url) {
        Ok(o) => o,
        Err(e) => return SortieAjout::Echec(e),
    };
    if rss_flux::ressemble_a_un_flux(&octets) {
        return match rss_flux::analyser(&octets) {
            Ok(flux) => SortieAjout::Flux { url, flux },
            Err(e) => SortieAjout::Echec(e),
        };
    }
    let html = rss_flux::decoder(&octets);
    let mut candidats = rss_flux::decouvrir(&html, &url);
    if candidats.is_empty() {
        candidats = CHEMINS_USUELS.iter().map(|c| (rss_flux::resoudre(&url, c), String::new())).collect();
        // Les chemins usuels ne sont que des hypothèses : on garde ceux qui répondent par un vrai flux.
        for (adresse, _) in candidats.clone() {
            if let Ok(o) = telecharger(client, &adresse) {
                if rss_flux::ressemble_a_un_flux(&o) {
                    if let Ok(flux) = rss_flux::analyser(&o) {
                        return SortieAjout::Flux { url: adresse, flux };
                    }
                }
            }
        }
        return SortieAjout::Echec("Aucun flux trouvé sur cette page.".into());
    }
    if candidats.len() == 1 {
        let (adresse, _) = candidats.remove(0);
        return match telecharger(client, &adresse).and_then(|o| rss_flux::analyser(&o)) {
            Ok(flux) => SortieAjout::Flux { url: adresse, flux },
            Err(e) => SortieAjout::Echec(e),
        };
    }
    SortieAjout::Choix(candidats)
}

fn page(client: &Client, url: &str) -> Result<String, String> {
    if !hote_public(url) {
        return Err("Adresse refusée (réseau local).".into());
    }
    let (statut, corps) = client.envoyer_borne("GET", url, &["Accept: text/html,application/xhtml+xml;q=0.9,*/*;q=0.5".to_string()], &[], REPONSE_MAX)?;
    if statut != 200 {
        return Err(format!("Le site a répondu {statut}."));
    }
    Ok(rss_flux::decoder(&corps))
}

/// L'hôte d'une adresse n'est ni `localhost`, ni un nom local, ni une adresse IP privée, de bouclage ou locale au lien.
pub fn hote_public(url: &str) -> bool {
    let Some(reste) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else { return false };
    let autorite = reste.split(['/', '?', '#']).next().unwrap_or("");
    let sans_identifiants = autorite.rsplit('@').next().unwrap_or("");
    let hote = if let Some(v6) = sans_identifiants.strip_prefix('[') {
        v6.split(']').next().unwrap_or("").to_string()
    } else {
        sans_identifiants.split(':').next().unwrap_or("").to_string()
    }
    .to_ascii_lowercase();
    if hote.is_empty() || hote == "localhost" || hote.ends_with(".local") || hote.ends_with(".internal") || hote.ends_with(".localhost") || !hote.contains(['.', ':']) {
        return false;
    }
    if let Ok(v4) = hote.parse::<std::net::Ipv4Addr>() {
        return !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast());
    }
    if let Ok(v6) = hote.parse::<std::net::Ipv6Addr>() {
        let premier = v6.segments()[0];
        return !(v6.is_loopback() || v6.is_unspecified() || premier & 0xfe00 == 0xfc00 || premier & 0xffc0 == 0xfe80 || v6.to_ipv4_mapped().is_some());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_reseau_local_est_refuse_pour_la_page_d_un_article() {
        for refuse in [
            "http://localhost/x",
            "http://127.0.0.1/",
            "https://192.168.1.1/admin",
            "http://10.0.0.5:8080/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://nas.local/feed",
            "http://imprimante/",
            "http://user:pw@127.0.0.1/",
            "ftp://exemple.fr/",
            "javascript:alert(1)",
        ] {
            assert!(!hote_public(refuse), "{refuse} aurait dû être refusé");
        }
        for accepte in ["https://exemple.fr/a", "http://blog.exemple.fr:8080/x?y=1", "https://8.8.8.8/", "https://[2001:db8::1]/"] {
            assert!(hote_public(accepte), "{accepte} aurait dû passer");
        }
    }

    #[test]
    fn la_progression_se_lit_de_la_file() {
        // Sans tâche, rien ne tourne.
        if RESTANTES.load(Ordering::Acquire) == 0 {
            assert_eq!(progression(), None);
        }
    }

    /// Réseau réel (à la main : `cargo test --release reseau_reel -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn reseau_reel_decouverte_et_flux_direct() {
        let client = Client::ouvrir("rss").expect("client");
        for saisie in ["https://blog.rust-lang.org/", "https://hnrss.org/frontpage", "lemonde.fr"] {
            match ajouter(&client, saisie) {
                SortieAjout::Flux { url, flux } => println!("{saisie} -> flux {url} « {} » {} articles", flux.titre, flux.articles.len()),
                SortieAjout::Choix(c) => println!("{saisie} -> {} choix : {c:?}", c.len()),
                SortieAjout::Echec(e) => println!("{saisie} -> ECHEC {e}"),
            }
        }
    }
}
