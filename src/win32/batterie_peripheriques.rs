//! **LA BATTERIE DES PÉRIPHÉRIQUES SANS FIL** — DEMANDE (2026-12-03) : l'applet
//! « Batterie » de la barre du bas, idée n°2 du relevé de Muelle / BatteryHub.
//!
//! ⛔ **UNE SOURIS LOGITECH LIGHTSPEED N'EST PAS UN APPAREIL BLUETOOTH.** Elle parle
//! au récepteur USB (VID 046D, PID C547 pour la G502 X PLUS mesurée), donc ni la
//! propriété batterie de PnP ni le service GATT n'existent pour elle : seul le
//! protocole **HID++ 2.0** de Logitech donne son niveau. Mesuré le 2026-12-03 :
//! `IRoot::GetFeature(0x1004)` → index 6, puis fonction 1 → `2F 04 00` = 47 %,
//! « ne charge pas ».
//!
//! * Interface utilisée : collection `0xFF00` / usage `0x0002` du récepteur (rapports
//!   LONGS, identifiant `0x11`, 20 octets). Elle s'ouvre malgré G HUB.
//! * Lecture SEULE : on pose des questions, on ne règle rien sur la souris.
//! * ⛔ Une lecture prend jusqu'à ~400 ms par appareil absent : elle vit sur **son
//!   propre fil** (`demarrer`), jamais sur celui du dessin. `instantane()` ne lit
//!   qu'un verrou.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

const VENDEUR_LOGITECH: u16 = 0x046D;
const PAGE_HIDPP: u16 = 0xFF00;
const USAGE_RAPPORT_LONG: u16 = 0x0002;
/// Identifiant de rapport HID++ « long » (20 octets).
const RAPPORT_LONG: u8 = 0x11;
/// Notre identifiant logiciel : distinct de ceux de G HUB pour ne pas lire ses réponses.
const ID_LOGICIEL: u8 = 0x0B;
const DELAI_REPONSE: Duration = Duration::from_millis(400);
/// Un récepteur LIGHTSPEED / Unifying porte jusqu'à six appareils (index 1 à 6).
const APPAREILS_PAR_RECEPTEUR: u8 = 6;
const PERIODE_RELEVE: Duration = Duration::from_secs(60);

const FONCTION_BATTERIE_UNIFIEE: u16 = 0x1004;
const FONCTION_ETAT_BATTERIE: u16 = 0x1000;
const FONCTION_NOM: u16 = 0x0005;

/// Le niveau d'un appareil sans fil.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Niveau {
    pub nom: String,
    pub pourcent: u8,
    pub en_charge: bool,
}

/// Décode la réponse de `0x1004` (batterie unifiée, fonction 1) : octet 0 = charge
/// en %, octet 2 = état (0 décharge, 1 à 3 charge ou pleine, 4 erreur).
pub fn decoder_batterie_unifiee(reponse: &[u8]) -> Option<(u8, bool)> {
    let (&pourcent, &etat) = (reponse.first()?, reponse.get(2)?);
    if pourcent > 100 || etat == 4 {
        return None;
    }
    Some((pourcent, (1..=3).contains(&etat)))
}

/// Décode la réponse de `0x1000` (état de la batterie, fonction 0) : octet 0 = charge
/// en %, octet 2 = état (0 décharge, 1 à 4 charge ou pleine).
pub fn decoder_etat_batterie(reponse: &[u8]) -> Option<(u8, bool)> {
    let (&pourcent, &etat) = (reponse.first()?, reponse.get(2)?);
    if pourcent > 100 {
        return None;
    }
    Some((pourcent, (1..=4).contains(&etat)))
}

/// Une question HID++ 2.0 : `[0x11, appareil, fonctionnalité, fonction<<4 | id, params…]`.
fn construire_requete(appareil: u8, index: u8, fonction: u8, params: &[u8]) -> [u8; 20] {
    let mut message = [0u8; 20];
    message[0] = RAPPORT_LONG;
    message[1] = appareil;
    message[2] = index;
    message[3] = (fonction << 4) | ID_LOGICIEL;
    let n = params.len().min(16);
    message[4..4 + n].copy_from_slice(&params[..n]);
    message
}

/// Vrai si `rapport` est la réponse à une question posée avec ces paramètres.
fn est_la_reponse(rapport: &[u8], appareil: u8, index: u8, fonction: u8) -> bool {
    rapport.len() >= 4
        && rapport[1] == appareil
        && rapport[2] == index
        && rapport[3] == ((fonction << 4) | ID_LOGICIEL)
}

