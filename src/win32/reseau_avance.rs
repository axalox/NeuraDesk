//! **LES RÉGLAGES AVANCÉS D'UNE CARTE** — DEMANDE (2026-11-30) : « les réglages propres
//! à chaque périphérique » dans les onglets Filaire et Wi-Fi de l'applet « Modifier
//! réglages réseau ». Ce sont les propriétés du PILOTE, celles de l'onglet « Avancé »
//! du Gestionnaire de périphériques : vitesse et duplex, économie d'énergie, trame
//! jumbo pour un câble ; bande préférée, itinérance, adresse MAC aléatoire pour une
//! carte Wi-Fi. Chaque pilote a les siennes — la liste vient de `Get-NetAdapterAdvancedProperty`.
//!
//! - **Lire** ne demande aucun droit mais lance PowerShell (~1 s) : ⛔ jamais sur le fil
//!   de l'interface (voir `cef_dns::lire_avance`).
//! - **Changer** passe par le PowerShell élevé de `dns::appliquer`.
//! - ⚠️ La page n'envoie ni nom de propriété ni valeur « libres » : la demande est
//!   VÉRIFIÉE contre la liste qu'on vient de lire (mot-clé connu, valeur parmi les
//!   choix du pilote), puis écrite dans le script avec ses apostrophes doublées.

use std::os::windows::process::CommandExt;
use std::process::Command;

/// `CREATE_NO_WINDOW` : pas de fenêtre de console qui clignote.
const SANS_FENETRE: u32 = 0x0800_0000;

/// Une propriété avancée du pilote d'une carte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Propriete {
    /// Le nom affiché par le pilote (« Vitesse & Duplex »).
    pub nom: String,
    /// Le mot-clé du registre (`*SpeedDuplex`) : l'identifiant, jamais traduit.
    pub cle: String,
    /// La valeur actuelle, telle que le pilote l'affiche.
    pub valeur: String,
    /// Les valeurs permises. Vide : un champ libre (un nombre), non modifiable ici.
    pub choix: Vec<String>,
}

/// Ce qu'on demande : poser cette valeur sur cette propriété de cette carte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeAvance {
    pub guid: String,
    pub cle: String,
    pub valeur: String,
}

/// Un mot-clé de registre : lettres, chiffres, `_` et `*` seulement.
fn cle_valide(cle: &str) -> bool {
    !cle.is_empty() && cle.len() <= 80 && cle.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '*')
}

/// La demande vérifiée contre la liste lue — PURE. `None` si la carte n'est pas celle
/// de la liste, si le mot-clé n'y est pas, ou si la valeur n'est pas un choix du pilote.
pub fn lire_demande(guid: &str, cle: &str, valeur: &str, lues: &[Propriete]) -> Option<DemandeAvance> {
    if !crate::win32::dns::guid_valide(guid) || !cle_valide(cle) {
        return None;
    }
    let propriete = lues.iter().find(|p| p.cle == cle)?;
    propriete.choix.iter().any(|c| c == valeur).then(|| DemandeAvance { guid: guid.to_string(), cle: cle.to_string(), valeur: valeur.to_string() })
}

/// Une chaîne PowerShell entre apostrophes : les apostrophes sont doublées.
fn litterale(texte: &str) -> String {
    format!("'{}'", texte.replace('\'', "''"))
}

/// Le script élevé — la carte est retrouvée par son GUID, DANS le script.
pub fn script(demande: &DemandeAvance) -> String {
    format!(
        "$ErrorActionPreference='Stop'; try {{ \
         $carte = Get-NetAdapter -IncludeHidden | Where-Object {{ $_.InterfaceGuid -eq '{}' }} | Select-Object -First 1; \
         if (-not $carte) {{ exit 1 }}; \
         Set-NetAdapterAdvancedProperty -Name $carte.Name -RegistryKeyword {} -DisplayValue {}; exit 0 }} catch {{ exit 1 }}",
        demande.guid,
        litterale(&demande.cle),
        litterale(&demande.valeur)
    )
}

/// Le script de lecture : un tableau JSON, même quand il n'y a qu'une propriété.
fn script_lecture(guid: &str) -> String {
    format!(
        "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; try {{ \
         $carte = Get-NetAdapter -IncludeHidden | Where-Object {{ $_.InterfaceGuid -eq '{guid}' }} | Select-Object -First 1; \
         if (-not $carte) {{ '[]'; exit 0 }}; \
         $liste = @(Get-NetAdapterAdvancedProperty -Name $carte.Name -ErrorAction SilentlyContinue | ForEach-Object {{ \
         [pscustomobject]@{{ nom = $_.DisplayName; cle = $_.RegistryKeyword; valeur = $_.DisplayValue; choix = @($_.ValidDisplayValues) }} }}); \
         if ($liste.Count -eq 0) {{ '[]' }} else {{ ConvertTo-Json -InputObject $liste -Compress -Depth 3 }}; exit 0 }} catch {{ exit 1 }}"
    )
}

