//! Les DONNÉES d'un paquet Kitten : les voix (`voices_<langue>.npz`) et leur lecture.
//!
//! Un `.npz` est une archive zip de fichiers `.npy` ; chaque voix est un
//! tableau `float32` de forme `[510, 256]` : une ligne de « style » par longueur
//! de phrase (le modèle choisit la ligne d'après le nombre de jetons).

use std::io::{Cursor, Read};

/// Les lignes d'une voix : 510 dans les paquets Kitten 2 nano.
pub const LARGEUR_STYLE: usize = 256;

/// Une voix : `lignes` lignes de [`LARGEUR_STYLE`] flottants.
#[derive(Debug, Clone, PartialEq)]
pub struct VoixKitten {
    pub cle: String,
    lignes: usize,
    valeurs: Vec<f32>,
}

impl VoixKitten {
    /// La ligne de style d'une phrase de `jetons` jetons (`min(jetons − 1, dernière)`).
    pub fn style(&self, jetons: usize) -> &[f32] {
        let ligne = jetons.saturating_sub(1).min(self.lignes - 1);
        &self.valeurs[ligne * LARGEUR_STYLE..(ligne + 1) * LARGEUR_STYLE]
    }
}

/// Le contenu de l'en-tête `.npy` qui nous importe.
fn lire_npy(octets: &[u8]) -> Result<(usize, Vec<f32>), String> {
    if octets.len() < 10 || &octets[..6] != b"\x93NUMPY" {
        return Err("tableau .npy illisible".into());
    }
    let (debut, taille) = match octets[6] {
        1 => (10, usize::from(u16::from_le_bytes([octets[8], octets[9]]))),
        2 | 3 => {
            let t = octets.get(8..12).ok_or("en-tête .npy tronqué")?;
            (12, u32::from_le_bytes([t[0], t[1], t[2], t[3]]) as usize)
        }
        v => return Err(format!("version .npy {v} non prise en charge")),
    };
    let entete = octets.get(debut..debut + taille).ok_or("en-tête .npy tronqué")?;
    let entete = String::from_utf8_lossy(entete);
    if !entete.contains("'<f4'") || entete.contains("'fortran_order': True") {
        return Err("tableau .npy : seul float32 en ordre C est pris en charge".into());
    }
    let forme = entete.split("'shape': (").nth(1).and_then(|s| s.split(')').next()).ok_or("forme .npy absente")?;
    let dims: Vec<usize> = forme.split(',').filter_map(|d| d.trim().parse().ok()).collect();
    let [lignes, largeur] = dims[..] else { return Err(format!("forme .npy inattendue : ({forme})")) };
    if largeur != LARGEUR_STYLE || lignes == 0 {
        return Err(format!("forme .npy inattendue : ({forme})"));
    }
    let corps = &octets[debut + taille..];
    if corps.len() != lignes * largeur * 4 {
        return Err("tableau .npy tronqué".into());
    }
    let valeurs = corps.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Ok((lignes, valeurs))
}

/// Les voix d'un `.npz`, dans l'ordre de l'archive.
pub fn lire_npz(octets: &[u8]) -> Result<Vec<VoixKitten>, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(octets)).map_err(|e| format!("voix illisibles : {e}"))?;
    let mut voix = Vec::new();
    for i in 0..archive.len() {
        let mut fichier = archive.by_index(i).map_err(|e| format!("voix illisibles : {e}"))?;
        let nom = fichier.name().map_err(|e| format!("voix illisibles : {e}"))?.into_owned();
        let Some(cle) = nom.strip_suffix(".npy").map(str::to_owned) else { continue };
        let mut contenu = Vec::with_capacity(usize::try_from(fichier.size()).unwrap_or(0));
        fichier.read_to_end(&mut contenu).map_err(|e| format!("voix {cle} illisible : {e}"))?;
        let (lignes, valeurs) = lire_npy(&contenu).map_err(|e| format!("voix {cle} : {e}"))?;
        voix.push(VoixKitten { cle, lignes, valeurs });
    }
    if voix.is_empty() {
        return Err("aucune voix dans l'archive".into());
    }
    Ok(voix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn npy(lignes: usize, valeur: impl Fn(usize, usize) -> f32) -> Vec<u8> {
        let entete = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({lignes}, 256), }}");
        let mut rempli = entete.into_bytes();
        while (10 + rempli.len() + 1) % 64 != 0 {
            rempli.push(b' ');
        }
        rempli.push(b'\n');
        let mut sortie = b"\x93NUMPY\x01\x00".to_vec();
        sortie.extend((rempli.len() as u16).to_le_bytes());
        sortie.extend(rempli);
        for l in 0..lignes {
            for c in 0..256 {
                sortie.extend(valeur(l, c).to_le_bytes());
            }
        }
        sortie
    }

    fn npz(voix: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (nom, contenu) in voix {
            zip.start_file(format!("{nom}.npy"), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))
                .unwrap();
            zip.write_all(contenu).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn deux_voix_sont_lues_dans_l_ordre_avec_leur_ligne_de_style() {
        let octets = npz(&[("anna", npy(510, |l, c| l as f32 + c as f32 / 1000.0)), ("paul", npy(510, |_, _| -1.0))]);
        let voix = lire_npz(&octets).unwrap();
        assert_eq!(voix.iter().map(|v| v.cle.as_str()).collect::<Vec<_>>(), ["anna", "paul"]);
        assert_eq!(voix[0].style(25)[0], 24.0);
        assert!((voix[0].style(25)[255] - 24.255).abs() < 1e-4);
        assert_eq!(voix[1].style(9999).len(), LARGEUR_STYLE);
        assert_eq!(voix[0].style(9999)[0], 509.0, "au-delà : la dernière ligne");
        assert_eq!(voix[0].style(0)[0], 0.0, "zéro jeton : la première ligne");
    }

    #[test]
    fn un_tableau_d_un_autre_type_ou_tronque_est_refuse() {
        let mut faux = npy(2, |_, _| 0.0);
        let tronque = faux[..faux.len() - 4].to_vec();
        assert!(lire_npz(&npz(&[("a", tronque)])).unwrap_err().contains("tronqué"));
        let entete_f8 = String::from_utf8_lossy(&faux).replace("<f4", "<f8").into_bytes();
        faux = entete_f8;
        assert!(lire_npz(&npz(&[("a", faux)])).is_err());
        assert!(lire_npz(b"pas un zip").is_err());
        assert!(lire_npz(&npz(&[])).is_err(), "une archive vide n'a pas de voix");
    }

    #[test]
    #[ignore = "lit le cache Hugging Face de cette machine"]
    fn les_vraies_voix_francaises_ont_la_forme_attendue() {
        let racine = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap())
            .join(".cache/huggingface/hub/models--KittenML--kitten-tts-2-nano/snapshots");
        let snap = std::fs::read_dir(racine).unwrap().next().unwrap().unwrap().path();
        let voix = lire_npz(&std::fs::read(snap.join("voices_fr.npz")).unwrap()).unwrap();
        assert_eq!(voix.iter().map(|v| v.cle.as_str()).collect::<Vec<_>>(), ["juliette", "gabriel", "nicolas"]);
        assert!(voix.iter().all(|v| v.lignes == 510));
    }
}
