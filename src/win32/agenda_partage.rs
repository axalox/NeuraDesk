//! **L'AGENDA PARTAGÉ** (façon TimeTree) — le MODÈLE, pur et testé. DEMANDE (2026-11-30) :
//! « une applet comme TimeTree » : plusieurs calendriers colorés, des événements (avec
//! répétition et rappel), un fil de commentaires par événement, des mémos partagés.
//!
//! ⭐ **UN SEUL TYPE D'OBJET**, pour que la fusion soit triviale : `Objet { id, genre,
//! calendrier, donnees, modifie, supprime, auteur }`. Les quatre genres (calendrier,
//! événement, commentaire, mémo) ne diffèrent que par leurs `donnees` (du JSON libre,
//! lu avec validation : voir `Evenement::depuis_donnees`).
//!
//! ⭐ **FUSION « LA DERNIÈRE MODIFICATION GAGNE », par objet** (`Magasin::fusionner`) : le
//! plus grand `modifie` l'emporte, l'égalité se départage sur `auteur` puis sur le
//! contenu — le même résultat quel que soit l'ordre dans lequel deux copies s'échangent
//! leurs objets, ce qui est la seule propriété dont la synchronisation a besoin.
//! ⛔ Une suppression est `supprime: true`, JAMAIS un effacement : sinon l'autre copie
//! ne saurait pas que l'objet est parti et le ferait revenir.
//!
//! Le module ne touche ni au réseau ni au disque : voir `agenda_sync` (réseau) et
//! `cef_agenda` (fenêtre, persistance).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// Le plus long texte (titre, note, commentaire…) accepté : ce qui vient d'une autre copie
/// n'est jamais cru sur parole.
const TEXTE_MAX: usize = 4000;
/// Le JSON d'une NOTE, en OCTETS (comme le serveur, `NOTE_MAX` de `serveur_agenda.py`, et l'appli web : la même valeur
/// est dans `serveur_agenda/cas_de_notes.json`, vérifiée par les trois suites de tests). Une note de 8000 caractères
/// tout en emoji pèse 32 000 octets ; elle dépasse les 16 000 octets de l'agenda, d'où une limite à part.
pub const NOTE_JSON_MAX: usize = 32 * 1024;
/// Un script ou une configuration de remappage synchronisés (`fichiers_sync`) : même valeur que `FICHIER_MAX` du serveur.
pub const FICHIER_JSON_MAX: usize = 320 * 1024;
/// Les données d'un objet `livre` ou `annotation` (= `LIVRE_OBJET_MAX` du serveur, vérifié par `cas_de_livres.json`).
pub const LIVRE_JSON_MAX: usize = 8 * 1024;
/// Au plus ce nombre d'occurrences d'une répétition regardées d'un coup.
const OCCURRENCES_MAX: usize = 2000;

// ───────────────────────────── dates civiles ─────────────────────────────

/// Une date du calendrier grégorien.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub an: i32,
    pub mois: u32,
    pub jour: u32,
}

/// Le nombre de jours depuis le 1ᵉʳ janvier 1970 (algorithme de H. Hinnant).
pub(crate) fn jours_depuis_epoque(d: Date) -> i64 {
    let (a, m, j) = (d.an as i64, d.mois as i64, d.jour as i64);
    let a = if m <= 2 { a - 1 } else { a };
    let ere = a.div_euclid(400);
    let annee_ere = a - ere * 400;
    let jour_annee = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + j - 1;
    let jour_ere = annee_ere * 365 + annee_ere / 4 - annee_ere / 100 + jour_annee;
    ere * 146_097 + jour_ere - 719_468
}

fn date_depuis_jours(z: i64) -> Date {
    let z = z + 719_468;
    let ere = z.div_euclid(146_097);
    let jour_ere = z - ere * 146_097;
    let annee_ere = (jour_ere - jour_ere / 1460 + jour_ere / 36_524 - jour_ere / 146_096) / 365;
    let a = annee_ere + ere * 400;
    let jour_annee = jour_ere - (365 * annee_ere + annee_ere / 4 - annee_ere / 100);
    let mp = (5 * jour_annee + 2) / 153;
    let jour = (jour_annee - (153 * mp + 2) / 5 + 1) as u32;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date { an: (if mois <= 2 { a + 1 } else { a }) as i32, mois, jour }
}

pub fn bissextile(an: i32) -> bool {
    (an % 4 == 0 && an % 100 != 0) || an % 400 == 0
}

pub fn jours_dans_le_mois(an: i32, mois: u32) -> u32 {
    match mois {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if bissextile(an) => 29,
        _ => 28,
    }
}

impl Date {
    /// `None` si la date n'existe pas (30 février, mois 13…) ou sort de 1900..=2200.
    pub fn nouvelle(an: i32, mois: u32, jour: u32) -> Option<Date> {
        let valide = (1900..=2200).contains(&an) && (1..=12).contains(&mois) && jour >= 1 && jour <= jours_dans_le_mois(an, mois);
        valide.then_some(Date { an, mois, jour })
    }

    /// `AAAA-MM-JJ`, rien d'autre.
    pub fn lire(texte: &str) -> Option<Date> {
        let mut morceaux = texte.split('-');
        let (an, mois, jour) = (morceaux.next()?, morceaux.next()?, morceaux.next()?);
        if morceaux.next().is_some() || an.len() != 4 || mois.len() != 2 || jour.len() != 2 {
            return None;
        }
        Date::nouvelle(an.parse().ok()?, mois.parse().ok()?, jour.parse().ok()?)
    }

