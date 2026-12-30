//! **LA SYNCHRONISATION DE L'AGENDA PARTAGÉ** — le réseau : un fil qui va échanger avec chaque
//! cible (le serveur du LXC et/ou d'autres PC), et un fil qui reçoit les échanges des autres PC.
//! Le protocole est dans `agenda_echange`, les réglages et l'invitation dans `agenda_reglages`,
//! la lecture HTTP dans `agenda_http`.
//!
//! DEMANDE (2026-12-01) : « synchroniser entre utilisateurs sans passer par le serveur s'il n'y
//! en a pas » ⇒ **DEUX MODES, UN PROTOCOLE** : avec un serveur, tout le monde l'a pour cible ;
//! sans serveur, chaque PC écoute (Tailscale) et contacte les autres.
//!
//! ⛔ **RÈGLES DE FIL** (relues par un second regard) :
//! - jamais de verrou tenu pendant un appel réseau : on copie, on déverrouille, on envoie ;
//! - ces fils n'écrivent NI le fichier NI la page : ils lèvent `A_SAUVER`, et le fil de
//!   l'interface (`cef_agenda::refresh_if_visible`) sauve et pousse l'état ;
//! - ils ne démarrent QU'APRÈS le chargement du fichier (`demarrer`, appelé par `charger`),
//!   sinon la copie du disque écraserait ce qui est venu du réseau ;
//! - un panic dans le traitement d'une connexion ne tue pas l'écouteur (`catch_unwind`).
//!
//! ⛔ **L'ÉCOUTEUR NE SE LIE QU'À L'ADRESSE TAILSCALE de ce PC** (jamais `0.0.0.0` : n'importe
//! quelle machine du réseau local peut se donner une adresse `100.x`, donc filtrer l'origine ne
//! suffit pas). Si Tailscale est éteint, il attend et réessaie. Le pare-feu de Windows demande
//! l'autorisation à la première écoute : refusée, aucun échange n'arrive, sans erreur — d'où l'état
//! « jamais contacté » montré par la page.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::win32::agenda_echange as echange;
use crate::win32::agenda_http as http;
use crate::win32::agenda_partage::{maintenant_ms, Magasin, Objet};
use crate::win32::agenda_reglages::{est_tailscale, jeton_valide, Reglages};
use crate::win32::{cef_agenda, meteo, ssh_serveurs};

const FICHIER: &str = "agenda_sync.json";
/// Cadence fenêtre ouverte / fermée.
const PERIODE_OUVERTE: Duration = Duration::from_secs(30);
const PERIODE_FERMEE: Duration = Duration::from_secs(300);
/// Le plus long temps d'attente avant de réessayer une cible qui ne répond pas.
const ATTENTE_MAX_S: u64 = 600;
/// Au plus ce nombre de connexions entrantes traitées en même temps.
const CONNEXIONS_MAX: usize = 8;
/// L'adresse « magique » de Tailscale : la route vers elle passe par l'interface Tailscale.
const ADRESSE_SONDE: &str = "100.100.100.100:53";

static REGLAGES: Mutex<Reglages> = Mutex::new(Reglages { jeton: String::new(), cibles: Vec::new(), pairs: Vec::new(), ecoute: false, port: 8766 });
static ETAT: Mutex<Etat> = Mutex::new(Etat::new());
static A_SAUVER: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);
static A_AFFICHER: AtomicBool = AtomicBool::new(false);
static MAINTENANT: AtomicBool = AtomicBool::new(false);
static FENETRE_OUVERTE: AtomicBool = AtomicBool::new(false);
static DEMARRE: AtomicBool = AtomicBool::new(false);
static CONNEXIONS: AtomicUsize = AtomicUsize::new(0);

/// Ce que la page montre de la synchronisation.
#[derive(Debug)]
struct Etat {
    ecoute: &'static str,
    derniere_reussite: Option<i64>,
    dernier_contact_entrant: Option<i64>,
    /// `(cible, motif)` de la dernière tentative de chaque cible en échec.
    echecs: Vec<(String, String)>,
    en_cours: bool,
}

