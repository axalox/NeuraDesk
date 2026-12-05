//! **LE LECTEUR DE BATTERIES MULTI-MARQUES** — DEMANDE (2026-12-05) : l'applet « Batterie » ne
//! voyait que les souris Logitech LIGHTSPEED, donc rien chez quelqu'un qui a un autre matériel.
//!
//! Les pilotes (plus de 250 appareils : Logitech, Razer, SteelSeries, Corsair, HyperX, manettes,
//! écouteurs Bluetooth…) viennent de BatteryHub, `github.com/ferloom/Wireless-Device-Battery-Monitor`
//! (GPL-3.0-or-later), copiés tels quels dans `batterie-hub/` — voir son `README.md`.
//!
//! ⛔ **Ils tournent dans un EXÉCUTABLE À PART** (`neuradesk-batterie.exe`, à côté de
//! `neuradesk.exe`), jamais dans notre processus : le profil `release` est en `panic = "abort"`,
//! donc un pilote qui panique sur du matériel qu'on n'a pas tuerait NeuraDesk. Ici on lance, on
//! attend au plus `DELAI_MAX`, on lit le JSON ; si l'exécutable manque, plante ou ne répond pas,
//! on rend `None` et l'appelant retombe sur la lecture HID++ interne.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::batterie_peripheriques::Niveau;

const NOM_EXE: &str = "neuradesk-batterie.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Un relevé mesuré dure ~3 s ; au-delà, un pilote est bloqué : on abandonne ce relevé.
const DELAI_MAX: Duration = Duration::from_secs(40);

fn chemin_exe() -> Option<PathBuf> {
    let chemin = std::env::current_exe().ok()?.with_file_name(NOM_EXE);
    chemin.is_file().then_some(chemin)
}

/// Décode la sortie du lecteur. `None` : ce n'est pas un tableau JSON (sortie vide = plantage).
/// Un appareil de niveau inconnu (`percent` < 0) est ignoré ; la clé garde l'identité stable.
pub fn decoder_releve(json: &str) -> Option<Vec<(String, Niveau)>> {
    let valeur: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let mut niveaux = Vec::new();
    for appareil in valeur.as_array()? {
        let pourcent = appareil.get("percent").and_then(|p| p.as_i64()).unwrap_or(-1);
        if !(0..=100).contains(&pourcent) {
            continue;
        }
        let texte = |champ: &str| appareil.get(champ).and_then(|t| t.as_str()).unwrap_or("").trim();
        let nom = match texte("name") {
            "" => "Appareil sans fil",
            nom => nom,
        };
        let cle = format!("hub:{}", texte("key"));
        let en_charge = appareil.get("charging").and_then(|c| c.as_bool()).unwrap_or(false);
        niveaux.push((cle, Niveau { nom: nom.to_string(), pourcent: pourcent as u8, en_charge }));
    }
    Some(niveaux)
}

/// Lance le lecteur et rend ses niveaux. `None` : exécutable absent, plantage, délai dépassé.
pub fn lire() -> Option<Vec<(String, Niveau)>> {
    let mut enfant = Command::new(chemin_exe()?)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut sortie = enfant.stdout.take()?;
    // Lire sur un fil : un enfant bloqué ne doit pas bloquer le relevé au-delà du délai.
    let lecteur = std::thread::spawn(move || {
        let mut texte = String::new();
        let _ = sortie.read_to_string(&mut texte);
        texte
    });
    let fin = Instant::now() + DELAI_MAX;
    let reussi = loop {
        match enfant.try_wait() {
            Ok(Some(statut)) => break statut.success(),
            Ok(None) if Instant::now() < fin => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                break false;
            }
        }
    };
    let texte = lecteur.join().ok()?;
    if reussi { decoder_releve(&texte) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNE_SOURIS: &str = r#"[{"key":"logi:unit:3B980E70","name":"Logitech G502 X PLUS","via":"Logitech receiver","kind":"Mouse","percent":47,"charging":true,"full":false,"asleep":false,"connected":true,"level":""}]"#;

    #[test]
    fn un_appareil_lu_donne_son_niveau_et_sa_charge() {
        let niveaux = decoder_releve(UNE_SOURIS).expect("tableau valide");
        assert_eq!(niveaux.len(), 1);
        assert_eq!(niveaux[0].0, "hub:logi:unit:3B980E70");
        assert_eq!(niveaux[0].1, Niveau { nom: "Logitech G502 X PLUS".into(), pourcent: 47, en_charge: true });
    }

    #[test]
    fn un_niveau_inconnu_ou_absurde_est_ignore() {
        let json = r#"[{"key":"a","name":"X","percent":-1},{"key":"b","name":"Y","percent":101},{"key":"c","name":"Z"}]"#;
        assert_eq!(decoder_releve(json), Some(Vec::new()));
    }

    #[test]
    fn un_tableau_vide_est_une_reponse_valide_mais_du_vide_est_un_plantage() {
        assert_eq!(decoder_releve("[]\n"), Some(Vec::new()));
        assert_eq!(decoder_releve(""), None);
        assert_eq!(decoder_releve("pas du json"), None);
        assert_eq!(decoder_releve("{\"percent\":50}"), None);
    }

    #[test]
    fn un_nom_vide_recoit_un_nom_de_repli() {
        let niveaux = decoder_releve(r#"[{"key":"k","name":"  ","percent":10}]"#).expect("valide");
        assert_eq!(niveaux[0].1.nom, "Appareil sans fil");
    }
}