    pub fn ecrire(self) -> String {
        format!("{:04}-{:02}-{:02}", self.an, self.mois, self.jour)
    }

    pub fn jours(self) -> i64 {
        jours_depuis_epoque(self)
    }

    pub fn depuis_jours(z: i64) -> Date {
        date_depuis_jours(z)
    }

    pub fn plus_jours(self, n: i64) -> Date {
        date_depuis_jours(self.jours() + n)
    }

    /// 0 = lundi … 6 = dimanche.
    pub fn jour_de_semaine(self) -> u32 {
        (self.jours() + 3).rem_euclid(7) as u32
    }

    /// Ajoute des mois en ramenant le jour au dernier du mois s'il n'existe pas (le 31
    /// janvier + 1 mois = le 28 ou 29 février) — comme TimeTree et Google Agenda.
    pub fn plus_mois(self, n: i32) -> Date {
        let total = self.an * 12 + (self.mois as i32 - 1) + n;
        let (an, mois) = (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32);
        Date { an, mois, jour: self.jour.min(jours_dans_le_mois(an, mois)) }
    }
}

/// `HH:MM`, rien d'autre.
fn lire_heure(texte: &str) -> Option<u32> {
    let (h, m) = texte.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn ecrire_heure(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

// ───────────────────────────── les objets ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Calendrier,
    Evenement,
    Commentaire,
    Memo,
    /// Une note PRIVÉE (voir `notes_echange`) : elle ne vit que dans le magasin des notes, jamais dans celui de l'agenda.
    Note,
    /// Un SCRIPT, une configuration de REMAPPAGE ou un dossier de l'un d'eux (voir `fichiers_sync`) : un espace à part,
    /// comme les notes.
    Fichier,
    /// La fiche d'un LIVRE du Lecteur (empreinte, nom, où l'on en est) — voir `lecteur_sync` : un espace à part.
    Livre,
    /// Un surlignage ou un signet d'un livre (voir `lecteur_annotations`) : même espace que `Livre`.
    Annotation,
}

impl Genre {
    pub fn code(self) -> &'static str {
        match self {
            Genre::Calendrier => "calendrier",
            Genre::Evenement => "evenement",
            Genre::Commentaire => "commentaire",
            Genre::Memo => "memo",
            Genre::Note => "note",
            Genre::Fichier => "fichier",
            Genre::Livre => "livre",
            Genre::Annotation => "annotation",
        }
    }

    pub fn lire(code: &str) -> Option<Genre> {
        Some(match code {
            "calendrier" => Genre::Calendrier,
            "evenement" => Genre::Evenement,
            "commentaire" => Genre::Commentaire,
            "memo" => Genre::Memo,
            "note" => Genre::Note,
            "fichier" => Genre::Fichier,
            "livre" => Genre::Livre,
            "annotation" => Genre::Annotation,
            _ => return None,
        })
    }
}

/// Un objet partagé. `calendrier` est l'id du calendrier qui le porte (vide pour un
/// calendrier lui-même) ; un commentaire porte en plus l'id de son événement dans
/// `donnees.evenement`.
#[derive(Clone, Debug, PartialEq)]
pub struct Objet {
    pub id: String,
    pub genre: Genre,
    pub calendrier: String,
    pub donnees: Value,
    /// Millisecondes depuis 1970 (UTC), à l'horloge de l'auteur de la modification.
    pub modifie: i64,
    pub supprime: bool,
    pub auteur: String,
}

