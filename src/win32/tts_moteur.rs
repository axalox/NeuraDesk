//! Le moteur de synthèse vocale — sherpa-onnx v1.12.40, chargé À LA DEMANDE.
//!
//! ⚠️ **CE MODULE NE S'EXÉCUTE QUE DANS LE SOUS-PROCESSUS `--tts-worker`** (voir
//! `win32::tts`). L'application ne lie RIEN de sherpa-onnx ni d'onnxruntime : la
//! synthèse est une fonctionnalité FACULTATIVE, installée seulement si
//! l'utilisateur le demande, et `neuradesk.exe` doit démarrer à l'identique sans
//! elle. D'où `LoadLibraryExW` + `GetProcAddress`, comme `win32::gst`. Un
//! plantage d'onnxruntime (le profil release est en `panic = "abort"`) ne
//! tue ainsi que le sous-processus, jamais les barres.
//!
//! ## La version est FIGÉE, et pour de bonnes raisons (mesuré 2026-12-03)
//!
//! * **v1.12.40** : `data_dir` (espeak-ng) est lu. Piper marche.
//! * **v2.0+** : espeak-ng est RETIRÉ — « `--vits-data-dir` is deprecated and
//!   ignored » — et Piper échoue (« phoneme_codepoints is empty »). Ne PAS monter
//!   de version sans re-mesurer.
//!
//! ## Les structures C sont recopiées À LA MAIN
//!
//! `c-api.h` @ v1.12.40, `SherpaOnnxOfflineTtsConfig`. Seul `vits` est rempli ;
//! les six autres familles de modèles (matcha, kokoro, kitten, zipvoice, pocket,
//! supertonic) restent à zéro et sont représentées par un bloc d'octets de la
//! bonne taille. Les assertions de taille ci-dessous coupent court si la
//! disposition dérive d'une version à l'autre.

use std::ffi::{c_char, c_void, CString};
use std::path::{Path, PathBuf};

use windows::core::{s, HSTRING};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, SetDllDirectoryW, LOAD_WITH_ALTERED_SEARCH_PATH,
};

/// Nom de la DLL de l'API C dans `<tts>\moteur\`.
pub const DLL_MOTEUR: &str = "sherpa-onnx-c-api.dll";

/// Combien de voix gardées chargées. Recharger coûte ~1 s (mesuré) : on garde les
/// deux dernières, de quoi alterner entre deux langues sans rechargement.
const VOIX_EN_MEMOIRE: usize = 2;

/// Réglages Piper par défaut (ceux de la ligne de commande sherpa-onnx).
const BRUIT: f32 = 0.667;
const BRUIT_DUREE: f32 = 0.8;

#[repr(C)]
struct ConfigVits {
    model: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: f32,
    noise_scale_w: f32,
    length_scale: f32,
    dict_dir: *const c_char,
}

/// `SherpaOnnxOfflineTtsModelConfig` : `vits`, `num_threads`, `debug`,
/// `provider`, puis matcha + kokoro + kitten + zipvoice + pocket + supertonic
/// (344 octets, tous à zéro).
#[repr(C)]
struct ConfigModele {
    vits: ConfigVits,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    autres_familles: [u8; 344],
}

#[repr(C)]
struct ConfigTts {
    model: ConfigModele,
    rule_fsts: *const c_char,
    max_num_sentences: i32,
    rule_fars: *const c_char,
    silence_scale: f32,
}

#[repr(C)]
struct AudioC {
    samples: *const f32,
    n: i32,
    sample_rate: i32,
}

// Calculées à la main sur `c-api.h` v1.12.40 (x64) : vits 56, modèle 416, config 448.
const _: () = assert!(std::mem::size_of::<ConfigVits>() == 56);
const _: () = assert!(std::mem::size_of::<ConfigModele>() == 416);
const _: () = assert!(std::mem::size_of::<ConfigTts>() == 448);

type FnCreer = unsafe extern "C" fn(*const ConfigTts) -> *const c_void;
type FnDetruire = unsafe extern "C" fn(*const c_void);
type FnGenerer = unsafe extern "C" fn(*const c_void, *const c_char, i32, f32) -> *const AudioC;
type FnDetruireAudio = unsafe extern "C" fn(*const AudioC);

