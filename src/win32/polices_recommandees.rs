//! **PROPOSER D'INSTALLER LES POLICES DE TERMINAL RECOMMANDÉES** (Intel One Mono, JetBrains Mono,
//! Hack, DejaVu Sans Mono, Source Code Pro, Roboto Mono, Fira Mono, OpenMono) quand elles manquent.
//!
//! DEMANDE (2026-12-01) : « cette police [Intel One Mono] est intéressante pour les terminaux, propose
//! à l'utilisateur de l'installer si elle n'est pas présente », puis « peux-tu faire pareil pour les
//! autres polices recommandées ? » (celles de la section « Les polices des terminaux » de l'aide).
//! Toutes sont sous licence libre (SIL OFL ou équivalente) : on peut les télécharger et les installer.
//!
//! # Ce que fait « Installer » (`installer`)
//!
//! 1. télécharge la ou les **adresses épinglées** à une version publiée (jamais « la dernière ») ;
//! 2. ⛔ **vérifie le SHA-256** de chaque téléchargement contre celui écrit ICI : une version publiée ne
//!    change pas, et ce qui arrive d'Internet n'est jamais installé sans cette preuve ;
//! 3. n'extrait d'une archive que les fichiers **listés en toutes lettres** (`Police::fichiers`) : aucun
//!    nom venu de l'archive n'est jamais utilisé comme chemin ;
//! 4. les pose **pour l'utilisateur seulement** (`%LOCALAPPDATA%\Microsoft\Windows\Fonts` + clé
//!    `HKCU\…\CurrentVersion\Fonts`) : aucun droit d'administrateur, la police sert aussi à Windows
//!    Terminal ou VS Code, et c'est réversible (supprimer les fichiers et les valeurs du registre) ;
//! 5. la choisit comme police des terminaux (c'est pour cela qu'on l'installe).
//!
//! ⚠️ **UN CLIC, JAMAIS DE SON PROPRE CHEF** : l'installation écrit dans le profil et le registre de
//! l'utilisateur ; elle ne part que du bouton de Réglages → Style → « Police des terminaux ».
//!
//! ⛔ **CASCADIA CODE N'Y EST PAS** : son archive officielle pèse 150 Mo (toutes les variantes, de
//! quoi faire attendre et saturer la mémoire pour une police que Windows Terminal installe déjà). Elle
//! reste dans l'aide. Nordwand Mono est EMBARQUÉE (rien à installer), Consolas et Courier New viennent
//! avec Windows.
//!
//! ⚠️ **AJOUTER UNE POLICE** : une ligne de `POLICES`, avec l'empreinte MESURÉE sur le fichier téléchargé
//! (`sha256sum`) et, dans `settings.html`, sa phrase de présentation (`DESCRIPTIONS`). Le test
//! `la_table_est_coherente` refuse une ligne mal formée.

use std::path::PathBuf;
use std::sync::Mutex;

use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// D'où viennent les octets d'une police.
enum Source {
    /// Une archive `.zip` : on n'en extrait que `fichiers` (chemins EXACTS dans l'archive).
    Archive { url: &'static str, sha256: &'static str, fichiers: &'static [&'static str] },
    /// Des fichiers `.ttf` téléchargés un par un : `(url, sha256)`. Le nom posé est celui de l'URL.
    Fichiers(&'static [(&'static str, &'static str)]),
}

struct Police {
    /// L'identifiant du verbe `police-installer/<id>` (ASCII minuscule).
    id: &'static str,
    /// La famille telle que Windows la nomme, et telle que la liste de Réglages l'épelle.
    famille: &'static str,
    source: Source,
}

