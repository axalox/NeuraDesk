//! **LES AUTOCOLLANTS** — « Autocollant » dans l'éditeur d'image : détourer le
//! sujet d'une image, lui donner un liseré blanc et une ombre (idée d'OddSnap,
//! 2026-12-22 ; rien n'en est copié). La partie pure — prétraitement, masque,
//! contour, ombre — est dans `win32::decoupage`.
//!
//! # Le modèle et son moteur, et d'où ils viennent
//!
//! - **IS-Net** (`isnet-general-use.onnx`, 170 Mo, « Précis », le défaut) — Apache-2.0,
//!   Xuebin Qin et al. (`github.com/xuebinqin/DIS`) ; **U²-Net-p** (`u2netp.onnx`, 4,6 Mo,
//!   « Rapide ») — Apache-2.0 (`github.com/xuebinqin/U-2-Net`). Tous deux tels que `rembg` (MIT)
//!   les publie ; au choix dans les Réglages, chacun téléchargé seulement s'il est choisi.
//! - **onnxruntime 1.22.0** (MIT, Microsoft) pour l'exécuter : on n'en garde que
//!   deux DLL du zip. ⛔ **Ni l'un ni l'autre n'est livré dans le zip portable** : ils
//!   se téléchargent À LA DEMANDE, après un second clic de confirmation (≈ 77 Mo),
//!   et chaque téléchargement est vérifié par son SHA-256 (épinglé ci-dessous).
//!   ⛔ **BRIA RMBG est écarté** : sa licence est non commerciale.
//!
//! # ⛔ L'INFÉRENCE TOURNE DANS UN SOUS-PROCESSUS
//!
//! `panic = "abort"` en release, et onnxruntime lit un fichier qu'on ne contrôle
//! pas : un plantage ne doit jamais emporter les barres (même discipline que
//! `win32::decodeur_document` et `win32::tts`). `executer_si_demande` est appelé
//! en tête de `main()`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use super::decoupage::{self, Effets};
use super::tts_installation::{telecharger_borne, verifier_empreinte};

/// L'argument qui fait de `neuradesk.exe` un détoureur (voir `executer_si_demande`).
const DRAPEAU: &str = "--decoupeur";

/// Pas de fenêtre de console pour un sous-processus.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Les modèles de détourage proposés.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modele {
    /// U²-Net-p : 4,6 Mo, 320 px — vite, mais coupe les détails fins.
    Rapide,
    /// IS-Net : 170 Mo, 1024 px — plus précis (feuilles, poils, fils).
    Precis,
}

impl Modele {
    pub const DEFAUT: Modele = Modele::Precis;

    /// Le nom écrit dans la config et envoyé par les Réglages.
    pub fn cle(self) -> &'static str {
        match self {
            Modele::Rapide => "rapide",
            Modele::Precis => "precis",
        }
    }

    /// Une valeur inconnue retombe sur le défaut (un fichier édité à la main).
    pub fn depuis(cle: &str) -> Modele {
        match cle.trim() {
            "rapide" => Modele::Rapide,
            "precis" => Modele::Precis,
            _ => Modele::DEFAUT,
        }
    }

    fn fichier(self) -> &'static str {
        match self {
            Modele::Rapide => "u2netp.onnx",
            Modele::Precis => "isnet-general-use.onnx",
        }
    }

    fn url(self) -> String {
        format!("https://github.com/danielgatis/rembg/releases/download/v0.0.0/{}", self.fichier())
    }

    fn sha256(self) -> &'static str {
        match self {
            Modele::Rapide => "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8",
            Modele::Precis => "60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a",
        }
    }

    fn octets(self) -> u64 {
        match self {
            Modele::Rapide => 4_574_861,
            Modele::Precis => 178_648_008,
        }
    }

    /// Le côté carré que le modèle attend.
    fn taille(self) -> u32 {
        match self {
            Modele::Rapide => 320,
            Modele::Precis => 1024,
        }
    }

    /// Moyenne et écart de la normalisation : ImageNet pour U²-Net, `0,5` et `1` pour IS-Net (celles de DIS, que
    /// publient aussi OddSnap et rembg-ORT).
    fn normalisation(self) -> ([f32; 3], [f32; 3]) {
        match self {
            Modele::Rapide => (decoupage::MOYENNE, decoupage::ECART),
            Modele::Precis => ([0.5; 3], [1.0; 3]),
        }
    }
}

const URL_ORT: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip";
const SHA256_ORT: &str = "174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da";
const OCTETS_ORT: u64 = 72_368_545;
/// Les DLL gardées du zip (chemin dans l'archive → nom sur le disque).
const DLL_ORT: [(&str, &str); 2] = [
    ("onnxruntime-win-x64-1.22.0/lib/onnxruntime.dll", "onnxruntime.dll"),
    ("onnxruntime-win-x64-1.22.0/lib/onnxruntime_providers_shared.dll", "onnxruntime_providers_shared.dll"),
];

