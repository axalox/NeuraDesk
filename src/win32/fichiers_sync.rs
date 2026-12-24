//! **LA SYNCHRONISATION DES SCRIPTS ET DES CONFIGURATIONS DE REMAPPAGE AVEC LE SERVEUR.**
//!
//! DEMANDE (2026-12-06) : « synchroniser les scripts et les remappages avec le serveur ». Même serveur, même COMPTE
//! PERSONNEL que les notes (`notes_sync` : le code `NDNT1.…` qu'on a collé une fois) ; un espace à part sur le serveur
//! (`POST /v1/fichiers/echanger`, table `fichiers`), jamais mélangé aux notes ni à l'agenda.
//!
//! **Un fichier = un objet** du protocole d'échange de l'agenda (`agenda_echange`) : `{famille, ref, contenu}` ; un
//! dossier (même vide) = `{famille, ref, dossier: true}` ; une suppression = une pierre tombale. Le plus récent gagne.
//!
//! ## Comment on sait qui a changé
//! On ne crochète aucun des gestes (créer, renommer, glisser…) : on COMPARE, à chaque cycle, trois choses par fichier —
//! `L` ce qui est sur le disque, `M` ce que le magasin (le dernier état du serveur) contient, `B` l'empreinte du DERNIER ÉTAT
//! COMMUN (`base`).
//!   * `L == M` : rien à faire, `B` se met à jour ;
//!   * `L == B` (le disque n'a pas bougé) : le serveur a changé → on l'applique au disque ;
//!   * `M == B` (le serveur n'a pas bougé) : le disque a changé → on l'envoie ;
//!   * les deux ont bougé : une MODIFICATION l'emporte sur une suppression ; deux modifications → la plus récente gagne,
//!     et la version écrasée est gardée dans `.conflits\` (jamais perdue en silence).
//!
//! ## ⛔ Ce qui vient du serveur n'est jamais cru
//! * Chaque nom est revalidé par les MÊMES fonctions que la page (`scripts::nom_valide`, `remappage_configs::sure`) et doit
//!   correspondre à l'identifiant de l'objet : un objet qui mentirait sur son chemin est ignoré.
//! * Un objet mal formé est IGNORÉ (jamais pris pour une suppression).
//! * **Un script reçu ne se lance jamais sans avoir été validé** (`scripts::marquer_a_valider`) : un serveur ou un jeton
//!   compromis ne doit pas pouvoir faire exécuter du code. Une configuration de remappage n'exécute rien : pas de validation.
//! * Un disque qui paraît soudain VIDE alors que des fichiers étaient synchronisés (dossier illisible) ne déclenche AUCUNE
//!   suppression : la famille est sautée pour ce cycle.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::win32::agenda_echange as echange;
use crate::win32::agenda_partage::{maintenant_ms, Genre, Magasin, Objet};
use crate::win32::remappage_configs as configs;
use crate::win32::{agenda_sync, meteo, notes_sync, scripts};

const FICHIER_REGLAGES: &str = "fichiers_sync.json";
const FICHIER_ETAT: &str = "fichiers_sync_etat.json";
const PERIODE_ECHANGE: Duration = Duration::from_secs(60);
const ATTENTE_MAX_S: u64 = 600;
const LOT_OCTETS_MAX: usize = 4 * 1024 * 1024;
/// Un texte reçu : au plus ce que `scripts::MAX_OCTETS` accepte (les configurations sont bien plus petites).
const CONTENU_MAX: usize = scripts::MAX_OCTETS as usize;
/// Les pierres tombales du client : un peu plus que celles du serveur (90 jours), comme les notes.
const TOMBE_JOURS_CLIENT: i64 = 100;
const JOUR_MS: i64 = 86_400_000;
/// Moins de fichiers que cela et un disque vide ne dit rien de suspect.
const SEUIL_SUSPECT: usize = 3;
const DOSSIER_CONFLITS: &str = ".conflits";
/// La référence du seul élément de la famille `Commandes`.
const REFERENCE_COMMANDES: &str = "commandes";
/// La référence du seul élément de la famille `Rss`.
const REFERENCE_RSS: &str = "abonnements";
/// La référence du seul élément de la famille `Surveillance`.
const REFERENCE_SURVEILLANCE: &str = "cibles";

fn verrouiller<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────────── ce qu'on synchronise ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Famille {
    Script,
    Touches,
    /// `commandes.toml` : la liste des commandes enregistrées (Terminal et SSH), UN seul fichier, propre au compte.
    Commandes,
    /// Les abonnements de l'applet « Flux RSS » (`rss_synchro`) : UN seul élément, la liste (jamais les articles).
    Rss,
    /// Les articles récents de l'applet « Flux RSS » pour la page web (`rss_publication`) : un élément par abonnement + `etat`.
    RssFlux,
    /// Les cibles de l'applet « Surveillance » : UN seul élément, la liste (jamais les historiques).
    Surveillance,
    /// Les serveurs de l'applet SSH (`ssh.toml`) : UN élément par serveur, sans secret ni clé.
    Ssh,
    /// L'applet Calendrier : UN élément par date saisie ou fête à rappeler (voir `calendrier_synchro`).
    Calendrier,
}

impl Famille {
    pub fn code(self) -> &'static str {
        match self {
            Famille::Script => "script",
            Famille::Touches => "touches",
            Famille::Commandes => "commandes",
            Famille::Rss => "rss",
            Famille::RssFlux => "rssflux",
            Famille::Surveillance => "surveillance",
            Famille::Ssh => "ssh",
            Famille::Calendrier => "calendrier",
        }
    }

    pub fn lire(code: &str) -> Option<Famille> {
        match code {
            "script" => Some(Famille::Script),
            "touches" => Some(Famille::Touches),
            "commandes" => Some(Famille::Commandes),
            "rss" => Some(Famille::Rss),
            "rssflux" => Some(Famille::RssFlux),
            "surveillance" => Some(Famille::Surveillance),
            "ssh" => Some(Famille::Ssh),
            "calendrier" => Some(Famille::Calendrier),
            _ => None,
        }
    }

    fn racine(self) -> Option<std::path::PathBuf> {
        match self {
            Famille::Script => scripts::dossier(),
            Famille::Touches => configs::dossier_ici(),
            Famille::Commandes => crate::win32::commandes::chemin().and_then(|c| c.parent().map(Path::to_path_buf)),
            Famille::Rss | Famille::RssFlux => crate::win32::rss_synchro::chemin().and_then(|c| c.parent().map(Path::to_path_buf)),
            Famille::Surveillance => crate::win32::surveillance::chemin().and_then(|c| c.parent().map(Path::to_path_buf)),
            Famille::Ssh => crate::win32::ssh_serveurs::chemin().and_then(|c| c.parent().map(Path::to_path_buf)),
            Famille::Calendrier => crate::win32::calendrier_synchro::chemin().and_then(|c| c.parent().map(Path::to_path_buf)),
        }
    }
}

/// Un fichier ou un dossier (`contenu: None`), d'ici ou du serveur. Le contenu est le TEXTE normalisé (fins de ligne LF,
/// sans BOM) : le même sur tous les PC, quel que soit l'encodage que chaque type de script exige sur son disque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub famille: Famille,
    pub reference: String,
    pub contenu: Option<String>,
}

fn fnv(octets: &[u8], graine: u64) -> u64 {
    octets.iter().fold(graine, |h, o| (h ^ u64::from(*o)).wrapping_mul(0x0100_0000_01b3))
}

/// L'identifiant d'un élément : 32 hexadécimaux tirés de (famille, genre, chemin en minuscules — Windows ignore la casse).
pub fn id_de(famille: Famille, dossier: bool, reference: &str) -> String {
    let s = format!("{}:{}:{}", famille.code(), if dossier { "d" } else { "f" }, reference.to_lowercase());
    format!("{:016x}{:016x}", fnv(s.as_bytes(), 0xcbf2_9ce4_8422_2325), fnv(s.as_bytes(), 0x9e37_79b9_7f4a_7c15))
}

impl Element {
    pub fn est_dossier(&self) -> bool {
        self.contenu.is_none()
    }

    pub fn id(&self) -> String {
        id_de(self.famille, self.est_dossier(), &self.reference)
    }

    /// L'empreinte du CONTENU (un dossier n'en a pas : une valeur fixe).
    pub fn empreinte(&self) -> u64 {
        match &self.contenu {
            Some(t) => scripts::empreinte(t),
            None => 0xD055_1E40,
        }
    }

    fn donnees(&self) -> Value {
        match &self.contenu {
            Some(t) => json!({ "famille": self.famille.code(), "ref": self.reference, "contenu": t }),
            None => json!({ "famille": self.famille.code(), "ref": self.reference, "dossier": true }),
        }
    }
}

/// Ce que nos propres validations acceptent comme nom : celles de la page, jamais une version plus indulgente.
fn nom_sur(famille: Famille, dossier: bool, reference: &str) -> bool {
    match (famille, dossier) {
        (Famille::Script, true) => scripts::dossier_valide(reference).is_ok() && !reference.is_empty(),
        (Famille::Script, false) => scripts::nom_valide(reference).is_ok(),
        (Famille::Touches, true) => {
            configs::sure(reference).as_deref() == Some(reference) && reference.split('/').count() <= configs::PROFONDEUR_MAX
        }
        (Famille::Touches, false) => configs::sure(reference).as_deref() == Some(reference),
        // UN seul fichier, jamais de dossier.
        (Famille::Commandes, true) => false,
        (Famille::Commandes, false) => reference == REFERENCE_COMMANDES,
        (Famille::Rss, true) => false,
        (Famille::Rss, false) => reference == REFERENCE_RSS,
        (Famille::RssFlux, true) => false,
        (Famille::RssFlux, false) => crate::win32::rss_publication::reference_valide(reference),
        (Famille::Surveillance, true) => false,
        (Famille::Surveillance, false) => reference == REFERENCE_SURVEILLANCE,
        (Famille::Ssh | Famille::Calendrier, true) => false,
        (Famille::Calendrier, false) => crate::win32::calendrier_synchro::reference_valide(reference),
        (Famille::Ssh, false) => reference.len() == 16 && reference.bytes().all(|o| o.is_ascii_hexdigit()),
    }
}

