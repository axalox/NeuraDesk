//! **LA SORTIE AUDIO PROPRE À UNE APPLICATION** — ce que fait « Préférences de volume et de
//! périphérique des applications » dans les Paramètres de Windows. Le choix est retenu par Windows.
//!
//! ⚠️ Interface **NON DOCUMENTÉE** (`Windows.Media.Internal.AudioPolicyConfig`), comme `IPolicyConfig`
//! dans `audio`. Les deux identifiants connus d'EarTrumpet couvrent Windows 10 et 11 ; si aucun ne
//! répond, `Routes::nouvelle` rend `None` et le panneau n'offre pas le choix.
//!
//! Porté de `src/win/audio.rs` de `Saurabh1616/Amplura-Windows` (MIT), voir `THIRD-PARTY-NOTICES.md`.

use core::ffi::c_void;
use windows::core::{IInspectable, Interface, GUID, HRESULT, HSTRING};
use windows::Win32::Media::Audio::{eConsole, eMultimedia, eRender, EDataFlow, ERole};
use windows::Win32::System::WinRT::RoGetActivationFactory;

const CLASSE: &str = "Windows.Media.Internal.AudioPolicyConfig";
/// Windows 11 (et 10 depuis 21H2), puis les versions plus anciennes.
const INTERFACES: [GUID; 2] = [
    GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324),
    GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258),
];
/// Places dans la table de l'interface : 6 pour `IInspectable`, puis 19 méthodes sans rapport.
const PLACE_POSER: usize = 25;
const PLACE_LIRE: usize = 26;
const PREFIXE: &str = r"\\?\SWD#MMDEVAPI#";
const SUFFIXE: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

pub struct Routes(IInspectable);

impl Routes {
    pub fn nouvelle() -> Option<Self> {
        // SAFETY : COM est initialisé par l'appelant ; l'objet rendu est possédé par `IInspectable`.
        unsafe {
            let usine: IInspectable = RoGetActivationFactory(&HSTRING::from(CLASSE)).ok()?;
            INTERFACES.iter().find_map(|id| {
                let mut p = std::ptr::null_mut();
                usine.query(id, &mut p).is_ok().then(|| Self(IInspectable::from_raw(p)))
            })
        }
    }

    /// SAFETY : `place` doit être dans la table de l'interface obtenue par `nouvelle`.
    unsafe fn methode(&self, place: usize) -> *const c_void {
        *(*(self.0.as_raw() as *const *const *const c_void)).add(place)
    }

    /// Envoie le son du processus `pid` sur `sortie` ; `None` le rend à la sortie par défaut.
    pub fn poser(&self, pid: u32, sortie: Option<&str>) -> bool {
        // Un nom vide efface le choix.
        let nom = sortie.map(|d| HSTRING::from(format!("{PREFIXE}{d}{SUFFIXE}"))).unwrap_or_default();
        type Poser = unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT;
        // SAFETY : signature de la méthode n°25 ; `nom` (un HSTRING est un pointeur) vit pendant l'appel.
        unsafe {
            let f: Poser = std::mem::transmute(self.methode(PLACE_POSER));
            let brut: *mut c_void = std::mem::transmute_copy(&nom);
            [eConsole, eMultimedia].into_iter().all(|role| f(self.0.as_raw(), pid, eRender, role, brut).is_ok())
        }
    }

    /// L'identifiant de la sortie choisie pour `pid` ; `None` s'il suit la sortie par défaut.
    pub fn lire(&self, pid: u32) -> Option<String> {
        type Lire = unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut *mut c_void) -> HRESULT;
        // SAFETY : signature de la méthode n°26 ; le HSTRING rendu nous appartient et est libéré ici.
        let nom = unsafe {
            let f: Lire = std::mem::transmute(self.methode(PLACE_LIRE));
            let mut brut = std::ptr::null_mut();
            f(self.0.as_raw(), pid, eRender, eConsole, &mut brut).ok().ok()?;
            std::mem::transmute::<*mut c_void, HSTRING>(brut).to_string_lossy()
        };
        identifiant_de(&nom)
    }
}

/// `\\?\SWD#MMDEVAPI#{id}#{interface}` → `{id}`, la forme de `audio::list_outputs`.
fn identifiant_de(nom: &str) -> Option<String> {
    let reste = nom.strip_prefix(PREFIXE)?;
    Some(reste.split_once('#').map_or(reste, |(id, _)| id).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_identifiant_est_extrait_du_nom_complet() {
        let complet = format!("{PREFIXE}{{0.0.0.00000000}}.{{abc}}{SUFFIXE}");
        assert_eq!(identifiant_de(&complet).as_deref(), Some("{0.0.0.00000000}.{abc}"));
        assert_eq!(identifiant_de(""), None);
    }

    /// Windows ne retient un choix que pour un processus qui a une session audio : on en ouvre une,
    /// sans rien jouer.
    fn ouvrir_une_session_muette() -> windows::Win32::Media::Audio::IAudioClient {
        use windows::Win32::Media::Audio::{IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED};
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
        // SAFETY : objets COM locaux ; le format rendu par `GetMixFormat` vit jusqu'à la fin de l'essai.
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let client: IAudioClient = e.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, format, None).unwrap();
            client
        }
    }

    /// Ne touche QU'AU PROCESSUS D'ESSAI, et le rend à la sortie par défaut avant de finir.
    #[test]
    #[ignore]
    fn essai_reel_poser_puis_rendre_la_sortie_de_ce_processus() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        // SAFETY : initialisation COM de ce fil d'essai.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let routes = Routes::nouvelle().expect("interface introuvable");
        let pid = std::process::id();
        let _session = ouvrir_une_session_muette();
        assert_eq!(routes.lire(pid), None, "un processus neuf suit la sortie par défaut");
        let sortie = crate::win32::audio::list_outputs().pop().expect("aucune sortie");
        assert!(routes.poser(pid, Some(&sortie.id)), "poser refusé");
        let lu = routes.lire(pid);
        assert!(routes.poser(pid, None), "retour à la sortie par défaut refusé");
        assert_eq!(lu.map(|s| s.to_lowercase()), Some(sortie.id.to_lowercase()));
        assert_eq!(routes.lire(pid), None);
    }
}
