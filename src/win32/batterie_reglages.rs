//! **LES RÉGLAGES DE L'APPLET BATTERIE** — DEMANDE (2026-12-05) : masquer un appareil, le
//! renommer, régler la période de relevé et le seuil d'alerte.
//!
//! Le fichier est `%APPDATA%\NeuraDesk\batterie_reglages.toml` (sauvegardé avec le reste de la
//! configuration) :
//!
//! ```toml
//! seuil = 20          # 0 = pas d'alerte
//! periode = 60        # secondes entre deux relevés
//! [appareils."hub:logi:unit:3B980E70"]
//! nom = "Souris"      # vide = le nom des pilotes
//! masque = false
//! connu = "Logitech G502 X PLUS"   # le nom des pilotes, pour reconnaître l'appareil quand il est éteint
//! ```
//!
//! ⛔ **LA CLÉ DOIT ÊTRE STABLE D'UN RELEVÉ À L'AUTRE.** Celle des pilotes (`hub:logi:unit:…`) l'est :
//! chaque relevé est un processus neuf et la même clé est ressortie deux fois de suite. Celle de la
//! lecture interne de repli (`0:1` = récepteur + index) dépend de l'ordre d'énumération : un réglage
//! rangé dessous peut viser un autre appareil après un rebranchement. C'est accepté (le repli ne sert
//! que si l'exécutable des pilotes manque), mais on ne s'appuie JAMAIS sur elle pour autre chose.
//!
//! ⛔ **UN APPAREIL ÉTEINT RESTE LISTÉ** dans les Réglages tant qu'il a un réglage (masqué ou
//! renommé) : sinon un appareil masqué puis éteint ne pourrait plus jamais être réaffiché.
//! Un réglage revenu à ses valeurs par défaut est effacé du fichier.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::batterie_peripheriques::Niveau;
use crate::regroupement::Regroupement;

pub const SEUIL_DEFAUT: u8 = 20;
pub const SEUIL_MAX: u8 = 50;
pub const PERIODE_DEFAUT_S: u32 = 60;
pub const PERIODE_MIN_S: u32 = 30;
pub const PERIODE_MAX_S: u32 = 1800;
/// Longueur maximale d'un nom choisi (en caractères).
pub const NOM_MAX: usize = 24;
const NOM_FICHIER: &str = "batterie_reglages.toml";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReglageAppareil {
    /// Le nom choisi ; vide = celui des pilotes.
    pub nom: String,
    pub masque: bool,
    /// Le nom des pilotes à la dernière modification (pour lister un appareil absent).
    pub connu: String,
}

impl ReglageAppareil {
    fn est_par_defaut(&self) -> bool {
        self.nom.is_empty() && !self.masque
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reglages {
    /// Pourcentage à partir duquel on prévient ; 0 = jamais.
    pub seuil: u8,
    pub periode_s: u32,
    pub appareils: BTreeMap<String, ReglageAppareil>,
}

impl Default for Reglages {
    fn default() -> Self {
        Self { seuil: SEUIL_DEFAUT, periode_s: PERIODE_DEFAUT_S, appareils: BTreeMap::new() }
    }
}

/// Une ligne de la page Réglages : un appareil présent, ou absent mais qui a un réglage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ligne {
    pub cle: String,
    /// Le nom des pilotes.
    pub nom_pilote: String,
    /// Le nom choisi (vide = aucun).
    pub nom_perso: String,
    pub masque: bool,
    pub present: bool,
    pub pourcent: Option<u8>,
}

fn borner_seuil(valeur: i64) -> u8 {
    valeur.clamp(0, i64::from(SEUIL_MAX)) as u8
}

fn borner_periode(valeur: i64) -> u32 {
    valeur.clamp(i64::from(PERIODE_MIN_S), i64::from(PERIODE_MAX_S)) as u32
}

/// Un nom choisi : espaces retirés aux bords, longueur bornée, sauts de ligne interdits.
fn nettoyer_nom(nom: &str) -> String {
    nom.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(NOM_MAX).collect()
}

impl Reglages {
    /// Relit le fichier. Une valeur illisible retombe sur son défaut, jamais sur une erreur : le
    /// réglage d'un utilisateur ne doit pas empêcher l'applet de démarrer.
    pub fn depuis_toml(texte: &str) -> Self {
        let Ok(table) = toml::from_str::<toml::Table>(texte) else { return Self::default() };
        let mut reglages = Self::default();
        if let Some(seuil) = table.get("seuil").and_then(toml::Value::as_integer) {
            reglages.seuil = borner_seuil(seuil);
        }
        if let Some(periode) = table.get("periode").and_then(toml::Value::as_integer) {
            reglages.periode_s = borner_periode(periode);
        }
        if let Some(appareils) = table.get("appareils").and_then(toml::Value::as_table) {
            for (cle, valeur) in appareils {
                let Some(ligne) = valeur.as_table() else { continue };
                let texte = |champ: &str| ligne.get(champ).and_then(toml::Value::as_str).unwrap_or("");
                let reglage = ReglageAppareil {
                    nom: nettoyer_nom(texte("nom")),
                    masque: ligne.get("masque").and_then(toml::Value::as_bool).unwrap_or(false),
                    connu: texte("connu").to_string(),
                };
                if !cle.is_empty() && !reglage.est_par_defaut() {
                    reglages.appareils.insert(cle.clone(), reglage);
                }
            }
        }
        reglages
    }

