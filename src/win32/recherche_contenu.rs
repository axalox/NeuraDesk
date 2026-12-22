//! **LA RECHERCHE DANS LE CONTENU DES FICHIERS** — l'onglet « Contenu » de la recherche (voir
//! `win32::cef_recherche`). Everything cherche les NOMS ; ici on lit les fichiers : texte (UTF-8,
//! UTF-16, BOM), Office Open XML (`.docx` `.xlsx` `.pptx`, des zip), et PDF / vieux Office par les
//! filtres de Windows (`win32::recherche_filtre`).
//!
//! Idée et limites inspirées de WinRust (`text:phrase *.rs C:\dossier`, Apache-2.0).
//!
//! ⛔ **TOUT SE PASSE DANS UN SOUS-PROCESSUS** ([`DRAPEAU`]) : le dock est compilé en
//! `panic = "abort"` et chaque fichier lu est une donnée NON FIABLE (un zip ou un XML mal formé).
//! C'est le modèle de `decodeur_document`. Le sous-processus écrit des LIGNES JSON dans un
//! fichier temporaire, que le dock relit à chaque frame ([`EnCours::relever`]) ; fermer ou
//! relancer une recherche TUE le sous-processus (`Drop`), et l'objet job de
//! `cef_app::contain_child_processes` l'emporte si le dock s'arrête avant.
//!
//! Lignes écrites : `{"t":"p","lus":N}` (progression), `{"t":"h","chemin","ligne","extrait"}`
//! (une trouvaille), `{"t":"f","lus","trouves","tronque"}` (fin). Une sortie sans `f` = le
//! sous-processus est mort en route.
//!
//! ⚠️ **TOUT EST BORNÉ** : taille d'un fichier, nombre de fichiers, de trouvailles, durée.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::recherche_filtre;
use super::texte_fichier;

/// Le premier argument qui fait de l'exécutable une recherche de contenu.
pub const DRAPEAU: &str = "--chercher-contenu";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Un fichier plus gros n'est pas lu.
const TAILLE_MAX_FICHIER: u64 = 32 << 20;
/// Ce qu'on décompresse d'un document Office, toutes parties confondues (anti « bombe » zip).
const TEXTE_OFFICE_MAX: u64 = 32 << 20;
const FICHIERS_MAX: u64 = 300_000;
const TROUVAILLES_MAX: u64 = 500;
const TROUVAILLES_PAR_FICHIER: usize = 3;
const DUREE_MAX: Duration = Duration::from_secs(10 * 60);
const PROGRES_TOUS_LES: Duration = Duration::from_millis(300);
/// Largeur d'un extrait montré, en caractères.
const EXTRAIT_LARGEUR: usize = 200;
const EXTRAIT_AVANT: usize = 60;
/// Les dossiers qu'on ne descend jamais : du bruit, ou des milliers de petits fichiers.
///
/// `appdata` y est : depuis le dossier personnel, les caches des navigateurs et des éditeurs noieraient
/// les résultats (choisir un dossier DANS `AppData` fonctionne : seuls les sous-dossiers sont écartés).
const DOSSIERS_IGNORES: [&str; 7] = [".git", "node_modules", "target", "$recycle.bin", "system volume information", ".svn", "appdata"];
const EXTENSIONS_OFFICE: [&str; 3] = ["docx", "xlsx", "pptx"];

/// Ce que l'utilisateur demande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Demande {
    pub dossier: PathBuf,
    /// Vide : tous les types connus (texte, Office, PDF).
    pub extensions: Vec<String>,
    pub phrase: String,
}

