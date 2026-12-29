//! **DÉTECTEUR DE DOUBLONS** — le moteur, sans fenêtre (la page est dans `win32::cef_doublons`).
//!
//! Trois passes, de la moins chère à la plus chère : **la taille**, puis une **empreinte partielle** (début et fin), puis
//! l'**empreinte complète**. Deux fichiers ne sont des doublons que si les trois concordent.
//!
//! ⛔ **LES RÈGLES QUI NE SE NÉGOCIENT PAS** :
//! - un fichier **OneDrive non téléchargé** n'est jamais ouvert (le lire le téléchargerait) : attributs `OFFLINE` /
//!   `RECALL_*`, revérifiés avant chaque lecture, et ouverture en `FILE_FLAG_OPEN_NO_RECALL`. Un fichier OneDrive
//!   PRÉSENT sur le disque porte aussi un point de jonction « nuage » : il est, lui, analysé ;
//! - les **liens** (symboliques, jonctions, liens physiques) sont ignorés : les « supprimer » ne libérerait rien, ou
//!   frapperait un autre chemin ;
//! - la suppression va à la **corbeille seulement** (refusée sur un volume qui n'en a pas), après **revérification** du
//!   fichier visé ET d'un exemplaire conservé, tenu ouvert sans partage d'écriture ni de suppression ;
//! - **un exemplaire reste toujours** : une sélection qui viderait un groupe est refusée en entier.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sha2::{Digest, Sha256};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};

use crate::win32::corbeille::Echec;

const ATTRIBUT_SYSTEME: u32 = 0x4;
const ATTRIBUT_HORS_LIGNE: u32 = 0x1000;
const ATTRIBUT_RAPPEL_A_L_OUVERTURE: u32 = 0x0004_0000;
const ATTRIBUT_RAPPEL_A_LA_LECTURE: u32 = 0x0040_0000;
/// Ouvrir sans demander au fournisseur (OneDrive) de rapatrier le contenu.
const DRAPEAU_SANS_RAPPEL: u32 = 0x0010_0000;
const PARTAGE_LECTURE: u32 = 0x1;

const BLOC_PARTIEL: u64 = 64 * 1024;
const TAMPON: usize = 1024 * 1024;
/// Au-delà, on s'arrête et on le dit : la mémoire et la patience ont une fin.
pub const MAXIMUM_DE_FICHIERS: usize = 200_000;

/// Un fichier retenu dans un groupe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fichier {
    pub chemin: PathBuf,
    /// Secondes depuis 1970 — le plus ancien est proposé comme exemplaire à garder.
    pub modifie: u64,
    identite: (u32, u64),
}

#[derive(Clone, Debug)]
pub struct Groupe {
    pub taille: u64,
    empreinte: [u8; 32],
    pub fichiers: Vec<Fichier>,
}

#[derive(Debug, Default)]
pub struct Bilan {
    pub groupes: Vec<Groupe>,
    /// Fichiers seulement en ligne (non téléchargés).
    pub ignores_nuage: usize,
    /// Liens symboliques, jonctions, liens physiques.
    pub ignores_liens: usize,
    pub illisibles: usize,
    pub tronque: bool,
    pub annule: bool,
}

/// L'avancement, lu par l'interface pendant que le fil travaille.
#[derive(Default)]
pub struct Avancement {
    pub annule: AtomicBool,
    pub examines: AtomicUsize,
    /// 0 : parcours, 1 : comparaison rapide, 2 : comparaison complète.
    pub phase: AtomicUsize,
    pub a_comparer: AtomicUsize,
    pub compares: AtomicUsize,
}

/// Un contenu qui n'est pas sur le disque : le lire le ferait télécharger.
pub fn est_en_ligne_seulement(attributs: u32) -> bool {
    attributs & (ATTRIBUT_HORS_LIGNE | ATTRIBUT_RAPPEL_A_L_OUVERTURE | ATTRIBUT_RAPPEL_A_LA_LECTURE) != 0
}

