//! **L'INDEX DU TEXTE DES IMAGES** (captures d'écran surtout) : retrouver une image par un mot
//! qu'on y a lu. Idée inspirée de Seek (MIT), réécrite à notre façon.
//!
//! ⛔ **L'OCR SE FAIT DANS UN SOUS-PROCESSUS** ([`DRAPEAU`]) en priorité basse : le dock est en
//! `panic = "abort"` et chaque image est une donnée NON FIABLE (modèle de `recherche_contenu`).
//!
//! ⛔ **DÉSACTIVÉ PAR DÉFAUT**, et l'index contient le TEXTE DES CAPTURES : il reste local, à ne
//! mettre dans aucune synchro ni sauvegarde.
//! Les images OneDrive non téléchargées ne sont jamais ouvertes. Une image écartée (icône, trop
//! grande, indécodable) est notée avec un texte vide, pour ne pas être relue à chaque passage.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use unicode_normalization::char::{decompose_canonical, is_combining_mark};
use windows::Media::Ocr::OcrEngine;

use super::recherche_contenu::est_dans_le_nuage;

/// Le premier argument qui fait de l'exécutable un indexeur d'images.
pub const DRAPEAU: &str = "--indexer-images";

const FICHIER_ACTIF: &str = "index_images.actif";
const FICHIER_INDEX: &str = "index_images.jsonl";
const FICHIER_TEMPORAIRE: &str = "index_images.jsonl.partiel";
const FICHIER_MARQUEUR: &str = "index_images.encours.partiel";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const TAILLE_MAX_FICHIER: u64 = 32 << 20;
const IMAGES_MAX: usize = 20_000;
const ELEMENTS_VUS_MAX: usize = 200_000;
const PROFONDEUR_MAX: usize = 8;
/// Une passe s'arrête là ; la suivante reprend, les images déjà lues n'étant pas relues.
const DUREE_MAX: Duration = Duration::from_secs(10 * 60);
const SAUVEGARDE_TOUTES_LES: Duration = Duration::from_secs(30);
/// Une image sur laquelle le sous-processus est mort deux fois n'est plus tentée.
const TENTATIVES_MAX: u32 = 2;
const TEXTE_MAX: usize = 20_000;
const EXTRAIT_LARGEUR: usize = 160;
const EXTRAIT_AVANT: usize = 50;
const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "webp"];
const DOSSIERS_IGNORES: [&str; 10] = [".git", ".svn", "node_modules", "target", "$recycle.bin", "system volume information", "appdata", "cache", ".cache", ".thumbnails"];