/// « rs, .toml;md » → `["rs", "toml", "md"]` — PUR.
pub fn analyser_les_extensions(texte: &str) -> Vec<String> {
    texte
        .split([',', ';', ' '])
        .map(|e| e.trim().trim_start_matches(['*', '.']).to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .collect()
}

/// Les lignes qui contiennent `phrase_minuscule`, avec leur numéro (à partir de 1) et un extrait
/// centré sur la trouvaille — PUR. La casse est ignorée.
pub fn trouvailles(texte: &str, phrase_minuscule: &str, max: usize) -> Vec<(u32, String)> {
    let mut sortie = Vec::new();
    if phrase_minuscule.is_empty() {
        return sortie;
    }
    for (i, ligne) in texte.lines().enumerate() {
        let minuscule = ligne.to_lowercase();
        let Some(position) = minuscule.find(phrase_minuscule) else { continue };
        let rang = minuscule[..position].chars().count();
        sortie.push((i as u32 + 1, extrait(ligne, rang)));
        if sortie.len() >= max {
            break;
        }
    }
    sortie
}

/// Une fenêtre de `EXTRAIT_LARGEUR` caractères de `ligne`, qui commence un peu avant le rang
/// `rang` (en caractères) — PUR.
fn extrait(ligne: &str, rang: usize) -> String {
    let ligne = ligne.trim();
    let debut = rang.saturating_sub(EXTRAIT_AVANT + (ligne.len() - ligne.trim_start().len()));
    let total = ligne.chars().count();
    let debut = debut.min(total.saturating_sub(1));
    let fenetre: String = ligne.chars().skip(debut).take(EXTRAIT_LARGEUR).collect();
    let mut texte = String::new();
    if debut > 0 {
        texte.push('…');
    }
    texte.push_str(&fenetre);
    if debut + EXTRAIT_LARGEUR < total {
        texte.push('…');
    }
    texte
}

/// Le texte d'un `.docx` / `.xlsx` / `.pptx` — PUR. `None` : pas une archive lisible.
pub fn texte_office(octets: &[u8]) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(octets)).ok()?;
    let mut sortie = String::new();
    let mut reste = TEXTE_OFFICE_MAX;
    for i in 0..archive.len() {
        let Ok(entree) = archive.by_index(i) else { continue };
        let Ok(nom) = entree.name().map(|n| n.to_string()) else { continue };
        let voulu = nom == "word/document.xml" || nom == "xl/sharedStrings.xml" || (nom.starts_with("ppt/slides/slide") && nom.ends_with(".xml"));
        if !voulu {
            continue;
        }
        let mut xml = Vec::new();
        // `take` : la taille déclarée par l'archive peut mentir.
        if entree.take(reste).read_to_end(&mut xml).is_err() {
            continue;
        }
        reste = reste.saturating_sub(xml.len() as u64);
        if let Ok(texte) = std::str::from_utf8(&xml) {
            ajouter_le_texte_xml(texte, &mut sortie);
        }
        if reste == 0 {
            break;
        }
    }
    Some(sortie)
}

/// Le texte d'un morceau de XML Office : une ligne par paragraphe (`p`), cellule (`si`) ou saut.
fn ajouter_le_texte_xml(xml: &str, sortie: &mut String) {
    let Ok(document) = roxmltree::Document::parse(xml) else { return };
    for noeud in document.descendants() {
        if noeud.is_text() {
            sortie.push_str(noeud.text().unwrap_or(""));
        } else if noeud.is_element() && matches!(noeud.tag_name().name(), "p" | "si" | "br") {
            sortie.push('\n');
        }
    }
}

/// Le texte d'un fichier brut, ou `None` s'il est binaire — PUR.
pub fn texte_brut(octets: &[u8]) -> Option<String> {
    let a_un_bom_utf16 = octets.starts_with(&[0xFF, 0xFE]) || octets.starts_with(&[0xFE, 0xFF]);
    if !a_un_bom_utf16 && octets[..octets.len().min(8192)].contains(&0) {
        return None;
    }
    Some(texte_fichier::decoder(octets).0)
}

