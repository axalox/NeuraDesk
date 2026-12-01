//! **LE PETIT SERVEUR HTTP DE L'AGENDA** — juste de quoi lire UNE requête `POST` et y répondre,
//! pour qu'un PC puisse recevoir un échange d'un autre PC (voir `agenda_sync`). Pur : travaille sur
//! des `Read`/`Write`, donc testé sans réseau.
//!
//! ⛔ Écrit pour ne RIEN faire de plus : pas de `chunked` (refusé), pas de connexion persistante
//! (`Connection: close`), des plafonds partout (en-têtes, corps, durée). Ce qui arrive ici vient
//! d'un réseau, même privé : jamais cru sur parole.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// Le plus gros bloc d'en-têtes accepté.
const ENTETES_MAX: usize = 16 * 1024;
/// Le plus gros corps accepté (l'agenda d'une famille tient très largement).
pub const CORPS_MAX: usize = 8 * 1024 * 1024;
/// Une requête qui met plus de temps à arriver est abandonnée (lenteur volontaire comprise).
pub const DUREE_MAX: Duration = Duration::from_secs(20);

/// Ce que la requête dit, une fois lue.
#[derive(Debug, PartialEq, Eq)]
pub struct Requete {
    pub methode: String,
    pub chemin: String,
    /// La valeur de l'en-tête `Authorization`, sinon vide.
    pub autorisation: String,
    pub corps: Vec<u8>,
}

/// `Err(code)` : le code HTTP à répondre (400, 411, 413…).
pub fn lire_requete(flux: &mut impl Read) -> Result<Requete, u16> {
    let debut = Instant::now();
    let mut tampon: Vec<u8> = Vec::new();
    let fin_des_entetes = loop {
        if let Some(pos) = trouver(&tampon, b"\r\n\r\n") {
            break pos;
        }
        if tampon.len() > ENTETES_MAX || debut.elapsed() > DUREE_MAX {
            return Err(431);
        }
        let mut bloc = [0u8; 2048];
        match flux.read(&mut bloc) {
            Ok(0) | Err(_) => return Err(400),
            Ok(n) => tampon.extend_from_slice(&bloc[..n]),
        }
    };
    let entetes = std::str::from_utf8(&tampon[..fin_des_entetes]).map_err(|_| 400u16)?;
    let mut lignes = entetes.split("\r\n");
    let mut premiere = lignes.next().unwrap_or("").split(' ');
    let (methode, chemin, version) = (premiere.next().unwrap_or(""), premiere.next().unwrap_or(""), premiere.next().unwrap_or(""));
    if methode.is_empty() || !chemin.starts_with('/') || !version.starts_with("HTTP/1.") {
        return Err(400);
    }
    let (mut longueur, mut autorisation) = (None, String::new());
    for ligne in lignes {
        let Some((nom, valeur)) = ligne.split_once(':') else { return Err(400) };
        let valeur = valeur.trim();
        match nom.trim().to_ascii_lowercase().as_str() {
            "content-length" => longueur = Some(valeur.parse::<usize>().map_err(|_| 400u16)?),
            "transfer-encoding" => return Err(400),
            "authorization" => autorisation = valeur.chars().take(300).collect(),
            _ => {}
        }
    }
    let longueur = match (methode, longueur) {
        ("POST", None) => return Err(411),
        (_, l) => l.unwrap_or(0),
    };
    if longueur > CORPS_MAX {
        return Err(413);
    }
    let mut corps: Vec<u8> = tampon[fin_des_entetes + 4..].to_vec();
    if corps.len() > longueur {
        corps.truncate(longueur);
    }
    while corps.len() < longueur {
        if debut.elapsed() > DUREE_MAX {
            return Err(408);
        }
        let mut bloc = vec![0u8; (longueur - corps.len()).min(64 * 1024)];
        match flux.read(&mut bloc) {
            Ok(0) | Err(_) => return Err(400),
            Ok(n) => corps.extend_from_slice(&bloc[..n]),
        }
    }
    Ok(Requete { methode: methode.to_string(), chemin: chemin.to_string(), autorisation, corps })
}