/// Une image vue sur le disque (métadonnées seules : rien n'a été ouvert).
#[derive(Clone, Debug, PartialEq)]
struct Image {
    chemin: PathBuf,
    date: u64,
    taille: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct Entree {
    image: Image,
    texte: String,
}

/// Un résultat de [`chercher`].
#[derive(Clone, Debug, PartialEq)]
pub struct Trouvaille {
    pub chemin: PathBuf,
    pub extrait: String,
}

fn fichier(nom: &str) -> Option<PathBuf> {
    crate::config::config_path(nom)
}

pub fn est_active() -> bool {
    fichier(FICHIER_ACTIF).is_some_and(|f| f.is_file())
}

/// Pose ou retire le drapeau. Désactiver n'efface pas l'index : voir [`effacer`].
pub fn activer(actif: bool) -> std::io::Result<()> {
    let drapeau = fichier(FICHIER_ACTIF).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    if !actif {
        return supprimer(&drapeau);
    }
    if let Some(dossier) = drapeau.parent() {
        std::fs::create_dir_all(dossier)?;
    }
    std::fs::write(drapeau, b"")
}

/// Supprime l'index. Laisser tomber l'[`Indexation`] en cours AVANT, sinon elle le récrit.
pub fn effacer() -> std::io::Result<()> {
    for nom in [FICHIER_INDEX, FICHIER_TEMPORAIRE, FICHIER_MARQUEUR] {
        if let Some(chemin) = fichier(nom) {
            supprimer(&chemin)?;
        }
    }
    Ok(())
}

fn supprimer(chemin: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(chemin) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// --- Fonctions pures ---------------------------------------------------------
fn est_une_image(chemin: &Path) -> bool {
    chemin.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn est_une_icone(largeur: u32, hauteur: u32) -> bool {
    hauteur < 12 || largeur < 24 || (largeur == hauteur && largeur <= 256)
}

/// Minuscule et sans accent ; `None` pour un accent combinant isolé.
fn plier_caractere(c: char) -> Option<char> {
    let mut base = None;
    decompose_canonical(c, |d| {
        if base.is_none() && !is_combining_mark(d) {
            base = Some(d);
        }
    });
    base.map(|b| b.to_lowercase().next().unwrap_or(b))
}

fn plier(texte: &str) -> String {
    texte.chars().filter_map(plier_caractere).collect()
}

/// Tous les mots (déjà pliés) sont dans le texte (déjà plié).
fn correspond(texte_plie: &str, mots: &[String]) -> bool {
    !mots.is_empty() && mots.iter().all(|m| texte_plie.contains(m.as_str()))
}

/// Une fenêtre du texte, sur une ligne, autour de la première trouvaille de `mot` (plié).
fn extrait(texte: &str, mot: &str) -> String {
    let ligne: Vec<char> = texte.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    // Chaque caractère plié garde son rang dans l'original.
    let (rangs, plie): (Vec<usize>, String) = ligne.iter().enumerate().filter_map(|(i, &c)| Some((i, plier_caractere(c)?))).unzip();
    let rang = plie.find(mot).and_then(|p| rangs.get(plie[..p].chars().count()).copied()).unwrap_or(0);
    let debut = rang.saturating_sub(EXTRAIT_AVANT);
    let fin = (debut + EXTRAIT_LARGEUR).min(ligne.len());
    let avant = if debut > 0 { "…" } else { "" };
    let apres = if fin < ligne.len() { "…" } else { "" };
    format!("{avant}{}{apres}", ligne[debut..fin].iter().collect::<String>())
}

/// Les images nouvelles ou modifiées (date ou taille), les plus récentes d'abord.
fn a_relire(images: &[Image], connues: &HashMap<PathBuf, Entree>) -> Vec<Image> {
    let mut choix: Vec<Image> = images.iter().filter(|i| connues.get(&i.chemin).is_none_or(|e| e.image != **i)).cloned().collect();
    choix.sort_by(|a, b| b.date.cmp(&a.date));
    choix
}

fn vers_ligne(e: &Entree) -> String {
    json!({ "chemin": e.image.chemin.to_string_lossy(), "date": e.image.date, "taille": e.image.taille, "texte": e.texte }).to_string()
}

fn depuis_ligne(ligne: &str) -> Option<Entree> {
    let v: Value = serde_json::from_str(ligne).ok()?;
    let image = Image { chemin: PathBuf::from(v["chemin"].as_str()?), date: v["date"].as_u64()?, taille: v["taille"].as_u64()? };
    Some(Entree { image, texte: v["texte"].as_str()?.to_string() })
}

// --- Le disque ---------------------------------------------------------------
/// Une ligne abîmée est ignorée : l'image correspondante sera simplement relue.
type Cache = (Option<std::time::SystemTime>, Vec<(Entree, String)>);

thread_local! {
    /// L'index relu seulement quand le fichier a changé, avec le texte déjà plié : relire et plier
    /// des milliers de captures à chaque frappe figerait le dock.
    static CACHE: std::cell::RefCell<Cache> = const { std::cell::RefCell::new((None, Vec::new())) };
}

fn avec_le_cache<R>(f: impl FnOnce(&[(Entree, String)]) -> R) -> R {
    let date = fichier(FICHIER_INDEX).and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if date.is_none() || c.0 != date {
            let mut entrees: Vec<Entree> = charger().into_values().collect();
            entrees.sort_by(|a, b| b.image.date.cmp(&a.image.date));
            let plies = entrees.into_iter().map(|e| { let plie = plier(&e.texte); (e, plie) }).collect();
            *c = (date, plies);
        }
        f(&c.1)
    })
}

fn charger() -> HashMap<PathBuf, Entree> {
    let Some(Ok(index)) = fichier(FICHIER_INDEX).map(std::fs::File::open) else { return HashMap::new() };
    std::io::BufReader::new(index)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| depuis_ligne(&l))
        .map(|e| (e.image.chemin.clone(), e))
        .collect()
}