/// ⭐ Les empreintes ont été MESURÉES le 2026-12-01 sur les fichiers téléchargés.
const POLICES: &[Police] = &[
    Police {
        id: "intel",
        famille: "Intel One Mono",
        source: Source::Archive {
            url: "https://github.com/intel/intel-one-mono/releases/download/V1.5.0/intel-one-mono-ttf.zip",
            sha256: "56b3e208cc3ed1f49a878782a6b1112c88c5b7b5505928ebfd6f7eeabab2ecdc",
            fichiers: &[
                "intel-one-mono-ttf/IntelOneMono-Regular.ttf",
                "intel-one-mono-ttf/IntelOneMono-Bold.ttf",
                "intel-one-mono-ttf/IntelOneMono-Italic.ttf",
                "intel-one-mono-ttf/IntelOneMono-BoldItalic.ttf",
            ],
        },
    },
    Police {
        id: "jetbrains",
        famille: "JetBrains Mono",
        source: Source::Archive {
            url: "https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip",
            sha256: "6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf",
            fichiers: &[
                "fonts/ttf/JetBrainsMono-Regular.ttf",
                "fonts/ttf/JetBrainsMono-Bold.ttf",
                "fonts/ttf/JetBrainsMono-Italic.ttf",
                "fonts/ttf/JetBrainsMono-BoldItalic.ttf",
            ],
        },
    },
    Police {
        id: "hack",
        famille: "Hack",
        source: Source::Archive {
            url: "https://github.com/source-foundry/Hack/releases/download/v3.003/Hack-v3.003-ttf.zip",
            sha256: "0c2604631b1f055041c68a0e09ae4801acab6c5072ba2db6a822f53c3f8290ac",
            fichiers: &["ttf/Hack-Regular.ttf", "ttf/Hack-Bold.ttf", "ttf/Hack-Italic.ttf", "ttf/Hack-BoldItalic.ttf"],
        },
    },
    Police {
        id: "dejavu",
        famille: "DejaVu Sans Mono",
        source: Source::Archive {
            url: "https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-fonts-ttf-2.37.zip",
            sha256: "7576310b219e04159d35ff61dd4a4ec4cdba4f35c00e002a136f00e96a908b0a",
            fichiers: &[
                "dejavu-fonts-ttf-2.37/ttf/DejaVuSansMono.ttf",
                "dejavu-fonts-ttf-2.37/ttf/DejaVuSansMono-Bold.ttf",
                "dejavu-fonts-ttf-2.37/ttf/DejaVuSansMono-Oblique.ttf",
                "dejavu-fonts-ttf-2.37/ttf/DejaVuSansMono-BoldOblique.ttf",
            ],
        },
    },
    Police {
        id: "sourcecode",
        famille: "Source Code Pro",
        source: Source::Archive {
            url: "https://github.com/adobe-fonts/source-code-pro/releases/download/2.042R-u%2F1.062R-i%2F1.026R-vf/TTF-source-code-pro-2.042R-u_1.062R-i.zip",
            sha256: "0c85bac90d15c040b82939aa92bc8404420fccc02e37bbcb9c93a7f21abb52c6",
            fichiers: &["TTF/SourceCodePro-Regular.ttf", "TTF/SourceCodePro-Bold.ttf", "TTF/SourceCodePro-It.ttf", "TTF/SourceCodePro-BoldIt.ttf"],
        },
    },
    Police {
        id: "robotomono",
        famille: "Roboto Mono",
        source: Source::Fichiers(&[
            ("https://raw.githubusercontent.com/googlefonts/RobotoMono/v3.001/fonts/ttf/RobotoMono-Regular.ttf", "af0bff7599c3df3831755c16e39b3c496df74b8c8d8a1161b14dc8461be17cb4"),
            ("https://raw.githubusercontent.com/googlefonts/RobotoMono/v3.001/fonts/ttf/RobotoMono-Bold.ttf", "3ecf35e5e87accc7578b605d1f5f0bc30d88b195d6807bec8a0c57f6aa95c4db"),
        ]),
    },
    Police {
        id: "firamono",
        famille: "Fira Mono",
        source: Source::Fichiers(&[
            ("https://raw.githubusercontent.com/mozilla/Fira/4.202/ttf/FiraMono-Regular.ttf", "8c86f2963208a353c3435e28ecb38a99ab68f14d7433ba00c1822cef9a9c1b44"),
            ("https://raw.githubusercontent.com/mozilla/Fira/4.202/ttf/FiraMono-Bold.ttf", "2a28efd740e8da1da75d40ac79f0db4f60a0f1aead0b15ca16b4694a11b45fc6"),
        ]),
    },
    // OpenMono (https://github.com/anomalyco/openmono, SIL OFL 1.1, dérivée d'Iosevka), épinglée au tag
    // v1.001 (pas à la branche `dev`). Empreintes MESURÉES le 2026-12-04. Cellule 0,600 em ; boîtes et
    // blocs présents, braille et glyphes Powerline absents (DejaVu Sans Mono les prête dans la pile).
    // Ligatures de code actives par défaut. Famille interne : « OpenMono ».
    Police {
        id: "openmono",
        famille: "OpenMono",
        source: Source::Fichiers(&[
            ("https://raw.githubusercontent.com/anomalyco/openmono/v1.001/fonts/OpenMono/ttf/OpenMono-Regular.ttf", "4c3f6c78487ec5c8fce902696f6a3500cf180142288653bf03eeb3cd5d7f23ef"),
            ("https://raw.githubusercontent.com/anomalyco/openmono/v1.001/fonts/OpenMono/ttf/OpenMono-Bold.ttf", "6435449680d059347ced35a45387fec151f28fbca37c450025cba45ec582bec3"),
            ("https://raw.githubusercontent.com/anomalyco/openmono/v1.001/fonts/OpenMono/ttf/OpenMono-Italic.ttf", "552585911836b2c8035be74023aff32354c26bc703c401bce0d809ccb94cf80e"),
            ("https://raw.githubusercontent.com/anomalyco/openmono/v1.001/fonts/OpenMono/ttf/OpenMono-BoldItalic.ttf", "6be1c022a595f25068e0b2eb8aecca5708b1bf2d78ae6480547d1befc807777a"),
        ]),
    },
];