impl Etat {
    const fn new() -> Etat {
        Etat { ecoute: "inactive", derniere_reussite: None, dernier_contact_entrant: None, echecs: Vec::new(), en_cours: false }
    }
}

fn verrouiller<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────────── ce que l'interface appelle ─────────────────────────────

/// Lit les réglages puis lance les deux fils. Appelé UNE fois, après le chargement de l'agenda.
pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    *verrouiller(&REGLAGES) = lire_les_reglages();
    std::thread::Builder::new().name("agenda-sync".into()).spawn(boucle_client).ok();
    std::thread::Builder::new().name("agenda-ecoute".into()).spawn(boucle_ecouteur).ok();
}

/// Une modification vient d'être faite ici : l'envoyer sans attendre la prochaine période.
pub fn demander() {
    DEMANDE.store(true, Ordering::SeqCst);
}

/// Le bouton « Synchroniser » : tout de suite, sans tenir compte des attentes.
pub fn synchroniser_maintenant() {
    MAINTENANT.store(true, Ordering::SeqCst);
    DEMANDE.store(true, Ordering::SeqCst);
}

pub fn fenetre_ouverte(ouverte: bool) {
    FENETRE_OUVERTE.store(ouverte, Ordering::Relaxed);
}

/// `true` une fois par changement venu du réseau : l'interface sauve le fichier et pousse l'état.
pub fn prendre_a_sauver() -> bool {
    A_SAUVER.swap(false, Ordering::SeqCst)
}

/// `true` une fois par changement d'état à montrer (fin d'un tour, contact reçu, écoute).
pub fn prendre_a_afficher() -> bool {
    A_AFFICHER.swap(false, Ordering::SeqCst)
}

pub fn est_configure() -> bool {
    jeton_valide(&verrouiller(&REGLAGES).jeton)
}

/// Modifie les réglages (sous verrou), les sauve, et réveille le fil client.
pub fn modifier_les_reglages<R>(f: impl FnOnce(&mut Reglages) -> R) -> R {
    let (sortie, copie) = {
        let mut r = verrouiller(&REGLAGES);
        let sortie = f(&mut r);
        (sortie, r.clone())
    };
    ecrire_les_reglages(&copie);
    demander();
    sortie
}

/// Crée un nouveau groupe (jeton neuf) : ce PC écoute, et sera la cible des invités.
pub fn creer_le_groupe() {
    modifier_les_reglages(|r| {
        *r = Reglages { jeton: crate::win32::agenda_reglages::nouveau_jeton(), ecoute: true, ..Reglages::default() };
    });
}

/// Le code à donner aux autres. `None` si aucun groupe n'existe.
pub fn code_d_invitation() -> Option<String> {
    let r = verrouiller(&REGLAGES).clone();
    jeton_valide(&r.jeton).then(|| r.invitation(mon_adresse(&r).as_deref()))
}

/// Rejoint un groupe à partir d'un code. ⛔ L'appelant s'occupe de l'agenda local avant (voir
/// `cef_agenda`) : ici on ne touche qu'aux réglages.
pub fn rejoindre(code: &str, ecoute: bool) -> bool {
    let Some(neuf) = Reglages::depuis_invitation(code) else { return false };
    modifier_les_reglages(|r| *r = Reglages { ecoute, ..neuf });
    true
}

/// Quitte le groupe : on garde l'agenda local, on n'échange plus.
pub fn quitter() {
    modifier_les_reglages(|r| *r = Reglages::default());
    let mut e = verrouiller(&ETAT);
    e.echecs.clear();
}

pub fn regler_l_ecoute(ecoute: bool) {
    modifier_les_reglages(|r| r.ecoute = ecoute);
}

