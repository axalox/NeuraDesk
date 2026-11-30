//! **LE RÉSEAU FILAIRE** — DEMANDE (2026-11-30) : « dans l'applet réseau, pourrais-je
//! aussi avoir le réseau filaire ? ». Lecture seule : les cartes Ethernet
//! MATÉRIELLES, leur état (câble branché ou non) et leur débit négocié.
//!
//! `GetIfTable2`, comme `debit_reseau` : ne demande aucun droit, ne lance rien.
//! ⚠️ Mêmes filtres que `debit_reseau::compteurs` — seules les interfaces
//! MATÉRIELLES, hors sous-interfaces de FILTRE : sans eux, chaque carte réelle
//! apparaîtrait plusieurs fois (QoS, WFP, pilotes de virtualisation), et les cartes
//! virtuelles (Hyper-V, VMware, Voicemeeter…) se feraient passer pour des câbles.

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusNotPresent, IfOperStatusUp, NdisPhysicalMediumNative802_11};

/// `IF_TYPE_ETHERNET_CSMACD` (ipifcons.h).
const TYPE_ETHERNET: u32 = 6;
/// `IF_TYPE_IEEE80211` (ipifcons.h).
const TYPE_WIFI: u32 = 71;
/// Bits de `InterfaceAndOperStatusFlags` : `HardwareInterface`, `FilterInterface`.
const DRAPEAU_MATERIEL: u8 = 1 << 0;
const DRAPEAU_FILTRE: u8 = 1 << 1;

/// Une carte filaire telle que Windows la voit.
#[derive(Clone, Debug, PartialEq)]
pub struct CarteFilaire {
    /// Le nom donné par Windows (« Ethernet », « Ethernet 2 »…).
    pub nom: String,
    /// `{XXXXXXXX-…}` en majuscules — SEUL identifiant qui entre dans un script
    /// (voir `script_bascule`), jamais le nom.
    pub guid: String,
    /// Câble branché et lien établi.
    pub connectee: bool,
    /// Débit négocié, en bits par seconde (0 si inconnu ou débranché).
    pub debit_bps: u64,
}

/// Les cartes Ethernet matérielles, triées par nom. Vide si l'appel échoue.
pub fn cartes() -> Vec<CarteFilaire> {
    lire(false)
}

/// Les cartes Wi-Fi matérielles, même déconnectées (pour leurs réglages avancés).
/// Les cartes « absentes » (une carte retirée dont Windows garde la trace) sont écartées.
pub fn cartes_wifi() -> Vec<CarteFilaire> {
    lire(true)
}

fn lire(wifi: bool) -> Vec<CarteFilaire> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return Vec::new();
    }
    // SAFETY : `table` est valide jusqu'à `FreeMibTable` ; `Table` est un tableau de
    // longueur variable de `NumEntries` lignes (le `[_; 1]` est la convention C).
    let mut cartes: Vec<CarteFilaire> = unsafe {
        let n = (*table).NumEntries as usize;
        std::slice::from_raw_parts((*table).Table.as_ptr(), n)
            .iter()
            .filter(|l| {
                let d = l.InterfaceAndOperStatusFlags._bitfield;
                let genre = if wifi {
                    l.Type == TYPE_WIFI || l.PhysicalMediumType == NdisPhysicalMediumNative802_11
                } else {
                    l.Type == TYPE_ETHERNET && l.PhysicalMediumType != NdisPhysicalMediumNative802_11
                };
                genre && d & DRAPEAU_MATERIEL != 0 && d & DRAPEAU_FILTRE == 0 && l.OperStatus != IfOperStatusNotPresent
            })
            .map(|l| {
                let fin = l.Alias.iter().position(|&c| c == 0).unwrap_or(l.Alias.len());
                let connectee = l.OperStatus == IfOperStatusUp;
                CarteFilaire {
                    guid: guid_en_texte(&l.InterfaceGuid),
                    nom: String::from_utf16_lossy(&l.Alias[..fin]),
                    connectee,
                    debit_bps: if connectee { l.ReceiveLinkSpeed.min(l.TransmitLinkSpeed) } else { 0 },
                }
            })
            .collect()
    };
    unsafe { FreeMibTable(table as *const _) };
    cartes.sort_by(|a, b| a.nom.cmp(&b.nom));
    cartes
}

