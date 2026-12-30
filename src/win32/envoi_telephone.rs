//! **ENVOYER UN FICHIER DE L'ÉTAGÈRE AU TÉLÉPHONE** : un QR code, un téléchargement par Tailscale.
//!
//! ⛔ Le serveur n'écoute QUE sur l'adresse Tailscale (jamais `0.0.0.0` : un réseau local ou public ne le
//! voit pas), ne sert QU'UN fichier, choisi ici (rien dans l'adresse demandée ne désigne un chemin), sous un
//! jeton aléatoire de 32 caractères (court : le QR code doit rester lisible), et s'éteint seul au bout de [`DUREE`]. En clair sur HTTP : c'est le tunnel
//! Tailscale (WireGuard) qui chiffre.

use std::fs::File;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::win32::{agenda_http, agenda_partage, agenda_sync, qr};

/// Au-delà, plus rien de neuf n'est accepté. Un envoi commencé continue, dans la limite d'[`ENVOI_MAX`].
pub const DUREE: Duration = Duration::from_secs(600);
/// Tout est coupé à ce terme, envois compris.
const ENVOI_MAX: Duration = Duration::from_secs(3600);
const CONNEXIONS_MAX: usize = 12;
/// Un appareil qui ne connaît pas le jeton ne doit pas pouvoir prendre toutes les places.
const PAR_APPAREIL: usize = 3;
const ENTETES_MAX: usize = 8 * 1024;
const SANS_TAILSCALE: &str = "Tailscale n'est pas connecté : l'envoi au téléphone passe par lui";
const ILLISIBLE: &str = "Ce fichier ne peut pas être envoyé";

pub struct Partage {
    pub chemin: PathBuf,
    pub nom: String,
    /// L'adresse à ouvrir sur le téléphone, et son QR code.
    pub url: String,
    pub svg: String,
    jeton: String,
    fin: Instant,
    limite: Instant,
    arret: AtomicBool,
    envois: AtomicU32,
    /// Les envois en train de partir.
    envoyes: AtomicUsize,
    /// Ouvert UNE fois, au partage : remplacer le fichier ensuite ne change pas ce qui part.
    fichier: File,
}

/// Les connexions ouvertes, par appareil.
#[derive(Default)]
struct Places(Vec<IpAddr>);

impl Places {
    fn prendre(&mut self, qui: IpAddr) -> bool {
        let libre = self.0.len() < CONNEXIONS_MAX && self.0.iter().filter(|a| **a == qui).count() < PAR_APPAREIL;
        if libre {
            self.0.push(qui);
        }
        libre
    }

    fn rendre(&mut self, qui: IpAddr) {
        if let Some(i) = self.0.iter().position(|a| *a == qui) {
            self.0.swap_remove(i);
        }
    }
}

impl Partage {
    pub fn envois(&self) -> u32 {
        self.envois.load(Ordering::Relaxed)
    }

    /// Les minutes entamées qui restent ; 0 : le partage est fini.
    pub fn minutes(&self) -> u64 {
        if self.arret.load(Ordering::Relaxed) {
            return 0;
        }
        self.fin.saturating_duration_since(Instant::now()).as_millis().div_ceil(60_000) as u64
    }

    fn fini(&self) -> bool {
        self.arret.load(Ordering::Relaxed) || Instant::now() >= self.fin
    }

    fn coupe(&self) -> bool {
        self.arret.load(Ordering::Relaxed) || Instant::now() >= self.limite
    }

    /// À montrer (avec « Arrêter ») : ouvert, ou un envoi court encore.
    fn visible(&self) -> bool {
        !self.fini() || (!self.coupe() && self.envoyes.load(Ordering::SeqCst) > 0)
    }
}

static ACTIF: Mutex<Option<Arc<Partage>>> = Mutex::new(None);

fn actif_mut() -> std::sync::MutexGuard<'static, Option<Arc<Partage>>> {
    ACTIF.lock().unwrap_or_else(|e| e.into_inner())
}

/// Le partage en cours : ouvert, ou expiré avec un envoi qui continue.
pub fn actif() -> Option<Arc<Partage>> {
    actif_mut().clone().filter(|p| p.visible())
}

/// Coupe le partage, envois en cours compris.
pub fn arreter() {
    if let Some(p) = actif_mut().take() {
        p.arret.store(true, Ordering::Relaxed);
    }
}

/// Partage `chemin` (un seul fichier à la fois : le précédent est coupé).
pub fn demarrer(chemin: &Path) -> Result<(), String> {
    arreter();
    let ip = agenda_sync::mon_ip().ok_or(SANS_TAILSCALE)?;
    let partage = lancer(ip, chemin, DUREE)?;
    *actif_mut() = Some(partage);
    Ok(())
}

fn lancer(ip: Ipv4Addr, chemin: &Path, duree: Duration) -> Result<Arc<Partage>, String> {
    let fichier = File::open(chemin)
        .ok()
        .filter(|f| f.metadata().is_ok_and(|m| m.is_file()))
        .ok_or(ILLISIBLE)?;
    let ecoute = TcpListener::bind(SocketAddr::from((ip, 0)))
        .and_then(|l| l.set_nonblocking(true).map(|()| l))
        .map_err(|e| {
            crate::diag!("[envoi] écoute sur {ip} : {e}");
            SANS_TAILSCALE.to_string()
        })?;
    let port = ecoute.local_addr().map_err(|_| SANS_TAILSCALE.to_string())?.port();
    let jeton = agenda_partage::nouvel_id();
    if !jeton_tire(&jeton) {
        return Err(ILLISIBLE.to_string());
    }
    let url = format!("http://{ip}:{port}/{jeton}");
    let partage = Arc::new(Partage {
        chemin: chemin.to_path_buf(),
        nom: chemin.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        svg: qr::svg(&url)?,
        url,
        jeton,
        fin: Instant::now() + duree,
        limite: Instant::now() + duree.max(ENVOI_MAX),
        arret: AtomicBool::new(false),
        envois: AtomicU32::new(0),
        envoyes: AtomicUsize::new(0),
        fichier,
    });
    let servi = partage.clone();
    std::thread::Builder::new()
        .name("envoi-telephone".into())
        .spawn(move || ecouter(ecoute, servi))
        .map_err(|_| ILLISIBLE.to_string())?;
    Ok(partage)
}