/// Garde-fou : la plus grosse archive fait 5,6 Mo ; un corps bien plus gros n'est pas elle.
const TAILLE_MAX: usize = 16 * 1024 * 1024;
/// Garde-fou : un fichier de police de plus de 2 Mo n'est pas un de ceux-là (les nôtres font < 350 Ko).
const POLICE_MAX: u64 = 2 * 1024 * 1024;
const CLE_REGISTRE: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Etat {
    EnCours,
    Echec(String),
    Fait,
}

/// L'état de chaque installation commencée : `(id, état)`. Une police sans entrée est au repos.
static ETATS: Mutex<Vec<(&'static str, Etat)>> = Mutex::new(Vec::new());

fn etats() -> std::sync::MutexGuard<'static, Vec<(&'static str, Etat)>> {
    ETATS.lock().unwrap_or_else(|e| e.into_inner())
}

fn poser_etat(id: &'static str, etat: Etat) {
    let mut e = etats();
    e.retain(|(i, _)| *i != id);
    e.push((id, etat));
}

/// La famille est-elle dans la liste des polices installées ? PURE (casse ignorée).
fn est_presente(famille: &str, installees: &[String]) -> bool {
    installees.iter().any(|n| n.eq_ignore_ascii_case(famille))
}

/// Ce que Réglages montre : une entrée par police, `propose` (elle manque), l'`etat` et un `message`
/// d'échec éventuel. Une police `fait` reste listée (la page affiche « installée ») jusqu'au prochain
/// rafraîchissement de la liste.
pub fn etat_json() -> serde_json::Value {
    let installees = crate::win32::polices::installees();
    let etats = etats().clone();
    let liste: Vec<serde_json::Value> = POLICES
        .iter()
        .map(|p| {
            let (nom, message) = match etats.iter().find(|(i, _)| *i == p.id).map(|(_, e)| e) {
                None => ("repos", String::new()),
                Some(Etat::EnCours) => ("encours", String::new()),
                Some(Etat::Echec(m)) => ("echec", m.clone()),
                Some(Etat::Fait) => ("fait", String::new()),
            };
            serde_json::json!({ "id": p.id, "famille": p.famille, "propose": !est_presente(p.famille, &installees), "etat": nom, "message": message })
        })
        .collect();
    serde_json::Value::Array(liste)
}

