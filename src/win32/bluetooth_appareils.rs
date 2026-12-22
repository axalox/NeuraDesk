//! **LES APPAREILS BLUETOOTH ASSOCIÉS** — DEMANDE (2026-11-30) : « configurer les
//! appareils bluetooth ou avoir le lien pour ouvrir les paramètres windows » dans
//! l'applet « Modifier réglages réseau ». Lecture seule : le nom de chaque appareil
//! déjà associé et s'il est connecté. Associer, connecter ou retirer un appareil
//! passe par les Paramètres de Windows (voir `network::ouvrir_parametres_windows`).
//!
//! `DeviceInformation` (WinRT `Windows.Devices.Enumeration`) avec le filtre des
//! appareils Bluetooth déjà associés — la même source que la page Bluetooth des
//! Paramètres. ⛔ La lecture BLOQUE brièvement (`join`) : à n'appeler qu'à
//! l'ouverture de la fenêtre et sur « Actualiser », jamais à chaque image.

use windows::core::{Interface, HSTRING};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::IReference;
use windows_collections::IIterable;

/// Un appareil Bluetooth associé à ce PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Appareil {
    /// L'identifiant Windows de l'appareil : jamais montré, seul moyen de le retirer.
    pub id: String,
    pub nom: String,
    pub connecte: bool,
}

/// Les appareils de Bluetooth classique ET basse consommation, déjà associés.
const FILTRE: &str = "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR \
                      System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\") AND \
                      System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
const PROPRIETE_CONNECTE: &str = "System.Devices.Aep.IsConnected";

/// Les appareils associés, connectés d'abord puis par nom. Vide si Windows refuse
/// ou si aucun appareil n'est associé.
pub fn lister() -> Vec<Appareil> {
    lire().map(trier).unwrap_or_default()
}

fn lire() -> windows::core::Result<Vec<Appareil>> {
    let proprietes: IIterable<HSTRING> = vec![HSTRING::from(PROPRIETE_CONNECTE)].into();
    let infos = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from(FILTRE),
        &proprietes,
        DeviceInformationKind::AssociationEndpoint,
    )?
    .join()?;
    let mut appareils = Vec::new();
    for info in infos {
        let nom = info.Name()?.to_string_lossy();
        if nom.trim().is_empty() {
            continue;
        }
        let connecte = info
            .Properties()
            .and_then(|p| p.Lookup(&HSTRING::from(PROPRIETE_CONNECTE)))
            .and_then(|valeur| valeur.cast::<IReference<bool>>())
            .and_then(|booleen| booleen.Value())
            .unwrap_or(false);
        appareils.push(Appareil { id: info.Id()?.to_string_lossy(), nom, connecte });
    }
    Ok(appareils)
}

/// Retire (dissocie) un appareil. BLOQUE : sur un fil de travail. `true` si Windows l'a retiré.
pub fn retirer(id: &str) -> bool {
    let essai = || -> windows::core::Result<bool> {
        let info = DeviceInformation::CreateFromIdAsync(&HSTRING::from(id))?.join()?;
        let resultat = info.Pairing()?.UnpairAsync()?.join()?;
        Ok(resultat.Status()? == windows::Devices::Enumeration::DeviceUnpairingResultStatus::Unpaired)
    };
    essai().unwrap_or(false)
}

/// Connectés d'abord, puis par nom sans tenir compte de la casse ; un même
/// appareil vu deux fois (classique et basse consommation) n'est gardé qu'une fois
/// — PURE.
pub fn trier(mut appareils: Vec<Appareil>) -> Vec<Appareil> {
    appareils.sort_by_key(|a| (!a.connecte, a.nom.to_lowercase()));
    appareils.dedup_by(|suivant, garde| {
        let meme = suivant.nom == garde.nom;
        if meme {
            garde.connecte |= suivant.connecte;
        }
        meme
    });
    appareils
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(nom: &str, connecte: bool) -> Appareil {
        Appareil { id: format!("id-{nom}"), nom: nom.into(), connecte }
    }

    #[test]
    fn les_appareils_connectes_passent_devant() {
        let tries = trier(vec![a("Zeta", false), a("alpha", false), a("Casque", true)]);
        let noms: Vec<_> = tries.iter().map(|x| x.nom.as_str()).collect();
        assert_eq!(noms, ["Casque", "alpha", "Zeta"]);
    }

    #[test]
    fn un_appareil_vu_deux_fois_n_est_garde_qu_une_fois() {
        let tries = trier(vec![a("Souris", false), a("Souris", true)]);
        assert_eq!(tries, vec![a("Souris", true)]);
    }

    /// L'appel réel ne doit jamais paniquer, quelle que soit la machine.
    #[test]
    fn la_lecture_reelle_rend_une_liste() {
        let _ = lister();
    }
}

#[cfg(test)]
mod sonde {
    /// `cargo test --release --bin neuradesk sonde_bluetooth -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sonde_bluetooth() {
        let debut = std::time::Instant::now();
        let appareils = super::lister();
        println!("{} appareil(s) en {:?}", appareils.len(), debut.elapsed());
        for a in appareils {
            println!("  {:?} connecte={}", a.nom, a.connecte);
        }
    }
}