/// L'état pour la page.
pub fn etat_json() -> Value {
    let r = verrouiller(&REGLAGES).clone();
    let e = verrouiller(&ETAT);
    json!({
        "configure": jeton_valide(&r.jeton),
        "ecoute": r.ecoute,
        "ecoute_etat": e.ecoute,
        "adresse": mon_adresse(&r),
        "cibles": r.cibles,
        "pairs": r.pairs,
        "en_cours": e.en_cours,
        "derniere_reussite": e.derniere_reussite,
        "dernier_contact_entrant": e.dernier_contact_entrant,
        "echecs": e.echecs.iter().map(|(c, m)| json!({ "cible": c, "jeton_refuse": m.starts_with("jeton refusé") })).collect::<Vec<_>>(),
    })
}

// ───────────────────────────── le disque ─────────────────────────────

fn lire_les_reglages() -> Reglages {
    let valeur: Value = crate::config::config_path(FICHIER)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null);
    depuis_json(&valeur, &|c| ssh_serveurs::dechiffrer(c))
}

fn ecrire_les_reglages(r: &Reglages) {
    // ⛔ Un test ne touche JAMAIS aux vrais réglages de l'utilisateur.
    if cfg!(test) {
        return;
    }
    let Some(valeur) = en_json(r, &|c| ssh_serveurs::chiffrer(c)) else {
        crate::diag!("[agenda] ⛔ jeton non chiffrable : réglages de synchro NON écrits");
        return;
    };
    if !crate::config::write_config_atomique(FICHIER, valeur.to_string()) {
        crate::diag!("[agenda] ⛔ réglages de synchro non écrits");
    }
}

/// Le JSON du disque : le jeton y est CHIFFRÉ (DPAPI), jamais en clair.
fn en_json(r: &Reglages, chiffrer: &dyn Fn(&str) -> Option<String>) -> Option<Value> {
    let jeton = if r.jeton.is_empty() { String::new() } else { chiffrer(&r.jeton)? };
    Some(json!({ "jeton": jeton, "cibles": r.cibles, "pairs": r.pairs, "ecoute": r.ecoute, "port": r.port }))
}

fn depuis_json(v: &Value, dechiffrer: &dyn Fn(&str) -> Option<String>) -> Reglages {
    let liste = |cle: &str| -> Vec<String> { v.get(cle).and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default() };
    let jeton = v.get("jeton").and_then(Value::as_str).filter(|j| !j.is_empty()).and_then(dechiffrer).filter(|j| jeton_valide(j)).unwrap_or_default();
    let mut r = Reglages { jeton, ..Reglages::default() };
    r.cibles = liste("cibles").iter().filter_map(|c| crate::win32::agenda_reglages::cible_valide(c)).take(crate::win32::agenda_reglages::CIBLES_MAX).collect();
    for p in liste("pairs") {
        r.apprendre(&p, None);
    }
    r.ecoute = v.get("ecoute").and_then(Value::as_bool).unwrap_or(false) && !r.jeton.is_empty();
    r.port = v.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).filter(|p| *p >= 1024).unwrap_or(crate::win32::agenda_reglages::PORT_DEFAUT);
    r
}

// ───────────────────────────── l'adresse de ce PC ─────────────────────────────

/// L'adresse Tailscale de ce PC, trouvée en demandant à Windows par quelle adresse il joindrait
/// `100.100.100.100` (aucun paquet n'est envoyé). Si Tailscale est éteint, la route passe par le
/// réseau normal et l'adresse n'est PAS en `100.64/10` : on rend `None`.
pub(crate) fn mon_ip() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(ADRESSE_SONDE).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if est_tailscale(ip) && crate::win32::carte_tailscale::porte(ip) => Some(ip),
        _ => None,
    }
}

fn mon_adresse(r: &Reglages) -> Option<String> {
    mon_ip().map(|ip| format!("{ip}:{}", r.port))
}

// ───────────────────────────── le client ─────────────────────────────