/// Un identifiant : 32 chiffres hexadécimaux en minuscules. Le serveur et les autres
/// copies ne l'acceptent que sous cette forme (voir `id_valide`).
pub fn id_valide(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// Un nouvel identifiant (`CoCreateGuid`).
pub fn nouvel_id() -> String {
    let g = windows::core::GUID::new().unwrap_or_default();
    format!(
        "{:08x}{:04x}{:04x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

pub fn maintenant_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn texte_borne(v: &Value, champ: &str) -> String {
    v.get(champ).and_then(Value::as_str).unwrap_or("").chars().take(TEXTE_MAX).collect()
}

impl Objet {
    pub fn en_json(&self) -> Value {
        json!({
            "id": self.id,
            "genre": self.genre.code(),
            "calendrier": self.calendrier,
            "donnees": self.donnees,
            "modifie": self.modifie,
            "supprime": self.supprime,
            "auteur": self.auteur,
        })
    }

    /// Un objet venu d'une autre copie ou du serveur : TOUT est vérifié. `None` si un
    /// champ manque ou est mal formé (identifiant, genre, taille, horodatage).
    pub fn depuis_json(v: &Value) -> Option<Objet> {
        let id = v.get("id")?.as_str()?;
        let calendrier = v.get("calendrier").and_then(Value::as_str).unwrap_or("");
        if !id_valide(id) || !(calendrier.is_empty() || id_valide(calendrier)) {
            return None;
        }
        let donnees = v.get("donnees").cloned().unwrap_or(Value::Null);
        let genre = Genre::lire(v.get("genre")?.as_str()?)?;
        // Un objet qui se prétend énorme n'entre pas : le serveur ne limite que la requête.
        let trop_gros = match genre {
            Genre::Note => donnees.to_string().len() > NOTE_JSON_MAX,
            Genre::Fichier => donnees.to_string().len() > FICHIER_JSON_MAX,
            Genre::Livre | Genre::Annotation => donnees.to_string().len() > LIVRE_JSON_MAX,
            _ => donnees.to_string().len() > 4 * TEXTE_MAX,
        };
        if trop_gros {
            return None;
        }
        Some(Objet {
            id: id.to_string(),
            genre,
            calendrier: calendrier.to_string(),
            donnees,
            modifie: v.get("modifie")?.as_i64().filter(|m| *m >= 0)?,
            supprime: v.get("supprime").and_then(Value::as_bool).unwrap_or(false),
            auteur: v.get("auteur").and_then(Value::as_str).unwrap_or("").chars().take(60).collect(),
        })
    }

    /// `true` si `self` doit REMPLACER `autre` (même `id`) : plus récent, puis auteur,
    /// puis contenu — un ordre TOTAL, donc la fusion est la même dans les deux sens.
    fn l_emporte_sur(&self, autre: &Objet) -> bool {
        (self.modifie, &self.auteur, self.supprime, self.donnees.to_string()) > (autre.modifie, &autre.auteur, autre.supprime, autre.donnees.to_string())
    }
}

// ───────────────────────────── le magasin ─────────────────────────────

/// Tous les objets d'une copie, plus ce qu'il faut pour synchroniser.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Magasin {
    pub objets: BTreeMap<String, Objet>,
    /// Les objets modifiés ici, pas encore confirmés par le serveur.
    pub a_pousser: BTreeSet<String>,
}

impl Magasin {
    /// Un magasin vide, utilisable dans un `static`.
    pub const fn new() -> Magasin {
        Magasin { objets: BTreeMap::new(), a_pousser: BTreeSet::new() }
    }


    /// Pose (ou remplace) un objet modifié ICI : il part au prochain envoi.
    pub fn poser(&mut self, objet: Objet) {
        self.a_pousser.insert(objet.id.clone());
        self.objets.insert(objet.id.clone(), objet);
    }

    /// Marque un objet supprimé (jamais un effacement, voir le module). Rend `false` si
    /// l'objet n'existe pas.
    pub fn supprimer(&mut self, id: &str, auteur: &str, maintenant: i64) -> bool {
        let Some(existant) = self.objets.get(id) else { return false };
        let mut objet = existant.clone();
        objet.supprime = true;
        objet.auteur = auteur.to_string();
        // Strictement plus récent que la version qu'on supprime, même si l'horloge recule.
        objet.modifie = maintenant.max(existant.modifie + 1);
        self.poser(objet);
        // Un événement supprimé emporte ses commentaires.
        let orphelins: Vec<String> = self
            .objets
            .values()
            .filter(|o| o.genre == Genre::Commentaire && !o.supprime && o.donnees.get("evenement").and_then(Value::as_str) == Some(id))
            .map(|o| o.id.clone())
            .collect();
        for orphelin in orphelins {
            self.supprimer(&orphelin, auteur, maintenant);
        }
        true
    }

    /// Fusionne des objets reçus. Rend le nombre d'objets changés ici. Un objet qui a
    /// été modifié ICI et pas encore envoyé reste à envoyer s'il l'emporte.
    pub fn fusionner(&mut self, recus: Vec<Objet>) -> usize {
        let mut changes = 0;
        for objet in recus {
            let remplace = match self.objets.get(&objet.id) {
                None => true,
                Some(local) => objet.l_emporte_sur(local),
            };
            if remplace {
                self.a_pousser.remove(&objet.id);
                self.objets.insert(objet.id.clone(), objet);
                changes += 1;
            }
        }
        changes
    }

    /// Les objets à envoyer au serveur.
    pub fn objets_a_pousser(&self) -> Vec<Objet> {
        self.a_pousser.iter().filter_map(|id| self.objets.get(id).cloned()).collect()
    }

    /// Le serveur a reçu ces objets : ils ne sont plus « à pousser » — SAUF si l'objet
    /// local a changé depuis l'envoi (`modifie` différent de celui envoyé).
    pub fn confirmer(&mut self, envoyes: &[Objet]) {
        for envoye in envoyes {
            if self.objets.get(&envoye.id).is_some_and(|o| o.modifie == envoye.modifie && o.donnees == envoye.donnees && o.supprime == envoye.supprime) {
                self.a_pousser.remove(&envoye.id);
            }
        }
    }

    pub fn vivants(&self, genre: Genre) -> impl Iterator<Item = &Objet> {
        self.objets.values().filter(move |o| o.genre == genre && !o.supprime)
    }

    pub fn en_json(&self) -> Value {
        json!({
            "objets": self.objets.values().map(Objet::en_json).collect::<Vec<_>>(),
            "a_pousser": self.a_pousser.iter().collect::<Vec<_>>(),
        })
    }

    /// Relit un magasin écrit par `en_json`. Les objets mal formés sont écartés.
    pub fn depuis_json(v: &Value) -> Magasin {
        let objets: BTreeMap<String, Objet> = v
            .get("objets")
            .and_then(Value::as_array)
            .map(|liste| liste.iter().filter_map(Objet::depuis_json).map(|o| (o.id.clone(), o)).collect())
            .unwrap_or_default();
        let a_pousser = v
            .get("a_pousser")
            .and_then(Value::as_array)
            .map(|liste| liste.iter().filter_map(Value::as_str).filter(|id| objets.contains_key(*id)).map(str::to_string).collect())
            .unwrap_or_default();
        Magasin { objets, a_pousser }
    }
}

// ───────────────────────────── les événements ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequence {
    Jour,
    Semaine,
    Mois,
    An,
}

impl Frequence {
    pub fn code(self) -> &'static str {
        match self {
            Frequence::Jour => "jour",
            Frequence::Semaine => "semaine",
            Frequence::Mois => "mois",
            Frequence::An => "an",
        }
    }

    pub fn lire(code: &str) -> Option<Frequence> {
        Some(match code {
            "jour" => Frequence::Jour,
            "semaine" => Frequence::Semaine,
            "mois" => Frequence::Mois,
            "an" => Frequence::An,
            _ => return None,
        })
    }
}

