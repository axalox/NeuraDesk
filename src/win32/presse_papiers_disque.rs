//! **L'HISTORIQUE DU PRESSE-PAPIERS SUR LE DISQUE — CHIFFRÉ** (2026-12-28).
//!
//! L'historique garde ce qui a été copié : mots de passe, codes, captures. Il est chiffré par
//! DPAPI (comme les secrets de `ssh_serveurs`), donc lisible sur CETTE session Windows seulement.
//!
//! - l'index : `%APPDATA%\NeuraDesk\presse_papiers.chiffre` ;
//! - les images et leurs miniatures : `%LOCALAPPDATA%\NeuraDesk\presse_papiers_images\`.
//!
//! ⛔ **LES NOMS SONT NOUVEAUX, ET C'EST VOULU.** Une ancienne version (retour en arrière d'une
//! mise à jour) lirait un `clipboard_history.toml` chiffré comme un historique VIDE, puis
//! purgerait `clipboard_images\` à la première copie. Elle ne connaît pas ces deux noms-ci.
//!
//! ⛔ **UN ÉCHEC DE LECTURE INTERDIT L'ÉCRITURE ET LA PURGE** (voir [`Etat`]). La sauvegarde
//! supprime les images que l'index ne cite pas : partir d'une liste vide faute d'avoir su lire
//! effacerait tout. Seul un fichier ABSENT vaut un historique vide.
//!
//! Tout prend ses chemins en paramètre ([`Emplacements`]) : les tests ne voient jamais le vrai
//! profil.

use std::collections::HashSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use super::clipboard::ClipboardEntry;
use super::ssh_serveurs::{chiffrer_octets, dechiffrer_octets};

/// L'en-tête d'un fichier chiffré. Un fichier sans lui est lu EN CLAIR : c'est ce qui permet de
/// relire l'ancien format tant que la migration n'a pas abouti.
const MAGIE: &[u8; 8] = b"NDCHIF1\n";

pub const NOM_INDEX: &str = "presse_papiers.chiffre";
pub const NOM_MARQUE: &str = "presse_papiers.migre";
pub const NOM_IMAGES: &str = "presse_papiers_images";

pub struct Emplacements {
    pub index: PathBuf,
    pub images: PathBuf,
    /// Les deux emplacements EN CLAIR d'avant le 2026-12-28.
    pub ancien_index: PathBuf,
    pub anciennes_images: PathBuf,
    /// Celui d'avant le 2026-10-29, dans le dossier itinérant : il y reste quand le déménagement a
    /// dû COPIER (deux volumes, voir `config::deplacer_dossier`).
    pub images_itinerantes: PathBuf,
}

impl Emplacements {
    /// L'empreinte de l'ancien index déjà repris mais que Windows a refusé de supprimer.
    fn marque(&self) -> PathBuf {
        self.index.with_file_name(NOM_MARQUE)
    }

    /// Les images d'une session qui n'a pas le droit d'écrire l'index : aucun index ne les citera,
    /// donc elles sont effacées au lancement suivant au lieu de s'accumuler.
    fn images_de_passage(&self) -> PathBuf {
        self.images.join("de_passage")
    }
}

/// Ce que la lecture a appris, et que l'écriture doit respecter.
#[derive(Debug, Default)]
pub struct Etat {
    /// `false` tant qu'aucune lecture n'a réussi : ni écriture de l'index, ni purge.
    autorisee: bool,
    /// Pourquoi l'écriture est interdite (pour le dire à l'utilisateur).
    pub motif: String,
    /// Les lignes dont l'image existe mais n'a pas pu être lue : réécrites telles quelles, et
    /// leurs fichiers protégés de la purge.
    conservees: Vec<toml::Value>,
}

impl Etat {
    pub const fn new() -> Self {
        Self { autorisee: false, motif: String::new(), conservees: Vec::new() }
    }

    fn interdire(&mut self, motif: String) {
        self.autorisee = false;
        self.motif = motif;
    }
}