/// Un plafond de téléchargement : la taille attendue, avec de la marge.
const MARGE_TELECHARGEMENT: u64 = 8 * 1024 * 1024;

static ANNULER: AtomicBool = AtomicBool::new(false);

/// `%LOCALAPPDATA%\NeuraDesk\autocollants` — des fichiers qui se REFONT par un téléchargement : un cache.
fn dossier() -> Option<PathBuf> {
    crate::config::cache_path("autocollants")
}

/// Les chemins `(onnxruntime.dll, modèle)` s'ils sont tous deux installés.
pub fn installe(modele: Modele) -> Option<(PathBuf, PathBuf)> {
    let d = dossier()?;
    let dll = d.join("onnxruntime.dll");
    let fichier = d.join(modele.fichier());
    (dll.is_file() && fichier.is_file()).then_some((dll, fichier))
}

/// Le nombre d'octets qu'il reste à télécharger pour `modele` (onnxruntime et/ou le modèle, selon ce qui manque),
/// pour le dire AVANT le second clic.
pub fn octets_a_telecharger(modele: Modele) -> u64 {
    let d = dossier();
    let manque = |nom: &str| d.as_ref().is_none_or(|d| !d.join(nom).is_file());
    (if manque("onnxruntime.dll") { OCTETS_ORT } else { 0 }) + (if manque(modele.fichier()) { modele.octets() } else { 0 })
}

// ---------------------------------------------------------------------------
// L'INSTALLATION
// ---------------------------------------------------------------------------

/// Une installation en cours : un fil télécharge, vérifie et range ; `relever` est appelé à chaque frame.
pub struct Installation {
    canal: Receiver<Result<(), String>>,
    fait: Arc<AtomicU64>,
    total: u64,
}

impl Installation {
    pub fn lancer(modele: Modele) -> Result<Self, String> {
        let dossier = dossier().ok_or("dossier de cache introuvable")?;
        let (tx, canal) = mpsc::channel();
        let fait = Arc::new(AtomicU64::new(0));
        let suivi = Arc::clone(&fait);
        let total = octets_a_telecharger(modele).max(1);
        ANNULER.store(false, Ordering::Relaxed);
        std::thread::spawn(move || {
            let _ = tx.send(installer(&dossier, modele, &suivi));
        });
        Ok(Self { canal, fait, total })
    }

    /// Le pourcentage fait, de 0 à 100 (sur les deux fichiers).
    pub fn pourcentage(&self) -> u64 {
        (self.fait.load(Ordering::Relaxed) * 100 / self.total).min(100)
    }

    pub fn relever(&self) -> Option<Result<(), String>> {
        match self.canal.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("le téléchargement s'est arrêté sans résultat".into())),
        }
    }
}

/// Télécharge dans `fichier.part`, vérifie le SHA-256, puis renomme : un fichier à son nom définitif est un fichier COMPLET.
fn telecharger_verifie(url: &str, fichier: &Path, sha256: &str, octets: u64, base: u64, fait: &AtomicU64) -> Result<PathBuf, String> {
    let partiel = fichier.with_extension("part");
    let empreinte = telecharger_borne(url, &partiel, octets + MARGE_TELECHARGEMENT, &ANNULER, "autocollants", &mut |n, _| {
        fait.store(base + n, Ordering::Relaxed);
    })?;
    if let Err(e) = verifier_empreinte(&empreinte, sha256) {
        let _ = std::fs::remove_file(&partiel);
        return Err(e);
    }
    Ok(partiel)
}

fn installer(dossier: &Path, modele: Modele, fait: &AtomicU64) -> Result<(), String> {
    std::fs::create_dir_all(dossier).map_err(|e| format!("dossier {} : {e}", dossier.display()))?;

    let fichier = dossier.join(modele.fichier());
    let mut deja = 0;
    if !fichier.is_file() {
        let partiel = telecharger_verifie(&modele.url(), &fichier, modele.sha256(), modele.octets(), 0, fait)?;
        std::fs::rename(&partiel, &fichier).map_err(|e| format!("modèle non rangé : {e}"))?;
        deja = modele.octets();
    }

    if !dossier.join("onnxruntime.dll").is_file() {
        let zip = dossier.join("onnxruntime.zip");
        let partiel = telecharger_verifie(URL_ORT, &zip, SHA256_ORT, OCTETS_ORT, deja, fait)?;
        let resultat = extraire_dll(&partiel, dossier);
        let _ = std::fs::remove_file(&partiel);
        resultat?;
    }
    Ok(())
}