struct Attente {
    cible: String,
    echecs: u32,
    jusqu_a: Instant,
}

fn boucle_client() {
    let mut attentes: Vec<Attente> = Vec::new();
    let mut prochaine = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let demande = DEMANDE.swap(false, Ordering::SeqCst);
        let maintenant = MAINTENANT.swap(false, Ordering::SeqCst);
        if !demande && Instant::now() < prochaine {
            continue;
        }
        let periode = if FENETRE_OUVERTE.load(Ordering::Relaxed) { PERIODE_OUVERTE } else { PERIODE_FERMEE };
        prochaine = Instant::now() + periode;
        let r = verrouiller(&REGLAGES).clone();
        if !jeton_valide(&r.jeton) {
            continue;
        }
        if maintenant {
            attentes.clear();
        }
        let moi = mon_adresse(&r);
        verrouiller(&ETAT).en_cours = true;
        for cible in r.destinations(moi.as_deref()) {
            if attentes.iter().any(|a| a.cible == cible && Instant::now() < a.jusqu_a) {
                continue;
            }
            let issue = std::panic::catch_unwind(|| echanger_avec(&cef_agenda::MAGASIN, &REGLAGES, &cible, &r.jeton, moi.as_deref()))
                .unwrap_or_else(|_| Err("erreur interne".into()));
            suite_de_l_echange(&mut attentes, &cible, issue);
        }
        verrouiller(&ETAT).en_cours = false;
        A_AFFICHER.store(true, Ordering::SeqCst);
    }
}

fn suite_de_l_echange(attentes: &mut Vec<Attente>, cible: &str, issue: Result<usize, String>) {
    attentes.retain(|a| a.cible != cible);
    let mut etat = verrouiller(&ETAT);
    etat.echecs.retain(|(c, _)| c != cible);
    match issue {
        Ok(changes) => {
            etat.derniere_reussite = Some(maintenant_ms());
            if changes > 0 {
                A_SAUVER.store(true, Ordering::SeqCst);
            }
        }
        Err(motif) => {
            crate::diag!("[agenda] échange avec {cible} : {motif}");
            let echecs = attentes.iter().find(|a| a.cible == cible).map_or(0, |a| a.echecs) + 1;
            let attente = (30u64 << echecs.min(5)).min(ATTENTE_MAX_S);
            attentes.push(Attente { cible: cible.to_string(), echecs, jusqu_a: Instant::now() + Duration::from_secs(attente) });
            etat.echecs.push((cible.to_string(), motif));
        }
    }
}

/// Un échange complet avec `cible` (`hôte:port`). Rend le nombre d'objets changés ICI.
/// ⛔ Aucun verrou tenu pendant l'envoi.
pub fn echanger_avec(magasin: &Mutex<Magasin>, reglages: &Mutex<Reglages>, cible: &str, jeton: &str, moi: Option<&str>) -> Result<usize, String> {
    let client = meteo::Client::ouvrir("agenda")?;
    let url = format!("http://{cible}/v1/echanger");
    let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: application/json".to_string()];

    let (mut corps, envoyes) = {
        let m = verrouiller(magasin);
        (echange::requete(&m), m.objets_a_pousser().into_iter().take(echange::OBJETS_MAX).collect::<Vec<Objet>>())
    };
    annoncer_ce_pc(&mut corps, reglages, moi);
    let reponse = poster(&client, &url, &entetes, &corps)?;

    let appliquee = {
        let mut m = verrouiller(magasin);
        echange::appliquer_la_reponse(&mut m, &envoyes, &reponse).map_err(|c| format!("réponse mal formée ({c})"))?
    };
    apprendre_les_pairs(reglages, &reponse, moi);
    if !envoyes.is_empty() {
        A_SAUVER.store(true, Ordering::SeqCst); // `a_pousser` a changé : à écrire
    }
    if appliquee.voulus.is_empty() {
        return Ok(appliquee.changes);
    }
    let (second, envoyes) = {
        let m = verrouiller(magasin);
        let second = echange::requete_des_voulus(&m, &appliquee.voulus);
        let envoyes: Vec<Objet> = appliquee.voulus.iter().filter_map(|id| m.objets.get(id).cloned()).collect();
        (second, envoyes)
    };
    poster(&client, &url, &entetes, &second)?;
    echange::confirmer_l_envoi(&mut verrouiller(magasin), &envoyes);
    A_SAUVER.store(true, Ordering::SeqCst);
    Ok(appliquee.changes)
}