    pub fn vers_toml(&self) -> String {
        let mut table = toml::Table::new();
        table.insert("seuil".into(), toml::Value::Integer(i64::from(self.seuil)));
        table.insert("periode".into(), toml::Value::Integer(i64::from(self.periode_s)));
        let mut appareils = toml::Table::new();
        for (cle, reglage) in self.appareils.iter().filter(|(_, r)| !r.est_par_defaut()) {
            let mut ligne = toml::Table::new();
            ligne.insert("nom".into(), toml::Value::String(reglage.nom.clone()));
            ligne.insert("masque".into(), toml::Value::Boolean(reglage.masque));
            ligne.insert("connu".into(), toml::Value::String(reglage.connu.clone()));
            appareils.insert(cle.clone(), toml::Value::Table(ligne));
        }
        table.insert("appareils".into(), toml::Value::Table(appareils));
        toml::to_string(&table).unwrap_or_default()
    }

    pub fn periode(&self) -> Duration {
        Duration::from_secs(u64::from(self.periode_s))
    }

    /// Pose le nom d'un appareil ; `nom_pilote` est mémorisé pour le reconnaître plus tard.
    /// ⛔ Un `nom_pilote` VIDE (appareil absent à cet instant) n'écrase pas celui déjà mémorisé.
    pub fn poser_nom(&mut self, cle: &str, nom: &str, nom_pilote: &str) {
        let reglage = self.appareils.entry(cle.to_string()).or_default();
        reglage.nom = nettoyer_nom(nom);
        if !nom_pilote.is_empty() {
            reglage.connu = nom_pilote.to_string();
        }
        self.oublier_si_par_defaut(cle);
    }

    pub fn poser_masque(&mut self, cle: &str, masque: bool, nom_pilote: &str) {
        let reglage = self.appareils.entry(cle.to_string()).or_default();
        reglage.masque = masque;
        if !nom_pilote.is_empty() {
            reglage.connu = nom_pilote.to_string();
        }
        self.oublier_si_par_defaut(cle);
    }

    fn oublier_si_par_defaut(&mut self, cle: &str) {
        if self.appareils.get(cle).is_some_and(ReglageAppareil::est_par_defaut) {
            self.appareils.remove(cle);
        }
    }

    /// Ce que l'affichage doit montrer : les appareils masqués ôtés, les noms choisis appliqués.
    pub fn appliquer(&self, niveaux: &[Niveau]) -> Vec<Niveau> {
        niveaux
            .iter()
            .filter(|n| !self.appareils.get(&n.cle).is_some_and(|r| r.masque))
            .map(|n| {
                let mut n = n.clone();
                if let Some(r) = self.appareils.get(&n.cle).filter(|r| !r.nom.is_empty()) {
                    n.nom = r.nom.clone();
                    n.renomme = true;
                }
                n
            })
            .collect()
    }

    /// La liste de la page Réglages : les appareils PRÉSENTS puis ceux qui ont un réglage mais
    /// ne répondent plus (éteints, débranchés).
    pub fn lignes(&self, niveaux: &[Niveau]) -> Vec<Ligne> {
        let mut lignes: Vec<Ligne> = niveaux
            .iter()
            .map(|n| {
                let r = self.appareils.get(&n.cle);
                Ligne {
                    cle: n.cle.clone(),
                    nom_pilote: n.nom.clone(),
                    nom_perso: r.map(|r| r.nom.clone()).unwrap_or_default(),
                    masque: r.is_some_and(|r| r.masque),
                    present: true,
                    pourcent: n.pourcent,
                }
            })
            .collect();
        for (cle, r) in &self.appareils {
            if niveaux.iter().any(|n| &n.cle == cle) {
                continue;
            }
            lignes.push(Ligne {
                cle: cle.clone(),
                nom_pilote: r.connu.clone(),
                nom_perso: r.nom.clone(),
                masque: r.masque,
                present: false,
                pourcent: None,
            });
        }
        lignes
    }
}

fn global() -> &'static Mutex<Reglages> {
    static REGLAGES: OnceLock<Mutex<Reglages>> = OnceLock::new();
    REGLAGES.get_or_init(|| {
        let texte = crate::config::config_path(NOM_FICHIER).and_then(|c| std::fs::read_to_string(c).ok());
        Mutex::new(texte.map(|t| Reglages::depuis_toml(&t)).unwrap_or_default())
    })
}