/// Lance l'installation de la police `id` sur son propre fil (le téléchargement dure plusieurs
/// secondes). Sans effet si l'identifiant est inconnu ou si elle est déjà en cours. ⛔ L'identifiant
/// vient de la page : il ne sert qu'à CHERCHER dans la table, jamais à fabriquer une adresse.
pub fn lancer(id: &str) {
    let Some(police) = POLICES.iter().find(|p| p.id == id) else {
        crate::diag!("[police] identifiant inconnu : {id:?}");
        return;
    };
    {
        let mut e = etats();
        if e.iter().any(|(i, s)| *i == police.id && *s == Etat::EnCours) {
            return;
        }
        e.retain(|(i, _)| *i != police.id);
        e.push((police.id, Etat::EnCours));
    }
    let _ = std::thread::Builder::new().name("police-installer".into()).spawn(move || {
        let resultat = installer(police);
        match &resultat {
            Ok(n) => crate::diag!("[police] {} installée ({n} fichiers)", police.famille),
            Err(e) => crate::diag!("[police] ⛔ {} : {e}", police.famille),
        }
        poser_etat(police.id, match resultat {
            Ok(_) => Etat::Fait,
            Err(e) => Etat::Echec(e),
        });
    });
}

fn installer(police: &Police) -> Result<usize, String> {
    let client = crate::win32::meteo::Client::ouvrir("police")?;
    let fichiers = match &police.source {
        Source::Archive { url, sha256, fichiers } => {
            let octets = telecharger(&client, url)?;
            verifier_l_empreinte(&octets, sha256)?;
            extraire(&octets, fichiers)?
        }
        Source::Fichiers(liste) => {
            let mut sortie = Vec::new();
            for (url, sha256) in *liste {
                let octets = telecharger(&client, url)?;
                verifier_l_empreinte(&octets, sha256)?;
                let nom = url.rsplit('/').next().unwrap_or_default().to_string();
                sortie.push((nom, octets));
            }
            sortie
        }
    };
    let dossier = dossier_des_polices().ok_or("dossier des polices introuvable")?;
    std::fs::create_dir_all(&dossier).map_err(|e| format!("création du dossier des polices : {e}"))?;
    for (nom, contenu) in &fichiers {
        poser_la_police(&dossier, nom, contenu)?;
    }
    prevenir_windows(&fichiers.iter().map(|(n, _)| dossier.join(n)).collect::<Vec<_>>());
    // La liste de Réglages doit déjà la contenir, et c'est elle qu'on choisit.
    crate::win32::polices::rafraichir();
    crate::ui::style::choisir_police_des_terminaux(police.famille);
    Ok(fichiers.len())
}

fn telecharger(client: &crate::win32::meteo::Client, url: &str) -> Result<Vec<u8>, String> {
    let (statut, octets) = client.get(url, "application/octet-stream")?;
    if statut != 200 {
        return Err(format!("le serveur a répondu {statut}"));
    }
    if octets.len() > TAILLE_MAX {
        return Err("le téléchargement est plus gros que prévu".to_string());
    }
    Ok(octets)
}

/// ⛔ L'empreinte est contrôlée AVANT toute lecture du contenu.
fn verifier_l_empreinte(octets: &[u8], attendue: &str) -> Result<(), String> {
    let mut hash = crate::win32::maj::Hash256::ouvrir()?;
    hash.ajouter(octets)?;
    if hash.terminer()?.eq_ignore_ascii_case(attendue) {
        Ok(())
    } else {
        Err("le fichier téléchargé n'est pas celui attendu (empreinte différente) : rien n'a été installé".to_string())
    }
}