// ---------------------------------------------------------------------------
// Un fichier chiffré
// ---------------------------------------------------------------------------

/// Lit un fichier, déchiffré s'il porte l'en-tête, tel quel sinon.
pub fn lire_protege(chemin: &Path) -> std::io::Result<Vec<u8>> {
    let octets = std::fs::read(chemin)?;
    match octets.strip_prefix(MAGIE) {
        Some(chiffre) => dechiffrer_octets(chiffre)
            .map_err(|err| Error::new(ErrorKind::InvalidData, format!("indéchiffrable sur cette session Windows ({err})"))),
        None => Ok(octets),
    }
}

pub fn ecrire_protege(chemin: &Path, clair: &[u8]) -> bool {
    let Some(chiffre) = chiffrer_octets(clair) else { return false };
    crate::config::write_octets_atomique(chemin, &[MAGIE.as_slice(), &chiffre].concat())
}

/// Écrit, RELIT et compare : `true` seulement si le disque rend bien ces octets.
fn ecrire_et_verifier(chemin: &Path, clair: &[u8]) -> bool {
    ecrire_protege(chemin, clair) && lire_protege(chemin).is_ok_and(|relu| relu == clair)
}

// ---------------------------------------------------------------------------
// L'index
// ---------------------------------------------------------------------------

enum Lecture {
    /// Le fichier n'existe pas — le SEUL cas qui vaille un historique vide.
    Absent,
    Illisible(String),
    Lu(Vec<toml::Value>),
}

fn lire_index(chemin: &Path) -> Lecture {
    let octets = match lire_protege(chemin) {
        Ok(octets) => octets,
        Err(err) if err.kind() == ErrorKind::NotFound => return Lecture::Absent,
        Err(err) => return Lecture::Illisible(format!("{} : {err}", chemin.display())),
    };
    let table = std::str::from_utf8(&octets).ok().and_then(|texte| texte.parse::<toml::Table>().ok());
    match table.as_ref().and_then(|t| t.get("entries")).and_then(toml::Value::as_array) {
        Some(lignes) => Lecture::Lu(lignes.clone()),
        // Le message d'erreur de `toml` citerait la ligne fautive, donc un texte copié.
        None => Lecture::Illisible(format!("{} : contenu abîmé", chemin.display())),
    }
}

fn texte_de_l_index(lignes: Vec<toml::Value>) -> String {
    let mut table = toml::Table::new();
    table.insert("entries".to_string(), toml::Value::Array(lignes));
    table.to_string()
}

/// Le fichier d'image que cite une ligne — un simple nom, jamais un chemin.
fn fichier_de(ligne: &toml::Value) -> Option<&str> {
    let nom = ligne.get("file")?.as_str()?;
    (Path::new(nom).file_name() == Some(nom.as_ref())).then_some(nom)
}

// ---------------------------------------------------------------------------
// Charger
// ---------------------------------------------------------------------------

/// Relit l'historique, le plus récent en tête, et note dans `etat` si l'on aura le droit
/// d'écrire.
pub fn charger(lieux: &Emplacements, etat: &mut Etat) -> Vec<ClipboardEntry> {
    *etat = Etat::new();
    let _ = std::fs::remove_dir_all(lieux.images_de_passage());
    let (lignes, images) = match lire_index(&lieux.index) {
        Lecture::Lu(lignes) => {
            etat.autorisee = true;
            (lignes, &lieux.images)
        }
        Lecture::Illisible(motif) => {
            etat.interdire(motif);
            return Vec::new();
        }
        Lecture::Absent => match lire_index(&lieux.ancien_index) {
            Lecture::Absent => {
                etat.autorisee = true;
                return Vec::new();
            }
            Lecture::Illisible(motif) => {
                etat.interdire(motif);
                return Vec::new();
            }
            // La migration a échoué : on montre l'ancien, en LECTURE SEULE. Elle sera retentée au
            // prochain lancement.
            Lecture::Lu(lignes) => {
                etat.interdire(format!("{} : le chiffrement n'a pas pu se faire", lieux.ancien_index.display()));
                (lignes, &lieux.anciennes_images)
            }
        },
    };

    let mut historique = Vec::new();
    for ligne in lignes {
        match entree_de(&ligne, images) {
            Ok(Some(entree)) => historique.push(entree),
            Ok(None) => {}
            Err(motif) => {
                crate::diag!("[presse-papiers] entrée conservée sans être montrée : {motif}");
                etat.conservees.push(ligne);
            }
        }
    }
    historique
}

