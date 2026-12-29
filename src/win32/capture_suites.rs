//! **CE QU'ON TIRE D'UNE CAPTURE EN TÂCHE DE FOND** — lire ses QR codes,
//! l'exporter en PDF. Les fils déposent leur retour dans une file PARTAGÉE (un
//! `thread_local` écrit par un fil de fond ne serait lu par personne), que la
//! fenêtre de capture relève à chaque image (`relever`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::win32::lecture_qr;

enum Retour {
    Codes(Vec<String>),
    Pdf(Result<(), String>),
}

/// La capture en cours : un retour né d'une capture précédente est ignoré.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static ARRIVES: Mutex<Vec<(u64, Retour)>> = Mutex::new(Vec::new());

thread_local! {
    /// Les codes lus dans la capture ; `None` = pas demandés.
    static CODES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Une nouvelle capture (ou la fenêtre rouverte) : tout ce qui précède tombe.
pub fn oublier() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    CODES.with(|c| *c.borrow_mut() = None);
}

fn en_fond(travail: impl FnOnce() -> Retour + Send + 'static) {
    let generation = GENERATION.load(Ordering::SeqCst);
    let lance = std::thread::Builder::new().name("capture-suite".into()).spawn(move || {
        let retour = travail();
        if let Ok(mut arrives) = ARRIVES.lock() {
            arrives.push((generation, retour));
        }
    });
    if let Err(erreur) = lance {
        crate::diag!("[capture-applet] fil impossible : {erreur}");
    }
}

pub fn lire_les_codes(rgba: Vec<u8>, largeur: u32, hauteur: u32) {
    en_fond(move || Retour::Codes(lecture_qr::lire(&rgba, largeur, hauteur)));
}

pub fn exporter_pdf(png: Vec<u8>, destination: PathBuf) {
    en_fond(move || {
        let resultat = crate::win32::pdf_images::exporter_png(&png, &destination);
        // Journalisé ICI : une nouvelle capture fait ignorer le retour.
        if let Err(erreur) = &resultat {
            crate::diag!("[capture-applet] PDF : {erreur}");
        }
        Retour::Pdf(resultat)
    });
}

/// Ce qui est revenu depuis la dernière image : le compte rendu à afficher.
pub fn relever() -> Option<String> {
    let arrives = std::mem::take(&mut *ARRIVES.lock().ok()?);
    let courante = GENERATION.load(Ordering::SeqCst);
    let mut statut = None;
    for (generation, retour) in arrives {
        if generation != courante {
            continue;
        }
        statut = Some(match retour {
            Retour::Codes(codes) => {
                let compte = match codes.len() {
                    0 => "Aucun QR code trouvé dans cette capture".to_string(),
                    1 => "Un QR code lu".to_string(),
                    n => format!("{n} QR codes lus"),
                };
                CODES.with(|c| *c.borrow_mut() = Some(codes));
                compte
            }
            Retour::Pdf(Ok(())) => "PDF enregistré".to_string(),
            Retour::Pdf(Err(_)) => "Impossible d'exporter en PDF".to_string(),
        });
    }
    statut
}

/// Les codes pour la page : `null`, ou le texte de chacun et s'il s'ouvre.
pub fn etat_json() -> serde_json::Value {
    CODES.with(|c| {
        serde_json::json!(c.borrow().as_ref().map(|codes| codes
            .iter()
            .map(|t| serde_json::json!({ "texte": t, "ouvrable": lecture_qr::lien_ouvrable(t).is_some() }))
            .collect::<Vec<_>>()))
    })
}

/// Le texte du code n° `indice` — la page n'envoie qu'un numéro.
pub fn code(indice: &str) -> Option<String> {
    let indice: usize = indice.parse().ok()?;
    CODES.with(|c| c.borrow().as_ref()?.get(indice).cloned())
}

/// Ouvre l'adresse du code n° `indice`, après l'avoir revalidée ici.
pub fn ouvrir(indice: &str) -> bool {
    let Some(texte) = code(indice) else { return false };
    let Some(lien) = lecture_qr::lien_ouvrable(&texte) else { return false };
    let resultat =
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(lien), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // Au-delà de 32, `ShellExecuteW` a réussi.
    resultat.0 as usize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un numéro inconnu ou un texte qui n'est pas une adresse n'ouvre rien, et
    /// une nouvelle capture oublie les codes.
    #[test]
    fn la_page_ne_designe_qu_un_code_connu() {
        CODES.with(|c| *c.borrow_mut() = Some(vec!["file:///C:/x".into(), "https://example.org".into()]));
        assert_eq!(code("1").as_deref(), Some("https://example.org"));
        assert_eq!(code("2"), None);
        assert_eq!(code("-1"), None);
        assert!(!ouvrir("0"));
        assert!(!ouvrir("9"));
        let etat = etat_json();
        assert_eq!(etat[0]["ouvrable"], serde_json::json!(false));
        assert_eq!(etat[1]["ouvrable"], serde_json::json!(true));
        oublier();
        assert_eq!(etat_json(), serde_json::Value::Null);
    }
}