/// Sort les deux DLL du zip, chacune d'abord en `.part` puis renommée.
fn extraire_dll(zip: &Path, dossier: &Path) -> Result<(), String> {
    let fichier = std::fs::File::open(zip).map_err(|e| format!("archive illisible : {e}"))?;
    let mut archive = zip::ZipArchive::new(fichier).map_err(|e| format!("archive onnxruntime invalide : {e}"))?;
    for (dans_l_archive, nom) in DLL_ORT {
        let mut entree = archive.by_name(dans_l_archive).map_err(|e| format!("{dans_l_archive} absent de l'archive : {e}"))?;
        let mut octets = Vec::with_capacity(entree.size() as usize);
        entree.read_to_end(&mut octets).map_err(|e| format!("{nom} : lecture impossible : {e}"))?;
        let partiel = dossier.join(format!("{nom}.part"));
        std::fs::File::create(&partiel)
            .and_then(|mut f| f.write_all(&octets))
            .map_err(|e| format!("{nom} : écriture impossible : {e}"))?;
        std::fs::rename(&partiel, dossier.join(nom)).map_err(|e| format!("{nom} non rangé : {e}"))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// LE DÉTOURAGE (sous-processus)
// ---------------------------------------------------------------------------

/// Un détourage lancé, pas encore relevé.
pub struct Detourage {
    enfant: Child,
    entree: PathBuf,
    sortie: PathBuf,
}

/// Lance le détourage de `png` ; `contour` et `ombre` sont les effets demandés.
pub fn lancer(png: &[u8], contour: bool, ombre: bool, choix: Modele) -> Result<Detourage, String> {
    use std::os::windows::process::CommandExt;
    let (dll, modele) = installe(choix).ok_or("le moteur de détourage n'est pas installé")?;
    let exe = std::env::current_exe().map_err(|e| format!("exécutable introuvable : {e}"))?;
    let base = std::env::temp_dir().join(format!("neuradesk-autocollant-{}", std::process::id()));
    let entree = base.with_extension("png");
    let sortie = base.with_extension("sortie.png");
    // Un reste d'un détourage précédent ne doit pas passer pour le résultat.
    let _ = std::fs::remove_file(&sortie);
    let _ = std::fs::remove_file(erreur_de(&sortie));
    std::fs::write(&entree, png).map_err(|e| format!("image non écrite : {e}"))?;
    let enfant = Command::new(exe)
        .arg(DRAPEAU)
        .arg(&dll)
        .arg(&modele)
        .arg(&entree)
        .arg(&sortie)
        .arg(u8::from(contour).to_string())
        .arg(u8::from(ombre).to_string())
        .arg(choix.cle())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("détoureur non lancé : {e}"))?;
    Ok(Detourage { enfant, entree, sortie })
}

/// Le fichier où le sous-processus écrit SON message d'erreur.
fn erreur_de(sortie: &Path) -> PathBuf {
    sortie.with_extension("erreur.txt")
}

impl Detourage {
    /// `None` tant que ça travaille ; sinon le PNG de l'autocollant, ou l'erreur à montrer.
    pub fn relever(&mut self) -> Option<Result<Vec<u8>, String>> {
        let statut = match self.enfant.try_wait() {
            Ok(None) => return None,
            Ok(Some(statut)) => statut,
            Err(e) => return Some(Err(format!("détoureur perdu : {e}"))),
        };
        let png = std::fs::read(&self.sortie);
        let erreur = std::fs::read_to_string(erreur_de(&self.sortie)).ok();
        for f in [&self.entree, &self.sortie, &erreur_de(&self.sortie)] {
            let _ = std::fs::remove_file(f);
        }
        Some(match (png, erreur) {
            (Ok(octets), _) if statut.success() => Ok(octets),
            (_, Some(texte)) => Err(texte),
            // Ni image ni message : il est mort en route (une panique d'onnxruntime).
            _ => Err(format!("le détoureur s'est arrêté ({statut})")),
        })
    }
}

/// À appeler EN TÊTE de `main()` : si le processus a été lancé en détoureur, fait le travail et SORT.
pub fn executer_si_demande() {
    let arguments: Vec<_> = std::env::args_os().collect();
    if arguments.get(1).is_none_or(|a| a != DRAPEAU) {
        return;
    }
    let (Some(dll), Some(modele), Some(entree), Some(sortie), Some(contour), Some(ombre), Some(choix)) =
        (arguments.get(2), arguments.get(3), arguments.get(4), arguments.get(5), arguments.get(6), arguments.get(7), arguments.get(8))
    else {
        std::process::exit(2);
    };
    let (dll, modele, entree, sortie) = (Path::new(dll), Path::new(modele), Path::new(entree), PathBuf::from(sortie));
    let effets = (contour == "1", ombre == "1");
    match detourer(dll, modele, entree, effets, Modele::depuis(&choix.to_string_lossy())) {
        Ok(png) => std::process::exit(if std::fs::write(&sortie, png).is_ok() { 0 } else { 1 }),
        Err(erreur) => {
            let _ = std::fs::write(erreur_de(&sortie), erreur);
            std::process::exit(1);
        }
    }
}

/// Le travail du sous-processus : lire, passer dans le modèle, découper, habiller, encoder.
fn detourer(dll: &Path, modele: &Path, entree: &Path, (contour, ombre): (bool, bool), choix: Modele) -> Result<Vec<u8>, String> {
    use ort::session::Session;
    use ort::value::Tensor;

    let image = image::open(entree).map_err(|e| format!("image illisible : {e}"))?.to_rgba8();
    let (largeur, hauteur) = image.dimensions();
    let taille = choix.taille();
    let (moyenne, ecart) = choix.normalisation();
    let donnees = decoupage::preparer(&image, taille, moyenne, ecart);

    let environnement = ort::init_from(dll)
        .map_err(|e| format!("onnxruntime ({}) : {e}", dll.display()))?
        .with_name("neuradesk-autocollant")
        .build()
        .map_err(|e| format!("onnxruntime : {e}"))?;
    let mut session = Session::builder(&environnement)
        .map_err(|e| format!("session : {e}"))?
        .commit_from_file(modele)
        .map_err(|e| format!("modèle {} : {e}", modele.display()))?;
    let nom_entree = session.inputs().first().map(|i| i.name().to_string()).ok_or("le modèle n'a pas d'entrée")?;
    let tenseur = Tensor::from_array(([1usize, 3, taille as usize, taille as usize], donnees))
        .map_err(|e| format!("entrée du modèle : {e}"))?;
    let sorties = session.run(ort::inputs![nom_entree => tenseur]).map_err(|e| format!("exécution du modèle : {e}"))?;
    // U²-Net rend sept cartes ; la première (d0) est la fusion finale.
    let (_, carte) = sorties[0].try_extract_tensor::<f32>().map_err(|e| format!("sortie du modèle : {e}"))?;

    let masque = decoupage::masque_en_alpha(carte, taille, largeur, hauteur)?;
    let sujet = decoupage::decouper(&image, &masque);
    let fini = decoupage::avec_contour_et_ombre(&sujet, Effets::pour(largeur, hauteur, contour, ombre));
    let mut png = std::io::Cursor::new(Vec::new());
    fini.write_to(&mut png, image::ImageFormat::Png).map_err(|e| format!("PNG non encodable : {e}"))?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_empreintes_epinglees_sont_des_sha256_et_les_urls_du_https() {
        for sha in [Modele::Rapide.sha256(), Modele::Precis.sha256(), SHA256_ORT] {
            assert_eq!(sha.len(), 64);
            assert!(sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{sha}");
        }
        for url in [Modele::Rapide.url(), Modele::Precis.url(), URL_ORT.to_string()] {
            assert!(url.starts_with("https://"));
        }
    }

    #[test]
    fn le_chemin_d_erreur_est_a_cote_de_la_sortie() {
        let e = erreur_de(Path::new("C:/t/neuradesk-autocollant-1.sortie.png"));
        assert_eq!(e, Path::new("C:/t/neuradesk-autocollant-1.sortie.erreur.txt"));
    }

    #[test]
    fn le_choix_du_modele_se_relit_et_un_inconnu_retombe_sur_le_defaut() {
        for m in [Modele::Rapide, Modele::Precis] {
            assert_eq!(Modele::depuis(m.cle()), m);
        }
        assert_eq!(Modele::depuis(" precis \n"), Modele::Precis);
        assert_eq!(Modele::depuis("n'importe quoi"), Modele::DEFAUT);
        assert_eq!(Modele::DEFAUT, Modele::Precis);
    }

    #[test]
    fn les_deux_modeles_ont_leur_taille_et_leur_normalisation() {
        assert_eq!(Modele::Rapide.taille(), 320);
        assert_eq!(Modele::Precis.taille(), 1024);
        assert_eq!(Modele::Precis.normalisation(), ([0.5; 3], [1.0; 3]));
        assert_eq!(Modele::Rapide.normalisation(), (decoupage::MOYENNE, decoupage::ECART));
    }

    #[test]
    fn un_detourage_sans_moteur_installe_le_dit() {
        // Dans un profil vierge, rien n'est installé : `lancer` refuse AVANT de démarrer quoi que ce soit.
        for m in [Modele::Rapide, Modele::Precis] {
            if installe(m).is_none() {
                assert!(lancer(&[], true, true, m).is_err());
            }
        }
    }
}