/// Vrai si l'élément n'est PAS sur le disque (OneDrive « fichiers à la demande », archivage) : le
/// lire le TÉLÉCHARGERAIT. Depuis le dossier personnel, une recherche sans cette garde rapatrierait
/// tout OneDrive. Les attributs viennent de l'énumération du dossier : les lire ne télécharge rien — PUR.
pub fn est_dans_le_nuage(attributs: u32) -> bool {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};
    attributs & (FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0) != 0
}

fn est_a_lire(extension: &str, voulues: &HashSet<String>) -> bool {
    if voulues.is_empty() {
        return (!extension.is_empty() && texte_fichier::est_un_texte(extension))
            || EXTENSIONS_OFFICE.contains(&extension)
            || recherche_filtre::est_filtre(extension);
    }
    voulues.contains(extension)
}

/// Le texte du fichier, d'après son extension. `None` : binaire ou illisible.
fn lire_le_texte(chemin: &Path, extension: &str) -> Option<String> {
    if recherche_filtre::est_filtre(extension) {
        return recherche_filtre::lire_a_part(chemin);
    }
    let octets = std::fs::read(chemin).ok()?;
    if EXTENSIONS_OFFICE.contains(&extension) {
        return texte_office(&octets);
    }
    texte_brut(&octets)
}

// ---------------------------------------------------------------------------
// LE SOUS-PROCESSUS
// ---------------------------------------------------------------------------

/// À appeler EN TÊTE de `main()` : si le processus a été lancé en recherche, la fait et SORT.
/// Arguments : `<sortie> <dossier> <extensions> <phrase>`.
pub fn executer_si_demande() {
    let arguments: Vec<_> = std::env::args_os().collect();
    if arguments.get(1).is_none_or(|a| a != DRAPEAU) {
        return;
    }
    let (Some(sortie), Some(dossier), Some(extensions), Some(phrase)) = (arguments.get(2), arguments.get(3), arguments.get(4), arguments.get(5)) else {
        std::process::exit(2);
    };
    let demande = Demande {
        dossier: PathBuf::from(dossier),
        extensions: analyser_les_extensions(&extensions.to_string_lossy()),
        phrase: phrase.to_string_lossy().into_owned(),
    };
    let Ok(mut fichier) = std::fs::File::create(sortie) else { std::process::exit(1) };
    chercher(&demande, &mut |ligne| {
        let _ = writeln!(fichier, "{ligne}");
        let _ = fichier.flush();
    });
    std::process::exit(0);
}

/// Parcourt le dossier et rend chaque événement à `emettre`.
fn chercher(demande: &Demande, emettre: &mut dyn FnMut(Value)) {
    let phrase = demande.phrase.to_lowercase();
    let voulues: HashSet<String> = demande.extensions.iter().cloned().collect();
    let debut = Instant::now();
    let mut derniere_progression = Instant::now();
    let (mut lus, mut trouves, mut tronque) = (0u64, 0u64, false);
    let mut a_visiter = vec![demande.dossier.clone()];
    'parcours: while let Some(dossier) = a_visiter.pop() {
        let Ok(entrees) = std::fs::read_dir(&dossier) else { continue };
        for entree in entrees.flatten() {
            if debut.elapsed() > DUREE_MAX || lus >= FICHIERS_MAX || trouves >= TROUVAILLES_MAX {
                tronque = true;
                break 'parcours;
            }
            let Ok(genre) = entree.file_type() else { continue };
            let Ok(metadonnees) = entree.metadata() else { continue };
            // Ni fichier ni dossier à télécharger (voir `est_dans_le_nuage`).
            if est_dans_le_nuage(metadonnees.file_attributes()) {
                continue;
            }
            // Ni lien ni jonction : on ne sort pas du dossier demandé, et on ne boucle pas.
            if genre.is_symlink() {
                continue;
            }
            let chemin = entree.path();
            if genre.is_dir() {
                let nom = entree.file_name().to_string_lossy().to_lowercase();
                if !DOSSIERS_IGNORES.contains(&nom.as_str()) {
                    a_visiter.push(chemin);
                }
                continue;
            }
            let extension = chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !est_a_lire(&extension, &voulues) || metadonnees.len() > TAILLE_MAX_FICHIER {
                continue;
            }
            lus += 1;
            if derniere_progression.elapsed() >= PROGRES_TOUS_LES {
                derniere_progression = Instant::now();
                emettre(json!({ "t": "p", "lus": lus }));
            }
            let Some(texte) = lire_le_texte(&chemin, &extension) else { continue };
            for (ligne, extrait) in trouvailles(&texte, &phrase, TROUVAILLES_PAR_FICHIER) {
                trouves += 1;
                emettre(json!({ "t": "h", "chemin": chemin.to_string_lossy(), "ligne": ligne, "extrait": extrait }));
            }
        }
    }
    emettre(json!({ "t": "f", "lus": lus, "trouves": trouves, "tronque": tronque }));
}