/// Une répétition : tous les `pas` jours / semaines / mois / ans, jusqu'à `jusqu` inclus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repetition {
    pub frequence: Frequence,
    pub pas: u32,
    pub jusqu: Option<Date>,
}

/// Un événement, lu depuis les `donnees` d'un objet (voir `depuis_donnees`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evenement {
    pub titre: String,
    pub debut: Date,
    /// Minutes depuis minuit ; `None` : toute la journée.
    pub heure: Option<u32>,
    pub fin: Date,
    pub heure_fin: Option<u32>,
    pub lieu: String,
    pub note: String,
    pub repetition: Option<Repetition>,
    /// Minutes AVANT le début ; `None` : pas de rappel.
    pub rappel: Option<u32>,
}

/// Le rappel le plus lointain accepté : une semaine.
const RAPPEL_MAX_MIN: u32 = 7 * 24 * 60;

impl Evenement {
    /// Lit `donnees` en vérifiant tout. `None` si le titre est vide, une date n'existe
    /// pas, ou si la fin précède le début.
    pub fn depuis_donnees(v: &Value) -> Option<Evenement> {
        let titre = texte_borne(v, "titre");
        if titre.trim().is_empty() {
            return None;
        }
        let debut = Date::lire(v.get("debut")?.as_str()?)?;
        let fin = v.get("fin").and_then(Value::as_str).and_then(Date::lire).unwrap_or(debut);
        let heure = v.get("heure").and_then(Value::as_str).and_then(lire_heure);
        let heure_fin = v.get("heure_fin").and_then(Value::as_str).and_then(lire_heure);
        if fin < debut || (fin == debut && matches!((heure, heure_fin), (Some(a), Some(b)) if b < a)) {
            return None;
        }
        let repetition = v.get("repete").filter(|r| !r.is_null()).and_then(|r| {
            Some(Repetition {
                frequence: Frequence::lire(r.get("freq")?.as_str()?)?,
                pas: r.get("pas").and_then(Value::as_u64).unwrap_or(1).clamp(1, 366) as u32,
                jusqu: r.get("jusqu").and_then(Value::as_str).and_then(Date::lire),
            })
        });
        Some(Evenement {
            titre,
            debut,
            heure,
            fin,
            heure_fin,
            lieu: texte_borne(v, "lieu"),
            note: texte_borne(v, "note"),
            repetition,
            rappel: v.get("rappel").and_then(Value::as_u64).map(|m| (m as u32).min(RAPPEL_MAX_MIN)),
        })
    }

    pub fn en_donnees(&self) -> Value {
        json!({
            "titre": self.titre,
            "debut": self.debut.ecrire(),
            "heure": self.heure.map(ecrire_heure),
            "fin": self.fin.ecrire(),
            "heure_fin": self.heure_fin.map(ecrire_heure),
            "lieu": self.lieu,
            "note": self.note,
            "repete": self.repetition.map(|r| json!({
                "freq": r.frequence.code(),
                "pas": r.pas,
                "jusqu": r.jusqu.map(Date::ecrire),
            })),
            "rappel": self.rappel,
        })
    }

    /// Le nombre de jours d'écart entre le début et la fin (0 : un seul jour).
    pub fn duree_en_jours(&self) -> i64 {
        self.fin.jours() - self.debut.jours()
    }

    /// Les débuts d'occurrence dans `[du, au]`, du plus ancien au plus récent. Sans
    /// répétition : le début de l'événement, s'il tombe dans l'intervalle.
    pub fn occurrences(&self, du: Date, au: Date) -> Vec<Date> {
        let mut sortie = Vec::new();
        let Some(rep) = self.repetition else {
            if self.debut >= du && self.debut <= au {
                sortie.push(self.debut);
            }
            return sortie;
        };
        let limite = rep.jusqu.map_or(au, |j| j.min(au));
        let pas = rep.pas as i64;
        match rep.frequence {
            Frequence::Jour | Frequence::Semaine => {
                let ecart = if rep.frequence == Frequence::Jour { pas } else { 7 * pas };
                let depart = self.debut.jours();
                // Premier terme >= du.
                let mut k = if du.jours() > depart { (du.jours() - depart + ecart - 1) / ecart } else { 0 };
                while sortie.len() < OCCURRENCES_MAX {
                    let jour = Date::depuis_jours(depart + k * ecart);
                    if jour > limite {
                        break;
                    }
                    sortie.push(jour);
                    k += 1;
                }
            }
            Frequence::Mois | Frequence::An => {
                let mois_par_pas = if rep.frequence == Frequence::Mois { rep.pas as i32 } else { 12 * rep.pas as i32 };
                let mut k = 0;
                while k < OCCURRENCES_MAX as i32 {
                    let jour = self.debut.plus_mois(k * mois_par_pas);
                    if jour > limite {
                        break;
                    }
                    if jour >= du {
                        sortie.push(jour);
                    }
                    k += 1;
                }
            }
        }
        sortie.retain(|j| *j >= self.debut);
        sortie
    }