fn trouver(dans: &[u8], motif: &[u8]) -> Option<usize> {
    dans.windows(motif.len()).position(|f| f == motif)
}

/// Écrit une réponse JSON puis ferme (l'appelant lâche le flux).
pub fn ecrire_reponse(flux: &mut impl Write, code: u16, corps: &str) -> std::io::Result<()> {
    let raison = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Error",
    };
    write!(flux, "HTTP/1.1 {code} {raison}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corps.len())?;
    flux.write_all(corps.as_bytes())?;
    flux.flush()
}

/// Comparaison de deux jetons sans s'arrêter au premier octet différent (la durée ne dit pas
/// combien d'octets étaient justes).
pub fn jetons_egaux(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn lire(texte: &str) -> Result<Requete, u16> {
        lire_requete(&mut Cursor::new(texte.as_bytes().to_vec()))
    }

    #[test]
    fn un_post_complet_est_lu() {
        let r = lire("POST /v1/echanger HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer abc\r\nContent-Length: 4\r\n\r\n{\"a\"").unwrap();
        assert_eq!((r.methode.as_str(), r.chemin.as_str(), r.autorisation.as_str(), r.corps.as_slice()), ("POST", "/v1/echanger", "Bearer abc", b"{\"a\"".as_slice()));
    }

    #[test]
    fn les_en_tetes_se_lisent_sans_egard_a_la_casse() {
        let r = lire("POST / HTTP/1.1\r\nCONTENT-length: 2\r\nauthorization: Bearer z\r\n\r\nhi").unwrap();
        assert_eq!((r.autorisation.as_str(), r.corps.as_slice()), ("Bearer z", b"hi".as_slice()));
    }

    #[test]
    fn le_chunked_et_les_requetes_bancales_sont_refuses() {
        assert_eq!(lire("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"), Err(400));
        assert_eq!(lire("POST / HTTP/1.1\r\nHost: x\r\n\r\n"), Err(411));
        assert_eq!(lire("POST / HTTP/1.1\r\nContent-Length: abc\r\n\r\n"), Err(400));
        assert_eq!(lire("GET HTTP/1.1\r\n\r\n"), Err(400));
        assert_eq!(lire("POST rien HTTP/1.1\r\nContent-Length: 0\r\n\r\n"), Err(400));
        assert_eq!(lire("POST / HTTP/1.1\r\nmauvaise ligne\r\n\r\n"), Err(400));
        assert_eq!(lire("POST / HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n"), Err(413));
    }

    #[test]
    fn un_corps_trop_court_ou_des_en_tetes_sans_fin_sont_refuses() {
        assert_eq!(lire("POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc"), Err(400));
        assert_eq!(lire("POST / HTTP/1.1\r\nHost: x"), Err(400));
        let enorme = format!("POST / HTTP/1.1\r\nX: {}", "a".repeat(ENTETES_MAX + 10));
        assert_eq!(lire(&enorme), Err(431));
    }

    #[test]
    fn la_reponse_est_bien_formee() {
        let mut sortie = Vec::new();
        ecrire_reponse(&mut sortie, 200, "{\"ok\":true}").unwrap();
        let texte = String::from_utf8(sortie).unwrap();
        assert!(texte.starts_with("HTTP/1.1 200 OK\r\n") && texte.contains("Content-Length: 11\r\n") && texte.ends_with("\r\n\r\n{\"ok\":true}"));
    }

    #[test]
    fn les_jetons_se_comparent_en_entier() {
        assert!(jetons_egaux("Bearer abc", "Bearer abc"));
        assert!(!jetons_egaux("Bearer abc", "Bearer abd"));
        assert!(!jetons_egaux("Bearer abc", "Bearer ab"));
        assert!(!jetons_egaux("", "x"));
    }
}