/// `Ok(None)` : l'image n'existe plus, l'entrée est abandonnée. `Err` : elle existe (ou la ligne
/// n'est pas comprise) mais on ne sait pas la lire — à conserver.
fn entree_de(ligne: &toml::Value, images: &Path) -> Result<Option<ClipboardEntry>, String> {
    let champ = |cle: &str| ligne.get(cle).and_then(toml::Value::as_str);
    match champ("type") {
        Some("text") => champ("value").map(|texte| Some(ClipboardEntry::Text(texte.to_string()))).ok_or_else(|| "texte sans valeur".into()),
        Some("image") => {
            let lu = champ("ocr").map(str::to_string);
            let avec_texte = |mut entree: ClipboardEntry| {
                entree.poser_texte(lu);
                entree
            };
            // ⚠️ **LE CHEMIN COMPLET EST TRANSMIS, pas seulement le nom** : c'est lui que
            // `ClipboardEntry` garde pour relire l'image à la demande (voir sa doc).
            let chemin = images.join(fichier_de(ligne).ok_or("nom de fichier refusé")?);
            // ⭐ La miniature en cache d'abord : sans elle, chaque image est décodée en pleine
            // résolution au lancement (718 Mo de blocs mesurés, 2026-12-11).
            let dimension = |cle: &str| ligne.get(cle).and_then(toml::Value::as_integer).and_then(|v| u32::try_from(v).ok());
            if let (Some(largeur), Some(hauteur)) = (dimension("width"), dimension("height")) {
                if chemin.exists() {
                    if let Some(entree) = ClipboardEntry::depuis_cache_vignette(&chemin, largeur, hauteur) {
                        return Ok(Some(avec_texte(entree)));
                    }
                }
            }
            let octets = match lire_protege(&chemin) {
                Ok(octets) => octets,
                Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
                Err(err) => return Err(format!("{} : {err}", chemin.display())),
            };
            let entree = ClipboardEntry::from_png_bytes(&octets, chemin.clone()).ok_or_else(|| format!("{} : image abîmée", chemin.display()))?;
            entree.ecrire_cache_vignette();
            Ok(Some(avec_texte(entree)))
        }
        _ => Err("sorte d'entrée inconnue".into()),
    }
}

// ---------------------------------------------------------------------------
// Sauver
// ---------------------------------------------------------------------------

/// Écrit l'historique et purge les images qu'il ne cite plus. `false` si rien n'a été écrit —
/// et alors rien n'a été purgé.
///
/// ⚠️ **LES IMAGES NOUVELLES SONT ÉCRITES MÊME QUAND L'INDEX EST INTERDIT** : c'est ce qui rend
/// leur `rgba` à la mémoire (voir `ClipboardEntry::marquer_persistee`).
pub fn sauver(lieux: &Emplacements, historique: &mut [ClipboardEntry], etat: &Etat) -> bool {
    let images = if etat.autorisee { lieux.images.clone() } else { lieux.images_de_passage() };
    let mut lignes: Vec<toml::Value> = historique.iter_mut().filter_map(|entree| ligne_de(entree, &images)).collect();
    if !etat.autorisee {
        return false;
    }
    lignes.extend(etat.conservees.iter().cloned());

    let gardes: HashSet<String> =
        lignes.iter().filter_map(fichier_de).flat_map(|nom| [nom.to_string(), format!("{nom}.vig")]).collect();
    // ⛔ L'index D'ABORD : purger alors qu'il n'a pas été écrit laisserait l'ancien index citer
    // des images effacées.
    if !ecrire_protege(&lieux.index, texte_de_l_index(lignes).as_bytes()) {
        crate::diag!("[presse-papiers] index NON écrit, aucune image purgée");
        return false;
    }
    if let Ok(dossier) = std::fs::read_dir(&lieux.images) {
        for fichier in dossier.flatten().filter(|f| !gardes.contains(f.file_name().to_string_lossy().as_ref())) {
            let _ = std::fs::remove_file(fichier.path());
        }
    }
    true
}