    /// L'événement a-t-il une occurrence qui COUVRE ce jour (début ≤ jour ≤ début + durée) ?
    pub fn couvre(&self, jour: Date) -> bool {
        let duree = self.duree_en_jours();
        !self.occurrences(jour.plus_jours(-duree), jour).is_empty()
    }
}

/// Les événements vivants qui couvrent `jour`, triés (journée entière d'abord, puis par
/// heure, puis par titre). Chaque entrée : l'objet et son événement lu.
pub fn evenements_du_jour(magasin: &Magasin, jour: Date) -> Vec<(&Objet, Evenement)> {
    let calendriers_vivants: BTreeSet<&str> = magasin.vivants(Genre::Calendrier).map(|c| c.id.as_str()).collect();
    let mut liste: Vec<(&Objet, Evenement)> = magasin
        .vivants(Genre::Evenement)
        .filter(|o| calendriers_vivants.contains(o.calendrier.as_str()))
        .filter_map(|o| Evenement::depuis_donnees(&o.donnees).map(|e| (o, e)))
        .filter(|(_, e)| e.couvre(jour))
        .collect();
    liste.sort_by(|(_, a), (_, b)| a.heure.cmp(&b.heure).then_with(|| a.titre.cmp(&b.titre)));
    liste
}

// ───────────────────────────── les rappels ─────────────────────────────

/// Un rappel qui doit sonner maintenant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RappelDu {
    /// `<id de l'événement>@<AAAA-MM-JJ>` : une fois par occurrence, jamais deux.
    pub cle: String,
    pub titre: String,
    /// Le jour de l'occurrence, et son heure (`None` : toute la journée).
    pub date: Date,
    pub heure: Option<u32>,
}

/// L'heure à laquelle commence une occurrence « toute la journée », pour son rappel.
const HEURE_JOURNEE_ENTIERE: u32 = 9 * 60;
/// Un rappel manqué (PC éteint) ne sonne plus passé ce délai après le début.
const GRACE_APRES_DEBUT_MIN: i64 = 60;