/// Lit un objet du magasin comme un élément, ou `None` s'il ment ou est mal formé. ⛔ Rien de ce que cette fonction refuse
/// n'atteint le disque.
pub fn element_de_objet(o: &Objet) -> Option<Element> {
    if o.genre != Genre::Fichier || o.supprime {
        return None;
    }
    let famille = Famille::lire(o.donnees.get("famille")?.as_str()?)?;
    let reference = o.donnees.get("ref")?.as_str()?.to_string();
    let contenu = match (o.donnees.get("dossier").and_then(Value::as_bool), o.donnees.get("contenu")) {
        (Some(true), None) => None,
        (None, Some(Value::String(t))) if t.len() <= CONTENU_MAX => Some(t.clone()),
        _ => return None,
    };
    let e = Element { famille, reference, contenu };
    if !nom_sur(e.famille, e.est_dossier(), &e.reference) || e.id() != o.id {
        return None;
    }
    if famille == Famille::Touches && e.contenu.as_deref().is_some_and(|t| configs::analyser(t, "x").is_err()) {
        return None;
    }
    if famille == Famille::Commandes && e.contenu.as_deref().is_some_and(|t| !crate::win32::commandes::texte_valide(t)) {
        return None;
    }
    if famille == Famille::Rss && e.contenu.as_deref().is_some_and(|t| !crate::win32::rss_synchro::texte_valide(t)) {
        return None;
    }
    if famille == Famille::Surveillance && e.contenu.as_deref().is_some_and(|t| !crate::win32::surveillance::texte_valide(t)) {
        return None;
    }
    // Le nom de l'élément doit être celui de SON contenu : un serveur reçu ne peut pas en détourner un autre.
    if famille == Famille::Ssh
        && e.contenu.as_deref().is_some_and(|t| {
            crate::win32::ssh_serveurs::lire_le_texte(t).is_none_or(|s| crate::win32::ssh_serveurs::reference(&s) != e.reference)
        })
    {
        return None;
    }
    if famille == Famille::Calendrier
        && e.contenu.as_deref().is_some_and(|t| {
            crate::win32::calendrier_synchro::lire_le_texte(t).is_none_or(|x| crate::win32::calendrier_synchro::reference(&x) != e.reference)
        })
    {
        return None;
    }
    if famille == Famille::RssFlux && e.contenu.as_deref().is_some_and(|t| !crate::win32::rss_publication::texte_valide(&e.reference, t)) {
        return None;
    }
    Some(e)
}

// ───────────────────────────── la réconciliation (PURE) ─────────────────────────────

/// Un fichier ou dossier vu sur le disque, avec sa date de modification (ms ; 0 pour un dossier).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    pub element: Element,
    pub modifie: i64,
}

/// Le dernier état commun, par identifiant : la famille et l'empreinte du contenu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EtatFichiers {
    pub magasin: Magasin,
    pub base: BTreeMap<String, (Famille, u64)>,
}

/// Un geste à faire sur le disque. `base_avant` : si le geste échoue, l'état commun redevient celui-là (le geste sera retenté
/// au cycle suivant au lieu d'être pris pour une modification locale).
#[derive(Clone, Debug, PartialEq)]
pub struct Geste {
    pub element: Element,
    pub id: String,
    pub base_avant: Option<(Famille, u64)>,
}

/// Le même serveur SSH, différent ici et sur le serveur de synchro, sans état commun : à l'utilisateur de choisir.
#[derive(Clone, Debug, PartialEq)]
pub struct Doublon {
    pub famille: Famille,
    pub id: String,
    pub ici: String,
    pub serveur: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub doublons: Vec<Doublon>,
    pub ecrire: Vec<Geste>,
    pub supprimer: Vec<Geste>,
    /// Les versions locales écrasées par un conflit : à garder dans `.conflits\`.
    pub sauvegarder: Vec<Element>,
    /// Il y a du neuf à envoyer au serveur.
    pub a_envoyer: bool,
    pub etat_change: bool,
}

fn purger_les_tombes(etat: &mut EtatFichiers, maintenant: i64) {
    let horizon = maintenant - TOMBE_JOURS_CLIENT * JOUR_MS;
    let vieux: Vec<String> = etat
        .magasin
        .objets
        .values()
        .filter(|o| o.supprime && o.modifie < horizon && !etat.magasin.a_pousser.contains(&o.id))
        .map(|o| o.id.clone())
        .collect();
    for id in vieux {
        etat.magasin.objets.remove(&id);
    }
}

/// Un objet que cet appareil pose dans le magasin. `precedent` : la version qu'il remplace (son `modifie` fixe le minimum).
fn poser(etat: &mut EtatFichiers, element: &Element, supprime: bool, precedent: Option<&Objet>, maintenant: i64) {
    let modifie = maintenant.max(precedent.map_or(0, |p| p.modifie + 1));
    let donnees = if supprime {
        // Une pierre tombale ne garde pas le texte : elle voyagerait et resterait au serveur pour rien.
        match element.donnees() {
            Value::Object(mut m) if m.contains_key("contenu") => {
                m.insert("contenu".into(), Value::String(String::new()));
                Value::Object(m)
            }
            autre => autre,
        }
    } else {
        element.donnees()
    };
    etat.magasin.poser(Objet { id: element.id(), genre: Genre::Fichier, calendrier: String::new(), donnees, modifie, supprime, auteur: String::new() });
}

/// **Met le magasin, la base et le disque d'accord**, pour les familles `actives`. Rend ce qui reste à faire sur le disque.
pub fn reconcilier(etat: &mut EtatFichiers, locaux: &[Local], actives: &[Famille], maintenant: i64) -> Plan {
    purger_les_tombes(etat, maintenant);
    let mut plan = Plan::default();

    // Une famille dont le disque paraît vidé d'un coup est sautée : ce serait lire un dossier illisible comme « tout supprimé ».
    let mut sautees = BTreeSet::new();
    for f in actives {
        let sur_disque = locaux.iter().filter(|l| l.element.famille == *f).count();
        let connus = etat.base.values().filter(|(bf, _)| bf == f).count();
        if sur_disque == 0 && connus >= SEUIL_SUSPECT {
            crate::diag!("[fichiers] {} : disque vide alors que {connus} fichiers étaient synchronisés : AUCUNE suppression", f.code());
            sautees.insert(*f);
        }
    }

    let par_id: BTreeMap<String, &Local> = locaux.iter().map(|l| (l.element.id(), l)).collect();
    let mut ids: BTreeSet<String> = par_id.keys().cloned().collect();
    ids.extend(etat.magasin.objets.values().filter(|o| o.genre == Genre::Fichier).map(|o| o.id.clone()));
    ids.extend(etat.base.keys().cloned());

    for id in ids {
        let l = par_id.get(&id).copied();
        let objet = etat.magasin.objets.get(&id).cloned();
        // Un objet vivant mais illisible : ignoré, jamais pris pour une suppression.
        let m = match objet.as_ref().filter(|o| !o.supprime) {
            Some(o) => match element_de_objet(o) {
                Some(e) => Some(e),
                None => continue,
            },
            None => None,
        };
        let famille = l
            .map(|l| l.element.famille)
            .or_else(|| m.as_ref().map(|e| e.famille))
            .or_else(|| etat.base.get(&id).map(|(f, _)| *f))
            .or_else(|| objet.as_ref().and_then(|o| Famille::lire(o.donnees.get("famille")?.as_str()?)));
        let Some(famille) = famille else { continue };
        if !actives.contains(&famille) || sautees.contains(&famille) {
            continue;
        }
        let hl = l.map(|l| l.element.empreinte());
        let hm = m.as_ref().map(Element::empreinte);
        let b = etat.base.get(&id).map(|(_, h)| *h);
        let base_avant = etat.base.get(&id).copied();

        if hl == hm {
            let ancien = etat.base.get(&id).copied();
            match hl {
                Some(h) => {
                    etat.base.insert(id.clone(), (famille, h));
                }
                None => {
                    etat.base.remove(&id);
                }
            }
            plan.etat_change |= ancien != etat.base.get(&id).copied();
            continue;
        }

        if matches!(famille, Famille::Ssh | Famille::Calendrier) && b.is_none() {
            if let (Some(l), Some(m)) = (l, m.as_ref()) {
                let texte = |e: &Element| e.contenu.clone().unwrap_or_default();
                plan.doublons.push(Doublon { famille, id: id.clone(), ici: texte(&l.element), serveur: texte(m) });
                continue;
            }
        }

        // Qui gagne : `true` = le serveur (on l'applique au disque), `false` = le disque (on l'envoie).
        // ⛔ La liste des cibles est UN seul élément : absente ici (fichier supprimé, vidé ou abîmé), elle ne part jamais
        // en pierre tombale — le serveur la rend.
        let cibles_perdues = famille == Famille::Surveillance && l.is_none() && m.is_some();
        let le_serveur_gagne = if cibles_perdues || b == hl {
            true
        } else if b == hm {
            false
        } else {
            match (l, m.as_ref()) {
                (Some(_), None) => false, // une modification l'emporte sur une suppression
                (None, Some(_)) => true,
                (Some(l), Some(_)) => {
                    let plus_recent_ici = objet.as_ref().is_some_and(|o| l.modifie > o.modifie);
                    if !plus_recent_ici {
                        plan.sauvegarder.push(l.element.clone());
                    }
                    !plus_recent_ici
                }
                (None, None) => true,
            }
        };

        plan.etat_change = true;
        if le_serveur_gagne {
            match (&m, l) {
                (Some(e), _) => {
                    plan.ecrire.push(Geste { element: e.clone(), id: id.clone(), base_avant });
                    etat.base.insert(id.clone(), (famille, e.empreinte()));
                }
                (None, Some(l)) => {
                    plan.supprimer.push(Geste { element: l.element.clone(), id: id.clone(), base_avant });
                    etat.base.remove(&id);
                }
                (None, None) => {
                    etat.base.remove(&id);
                }
            }
        } else {
            match (l, objet.as_ref()) {
                (Some(l), precedent) => {
                    poser(etat, &l.element, false, precedent, maintenant);
                    etat.base.insert(id.clone(), (famille, l.element.empreinte()));
                    plan.a_envoyer = true;
                }
                (None, Some(o)) if !o.supprime => {
                    // Supprimé ici : la pierre tombale reprend le chemin de la version vivante.
                    if let Some(e) = m.as_ref() {
                        poser(etat, e, true, Some(o), maintenant);
                        plan.a_envoyer = true;
                    }
                    etat.base.remove(&id);
                }
                (None, _) => {
                    etat.base.remove(&id);
                }
            }
        }
    }
    plan
}