fn ligne_de(entree: &mut ClipboardEntry, images: &Path) -> Option<toml::Value> {
    let mut ligne = toml::Table::new();
    let mut poser = |cle: &str, valeur: toml::Value| ligne.insert(cle.to_string(), valeur);
    if let ClipboardEntry::Text(texte) = entree {
        poser("type", "text".into());
        poser("value", texte.as_str().into());
    } else {
        let (fichier, largeur, hauteur) = persister_image(entree, images)?;
        poser("type", "image".into());
        poser("file", fichier.into());
        poser("width", i64::from(largeur).into());
        poser("height", i64::from(hauteur).into());
        if let Some(lu) = entree.texte() {
            poser("ocr", lu.into());
        }
    }
    Some(toml::Value::Table(ligne))
}

/// **PERSISTE UNE ENTRÉE IMAGE**, et rend `(nom de fichier, largeur, hauteur)`.
///
/// ⭐ **LE NOM SE DÉDUIT DU CONTENU — DONC ON NE LE CALCULE QU'UNE FOIS.** Une entrée déjà
/// persistée porte son chemin (voir `ClipboardEntry::fichier`) : le recalculer exigerait le
/// `rgba` pleine résolution, que le correctif du 2026-10-08 a justement libéré.
///
/// ⛔ **`None` SI L'ÉCRITURE ÉCHOUE, ET LE `rgba` RESTE EN MÉMOIRE** : le libérer alors perdrait
/// l'image. La prochaine sauvegarde réessaiera.
fn persister_image(entree: &mut ClipboardEntry, images: &Path) -> Option<(String, u32, u32)> {
    let (largeur, hauteur) = entree.dimensions()?;
    let chemin = match entree.fichier() {
        Some(chemin) => chemin.to_path_buf(),
        None => {
            let chemin = images.join(crate::config::hashed_png_name(entree.rgba_en_memoire()?));
            // Deux copies de la même image partagent un fichier ; un fichier illisible (écriture
            // coupée) est refait.
            if lire_protege(&chemin).is_err() && !ecrire_protege(&chemin, &entree.png_a_ecrire()?) {
                crate::diag!("[presse-papiers] image NON écrite, gardée en mémoire : {}", chemin.display());
                return None;
            }
            entree.marquer_persistee(chemin.clone());
            chemin
        }
    };
    Some((chemin.file_name()?.to_string_lossy().into_owned(), largeur, hauteur))
}

// ---------------------------------------------------------------------------
// Migrer
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum Migration {
    Rien,
    /// Tout est chiffré ; `restes` fichiers en clair n'ont pas pu être supprimés.
    Faite { restes: usize },
}