/// Un GUID manqué donne des zéros : un jeton que n'importe qui devine.
fn jeton_tire(jeton: &str) -> bool {
    jeton.bytes().any(|c| c != b'0')
}

fn ecouter(ecoute: TcpListener, partage: Arc<Partage>) {
    let places = Arc::new(Mutex::new(Places::default()));
    let verrou = |p: &Mutex<Places>, f: &dyn Fn(&mut Places) -> bool| f(&mut p.lock().unwrap_or_else(|e| e.into_inner()));
    while !partage.fini() {
        match ecoute.accept() {
            Ok((flux, d_ou)) => {
                let qui = d_ou.ip();
                if !verrou(&places, &|p| p.prendre(qui)) {
                    continue;
                }
                let (servi, a_rendre) = (partage.clone(), places.clone());
                // `Builder` : un fil refusé par le système ne doit pas faire tomber NeuraDesk.
                let fil = std::thread::Builder::new().spawn(move || {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| repondre(flux, &servi)));
                    a_rendre.lock().unwrap_or_else(|e| e.into_inner()).rendre(qui);
                });
                if fil.is_err() {
                    places.lock().unwrap_or_else(|e| e.into_inner()).rendre(qui);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

/// La méthode et le chemin de la requête. Les en-têtes sont lus (bornés en taille et en temps) et ignorés.
fn lire_la_demande(flux: &mut TcpStream) -> Option<(String, String)> {
    let debut = Instant::now();
    let mut tampon = Vec::new();
    let mut bloc = [0; 1024];
    while !tampon.windows(4).any(|w| w == b"\r\n\r\n") {
        let lus = flux.read(&mut bloc).ok().filter(|n| *n > 0)?;
        tampon.extend_from_slice(&bloc[..lus]);
        if tampon.len() > ENTETES_MAX || debut.elapsed() > Duration::from_secs(5) {
            return None;
        }
    }
    let texte = String::from_utf8_lossy(&tampon);
    let mut mots = texte.lines().next()?.split(' ');
    Some((mots.next()?.to_string(), mots.next()?.to_string()))
}

/// `Content-Disposition` : un nom en ASCII pour les vieux lecteurs, le vrai nom encodé (RFC 5987). Aucun
/// caractère du nom ne peut ajouter une ligne d'en-tête.
fn disposition(nom: &str) -> String {
    let simple: String =
        nom.chars().map(|c| if (c.is_ascii_graphic() || c == ' ') && c != '"' && c != '\\' { c } else { '_' }).collect();
    let code: String = nom
        .bytes()
        .map(|o| if o.is_ascii_alphanumeric() || b"-._".contains(&o) { char::from(o).to_string() } else { format!("%{o:02X}") })
        .collect();
    format!("attachment; filename=\"{simple}\"; filename*=UTF-8''{code}")
}

fn refuser(flux: &mut TcpStream, code: &str) {
    let _ = write!(flux, "HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

fn repondre(mut flux: TcpStream, partage: &Partage) {
    let _ = flux.set_nonblocking(false);
    let _ = flux.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = flux.set_write_timeout(Some(Duration::from_secs(30)));
    let Some((methode, chemin)) = lire_la_demande(&mut flux) else { return };
    if !agenda_http::jetons_egaux(&chemin, &format!("/{}", partage.jeton)) || partage.fini() {
        return refuser(&mut flux, "404 Not Found");
    }
    if methode != "GET" && methode != "HEAD" {
        return refuser(&mut flux, "405 Method Not Allowed");
    }
    let Ok(taille) = partage.fichier.metadata().map(|m| m.len()) else {
        return refuser(&mut flux, "410 Gone");
    };
    let entetes = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {taille}\r\nContent-Disposition: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        disposition(&partage.nom)
    );
    if flux.write_all(entetes.as_bytes()).is_err() || methode == "HEAD" {
        return;
    }
    partage.envoyes.fetch_add(1, Ordering::SeqCst);
    if envoyer(&mut flux, partage, taille) {
        partage.envois.fetch_add(1, Ordering::Relaxed);
    }
    partage.envoyes.fetch_sub(1, Ordering::SeqCst);
}

/// Par morceaux : un gros fichier n'entre pas en mémoire, et « Arrêter » coupe en cours de route. Chaque
/// envoi lit à sa propre position. Vrai si tout est parti.
fn envoyer(flux: &mut TcpStream, partage: &Partage, taille: u64) -> bool {
    let mut bloc = vec![0; 64 * 1024];
    let mut position = 0;
    while position < taille && !partage.coupe() {
        let voulu = bloc.len().min(usize::try_from(taille - position).unwrap_or(usize::MAX));
        let Some(lus) = partage.fichier.seek_read(&mut bloc[..voulu], position).ok().filter(|n| *n > 0) else { return false };
        if flux.write_all(&bloc[..lus]).is_err() {
            return false;
        }
        position += lus as u64;
    }
    position == taille
}

#[cfg(test)]
#[path = "envoi_telephone_tests.rs"]
mod tests;