/// Les versions d'ICI que le serveur vient d'écraser (envoyées, puis remplacées par une version plus récente ou par une
/// suppression) : à garder dans `.conflits\`, jamais perdues en silence. PUR.
pub fn ecrasees(envoyes: &[Objet], magasin: &Magasin) -> Vec<Element> {
    envoyes
        .iter()
        .filter(|o| !o.supprime)
        .filter(|o| magasin.objets.get(&o.id).is_some_and(|actuel| actuel.donnees != o.donnees))
        .filter_map(element_de_objet)
        .collect()
}

/// Un geste a échoué : l'état commun redevient ce qu'il était, le geste sera retenté.
pub fn annuler_les_echecs(etat: &mut EtatFichiers, echecs: &[&Geste]) {
    for g in echecs {
        match g.base_avant {
            Some(v) => {
                etat.base.insert(g.id.clone(), v);
            }
            None => {
                etat.base.remove(&g.id);
            }
        }
    }
}

// ───────────────────────────── le disque ─────────────────────────────

fn modifie_de(chemin: &Path) -> i64 {
    std::fs::metadata(chemin)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// Ce qui est sur le disque, pour les familles demandées. Une famille dont le dossier est introuvable n'y figure pas.
///
/// `None` : un fichier listé n'a pas pu être lu (éditeur ou antivirus qui le tient, trop gros…). ⛔ On saute alors TOUTE la
/// passe : un fichier illisible ne doit pas passer pour supprimé et partir en pierre tombale vers les autres PC.
pub fn scanner(actives: &[Famille]) -> Option<Vec<Local>> {
    let mut sortie = Vec::new();
    for f in actives {
        let Some(racine) = f.racine().filter(|r| r.is_dir()) else { continue };
        let dossiers = match f {
            Famille::Script => scripts::lister_dossiers(&racine),
            Famille::Touches => configs::lister_dossiers(&racine),
            Famille::Commandes | Famille::Rss | Famille::RssFlux | Famille::Surveillance | Famille::Ssh | Famille::Calendrier => Vec::new(),
        };
        sortie.extend(dossiers.into_iter().map(|d| Local { element: Element { famille: *f, reference: d, contenu: None }, modifie: 0 }));
        match f {
            Famille::Script => {
                let en_attente = scripts::recus(&racine);
                for s in scripts::lister(&racine) {
                    if en_attente.contains(&s.nom) {
                        continue;
                    }
                    let Ok(texte) = scripts::lire(&racine, &s.nom) else { return None };
                    let modifie = modifie_de(&racine.join(&s.nom));
                    sortie.push(Local { element: Element { famille: *f, reference: s.nom, contenu: Some(texte) }, modifie });
                }
                // Une version en attente compte comme « déjà reçue » : sans cela la synchro renverrait l'ancienne au serveur.
                for r in en_attente {
                    if let Some(texte) = scripts::lire_recu(&racine, &r) {
                        let modifie = modifie_de(&crate::win32::recus::chemin(&racine, &r, None));
                        sortie.push(Local { element: Element { famille: *f, reference: r, contenu: Some(texte) }, modifie });
                    }
                }
            }
            Famille::Commandes => {
                let Some(chemin) = crate::win32::commandes::chemin().filter(|c| c.is_file()) else { continue };
                // Illisible : on saute TOUTE la passe (un fichier tenu par un éditeur ne doit pas passer pour supprimé).
                let Some(texte) = crate::win32::commandes::texte_de_synchro_du_disque() else { return None };
                if texte.len() <= CONTENU_MAX {
                    let element = Element { famille: *f, reference: REFERENCE_COMMANDES.into(), contenu: Some(texte) };
                    sortie.push(Local { element, modifie: modifie_de(&chemin) });
                }
            }
            Famille::Ssh => {
                let Some(chemin) = crate::win32::ssh_serveurs::chemin().filter(|c| c.is_file()) else { continue };
                // Illisible : on saute TOUTE la passe.
                let Some(elements) = crate::win32::ssh_serveurs::elements_du_disque() else { return None };
                let modifie = modifie_de(&chemin);
                for (reference, texte) in elements {
                    sortie.push(Local { element: Element { famille: *f, reference, contenu: Some(texte) }, modifie });
                }
            }
            Famille::Calendrier => {
                // Illisible : on saute TOUTE la passe.
                let Some(elements) = crate::win32::calendrier_synchro::elements_du_disque() else { return None };
                for (reference, texte) in elements {
                    let chemin = crate::win32::calendrier_synchro::chemin_de(&reference);
                    let modifie = chemin.map_or(0, |c| modifie_de(&c));
                    sortie.push(Local { element: Element { famille: *f, reference, contenu: Some(texte) }, modifie });
                }
            }
            Famille::Surveillance => {
                let Some(chemin) = crate::win32::surveillance::chemin().filter(|c| c.is_file()) else { continue };
                // Illisible : on saute TOUTE la passe.
                let Some(texte) = crate::win32::surveillance::texte_de_synchro_du_disque() else { return None };
                if let Some(texte) = texte.filter(|t| t.len() <= CONTENU_MAX) {
                    let element = Element { famille: *f, reference: REFERENCE_SURVEILLANCE.into(), contenu: Some(texte) };
                    sortie.push(Local { element, modifie: modifie_de(&chemin) });
                }
            }
            Famille::Rss => {
                // Ce qui est arrivé du serveur et n'est pas encore appliqué compte comme « l'état d'ici » : sans cela on renverrait
                // l'ancienne liste du disque (voir `rss_synchro`).
                if let Some(texte) = crate::win32::rss_synchro::entrant_en_attente() {
                    let element = Element { famille: *f, reference: REFERENCE_RSS.into(), contenu: Some(texte) };
                    sortie.push(Local { element, modifie: maintenant_ms() });
                    continue;
                }
                // Pas de base, ou aucun abonnement : rien à envoyer (une liste vide n'écrase jamais celle du serveur).
                let Some(chemin) = crate::win32::rss_synchro::chemin().filter(|c| c.is_file()) else { continue };
                let Some(texte) = crate::win32::rss_synchro::texte_du_disque() else { continue };
                if texte.len() <= CONTENU_MAX {
                    let element = Element { famille: *f, reference: REFERENCE_RSS.into(), contenu: Some(texte) };
                    sortie.push(Local { element, modifie: modifie_de(&chemin) });
                }
            }
            Famille::RssFlux => {
                use crate::win32::rss_publication as pub_rss;
                // Illisible : on saute TOUTE la passe (jamais pris pour « tout supprimé »).
                let Some((liste, modifie)) = pub_rss::lire_du_disque() else { return None };
                let en_attente = pub_rss::etat_en_attente();
                for (reference, texte) in liste {
                    // L'état reçu du téléphone et pas encore appliqué compte comme « l'état d'ici ».
                    let (texte, modifie) = match (&en_attente, reference == pub_rss::REFERENCE_ETAT) {
                        (Some(attendu), true) => (attendu.clone(), maintenant_ms()),
                        _ => (texte, modifie),
                    };
                    if texte.len() <= CONTENU_MAX {
                        sortie.push(Local { element: Element { famille: *f, reference, contenu: Some(texte) }, modifie });
                    }
                }
            }
            Famille::Touches => {
                let en_attente = configs::recus(&racine);
                for r in configs::lister(&racine) {
                    if en_attente.contains(&r) {
                        continue;
                    }
                    let Ok(texte) = configs::lire_brut(&racine, &r) else { return None };
                    let modifie = modifie_de(&racine.join(format!("{r}.toml")));
                    sortie.push(Local { element: Element { famille: *f, reference: r, contenu: Some(texte) }, modifie });
                }
                for r in en_attente {
                    if let Some(texte) = configs::lire_recu(&racine, &r) {
                        let modifie = modifie_de(&crate::win32::recus::chemin(&racine, &r, Some("toml")));
                        sortie.push(Local { element: Element { famille: *f, reference: r, contenu: Some(texte) }, modifie });
                    }
                }
            }
        }
    }
    Some(sortie)
}

/// La version écrasée par un conflit : `.conflits\<chemin avec ~>.<date>`, jamais listée par la page.
fn sauvegarder(e: &Element, maintenant: i64) {
    if e.famille == Famille::RssFlux {
        return; // des copies de publication : rien à garder
    }
    let (Some(racine), Some(texte)) = (e.famille.racine(), e.contenu.as_deref()) else { return };
    crate::win32::recus::garder(&racine, &e.reference, texte, maintenant);
}

fn ecrire_un(g: &Geste) -> Result<(), String> {
    let e = &g.element;
    let racine = e.famille.racine().ok_or("dossier introuvable")?;
    match (e.famille, e.contenu.as_deref()) {
        (Famille::RssFlux, None) => Ok(()),
        (Famille::RssFlux, Some(texte)) => {
            // Seul l'état (lus, favoris) agit ici ; les abonnements publiés par un autre PC sont ignorés.
            if e.reference == crate::win32::rss_publication::REFERENCE_ETAT {
                crate::win32::rss_publication::deposer_l_etat(texte);
            }
            Ok(())
        }
        (Famille::Ssh, None) => Ok(()),
        (Famille::Ssh, Some(texte)) => crate::win32::ssh_serveurs::ecrire_depuis_synchro(texte),
        (Famille::Calendrier, None) => Ok(()),
        (Famille::Calendrier, Some(texte)) => crate::win32::calendrier_synchro::ecrire_depuis_synchro(texte),
        (Famille::Surveillance, None) => Ok(()),
        (Famille::Surveillance, Some(texte)) => crate::win32::surveillance::ecrire_depuis_synchro(texte),
        (Famille::Rss, None) => Ok(()),
        (Famille::Rss, Some(texte)) => {
            // Le fil de l'interface l'appliquera à la base (qui lui appartient) : voir `cef_rss`.
            crate::win32::rss_synchro::deposer_l_entrant(texte);
            Ok(())
        }
        (Famille::Commandes, None) => Ok(()),
        (Famille::Commandes, Some(texte)) => {
            // Directement : la page montre le texte de chaque commande avant qu'on la lance (contrairement à un script).
            crate::win32::commandes::ecrire_depuis_synchro(texte)
        }
        (Famille::Script, None) => {
            if racine.join(&e.reference).is_dir() {
                return Ok(());
            }
            scripts::preparer()?;
            scripts::creer_dossier(&racine, &e.reference)
        }
        (Famille::Script, Some(texte)) => {
            scripts::preparer()?;
            scripts::nom_valide(&e.reference)?;
            // ⛔ Jamais dans `scripts\` : en salle d'attente jusqu'à la validation (voir `recus`).
            crate::win32::recus::ecrire(&racine, &e.reference, None, texte)
        }
        (Famille::Touches, None) => {
            if racine.join(&e.reference).is_dir() {
                return Ok(());
            }
            configs::creer_dossier(&racine, &e.reference).map(|_| ())
        }
        (Famille::Touches, Some(texte)) => {
            configs::chemin(&racine, &e.reference).ok_or("nom de configuration invalide")?;
            if texte.len() > configs::TEXTE_MAX_OCTETS {
                return Err("configuration trop grosse".into());
            }
            configs::analyser(texte, configs::decouper(&e.reference).1)?;
            crate::win32::recus::ecrire(&racine, &e.reference, Some("toml"), texte)
        }
    }
}

fn supprimer_un(g: &Geste) -> Result<(), String> {
    let e = &g.element;
    if e.famille == Famille::Ssh {
        return crate::win32::ssh_serveurs::supprimer_depuis_synchro(&e.reference);
    }
    if e.famille == Famille::Calendrier {
        return crate::win32::calendrier_synchro::supprimer_depuis_synchro(&e.reference);
    }
    // ⛔ Une liste de commandes ne se supprime JAMAIS à distance : un autre PC qui la vide l'écrit vide, il ne la détruit pas.
    if matches!(e.famille, Famille::Commandes | Famille::Rss | Famille::RssFlux | Famille::Surveillance | Famille::Ssh | Famille::Calendrier) {
        return Ok(());
    }
    let racine = e.famille.racine().ok_or("dossier introuvable")?;
    // Rien venu du serveur ne détruit un fichier sans en laisser une copie dans `.conflits\`.
    if !e.est_dossier() {
        let vivant = match e.famille {
            Famille::Script => scripts::lire(&racine, &e.reference).ok(),
            Famille::Touches => configs::lire_brut(&racine, &e.reference).ok(),
            Famille::Commandes | Famille::Rss | Famille::RssFlux | Famille::Surveillance | Famille::Ssh | Famille::Calendrier => None,
        };
        if let Some(t) = vivant {
            crate::win32::recus::garder(&racine, &e.reference, &t, crate::win32::agenda_partage::maintenant_ms());
        }
        crate::win32::recus::supprimer(&racine, &e.reference, (e.famille == Famille::Touches).then_some("toml"));
    }
    let existe = |f: Famille| match f {
        Famille::Script => scripts::lire(&racine, &e.reference).is_ok(),
        Famille::Touches => configs::lire_brut(&racine, &e.reference).is_ok(),
        Famille::Commandes | Famille::Rss | Famille::RssFlux | Famille::Surveillance | Famille::Ssh | Famille::Calendrier => false,
    };
    if !e.est_dossier() && !existe(e.famille) {
        return Ok(());
    }
    match (e.famille, e.est_dossier()) {
        (Famille::Script, false) => scripts::supprimer(&racine, &e.reference),
        (Famille::Script, true) => scripts::supprimer_dossier(&racine, &e.reference),
        (Famille::Touches, false) => configs::supprimer(&racine, &e.reference),
        (Famille::Touches, true) => configs::supprimer_dossier(&racine, &e.reference),
        (Famille::Commandes | Famille::Rss | Famille::RssFlux | Famille::Surveillance | Famille::Ssh | Famille::Calendrier, _) => Ok(()),
    }
}

fn profondeur(e: &Element) -> usize {
    e.reference.matches('/').count()
}

/// Fait les gestes du plan sur le disque. Rend ceux qui ont échoué. L'ordre compte : les dossiers avant leur contenu pour
/// écrire, le contenu avant ses dossiers (les plus profonds d'abord) pour supprimer.
pub fn appliquer_au_disque(plan: &Plan, maintenant: i64) -> Vec<Geste> {
    for e in &plan.sauvegarder {
        sauvegarder(e, maintenant);
    }
    let mut echecs = Vec::new();
    let mut a_ecrire: Vec<&Geste> = plan.ecrire.iter().collect();
    a_ecrire.sort_by_key(|g| (!g.element.est_dossier(), profondeur(&g.element)));
    for g in a_ecrire {
        if let Err(motif) = ecrire_un(g) {
            crate::diag!("[fichiers] écriture de « {} » refusée : {motif}", g.element.reference);
            echecs.push(g.clone());
        }
    }
    let mut a_supprimer: Vec<&Geste> = plan.supprimer.iter().collect();
    a_supprimer.sort_by_key(|g| (g.element.est_dossier(), std::cmp::Reverse(profondeur(&g.element))));
    for g in a_supprimer {
        if let Err(motif) = supprimer_un(g) {
            crate::diag!("[fichiers] suppression de « {} » impossible : {motif}", g.element.reference);
            echecs.push(g.clone());
        }
    }
    echecs
}

// ───────────────────────────── l'état en mémoire et sur le disque ─────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reglages {
    scripts: bool,
    touches: bool,
    commandes: bool,
    rss: bool,
    rssflux: bool,
    surveillance: bool,
    ssh: bool,
    calendrier: bool,
}