/// Écriture atomique : fichier temporaire puis renommage.
fn sauvegarder(entrees: &HashMap<PathBuf, Entree>) -> std::io::Result<()> {
    let (Some(temporaire), Some(index)) = (fichier(FICHIER_TEMPORAIRE), fichier(FICHIER_INDEX)) else { return Ok(()) };
    let mut sortie = std::io::BufWriter::new(std::fs::File::create(&temporaire)?);
    for entree in entrees.values() {
        writeln!(sortie, "{}", vers_ligne(entree))?;
    }
    sortie.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(temporaire, index)
}

/// Images, Captures d'écran, Vidéos\Captures, Bureau, Téléchargements — par le shell, qui suit
/// la redirection vers OneDrive.
fn racines() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Screenshots, FOLDERID_Videos};
    let connu = crate::win32::ssh::local::dossier_connu;
    let mut racines: Vec<PathBuf> = [&FOLDERID_Screenshots, &FOLDERID_Pictures, &FOLDERID_Desktop, &FOLDERID_Downloads].into_iter().filter_map(connu).collect();
    racines.extend(connu(&FOLDERID_Videos).map(|v| v.join("Captures")));
    racines
}

/// Énumère les images sans en ouvrir aucune, dans les bornes.
fn lister(racines: Vec<PathBuf>, debut: Instant) -> Vec<Image> {
    let mut images = HashMap::new();
    let mut a_visiter: Vec<(PathBuf, usize)> = racines.into_iter().rev().map(|r| (r, 0)).collect();
    let mut vus = 0;
    while let Some((dossier, profondeur)) = a_visiter.pop() {
        if vus >= ELEMENTS_VUS_MAX || debut.elapsed() > DUREE_MAX {
            break;
        }
        let Ok(entrees) = std::fs::read_dir(&dossier) else { continue };
        for entree in entrees.flatten() {
            vus += 1;
            let (Ok(genre), Ok(meta)) = (entree.file_type(), entree.metadata()) else { continue };
            // `is_symlink` couvre liens et jonctions. Tester l'attribut « point d'analyse » brut
            // écarterait aussi les dossiers OneDrive ordinaires.
            if genre.is_symlink() || est_dans_le_nuage(meta.file_attributes()) {
                continue;
            }
            let chemin = entree.path();
            if genre.is_dir() {
                let nom = entree.file_name().to_string_lossy().to_lowercase();
                if profondeur < PROFONDEUR_MAX && !DOSSIERS_IGNORES.contains(&nom.as_str()) {
                    a_visiter.push((chemin, profondeur + 1));
                }
            } else if est_une_image(&chemin) && meta.len() <= TAILLE_MAX_FICHIER {
                images.insert(chemin.clone(), Image { chemin, date: meta.last_write_time(), taille: meta.len() });
            }
        }
    }
    let mut images: Vec<Image> = images.into_values().collect();
    images.sort_by(|a, b| b.date.cmp(&a.date));
    images.truncate(IMAGES_MAX);
    images
}

// --- Le sous-processus -------------------------------------------------------
/// Le texte d'une image. `None` : fichier illisible pour l'instant (à retenter).
fn lire_le_texte(chemin: &Path, moteur: &OcrEngine) -> Option<String> {
    let octets = std::fs::read(chemin).ok()?;
    Some(reconnaitre(&octets, moteur).unwrap_or_default())
}