/// De l'audio mono flottant, tel que le moteur le rend.
pub struct Audio {
    pub echantillons: Vec<f32>,
    pub hz: u32,
}

struct VoixChargee {
    dossier: PathBuf,
    tts: *const c_void,
}

pub struct Moteur {
    creer: FnCreer,
    detruire: FnDetruire,
    generer: FnGenerer,
    detruire_audio: FnDetruireAudio,
    voix: Vec<VoixChargee>,
}

/// Les trois fichiers d'une voix Piper : modèle, jetons, données espeak-ng.
#[derive(Debug, PartialEq, Eq)]
pub struct FichiersVoix {
    pub modele: PathBuf,
    pub jetons: PathBuf,
    pub espeak: PathBuf,
}

/// Cherche les fichiers d'une voix dans son dossier. Le modèle est le premier
/// `*.onnx` (pas le `.onnx.json`) ; son nom varie d'une voix à l'autre.
pub fn fichiers_voix(dossier: &Path) -> Result<FichiersVoix, String> {
    let entrees = std::fs::read_dir(dossier)
        .map_err(|e| format!("voix introuvable ({}) : {e}", dossier.display()))?;
    let mut modeles: Vec<PathBuf> = entrees
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "onnx"))
        .collect();
    modeles.sort();
    let modele = modeles.into_iter().next().ok_or("la voix n'a pas de modèle .onnx")?;
    let jetons = dossier.join("tokens.txt");
    let espeak = dossier.join("espeak-ng-data");
    if !jetons.is_file() {
        return Err("la voix n'a pas de tokens.txt".into());
    }
    if !espeak.is_dir() {
        return Err("la voix n'a pas de dossier espeak-ng-data".into());
    }
    Ok(FichiersVoix { modele, jetons, espeak })
}

fn chemin_c(chemin: &Path) -> Result<CString, String> {
    CString::new(chemin.to_string_lossy().into_owned()).map_err(|_| "chemin invalide".to_string())
}

