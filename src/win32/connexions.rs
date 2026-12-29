//! **LES PORTS ET CONNEXIONS PAR PROCESSUS**, en LECTURE SEULE (voir `win32::cef_taches`, la vue
//! « Ports ») : `GetExtendedTcpTable` et `GetExtendedUdpTable`, IPv4 et IPv6, avec le PID
//! propriétaire. Sans droits administrateur. Adresses et ports arrivent en ordre RÉSEAU.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID, MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Clone, Debug, PartialEq)]
pub struct Connexion {
    /// `"TCP"` ou `"UDP"` — la version d'IP se lit sur l'adresse.
    pub protocole: &'static str,
    pub local: IpAddr,
    pub port: u16,
    /// Seulement pour une connexion TCP qui a un correspondant.
    pub distant: Option<(IpAddr, u16)>,
    /// Vide en UDP (sans état).
    pub etat: &'static str,
    pub pid: u32,
}

/// PURE : le port d'un champ `dwLocalPort` — les deux octets de poids faible, en ordre réseau.
pub fn port(brut: u32) -> u16 {
    u16::from_be(brut as u16)
}

/// PURE : une adresse IPv4 telle que la table la donne (octets déjà en ordre réseau en mémoire).
pub fn ipv4(brut: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(brut.to_ne_bytes()))
}

/// PURE : les états de `MIB_TCP_STATE`, dans les mots du Gestionnaire des tâches et de `netstat`.
pub fn nom_etat(etat: u32) -> &'static str {
    match etat {
        1 => "Fermée",
        2 => "En écoute",
        3 => "SYN envoyé",
        4 => "SYN reçu",
        5 => "Établie",
        6 => "FIN_WAIT_1",
        7 => "FIN_WAIT_2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "Suppression",
        _ => "Inconnu",
    }
}

fn tcp(local: IpAddr, port_local: u32, distant: IpAddr, port_distant: u32, etat: u32, pid: u32) -> Connexion {
    // En écoute, le correspondant n'a pas de sens (zéros, ou des restes).
    let distant = (etat != 2 && !distant.is_unspecified()).then(|| (distant, port(port_distant)));
    Connexion { protocole: "TCP", local, port: port(port_local), distant, etat: nom_etat(etat), pid }
}

fn udp(local: IpAddr, port_local: u32, pid: u32) -> Connexion {
    Connexion { protocole: "UDP", local, port: port(port_local), distant: None, etat: "", pid }
}

/// Appelle `lire` avec un tampon aligné, agrandi tant que Windows le trouve trop petit (la table
/// grossit entre deux appels).
fn table(lire: impl Fn(Option<*mut core::ffi::c_void>, &mut u32) -> u32) -> Vec<u32> {
    let mut taille = 0u32;
    lire(None, &mut taille);
    for _ in 0..5 {
        let mut tampon = vec![0u32; (taille as usize).div_ceil(4) + 64];
        let mut octets = (tampon.len() * 4) as u32;
        let code = lire(Some(tampon.as_mut_ptr().cast()), &mut octets);
        if code == NO_ERROR.0 {
            return tampon;
        }
        if code != ERROR_INSUFFICIENT_BUFFER.0 {
            break;
        }
        taille = octets;
    }
    Vec::new()
}

/// Les lignes d'une table `{ dwNumEntries; table[] }` dont les lignes commencent à `decalage`.
/// `T` est une des lignes `MIB_*ROW_OWNER_PID` : que des entiers, alignés sur 4 octets au plus.
fn lignes<T: Copy>(tampon: &[u32], decalage: usize) -> Vec<T> {
    let Some(&annonce) = tampon.first() else { return Vec::new() };
    let tient = (tampon.len() * 4).saturating_sub(decalage) / std::mem::size_of::<T>();
    let base = tampon.as_ptr().cast::<u8>();
    (0..(annonce as usize).min(tient))
        // SAFETY : la ligne `i` tient dans le tampon (borne ci-dessus) ; lecture sans supposer l'alignement.
        .map(|i| unsafe { std::ptr::read_unaligned(base.add(decalage + i * std::mem::size_of::<T>()).cast::<T>()) })
        .collect()
}