fn reconnaitre(octets: &[u8], moteur: &OcrEngine) -> Option<String> {
    let mut lignes = lignes_de(octets, moteur)?;
    // Trois relectures pour ce que la première manque : texte pâle ou posé sur une image.
    for variante in variantes(octets) {
        for ligne in lignes_de(&variante, moteur).unwrap_or_default() {
            if !lignes.contains(&ligne) {
                lignes.push(ligne);
            }
        }
    }
    Some(lignes.join("\n").chars().take(TEXTE_MAX).collect())
}

fn lignes_de(octets: &[u8], moteur: &OcrEngine) -> Option<Vec<String>> {
    let bitmap = super::ocr::bitmap_depuis_octets(octets).ok()?;
    let largeur = u32::try_from(bitmap.PixelWidth().ok()?).ok()?;
    let hauteur = u32::try_from(bitmap.PixelHeight().ok()?).ok()?;
    let maximum = OcrEngine::MaxImageDimension().ok()?;
    if est_une_icone(largeur, hauteur) || largeur.max(hauteur) > maximum {
        return None;
    }
    let lignes = moteur.RecognizeAsync(&bitmap).and_then(|op| op.join()).ok()?.Lines().ok()?;
    Some((0..lignes.Size().ok()?).filter_map(|i| Some(lignes.GetAt(i).ok()?.Text().ok()?.to_string_lossy())).collect())
}

/// En gris, texte CLAIR seul, texte FONCÉ seul — les deux derniers rendus en noir sur blanc.
fn variantes(octets: &[u8]) -> Vec<Vec<u8>> {
    let Ok(image) = image::load_from_memory(octets) else { return Vec::new() };
    let gris = image.to_luma8();
    let seuil = |garde: fn(u8) -> bool| {
        image::GrayImage::from_fn(gris.width(), gris.height(), |x, y| image::Luma([if garde(gris.get_pixel(x, y).0[0]) { 0 } else { 255 }]))
    };
    [gris.clone(), seuil(|l| l > 200), seuil(|l| l < 80)]
        .into_iter()
        .filter_map(|variante| {
            let mut png = std::io::Cursor::new(Vec::new());
            variante.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Some(png.into_inner())
        })
        .collect()
}

/// Note l'image qu'on va lire ; rend `false` si elle a déjà tué trop de passes.
fn marquer(chemin: &Path, precedent: &str) -> bool {
    let Some(marqueur) = fichier(FICHIER_MARQUEUR) else { return true };
    let deja = tentatives(precedent, chemin);
    if deja >= TENTATIVES_MAX {
        return false;
    }
    // Un marqueur non écrit ne coûte que la protection contre une image qui tue.
    let _ = std::fs::write(marqueur, format!("{}\t{}", deja + 1, chemin.to_string_lossy()));
    true
}

fn tentatives(marqueur: &str, chemin: &Path) -> u32 {
    match marqueur.split_once('\t') {
        Some((n, lu)) if lu == chemin.to_string_lossy() => n.parse().unwrap_or(0),
        _ => 0,
    }
}