/// Pourquoi ce dossier ne s'analyse pas — Windows, les programmes et `AppData`, dont les « doublons » sont voulus.
pub fn racine_refusee(racine: &Path, proteges: &[PathBuf]) -> Option<&'static str> {
    est_protege(racine, proteges)
        .then_some("Ce dossier appartient à Windows ou à vos programmes : leurs doublons sont voulus")
}

/// Le chemin RÉEL (lecteur `subst`, jonction, nom court 8.3 résolus), sans le préfixe `\\?\`.
fn chemin_reel(chemin: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(chemin).map(|reel| sans_prefixe(&reel))
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\serveur\partage` → `\\serveur\partage`.
fn sans_prefixe(chemin: &Path) -> PathBuf {
    let texte = chemin.to_string_lossy();
    if let Some(reseau) = texte.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{reseau}"));
    }
    match texte.strip_prefix(r"\\?\") {
        // Un volume sans lettre (`\\?\Volume{…}`) garde son préfixe : sans lui il ne désigne plus rien.
        Some(reste) if reste.as_bytes().get(1) == Some(&b':') => PathBuf::from(reste),
        _ => chemin.to_path_buf(),
    }
}

/// La racine à parcourir, résolue ; un refus si elle ne se résout pas ou si elle est protégée.
pub fn racine_analysable(racine: &Path, proteges: &[PathBuf]) -> Result<PathBuf, &'static str> {
    let reelle = chemin_reel(racine).map_err(|_| "Ce dossier est introuvable ou inaccessible : il n'est pas analysé")?;
    match racine_refusee(&reelle, proteges) {
        Some(refus) => Err(refus),
        None => Ok(reelle),
    }
}

/// Ce chemin est-il dans un dossier protégé ? La casse est ignorée.
fn est_protege(chemin: &Path, proteges: &[PathBuf]) -> bool {
    let plier = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase().replace('/', "\\"));
    let cible = plier(chemin);
    proteges.iter().any(|p| cible.starts_with(plier(p)))
}

pub fn dossiers_proteges() -> Vec<PathBuf> {
    ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData")))
        // Le nom écrit ET le chemin réel : un dossier qui ne se résout pas reste protégé tel quel.
        .flat_map(|p| [chemin_reel(&p).ok(), Some(p)])
        .flatten()
        .collect()
}

fn ouvrir(chemin: &Path, partage: Option<u32>) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(DRAPEAU_SANS_RAPPEL);
    if let Some(partage) = partage {
        options.share_mode(partage);
    }
    options.open(chemin)
}

/// `(volume, index, nombre de liens)`.
fn identite(fichier: &File) -> Option<(u32, u64, u32)> {
    let mut infos = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY : la poignée vit aussi longtemps que `fichier`.
    unsafe { GetFileInformationByHandle(HANDLE(fichier.as_raw_handle()), &mut infos) }.ok()?;
    let index = (u64::from(infos.nFileIndexHigh) << 32) | u64::from(infos.nFileIndexLow);
    Some((infos.dwVolumeSerialNumber, index, infos.nNumberOfLinks))
}

/// L'empreinte des `limite` premiers et derniers octets, ou de tout le fichier (`limite == None`).
fn empreinte(chemin: &Path, limite: Option<u64>, annule: &AtomicBool) -> std::io::Result<[u8; 32]> {
    let metadonnees = std::fs::symlink_metadata(chemin)?;
    if metadonnees.file_type().is_symlink() || est_en_ligne_seulement(metadonnees.file_attributes()) {
        return Err(std::io::Error::other("fichier en ligne seulement ou lien"));
    }
    let taille = metadonnees.len();
    let mut fichier = ouvrir(chemin, None)?;
    let mut hachage = Sha256::new();
    let mut tampon = vec![0u8; TAMPON];
    let mut lire = |fichier: &mut File, mut reste: u64, hachage: &mut Sha256| -> std::io::Result<()> {
        while reste > 0 {
            if annule.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("annulé"));
            }
            let n = fichier.read(&mut tampon[..reste.min(TAMPON as u64) as usize])?;
            if n == 0 {
                break;
            }
            hachage.update(&tampon[..n]);
            reste -= n as u64;
        }
        Ok(())
    };
    match limite {
        Some(bloc) if taille > bloc * 2 => {
            lire(&mut fichier, bloc, &mut hachage)?;
            fichier.seek(SeekFrom::Start(taille - bloc))?;
            lire(&mut fichier, bloc, &mut hachage)?;
        }
        _ => lire(&mut fichier, u64::MAX, &mut hachage)?,
    }
    Ok(hachage.finalize().into())
}

/// Parcourt `racine` et rend les fichiers par taille.
fn parcourir(racine: &Path, proteges: &[PathBuf], avancement: &Avancement, bilan: &mut Bilan) -> HashMap<u64, Vec<(PathBuf, u64)>> {
    let mut par_taille: HashMap<u64, Vec<(PathBuf, u64)>> = HashMap::new();
    let mut a_voir = vec![racine.to_path_buf()];
    let mut retenus = 0usize;
    while let Some(dossier) = a_voir.pop() {
        if avancement.annule.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entrees) = std::fs::read_dir(&dossier) else {
            bilan.illisibles += 1;
            continue;
        };
        for entree in entrees.flatten() {
            // Sur Windows, ces métadonnées viennent du parcours : elles ne suivent aucun lien et n'ouvrent rien.
            let Ok(metadonnees) = entree.metadata() else {
                bilan.illisibles += 1;
                continue;
            };
            let attributs = metadonnees.file_attributes();
            if metadonnees.file_type().is_symlink() {
                bilan.ignores_liens += 1;
                continue;
            }
            if metadonnees.is_dir() {
                // Les dossiers protégés sont sautés aussi quand on les RENCONTRE (analyse de `C:\` ou du profil).
                if attributs & (ATTRIBUT_SYSTEME | ATTRIBUT_RAPPEL_A_L_OUVERTURE) == 0
                    && !est_protege(&entree.path(), proteges)
                {
                    a_voir.push(entree.path());
                }
                continue;
            }
            if attributs & ATTRIBUT_SYSTEME != 0 || metadonnees.len() == 0 {
                continue;
            }
            if est_en_ligne_seulement(attributs) {
                bilan.ignores_nuage += 1;
                continue;
            }
            if retenus >= MAXIMUM_DE_FICHIERS {
                bilan.tronque = true;
                return par_taille;
            }
            retenus += 1;
            avancement.examines.store(retenus, Ordering::Relaxed);
            let modifie = metadonnees
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            par_taille.entry(metadonnees.len()).or_default().push((entree.path(), modifie));
        }
    }
    par_taille
}

/// Cherche les doublons sous `racine`, sans entrer dans les dossiers `proteges`.
pub fn chercher(racine: &Path, proteges: &[PathBuf], avancement: &Avancement) -> Bilan {
    let mut bilan = Bilan::default();
    let par_taille = parcourir(racine, proteges, avancement, &mut bilan);
    if avancement.annule.load(Ordering::Relaxed) {
        bilan.annule = true;
        return bilan;
    }

    // Seuls les fichiers qui partagent leur taille sont ouverts ; les liens physiques sortent ici.
    avancement.phase.store(1, Ordering::Relaxed);
    let candidats: Vec<(u64, Vec<(PathBuf, u64)>)> = par_taille.into_iter().filter(|(_, f)| f.len() > 1).collect();
    avancement.a_comparer.store(candidats.iter().map(|(_, f)| f.len()).sum(), Ordering::Relaxed);
    let mut par_partielle: HashMap<(u64, [u8; 32]), Vec<Fichier>> = HashMap::new();
    for (taille, fichiers) in candidats {
        for (chemin, modifie) in fichiers {
            if avancement.annule.load(Ordering::Relaxed) {
                bilan.annule = true;
                return bilan;
            }
            avancement.compares.fetch_add(1, Ordering::Relaxed);
            // L'empreinte d'abord : elle refuse un contenu absent du disque avant toute autre ouverture.
            let Ok(partielle) = empreinte(&chemin, Some(BLOC_PARTIEL), &avancement.annule) else {
                bilan.illisibles += 1;
                continue;
            };
            let Some((volume, index, liens)) = ouvrir(&chemin, None).ok().and_then(|f| identite(&f)) else {
                bilan.illisibles += 1;
                continue;
            };
            if liens > 1 {
                bilan.ignores_liens += 1;
                continue;
            }
            par_partielle
                .entry((taille, partielle))
                .or_default()
                .push(Fichier { chemin, modifie, identite: (volume, index) });
        }
    }

    avancement.phase.store(2, Ordering::Relaxed);
    let candidats: Vec<((u64, [u8; 32]), Vec<Fichier>)> =
        par_partielle.into_iter().filter(|(_, f)| f.len() > 1).collect();
    avancement.compares.store(0, Ordering::Relaxed);
    avancement.a_comparer.store(candidats.iter().map(|(_, f)| f.len()).sum(), Ordering::Relaxed);
    for ((taille, _), fichiers) in candidats {
        let mut par_complete: HashMap<[u8; 32], Vec<Fichier>> = HashMap::new();
        for fichier in fichiers {
            if avancement.annule.load(Ordering::Relaxed) {
                bilan.annule = true;
                return bilan;
            }
            avancement.compares.fetch_add(1, Ordering::Relaxed);
            match empreinte(&fichier.chemin, None, &avancement.annule) {
                Ok(complete) => par_complete.entry(complete).or_default().push(fichier),
                Err(_) => bilan.illisibles += 1,
            }
        }
        for (empreinte, mut fichiers) in par_complete {
            // Deux chemins vers le même fichier ne sont pas deux exemplaires.
            fichiers.sort_by(|a, b| (a.modifie, &a.chemin).cmp(&(b.modifie, &b.chemin)));
            let mut vus = std::collections::HashSet::new();
            fichiers.retain(|f| vus.insert(f.identite));
            if fichiers.len() > 1 {
                bilan.groupes.push(Groupe { taille, empreinte, fichiers });
            }
        }
    }
    // Le plus gros gain d'abord.
    bilan.groupes.sort_by(|a, b| {
        let gain = |g: &Groupe| g.taille * (g.fichiers.len() as u64 - 1);
        gain(b).cmp(&gain(a)).then_with(|| a.fichiers[0].chemin.cmp(&b.fichiers[0].chemin))
    });
    bilan
}

/// Refuse une sélection hors limites, ou qui ne laisserait aucun exemplaire d'un groupe.
pub fn verifier_selection(groupes: &[Groupe], selection: &[(usize, usize)]) -> Result<(), String> {
    if selection.is_empty() {
        return Err("Rien n'est coché".to_string());
    }
    let mut par_groupe: HashMap<usize, std::collections::HashSet<usize>> = HashMap::new();
    for &(g, f) in selection {
        if groupes.get(g).and_then(|groupe| groupe.fichiers.get(f)).is_none() {
            return Err("La liste a changé : relancez la recherche".to_string());
        }
        par_groupe.entry(g).or_default().insert(f);
    }
    if par_groupe.iter().any(|(&g, coches)| coches.len() >= groupes[g].fichiers.len()) {
        return Err("Gardez au moins un exemplaire de chaque fichier".to_string());
    }
    Ok(())
}

/// Le fichier est-il toujours celui qu'on a comparé ?
fn toujours_identique(fichier: &Fichier, groupe: &Groupe, annule: &AtomicBool) -> bool {
    std::fs::symlink_metadata(&fichier.chemin).is_ok_and(|m| m.is_file() && m.len() == groupe.taille)
        && empreinte(&fichier.chemin, None, annule).is_ok_and(|e| e == groupe.empreinte)
        && ouvrir(&fichier.chemin, None)
            .ok()
            .and_then(|f| identite(&f))
            .is_some_and(|(v, i, liens)| (v, i) == fichier.identite && liens == 1)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Suppression {
    /// Ce qui est parti à la corbeille.
    pub faits: Vec<(usize, usize)>,
    /// Plus sur le disque sans que la corbeille l'ait confirmé : la suppression s'est arrêtée là.
    pub disparu: Option<((usize, usize), String)>,
    /// Le premier refus, et le nombre total de fichiers laissés en place.
    pub laisses: usize,
    pub raison: Option<String>,
}

/// Envoie la sélection à la corbeille. `corbeille` est injecté : les tests ne touchent jamais la vraie.
pub fn supprimer(
    groupes: &[Groupe],
    selection: &[(usize, usize)],
    annule: &AtomicBool,
    mut corbeille: impl FnMut(&Path) -> Result<(), Echec>,
) -> Result<Suppression, String> {
    verifier_selection(groupes, selection)?;
    let mut bilan = Suppression::default();
    for &(g, f) in selection {
        // « Arrêter » : plus rien n'est relu ni envoyé.
        if annule.load(Ordering::Relaxed) {
            bilan.raison.get_or_insert_with(|| "arrêté à votre demande".to_string());
            bilan.laisses = selection.len() - bilan.faits.len();
            break;
        }
        if bilan.faits.contains(&(g, f)) {
            continue;
        }
        let groupe = &groupes[g];
        let vise = &groupe.fichiers[f];
        // L'exemplaire conservé reste OUVERT pendant l'envoi : ni réécrit ni supprimé entre-temps.
        let garde = groupe
            .fichiers
            .iter()
            .enumerate()
            .filter(|(i, k)| !selection.contains(&(g, *i)) && k.identite != vise.identite)
            .find_map(|(_, k)| {
                let tenu = ouvrir(&k.chemin, Some(PARTAGE_LECTURE)).ok()?;
                toujours_identique(k, groupe, annule).then_some(tenu)
            });
        let refus = |texte: &str| Err(Echec::Refuse(texte.to_string()));
        let resultat = match garde {
            None => refus("aucun exemplaire conservé n'est encore identique"),
            Some(_tenu) if toujours_identique(vise, groupe, annule) => corbeille(&vise.chemin),
            Some(_) => refus("le fichier a changé depuis la recherche"),
        };
        let nom = || vise.chemin.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match resultat {
            Ok(()) => bilan.faits.push((g, f)),
            Err(Echec::Refuse(raison)) => {
                bilan.laisses += 1;
                bilan.raison.get_or_insert_with(|| format!("« {} » : {raison}", nom()));
            }
            Err(Echec::Disparu) => {
                bilan.disparu = Some(((g, f), nom()));
                let distincts: std::collections::HashSet<_> = selection.iter().collect();
                bilan.laisses = distincts.len() - bilan.faits.len() - 1;
                if bilan.laisses > 0 {
                    bilan.raison.get_or_insert_with(|| "suppression arrêtée par prudence".to_string());
                }
                break;
            }
        }
    }
    Ok(bilan)
}

/// Retire des groupes ce qui est parti ; un groupe réduit à un fichier disparaît.
pub fn retirer(groupes: &[Groupe], partis: &[(usize, usize)]) -> Vec<Groupe> {
    groupes
        .iter()
        .enumerate()
        .filter_map(|(g, groupe)| {
            let fichiers: Vec<Fichier> = groupe
                .fichiers
                .iter()
                .enumerate()
                .filter(|(f, _)| !partis.contains(&(g, *f)))
                .map(|(_, fichier)| fichier.clone())
                .collect();
            (fichiers.len() > 1).then(|| Groupe { taille: groupe.taille, empreinte: groupe.empreinte, fichiers })
        })
        .collect()
}

#[cfg(test)]
#[path = "doublons_tests.rs"]
mod tests;