fn guid_en_texte(g: &windows::core::GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

/// Ce qu'on demande à UNE carte filaire : l'activer ou la désactiver.
#[derive(Clone, Debug, PartialEq)]
pub struct DemandeFilaire {
    pub guid: String,
    pub activer: bool,
}

/// La demande pour la carte de ce GUID — PURE. `None` si la carte n'est pas dans
/// la liste qu'on vient de lire : ce que la page envoie n'est jamais cru sur
/// parole. Une carte connectée se désactive ; une autre s'active.
pub fn lire_demande(guid: &str, connues: &[CarteFilaire]) -> Option<DemandeFilaire> {
    let carte = connues.iter().find(|c| c.guid.eq_ignore_ascii_case(guid))?;
    crate::win32::dns::guid_valide(&carte.guid).then(|| DemandeFilaire { guid: carte.guid.clone(), activer: !carte.connectee })
}

/// Le script PowerShell (élevé, voir `dns::appliquer`). N'y entre que le GUID
/// VALIDÉ de la carte ; la carte est retrouvée par ce GUID DANS le script.
pub fn script_bascule(demande: &DemandeFilaire) -> String {
    let verbe = if demande.activer { "Enable-NetAdapter" } else { "Disable-NetAdapter" };
    format!(
        "$ErrorActionPreference='Stop'; try {{          $carte = Get-NetAdapter -IncludeHidden | Where-Object {{ $_.InterfaceGuid -eq '{}' }} | Select-Object -First 1;          if (-not $carte) {{ exit 1 }};          {verbe} -InputObject $carte -Confirm:$false; exit 0 }} catch {{ exit 1 }}",
        demande.guid
    )
}

/// Un débit de lien en texte court (« 1 Gbit/s », « 100 Mbit/s ») — PURE. Vide si
/// le débit est inconnu : la page n'affiche alors rien plutôt que « 0 ».
pub fn formater_debit(bps: u64) -> String {
    // `u64::MAX` : valeur que Windows rend pour « inconnu ».
    if bps == 0 || bps == u64::MAX {
        return String::new();
    }
    if bps >= 1_000_000_000 {
        let g = bps as f64 / 1e9;
        return if g.fract() < 0.05 { format!("{} Gbit/s", g.round() as u64) } else { format!("{g:.1} Gbit/s").replace('.', ",") };
    }
    if bps >= 1_000_000 {
        return format!("{} Mbit/s", bps / 1_000_000);
    }
    format!("{} kbit/s", (bps / 1_000).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_debit_inconnu_ne_s_affiche_pas() {
        assert_eq!(formater_debit(0), "");
        assert_eq!(formater_debit(u64::MAX), "");
    }

    #[test]
    fn les_debits_usuels_se_lisent_en_unites_courtes() {
        assert_eq!(formater_debit(10_000_000), "10 Mbit/s");
        assert_eq!(formater_debit(100_000_000), "100 Mbit/s");
        assert_eq!(formater_debit(1_000_000_000), "1 Gbit/s");
        assert_eq!(formater_debit(2_500_000_000), "2,5 Gbit/s");
        assert_eq!(formater_debit(10_000_000_000), "10 Gbit/s");
    }

    fn carte(guid: &str, connectee: bool) -> CarteFilaire {
        CarteFilaire { nom: "Ethernet".into(), guid: guid.into(), connectee, debit_bps: 0 }
    }

    const GUID: &str = "{01234567-89AB-CDEF-0123-456789ABCD12}";

    #[test]
    fn une_carte_connectee_se_desactive_et_une_autre_s_active() {
        assert_eq!(lire_demande(GUID, &[carte(GUID, true)]), Some(DemandeFilaire { guid: GUID.into(), activer: false }));
        assert_eq!(lire_demande(GUID, &[carte(GUID, false)]), Some(DemandeFilaire { guid: GUID.into(), activer: true }));
    }

    #[test]
    fn un_guid_inconnu_ou_piege_ne_donne_rien() {
        let connues = [carte(GUID, true)];
        assert_eq!(lire_demande("{00000000-0000-0000-0000-000000000000}", &connues), None);
        assert_eq!(lire_demande("x'; Remove-Item C:/ #", &connues), None);
        // Une carte dont le GUID n'est pas au bon format n'entre jamais dans un script.
        assert_eq!(lire_demande("pas un guid", &[carte("pas un guid", true)]), None);
    }

    #[test]
    fn le_script_ne_contient_que_le_guid_valide() {
        let s = script_bascule(&DemandeFilaire { guid: GUID.into(), activer: false });
        assert!(s.contains(GUID) && s.contains("Disable-NetAdapter") && !s.contains("Enable-NetAdapter"));
        let s = script_bascule(&DemandeFilaire { guid: GUID.into(), activer: true });
        assert!(s.contains("Enable-NetAdapter"));
    }

    /// L'appel réel ne doit jamais paniquer, quelle que soit la machine.
    #[test]
    fn la_lecture_reelle_rend_une_liste() {
        let _ = cartes();
    }
}