/// Vrai si `rapport` est l'erreur HID++ (`0xFF`) de cet appareil.
fn est_une_erreur(rapport: &[u8], appareil: u8) -> bool {
    rapport.len() >= 4 && rapport[1] == appareil && rapport[2] == 0xFF
}

fn interroger(
    interface: &HidDevice,
    appareil: u8,
    index: u8,
    fonction: u8,
    params: &[u8],
) -> Option<Vec<u8>> {
    interface.write(&construire_requete(appareil, index, fonction, params)).ok()?;
    let fin = Instant::now() + DELAI_REPONSE;
    while Instant::now() < fin {
        let mut rapport = [0u8; 20];
        let lus = interface.read_timeout(&mut rapport, 50).ok()?;
        if lus == 0 {
            continue;
        }
        let rapport = &rapport[..lus];
        if est_la_reponse(rapport, appareil, index, fonction) {
            return Some(rapport[4..].to_vec());
        }
        if est_une_erreur(rapport, appareil) {
            return None;
        }
    }
    None
}

/// L'index d'une fonctionnalité dans la table de l'appareil (`IRoot`, index 0).
fn index_de(interface: &HidDevice, appareil: u8, identifiant: u16) -> Option<u8> {
    let reponse = interroger(interface, appareil, 0x00, 0, &identifiant.to_be_bytes())?;
    reponse.first().copied().filter(|&index| index != 0)
}

fn lire_nom(interface: &HidDevice, appareil: u8) -> Option<String> {
    let index = index_de(interface, appareil, FONCTION_NOM)?;
    let longueur = *interroger(interface, appareil, index, 0, &[])?.first()? as usize;
    let mut octets: Vec<u8> = Vec::new();
    while octets.len() < longueur {
        let morceau = interroger(interface, appareil, index, 1, &[octets.len() as u8])?;
        let avant = octets.len();
        octets.extend(morceau.iter().take_while(|&&c| c != 0).take(longueur - avant));
        if octets.len() == avant {
            break;
        }
    }
    let nom = String::from_utf8_lossy(&octets).trim().to_string();
    (!nom.is_empty()).then_some(nom)
}

fn lire_batterie(interface: &HidDevice, appareil: u8) -> Option<(u8, bool)> {
    if let Some(index) = index_de(interface, appareil, FONCTION_BATTERIE_UNIFIEE) {
        if let Some(reponse) = interroger(interface, appareil, index, 1, &[]) {
            return decoder_batterie_unifiee(&reponse);
        }
    }
    let index = index_de(interface, appareil, FONCTION_ETAT_BATTERIE)?;
    decoder_etat_batterie(&interroger(interface, appareil, index, 0, &[])?)
}

/// Les niveaux de tous les appareils Logitech joignables (un appareil endormi ou
/// éteint ne répond pas : il est simplement absent de la liste).
pub fn lire_logitech() -> Vec<Niveau> {
    let Ok(api) = HidApi::new() else { return Vec::new() };
    let mut niveaux = Vec::new();
    for info in api.device_list().filter(|i| {
        i.vendor_id() == VENDEUR_LOGITECH
            && i.usage_page() == PAGE_HIDPP
            && i.usage() == USAGE_RAPPORT_LONG
    }) {
        let Ok(interface) = info.open_device(&api) else { continue };
        for appareil in 1..=APPAREILS_PAR_RECEPTEUR {
            let Some((pourcent, en_charge)) = lire_batterie(&interface, appareil) else { continue };
            let nom = lire_nom(&interface, appareil).unwrap_or_else(|| "Logitech".to_string());
            niveaux.push(Niveau { nom, pourcent, en_charge });
        }
    }
    niveaux
}

fn niveaux_partages() -> &'static Mutex<Vec<Niveau>> {
    static NIVEAUX: OnceLock<Mutex<Vec<Niveau>>> = OnceLock::new();
    NIVEAUX.get_or_init(|| Mutex::new(Vec::new()))
}

static EN_COURS: AtomicBool = AtomicBool::new(false);
static RELEVE_DEMANDE: AtomicBool = AtomicBool::new(false);

