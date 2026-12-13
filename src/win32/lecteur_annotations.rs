//! Les ANNOTATIONS du Lecteur : surlignages (4 couleurs, avec une note facultative) et signets, rangés PAR LIVRE
//! (l'empreinte SHA-256 du contenu, voir `lecteur::empreinte_de`) dans `lecteur_annotations.json` — À PART du fichier du livre,
//! qui n'est jamais modifié.
//!
//! Chaque annotation s'ancre par son CFI (EPUB, MOBI, FB2…) ou la référence de page que foliate donne (PDF, CBZ).
//!
//! ⚠️ **UNE SUPPRESSION LAISSE UNE TRACE** (`supprime`, texte vidé) : la synchro (« le dernier écrit gagne », voir
//! `docs/plans/lecteur-livres.md`) doit pouvoir dire à l'autre appareil « celle-ci a disparu ». Sans trace, l'annotation
//! supprimée ici reviendrait au prochain échange. Les traces ne sont jamais affichées ni comptées.
//!
//! ⛔ **CE QUE LA PAGE ENVOIE N'EST JAMAIS CRU** : identifiants, genre et couleur sont vérifiés, les textes nettoyés et bornés.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::win32::lecteur::est_une_empreinte;

pub const COULEURS: [&str; 4] = ["jaune", "vert", "bleu", "rose"];
const ID_MAX: usize = 40;
const CFI_MAX: usize = 2048;
const EXTRAIT_MAX: usize = 600;
const NOTE_MAX: usize = 2000;
/// Par livre ; au-delà, l'ajout est refusé (un livre n'a pas dix mille surlignages, un défaut de la page oui).
pub const PAR_LIVRE_MAX: usize = 5000;
pub const LIVRES_MAX: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Surlignage,
    Signet,
}