/// Une passe complète : retire les disparues, lit les nouvelles, sauvegarde au fil de l'eau.
fn indexer() -> Result<(), String> {
    let moteur = super::ocr::moteur_windows()?;
    let debut = Instant::now();
    let mut connues = charger();
    let images = lister(racines(), debut);
    // Les métadonnées seules : un fichier repassé « en ligne seulement » garde son texte.
    connues.retain(|chemin, _| std::fs::symlink_metadata(chemin).is_ok());
    let mut derniere = Instant::now();
    // Lu UNE fois (les images précédant la fautive l'écrasent).
    let precedent = fichier(FICHIER_MARQUEUR).and_then(|m| std::fs::read_to_string(m).ok()).unwrap_or_default();
    for image in a_relire(&images, &connues) {
        if debut.elapsed() > DUREE_MAX || !est_active() {
            break;
        }
        let permise = marquer(&image.chemin, &precedent);
        let texte = if permise { lire_le_texte(&image.chemin, &moteur) } else { Some(String::new()) };
        if let Some(marqueur) = fichier(FICHIER_MARQUEUR) {
            let _ = supprimer(&marqueur);
        }
        if let Some(texte) = texte {
            connues.insert(image.chemin.clone(), Entree { image, texte });
        }
        // Une image écartée est retenue tout de suite : une autre fautive l'effacerait du marqueur.
        if (!permise || derniere.elapsed() >= SAUVEGARDE_TOUTES_LES) && est_active() {
            sauvegarder(&connues).map_err(|e| format!("index non écrit : {e}"))?;
            derniere = Instant::now();
        }
    }
    if est_active() {
        sauvegarder(&connues).map_err(|e| format!("index non écrit : {e}"))?;
    }
    Ok(())
}

/// À appeler EN TÊTE de `main()` : si le processus a été lancé en indexeur, indexe et SORT.
pub fn executer_sous_processus() {
    if std::env::args_os().nth(1).is_none_or(|a| a != DRAPEAU) {
        return;
    }
    if !est_active() {
        std::process::exit(0);
    }
    // Un fil neuf : son appartement COM est à coup sûr MTA, où `join()` est permis.
    let resultat = std::thread::spawn(|| {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
            return Err("COM indisponible".to_string());
        }
        let resultat = indexer();
        unsafe { CoUninitialize() };
        resultat
    })
    .join();
    match resultat {
        Ok(Ok(())) => std::process::exit(0),
        Ok(Err(erreur)) => eprintln!("index des images : {erreur}"),
        Err(_) => eprintln!("index des images : le fil d'indexation s'est arrêté"),
    }
    std::process::exit(1);
}

// --- Le dock -----------------------------------------------------------------
/// Une indexation lancée. La laisser tomber la TUE.
pub struct Indexation {
    enfant: Child,
}

impl Indexation {
    /// `None` : désactivée, ou sous-processus impossible à lancer. N'en garder qu'UNE à la fois.
    pub fn lancer() -> Option<Indexation> {
        if !est_active() {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let enfant = Command::new(exe).arg(DRAPEAU).creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS).spawn();
        match enfant {
            Ok(enfant) => Some(Indexation { enfant }),
            Err(e) => {
                eprintln!("index des images non lancé : {e}");
                None
            }
        }
    }

    /// La passe s'est arrêtée sur une erreur (moteur de lecture de Windows absent, par exemple).
    pub fn a_echoue(&mut self) -> bool {
        matches!(self.enfant.try_wait(), Ok(Some(etat)) if !etat.success())
    }

    pub fn en_cours(&mut self) -> bool {
        matches!(self.enfant.try_wait(), Ok(None))
    }
}