/// Une copie des réglages courants.
pub fn courants() -> Reglages {
    global().lock().map(|r| r.clone()).unwrap_or_default()
}

/// `Reglages::appliquer` sur les réglages courants, SANS copier la table : appelé à chaque image
/// par la barre du bas.
pub fn appliquer_courants(niveaux: &[Niveau]) -> Vec<Niveau> {
    match global().lock() {
        Ok(reglages) => reglages.appliquer(niveaux),
        Err(_) => niveaux.to_vec(),
    }
}

pub fn seuil_courant() -> u8 {
    global().lock().map(|r| r.seuil).unwrap_or(SEUIL_DEFAUT)
}

pub fn periode_courante() -> Duration {
    global().lock().map(|r| r.periode()).unwrap_or(Duration::from_secs(u64::from(PERIODE_DEFAUT_S)))
}

/// Modifie les réglages puis les enregistre (atomiquement). Rend `false` si rien n'est écrit.
fn modifier(changement: impl FnOnce(&mut Reglages)) -> bool {
    let Ok(mut reglages) = global().lock() else { return false };
    changement(&mut reglages);
    crate::config::write_config_atomique(NOM_FICHIER, reglages.vers_toml())
}

static ATTENTE: Mutex<Regroupement> = Mutex::new(Regroupement::new());

/// Comme `modifier`, pour un CURSEUR : la valeur s'applique tout de suite, le fichier est écrit
/// quand il se tait (voir `regroupement` et `ecrire_si_du`).
fn modifier_au_curseur(changement: impl FnOnce(&mut Reglages)) {
    let Ok(mut reglages) = global().lock() else { return };
    changement(&mut reglages);
    if let Ok(mut attente) = ATTENTE.lock() {
        attente.noter(Instant::now());
    }
}

/// Appelée à chaque tour par `app::run`, puis avec `forcer` en sortant.
pub fn ecrire_si_du(forcer: bool) {
    let due = ATTENTE.lock().is_ok_and(|mut attente| attente.prendre(Instant::now(), forcer));
    if due && !modifier(|_| {}) {
        // Fichier verrouillé un instant : nouvel essai après le même délai.
        let encore = ATTENTE.lock().is_ok_and(|mut attente| attente.reporter(Instant::now()));
        crate::diag!("[batterie] réglages NON écrits (nouvel essai : {encore})");
    }
}

pub fn set_seuil(seuil: i64) {
    modifier_au_curseur(|r| r.seuil = borner_seuil(seuil));
}

pub fn set_periode(secondes: i64) {
    modifier_au_curseur(|r| r.periode_s = borner_periode(secondes));
}

/// Le nom que les pilotes donnent à cet appareil À CET INSTANT (vide s'il est absent).
fn nom_pilote_actuel(cle: &str) -> String {
    super::batterie_peripheriques::instantane().into_iter().find(|n| n.cle == cle).map(|n| n.nom).unwrap_or_default()
}

pub fn set_nom(cle: &str, nom: &str) {
    let pilote = nom_pilote_actuel(cle);
    modifier(|r| r.poser_nom(cle, nom, &pilote));
}

pub fn set_masque(cle: &str, masque: bool) {
    let pilote = nom_pilote_actuel(cle);
    modifier(|r| r.poser_masque(cle, masque, &pilote));
}