/// Lance le fil de relevé (une seule fois, quels que soient les appels).
pub fn demarrer() {
    if EN_COURS.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("batterie-peripheriques".into()).spawn(|| loop {
        let niveaux = lire_logitech();
        if let Ok(mut partage) = niveaux_partages().lock() {
            *partage = niveaux;
        }
        let fin = Instant::now() + PERIODE_RELEVE;
        while Instant::now() < fin && !RELEVE_DEMANDE.swap(false, Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

/// Demande un relevé immédiat (clic sur l'applet) au lieu d'attendre la minute.
pub fn actualiser() {
    RELEVE_DEMANDE.store(true, Ordering::SeqCst);
}

/// Le dernier relevé connu — ne lit qu'un verrou, sans toucher au matériel.
pub fn instantane() -> Vec<Niveau> {
    niveaux_partages().lock().map(|n| n.clone()).unwrap_or_default()
}

/// Le plus bas des niveaux, celui que l'icône met en avant.
pub fn le_plus_bas(niveaux: &[Niveau]) -> Option<&Niveau> {
    niveaux.iter().min_by_key(|n| n.pourcent)
}

/// Le texte de l'infobulle : un appareil par ligne.
pub fn libelle(niveaux: &[Niveau]) -> String {
    if niveaux.is_empty() {
        return "Batterie : aucun appareil sans fil détecté".to_string();
    }
    niveaux
        .iter()
        .map(|n| format!("{} : {} %{}", n.nom, n.pourcent, if n.en_charge { " (en charge)" } else { "" }))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_reponse_mesuree_de_la_g502_donne_47_pour_cent_sans_charge() {
        assert_eq!(decoder_batterie_unifiee(&[0x2F, 0x04, 0x00, 0x00]), Some((47, false)));
    }

    #[test]
    fn un_etat_de_charge_est_reconnu_pour_les_deux_fonctionnalites() {
        assert_eq!(decoder_batterie_unifiee(&[80, 4, 1]), Some((80, true)));
        assert_eq!(decoder_etat_batterie(&[100, 0, 3]), Some((100, true)));
        assert_eq!(decoder_etat_batterie(&[30, 0, 0]), Some((30, false)));
    }

    #[test]
    fn une_erreur_materielle_ou_un_pourcentage_absurde_ne_donne_rien() {
        assert_eq!(decoder_batterie_unifiee(&[50, 4, 4]), None);
        assert_eq!(decoder_batterie_unifiee(&[101, 4, 0]), None);
        assert_eq!(decoder_etat_batterie(&[200, 0, 0]), None);
    }

    #[test]
    fn une_reponse_trop_courte_ne_donne_rien() {
        assert_eq!(decoder_batterie_unifiee(&[50]), None);
        assert_eq!(decoder_etat_batterie(&[]), None);
    }

    #[test]
    fn la_requete_porte_l_appareil_la_fonction_et_notre_identifiant() {
        let m = construire_requete(1, 6, 1, &[0xAA]);
        assert_eq!(&m[..5], &[0x11, 1, 6, 0x1B, 0xAA]);
        assert_eq!(m.len(), 20);
    }

    #[test]
    fn seule_la_reponse_a_notre_question_est_retenue() {
        let mut r = [0u8; 20];
        r[0] = 0x11;
        r[1] = 1;
        r[2] = 6;
        r[3] = 0x1B;
        assert!(est_la_reponse(&r, 1, 6, 1));
        assert!(!est_la_reponse(&r, 2, 6, 1), "autre appareil");
        r[3] = 0x17;
        assert!(!est_la_reponse(&r, 1, 6, 1), "l'identifiant d'un autre logiciel (G HUB)");
        r[2] = 0xFF;
        assert!(est_une_erreur(&r, 1));
    }

    #[test]
    fn le_plus_bas_gagne_et_l_infobulle_liste_chaque_appareil() {
        let niveaux = vec![
            Niveau { nom: "G502 X PLUS".into(), pourcent: 47, en_charge: false },
            Niveau { nom: "Casque".into(), pourcent: 12, en_charge: true },
        ];
        assert_eq!(le_plus_bas(&niveaux).map(|n| n.pourcent), Some(12));
        assert_eq!(libelle(&niveaux), "G502 X PLUS : 47 %\nCasque : 12 % (en charge)");
        assert!(libelle(&[]).contains("aucun appareil"));
    }

    /// Essai MATÉRIEL, à lancer à la main : `cargo test essai_reel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn essai_reel_qui_lit_la_souris() {
        let niveaux = lire_logitech();
        println!("{niveaux:?}");
        assert!(!niveaux.is_empty(), "aucun appareil Logitech n'a répondu");
    }
}