impl Moteur {
    /// Charge la DLL depuis `dossier` (le dossier `moteur\`). Les DLL voisines
    /// (`onnxruntime.dll`…) sont trouvées dans le même dossier.
    pub fn charger(dossier: &Path) -> Result<Moteur, String> {
        let dll = dossier.join(DLL_MOTEUR);
        if !dll.is_file() {
            return Err(format!("moteur absent : {}", dll.display()));
        }
        // SAFETY : sous-processus à un seul fil, avant tout appel au moteur.
        unsafe { SetDllDirectoryW(&HSTRING::from(dossier.as_os_str())) }
            .map_err(|e| format!("SetDllDirectory : {e}"))?;
        // SAFETY : chemin absolu d'une DLL que l'utilisateur a installée.
        let module: HMODULE =
            unsafe { LoadLibraryExW(&HSTRING::from(dll.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
                .map_err(|e| format!("chargement du moteur : {e}"))?;
        macro_rules! symbole {
            ($nom:literal) => {
                // SAFETY : la signature est celle de `c-api.h` @ v1.12.40.
                match unsafe { GetProcAddress(module, s!($nom)) } {
                    Some(f) => unsafe { std::mem::transmute_copy(&f) },
                    None => return Err(format!("moteur incompatible : {} manquant", $nom)),
                }
            };
        }
        Ok(Moteur {
            creer: symbole!("SherpaOnnxCreateOfflineTts"),
            detruire: symbole!("SherpaOnnxDestroyOfflineTts"),
            generer: symbole!("SherpaOnnxOfflineTtsGenerate"),
            detruire_audio: symbole!("SherpaOnnxDestroyOfflineTtsGeneratedAudio"),
            voix: Vec::new(),
        })
    }

    fn charger_voix(&self, dossier: &Path) -> Result<*const c_void, String> {
        let f = fichiers_voix(dossier)?;
        let (modele, jetons, espeak) = (chemin_c(&f.modele)?, chemin_c(&f.jetons)?, chemin_c(&f.espeak)?);
        let cpu = CString::new("cpu").map_err(|_| "cpu")?;
        // SAFETY : tout à zéro est une configuration valide (pointeurs nuls = absent).
        let mut config: ConfigTts = unsafe { std::mem::zeroed() };
        config.model.vits = ConfigVits {
            model: modele.as_ptr(),
            lexicon: std::ptr::null(),
            tokens: jetons.as_ptr(),
            data_dir: espeak.as_ptr(),
            noise_scale: BRUIT,
            noise_scale_w: BRUIT_DUREE,
            length_scale: 1.0,
            dict_dir: std::ptr::null(),
        };
        config.model.num_threads = 2;
        config.model.provider = cpu.as_ptr();
        config.max_num_sentences = 1;
        config.silence_scale = 0.2;
        // SAFETY : `config` et les chaînes vivent jusqu'à la fin de l'appel ;
        // le moteur copie ce dont il a besoin.
        let tts = unsafe { (self.creer)(&config) };
        if tts.is_null() {
            return Err(format!("le moteur refuse la voix {}", dossier.display()));
        }
        Ok(tts)
    }

    /// Rend le moteur de la voix `dossier`, la chargeant si besoin (et
    /// déchargeant la plus ancienne au-delà de [`VOIX_EN_MEMOIRE`]).
    fn voix(&mut self, dossier: &Path) -> Result<*const c_void, String> {
        if let Some(i) = self.voix.iter().position(|v| v.dossier == dossier) {
            let v = self.voix.remove(i);
            let tts = v.tts;
            self.voix.push(v);
            return Ok(tts);
        }
        let tts = self.charger_voix(dossier)?;
        if self.voix.len() >= VOIX_EN_MEMOIRE {
            let ancienne = self.voix.remove(0);
            // SAFETY : pointeur issu de `creer`, retiré de la liste juste avant.
            unsafe { (self.detruire)(ancienne.tts) };
        }
        self.voix.push(VoixChargee { dossier: dossier.to_path_buf(), tts });
        Ok(tts)
    }

    /// Synthétise `texte`. `vitesse` : 1.0 normal, 1.5 plus vite. `sid` : le
    /// locuteur (0 pour une voix à locuteur unique).
    pub fn synthetiser(&mut self, dossier: &Path, texte: &str, vitesse: f32, sid: i32) -> Result<Audio, String> {
        let tts = self.voix(dossier)?;
        let texte = CString::new(texte.replace('\0', " ")).map_err(|_| "texte invalide")?;
        // SAFETY : `tts` est vivant (dans `self.voix`), `texte` est terminé par NUL.
        let audio = unsafe { (self.generer)(tts, texte.as_ptr(), sid, vitesse.clamp(0.25, 4.0)) };
        if audio.is_null() {
            return Err("la synthèse n'a rien produit".into());
        }
        // SAFETY : `audio` pointe un AudioC valide jusqu'à `detruire_audio`.
        let resultat = unsafe {
            let a = &*audio;
            if a.samples.is_null() || a.n <= 0 || a.sample_rate <= 0 {
                Err("audio vide".to_string())
            } else {
                Ok(Audio {
                    echantillons: std::slice::from_raw_parts(a.samples, a.n as usize).to_vec(),
                    hz: a.sample_rate as u32,
                })
            }
        };
        // SAFETY : libère exactement ce que `generer` a rendu.
        unsafe { (self.detruire_audio)(audio) };
        resultat
    }
}

impl Moteur {
    /// Décharge toutes les voix : la suivante se rechargera et réinstallera espeak (langue, données).
    /// ⛔ espeak est un état GLOBAL du processus : Kitten y met sa langue et ses données, et une voix
    /// Piper déjà chargée ne les réinstalle pas (elle parlerait alors avec la mauvaise langue).
    pub fn oublier_les_voix(&mut self) {
        for v in self.voix.drain(..) {
            // SAFETY : chaque `tts` vient de `creer` et n'est détruit qu'ici.
            unsafe { (self.detruire)(v.tts) };
        }
    }
}

impl Drop for Moteur {
    fn drop(&mut self) {
        self.oublier_les_voix();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier_temp(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nd-tts-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn fichiers_voix_trouve_le_modele_les_jetons_et_espeak() {
        let d = dossier_temp("ok");
        std::fs::write(d.join("fr_FR-siwis-medium.onnx"), b"x").unwrap();
        std::fs::write(d.join("fr_FR-siwis-medium.onnx.json"), b"{}").unwrap();
        std::fs::write(d.join("tokens.txt"), b"x").unwrap();
        std::fs::create_dir(d.join("espeak-ng-data")).unwrap();
        let f = fichiers_voix(&d).unwrap();
        assert_eq!(f.modele, d.join("fr_FR-siwis-medium.onnx"));
        assert_eq!(f.jetons, d.join("tokens.txt"));
        assert_eq!(f.espeak, d.join("espeak-ng-data"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fichiers_voix_refuse_un_dossier_sans_modele() {
        let d = dossier_temp("sans-modele");
        std::fs::write(d.join("tokens.txt"), b"x").unwrap();
        std::fs::create_dir(d.join("espeak-ng-data")).unwrap();
        // Le `.onnx.json` seul n'est PAS un modèle.
        std::fs::write(d.join("v.onnx.json"), b"{}").unwrap();
        assert!(fichiers_voix(&d).unwrap_err().contains("modèle"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fichiers_voix_refuse_un_dossier_sans_espeak() {
        let d = dossier_temp("sans-espeak");
        std::fs::write(d.join("v.onnx"), b"x").unwrap();
        std::fs::write(d.join("tokens.txt"), b"x").unwrap();
        assert!(fichiers_voix(&d).unwrap_err().contains("espeak"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ⭐ **SUR LE VRAI MOTEUR** — à lancer à la main :
    /// `NEURADESK_TTS_DIR=<dossier avec moteur\ et voix\fr_FR-siwis-medium\>
    /// cargo test --bins essai_reel_piper -- --ignored --nocapture`.
    /// Mesure le chargement (1re phrase) contre la voix déjà chargée (2e), puis
    /// JOUE la 1re sur la sortie par défaut : il FAUT l'entendre.
    #[test]
    #[ignore]
    fn essai_reel_piper_francais_puis_lecture() {
        use crate::win32::tts::{dossier_moteur, dossier_tts};
        let base = dossier_tts().expect("dossier d'installation");
        let mut moteur = Moteur::charger(&dossier_moteur(&base)).expect("moteur");
        let voix = base.join("voix").join("fr_FR-siwis-medium");

        let debut = std::time::Instant::now();
        let a = moteur
            .synthetiser(&voix, "Bonjour, vous avez reçu un nouveau message de Marie.", 1.0, 0)
            .expect("1re synthèse");
        let premiere = debut.elapsed();
        let debut = std::time::Instant::now();
        let b = moteur.synthetiser(&voix, "Le rendez-vous est confirmé.", 1.0, 0).expect("2e synthèse");
        let seconde = debut.elapsed();

        let duree = |x: &Audio| x.echantillons.len() as f32 / x.hz as f32;
        let crete = a.echantillons.iter().fold(0.0f32, |m, e| m.max(e.abs()));
        println!(
            "1re : {:?} pour {:.2} s d'audio ({} Hz, crête {crete:.2}) ; 2e : {:?} pour {:.2} s",
            premiere, duree(&a), a.hz, seconde, duree(&b)
        );
        assert!(duree(&a) > 2.0 && duree(&b) > 1.0, "audio trop court");
        assert!(crete > 0.05 && crete <= 1.0, "audio silencieux ou saturé : {crete}");
        assert!(seconde < premiere, "la voix chargée doit être plus rapide que le chargement");

        let bilan = crate::win32::tts_lecteur::jouer(&[], &a.echantillons, a.hz).attendre();
        assert!(bilan.erreurs.is_empty() && bilan.replis == 0, "{bilan:?}");
    }

    #[test]
    fn charger_refuse_un_dossier_sans_dll() {
        let d = dossier_temp("sans-dll");
        assert!(Moteur::charger(&d).err().unwrap().contains("moteur absent"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