/// Les rappels à faire sonner à `(auj, minutes)` (heure locale), hors ceux de `deja`.
pub fn rappels_dus(magasin: &Magasin, auj: Date, minutes: u32, deja: &BTreeSet<String>) -> Vec<RappelDu> {
    let maintenant = auj.jours() * 1440 + minutes as i64;
    let calendriers: BTreeSet<&str> = magasin.vivants(Genre::Calendrier).map(|c| c.id.as_str()).collect();
    let mut dus = Vec::new();
    for objet in magasin.vivants(Genre::Evenement).filter(|o| calendriers.contains(o.calendrier.as_str())) {
        let Some(e) = Evenement::depuis_donnees(&objet.donnees) else { continue };
        let Some(avance) = e.rappel else { continue };
        let debut_h = e.heure.unwrap_or(HEURE_JOURNEE_ENTIERE) as i64;
        // Une occurrence de demain ou de la semaine prochaine peut avoir son rappel aujourd'hui.
        for jour in e.occurrences(auj.plus_jours(-1), auj.plus_jours(8)) {
            let debut = jour.jours() * 1440 + debut_h;
            let sonnerie = debut - avance as i64;
            if sonnerie <= maintenant && maintenant <= debut + GRACE_APRES_DEBUT_MIN {
                let cle = format!("{}@{}", objet.id, jour.ecrire());
                if !deja.contains(&cle) {
                    dus.push(RappelDu { cle, titre: e.titre.clone(), date: jour, heure: e.heure });
                }
            }
        }
    }
    dus.sort_by(|a, b| a.cle.cmp(&b.cle));
    dus
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID1: &str = "00000000000000000000000000000001";
    const ID2: &str = "00000000000000000000000000000002";
    const CAL: &str = "0000000000000000000000000000ca01";

    fn d(an: i32, mois: u32, jour: u32) -> Date {
        Date::nouvelle(an, mois, jour).unwrap()
    }

    fn objet(id: &str, genre: Genre, donnees: Value, modifie: i64, auteur: &str) -> Objet {
        Objet { id: id.into(), genre, calendrier: CAL.into(), donnees, modifie, supprime: false, auteur: auteur.into() }
    }

    fn evenement(debut: Date, repete: Option<Repetition>) -> Evenement {
        Evenement { titre: "Dîner".into(), debut, heure: Some(19 * 60), fin: debut, heure_fin: None, lieu: String::new(), note: String::new(), repetition: repete, rappel: Some(30) }
    }

    #[test]
    fn les_dates_font_l_aller_retour_et_connaissent_le_jour_de_semaine() {
        for z in [-1000, 0, 1, 365, 11_017, 20_000, 40_000] {
            assert_eq!(Date::depuis_jours(z).jours(), z);
        }
        assert_eq!(d(1970, 1, 1).jours(), 0);
        // Le 30 novembre 2026 est un lundi, le 1ᵉʳ décembre un mardi.
        assert_eq!(d(2026, 11, 30).jour_de_semaine(), 0);
        assert_eq!(d(2026, 12, 1).jour_de_semaine(), 1);
        assert_eq!(d(2024, 2, 29).plus_jours(1), d(2024, 3, 1));
        assert_eq!(d(2026, 12, 31).plus_jours(1), d(2027, 1, 1));
    }

    #[test]
    fn une_date_qui_n_existe_pas_est_refusee() {
        assert_eq!(Date::lire("2026-02-30"), None);
        assert_eq!(Date::lire("2026-13-01"), None);
        assert_eq!(Date::lire("2026-1-1"), None);
        assert_eq!(Date::lire("2026-01-01-01"), None);
        assert_eq!(Date::lire("1800-01-01"), None);
        assert_eq!(Date::lire("2026-12-05").unwrap().ecrire(), "2026-12-05");
    }

    #[test]
    fn un_mois_plus_loin_ramene_le_jour_au_dernier_du_mois() {
        assert_eq!(d(2026, 1, 31).plus_mois(1), d(2026, 2, 28));
        assert_eq!(d(2024, 1, 31).plus_mois(1), d(2024, 2, 29));
        assert_eq!(d(2026, 11, 15).plus_mois(3), d(2027, 2, 15));
        assert_eq!(d(2026, 3, 10).plus_mois(-3), d(2025, 12, 10));
    }

    #[test]
    fn la_fusion_garde_le_plus_recent_dans_les_deux_sens() {
        let ancien = objet(ID1, Genre::Memo, json!({"texte": "a"}), 100, "anna");
        let recent = objet(ID1, Genre::Memo, json!({"texte": "b"}), 200, "ben");

        let mut a = Magasin::default();
        a.fusionner(vec![ancien.clone()]);
        a.fusionner(vec![recent.clone()]);
        let mut b = Magasin::default();
        b.fusionner(vec![recent.clone()]);
        b.fusionner(vec![ancien]);

        assert_eq!(a.objets, b.objets);
        assert_eq!(a.objets[ID1].donnees["texte"], "b");
    }

    #[test]
    fn une_egalite_d_horodatage_se_departage_sur_l_auteur() {
        let a = objet(ID1, Genre::Memo, json!({"texte": "x"}), 100, "anna");
        let b = objet(ID1, Genre::Memo, json!({"texte": "y"}), 100, "ben");
        let (mut m1, mut m2) = (Magasin::default(), Magasin::default());
        m1.fusionner(vec![a.clone(), b.clone()]);
        m2.fusionner(vec![b, a]);
        assert_eq!(m1.objets, m2.objets);
    }

    #[test]
    fn une_suppression_se_propage_et_ne_revient_pas() {
        let mut a = Magasin::default();
        a.poser(objet(ID1, Genre::Memo, json!({"texte": "x"}), 100, "anna"));
        let mut b = Magasin::default();
        b.fusionner(a.objets_a_pousser());
        assert!(b.supprimer(ID1, "ben", 150));
        // `a` reçoit la suppression : l'objet est marqué, pas effacé.
        a.fusionner(b.objets_a_pousser());
        assert!(a.objets[ID1].supprime);
        // Une copie qui renvoie l'ancienne version ne le ressuscite pas.
        a.fusionner(vec![objet(ID1, Genre::Memo, json!({"texte": "x"}), 100, "anna")]);
        assert!(a.objets[ID1].supprime);
        assert_eq!(a.vivants(Genre::Memo).count(), 0);
    }

    #[test]
    fn supprimer_un_evenement_supprime_ses_commentaires() {
        let mut m = Magasin::default();
        m.poser(objet(ID1, Genre::Evenement, json!({}), 100, "anna"));
        m.poser(objet(ID2, Genre::Commentaire, json!({"evenement": ID1, "texte": "ok"}), 110, "anna"));
        m.supprimer(ID1, "anna", 200);
        assert!(m.objets[ID1].supprime && m.objets[ID2].supprime);
    }

    #[test]
    fn une_modification_locale_plus_recente_reste_a_envoyer() {
        let mut m = Magasin::default();
        m.poser(objet(ID1, Genre::Memo, json!({"texte": "local"}), 300, "anna"));
        // Le serveur rend une version plus ANCIENNE : elle ne remplace rien, l'envoi reste dû.
        m.fusionner(vec![objet(ID1, Genre::Memo, json!({"texte": "vieux"}), 100, "ben")]);
        assert_eq!(m.objets[ID1].donnees["texte"], "local");
        assert!(m.a_pousser.contains(ID1));
    }

    #[test]
    fn confirmer_n_efface_pas_une_modification_arrivee_pendant_l_envoi() {
        let mut m = Magasin::default();
        m.poser(objet(ID1, Genre::Memo, json!({"texte": "v1"}), 100, "anna"));
        let envoyes = m.objets_a_pousser();
        // Pendant l'envoi, l'utilisateur modifie encore.
        m.poser(objet(ID1, Genre::Memo, json!({"texte": "v2"}), 200, "anna"));
        m.confirmer(&envoyes);
        assert!(m.a_pousser.contains(ID1), "la v2 n'est pas encore partie");
    }

    #[test]
    fn un_objet_mal_forme_est_refuse() {
        assert!(Objet::depuis_json(&json!({"id": "x", "genre": "memo", "modifie": 1})).is_none());
        assert!(Objet::depuis_json(&json!({"id": ID1, "genre": "autre", "modifie": 1})).is_none());
        assert!(Objet::depuis_json(&json!({"id": ID1, "genre": "memo", "modifie": -5})).is_none());
        assert!(Objet::depuis_json(&json!({"id": ID1, "genre": "memo", "modifie": 1, "calendrier": "pas un id"})).is_none());
        let enorme = "x".repeat(5 * TEXTE_MAX);
        assert!(Objet::depuis_json(&json!({"id": ID1, "genre": "memo", "modifie": 1, "donnees": {"texte": enorme}})).is_none());
        assert!(Objet::depuis_json(&json!({"id": ID1, "genre": "memo", "modifie": 1})).is_some());
    }

    #[test]
    fn le_magasin_fait_l_aller_retour_json() {
        let mut m = Magasin::default();
        m.poser(objet(ID1, Genre::Memo, json!({"texte": "x"}), 100, "anna"));
        m.fusionner(vec![objet(ID2, Genre::Memo, json!({"texte": "y"}), 50, "ben")]);
        assert_eq!(Magasin::depuis_json(&m.en_json()), m);
    }

    #[test]
    fn un_identifiant_a_la_bonne_forme() {
        assert!(id_valide(&nouvel_id()));
        assert_ne!(nouvel_id(), nouvel_id());
        assert!(!id_valide("ABC"));
        assert!(!id_valide(&"G".repeat(32)));
    }

    #[test]
    fn un_evenement_lu_puis_ecrit_ne_change_pas() {
        let mut e = evenement(d(2026, 12, 5), Some(Repetition { frequence: Frequence::Semaine, pas: 2, jusqu: Some(d(2027, 3, 1)) }));
        e.lieu = "Chez Anna".into();
        e.fin = d(2026, 12, 6);
        e.heure_fin = Some(60);
        assert_eq!(Evenement::depuis_donnees(&e.en_donnees()), Some(e));
    }

    #[test]
    fn un_evenement_invalide_est_refuse() {
        assert!(Evenement::depuis_donnees(&json!({"titre": "  ", "debut": "2026-12-05"})).is_none());
        assert!(Evenement::depuis_donnees(&json!({"titre": "x", "debut": "2026-12-32"})).is_none());
        assert!(Evenement::depuis_donnees(&json!({"titre": "x"})).is_none());
        // La fin ne précède pas le début.
        assert!(Evenement::depuis_donnees(&json!({"titre": "x", "debut": "2026-12-05", "fin": "2026-12-04"})).is_none());
        assert!(Evenement::depuis_donnees(&json!({"titre": "x", "debut": "2026-12-05", "heure": "20:00", "heure_fin": "19:00"})).is_none());
    }

    #[test]
    fn sans_repetition_un_evenement_n_a_qu_une_occurrence() {
        let e = evenement(d(2026, 12, 5), None);
        assert_eq!(e.occurrences(d(2026, 12, 1), d(2026, 12, 31)), vec![d(2026, 12, 5)]);
        assert!(e.occurrences(d(2026, 12, 6), d(2026, 12, 31)).is_empty());
    }

    #[test]
    fn une_repetition_hebdomadaire_s_arrete_a_sa_limite() {
        let e = evenement(d(2026, 12, 5), Some(Repetition { frequence: Frequence::Semaine, pas: 1, jusqu: Some(d(2026, 12, 19)) }));
        assert_eq!(e.occurrences(d(2026, 12, 1), d(2027, 1, 31)), vec![d(2026, 12, 5), d(2026, 12, 12), d(2026, 12, 19)]);
        // Une fenêtre qui commence au milieu retrouve les bonnes dates.
        assert_eq!(e.occurrences(d(2026, 12, 10), d(2026, 12, 31)), vec![d(2026, 12, 12), d(2026, 12, 19)]);
    }

    #[test]
    fn une_repetition_mensuelle_le_31_tombe_le_dernier_jour_du_mois() {
        let e = evenement(d(2026, 1, 31), Some(Repetition { frequence: Frequence::Mois, pas: 1, jusqu: None }));
        let dates = e.occurrences(d(2026, 1, 1), d(2026, 4, 30));
        assert_eq!(dates, vec![d(2026, 1, 31), d(2026, 2, 28), d(2026, 3, 31), d(2026, 4, 30)]);
    }

    #[test]
    fn une_repetition_annuelle_et_une_quotidienne_a_pas() {
        let anniv = evenement(d(2020, 2, 29), Some(Repetition { frequence: Frequence::An, pas: 1, jusqu: None }));
        assert_eq!(anniv.occurrences(d(2026, 1, 1), d(2026, 12, 31)), vec![d(2026, 2, 28)]);
        let tous_les_3_jours = evenement(d(2026, 12, 1), Some(Repetition { frequence: Frequence::Jour, pas: 3, jusqu: None }));
        assert_eq!(tous_les_3_jours.occurrences(d(2026, 12, 2), d(2026, 12, 10)), vec![d(2026, 12, 4), d(2026, 12, 7), d(2026, 12, 10)]);
    }

    #[test]
    fn rien_avant_le_debut_de_l_evenement() {
        let e = evenement(d(2026, 12, 5), Some(Repetition { frequence: Frequence::Jour, pas: 1, jusqu: None }));
        assert_eq!(e.occurrences(d(2026, 11, 1), d(2026, 12, 6)), vec![d(2026, 12, 5), d(2026, 12, 6)]);
    }

    #[test]
    fn un_evenement_de_plusieurs_jours_couvre_chaque_jour() {
        let mut e = evenement(d(2026, 12, 24), None);
        e.fin = d(2026, 12, 26);
        assert!(!e.couvre(d(2026, 12, 23)));
        assert!(e.couvre(d(2026, 12, 24)) && e.couvre(d(2026, 12, 25)) && e.couvre(d(2026, 12, 26)));
        assert!(!e.couvre(d(2026, 12, 27)));
    }

    #[test]
    fn les_evenements_du_jour_sont_tries_et_ignorent_calendriers_et_objets_supprimes() {
        let mut m = Magasin::default();
        let calendrier = Objet { id: CAL.into(), genre: Genre::Calendrier, calendrier: String::new(), donnees: json!({"nom": "Famille", "couleur": "#4aa3ff"}), modifie: 1, supprime: false, auteur: "a".into() };
        m.poser(calendrier);
        let soir = evenement(d(2026, 12, 5), None).en_donnees();
        let mut matin = evenement(d(2026, 12, 5), None);
        matin.titre = "Marché".into();
        matin.heure = Some(9 * 60);
        m.poser(objet(ID1, Genre::Evenement, soir, 10, "a"));
        m.poser(objet(ID2, Genre::Evenement, matin.en_donnees(), 10, "a"));
        let titres: Vec<String> = evenements_du_jour(&m, d(2026, 12, 5)).into_iter().map(|(_, e)| e.titre).collect();
        assert_eq!(titres, ["Marché", "Dîner"]);
        // Un calendrier supprimé cache ses événements.
        m.supprimer(CAL, "a", 20);
        assert!(evenements_du_jour(&m, d(2026, 12, 5)).is_empty());
    }

    fn avec_calendrier() -> Magasin {
        let mut m = Magasin::default();
        m.poser(Objet { id: CAL.into(), genre: Genre::Calendrier, calendrier: String::new(), donnees: json!({"nom": "F"}), modifie: 1, supprime: false, auteur: "a".into() });
        m
    }

    #[test]
    fn un_rappel_sonne_a_l_heure_et_une_seule_fois() {
        let mut m = avec_calendrier();
        // Dîner à 19:00, rappel 30 minutes avant.
        m.poser(objet(ID1, Genre::Evenement, evenement(d(2026, 12, 5), None).en_donnees(), 10, "a"));
        let mut deja = BTreeSet::new();
        assert!(rappels_dus(&m, d(2026, 12, 5), 18 * 60 + 29, &deja).is_empty(), "trop tôt");
        let dus = rappels_dus(&m, d(2026, 12, 5), 18 * 60 + 30, &deja);
        assert_eq!(dus.len(), 1);
        assert_eq!(dus[0].titre, "Dîner");
        deja.insert(dus[0].cle.clone());
        assert!(rappels_dus(&m, d(2026, 12, 5), 18 * 60 + 45, &deja).is_empty(), "déjà sonné");
        assert!(rappels_dus(&m, d(2026, 12, 5), 20 * 60 + 5, &BTreeSet::new()).is_empty(), "trop tard : le PC était éteint");
    }

    #[test]
    fn un_rappel_d_un_jour_avant_sonne_la_veille_et_une_repetition_sonne_chaque_fois() {
        let mut m = avec_calendrier();
        let mut e = evenement(d(2026, 12, 5), Some(Repetition { frequence: Frequence::Semaine, pas: 1, jusqu: None }));
        e.rappel = Some(1440);
        m.poser(objet(ID1, Genre::Evenement, e.en_donnees(), 10, "a"));
        // La veille de la 2ᵉ occurrence (le 12), à 19:00.
        let dus = rappels_dus(&m, d(2026, 12, 11), 19 * 60, &BTreeSet::new());
        assert_eq!(dus.len(), 1);
        assert_eq!(dus[0].date, d(2026, 12, 12));
    }

    #[test]
    fn un_evenement_supprime_ou_sans_calendrier_ne_sonne_pas() {
        let mut m = Magasin::default();
        m.poser(objet(ID1, Genre::Evenement, evenement(d(2026, 12, 5), None).en_donnees(), 10, "a"));
        assert!(rappels_dus(&m, d(2026, 12, 5), 19 * 60, &BTreeSet::new()).is_empty(), "pas de calendrier vivant");
        let mut m = avec_calendrier();
        m.poser(objet(ID1, Genre::Evenement, evenement(d(2026, 12, 5), None).en_donnees(), 10, "a"));
        assert_eq!(rappels_dus(&m, d(2026, 12, 5), 19 * 60, &BTreeSet::new()).len(), 1);
        m.supprimer(ID1, "a", 50);
        assert!(rappels_dus(&m, d(2026, 12, 5), 19 * 60, &BTreeSet::new()).is_empty());
    }
}
