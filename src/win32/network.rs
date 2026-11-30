//! Bascule rapide WiFi/Bluetooth — façon panneau réseau unifié de
//! Brain_Shell (WiFi/Bluetooth/VPN), limité ici à l'état et l'activation/
//! désactivation des deux radios principales (le VPN n'a pas d'équivalent
//! générique côté Windows sans dépendre d'un client tiers spécifique).
//!
//! Utilise l'API WinRT `Windows.Devices.Radios` — la même que le volet
//! rapide de Windows (Win+A) pour ces mêmes bascules : documentée,
//! contrairement au changement de périphérique audio par défaut (voir
//! `win32::audio`), donc pas de risque de rupture d'une version de Windows
//! à l'autre.

use windows::Devices::Radios::{Radio, RadioKind, RadioState};

/// `true`/`false` = radio allumée/éteinte, `None` si aucune radio de ce
/// type n'est présente sur la machine (typique d'un PC de bureau sans
/// carte WiFi/Bluetooth) ou si l'API échoue.
pub fn wifi_state() -> Option<bool> {
    Some(find_radio(RadioKind::WiFi)?.State().ok()? == RadioState::On)
}

pub fn bluetooth_state() -> Option<bool> {
    Some(find_radio(RadioKind::Bluetooth)?.State().ok()? == RadioState::On)
}

/// Bascule l'état de la radio WiFi. Best-effort silencieux si aucune radio
/// WiFi n'est présente ou si Windows refuse le changement (l'utilisateur
/// peut avoir désactivé la permission d'accès aux radios pour les
/// applications dans Confidentialité > Radios sans fil).
pub fn toggle_wifi() {
    toggle_radio(RadioKind::WiFi);
}

pub fn toggle_bluetooth() {
    toggle_radio(RadioKind::Bluetooth);
}

/// La page « Réseau et Internet » des Paramètres — URI `ms-settings:`
/// documenté par Microsoft (« Launch the Windows Settings app »).
const PARAMETRES_URI: &str = "ms-settings:network";

/// Ouvre les paramètres réseau de Windows — DEMANDE EXPLICITE (2026-09-26) :
/// « au clic droit sur l'applet réseau je voudrais ouvrir les paramètres
/// réseau de windows ». Même voie que `windows_update::ouvrir` : l'URI confié
/// à `explorer.exe`, échec journalisé plutôt que muet.
pub fn ouvrir_parametres() {
    crate::diag!("réseau : ouverture de {PARAMETRES_URI}");
    if let Err(err) = std::process::Command::new("explorer.exe").arg(PARAMETRES_URI).spawn() {
        crate::diag!("réseau : lancement impossible — {err}");
    }
}

/// La page « Localisation » des Paramètres — `ms-settings:privacy-location`.
///
/// ⭐ **ELLE N'EST PAS DÉCORATIVE** : depuis Windows 10, la LISTE DES RÉSEAUX
/// Wi-Fi est une donnée de localisation, et `wlanapi` rend `ACCESS_DENIED` quand
/// la localisation est coupée — par l'utilisateur ou par une stratégie. Le popup
/// Réseau s'en sert comme seul remède praticable (voir
/// `win32::reseaux_wifi::etat`, qui porte la mesure).
pub fn ouvrir_localisation() {
    crate::diag!("réseau : ouverture de {LOCALISATION_URI}");
    if let Err(err) = std::process::Command::new("explorer.exe").arg(LOCALISATION_URI).spawn() {
        crate::diag!("réseau : lancement impossible — {err}");
    }
}

/// Les pages des Paramètres de Windows qu'un bouton de l'applet « Modifier réglages
/// réseau » peut ouvrir. ⚠️ La page envoie une CLÉ, jamais une adresse : seules ces
/// adresses `ms-settings:` partent vers `explorer.exe`.
pub fn uri_parametres(cle: &str) -> Option<&'static str> {
    match cle {
        "wifi" => Some("ms-settings:network-wifi"),
        "wifi-connus" => Some("ms-settings:network-wifisettings"),
        "bluetooth" => Some("ms-settings:bluetooth"),
        "localisation" => Some(LOCALISATION_URI),
        _ => None,
    }
}

/// Ouvre la page des Paramètres désignée par sa clé (voir `uri_parametres`).
pub fn ouvrir_parametres_windows(cle: &str) -> bool {
    let Some(uri) = uri_parametres(cle) else { return false };
    crate::diag!("réseau : ouverture de {uri}");
    if let Err(err) = std::process::Command::new("explorer.exe").arg(uri).spawn() {
        crate::diag!("réseau : lancement impossible — {err}");
        return false;
    }
    true
}

const LOCALISATION_URI: &str = "ms-settings:privacy-location";

fn find_radio(kind: RadioKind) -> Option<Radio> {
    let radios = Radio::GetRadiosAsync().ok()?.join().ok()?;
    let size = radios.Size().ok()?;
    (0..size).filter_map(|i| radios.GetAt(i).ok()).find(|radio| radio.Kind().ok() == Some(kind))
}

fn toggle_radio(kind: RadioKind) {
    let Some(radio) = find_radio(kind) else { return };
    let Ok(current) = radio.State() else { return };
    let target = if current == RadioState::On { RadioState::Off } else { RadioState::On };
    if let Ok(op) = radio.SetStateAsync(target) {
        // Bloque brièvement jusqu'à confirmation de Windows — cohérent
        // avec le reste de l'appli (menus contextuels bloquants, voir
        // `win32::menu`), le changement d'état d'une radio est quasi
        // instantané en pratique.
        let _ = op.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seules_les_cles_connues_ouvrent_une_page() {
        assert_eq!(uri_parametres("wifi"), Some("ms-settings:network-wifi"));
        assert_eq!(uri_parametres("bluetooth"), Some("ms-settings:bluetooth"));
        assert_eq!(uri_parametres("localisation"), Some("ms-settings:privacy-location"));
        // Une adresse envoyée par la page n'est jamais ouverte.
        assert_eq!(uri_parametres("calc.exe"), None);
        assert_eq!(uri_parametres("ms-settings:network"), None);
        assert_eq!(uri_parametres(""), None);
    }
}