impl Drop for Indexation {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

/// Les images dont le texte contient TOUS les mots de `phrase`, les plus récentes d'abord.
pub fn chercher(phrase: &str, limite: usize) -> Vec<Trouvaille> {
    let mots: Vec<String> = phrase.split_whitespace().map(plier).filter(|m| !m.is_empty()).collect();
    if mots.is_empty() || !est_active() {
        return Vec::new();
    }
    avec_le_cache(|entrees| {
        entrees
            .iter()
            .filter(|(e, plie)| correspond(plie, &mots) && e.image.chemin.is_file())
            .take(limite)
            .map(|(e, _)| Trouvaille { extrait: extrait(&e.texte, &mots[0]), chemin: e.image.chemin.clone() })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(chemin: &str, date: u64, taille: u64) -> Image {
        Image { chemin: PathBuf::from(chemin), date, taille }
    }

    #[test]
    fn le_filtre_garde_les_images_et_ecarte_les_icones() {
        assert!(est_une_image(Path::new("a.PNG")) && est_une_image(Path::new("b.webp")));
        assert!(!est_une_image(Path::new("c.gif")) && !est_une_image(Path::new("png")));
        assert!(est_une_icone(256, 256) && est_une_icone(23, 100) && est_une_icone(100, 11));
        assert!(!est_une_icone(257, 257) && !est_une_icone(24, 12));
    }

    #[test]
    fn la_recherche_ignore_casse_et_accents_et_veut_tous_les_mots() {
        let texte = plier("Élève REÇU à l'hôtel, de\u{301}ja\u{300}");
        assert_eq!(texte, "eleve recu a l'hotel, deja");
        assert!(correspond(&texte, &[plier("hôtel"), plier("ÉLÈVE")]));
        assert!(!correspond(&texte, &[plier("hôtel"), plier("absent")]));
        assert!(!correspond(&texte, &[]));
    }

    #[test]
    fn l_extrait_est_centre_et_tient_sur_une_ligne() {
        let texte = format!("{}\nune Clé ici\n{}", "à ".repeat(200), "b ".repeat(200));
        let e = extrait(&texte, "cle");
        assert!(e.contains("une Clé ici"), "{e}");
        assert!(e.starts_with('…') && e.ends_with('…'));
        assert!(e.chars().count() <= EXTRAIT_LARGEUR + 2);
        assert_eq!(extrait("court", "absent"), "court");
    }

    #[test]
    fn seules_les_images_nouvelles_ou_modifiees_sont_relues_les_recentes_d_abord() {
        let connue = Entree { image: image("a", 1, 10), texte: String::new() };
        let connues = HashMap::from([(PathBuf::from("a"), connue.clone()), (PathBuf::from("b"), Entree { image: image("b", 2, 10), ..connue })]);
        let vues = [image("a", 1, 10), image("b", 2, 11), image("c", 5, 1)];
        assert_eq!(a_relire(&vues, &connues), [image("c", 5, 1), image("b", 2, 11)]);
    }

    #[test]
    fn une_ligne_d_index_fait_l_aller_retour() {
        let entree = Entree { image: image(r"C:\a b\é.png", 7, 8), texte: "deux\nlignes \"citées\"".into() };
        let ligne = vers_ligne(&entree);
        assert!(!ligne.contains('\n'));
        assert_eq!(depuis_ligne(&ligne), Some(entree));
        assert_eq!(depuis_ligne("{\"chemin\":"), None);
    }

    #[test]
    fn le_marqueur_compte_les_tentatives_de_la_meme_image() {
        assert_eq!(tentatives("2\ta.png", Path::new("a.png")), 2);
        assert_eq!(tentatives("2\ta.png", Path::new("b.png")), 0);
        assert_eq!(tentatives("abîmé", Path::new("a.png")), 0);
    }
}

#[cfg(test)]
mod tests_variantes {
    use super::*;

    #[test]
    fn trois_variantes_et_le_texte_clair_devient_noir_sur_blanc() {
        let image = image::GrayImage::from_fn(40, 30, |x, _| image::Luma([if x < 20 { 250 } else { 120 }]));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let v = variantes(png.get_ref());
        assert_eq!(v.len(), 3);
        let clair = image::load_from_memory(&v[1]).unwrap().to_luma8();
        assert_eq!((clair.get_pixel(0, 0).0[0], clair.get_pixel(30, 0).0[0]), (0, 255));
    }

    /// Essai réel du moteur de Windows :
    /// `NEURADESK_IMAGE=chemin cargo test -- lecture_reelle --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lecture_reelle() {
        let chemin = std::env::var("NEURADESK_IMAGE").expect("NEURADESK_IMAGE");
        let octets = std::fs::read(chemin).unwrap();
        let texte = std::thread::spawn(move || reconnaitre(&octets, &super::super::ocr::moteur_windows().unwrap())).join().unwrap();
        println!("{texte:?}");
        assert!(texte.is_some_and(|t| !t.is_empty()));
    }
}