impl Reglages {
    fn actives(self) -> Vec<Famille> {
        [(self.scripts, Famille::Script), (self.touches, Famille::Touches), (self.commandes, Famille::Commandes), (self.rss, Famille::Rss), (self.rssflux, Famille::RssFlux), (self.surveillance, Famille::Surveillance), (self.ssh, Famille::Ssh), (self.calendrier, Famille::Calendrier)].into_iter().filter(|(a, _)| *a).map(|(_, f)| f).collect()
    }
}

#[derive(Debug, Default)]
struct Statut {
    derniere_reussite: Option<i64>,
    erreur: Option<String>,
    en_cours: bool,
}

static REGLAGES: Mutex<Reglages> = Mutex::new(Reglages { scripts: false, touches: false, commandes: false, rss: false, rssflux: false, surveillance: false, ssh: false, calendrier: false });
static ETAT: Mutex<EtatFichiers> = Mutex::new(EtatFichiers { magasin: Magasin::new(), base: BTreeMap::new() });
static DOUBLONS: Mutex<Vec<Doublon>> = Mutex::new(Vec::new());
static STATUT: Mutex<Statut> = Mutex::new(Statut { derniere_reussite: None, erreur: None, en_cours: false });
static COMPTE: Mutex<String> = Mutex::new(String::new());
static DEMARRE: AtomicBool = AtomicBool::new(false);
static DEMANDE: AtomicBool = AtomicBool::new(false);
static MAINTENANT: AtomicBool = AtomicBool::new(false);
/// Des fichiers ont changé SUR LE DISQUE à cause du serveur : l'interface doit relire (voir `prendre_les_changements`).
static CHANGEMENT: AtomicBool = AtomicBool::new(false);

fn lire_json(fichier: &str) -> Value {
    crate::config::config_path(fichier)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null)
}

fn lire_les_reglages() -> Reglages {
    let v = lire_json(FICHIER_REGLAGES);
    Reglages {
        scripts: v["scripts"].as_bool().unwrap_or(false),
        touches: v["touches"].as_bool().unwrap_or(false),
        commandes: v["commandes"].as_bool().unwrap_or(false),
        rss: v["rss"].as_bool().unwrap_or(false),
        rssflux: v["rssflux"].as_bool().unwrap_or(false),
        surveillance: v["surveillance"].as_bool().unwrap_or(false),
        ssh: v["ssh"].as_bool().unwrap_or(false),
        calendrier: v["calendrier"].as_bool().unwrap_or(false),
    }
}

fn ecrire_les_reglages(r: Reglages) {
    if cfg!(test) {
        return;
    }
    crate::config::write_config_atomique(FICHIER_REGLAGES, json!({ "scripts": r.scripts, "touches": r.touches, "commandes": r.commandes, "rss": r.rss, "rssflux": r.rssflux, "surveillance": r.surveillance, "ssh": r.ssh, "calendrier": r.calendrier }).to_string());
}

fn etat_en_json(etat: &EtatFichiers, compte: &str) -> Value {
    let base: serde_json::Map<String, Value> = etat.base.iter().map(|(id, (f, h))| (id.clone(), json!([f.code(), format!("{h:016x}")]))).collect();
    json!({ "compte": compte, "magasin": etat.magasin.en_json(), "base": base })
}

fn etat_depuis_json(v: &Value) -> (EtatFichiers, String) {
    let magasin = if v["magasin"].is_null() { Magasin::new() } else { Magasin::depuis_json(&v["magasin"]) };
    let base = v["base"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(id, e)| {
                    let f = Famille::lire(e.get(0)?.as_str()?)?;
                    Some((id.clone(), (f, u64::from_str_radix(e.get(1)?.as_str()?, 16).ok()?)))
                })
                .collect()
        })
        .unwrap_or_default();
    (EtatFichiers { magasin, base }, v["compte"].as_str().unwrap_or("").to_string())
}

fn ecrire_l_etat(etat: &EtatFichiers, compte: &str) {
    if cfg!(test) {
        return;
    }
    if !crate::config::write_config_atomique(FICHIER_ETAT, etat_en_json(etat, compte).to_string()) {
        crate::diag!("[fichiers] ⛔ état de synchro non écrit");
    }
}

/// Un compte différent (autre code d'invitation) repart d'un état vide : les fichiers d'ici restent et seront envoyés.
fn empreinte_du_compte(cible: &str, jeton: &str) -> String {
    format!("{:016x}", fnv(format!("{cible}\n{jeton}").as_bytes(), 0xcbf2_9ce4_8422_2325))
}

// ───────────────────────────── ce que l'application appelle ─────────────────────────────