/// Les propriétés avancées de la carte de ce GUID. BLOQUE (~1 s) : sur un fil de
/// travail. `None` si PowerShell échoue ; liste vide si le pilote n'en a pas.
pub fn lire(guid: &str) -> Option<Vec<Propriete>> {
    if !crate::win32::dns::guid_valide(guid) {
        return None;
    }
    let sortie = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &crate::win32::dns::encoder(&script_lecture(guid))])
        .creation_flags(SANS_FENETRE)
        .output()
        .ok()?;
    if !sortie.status.success() {
        crate::diag!("[avance] lecture : code {:?}", sortie.status.code());
        return None;
    }
    lire_json(&String::from_utf8_lossy(&sortie.stdout))
}

/// Le JSON de PowerShell en propriétés — PURE. Les lignes sans mot-clé valide sont
/// écartées : elles ne pourraient jamais être demandées.
pub fn lire_json(texte: &str) -> Option<Vec<Propriete>> {
    let valeur: serde_json::Value = serde_json::from_str(texte.trim().trim_start_matches('\u{feff}')).ok()?;
    let lignes = valeur.as_array()?;
    let texte_de = |v: &serde_json::Value, champ: &str| v.get(champ).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Some(
        lignes
            .iter()
            .filter_map(|l| {
                let cle = texte_de(l, "cle");
                if !cle_valide(&cle) {
                    return None;
                }
                let choix = l.get("choix").and_then(|c| c.as_array()).map(|c| c.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                Some(Propriete { nom: texte_de(l, "nom"), cle, valeur: texte_de(l, "valeur"), choix })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "{01234567-89AB-CDEF-0123-456789ABCD12}";

    fn p(cle: &str, valeur: &str, choix: &[&str]) -> Propriete {
        Propriete { nom: cle.into(), cle: cle.into(), valeur: valeur.into(), choix: choix.iter().map(|c| c.to_string()).collect() }
    }

    #[test]
    fn une_valeur_du_pilote_est_acceptee() {
        let lues = [p("*SpeedDuplex", "Auto", &["Auto", "100 Mbps Full"])];
        let d = lire_demande(GUID, "*SpeedDuplex", "100 Mbps Full", &lues).unwrap();
        assert_eq!(d.cle, "*SpeedDuplex");
    }

    #[test]
    fn une_valeur_ou_une_cle_inconnue_est_refusee() {
        let lues = [p("*SpeedDuplex", "Auto", &["Auto", "100 Mbps Full"])];
        assert_eq!(lire_demande(GUID, "*SpeedDuplex", "999", &lues), None);
        assert_eq!(lire_demande(GUID, "*Autre", "Auto", &lues), None);
        assert_eq!(lire_demande(GUID, "x'; calc #", "Auto", &lues), None);
        assert_eq!(lire_demande("pas un guid", "*SpeedDuplex", "Auto", &lues), None);
        // Un champ libre (aucun choix) ne se modifie pas d'ici.
        assert_eq!(lire_demande(GUID, "AH_BcnIntv", "100", &[p("AH_BcnIntv", "100", &[])]), None);
    }

    #[test]
    fn les_apostrophes_d_une_valeur_sont_doublees() {
        let s = script(&DemandeAvance { guid: GUID.into(), cle: "K".into(), valeur: "l'auto".into() });
        assert!(s.contains("'l''auto'"));
        assert!(!s.contains("'l'auto'"));
    }

    #[test]
    fn le_json_de_powershell_se_lit() {
        let json = r#"[{"nom":"Vitesse","cle":"*SpeedDuplex","valeur":"Auto","choix":["Auto","10 Mbps"]},{"nom":"x","cle":"mauvaise cle!","valeur":"1","choix":[]}]"#;
        let lues = lire_json(json).unwrap();
        assert_eq!(lues.len(), 1);
        assert_eq!(lues[0].choix, ["Auto", "10 Mbps"]);
        assert_eq!(lire_json("[]").unwrap().len(), 0);
        assert_eq!(lire_json("pas du json"), None);
    }
}

#[cfg(test)]
mod sonde {
    /// `cargo test --release --bin neuradesk sonde_avance -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sonde_avance() {
        for carte in crate::win32::reseau_filaire::cartes().into_iter().chain(crate::win32::reseau_filaire::cartes_wifi()) {
            let debut = std::time::Instant::now();
            let lues = super::lire(&carte.guid);
            println!("{} ({}) : {:?} propriétés en {:?}", carte.nom, carte.guid, lues.as_ref().map(Vec::len), debut.elapsed());
            for p in lues.unwrap_or_default().iter().take(3) {
                println!("   {} = {} parmi {:?}", p.nom, p.valeur, p.choix);
            }
        }
    }
}
