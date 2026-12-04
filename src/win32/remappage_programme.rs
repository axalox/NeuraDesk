//! **LE PROGRAMME AU PREMIER PLAN, POUR LES RÈGLES PAR PROGRAMME** (lot 4, 2026-12-04).
//!
//! * `au_premier_plan` est appelé par le crochet à CHAQUE touche quand une règle a une portée : le
//!   résultat est donc gardé tant que la fenêtre au premier plan ne change pas (une recherche de
//!   processus par frappe serait un coût inutile dans un crochet bas niveau, qui a un délai).
//! * ⛔ **Inconnu = chaîne vide** (fenêtre lancée en administrateur, processus protégé) : le moteur
//!   n'applique alors que les règles « partout » (voir `Portee`).

use std::cell::RefCell;

use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::win32::remappage_touches::nom_de_programme;

thread_local! {
    /// `(fenêtre au premier plan, programme)` de la dernière recherche.
    static MEMOIRE: RefCell<(isize, String)> = const { RefCell::new((0, String::new())) };
}

/// Le programme de la fenêtre au premier plan, canonique (`code.exe`), ou `""` s'il est inconnu.
pub fn au_premier_plan() -> String {
    let fenetre = unsafe { GetForegroundWindow() };
    if fenetre.0.is_null() {
        return String::new();
    }
    let cle = fenetre.0 as isize;
    if let Some(connu) = MEMOIRE.with(|m| {
        let m = m.borrow();
        (m.0 == cle).then(|| m.1.clone())
    }) {
        return connu;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(fenetre, Some(&mut pid)) };
    let nom = crate::win32::app_identity::process_image_name(pid)
        .and_then(|(fichier, _)| nom_de_programme(&fichier))
        .unwrap_or_default();
    MEMOIRE.with(|m| *m.borrow_mut() = (cle, nom.clone()));
    nom
}

/// Les programmes qui ont une fenêtre ouverte, canoniques, triés, sans doublon. Sert à PROPOSER un
/// nom dans les Réglages — jamais à décider d'une règle.
pub fn ouverts() -> Vec<String> {
    let mut noms: Vec<String> =
        crate::win32::app_identity::open_windows().iter().filter_map(|f| nom_de_programme(&f.exe)).collect();
    noms.sort();
    noms.dedup();
    noms
}