// ---------------------------------------------------------------------------
// LE DOCK
// ---------------------------------------------------------------------------

static COMPTEUR: AtomicU32 = AtomicU32::new(0);

/// Une recherche lancée. La laisser tomber la TUE.
pub struct EnCours {
    enfant: Child,
    sortie: PathBuf,
    lu: u64,
    reste: Vec<u8>,
    fini: bool,
}

/// Lance la recherche dans un sous-processus.
pub fn lancer(demande: &Demande) -> Result<EnCours, String> {
    if demande.phrase.trim().is_empty() {
        return Err("Tapez ce que vous cherchez dans les fichiers.".into());
    }
    if !demande.dossier.is_dir() {
        return Err(format!("Dossier introuvable : {}", demande.dossier.display()));
    }
    let exe = std::env::current_exe().map_err(|e| format!("exécutable introuvable : {e}"))?;
    let sortie = std::env::temp_dir().join(format!("neuradesk-contenu-{}-{}.jsonl", std::process::id(), COMPTEUR.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&sortie);
    let enfant = Command::new(exe)
        .arg(DRAPEAU)
        .arg(&sortie)
        .arg(&demande.dossier)
        .arg(demande.extensions.join(","))
        .arg(demande.phrase.trim())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("recherche non lancée : {e}"))?;
    Ok(EnCours { enfant, sortie, lu: 0, reste: Vec::new(), fini: false })
}

impl EnCours {
    /// Les événements arrivés depuis le dernier appel, et `true` quand la recherche est finie
    /// (le dernier événement est alors un `f`, ou un `e` si le sous-processus est mort).
    pub fn relever(&mut self) -> (Vec<Value>, bool) {
        if self.fini {
            return (Vec::new(), true);
        }
        // L'état du sous-processus se lit AVANT le fichier : ce qu'il a écrit avant de sortir
        // est alors forcément dans ce qu'on lit ensuite.
        let sorti = !matches!(self.enfant.try_wait(), Ok(None));
        let mut evenements = self.lire_les_nouvelles_lignes();
        if sorti {
            self.fini = true;
            if !evenements.iter().any(|e| e["t"] == "f") {
                evenements.push(json!({ "t": "e", "message": "La recherche s'est arrêtée avant la fin (un fichier illisible ?)." }));
            }
        }
        (evenements, self.fini)
    }

    fn lire_les_nouvelles_lignes(&mut self) -> Vec<Value> {
        let Ok(mut fichier) = std::fs::File::open(&self.sortie) else { return Vec::new() };
        if fichier.seek(SeekFrom::Start(self.lu)).is_err() {
            return Vec::new();
        }
        let mut nouveaux = Vec::new();
        if fichier.read_to_end(&mut nouveaux).is_err() {
            return Vec::new();
        }
        self.lu += nouveaux.len() as u64;
        self.reste.extend_from_slice(&nouveaux);
        let mut evenements = Vec::new();
        // Seules les lignes COMPLÈTES comptent : la dernière peut être à moitié écrite.
        while let Some(fin) = self.reste.iter().position(|&o| o == b'\n') {
            let ligne: Vec<u8> = self.reste.drain(..=fin).collect();
            if let Ok(v) = serde_json::from_slice::<Value>(&ligne) {
                evenements.push(v);
            }
        }
        evenements
    }
}