/// L'état poussé à la page des Réglages (clé `batterieReglages`). La liste des appareils est
/// calculée ICI, à chaque envoi, jamais mise en cache : un appareil qui apparaît ou s'éteint doit
/// se voir sans relancer l'application.
pub fn etat_json() -> serde_json::Value {
    let reglages = courants();
    let appareils: Vec<serde_json::Value> = reglages
        .lignes(&super::batterie_peripheriques::instantane())
        .into_iter()
        .map(|l| {
            serde_json::json!({
                "cle": l.cle, "nom": l.nom_pilote, "nomPerso": l.nom_perso,
                "masque": l.masque, "present": l.present,
            })
        })
        .collect();
    serde_json::json!({
        "seuil": reglages.seuil, "seuilMax": SEUIL_MAX,
        "periode": reglages.periode_s, "periodeMin": PERIODE_MIN_S, "periodeMax": PERIODE_MAX_S,
        "nomMax": NOM_MAX,
        "appareils": appareils,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn souris() -> Niveau {
        Niveau::lu("hub:logi:unit:3B980E70", "Logitech G502 X PLUS", 47, false)
    }

    #[test]
    fn les_valeurs_par_defaut_sont_celles_de_la_demande() {
        let r = Reglages::default();
        assert_eq!((r.seuil, r.periode_s), (20, 60));
        assert_eq!(Reglages::depuis_toml(""), r, "fichier vide = défauts");
        assert_eq!(Reglages::depuis_toml("n'importe quoi ="), r, "fichier abîmé = défauts");
    }

    #[test]
    fn les_valeurs_hors_bornes_sont_ramenees_dans_les_bornes() {
        let r = Reglages::depuis_toml("seuil = 999\nperiode = 1");
        assert_eq!((r.seuil, r.periode_s), (SEUIL_MAX, PERIODE_MIN_S));
        let r = Reglages::depuis_toml("seuil = -4\nperiode = 99999");
        assert_eq!((r.seuil, r.periode_s), (0, PERIODE_MAX_S));
        let r = Reglages::depuis_toml("seuil = \"vingt\"");
        assert_eq!(r.seuil, SEUIL_DEFAUT, "une valeur du mauvais type retombe sur le défaut");
    }

    #[test]
    fn le_fichier_se_relit_a_l_identique_cles_a_deux_points_comprises() {
        let mut r = Reglages { seuil: 15, periode_s: 300, ..Reglages::default() };
        r.poser_nom("hub:logi:unit:3B980E70", "Souris \"bureau\"", "Logitech G502 X PLUS");
        r.poser_masque("hub:ble:AA:BB", true, "Enceinte");
        assert_eq!(Reglages::depuis_toml(&r.vers_toml()), r);
    }

    #[test]
    fn un_reglage_revenu_au_defaut_est_efface() {
        let mut r = Reglages::default();
        r.poser_masque("k", true, "X");
        assert!(r.appareils.contains_key("k"));
        r.poser_masque("k", false, "X");
        assert!(r.appareils.is_empty(), "plus rien de personnalisé : plus d'entrée");
        r.poser_nom("k", "  ", "X");
        assert!(r.appareils.is_empty(), "un nom blanc n'est pas un nom");
    }

    /// ⛔ Un appareil ABSENT (nom des pilotes inconnu à cet instant) ne doit pas effacer le nom
    /// mémorisé : la page des Réglages afficherait alors une ligne sans nom.
    #[test]
    fn un_nom_de_pilote_vide_n_efface_pas_celui_qui_est_memorise() {
        let mut r = Reglages::default();
        r.poser_masque("hub:casque", true, "Casque Pro");
        r.poser_nom("hub:casque", "Mon casque", "");
        assert_eq!(r.appareils["hub:casque"].connu, "Casque Pro");
        r.poser_masque("hub:casque", false, "");
        assert_eq!(r.appareils["hub:casque"].connu, "Casque Pro", "il garde un nom, donc l'entrée reste");
    }

    #[test]
    fn le_nom_choisi_est_borne_et_sans_saut_de_ligne() {
        let mut r = Reglages::default();
        r.poser_nom("k", &format!("  {}\n  ", "a".repeat(80)), "X");
        assert_eq!(r.appareils["k"].nom.chars().count(), NOM_MAX);
        assert!(!r.appareils["k"].nom.contains('\n'));
    }

    #[test]
    fn un_appareil_masque_disparait_et_un_nom_choisi_remplace_celui_des_pilotes() {
        let mut r = Reglages::default();
        let casque = Niveau::lu("hub:casque", "Casque", 12, false);
        r.poser_masque("hub:casque", true, "Casque");
        r.poser_nom("hub:logi:unit:3B980E70", "Souris", "Logitech G502 X PLUS");
        let vus = r.appliquer(&[souris(), casque]);
        assert_eq!(vus.len(), 1);
        assert_eq!((vus[0].nom.as_str(), vus[0].renomme), ("Souris", true));
        // Sans réglage, le nom des pilotes reste tel quel.
        assert_eq!(Reglages::default().appliquer(&[souris()])[0].renomme, false);
    }

    /// ⛔ LE PIÈGE : un appareil masqué puis ÉTEINT ne répond plus. S'il disparaissait de la page
    /// des Réglages, on ne pourrait plus jamais le réafficher.
    #[test]
    fn un_appareil_masque_et_absent_reste_dans_la_liste_des_reglages() {
        let mut r = Reglages::default();
        r.poser_masque("hub:casque", true, "Casque Pro");
        let lignes = r.lignes(&[souris()]);
        assert_eq!(lignes.len(), 2);
        assert!(lignes[0].present && lignes[0].cle == "hub:logi:unit:3B980E70");
        let casque = &lignes[1];
        assert_eq!((casque.cle.as_str(), casque.nom_pilote.as_str(), casque.present), ("hub:casque", "Casque Pro", false));
        assert!(casque.masque);
        // Et un appareil présent n'est jamais listé deux fois.
        r.poser_nom("hub:logi:unit:3B980E70", "Souris", "Logitech G502 X PLUS");
        assert_eq!(r.lignes(&[souris()]).len(), 2);
    }
}
