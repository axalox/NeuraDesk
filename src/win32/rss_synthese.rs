//! LES RÉSUMÉS de l'applet « Flux RSS » : le geste (un article ou la liste affichée, en mode RAPIDE ou IA) et son résultat.
//!
//! - **Rapide** (`rss_resume`) : instantané, calculé tout de suite.
//! - **IA** (`rss_ia`) : un fil à part (le modèle met de quelques secondes à une minute sur CPU) ; le résultat attend dans une boîte
//!   que `cef_rss` vide à chaque image. Une seule génération à la fois.

use std::sync::Mutex;

use crate::win32::rss_ia::{self, Langue};
use crate::win32::rss_resume;

/// Les puces du résumé rapide d'un article.
const PUCES_RAPIDES: usize = 4;
const TOKENS_ARTICLE: u32 = 260;
const TOKENS_LISTE: u32 = 380;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cible {
    Article(String),
    Liste,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Rapide,
    Ia,
}

impl Mode {
    pub fn depuis(s: &str) -> Option<Mode> {
        match s {
            "rapide" => Some(Mode::Rapide),
            "ia" => Some(Mode::Ia),
            _ => None,
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Mode::Rapide => "rapide",
            Mode::Ia => "ia",
        }
    }
}

/// Ce qu'on résume.
pub enum Entree {
    Article { titre: String, texte: String },
    /// `(titre, extrait)` de chaque article de la liste.
    Liste(Vec<(String, String)>),
}

pub struct Fini {
    pub cible: Cible,
    pub mode: Mode,
    pub texte: Result<String, String>,
}

static FINIS: Mutex<Vec<Fini>> = Mutex::new(Vec::new());

pub fn prendre_les_resultats() -> Vec<Fini> {
    std::mem::take(&mut *FINIS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Le résumé RAPIDE, tout de suite.
pub fn resume_rapide(entree: &Entree) -> String {
    match entree {
        Entree::Article { texte, .. } => rss_resume::resume_en_puces(texte, PUCES_RAPIDES),
        Entree::Liste(articles) => rss_resume::resume_de_liste(articles),
    }
}

/// Lance le résumé IA sur un fil à part. `Err` si l'IA n'est pas installée ou si un résumé est déjà en cours.
pub fn lancer_ia(cible: Cible, entree: Entree, langue: Langue) -> Result<(), String> {
    if !rss_ia::est_installe() {
        return Err("L'IA locale n'est pas installée : installez-la dans les réglages du panneau.".into());
    }
    if rss_ia::en_cours() {
        return Err("Un résumé est déjà en cours.".into());
    }
    let (systeme, utilisateur, tokens) = match &entree {
        Entree::Article { titre, texte } => {
            let (s, u) = rss_ia::prompt_article(titre, texte, langue);
            (s, u, TOKENS_ARTICLE)
        }
        Entree::Liste(articles) => {
            let (s, u) = rss_ia::prompt_liste(articles, langue);
            (s, u, TOKENS_LISTE)
        }
    };
    std::thread::Builder::new()
        .name("rss-ia-resume".into())
        .spawn(move || {
            let texte = rss_ia::generer(&systeme, &utilisateur, tokens);
            if let Err(e) = &texte {
                crate::diag!("[rss-ia] résumé : {e}");
            }
            FINIS.lock().unwrap_or_else(|e| e.into_inner()).push(Fini { cible, mode: Mode::Ia, texte });
        })
        .map(|_| ())
        .map_err(|e| format!("fil de résumé : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modes_se_lisent_et_se_nomment() {
        assert_eq!(Mode::depuis("rapide"), Some(Mode::Rapide));
        assert_eq!(Mode::depuis("ia"), Some(Mode::Ia));
        assert_eq!(Mode::depuis("autre"), None);
        assert_eq!(Mode::Ia.nom(), "ia");
    }

    #[test]
    fn le_resume_rapide_d_une_liste_garde_les_titres() {
        let r = resume_rapide(&Entree::Liste(vec![("Un titre".into(), "".into())]));
        assert_eq!(r, "• Un titre");
    }
}
