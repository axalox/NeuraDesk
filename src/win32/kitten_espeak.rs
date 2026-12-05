//! espeak-ng, appelé dans la DLL de sherpa-onnx (`sherpa-onnx-c-api.dll`).
//!
//! La DLL v1.12.40 EXPORTE toute l'API d'espeak (`espeak_Initialize`,
//! `espeak_SetVoiceByName`, `espeak_TextToPhonemes`…) : pas de seconde DLL à
//! télécharger. Seules les DONNÉES (`espeak-ng-data`, ~18 Mo dépliées) sont à
//! part — elles sont les mêmes que celles des voix Piper.
//!
//! ⛔ espeak a un ÉTAT GLOBAL (la voix courante) : on choisit la voix avant
//! CHAQUE phonémisation, et on n'appelle depuis un seul fil (le sous-processus
//! de synthèse n'en a qu'un).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

use windows::core::{s, HSTRING};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, SetDllDirectoryW, LOAD_WITH_ALTERED_SEARCH_PATH};

use super::kitten_frontend::Phonemiseur;
use super::tts_moteur::DLL_MOTEUR;

/// `AUDIO_OUTPUT_SYNCHRONOUS` : espeak ne joue rien, il rend ses résultats.
const SORTIE_SYNCHRONE: c_int = 2;
/// Mode de `espeak_TextToPhonemes` : phonèmes IPA (bit 1), séparés par un
/// caractère de liaison (bit 7) = U+0361 (octets 8 et suivants).
const MODE_IPA_AVEC_LIAISON: c_int = 0x02 | (1 << 7) | (0x361 << 8);
/// Le texte est de l'UTF-8.
const TEXTE_UTF8: c_int = 1;
/// Garde-fou : jamais plus de morceaux que cela pour un seul texte (une boucle sans fin
/// si espeak ne rendait pas le pointeur à nul).
const MORCEAUX_MAX: usize = 10_000;

type FnInitialiser = unsafe extern "C" fn(c_int, c_int, *const c_char, c_int) -> c_int;
type FnVoix = unsafe extern "C" fn(*const c_char) -> c_int;
type FnPhonemes = unsafe extern "C" fn(*mut *const c_void, c_int, c_int) -> *const c_char;

/// espeak-ng, initialisé sur un dossier de données, avec la voix de la langue en cours.
pub struct Espeak {
    voix: FnVoix,
    phonemes: FnPhonemes,
}

/// Le nom de la voix espeak d'une langue de Kitten (les identifiants de `phonemizer`).
pub fn voix_espeak(langue: &str) -> Option<&'static str> {
    Some(match langue {
        "fr" => "roa/fr",
        "de" => "gmw/de",
        "es" => "roa/es",
        "it" => "roa/it",
        "pt" => "roa/pt-br",
        "ru" => "zle/ru",
        "hi" => "inc/hi",
        _ => return None,
    })
}

impl Espeak {
    /// Charge la DLL de sherpa (`dossier_moteur`) et initialise espeak sur `donnees`.
    pub fn charger(dossier_moteur: &Path, donnees: &Path) -> Result<Espeak, String> {
        if !donnees.is_dir() {
            return Err(format!("données espeak absentes : {}", donnees.display()));
        }
        let dll = dossier_moteur.join(DLL_MOTEUR);
        // SAFETY : sous-processus à un seul fil ; chemins d'une installation de l'utilisateur.
        let module: HMODULE = unsafe {
            SetDllDirectoryW(&HSTRING::from(dossier_moteur.as_os_str())).map_err(|e| format!("SetDllDirectory : {e}"))?;
            LoadLibraryExW(&HSTRING::from(dll.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH)
                .map_err(|e| format!("chargement du moteur : {e}"))?
        };
        macro_rules! symbole {
            ($nom:literal) => {
                // SAFETY : signature de `espeak_ng.h` / `speak_lib.h`.
                match unsafe { GetProcAddress(module, s!($nom)) } {
                    Some(f) => unsafe { std::mem::transmute_copy(&f) },
                    None => return Err(format!("moteur incompatible : {} manquant", $nom)),
                }
            };
        }
        let initialiser: FnInitialiser = symbole!("espeak_Initialize");
        let donnees_c = CString::new(donnees.to_string_lossy().into_owned()).map_err(|_| "chemin invalide".to_string())?;
        // SAFETY : `donnees_c` vit jusqu'à la fin de l'appel ; espeak copie le chemin.
        let frequence = unsafe { initialiser(SORTIE_SYNCHRONE, 0, donnees_c.as_ptr(), 0) };
        if frequence < 0 {
            return Err(format!("espeak refuse les données ({})", donnees.display()));
        }
        Ok(Espeak { voix: symbole!("espeak_SetVoiceByName"), phonemes: symbole!("espeak_TextToPhonemes") })
    }

    /// Choisit la voix d'espeak (état global : à refaire avant chaque phonémisation, voir la tête du module).
    pub fn choisir_voix(&mut self, nom: &str) -> Result<(), String> {
        let c = CString::new(nom).map_err(|_| "nom de voix invalide".to_string())?;
        // SAFETY : chaîne C valide pendant l'appel.
        if unsafe { (self.voix)(c.as_ptr()) } != 0 {
            return Err(format!("espeak ne connaît pas la voix {nom}"));
        }
        Ok(())
    }
}

impl Phonemiseur for Espeak {
    fn phonemes(&mut self, texte: &str) -> String {
        // Un NUL dans le texte couperait la chaîne C : on le remplace.
        let Ok(c) = CString::new(texte.replace('\0', " ")) else { return String::new() };
        let mut curseur: *const c_void = c.as_ptr().cast();
        let mut morceaux: Vec<String> = Vec::new();
        for _ in 0..MORCEAUX_MAX {
            if curseur.is_null() {
                break;
            }
            // SAFETY : `curseur` pointe dans `c` (ou est nul) ; espeak le fait avancer et le met
            // à nul à la fin ; la chaîne rendue est valide jusqu'à l'appel suivant (copiée ici).
            let rendu = unsafe { (self.phonemes)(&mut curseur, TEXTE_UTF8, MODE_IPA_AVEC_LIAISON) };
            if !rendu.is_null() {
                let ipa = unsafe { CStr::from_ptr(rendu) }.to_string_lossy().into_owned();
                if !ipa.is_empty() {
                    morceaux.push(ipa);
                }
            }
        }
        morceaux.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_langue_de_kitten_a_une_voix_espeak() {
        for l in ["fr", "de", "es", "it", "pt", "ru", "hi"] {
            assert!(voix_espeak(l).is_some_and(|v| v.contains('/')), "{l}");
        }
        assert_eq!(voix_espeak("en"), None, "l'anglais a son propre frontal");
    }

    /// Contre le VRAI moteur installé et les VRAIES données : les phonèmes que `phonemizer` a rendus.
    #[test]
    #[ignore = "demande le moteur TTS installé (%LOCALAPPDATA%\\NeuraDesk\\tts)"]
    fn espeak_rend_les_phonemes_du_code_python() {
        let base = crate::win32::tts::dossier_tts().expect("dossier tts");
        let donnees = base.join("voix").join("fr_FR-siwis-medium").join("espeak-ng-data");
        let mut e = Espeak::charger(&crate::win32::tts::dossier_moteur(&base), &donnees).expect("espeak");
        e.choisir_voix("roa/fr").unwrap();
        assert_eq!(e.phonemes("Bonjour"), "bɔ\u{303}ʒˈuʁ");
        assert_eq!(e.phonemes("midi"), "midˈi");
        assert!(e.choisir_voix("inexistante/xx").is_err());
    }
}
