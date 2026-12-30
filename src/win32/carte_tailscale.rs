//! **L'ADRESSE EST-ELLE CELLE DE TAILSCALE ?** La plage `100.64.0.0/10` sert aussi au CGNAT des opérateurs et
//! à d'autres VPN : la plage seule ferait ouvrir un serveur sur ces réseaux-là. On exige la carte Tailscale.

use std::net::Ipv4Addr;

use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

const ERREUR_TAMPON_COURT: u32 = 111;

/// Vrai si `ip` est portée par une carte dont la description nomme Tailscale.
pub fn porte(ip: Ipv4Addr) -> bool {
    let drapeaux = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut taille = 16 * 1024u32;
    for _ in 0..3 {
        // Des `u64` : la liste doit être alignée.
        let mut tampon = vec![0u64; (taille as usize).div_ceil(8)];
        let premiere = tampon.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY : le tampon fait au moins `taille` octets et vit pendant tout le parcours.
        match unsafe { GetAdaptersAddresses(u32::from(AF_INET.0), drapeaux, None, Some(premiere), &mut taille) } {
            0 => return unsafe { chercher(premiere, ip) },
            ERREUR_TAMPON_COURT => continue,
            code => {
                crate::diag!("[tailscale] GetAdaptersAddresses : {code}");
                return false;
            }
        }
    }
    false
}

/// # Safety
/// `carte` est la tête d'une liste rendue par `GetAdaptersAddresses`, dont le tampon vit encore.
unsafe fn chercher(mut carte: *const IP_ADAPTER_ADDRESSES_LH, ip: Ipv4Addr) -> bool {
    while let Some(c) = unsafe { carte.as_ref() } {
        let nom = unsafe { c.Description.to_string() }.unwrap_or_default();
        if nom.to_ascii_lowercase().contains("tailscale") {
            let mut adresse = c.FirstUnicastAddress;
            while let Some(a) = unsafe { adresse.as_ref() } {
                if let Some(s) = unsafe { a.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() } {
                    // SAFETY : la liste est demandée en `AF_INET`.
                    if s.sin_family == AF_INET && Ipv4Addr::from(unsafe { s.sin_addr.S_un.S_addr }.to_ne_bytes()) == ip {
                        return true;
                    }
                }
                adresse = a.Next;
            }
        }
        carte = c.Next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::porte;

    #[test]
    fn une_adresse_de_la_plage_sans_carte_tailscale_est_refusee() {
        assert!(!porte("100.127.255.254".parse().unwrap()));
        assert!(!porte("127.0.0.1".parse().unwrap()));
    }

    #[test]
    #[ignore = "demande Tailscale connecté"]
    fn l_adresse_tailscale_de_ce_pc_est_reconnue() {
        let prise = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        prise.connect("100.100.100.100:53").unwrap();
        let std::net::IpAddr::V4(ip) = prise.local_addr().unwrap().ip() else { panic!("IPv4 attendue") };
        assert!(porte(ip), "{ip}");
    }
}