/// Toutes les connexions TCP et les ports UDP, triés par port.
pub fn lister() -> Vec<Connexion> {
    let mut tout = Vec::new();
    let v4 = u32::from(AF_INET.0);
    let v6 = u32::from(AF_INET6.0);
    // SAFETY : le tampon et sa taille en octets vont ensemble (voir `table`).
    let t = table(|p, n| unsafe { GetExtendedTcpTable(p, n, false, v4, TCP_TABLE_OWNER_PID_ALL, 0) });
    for l in lignes::<MIB_TCPROW_OWNER_PID>(&t, std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table)) {
        tout.push(tcp(ipv4(l.dwLocalAddr), l.dwLocalPort, ipv4(l.dwRemoteAddr), l.dwRemotePort, l.dwState, l.dwOwningPid));
    }
    let t = table(|p, n| unsafe { GetExtendedTcpTable(p, n, false, v6, TCP_TABLE_OWNER_PID_ALL, 0) });
    for l in lignes::<MIB_TCP6ROW_OWNER_PID>(&t, std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table)) {
        let (local, distant) = (Ipv6Addr::from(l.ucLocalAddr), Ipv6Addr::from(l.ucRemoteAddr));
        tout.push(tcp(local.into(), l.dwLocalPort, distant.into(), l.dwRemotePort, l.dwState, l.dwOwningPid));
    }
    let t = table(|p, n| unsafe { GetExtendedUdpTable(p, n, false, v4, UDP_TABLE_OWNER_PID, 0) });
    for l in lignes::<MIB_UDPROW_OWNER_PID>(&t, std::mem::offset_of!(MIB_UDPTABLE_OWNER_PID, table)) {
        tout.push(udp(ipv4(l.dwLocalAddr), l.dwLocalPort, l.dwOwningPid));
    }
    let t = table(|p, n| unsafe { GetExtendedUdpTable(p, n, false, v6, UDP_TABLE_OWNER_PID, 0) });
    for l in lignes::<MIB_UDP6ROW_OWNER_PID>(&t, std::mem::offset_of!(MIB_UDP6TABLE_OWNER_PID, table)) {
        tout.push(udp(Ipv6Addr::from(l.ucLocalAddr).into(), l.dwLocalPort, l.dwOwningPid));
    }
    tout.sort_by_key(|c| (c.port, c.protocole, c.pid));
    tout
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_et_adresses_sont_lus_en_ordre_reseau() {
        assert_eq!(port(u32::from(8080u16.to_be())), 8080);
        assert_eq!(port(0xABCD_0000 | u32::from(443u16.to_be())), 443, "les octets de poids fort sont ignorés");
        assert_eq!(ipv4(u32::from_ne_bytes([192, 168, 1, 20])).to_string(), "192.168.1.20");
    }

    #[test]
    fn en_ecoute_il_n_y_a_pas_de_correspondant() {
        let a = ipv4(u32::from_ne_bytes([10, 0, 0, 1]));
        assert_eq!(tcp(a, 0, a, 0, 2, 1).distant, None);
        assert!(tcp(a, 0, a, 0, 5, 1).distant.is_some());
        assert_eq!(nom_etat(5), "Établie");
        assert_eq!(nom_etat(99), "Inconnu");
    }

    #[test]
    fn un_nombre_de_lignes_menteur_ne_deborde_pas() {
        let mut tampon = vec![0u32; 1 + 3 * 2];
        tampon[0] = 1000;
        assert_eq!(lignes::<[u32; 3]>(&tampon, 4).len(), 2);
    }

    /// Sur la machine, avec des ports ouverts PAR LE TEST.
    #[test]
    fn les_ports_ouverts_par_le_test_sont_retrouves_avec_son_pid() {
        let moi = std::process::id();
        let trouve = |liste: &[Connexion], protocole: &str, adresse: std::net::SocketAddr| {
            liste.iter().any(|c| c.protocole == protocole && c.pid == moi && c.port == adresse.port() && c.local == adresse.ip())
        };
        for boucle in ["127.0.0.1:0", "[::1]:0"] {
            // Sans IPv6 sur la machine, on passe.
            let (Ok(tcp), Ok(udp)) = (std::net::TcpListener::bind(boucle), std::net::UdpSocket::bind(boucle)) else { continue };
            let liste = lister();
            assert!(trouve(&liste, "TCP", tcp.local_addr().unwrap()), "TCP {boucle}");
            assert!(trouve(&liste, "UDP", udp.local_addr().unwrap()), "UDP {boucle}");
        }
    }
}