pub fn demarrer() {
    if DEMARRE.swap(true, Ordering::SeqCst) {
        return;
    }
    *verrouiller(&REGLAGES) = lire_les_reglages();
    let (etat, compte) = etat_depuis_json(&lire_json(FICHIER_ETAT));
    *verrouiller(&ETAT) = etat;
    *verrouiller(&COMPTE) = compte;
    std::thread::Builder::new().name("fichiers-sync".into()).spawn(boucle).ok();
}

pub fn est_actif(famille: Famille) -> bool {
    let r = *verrouiller(&REGLAGES);
    match famille {
        Famille::Script => r.scripts,
        Famille::Touches => r.touches,
        Famille::Commandes => r.commandes,
        Famille::Rss => r.rss,
        Famille::RssFlux => r.rssflux,
        Famille::Surveillance => r.surveillance,
        Famille::Ssh => r.ssh,
        Famille::Calendrier => r.calendrier,
    }
}

/// Allume ou éteint la synchro d'une famille. Éteindre ne supprime rien, ni ici ni sur le serveur.
pub fn basculer(famille: Famille) {
    let neuf = {
        let mut r = verrouiller(&REGLAGES);
        match famille {
            Famille::Script => r.scripts = !r.scripts,
            Famille::Touches => r.touches = !r.touches,
            Famille::Commandes => r.commandes = !r.commandes,
            Famille::Rss => r.rss = !r.rss,
            Famille::RssFlux => r.rssflux = !r.rssflux,
            Famille::Surveillance => r.surveillance = !r.surveillance,
            Famille::Ssh => r.ssh = !r.ssh,
            Famille::Calendrier => r.calendrier = !r.calendrier,
        }
        *r
    };
    ecrire_les_reglages(neuf);
    verrouiller(&STATUT).erreur = None;
    DEMANDE.store(true, Ordering::SeqCst);
}

pub fn synchroniser_maintenant() {
    MAINTENANT.store(true, Ordering::SeqCst);
    DEMANDE.store(true, Ordering::SeqCst);
}

/// Les dates du calendrier présentes des deux côtés avec une année ou un rappel différents.
pub fn doublons_calendrier() -> Value {
    if !est_actif(Famille::Calendrier) {
        return json!([]);
    }
    let decrit = |texte: &str| match crate::win32::calendrier_synchro::lire_le_texte(texte) {
        Some(crate::win32::calendrier_synchro::Entree::Date(d)) => {
            json!({ "nom": d.nom, "jour": d.jour, "mois": d.mois, "annee": d.annee, "rappel": d.rappel })
        }
        _ => Value::Null,
    };
    verrouiller(&DOUBLONS)
        .iter()
        .filter(|d| d.famille == Famille::Calendrier)
        .map(|d| json!({ "id": d.id, "ici": decrit(&d.ici), "serveur": decrit(&d.serveur) }))
        .collect()
}

/// Les doublons de serveurs SSH en attente d'un choix.
pub fn doublons_ssh() -> Value {
    if !est_actif(Famille::Ssh) {
        return json!([]);
    }
    let decrit = |texte: &str| {
        crate::win32::ssh_serveurs::lire_le_texte(texte).map_or(Value::Null, |s| {
            json!({ "nom": s.nom, "adresse": format!("{}@{}:{}", s.utilisateur, s.hote, s.port), "methode": s.methode.nom() })
        })
    };
    verrouiller(&DOUBLONS).iter().filter(|d| d.famille == Famille::Ssh).map(|d| json!({ "id": d.id, "ici": decrit(&d.ici), "serveur": decrit(&d.serveur) })).collect()
}

/// L'état commun qu'on se donne pour trancher : celui du serveur garde la version d'ICI (elle paraît modifiée), celui
/// d'ici prend la version du SERVEUR. PUR.
fn trancher(etat: &mut EtatFichiers, d: &Doublon, garder_ici: bool) {
    let texte = if garder_ici { &d.serveur } else { &d.ici };
    etat.base.insert(d.id.clone(), (d.famille, scripts::empreinte(texte)));
}

pub fn trancher_doublon(id: &str, garder_ici: bool) {
    let Some(d) = verrouiller(&DOUBLONS).iter().find(|d| d.id == id).cloned() else { return };
    trancher(&mut verrouiller(&ETAT), &d, garder_ici);
    verrouiller(&DOUBLONS).retain(|x| x.id != id);
    synchroniser_maintenant();
}

/// `true` UNE fois après qu'un échange a changé des fichiers : à appeler sur le fil de l'interface, qui relit alors ses listes.
pub fn prendre_les_changements() -> bool {
    CHANGEMENT.swap(false, Ordering::SeqCst)
}

/// Ce que la page montre pour UNE famille.
pub fn etat_json(famille: Famille) -> Value {
    let s = verrouiller(&STATUT);
    json!({
        "actif": est_actif(famille),
        "compte": notes_sync::est_configure(),
        "en_cours": s.en_cours,
        "derniere_reussite": s.derniere_reussite,
        "erreur": s.erreur,
    })
}

// ───────────────────────────── le fil réseau ─────────────────────────────

fn boucle() {
    let mut prochaine = Instant::now();
    let mut echecs: u32 = 0;
    let mut jusqu_a = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let demande = DEMANDE.swap(false, Ordering::SeqCst);
        let tout_de_suite = MAINTENANT.swap(false, Ordering::SeqCst);
        if !demande && Instant::now() < prochaine {
            continue;
        }
        let actives = verrouiller(&REGLAGES).actives();
        let Some((cible, jeton)) = notes_sync::identifiants().filter(|_| !actives.is_empty()) else { continue };
        if !tout_de_suite && Instant::now() < jusqu_a {
            continue;
        }
        prochaine = Instant::now() + PERIODE_ECHANGE;
        verrouiller(&STATUT).en_cours = true;
        let issue = std::panic::catch_unwind(|| cycle(&cible, &jeton, &actives)).unwrap_or_else(|_| Err("erreur interne".into()));
        let mut statut = verrouiller(&STATUT);
        statut.en_cours = false;
        match issue {
            Ok(()) => {
                echecs = 0;
                statut.derniere_reussite = Some(maintenant_ms());
                statut.erreur = None;
            }
            Err(motif) => {
                crate::diag!("[fichiers] échange avec {cible} : {motif}");
                echecs += 1;
                jusqu_a = Instant::now() + Duration::from_secs((30u64 << echecs.min(5)).min(ATTENTE_MAX_S));
                statut.erreur = Some(motif);
            }
        }
    }
}