impl Drop for EnCours {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
        let _ = std::fs::remove_file(&self.sortie);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn les_extensions_se_nettoient() {
        assert_eq!(analyser_les_extensions("rs, .TOML;*.md"), ["rs", "toml", "md"]);
        assert!(analyser_les_extensions("  , ;").is_empty());
    }

    #[test]
    fn une_trouvaille_donne_son_numero_de_ligne_sans_tenir_compte_de_la_casse() {
        let texte = "premier\nLe Mot-Clé est ici\nrien\nencore le mot-clé\n";
        let t = trouvailles(texte, "mot-clé", 10);
        assert_eq!(t.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(t[0].1, "Le Mot-Clé est ici");
        assert_eq!(trouvailles(texte, "mot-clé", 1).len(), 1, "borne par fichier");
        assert!(trouvailles(texte, "", 10).is_empty());
    }

    #[test]
    fn un_extrait_long_est_centre_sur_la_trouvaille() {
        let ligne = format!("{} AIGUILLE {}", "a".repeat(500), "b".repeat(500));
        let t = trouvailles(&ligne, "aiguille", 1);
        assert!(t[0].1.contains("AIGUILLE"), "{}", t[0].1);
        assert!(t[0].1.starts_with('…') && t[0].1.ends_with('…'));
        assert!(t[0].1.chars().count() <= EXTRAIT_LARGEUR + 2);
    }

    #[test]
    fn un_extrait_ne_coupe_pas_un_caractere_en_deux() {
        let ligne = format!("{}é cible {}", "à".repeat(300), "ü".repeat(300));
        let t = trouvailles(&ligne, "cible", 1);
        assert!(t[0].1.contains("cible"));
    }

    fn archive(nom: &str, corps: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(nom, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(corps.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn un_docx_donne_ses_mots_meme_coupes_en_plusieurs_morceaux() {
        let docx = archive("word/document.xml", r#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Rap</w:t></w:r><w:r><w:t>port &amp; bilan</w:t></w:r></w:p><w:p><w:r><w:t>Seconde</w:t></w:r></w:p></w:body></w:document>"#);
        let texte = texte_office(&docx).unwrap();
        assert_eq!(trouvailles(&texte, "rapport & bilan", 5).len(), 1);
        assert_eq!(trouvailles(&texte, "seconde", 5)[0].0, 3, "un paragraphe = une ligne");
    }

    #[test]
    fn un_xlsx_donne_ses_cellules_et_une_archive_corrompue_est_refusee() {
        let xlsx = archive("xl/sharedStrings.xml", r#"<sst xmlns="x"><si><t>alpha</t></si><si><t>beta</t></si></sst>"#);
        let texte = texte_office(&xlsx).unwrap();
        assert!(texte.contains("alpha") && texte.contains("beta"));
        assert_eq!(texte_office(b"pas une archive"), None);
        assert_eq!(texte_office(&xlsx[..xlsx.len() / 2]), None);
        let xml_casse = archive("word/document.xml", "<w:p><w:t>oups");
        assert_eq!(texte_office(&xml_casse).unwrap(), "", "un XML cassé ne plante pas");
    }

    #[test]
    fn un_element_a_telecharger_n_est_jamais_lu() {
        // OFFLINE 0x1000, RECALL_ON_OPEN 0x40000, RECALL_ON_DATA_ACCESS 0x400000 : les marques d'OneDrive.
        assert!(est_dans_le_nuage(0x1000) && est_dans_le_nuage(0x40000) && est_dans_le_nuage(0x400000 | 0x20));
        assert!(!est_dans_le_nuage(0x20), "ARCHIVE seul : un fichier ordinaire");
        assert!(!est_dans_le_nuage(0x10), "DIRECTORY seul");
    }

    #[test]
    fn un_binaire_est_ecarte_et_l_utf16_lu() {
        assert_eq!(texte_brut(b"MZ\x90\0\x03\0\0\0"), None);
        assert_eq!(texte_brut(b"\xff\xfeH\0i\0").as_deref(), Some("Hi"));
        assert_eq!(texte_brut("déjà".as_bytes()).as_deref(), Some("déjà"));
    }

    #[test]
    fn la_recherche_parcourt_un_dossier_et_respecte_les_filtres() {
        let racine = std::env::temp_dir().join(format!("nd-contenu-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(racine.join("sous")).unwrap();
        std::fs::create_dir_all(racine.join("node_modules")).unwrap();
        std::fs::write(racine.join("a.txt"), "ligne un\nle TRÉSOR est ici\n").unwrap();
        std::fs::write(racine.join("sous").join("b.rs"), "// trésor caché\n").unwrap();
        std::fs::write(racine.join("node_modules").join("c.txt"), "trésor ignoré").unwrap();
        std::fs::write(racine.join("d.bin"), b"tr\xc3\xa9sor\0\0").unwrap();
        std::fs::write(racine.join("e.docx"), archive("word/document.xml", r#"<w:p xmlns:w="x"><w:t>un trésor</w:t></w:p>"#)).unwrap();

        let lancer = |extensions: &str| {
            let mut evenements = Vec::new();
            let demande = Demande { dossier: racine.clone(), extensions: analyser_les_extensions(extensions), phrase: "trésor".into() };
            chercher(&demande, &mut |e| evenements.push(e));
            evenements
        };
        let chemins = |evenements: &[Value]| -> Vec<String> {
            let mut c: Vec<String> = evenements
                .iter()
                .filter(|e| e["t"] == "h")
                .map(|e| Path::new(e["chemin"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            c.sort();
            c
        };
        let tout = lancer("");
        assert_eq!(chemins(&tout), ["a.txt", "b.rs", "e.docx"], "ni node_modules, ni le binaire");
        assert_eq!(tout.last().unwrap()["t"], "f");
        assert_eq!(chemins(&lancer("rs")), ["b.rs"]);
        let _ = std::fs::remove_dir_all(&racine);
    }

    #[test]
    fn le_suivi_ne_lit_que_les_lignes_completes() {
        let sortie = std::env::temp_dir().join(format!("nd-suivi-test-{}.jsonl", std::process::id()));
        std::fs::write(&sortie, "{\"t\":\"p\",\"lus\":1}\n{\"t\":\"h\",\"ch").unwrap();
        let enfant = Command::new("cmd").args(["/c", "exit 0"]).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
        let mut en_cours = EnCours { enfant, sortie: sortie.clone(), lu: 0, reste: Vec::new(), fini: false };
        let lignes = en_cours.lire_les_nouvelles_lignes();
        assert_eq!(lignes.len(), 1, "la ligne coupée attend");
        let mut f = std::fs::OpenOptions::new().append(true).open(&sortie).unwrap();
        f.write_all(b"emin\":\"x\"}\n").unwrap();
        let lignes = en_cours.lire_les_nouvelles_lignes();
        assert_eq!(lignes.len(), 1);
        assert_eq!(lignes[0]["chemin"], "x");
    }

    #[test]
    fn une_recherche_sans_phrase_ou_sans_dossier_est_refusee() {
        let base = Demande { dossier: std::env::temp_dir(), extensions: vec![], phrase: "  ".into() };
        assert!(lancer(&base).is_err());
        let sans_dossier = Demande { dossier: PathBuf::from(r"Z:\n\existe\pas"), phrase: "x".into(), ..base };
        assert!(lancer(&sans_dossier).err().unwrap().contains("introuvable"));
    }
}