/// Le nom de base d'un chemin d'archive (jamais le chemin lui-même). PURE.
fn nom_de_base(chemin: &str) -> &str {
    chemin.rsplit('/').next().unwrap_or(chemin)
}

/// Les fichiers `voulus` (chemins exacts) de l'archive, sous leur nom de base. Un fichier voulu qui
/// manque est une erreur : une installation à moitié ne vaut rien. Testée avec une archive fabriquée.
fn extraire(octets: &[u8], voulus: &[&str]) -> Result<Vec<(String, Vec<u8>)>, String> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(octets)).map_err(|e| format!("archive illisible : {e}"))?;
    let mut sortie = Vec::new();
    for voulu in voulus {
        let entree = zip.by_name(voulu).map_err(|_| format!("{} manque dans l'archive", nom_de_base(voulu)))?;
        if entree.size() > POLICE_MAX {
            return Err(format!("{} est trop gros", nom_de_base(voulu)));
        }
        let mut contenu = Vec::with_capacity(entree.size() as usize);
        entree.take(POLICE_MAX).read_to_end(&mut contenu).map_err(|e| format!("lecture de {} : {e}", nom_de_base(voulu)))?;
        sortie.push((nom_de_base(voulu).to_string(), contenu));
    }
    Ok(sortie)
}

fn dossier_des_polices() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(r"Microsoft\Windows\Fonts"))
}

/// « IntelOneMono-Bold.ttf » → « IntelOneMono-Bold (TrueType) » : l'étiquette de la valeur de registre.
/// Windows lit le vrai nom de la famille dans le fichier ; celle-ci n'est qu'un identifiant unique. PURE.
fn etiquette_du_registre(nom_de_fichier: &str) -> String {
    format!("{} (TrueType)", nom_de_fichier.trim_end_matches(".ttf"))
}

fn poser_la_police(dossier: &std::path::Path, nom: &str, contenu: &[u8]) -> Result<(), String> {
    let chemin = dossier.join(nom);
    std::fs::write(&chemin, contenu).map_err(|e| format!("écriture de {nom} : {e}"))?;
    let ok = crate::win32::registry_util::write_string_value(
        HKEY_CURRENT_USER,
        CLE_REGISTRE,
        &etiquette_du_registre(nom),
        &chemin.to_string_lossy(),
    );
    if !ok {
        return Err(format!("{nom} : inscription dans le registre impossible"));
    }
    Ok(())
}