pub(crate) fn poster(client: &meteo::Client, url: &str, entetes: &[String], corps: &Value) -> Result<Value, String> {
    let (statut, octets) = client.envoyer("POST", url, entetes, corps.to_string().as_bytes())?;
    match statut {
        200 => {}
        401 => return Err("jeton refusé (le groupe a changé ?)".into()),
        autre => return Err(format!("l'hôte a répondu {autre}")),
    }
    if octets.len() > http::CORPS_MAX {
        return Err("réponse trop grosse".into());
    }
    serde_json::from_slice(&octets).map_err(|e| format!("réponse illisible : {e}"))
}

/// Ajoute au corps ce qu'il faut pour que l'autre PC nous retrouve : notre port (il connaît déjà
/// notre adresse par la connexion) et les PC que nous connaissons.
fn annoncer_ce_pc(corps: &mut Value, reglages: &Mutex<Reglages>, moi: Option<&str>) {
    let r = verrouiller(reglages);
    if r.ecoute && moi.is_some() {
        corps["port"] = json!(r.port);
    }
    corps["pairs"] = json!(connus(&r, moi));
}

/// Les PC qu'on peut donner aux autres : ceux appris, ceux des cibles au bon format, et soi-même.
fn connus(r: &Reglages, moi: Option<&str>) -> Vec<String> {
    let mut liste: Vec<String> = r.pairs.clone();
    for c in &r.cibles {
        if crate::win32::agenda_reglages::pair_valide(c).is_some() && !liste.contains(c) {
            liste.push(c.clone());
        }
    }
    if let Some(moi) = moi.filter(|_| r.ecoute) {
        liste.push(moi.to_string());
    }
    liste.truncate(crate::win32::agenda_reglages::PAIRS_MAX);
    liste
}

fn apprendre_les_pairs(reglages: &Mutex<Reglages>, message: &Value, moi: Option<&str>) {
    let Some(liste) = message.get("pairs").and_then(Value::as_array) else { return };
    let mut r = verrouiller(reglages);
    let mut neuf = false;
    for p in liste.iter().filter_map(Value::as_str) {
        neuf |= r.apprendre(p, moi);
    }
    if neuf {
        let copie = r.clone();
        drop(r);
        ecrire_les_reglages(&copie);
    }
}

// ───────────────────────────── l'écouteur ─────────────────────────────