/// **CHIFFRE L'HISTORIQUE EN CLAIR**, puis seulement supprime le clair.
///
/// Ordre : chaque image chiffrée, relue, comparée ; puis l'index, de même ; puis la suppression
/// des images, et de l'index EN DERNIER. Coupée n'importe où, elle reprend au lancement suivant.
/// Au moindre échec, `Err` et le clair est intact.
///
/// Si l'index en clair RÉAPPARAÎT (une ancienne version a tourné), ses entrées passent en tête de
/// l'historique chiffré, sans doublon.
pub fn migrer(lieux: &Emplacements) -> Result<Migration, String> {
    let anciennes = match lire_index(&lieux.ancien_index) {
        Lecture::Absent => None,
        Lecture::Illisible(motif) => return Err(motif),
        Lecture::Lu(lignes) => Some(lignes),
    };
    let mut images = fichiers_de(&lieux.images_itinerantes)?;
    images.extend(fichiers_de(&lieux.anciennes_images)?);
    if anciennes.is_none() && images.is_empty() {
        return Ok(Migration::Rien);
    }
    let deja = match lire_index(&lieux.index) {
        Lecture::Absent => Vec::new(),
        Lecture::Illisible(motif) => return Err(motif),
        Lecture::Lu(lignes) => lignes,
    };

    for image in &images {
        let clair = lire_protege(image).map_err(|err| format!("{} : {err}", image.display()))?;
        let cible = lieux.images.join(image.file_name().unwrap_or_default());
        let deja_la = lire_protege(&cible).is_ok_and(|relu| relu == clair);
        if !deja_la && !ecrire_et_verifier(&cible, &clair) {
            return Err(format!("{} : écriture chiffrée impossible", cible.display()));
        }
    }
    if let Some(anciennes) = anciennes {
        // ⛔ Déjà repris, mais resté là faute d'avoir pu être supprimé : le refusionner ferait
        // REVENIR ce que l'utilisateur a effacé depuis.
        let empreinte = empreinte_de(&anciennes)?;
        let deja_repris = lire_protege(&lieux.marque()).is_ok_and(|marque| marque == empreinte.as_bytes());
        let fusion = if deja_repris { deja } else { fusionner(anciennes, deja) };
        if !ecrire_et_verifier(&lieux.index, texte_de_l_index(fusion).as_bytes()) {
            return Err(format!("{} : écriture chiffrée impossible", lieux.index.display()));
        }
        // AVANT la suppression : sans la marque, on ne sait pas la refuser au lancement suivant.
        if !deja_repris && !ecrire_et_verifier(&lieux.marque(), empreinte.as_bytes()) {
            return Err(format!("{} : écriture impossible", lieux.marque().display()));
        }
    }

    // Tout est relu et identique : le clair peut partir.
    let restes = images.iter().chain([&lieux.ancien_index]).filter(|f| f.exists() && std::fs::remove_file(f).is_err()).count();
    for dossier in [&lieux.anciennes_images, &lieux.images_itinerantes] {
        let _ = std::fs::remove_dir(dossier); // refusé s'il n'est pas vide
    }
    if !lieux.ancien_index.exists() {
        let _ = std::fs::remove_file(lieux.marque());
    }
    Ok(Migration::Faite { restes })
}

fn empreinte_de(lignes: &[toml::Value]) -> Result<String, String> {
    let mut hash = super::maj::Hash256::ouvrir()?;
    hash.ajouter(texte_de_l_index(lignes.to_vec()).as_bytes())?;
    hash.terminer()
}

fn fusionner(anciennes: Vec<toml::Value>, deja: Vec<toml::Value>) -> Vec<toml::Value> {
    let nouvelles: Vec<_> = deja.into_iter().filter(|ligne| !anciennes.contains(ligne)).collect();
    anciennes.into_iter().chain(nouvelles).collect()
}

/// Les fichiers d'un dossier ; un dossier ABSENT n'en a aucun, un dossier illisible est une erreur.
fn fichiers_de(dossier: &Path) -> Result<Vec<PathBuf>, String> {
    let lister = || -> std::io::Result<Vec<PathBuf>> {
        let mut fichiers = Vec::new();
        for entree in std::fs::read_dir(dossier)? {
            let entree = entree?;
            if entree.file_type()?.is_file() {
                fichiers.push(entree.path());
            }
        }
        Ok(fichiers)
    };
    match lister() {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        autre => autre.map_err(|err| format!("{} : {err}", dossier.display())),
    }
}

#[cfg(test)]
#[path = "presse_papiers_disque_tests.rs"]
mod tests;