/// Rend la police visible tout de suite : GDI la charge, et les programmes ouverts sont prévenus.
fn prevenir_windows(chemins: &[PathBuf]) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::AddFontResourceW;
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_FONTCHANGE};
    for chemin in chemins {
        unsafe {
            AddFontResourceW(&HSTRING::from(chemin.to_string_lossy().as_ref()));
        }
    }
    unsafe {
        // Avec délai : un programme figé ne doit pas bloquer ce fil.
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entrees: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tampon = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut tampon);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (nom, contenu) in entrees {
                zip.start_file(*nom, options).unwrap();
                zip.write_all(contenu).unwrap();
            }
            zip.finish().unwrap();
        }
        tampon.into_inner()
    }

    fn hex_valide(s: &str) -> bool {
        s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }

    /// ⛔ Une ligne mal formée de la table ne doit pas arriver jusqu'à l'utilisateur : empreinte de la
    /// mauvaise forme, adresse non HTTPS de l'hôte attendu, chemin qui sort de son dossier, identifiant
    /// en double, ou nom de fichier qui n'est pas une police.
    #[test]
    fn la_table_est_coherente() {
        let mut ids = std::collections::BTreeSet::new();
        for p in POLICES {
            assert!(ids.insert(p.id), "identifiant en double : {}", p.id);
            assert!(p.id.chars().all(|c| c.is_ascii_lowercase()), "{}", p.id);
            assert!(crate::ui::style::police_valide(p.famille), "{}", p.famille);
            let adresses: Vec<(&str, &str)> = match &p.source {
                Source::Archive { url, sha256, fichiers } => {
                    assert!(!fichiers.is_empty(), "{} : aucun fichier", p.id);
                    for f in *fichiers {
                        assert!(f.ends_with(".ttf") && !f.contains("..") && !f.starts_with('/') && !f.contains('\\'), "{f}");
                    }
                    vec![(url, sha256)]
                }
                Source::Fichiers(l) => {
                    assert!(!l.is_empty());
                    for (u, _) in *l {
                        assert!(u.ends_with(".ttf"), "{u}");
                    }
                    l.to_vec()
                }
            };
            for (url, sha) in adresses {
                assert!(hex_valide(sha), "{} : empreinte mal formée", p.id);
                assert!(
                    url.starts_with("https://github.com/") || url.starts_with("https://raw.githubusercontent.com/"),
                    "{} : adresse hors de GitHub : {url}",
                    p.id
                );
            }
        }
        assert_eq!(POLICES.len(), 8);
    }

    #[test]
    fn l_extraction_ne_prend_que_les_fichiers_voulus_sous_leur_nom_de_base() {
        let zip = archive(&[("d/", b""), ("d/ttf/A-Regular.ttf", b"AAAA"), ("d/ttf/A-Bold.ttf", b"BBBB"), ("d/evil.exe", b"MZ")]);
        let f = extraire(&zip, &["d/ttf/A-Regular.ttf", "d/ttf/A-Bold.ttf"]).unwrap();
        assert_eq!(f, vec![("A-Regular.ttf".to_string(), b"AAAA".to_vec()), ("A-Bold.ttf".to_string(), b"BBBB".to_vec())]);
        let manque = extraire(&zip, &["d/ttf/A-Regular.ttf", "d/ttf/A-Italic.ttf"]).unwrap_err();
        assert!(manque.contains("A-Italic.ttf"), "{manque}");
        assert!(extraire(b"pas une archive", &["x.ttf"]).is_err());
    }

    /// ⛔ L'empreinte est la barrière : un contenu quelconque, même bien formé, ne s'installe pas.
    #[test]
    fn un_contenu_dont_l_empreinte_differe_est_refuse() {
        let e = verifier_l_empreinte(b"AAAA", "00").unwrap_err();
        assert!(e.contains("rien n'a été installé"), "{e}");
        // SHA-256("") — l'empreinte connue du contenu vide, en minuscules puis en majuscules.
        let vide = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert!(verifier_l_empreinte(b"", vide).is_ok());
        assert!(verifier_l_empreinte(b"", &vide.to_uppercase()).is_ok());
        assert!(verifier_l_empreinte(b"x", vide).is_err());
    }

    #[test]
    fn la_presence_ignore_la_casse_et_distingue_les_familles() {
        let liste = ["Segoe UI".to_string(), "intel one mono".to_string()];
        assert!(est_presente("Intel One Mono", &liste));
        assert!(!est_presente("Intel One Mono", &["Intel One Mono Light".to_string()]), "une autre famille n'est pas celle-ci");
        assert!(!est_presente("Hack", &[]));
    }

    #[test]
    fn l_etiquette_du_registre_est_unique_par_fichier() {
        assert_eq!(etiquette_du_registre("IntelOneMono-BoldItalic.ttf"), "IntelOneMono-BoldItalic (TrueType)");
        assert_ne!(etiquette_du_registre("Hack-Bold.ttf"), etiquette_du_registre("Hack-Regular.ttf"));
    }

    #[test]
    fn un_identifiant_inconnu_ne_lance_rien() {
        lancer("../../etc");
        lancer("");
        assert!(etats().is_empty(), "aucun état ne doit apparaître pour un identifiant inconnu");
    }

    #[test]
    fn l_etat_liste_toutes_les_polices() {
        let v = etat_json();
        let l = v.as_array().unwrap();
        assert_eq!(l.len(), POLICES.len());
        assert!(l.iter().all(|e| e["etat"] == "repos" || e["etat"] == "fait" || e["etat"] == "echec" || e["etat"] == "encours"));
    }
}