fn boucle_ecouteur() {
    let mut ecouteur: Option<(TcpListener, Ipv4Addr, u16)> = None;
    loop {
        let r = verrouiller(&REGLAGES).clone();
        let veut = r.ecoute && jeton_valide(&r.jeton);
        let ip = if veut { mon_ip() } else { None };
        // Fermer ce qui ne correspond plus (réglage coupé, port ou adresse changés).
        if ecouteur.as_ref().is_some_and(|(_, i, p)| !veut || Some(*i) != ip || *p != r.port) {
            ecouteur = None;
        }
        if ecouteur.is_none() {
            let etat = match (veut, ip) {
                (false, _) => "inactive",
                (true, None) => "tailscale_absent",
                (true, Some(ip)) => match TcpListener::bind(SocketAddr::from((ip, r.port))) {
                    Ok(l) if l.set_nonblocking(true).is_ok() => {
                        ecouteur = Some((l, ip, r.port));
                        "active"
                    }
                    _ => "port_occupe",
                },
            };
            verrouiller(&ETAT).ecoute = etat;
            A_AFFICHER.store(true, Ordering::SeqCst);
        }
        let Some((l, _, _)) = &ecouteur else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        match l.accept() {
            Ok((flux, d_ou)) => {
                if CONNEXIONS.fetch_add(1, Ordering::SeqCst) >= CONNEXIONS_MAX {
                    CONNEXIONS.fetch_sub(1, Ordering::SeqCst);
                    continue; // trop de monde : on lâche la connexion
                }
                let moi = mon_adresse(&r);
                std::thread::spawn(move || {
                    let _ = std::panic::catch_unwind(|| traiter_une_connexion(flux, d_ou, &cef_agenda::MAGASIN, &REGLAGES, moi.as_deref()));
                    CONNEXIONS.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

/// Une connexion entrante, de bout en bout. `d_ou` : l'adresse de l'autre PC.
pub fn traiter_une_connexion(mut flux: TcpStream, d_ou: SocketAddr, magasin: &Mutex<Magasin>, reglages: &Mutex<Reglages>, moi: Option<&str>) {
    let _ = flux.set_nonblocking(false);
    let _ = flux.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = flux.set_write_timeout(Some(Duration::from_secs(5)));
    let (code, corps) = match http::lire_requete(&mut flux) {
        Err(code) => (code, json!({ "erreur": code })),
        Ok(requete) => repondre(&requete, d_ou, magasin, reglages, moi),
    };
    let _ = http::ecrire_reponse(&mut flux, code, &corps.to_string());
}

/// Le cœur, sans réseau : la requête → (code, réponse). Le jeton est vérifié EN PREMIER.
pub fn repondre(requete: &http::Requete, d_ou: SocketAddr, magasin: &Mutex<Magasin>, reglages: &Mutex<Reglages>, moi: Option<&str>) -> (u16, Value) {
    let jeton = verrouiller(reglages).jeton.clone();
    if !jeton_valide(&jeton) || !http::jetons_egaux(&requete.autorisation, &format!("Bearer {jeton}")) {
        return (401, json!({ "erreur": "jeton" }));
    }
    if requete.methode != "POST" || requete.chemin != "/v1/echanger" {
        return (404, json!({ "erreur": "chemin" }));
    }
    let Ok(message) = serde_json::from_slice::<Value>(&requete.corps) else { return (400, json!({ "erreur": "json" })) };
    let (mut reponse, changes) = {
        let mut m = verrouiller(magasin);
        match echange::traiter(&mut m, &message) {
            Ok(sortie) => sortie,
            Err(champ) => return (400, json!({ "erreur": champ })),
        }
    };
    if changes > 0 {
        A_SAUVER.store(true, Ordering::SeqCst);
    }
    verrouiller(&ETAT).dernier_contact_entrant = Some(maintenant_ms());
    A_AFFICHER.store(true, Ordering::SeqCst);
    // L'autre PC se donne par son port ; son adresse est celle de la connexion.
    if let (IpAddr::V4(ip), Some(port)) = (d_ou.ip(), message.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok())) {
        let mut r = verrouiller(reglages);
        if r.apprendre(&format!("{ip}:{port}"), moi) {
            let copie = r.clone();
            drop(r);
            ecrire_les_reglages(&copie);
        }
    }
    apprendre_les_pairs(reglages, &message, moi);
    reponse["pairs"] = json!(connus(&verrouiller(reglages), moi));
    (200, reponse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::agenda_partage::Genre;
    use std::net::{Ipv4Addr, SocketAddrV4};

    const JETON: &str = "0123456789abcdef0123456789abcdef";

    fn id(n: u32) -> String {
        format!("{n:032x}")
    }

    fn memo(n: u32, modifie: i64, texte: &str) -> Objet {
        Objet { id: id(n), genre: Genre::Memo, calendrier: String::new(), donnees: json!({ "texte": texte }), modifie, supprime: false, auteur: "t".into() }
    }

    fn reglages(ecoute: bool) -> Mutex<Reglages> {
        Mutex::new(Reglages { jeton: JETON.into(), ecoute, ..Reglages::default() })
    }

    fn requete(autorisation: &str, chemin: &str, corps: &Value) -> http::Requete {
        http::Requete { methode: "POST".into(), chemin: chemin.into(), autorisation: autorisation.into(), corps: corps.to_string().into_bytes() }
    }

    fn de(ip: [u8; 4]) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(ip), 50000))
    }

    #[test]
    fn sans_le_bon_jeton_rien_n_est_lu_ni_modifie() {
        let magasin = Mutex::new(Magasin::default());
        let corps = json!({ "objets": [memo(1, 5, "x").en_json()] });
        for mauvais in ["", "Bearer", "Bearer autre", &format!("Bearer {JETON}x"), JETON] {
            let (code, _) = repondre(&requete(mauvais, "/v1/echanger", &corps), de([100, 64, 0, 2]), &magasin, &reglages(true), None);
            assert_eq!(code, 401, "{mauvais}");
        }
        assert!(magasin.lock().unwrap().objets.is_empty());
        // Un PC sans groupe (jeton vide) refuse TOUT, y compris un jeton vide.
        let sans_groupe = Mutex::new(Reglages::default());
        assert_eq!(repondre(&requete("Bearer ", "/v1/echanger", &corps), de([100, 64, 0, 2]), &magasin, &sans_groupe, None).0, 401);
    }

    #[test]
    fn un_chemin_ou_un_corps_faux_est_refuse_sans_rien_changer() {
        let magasin = Mutex::new(Magasin::default());
        let bon = format!("Bearer {JETON}");
        assert_eq!(repondre(&requete(&bon, "/autre", &json!({})), de([100, 64, 0, 2]), &magasin, &reglages(true), None).0, 404);
        assert_eq!(repondre(&requete(&bon, "/v1/echanger", &json!({ "objets": "non" })), de([100, 64, 0, 2]), &magasin, &reglages(true), None).0, 400);
        let mut brut = requete(&bon, "/v1/echanger", &json!({}));
        brut.corps = b"pas du json".to_vec();
        assert_eq!(repondre(&brut, de([100, 64, 0, 2]), &magasin, &reglages(true), None).0, 400);
        assert!(magasin.lock().unwrap().objets.is_empty());
    }

    #[test]
    fn un_echange_recu_fusionne_repond_et_apprend_l_expediteur() {
        let magasin = Mutex::new(Magasin::default());
        magasin.lock().unwrap().poser(memo(2, 9, "chez moi"));
        let r = reglages(true);
        let corps = json!({ "objets": [memo(1, 5, "chez lui").en_json()], "resume": {}, "port": 8766 });
        let (code, reponse) = repondre(&requete(&format!("Bearer {JETON}"), "/v1/echanger", &corps), de([100, 64, 0, 7]), &magasin, &r, Some("100.64.0.1:8766"));
        assert_eq!(code, 200);
        assert_eq!(magasin.lock().unwrap().objets.len(), 2);
        assert_eq!(reponse["objets"].as_array().unwrap().len(), 2, "l'hôte envoie tout ce que le client n'a pas dans son résumé");
        assert_eq!(r.lock().unwrap().pairs, vec!["100.64.0.7:8766".to_string()]);
        assert!(reponse["pairs"].as_array().unwrap().iter().any(|p| p == "100.64.0.1:8766"), "l'hôte se donne lui-même");
    }

    #[test]
    fn une_adresse_hors_tailscale_n_est_pas_apprise() {
        let magasin = Mutex::new(Magasin::default());
        let r = reglages(true);
        let corps = json!({ "objets": [], "port": 8766, "pairs": ["8.8.8.8:8766", "192.168.1.9:8766", "100.64.0.9:8766"] });
        repondre(&requete(&format!("Bearer {JETON}"), "/v1/echanger", &corps), de([192, 168, 1, 40]), &magasin, &r, None);
        assert_eq!(r.lock().unwrap().pairs, vec!["100.64.0.9:8766".to_string()]);
    }

    #[test]
    fn les_reglages_font_l_aller_retour_sans_jeton_en_clair() {
        let r = Reglages { jeton: JETON.into(), cibles: vec!["agenda.ts.net:8765".into()], pairs: vec!["100.64.0.2:8766".into()], ecoute: true, port: 9000 };
        let chiffre = |c: &str| Some(format!("chiffre:{}", c.chars().rev().collect::<String>()));
        let clair = |c: &str| c.strip_prefix("chiffre:").map(|s| s.chars().rev().collect::<String>());
        let v = en_json(&r, &chiffre).unwrap();
        assert!(!v.to_string().contains(JETON), "le jeton ne doit pas être écrit en clair");
        assert_eq!(depuis_json(&v, &clair), r);
        // Un jeton indéchiffrable (autre session Windows) : pas de groupe, pas d'écoute.
        let perdu = depuis_json(&v, &|_| None);
        assert!(perdu.jeton.is_empty() && !perdu.ecoute);
        // Des cibles et des pairs falsifiés dans le fichier sont écartés.
        let mut v2 = v.clone();
        v2["cibles"] = json!(["http://evil/", "x.ts.net:8765"]);
        v2["pairs"] = json!(["8.8.8.8:8766"]);
        let lu = depuis_json(&v2, &clair);
        assert_eq!((lu.cibles, lu.pairs), (vec!["x.ts.net:8765".to_string()], vec![]));
    }

    #[test]
    fn deux_pc_s_echangent_pour_de_vrai_sur_la_boucle_locale() {
        // Le vrai chemin : client WinHTTP → socket → `agenda_http` → `repondre`.
        let hote = Mutex::new(Magasin::default());
        hote.lock().unwrap().poser(memo(2, 20, "de l'hôte"));
        let r_hote: &'static Mutex<Reglages> = Box::leak(Box::new(reglages(true)));
        let hote: &'static Mutex<Magasin> = Box::leak(Box::new(hote));
        let ecouteur = TcpListener::bind("127.0.0.1:0").unwrap();
        let adresse = ecouteur.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..2 {
                let (flux, d_ou) = ecouteur.accept().unwrap();
                traiter_une_connexion(flux, d_ou, hote, r_hote, None);
            }
        });

        let client = Mutex::new(Magasin::default());
        client.lock().unwrap().poser(memo(1, 10, "du client"));
        let r_client = reglages(false);
        let changes = echanger_avec(&client, &r_client, &adresse.to_string(), JETON, None).unwrap();
        assert_eq!(changes, 1);
        assert_eq!(client.lock().unwrap().objets.len(), 2);
        assert_eq!(hote.lock().unwrap().objets.len(), 2, "l'hôte a reçu l'objet du client (second POST compris)");
        assert!(client.lock().unwrap().a_pousser.is_empty());
    }

    #[test]
    fn un_mauvais_jeton_est_signale_clairement() {
        let r_hote: &'static Mutex<Reglages> = Box::leak(Box::new(reglages(true)));
        let hote: &'static Mutex<Magasin> = Box::leak(Box::new(Mutex::new(Magasin::default())));
        let ecouteur = TcpListener::bind("127.0.0.1:0").unwrap();
        let adresse = ecouteur.local_addr().unwrap();
        std::thread::spawn(move || {
            let (flux, d_ou) = ecouteur.accept().unwrap();
            traiter_une_connexion(flux, d_ou, hote, r_hote, None);
        });
        let client = Mutex::new(Magasin::default());
        let erreur = echanger_avec(&client, &reglages(false), &adresse.to_string(), "un-autre-jeton-0123456789abcdef", None).unwrap_err();
        assert!(erreur.contains("jeton refusé"), "{erreur}");
    }
}