impl Genre {
    pub fn depuis_texte(texte: &str) -> Option<Self> {
        match texte {
            "surlignage" => Some(Self::Surlignage),
            "signet" => Some(Self::Signet),
            _ => None,
        }
    }
    pub fn texte(self) -> &'static str {
        match self {
            Self::Surlignage => "surlignage",
            Self::Signet => "signet",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub id: String,
    pub genre: Genre,
    pub cfi: String,
    pub couleur: String,
    pub extrait: String,
    pub note: String,
    pub cree_ms: u64,
    pub modifie_ms: u64,
    pub supprime: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Carnet {
    livres: BTreeMap<String, Vec<Annotation>>,
}

/// Retire les caractères de contrôle (sauf le saut de ligne) et borne en CARACTÈRES.
fn nettoyer(texte: &str, max: usize) -> String {
    texte.chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect()
}

fn est_un_id(texte: &str) -> bool {
    !texte.is_empty() && texte.len() <= ID_MAX && texte.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn couleur_valide(texte: &str) -> bool {
    COULEURS.contains(&texte)
}

impl Carnet {
    /// Les annotations VISIBLES d'un livre, dans l'ordre où elles ont été créées.
    pub fn pour_le_livre(&self, livre: &str) -> Vec<&Annotation> {
        let mut liste: Vec<&Annotation> = self.livres.get(livre).map(|v| v.iter().filter(|a| !a.supprime).collect()).unwrap_or_default();
        liste.sort_by_key(|a| a.cree_ms);
        liste
    }

    /// Ajoute une annotation ; `false` si quelque chose est invalide (rien n'est alors changé). Un identifiant déjà connu
    /// REMPLACE l'ancienne (la page qui renvoie la même chose deux fois ne crée pas de doublon).
    #[allow(clippy::too_many_arguments)]
    pub fn ajouter(&mut self, livre: &str, id: &str, genre: &str, couleur: &str, cfi: &str, extrait: &str, maintenant: u64) -> bool {
        let Some(genre) = Genre::depuis_texte(genre) else { return false };
        if !est_une_empreinte(livre) || !est_un_id(id) || cfi.is_empty() || cfi.chars().count() > CFI_MAX {
            return false;
        }
        // Un signet n'a pas de couleur : on la garde vide plutôt que d'accepter n'importe quoi.
        let couleur = match genre {
            Genre::Surlignage if couleur_valide(couleur) => couleur.to_string(),
            Genre::Surlignage => return false,
            Genre::Signet => String::new(),
        };
        if !self.livres.contains_key(livre) && self.livres.len() >= LIVRES_MAX {
            return false;
        }
        let liste = self.livres.entry(livre.to_string()).or_default();
        let existante = liste.iter().position(|a| a.id == id);
        if existante.is_none() && liste.len() >= PAR_LIVRE_MAX {
            return false;
        }
        let cree_ms = existante.map(|i| liste[i].cree_ms).unwrap_or(maintenant);
        let note = existante.map(|i| liste[i].note.clone()).unwrap_or_default();
        let neuve = Annotation { id: id.to_string(), genre, cfi: cfi.to_string(), couleur, extrait: nettoyer(extrait, EXTRAIT_MAX), note, cree_ms, modifie_ms: maintenant, supprime: false };
        match existante {
            Some(i) => liste[i] = neuve,
            None => liste.push(neuve),
        }
        true
    }

    /// Change la couleur et/ou la note d'un surlignage ; `false` s'il n'existe pas (ou plus). Une couleur vide ou
    /// inconnue laisse la couleur actuelle.
    pub fn modifier(&mut self, livre: &str, id: &str, couleur: &str, note: &str, maintenant: u64) -> bool {
        let Some(a) = self.livres.get_mut(livre).and_then(|v| v.iter_mut().find(|a| a.id == id && !a.supprime)) else { return false };
        if a.genre == Genre::Surlignage && couleur_valide(couleur) {
            a.couleur = couleur.to_string();
        }
        a.note = nettoyer(note, NOTE_MAX);
        a.modifie_ms = maintenant;
        true
    }

    /// TOUTES les annotations, traces de suppression comprises, avec le livre auquel elles appartiennent (pour la synchro).
    pub fn toutes(&self) -> impl Iterator<Item = (&str, &Annotation)> {
        self.livres.iter().flat_map(|(livre, liste)| liste.iter().map(move |a| (livre.as_str(), a)))
    }

    /// Pose TELLE QUELLE une annotation venue de la synchro (déjà vérifiée par l'appelant) : elle remplace celle de même
    /// identifiant, sinon s'ajoute. `false` si une limite l'interdit — rien n'est alors changé.
    pub fn poser_distante(&mut self, livre: &str, a: Annotation) -> bool {
        if !est_une_empreinte(livre) || !est_un_id(&a.id) {
            return false;
        }
        if !self.livres.contains_key(livre) && self.livres.len() >= LIVRES_MAX {
            return false;
        }
        let liste = self.livres.entry(livre.to_string()).or_default();
        match liste.iter().position(|x| x.id == a.id) {
            Some(i) => liste[i] = a,
            None if liste.len() >= PAR_LIVRE_MAX => return false,
            None => liste.push(a),
        }
        true
    }

    /// Supprime en laissant la trace (voir l'en-tête). `false` si elle n'existe pas ou l'est déjà.
    pub fn supprimer(&mut self, livre: &str, id: &str, maintenant: u64) -> bool {
        let Some(a) = self.livres.get_mut(livre).and_then(|v| v.iter_mut().find(|a| a.id == id && !a.supprime)) else { return false };
        a.supprime = true;
        a.extrait.clear();
        a.note.clear();
        a.modifie_ms = maintenant;
        true
    }

    pub fn en_json(&self) -> Value {
        let livres: serde_json::Map<String, Value> = self.livres.iter().map(|(id, liste)| (id.clone(), Value::Array(liste.iter().map(Annotation::en_json).collect()))).collect();
        json!({ "version": 1, "livres": livres })
    }

    /// Lecture tolérante : un fichier abîmé ou une entrée invalide est ignoré, jamais une erreur.
    pub fn depuis_json(texte: &str) -> Self {
        let mut carnet = Self::default();
        let Ok(valeur) = serde_json::from_str::<Value>(texte) else { return carnet };
        let Some(livres) = valeur.get("livres").and_then(Value::as_object) else { return carnet };
        for (livre, liste) in livres {
            if !est_une_empreinte(livre) || carnet.livres.len() >= LIVRES_MAX {
                continue;
            }
            let Some(liste) = liste.as_array() else { continue };
            let entrees: Vec<Annotation> = liste.iter().filter_map(Annotation::depuis_json).take(PAR_LIVRE_MAX).collect();
            if !entrees.is_empty() {
                carnet.livres.insert(livre.clone(), entrees);
            }
        }
        carnet
    }
}

impl Annotation {
    /// Ce que la page reçoit (jamais une trace de suppression : `pour_le_livre` les écarte).
    pub fn en_json(&self) -> Value {
        json!({
            "id": self.id, "genre": self.genre.texte(), "cfi": self.cfi, "couleur": self.couleur, "extrait": self.extrait,
            "note": self.note, "creeMs": self.cree_ms, "modifieMs": self.modifie_ms, "supprime": self.supprime,
        })
    }

    fn depuis_json(v: &Value) -> Option<Self> {
        let texte = |cle: &str| v.get(cle).and_then(Value::as_str).unwrap_or("");
        let nombre = |cle: &str| v.get(cle).and_then(Value::as_u64).unwrap_or(0);
        let genre = Genre::depuis_texte(texte("genre"))?;
        let (id, cfi) = (texte("id"), texte("cfi"));
        if !est_un_id(id) || cfi.is_empty() || cfi.chars().count() > CFI_MAX {
            return None;
        }
        let couleur = if genre == Genre::Surlignage && couleur_valide(texte("couleur")) { texte("couleur").to_string() } else if genre == Genre::Surlignage { "jaune".to_string() } else { String::new() };
        Some(Self {
            id: id.to_string(),
            genre,
            cfi: cfi.to_string(),
            couleur,
            extrait: nettoyer(texte("extrait"), EXTRAIT_MAX),
            note: nettoyer(texte("note"), NOTE_MAX),
            cree_ms: nombre("creeMs"),
            modifie_ms: nombre("modifieMs"),
            supprime: v.get("supprime").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn livre() -> String {
        "a".repeat(64)
    }

    #[test]
    fn un_surlignage_s_ajoute_et_se_relit() {
        let mut c = Carnet::default();
        assert!(c.ajouter(&livre(), "x1", "surlignage", "vert", "epubcfi(/6/4)", "un extrait", 10));
        let liste = c.pour_le_livre(&livre());
        assert_eq!(liste.len(), 1);
        assert_eq!((liste[0].couleur.as_str(), liste[0].extrait.as_str(), liste[0].cree_ms), ("vert", "un extrait", 10));
    }

    #[test]
    fn ce_qui_est_invalide_est_refuse_sans_rien_changer() {
        let mut c = Carnet::default();
        assert!(!c.ajouter("pas-une-empreinte", "x1", "surlignage", "vert", "cfi", "", 1), "livre");
        assert!(!c.ajouter(&livre(), "x 1", "surlignage", "vert", "cfi", "", 1), "id avec espace");
        assert!(!c.ajouter(&livre(), "", "surlignage", "vert", "cfi", "", 1), "id vide");
        assert!(!c.ajouter(&livre(), "x1", "gribouillis", "vert", "cfi", "", 1), "genre");
        assert!(!c.ajouter(&livre(), "x1", "surlignage", "fuchsia", "cfi", "", 1), "couleur");
        assert!(!c.ajouter(&livre(), "x1", "surlignage", "vert", "", "", 1), "cfi vide");
        assert!(!c.ajouter(&livre(), "x1", "surlignage", "vert", &"c".repeat(CFI_MAX + 1), "", 1), "cfi trop long");
        assert!(c.pour_le_livre(&livre()).is_empty());
    }

    #[test]
    fn un_signet_n_a_pas_de_couleur() {
        let mut c = Carnet::default();
        assert!(c.ajouter(&livre(), "s1", "signet", "n'importe quoi", "cfi", "", 1));
        assert_eq!(c.pour_le_livre(&livre())[0].couleur, "");
    }

    #[test]
    fn renvoyer_le_meme_id_remplace_sans_doublon_et_garde_la_note_et_la_date() {
        let mut c = Carnet::default();
        c.ajouter(&livre(), "x1", "surlignage", "vert", "cfi", "e", 10);
        c.modifier(&livre(), "x1", "", "ma note", 20);
        c.ajouter(&livre(), "x1", "surlignage", "rose", "cfi2", "e2", 30);
        let liste = c.pour_le_livre(&livre());
        assert_eq!(liste.len(), 1);
        assert_eq!((liste[0].couleur.as_str(), liste[0].note.as_str(), liste[0].cree_ms, liste[0].modifie_ms), ("rose", "ma note", 10, 30));
    }

    #[test]
    fn modifier_change_la_couleur_et_la_note_mais_ignore_une_couleur_inconnue() {
        let mut c = Carnet::default();
        c.ajouter(&livre(), "x1", "surlignage", "jaune", "cfi", "e", 1);
        assert!(c.modifier(&livre(), "x1", "bleu", "a\u{7}b\nc", 5));
        let a = c.pour_le_livre(&livre())[0].clone();
        assert_eq!((a.couleur.as_str(), a.note.as_str()), ("bleu", "ab\nc"), "les caractères de contrôle partent, le saut de ligne reste");
        assert!(c.modifier(&livre(), "x1", "fuchsia", "", 6));
        assert_eq!(c.pour_le_livre(&livre())[0].couleur, "bleu");
        assert!(!c.modifier(&livre(), "absent", "bleu", "", 7));
    }

    #[test]
    fn supprimer_cache_l_annotation_mais_garde_une_trace_pour_la_synchro() {
        let mut c = Carnet::default();
        c.ajouter(&livre(), "x1", "surlignage", "jaune", "cfi", "texte secret", 1);
        c.modifier(&livre(), "x1", "", "note secrète", 2);
        assert!(c.supprimer(&livre(), "x1", 9));
        assert!(c.pour_le_livre(&livre()).is_empty());
        assert!(!c.supprimer(&livre(), "x1", 10), "déjà supprimée");
        let json = c.en_json().to_string();
        assert!(json.contains("\"supprime\":true") && json.contains("\"modifieMs\":9"));
        assert!(!json.contains("secret"), "le texte d'une annotation supprimée ne reste pas sur disque");
    }

    #[test]
    fn le_json_fait_l_aller_retour_et_un_fichier_abime_ne_casse_rien() {
        let mut c = Carnet::default();
        c.ajouter(&livre(), "x1", "surlignage", "rose", "cfi", "e", 1);
        c.ajouter(&livre(), "s1", "signet", "", "cfi2", "", 2);
        assert_eq!(Carnet::depuis_json(&c.en_json().to_string()), c);
        assert_eq!(Carnet::depuis_json("pas du json"), Carnet::default());
        assert_eq!(Carnet::depuis_json("{\"livres\": 3}"), Carnet::default());
        let faux = format!("{{\"livres\":{{\"zzz\":[{{\"id\":\"a\",\"genre\":\"signet\",\"cfi\":\"c\"}}],\"{}\":[{{\"id\":\"a b\",\"genre\":\"signet\",\"cfi\":\"c\"}},{{\"id\":\"ok\",\"genre\":\"surlignage\",\"cfi\":\"c\",\"couleur\":\"?\"}}]}}}}", livre());
        let lu = Carnet::depuis_json(&faux);
        assert_eq!(lu.pour_le_livre(&livre()).len(), 1, "le livre sans empreinte et l'id invalide sont écartés");
        assert_eq!(lu.pour_le_livre(&livre())[0].couleur, "jaune", "une couleur inconnue lue du disque devient jaune");
    }

    #[test]
    fn un_livre_est_borne() {
        let mut c = Carnet::default();
        for i in 0..PAR_LIVRE_MAX {
            assert!(c.ajouter(&livre(), &format!("i{i}"), "signet", "", "cfi", "", 1));
        }
        assert!(!c.ajouter(&livre(), "de-trop", "signet", "", "cfi", "", 1));
        assert!(c.ajouter(&livre(), "i0", "signet", "", "cfi", "", 2), "remplacer une existante reste permis");
    }

    #[test]
    fn l_extrait_est_borne_en_caracteres_pas_en_octets() {
        let mut c = Carnet::default();
        c.ajouter(&livre(), "x1", "surlignage", "jaune", "cfi", &"é".repeat(EXTRAIT_MAX + 50), 1);
        assert_eq!(c.pour_le_livre(&livre())[0].extrait.chars().count(), EXTRAIT_MAX);
    }
}