/// Une passe sur le disque : réconcilier, faire les gestes, rendre compte des échecs. `true` si le disque a changé.
fn passe_sur_le_disque(actives: &[Famille], compte: &str) -> bool {
    let Some(locaux) = scanner(actives) else {
        crate::diag!("[fichiers] un fichier est illisible : passe sautée");
        return false;
    };
    let maintenant = maintenant_ms();
    let plan = {
        let mut etat = verrouiller(&ETAT);
        // `ssh.toml` disparu : ce PC repart comme un neuf, rien n'est supprimé sur le serveur.
        if actives.contains(&Famille::Ssh) && !crate::win32::ssh_serveurs::chemin().is_some_and(|c| c.is_file()) {
            etat.base.retain(|_, (f, _)| *f != Famille::Ssh);
        }
        // Même règle pour le calendrier, fichier par fichier : la référence dit de quel fichier vient l'élément.
        if actives.contains(&Famille::Calendrier) {
            let absents = crate::win32::calendrier_synchro::prefixes_absents();
            let EtatFichiers { base, magasin, .. } = &mut *etat;
            base.retain(|id, (f, _)| {
                *f != Famille::Calendrier
                    || !magasin.objets.get(id).and_then(|o| o.donnees.get("ref")?.as_str()).is_some_and(|r| absents.iter().any(|p| r.starts_with(*p)))
            });
        }
        reconcilier(&mut etat, &locaux, actives, maintenant)
    };
    {
        // Une passe ne remplace que les doublons des familles qu'elle a regardées.
        let mut doublons = verrouiller(&DOUBLONS);
        doublons.retain(|d| !actives.contains(&d.famille));
        doublons.extend(plan.doublons.iter().cloned());
    }
    let echecs = appliquer_au_disque(&plan, maintenant);
    let a_change = plan.ecrire.len() + plan.supprimer.len() > echecs.len();
    let copie = {
        let mut etat = verrouiller(&ETAT);
        annuler_les_echecs(&mut etat, &echecs.iter().collect::<Vec<_>>());
        (plan.etat_change || !echecs.is_empty()).then(|| etat.clone())
    };
    if let Some(copie) = copie {
        ecrire_l_etat(&copie, compte);
    }
    if a_change {
        CHANGEMENT.store(true, Ordering::SeqCst);
    }
    if plan.a_envoyer {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    a_change
}

/// Cet appareil a-t-il déjà quelque chose de cette famille, d'un échange précédent ? PUR.
fn deja_vue(etat: &EtatFichiers, famille: Famille) -> bool {
    etat.base.values().any(|(f, _)| *f == famille)
        || etat.magasin.objets.values().any(|o| o.donnees.get("famille").and_then(Value::as_str) == Some(famille.code()))
}

fn cycle(cible: &str, jeton: &str, actives: &[Famille]) -> Result<(), String> {
    let compte = empreinte_du_compte(cible, jeton);
    {
        let mut c = verrouiller(&COMPTE);
        if *c != compte {
            *verrouiller(&ETAT) = EtatFichiers::default();
            *c = compte.clone();
        }
    }
    // Une liste (cibles, serveurs SSH) qui n'a encore rien vu du serveur attend l'avoir lu : sinon celle d'ici, posée
    // d'abord, écraserait la sienne sans qu'on compare.
    let avant: Vec<Famille> = {
        let etat = verrouiller(&ETAT);
        actives.iter().copied().filter(|f| !matches!(f, Famille::Surveillance | Famille::Ssh | Famille::Calendrier) || deja_vue(&etat, *f)).collect()
    };
    passe_sur_le_disque(&avant, &compte);
    let client = meteo::Client::ouvrir("fichiers")?;
    echanger_les_objets(&client, cible, jeton, &compte)?;
    // Ce que le serveur vient d'apporter va tout de suite sur le disque.
    passe_sur_le_disque(actives, &compte);
    Ok(())
}

/// Les objets à envoyer maintenant : dans l'ordre, tant que le total tient (au moins un). Le reste partira au cycle suivant.
fn lot(objets: Vec<Objet>, octets_max: usize) -> (Vec<Objet>, bool) {
    let mut total = 0usize;
    let mut gardes = Vec::new();
    let mut reste = false;
    for o in objets {
        let taille = o.en_json().to_string().len();
        if !gardes.is_empty() && total + taille > octets_max {
            reste = true;
            continue;
        }
        total += taille;
        gardes.push(o);
    }
    (gardes, reste)
}

/// ⛔ Aucun verrou tenu pendant l'envoi.
fn echanger_les_objets(client: &meteo::Client, cible: &str, jeton: &str, compte: &str) -> Result<(), String> {
    let url = format!("http://{cible}/v1/fichiers/echanger");
    let entetes = [format!("Authorization: Bearer {jeton}"), "Content-Type: application/json".to_string()];
    let (corps, envoyes, deborde) = {
        let etat = verrouiller(&ETAT);
        let mut corps = echange::requete(&etat.magasin);
        let (envoyes, deborde) = lot(etat.magasin.objets_a_pousser().into_iter().take(echange::OBJETS_MAX).collect(), LOT_OCTETS_MAX);
        corps["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
        (corps, envoyes, deborde)
    };
    let reponse = agenda_sync::poster(client, &url, &entetes, &corps)?;
    let (appliquee, perdues) = {
        let mut etat = verrouiller(&ETAT);
        let appliquee = echange::appliquer_la_reponse_fichiers(&mut etat.magasin, &envoyes, &reponse).map_err(|c| format!("réponse mal formée ({c})"))?;
        (appliquee, ecrasees(&envoyes, &etat.magasin))
    };
    for e in &perdues {
        sauvegarder(e, maintenant_ms());
    }
    if deborde {
        DEMANDE.store(true, Ordering::SeqCst);
    }
    if !appliquee.voulus.is_empty() {
        let (second, envoyes) = {
            let etat = verrouiller(&ETAT);
            let voulus: Vec<Objet> = appliquee.voulus.iter().filter_map(|id| etat.magasin.objets.get(id).cloned()).collect();
            let (envoyes, _) = lot(voulus, LOT_OCTETS_MAX);
            let mut second = echange::requete_des_voulus(&etat.magasin, &appliquee.voulus);
            second["objets"] = Value::Array(envoyes.iter().map(Objet::en_json).collect());
            (second, envoyes)
        };
        agenda_sync::poster(client, &url, &entetes, &second)?;
        echange::confirmer_l_envoi(&mut verrouiller(&ETAT).magasin, &envoyes);
    }
    let copie = verrouiller(&ETAT).clone();
    ecrire_l_etat(&copie, compte);
    Ok(())
}

// ───────────────────────────── les tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// ⛔ Les identifiants que calcule l'appli web (`fichiers.js`) : les mêmes que ceux d'ici, sinon ses objets seraient ignorés.
    #[test]
    fn les_identifiants_sont_ceux_de_l_appli_web() {
        let cas: serde_json::Value = serde_json::from_str(include_str!("../../serveur_agenda/cas_de_commandes.json")).unwrap();
        for c in cas["ids"].as_array().unwrap() {
            let famille = Famille::lire(c["famille"].as_str().unwrap()).unwrap();
            let attendu = c["id"].as_str().unwrap();
            assert_eq!(id_de(famille, c["dossier"].as_bool().unwrap(), c["ref"].as_str().unwrap()), attendu);
        }
    }

    use crate::win32::agenda_echange::{appliquer_la_reponse_fichiers, requete, traiter_fichiers};

    fn script(reference: &str, texte: &str) -> Local {
        Local { element: Element { famille: Famille::Script, reference: reference.into(), contenu: Some(texte.into()) }, modifie: 1 }
    }

    fn dossier(reference: &str) -> Local {
        Local { element: Element { famille: Famille::Script, reference: reference.into(), contenu: None }, modifie: 0 }
    }

    const TOUS: [Famille; 2] = [Famille::Script, Famille::Touches];

    /// Un PC : un « disque » (référence → local) et un état de synchro. Le serveur est un `Magasin` passé en paramètre.
    #[derive(Default)]
    struct Pc {
        disque: BTreeMap<String, Local>,
        etat: EtatFichiers,
        temps: i64,
        sauvegardes: Vec<Element>,
    }

    impl Pc {
        fn ecrire(&mut self, reference: &str, texte: &str) {
            self.temps += 1000;
            let mut l = script(reference, texte);
            l.modifie = self.temps;
            self.disque.insert(reference.to_string(), l);
        }

        fn supprimer(&mut self, reference: &str) {
            self.disque.remove(reference);
        }

        fn cycle(&mut self, serveur: &mut Magasin) {
            self.temps += 1000;
            self.passe();
            let corps = requete(&self.etat.magasin);
            let envoyes: Vec<Objet> = self.etat.magasin.objets_a_pousser();
            let (reponse, _) = traiter_fichiers(serveur, &corps).unwrap();
            let a = appliquer_la_reponse_fichiers(&mut self.etat.magasin, &envoyes, &reponse).unwrap();
            self.sauvegardes.extend(ecrasees(&envoyes, &self.etat.magasin));
            if !a.voulus.is_empty() {
                let second = echange_voulus(&self.etat.magasin, &a.voulus);
                traiter_fichiers(serveur, &second).unwrap();
                crate::win32::agenda_echange::confirmer_l_envoi(&mut self.etat.magasin, &envoyes);
            }
            self.passe();
        }

        /// `reconcilier` puis les gestes appliqués au disque simulé.
        fn passe(&mut self) {
            let locaux: Vec<Local> = self.disque.values().cloned().collect();
            let plan = reconcilier(&mut self.etat, &locaux, &TOUS, self.temps);
            for g in &plan.ecrire {
                self.disque.insert(g.element.reference.clone(), Local { element: g.element.clone(), modifie: self.temps });
            }
            for g in &plan.supprimer {
                self.disque.remove(&g.element.reference);
            }
            self.sauvegardes.extend(plan.sauvegarder);
        }

        fn texte(&self, reference: &str) -> Option<String> {
            self.disque.get(reference).and_then(|l| l.element.contenu.clone())
        }
    }

    fn echange_voulus(m: &Magasin, voulus: &[String]) -> Value {
        crate::win32::agenda_echange::requete_des_voulus(m, voulus)
    }

    #[test]
    fn un_script_cree_sur_un_pc_arrive_sur_l_autre() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.ecrire("ping.sh", "echo ok");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.texte("ping.sh").as_deref(), Some("echo ok"));
    }

    #[test]
    fn une_modification_puis_une_suppression_voyagent() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.ecrire("x.sh", "v1");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.ecrire("x.sh", "v2");
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.texte("x.sh").as_deref(), Some("v2"));
        a.supprimer("x.sh");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.texte("x.sh"), None, "la suppression se propage");
    }

    #[test]
    fn une_modification_plus_recente_que_la_suppression_l_emporte() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.ecrire("x.sh", "v1");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        a.supprimer("x.sh");
        a.cycle(&mut serveur);
        b.temps = a.temps + 50_000;
        b.ecrire("x.sh", "v2");
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.texte("x.sh").as_deref(), Some("v2"), "le fichier modifié après la suppression revient");
        assert_eq!(b.texte("x.sh").as_deref(), Some("v2"));
    }

    #[test]
    fn une_modification_plus_ancienne_que_la_suppression_perd_mais_est_gardee() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.ecrire("x.sh", "v1");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        b.ecrire("x.sh", "v2 hors ligne");
        a.temps = b.temps + 50_000;
        a.supprimer("x.sh");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert_eq!(b.texte("x.sh"), None, "la suppression, plus récente, gagne");
        assert_eq!(b.sauvegardes.iter().filter_map(|e| e.contenu.as_deref()).collect::<Vec<_>>(), ["v2 hors ligne"]);
    }

    #[test]
    fn deux_modifications_la_plus_recente_gagne_et_l_autre_est_gardee() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.ecrire("x.sh", "v1");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        a.ecrire("x.sh", "de A");
        b.temps = a.temps + 10_000;
        b.ecrire("x.sh", "de B");
        b.cycle(&mut serveur);
        a.cycle(&mut serveur);
        assert_eq!(a.texte("x.sh").as_deref(), Some("de B"), "B est plus récent");
        assert_eq!(a.sauvegardes.iter().filter_map(|e| e.contenu.as_deref()).collect::<Vec<_>>(), ["de A"], "la version écrasée est gardée");
        b.cycle(&mut serveur);
        assert_eq!(b.texte("x.sh").as_deref(), Some("de B"));
    }

    #[test]
    fn des_dossiers_vides_voyagent_aussi() {
        let mut serveur = Magasin::new();
        let (mut a, mut b) = (Pc::default(), Pc::default());
        a.disque.insert("Reseau".into(), dossier("Reseau"));
        a.ecrire("Reseau/p.sh", "x");
        a.cycle(&mut serveur);
        b.cycle(&mut serveur);
        assert!(b.disque.contains_key("Reseau") && b.texte("Reseau/p.sh").is_some());
    }

    #[test]
    fn un_disque_soudain_vide_ne_supprime_rien() {
        let mut serveur = Magasin::new();
        let mut a = Pc::default();
        for n in 0..5 {
            a.ecrire(&format!("s{n}.sh"), "x");
        }
        a.cycle(&mut serveur);
        a.disque.clear(); // dossier illisible, pas « tout supprimé »
        a.cycle(&mut serveur);
        assert_eq!(serveur.objets.values().filter(|o| !o.supprime).count(), 5, "aucune pierre tombale n'est partie");
    }

    #[test]
    fn un_objet_du_serveur_qui_ment_sur_son_chemin_est_ignore() {
        let mut etat = EtatFichiers::default();
        let vrai = Element { famille: Famille::Script, reference: "ok.sh".into(), contenu: Some("x".into()) };
        let mauvais_chemin = Objet { id: vrai.id(), genre: Genre::Fichier, calendrier: String::new(), donnees: json!({ "famille": "script", "ref": "autre.sh", "contenu": "x" }), modifie: 5, supprime: false, auteur: String::new() };
        let traversee = Objet { id: id_de(Famille::Script, false, "../x.sh"), genre: Genre::Fichier, calendrier: String::new(), donnees: json!({ "famille": "script", "ref": "../x.sh", "contenu": "x" }), modifie: 5, supprime: false, auteur: String::new() };
        etat.magasin.fusionner(vec![mauvais_chemin, traversee]);
        let plan = reconcilier(&mut etat, &[], &TOUS, 10);
        assert!(plan.ecrire.is_empty() && plan.supprimer.is_empty());
    }

    fn commandes_du_serveur(reference: &str, texte: &str) -> Objet {
        let id = id_de(Famille::Commandes, false, reference);
        Objet { id, genre: Genre::Fichier, calendrier: String::new(), donnees: json!({ "famille": "commandes", "ref": reference, "contenu": texte }), modifie: 5, supprime: false, auteur: String::new() }
    }

    #[test]
    fn la_famille_commandes_n_a_qu_un_fichier_et_pas_de_dossier() {
        assert!(nom_sur(Famille::Commandes, false, "commandes"));
        for r in ["autre", "commandes.toml", "../commandes", "a/commandes", ""] {
            assert!(!nom_sur(Famille::Commandes, false, r), "{r}");
        }
        assert!(!nom_sur(Famille::Commandes, true, "commandes"));
        assert_eq!(Famille::lire("commandes"), Some(Famille::Commandes));
    }

    #[test]
    fn une_liste_de_commandes_illisible_venue_du_serveur_est_ignoree() {
        let bonne = "dossiers = []
commandes = []
";
        assert!(element_de_objet(&commandes_du_serveur("commandes", bonne)).is_some());
        assert!(element_de_objet(&commandes_du_serveur("commandes", "commandes = [ {")).is_none(), "TOML cassé");
        assert!(element_de_objet(&commandes_du_serveur("autre", bonne)).is_none(), "mauvaise référence");
    }

    #[test]
    fn une_liste_de_commandes_du_serveur_est_ecrite_et_jamais_supprimee() {
        let mut etat = EtatFichiers::default();
        let texte = "dossiers = []
commandes = [{ nom = \"ls\", texte = \"ls\", executer = true }]
";
        etat.magasin.fusionner(vec![commandes_du_serveur("commandes", texte)]);
        let plan = reconcilier(&mut etat, &[], &[Famille::Commandes], 10);
        assert_eq!(plan.ecrire.len(), 1, "un PC neuf reçoit la liste");
        assert_eq!(plan.ecrire[0].element.famille, Famille::Commandes);
        // Une suppression venue du serveur ne détruit pas la liste d'ici.
        let geste = Geste { element: Element { famille: Famille::Commandes, reference: "commandes".into(), contenu: Some(String::new()) }, id: String::new(), base_avant: None };
        assert!(supprimer_un(&geste).is_ok());
    }

    fn rss_du_serveur(reference: &str, texte: &str) -> Objet {
        let id = id_de(Famille::Rss, false, reference);
        Objet { id, genre: Genre::Fichier, calendrier: String::new(), donnees: json!({ "famille": "rss", "ref": reference, "contenu": texte }), modifie: 5, supprime: false, auteur: String::new() }
    }

    #[test]
    fn la_famille_rss_n_a_qu_un_fichier_et_pas_de_dossier() {
        assert!(nom_sur(Famille::Rss, false, "abonnements"));
        for r in ["autre", "abonnements.json", "../abonnements", "a/abonnements", ""] {
            assert!(!nom_sur(Famille::Rss, false, r), "{r}");
        }
        assert!(!nom_sur(Famille::Rss, true, "abonnements"));
        assert_eq!(Famille::lire("rss"), Some(Famille::Rss));
        assert_eq!(Famille::Rss.code(), "rss");
    }

    #[test]
    fn une_liste_d_abonnements_illisible_venue_du_serveur_est_ignoree() {
        let bonne = r#"{"version":1,"abonnements":[{"url":"https://a.example/feed","nom":"A"}]}"#;
        assert!(element_de_objet(&rss_du_serveur("abonnements", bonne)).is_some());
        assert!(element_de_objet(&rss_du_serveur("abonnements", "{ cassé")).is_none(), "JSON cassé");
        assert!(element_de_objet(&rss_du_serveur("autre", bonne)).is_none(), "mauvaise référence");
    }

    #[test]
    fn une_liste_d_abonnements_du_serveur_est_recue_et_jamais_supprimee() {
        let mut etat = EtatFichiers::default();
        let texte = r#"{"version":1,"abonnements":[{"url":"https://a.example/feed"}]}"#;
        etat.magasin.fusionner(vec![rss_du_serveur("abonnements", texte)]);
        let plan = reconcilier(&mut etat, &[], &[Famille::Rss], 10);
        assert_eq!(plan.ecrire.len(), 1, "un PC neuf reçoit la liste");
        assert_eq!(plan.ecrire[0].element.famille, Famille::Rss);
        let geste = Geste { element: Element { famille: Famille::Rss, reference: "abonnements".into(), contenu: Some(String::new()) }, id: String::new(), base_avant: None };
        assert!(supprimer_un(&geste).is_ok());
    }

    #[test]
    fn la_synchro_rss_s_allume_et_s_eteint_sans_toucher_aux_autres() {
        let r = Reglages { rss: true, ..Default::default() };
        assert_eq!(r.actives(), vec![Famille::Rss]);
        assert!(Reglages::default().actives().is_empty());
    }

    fn flux_du_serveur(reference: &str, texte: &str) -> Objet {
        let id = id_de(Famille::RssFlux, false, reference);
        Objet { id, genre: Genre::Fichier, calendrier: String::new(), donnees: json!({ "famille": "rssflux", "ref": reference, "contenu": texte }), modifie: 5, supprime: false, auteur: String::new() }
    }

    const ETAT_TEL: &str = r#"{"favoris":[],"lus":["0123456789abcdef"],"version":1}"#;

    #[test]
    fn la_famille_rssflux_n_accepte_que_des_references_connues() {
        assert!(nom_sur(Famille::RssFlux, false, "etat") && nom_sur(Famille::RssFlux, false, "f-0123456789abcdef"));
        for r in ["", "autre", "f-xyz", "../etat", "etat/x"] {
            assert!(!nom_sur(Famille::RssFlux, false, r), "{r}");
        }
        assert!(!nom_sur(Famille::RssFlux, true, "etat"));
        assert_eq!((Famille::lire("rssflux"), Famille::RssFlux.code()), (Some(Famille::RssFlux), "rssflux"));
        let r = Reglages { rssflux: true, ..Default::default() };
        assert_eq!(r.actives(), vec![Famille::RssFlux], "indépendante de la synchro des abonnements");
    }

    #[test]
    fn un_etat_ou_un_abonnement_mal_forme_venu_du_serveur_est_ignore() {
        assert!(element_de_objet(&flux_du_serveur("etat", ETAT_TEL)).is_some());
        assert!(element_de_objet(&flux_du_serveur("etat", "{ cassé")).is_none());
        assert!(element_de_objet(&flux_du_serveur("etat", r#"{"lus":["zz"],"favoris":[]}"#)).is_none());
        assert!(element_de_objet(&flux_du_serveur("f-0123456789abcdef", r#"{"articles":[]}"#)).is_some());
        assert!(element_de_objet(&flux_du_serveur("f-0123456789abcdef", r#"{"pas":"d'articles"}"#)).is_none());
    }

    #[test]
    fn l_etat_ecrit_par_le_telephone_est_applique_ici_et_pas_renvoye() {
        let _tour = crate::win32::rss_publication::BOITE_DE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut etat = EtatFichiers::default();
        etat.magasin.fusionner(vec![flux_du_serveur("etat", ETAT_TEL)]);
        let plan = reconcilier(&mut etat, &[], &[Famille::RssFlux], 10);
        assert_eq!(plan.ecrire.len(), 1, "à appliquer à la base");
        assert!(!plan.a_envoyer);
        crate::win32::rss_publication::prendre_l_etat();
        assert!(ecrire_un(&plan.ecrire[0]).is_ok());
        assert_eq!(crate::win32::rss_publication::prendre_l_etat().as_deref(), Some(ETAT_TEL));
    }

    #[test]
    fn un_abonnement_publie_par_un_autre_pc_n_atteint_jamais_la_base() {
        let _tour = crate::win32::rss_publication::BOITE_DE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let g = Geste { element: Element { famille: Famille::RssFlux, reference: "f-0123456789abcdef".into(), contenu: Some(r#"{"articles":[]}"#.into()) }, id: String::new(), base_avant: None };
        crate::win32::rss_publication::prendre_l_etat();
        assert!(ecrire_un(&g).is_ok());
        assert_eq!(crate::win32::rss_publication::prendre_l_etat(), None);
        assert!(supprimer_un(&g).is_ok(), "et sa suppression à distance ne détruit rien");
    }

    #[test]
    fn les_articles_publies_ici_partent_vers_le_serveur() {
        let mut etat = EtatFichiers::default();
        let locaux = [Local { element: Element { famille: Famille::RssFlux, reference: "f-0123456789abcdef".into(), contenu: Some(r#"{"articles":[]}"#.into()) }, modifie: 7 }];
        let plan = reconcilier(&mut etat, &locaux, &[Famille::RssFlux], 10);
        assert!(plan.a_envoyer && plan.ecrire.is_empty());
        assert_eq!(etat.magasin.objets.len(), 1);
    }

    #[test]
    fn des_noms_dangereux_ne_passent_pas() {
        for r in ["../x.sh", "a/../b.sh", "C:/x.sh", "..\\x.sh", "/etc/x.sh", "a&b.sh", "con.sh", "x.exe", ""] {
            assert!(!nom_sur(Famille::Script, false, r), "{r}");
        }
        for r in ["..", "a/..", "C:", "a b/", "a/b/c/d/e"] {
            assert!(!nom_sur(Famille::Script, true, r) && !nom_sur(Famille::Touches, true, r), "{r}");
        }
        assert!(nom_sur(Famille::Script, false, "Reseau/ping.sh"));
        assert!(nom_sur(Famille::Touches, false, "Jeux/Mine"));
        assert!(!nom_sur(Famille::Touches, false, "Jeux rapides"), "la référence doit être déjà réduite");
    }

    #[test]
    fn un_geste_echoue_est_retente_et_ne_devient_pas_une_modification_locale() {
        let mut etat = EtatFichiers::default();
        let e = Element { famille: Famille::Script, reference: "r.sh".into(), contenu: Some("du serveur".into()) };
        etat.magasin.fusionner(vec![Objet { id: e.id(), genre: Genre::Fichier, calendrier: String::new(), donnees: e.donnees(), modifie: 5, supprime: false, auteur: String::new() }]);
        let plan = reconcilier(&mut etat, &[], &TOUS, 10);
        assert_eq!(plan.ecrire.len(), 1);
        annuler_les_echecs(&mut etat, &plan.ecrire.iter().collect::<Vec<_>>());
        assert!(etat.base.is_empty(), "la base redevient vide : l'écriture sera retentée");
        let plan2 = reconcilier(&mut etat, &[], &TOUS, 20);
        assert_eq!(plan2.ecrire.len(), 1);
    }

    #[test]
    fn les_pierres_tombales_trop_vieilles_sont_purgees() {
        let mut etat = EtatFichiers::default();
        let e = Element { famille: Famille::Script, reference: "v.sh".into(), contenu: Some(String::new()) };
        etat.magasin.fusionner(vec![Objet { id: e.id(), genre: Genre::Fichier, calendrier: String::new(), donnees: e.donnees(), modifie: 1, supprime: true, auteur: String::new() }]);
        reconcilier(&mut etat, &[], &TOUS, (TOMBE_JOURS_CLIENT + 1) * JOUR_MS);
        assert!(etat.magasin.objets.is_empty());
    }

    #[test]
    fn une_famille_eteinte_n_est_pas_touchee() {
        let mut etat = EtatFichiers::default();
        let plan = reconcilier(&mut etat, &[script("a.sh", "x")], &[Famille::Touches], 10);
        assert!(etat.magasin.objets.is_empty() && !plan.a_envoyer);
    }

    #[test]
    fn l_etat_fait_l_aller_retour_du_disque() {
        let mut etat = EtatFichiers::default();
        reconcilier(&mut etat, &[script("a.sh", "x")], &TOUS, 10);
        let (relu, compte) = etat_depuis_json(&etat_en_json(&etat, "abc"));
        assert_eq!((relu, compte.as_str()), (etat, "abc"));
    }

    #[test]
    fn l_identifiant_ignore_la_casse_et_distingue_fichier_et_dossier() {
        assert_eq!(id_de(Famille::Script, false, "A/B.sh"), id_de(Famille::Script, false, "a/b.SH"));
        assert_ne!(id_de(Famille::Touches, true, "Jeux"), id_de(Famille::Touches, false, "Jeux"));
        assert_ne!(id_de(Famille::Script, false, "x"), id_de(Famille::Touches, false, "x"));
        assert!(crate::win32::agenda_partage::id_valide(&id_de(Famille::Script, false, "x")));
    }
}

#[cfg(test)]
mod tests_cibles {
    use super::*;

    #[test]
    fn des_cibles_perdues_ici_sont_reprises_au_serveur_jamais_supprimees() {
        let f = Famille::Surveillance;
        let cible = crate::win32::surveillance::Cible { id: 1, nom: "a".into(), adresse: "hote".into(), http: false, alerte: true };
        let texte = crate::win32::surveillance::texte_de_synchro(&[cible]);
        let element = Element { famille: f, reference: REFERENCE_SURVEILLANCE.into(), contenu: Some(texte) };
        let mut etat = EtatFichiers::default();
        reconcilier(&mut etat, &[Local { element: element.clone(), modifie: 1 }], &[f], 1_000);
        let plan = reconcilier(&mut etat, &[], &[f], 2_000);
        assert_eq!((plan.ecrire.len(), plan.a_envoyer), (1, false));
        assert!(!etat.magasin.objets[&element.id()].supprime);
    }
}

#[cfg(test)]
mod tests_ssh {
    use super::*;

    fn element(nom: &str) -> Element {
        let texte = format!("nom = \"{nom}\"\nhote = \"hote\"\nport = 22\nutilisateur = \"root\"\nmethode = \"motdepasse\"\n");
        // Remis dans l'ordre de la forme échangée.
        let texte = toml::to_string(&texte.parse::<toml::Table>().unwrap()).unwrap();
        let s = crate::win32::ssh_serveurs::lire_le_texte(&texte).unwrap();
        let reference = crate::win32::ssh_serveurs::reference(&s);
        Element { famille: Famille::Ssh, reference, contenu: Some(crate::win32::ssh_serveurs::texte_de_synchro(&s)) }
    }

    /// L'état d'un PC qui vient de recevoir `distant` sans avoir d'état commun.
    fn recu(distant: &Element) -> EtatFichiers {
        let mut etat = EtatFichiers::default();
        poser(&mut etat, distant, false, None, 1_000);
        etat.magasin.a_pousser.clear();
        etat
    }

    #[test]
    fn un_doublon_attend_le_choix_puis_le_suit() {
        let (ici, distant) = (element("ici"), element("loin"));
        let locaux = [Local { element: ici.clone(), modifie: 5_000 }];
        for garder_ici in [true, false] {
            let mut etat = recu(&distant);
            let plan = reconcilier(&mut etat, &locaux, &[Famille::Ssh], 6_000);
            assert_eq!((plan.doublons.len(), plan.ecrire.len(), plan.a_envoyer), (1, 0, false));
            trancher(&mut etat, &plan.doublons[0], garder_ici);
            let plan = reconcilier(&mut etat, &locaux, &[Famille::Ssh], 7_000);
            assert_eq!((plan.doublons.len(), plan.a_envoyer, plan.ecrire.len()), (0, garder_ici, usize::from(!garder_ici)));
        }
    }

    #[test]
    fn deux_pc_aux_listes_differentes_finissent_avec_les_deux() {
        let cycle = |etat: &mut EtatFichiers, disque: &mut Vec<Element>, serveur: &mut EtatFichiers| {
            // Le serveur est un magasin : on lui pose ce que le PC envoie, on reprend ce qu'il a.
            for o in serveur.magasin.objets.values() {
                etat.magasin.objets.insert(o.id.clone(), o.clone());
            }
            let locaux: Vec<Local> = disque.iter().map(|e| Local { element: e.clone(), modifie: 5_000 }).collect();
            let plan = reconcilier(etat, &locaux, &[Famille::Ssh], 6_000);
            disque.extend(plan.ecrire.iter().map(|g| g.element.clone()));
            assert!(plan.supprimer.is_empty() && plan.doublons.is_empty());
            for o in etat.magasin.objets.values() {
                serveur.magasin.objets.insert(o.id.clone(), o.clone());
            }
            plan.a_envoyer
        };
        let (mut serveur, mut a, mut b) = (EtatFichiers::default(), EtatFichiers::default(), EtatFichiers::default());
        let (mut disque_a, mut disque_b) = (vec![element_de("a")], vec![element_de("b")]);
        cycle(&mut a, &mut disque_a, &mut serveur);
        cycle(&mut b, &mut disque_b, &mut serveur);
        cycle(&mut a, &mut disque_a, &mut serveur);
        assert_eq!((disque_a.len(), disque_b.len()), (2, 2));
        assert!(!cycle(&mut a, &mut disque_a, &mut serveur) && !cycle(&mut b, &mut disque_b, &mut serveur));
    }

    #[test]
    fn deux_calendriers_differents_finissent_avec_les_deux() {
        let element = |nom: &str, genre: &str| {
            let rappel = if genre == "fete-table" { "" } else { "rappel = false\n" };
            let brut = format!("{rappel}nom = \"{nom}\"\njour = 4\nmois = 3\ngenre = \"{genre}\"\n");
            let texte = toml::to_string(&brut.parse::<toml::Table>().unwrap()).unwrap();
            let x = crate::win32::calendrier_synchro::lire_le_texte(&texte).unwrap();
            let reference = crate::win32::calendrier_synchro::reference(&x);
            Element { famille: Famille::Calendrier, reference, contenu: Some(crate::win32::calendrier_synchro::texte_de_synchro(&x)) }
        };
        let cycle = |etat: &mut EtatFichiers, disque: &mut Vec<Element>, serveur: &mut EtatFichiers| {
            for o in serveur.magasin.objets.values() {
                etat.magasin.objets.insert(o.id.clone(), o.clone());
            }
            let locaux: Vec<Local> = disque.iter().map(|e| Local { element: e.clone(), modifie: 5_000 }).collect();
            let plan = reconcilier(etat, &locaux, &[Famille::Calendrier], 6_000);
            disque.extend(plan.ecrire.iter().map(|g| g.element.clone()));
            assert!(plan.supprimer.is_empty() && plan.doublons.is_empty());
            for o in etat.magasin.objets.values() {
                serveur.magasin.objets.insert(o.id.clone(), o.clone());
            }
            plan.a_envoyer
        };
        let (mut serveur, mut a, mut b) = (EtatFichiers::default(), EtatFichiers::default(), EtatFichiers::default());
        let mut disque_a = vec![element("Ana", "anniversaire")];
        let mut disque_b = vec![element("Luc", "fete-table")];
        cycle(&mut a, &mut disque_a, &mut serveur);
        cycle(&mut b, &mut disque_b, &mut serveur);
        cycle(&mut a, &mut disque_a, &mut serveur);
        assert_eq!((disque_a.len(), disque_b.len()), (2, 2));
        assert!(!cycle(&mut a, &mut disque_a, &mut serveur) && !cycle(&mut b, &mut disque_b, &mut serveur));
    }

    fn element_de(hote: &str) -> Element {
        let mut t = toml::Table::new();
        for (cle, valeur) in [("nom", "n"), ("hote", hote), ("utilisateur", "root"), ("methode", "motdepasse")] {
            t.insert(cle.into(), toml::Value::String(valeur.into()));
        }
        t.insert("port".into(), toml::Value::Integer(22));
        let s = crate::win32::ssh_serveurs::lire_le_texte(&toml::to_string(&t).unwrap()).unwrap();
        let reference = crate::win32::ssh_serveurs::reference(&s);
        Element { famille: Famille::Ssh, reference, contenu: Some(crate::win32::ssh_serveurs::texte_de_synchro(&s)) }
    }

    #[test]
    fn une_liste_jamais_vue_attend_la_lecture_du_serveur() {
        assert!(!deja_vue(&EtatFichiers::default(), Famille::Ssh));
        assert!(deja_vue(&recu(&element("a")), Famille::Ssh));
    }
}
