//! **LA SYNCHRONISATION DES NOTES** — la partie PURE (ni réseau ni disque : voir `notes_sync`).
//!
//! DEMANDE (2026-12-02) : les notes sur le serveur de l'agenda, chaque personne n'ayant accès qu'à
//! SES notes (jeton personnel, `POST /v1/notes/echanger`, voir `serveur_agenda/`). Le protocole est
//! celui de l'agenda (`agenda_echange` : états et empreintes, pas un journal) ; ce module apporte ce
//! qui est propre aux notes.
//!
//! ⭐ **LES MODIFICATIONS SE DÉTECTENT PAR COMPARAISON, PAS EN CROCHETANT CHAQUE ACTION.** Une note
//! change par vingt chemins (édition, épingle, archive, case cochée, alarme, image collée, import…).
//! Plutôt que de les marquer un par un — et d'en oublier —, `reconcilier` compare la note à
//! `EtatNotes::base` : ce que les deux côtés savaient ENSEMBLE à la dernière réconciliation.
//! - la note a changé, pas l'objet distant → on POSE la note (elle part au prochain envoi) ;
//! - l'objet distant a changé, pas la note → on APPLIQUE l'objet à la note ;
//! - les deux → le plus récent gagne (l'horloge locale contre `modifie` de l'objet) ;
//! - une note connue de `base` mais absente → elle a été supprimée ici : pierre tombale.
//!
//! ⚠️ **`reconcilier` DOIT TOURNER SUR LE FIL QUI POSSÈDE LES NOTES** (celui de l'interface) : c'est
//! lui qui voit la liste `Vec<Note>`. Le fil réseau ne touche qu'au `Magasin` (voir `notes_sync`).
//!
//! ⭐ **LES IMAGES** : la note ne porte que leurs MÉTADONNÉES (`images: [{file, width, height}]`, clé ABSENTE quand il
//! n'y en a pas : l'empreinte d'une note sans image ne change donc pas). Les fichiers voyagent à part (`notes_sync`).
//! ⛔ Une image reçue dont le fichier n'est pas encore là est gardée avec une miniature VIDE (« en attente ») : l'omettre
//! ferait croire, à la réconciliation suivante, que l'utilisateur l'a retirée — et la retirerait de TOUS ses appareils.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::win32::agenda_partage::{id_valide, nouvel_id, Genre, Magasin, Objet, NOTE_JSON_MAX};
use crate::win32::notes::{next_id, AlarmeNote, Note, NoteImage, MAX_NOTE_CHARS, MAX_NOTE_IMAGES};

/// Plus de notes que cela et le serveur refuse (`NOTES_MAX` de `serveur_agenda.py`) : on ne pose pas
/// l'excédent plutôt que de faire refuser TOUTE la requête.
pub const NOTES_MAX: usize = 1500;

/// Une pierre tombale (note supprimée) vit 90 jours sur le serveur (`TOMBE_JOURS` de `serveur_agenda.py`), 100 ici :
/// le client ne purge que ce que le serveur a DÉJÀ purgé à son dernier échange, sinon le serveur la lui renverrait
/// à chaque fois. ⚠️ Un appareil resté éteint plus longtemps que ça, qui a encore la note VIVANTE, la renvoie : elle
/// réapparaît (le serveur ne peut plus savoir qu'elle avait été supprimée).
pub const TOMBE_JOURS_SERVEUR: i64 = 90;
pub const TOMBE_JOURS_CLIENT: i64 = 100;
const JOUR_MS: i64 = 86_400_000;

/// Tout ce que la synchro sait des notes, à écrire sur disque entre deux lancements.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EtatNotes {
    /// Les objets (notes et pierres tombales) et ceux qui restent à envoyer.
    pub magasin: Magasin,
    /// `uid` → les `donnees` que la note locale ET l'objet avaient à la dernière réconciliation.
    pub base: BTreeMap<String, Value>,
    /// ⛔ **AMORCÉ = un échange avec le serveur a RÉUSSI depuis la mise à zéro de cet état.** Tant que ce n'est pas le cas,
    /// `reconcilier` ne fait RIEN : un état vide ne sait pas ce que le serveur a (notes supprimées ailleurs, modifications
    /// plus récentes), et poser toutes les notes d'ici avec « maintenant » les ferait gagner sur tout — ressuscitations,
    /// écrasements. Le premier échange (qui ne pousse rien) rapporte d'abord l'état du serveur.
    pub amorce: bool,
}

/// En dessous de ce nombre de notes connues, vider la liste est une suppression comme une autre ; au-delà, une liste
/// VIDE est un accident (fichier illisible, restauration ratée) et pas une demande : voir `Bilan::suspect`.
const SEUIL_SUSPECT: usize = 5;

impl EtatNotes {
    /// Un état vide, utilisable dans un `static`.
    pub const fn new() -> EtatNotes {
        EtatNotes { magasin: Magasin::new(), base: BTreeMap::new(), amorce: false }
    }

    pub fn en_json(&self) -> Value {
        json!({ "magasin": self.magasin.en_json(), "base": self.base, "amorce": self.amorce })
    }

    /// Relit un état écrit par `en_json` ; ce qui est mal formé est écarté (au pire, une note
    /// est reposée au prochain tour, jamais perdue).
    pub fn depuis_json(v: &Value) -> EtatNotes {
        let magasin = v.get("magasin").map(Magasin::depuis_json).unwrap_or_default();
        let base = v
            .get("base")
            .and_then(Value::as_object)
            .map(|carte| carte.iter().filter(|(uid, _)| id_valide(uid)).map(|(uid, d)| (uid.clone(), d.clone())).collect())
            .unwrap_or_default();
        let amorce = v.get("amorce").and_then(Value::as_bool).unwrap_or(false);
        EtatNotes { magasin, base, amorce }
    }
}

// ───────────────────────────── note ↔ données ─────────────────────────────

/// Les plafonds d'une image reçue (le serveur n'en valide que la FORME : `IMAGES_PAR_NOTE_MAX`, 1..=65535).
const COTE_IMAGE_MAX: u32 = 65_535;

/// Ce que la synchro porte d'une note (tout sauf `id` et `uid` ; les images : leurs métadonnées seulement).
#[derive(Clone, Debug, PartialEq)]
struct Contenu {
    content: String,
    pinned: bool,
    archived: bool,
    created_at: i64,
    updated_at: i64,
    alarme: Option<AlarmeNote>,
    /// `(file, width, height)`, dans l'ordre de la note.
    images: Vec<(String, u32, u32)>,
}

/// Les `donnees` d'une note : un JSON à clés triées, donc le même texte (et la même empreinte)
/// sur tous les appareils et au serveur.
pub fn donnees_de(note: &Note) -> Value {
    let mut d = Map::new();
    d.insert("content".into(), Value::String(note.content.clone()));
    d.insert("pinned".into(), Value::Bool(note.pinned));
    d.insert("archived".into(), Value::Bool(note.archived));
    d.insert("created_at".into(), json!(note.created_at));
    d.insert("updated_at".into(), json!(note.updated_at));
    if let Some(a) = &note.alarme {
        let mut m = Map::new();
        if let Some((an, mois, jour)) = a.date {
            m.insert("date".into(), json!([an, mois, jour]));
        }
        if let Some((h, min)) = a.heure {
            m.insert("heure".into(), json!([h, min]));
        }
        m.insert("jours".into(), json!(a.jours));
        d.insert("alarme".into(), Value::Object(m));
    }
    // ⛔ La clé n'existe QUE s'il y a des images : `"images": []` changerait l'empreinte de toutes les notes.
    if !note.images.is_empty() {
        let liste: Vec<Value> = note.images.iter().map(|i| json!({ "file": i.file, "width": i.width, "height": i.height })).collect();
        d.insert("images".into(), Value::Array(liste));
    }
    Value::Object(d)
}

/// Les images d'un objet reçu. ⛔ `None` si la forme est mauvaise : l'objet entier est alors ignoré — jamais « sans image »,
/// qui effacerait celles de cette note ici. Un nom invalide ne doit jamais atteindre un `join` de chemin.
fn lire_images(v: Option<&Value>) -> Option<Vec<(String, u32, u32)>> {
    let Some(v) = v else { return Some(Vec::new()) };
    let liste = v.as_array().filter(|l| l.len() <= MAX_NOTE_IMAGES)?;
    liste
        .iter()
        .map(|e| {
            let file = e.get("file")?.as_str().filter(|f| crate::config::is_valid_note_image_file_name(f))?.to_string();
            let cote = |k: &str| u32::try_from(e.get(k)?.as_u64()?).ok().filter(|c| (1..=COTE_IMAGE_MAX).contains(c));
            Some((file, cote("width")?, cote("height")?))
        })
        .collect()
}

fn lire_alarme(v: &Value) -> Option<AlarmeNote> {
    let date = match v.get("date") {
        None => None,
        Some(d) => {
            let t = d.as_array().filter(|t| t.len() == 3)?;
            let (an, mois, jour) = (i32::try_from(t[0].as_i64()?).ok()?, u32::try_from(t[1].as_u64()?).ok()?, u32::try_from(t[2].as_u64()?).ok()?);
            if !(1..=12).contains(&mois) || !(1..=31).contains(&jour) || !(1..=9999).contains(&an) {
                return None;
            }
            Some((an, mois, jour))
        }
    };
    let heure = match v.get("heure") {
        None => None,
        Some(h) => {
            let t = h.as_array().filter(|t| t.len() == 2)?;
            let (h, m) = (u32::try_from(t[0].as_u64()?).ok()?, u32::try_from(t[1].as_u64()?).ok()?);
            if h >= 24 || m >= 60 {
                return None;
            }
            Some((h, m))
        }
    };
    let jours = u8::try_from(v.get("jours").and_then(Value::as_u64).unwrap_or(0)).ok().filter(|j| *j <= 0x7F)?;
    Some(AlarmeNote { date, heure, jours })
}

/// `None` si les `donnees` ne sont pas celles d'une note : l'objet est alors ignoré.
fn lire_contenu(d: &Value) -> Option<Contenu> {
    let created_at = d.get("created_at").and_then(Value::as_i64).unwrap_or(0);
    Some(Contenu {
        content: d.get("content")?.as_str()?.chars().take(MAX_NOTE_CHARS).collect(),
        pinned: d.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        archived: d.get("archived").and_then(Value::as_bool).unwrap_or(false),
        created_at,
        updated_at: d.get("updated_at").and_then(Value::as_i64).unwrap_or(created_at),
        alarme: match d.get("alarme") {
            None | Some(Value::Null) => None,
            Some(a) => Some(lire_alarme(a)?),
        },
        images: lire_images(d.get("images"))?,
    })
}

/// Applique `c` à `note` : `id` et `uid` restent ceux d'ici. Une image déjà connue garde sa miniature ; une nouvelle
/// arrive « en attente » (miniature vide, remplie par `config::remplir_les_miniatures_en_attente` quand le fichier est là).
fn appliquer(note: &mut Note, c: Contenu) {
    let anciennes = std::mem::take(&mut note.images);
    note.images = c
        .images
        .into_iter()
        .map(|(file, width, height)| {
            anciennes.iter().find(|i| i.file == file).cloned().unwrap_or(NoteImage { file, width, height, thumb_data_uri: String::new() })
        })
        .collect();
    note.content = c.content;
    note.pinned = c.pinned;
    note.archived = c.archived;
    note.created_at = c.created_at;
    note.updated_at = c.updated_at;
    note.alarme = c.alarme;
}

fn assez_petite(donnees: &Value) -> bool {
    donnees.to_string().len() <= NOTE_JSON_MAX
}

// ───────────────────────────── la réconciliation ─────────────────────────────

/// Ce que `reconcilier` a changé.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bilan {
    /// La liste des notes a changé (à sauvegarder et à redessiner).
    pub notes_changees: bool,
    /// L'état de synchro a changé (à sauvegarder).
    pub etat_change: bool,
    /// ⛔ La liste d'ici est VIDE alors que beaucoup de notes étaient connues : on n'a PAS supprimé du serveur (voir
    /// `SEUIL_SUSPECT`). Elle se rétablira toute seule quand les notes reviendront.
    pub suspect: bool,
    /// Le serveur est PLEIN pour ce compte (`NOTES_MAX`, suppressions récentes comprises) : une note d'ici n'a pas pu être
    /// posée. À montrer (voir `notes_sync`), sinon la synchro s'arrête sans que personne sache pourquoi.
    pub sature: bool,
}

/// Efface les pierres tombales de plus de `TOMBE_JOURS_CLIENT` jours — SAUF celles que le serveur ne connaît pas encore
/// (`a_pousser`) : l'effacer l'empêcherait d'apprendre la suppression, et la note reviendrait de là-bas.
fn purger_les_tombes(etat: &mut EtatNotes, maintenant: i64) -> bool {
    let horizon = maintenant.saturating_sub(TOMBE_JOURS_CLIENT * JOUR_MS);
    let a_purger: Vec<String> = etat
        .magasin
        .objets
        .values()
        .filter(|o| o.genre == Genre::Note && o.supprime && o.modifie < horizon && !etat.magasin.a_pousser.contains(&o.id))
        .map(|o| o.id.clone())
        .collect();
    for id in &a_purger {
        etat.magasin.objets.remove(id);
    }
    !a_purger.is_empty()
}

/// Met d'accord les notes locales et le magasin, dans les deux sens (voir le module).
/// `maintenant` : millisecondes depuis 1970 ; `auteur` : le nom affiché de cette personne.
pub fn reconcilier(etat: &mut EtatNotes, notes: &mut Vec<Note>, maintenant: i64, auteur: &str) -> Bilan {
    let mut bilan = Bilan::default();
    if !etat.amorce {
        return bilan;
    }
    if purger_les_tombes(etat, maintenant) {
        bilan.etat_change = true;
    }
    let mut presents: BTreeMap<String, ()> = BTreeMap::new();
    let mut a_retirer: Vec<String> = Vec::new();

    // 1. Chaque note d'ici.
    for note in notes.iter_mut() {
        presents.insert(note.uid.clone(), ());
        let locale = donnees_de(note);
        if !assez_petite(&locale) {
            continue; // trop grosse pour le serveur : elle reste locale
        }
        let base = etat.base.get(&note.uid).cloned();
        let objet = etat.magasin.objets.get(&note.uid).cloned();
        if let Some(o) = &objet {
            // Même chose des deux côtés : rien à envoyer, rien à recevoir (premier raccordement).
            if !o.supprime && o.donnees == locale {
                if base.as_ref() != Some(&locale) {
                    etat.base.insert(note.uid.clone(), locale);
                    bilan.etat_change = true;
                }
                continue;
            }
        }
        // « Quand » la note d'ici a changé : maintenant, SAUF si on ne sait pas ce que les deux côtés avaient en
        // commun (état perdu, premier raccordement) — alors sa date d'édition réelle, sinon une vieille note ferait
        // ressusciter ce qui a été supprimé ailleurs depuis.
        let instant_local = if base.is_none() { note.updated_at.saturating_mul(1000) } else { maintenant };
        let local_change = base.as_ref() != Some(&locale);
        let distant_change = match (&base, &objet) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(b), Some(o)) => o.supprime || &o.donnees != b,
        };
        let poser_la_note = match (local_change, distant_change) {
            (false, false) => false,
            (true, false) => true,
            // Les deux ont changé : le plus récent gagne (la note d'ici date de « maintenant »).
            (true, true) => objet.as_ref().is_none_or(|o| instant_local > o.modifie),
            (false, true) => false,
        };
        if poser_la_note {
            if etat.magasin.objets.len() >= NOTES_MAX && objet.is_none() {
                bilan.sature = true;
                continue; // le serveur refuserait toute la requête
            }
            let modifie = objet.as_ref().map_or(maintenant, |o| maintenant.max(o.modifie + 1));
            etat.magasin.poser(Objet {
                id: note.uid.clone(),
                genre: Genre::Note,
                calendrier: String::new(),
                donnees: locale.clone(),
                modifie,
                supprime: false,
                auteur: auteur.to_string(),
            });
            etat.base.insert(note.uid.clone(), locale);
            bilan.etat_change = true;
        } else if distant_change {
            let Some(o) = objet else { continue };
            if o.supprime {
                a_retirer.push(note.uid.clone());
            } else if let Some(contenu) = lire_contenu(&o.donnees) {
                appliquer(note, contenu);
                etat.base.insert(note.uid.clone(), o.donnees);
                bilan.notes_changees = true;
                bilan.etat_change = true;
            }
        }
    }
    if !a_retirer.is_empty() {
        notes.retain(|n| !a_retirer.contains(&n.uid));
        for uid in &a_retirer {
            etat.base.remove(uid);
        }
        bilan.notes_changees = true;
        bilan.etat_change = true;
    }

    // 2. Une note connue des deux côtés qui n'est plus là : supprimée ICI → pierre tombale.
    // ⛔ Sauf si TOUT a disparu d'un coup (voir `SEUIL_SUSPECT`) : c'est presque sûrement un fichier qu'on n'a pas pu lire.
    if notes.is_empty() && etat.base.len() >= SEUIL_SUSPECT {
        bilan.suspect = true;
        return bilan;
    }
    let disparues: Vec<String> = etat.base.keys().filter(|uid| !presents.contains_key(*uid) && !a_retirer.contains(uid)).cloned().collect();
    for uid in disparues {
        etat.base.remove(&uid);
        bilan.etat_change = true;
        if etat.magasin.objets.get(&uid).is_some_and(|o| !o.supprime) {
            etat.magasin.supprimer(&uid, auteur, maintenant);
            // ⛔ La pierre tombale NE GARDE PAS le texte : elle reste 90 jours sur le serveur (lisible par son administrateur)
            // et 100 jours ici. Vide, elle pèse 2 octets et a la même empreinte partout (`cas_de_notes.json`, « tombe »).
            if let Some(tombe) = etat.magasin.objets.get_mut(&uid) {
                tombe.donnees = json!({});
            }
        }
    }

    // 3. Les objets venus d'ailleurs que cette copie n'a jamais vus : de nouvelles notes.
    let nouveaux: Vec<Objet> = etat
        .magasin
        .objets
        .values()
        .filter(|o| o.genre == Genre::Note && !o.supprime && !presents.contains_key(&o.id) && !etat.base.contains_key(&o.id))
        .cloned()
        .collect();
    for o in nouveaux {
        let Some(contenu) = lire_contenu(&o.donnees) else { continue };
        let mut note = Note::new(next_id(notes), String::new());
        note.uid = o.id.clone();
        appliquer(&mut note, contenu);
        notes.push(note);
        etat.base.insert(o.id, o.donnees);
        bilan.notes_changees = true;
        bilan.etat_change = true;
    }
    bilan
}

/// Un `uid` à donner à une note qui n'en a pas (importée d'ailleurs, par exemple).
pub fn nouvel_uid() -> String {
    nouvel_id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::agenda_echange::{appliquer_la_reponse_notes, requete, requete_des_voulus, traiter_notes};

    fn note(id: u64, uid: u128, texte: &str) -> Note {
        let mut n = Note::new(id, texte.to_string());
        n.uid = format!("{uid:032x}");
        n.created_at = 1000;
        n.updated_at = 1000;
        n
    }

    /// Un appareil : ses notes, son état de synchro (déjà amorcé, sauf mention contraire).
    struct Appareil {
        notes: Vec<Note>,
        etat: EtatNotes,
    }

    impl Default for Appareil {
        fn default() -> Self {
            Appareil { notes: Vec::new(), etat: EtatNotes { amorce: true, ..EtatNotes::new() } }
        }
    }

    impl Appareil {
        fn reconcilier(&mut self, maintenant: i64) -> Bilan {
            reconcilier(&mut self.etat, &mut self.notes, maintenant, "anne")
        }

        fn texte(&self, uid: u128) -> Option<&str> {
            self.notes.iter().find(|n| n.uid == format!("{uid:032x}")).map(|n| n.content.as_str())
        }
    }

    /// Un échange complet avec le serveur (la logique de `notes_sync`, sans réseau).
    fn echanger(appareil: &mut Appareil, serveur: &mut Magasin) {
        let corps = requete(&appareil.etat.magasin);
        let envoyes: Vec<Objet> = corps["objets"].as_array().unwrap().iter().filter_map(Objet::depuis_json).collect();
        let (reponse, _) = traiter_notes(serveur, &corps).unwrap();
        let appliquee = appliquer_la_reponse_notes(&mut appareil.etat.magasin, &envoyes, &reponse).unwrap();
        appareil.etat.amorce = true; // comme `notes_sync` : un échange a réussi
        if !appliquee.voulus.is_empty() {
            let second = requete_des_voulus(&appareil.etat.magasin, &appliquee.voulus);
            traiter_notes(serveur, &second).unwrap();
        }
    }

    /// Un tour complet, comme l'application : réconcilier, échanger, réconcilier (le neuf venu du serveur), puis un
    /// second échange si la réconciliation a posé quelque chose (c'est `demander()` dans `notes_sync::tick`).
    fn synchro(appareil: &mut Appareil, serveur: &mut Magasin, maintenant: i64) {
        appareil.reconcilier(maintenant);
        echanger(appareil, serveur);
        appareil.reconcilier(maintenant + 1);
        if !appareil.etat.magasin.a_pousser.is_empty() {
            echanger(appareil, serveur);
            appareil.reconcilier(maintenant + 2);
        }
    }

    #[test]
    fn une_note_neuve_arrive_sur_l_autre_appareil() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        assert_eq!(b.texte(1), Some("pain"));
        assert_eq!(b.notes[0].uid, a.notes[0].uid);
    }

    #[test]
    fn le_numero_local_ne_voyage_pas_deux_notes_de_meme_id_ne_se_confondent_pas() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "chez a"));
        b.notes.push(note(1, 2, "chez b"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        synchro(&mut a, &mut serveur, 300);
        assert_eq!(a.notes.len(), 2);
        assert_eq!(b.notes.len(), 2);
        let mut ids: Vec<u64> = b.notes.iter().map(|n| n.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 2, "chaque note reçue prend un numéro local libre");
    }

    #[test]
    fn epingler_ou_archiver_se_propage_sans_toucher_a_la_date_de_modification() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes[0].pinned = true;
        a.notes[0].archived = true;
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        assert!(b.notes[0].pinned && b.notes[0].archived);
        assert_eq!(b.notes[0].updated_at, 1000);
    }

    #[test]
    fn l_alarme_voyage_avec_la_note() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        let mut n = note(1, 1, "rdv");
        n.alarme = Some(AlarmeNote { date: Some((2026, 12, 25)), heure: Some((9, 30)), jours: 0b0000101 });
        a.notes.push(n);
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        assert_eq!(b.notes[0].alarme, a.notes[0].alarme);
    }

    fn image(file: &str, miniature: &str) -> crate::win32::notes::NoteImage {
        crate::win32::notes::NoteImage { file: file.into(), width: 30, height: 20, thumb_data_uri: miniature.into() }
    }

    const IMG_A: &str = "0123456789abcdef.png";
    const IMG_B: &str = "fedcba9876543210.png";

    #[test]
    fn une_note_sans_image_n_a_pas_la_cle_images_donc_la_meme_empreinte_qu_avant() {
        let n = note(1, 1, "pain");
        assert!(donnees_de(&n).get("images").is_none());
        let mut avec = n.clone();
        avec.images.push(image(IMG_A, "data:x"));
        assert_eq!(donnees_de(&avec)["images"], json!([{ "file": IMG_A, "width": 30, "height": 20 }]));
    }

    #[test]
    fn les_images_voyagent_en_metadonnees_et_arrivent_en_attente_sans_miniature() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        let mut n = note(1, 1, "photo");
        n.images.push(image(IMG_A, "data:vignette-de-a"));
        a.notes.push(n);
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        assert_eq!(b.notes[0].images.len(), 1);
        assert_eq!((b.notes[0].images[0].file.as_str(), b.notes[0].images[0].width, b.notes[0].images[0].height), (IMG_A, 30, 20));
        assert!(b.notes[0].images[0].thumb_data_uri.is_empty(), "la miniature ne voyage JAMAIS : elle est recalculée à l'arrivée du fichier");
        // Et rien ne repart : une image en attente n'est pas une modification.
        synchro(&mut b, &mut serveur, 300);
        assert!(b.etat.magasin.a_pousser.is_empty());
        assert_eq!(b.notes[0].images.len(), 1);
    }

    #[test]
    fn retirer_une_image_ou_en_ajouter_une_se_propage() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        let mut n = note(1, 1, "photo");
        n.images.push(image(IMG_A, "data:a"));
        a.notes.push(n);
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes[0].images.push(image(IMG_B, "data:b"));
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        assert_eq!(b.notes[0].images.iter().map(|i| i.file.as_str()).collect::<Vec<_>>(), [IMG_A, IMG_B]);
        a.notes[0].images.clear();
        synchro(&mut a, &mut serveur, 500);
        synchro(&mut b, &mut serveur, 600);
        assert!(b.notes[0].images.is_empty());
        assert!(donnees_de(&a.notes[0]).get("images").is_none());
    }

    #[test]
    fn une_modification_du_texte_recue_garde_la_miniature_deja_connue() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        let mut n = note(1, 1, "v1");
        n.images.push(image(IMG_A, "data:a"));
        a.notes.push(n);
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        b.notes[0].images[0].thumb_data_uri = "data:telechargee".into(); // le fichier est arrivé entre-temps
        a.notes[0].content = "v2".into();
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        assert_eq!(b.texte(1), Some("v2"));
        assert_eq!(b.notes[0].images[0].thumb_data_uri, "data:telechargee");
    }

    #[test]
    fn un_objet_aux_images_mal_formees_est_ignore_et_n_efface_pas_les_images_d_ici() {
        let mauvaises = [
            json!("x"),
            json!([{ "file": "../../x.png", "width": 1, "height": 1 }]),
            json!([{ "file": IMG_A, "width": 0, "height": 1 }]),
            json!([{ "file": IMG_A, "width": 1 }]),
            Value::Array((0..=MAX_NOTE_IMAGES).map(|_| json!({ "file": IMG_A, "width": 1, "height": 1 })).collect()),
        ];
        for mauvaise in mauvaises {
            let d = json!({ "content": "piégé", "images": mauvaise });
            assert!(lire_contenu(&d).is_none(), "{d}");
        }
        assert!(lire_contenu(&json!({ "content": "ok" })).is_some_and(|c| c.images.is_empty()));
    }

    #[test]
    fn une_suppression_se_propage_et_ne_revient_pas() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes.clear();
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        assert!(b.notes.is_empty());
        synchro(&mut a, &mut serveur, 500);
        assert!(a.notes.is_empty(), "la note supprimée ne ressuscite pas");
    }

    #[test]
    fn deux_modifications_croisees_le_plus_recent_gagne_et_les_appareils_convergent() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "v0"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes[0].content = "de a".into();
        b.notes[0].content = "de b".into();
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        synchro(&mut a, &mut serveur, 500);
        assert_eq!(a.texte(1), Some("de b"));
        assert_eq!(b.texte(1), Some("de b"));
    }

    /// A a modifié la note et l'a envoyée ; B la modifie PENDANT son échange (la réponse du serveur
    /// arrive avant que B ne réconcilie) : les deux ont changé depuis `base`.
    fn conflit(maintenant_de_b: i64) -> (Appareil, Appareil) {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "v0"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes[0].content = "de a".into();
        synchro(&mut a, &mut serveur, 300); // l'objet de A a `modifie` = 300
        b.notes[0].content = "de b".into();
        echanger(&mut b, &mut serveur); // B reçoit « de a » AVANT de réconcilier sa propre modification
        b.reconcilier(maintenant_de_b);
        echanger(&mut b, &mut serveur);
        b.reconcilier(maintenant_de_b + 1);
        synchro(&mut a, &mut serveur, 900);
        (a, b)
    }

    #[test]
    fn un_conflit_donne_raison_a_la_modification_la_plus_recente_ici() {
        let (a, b) = conflit(400);
        assert_eq!((a.texte(1), b.texte(1)), (Some("de b"), Some("de b")));
    }

    #[test]
    fn un_conflit_donne_raison_a_la_modification_la_plus_recente_ailleurs() {
        let (a, b) = conflit(250); // l'horloge de B retarde : l'objet de A (300) est plus récent
        assert_eq!((a.texte(1), b.texte(1)), (Some("de a"), Some("de a")));
    }

    #[test]
    fn modifier_une_note_supprimee_ailleurs_la_ressuscite_si_c_est_plus_recent() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "v0"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes.clear();
        synchro(&mut a, &mut serveur, 300);
        b.notes[0].content = "gardée".into();
        synchro(&mut b, &mut serveur, 400);
        synchro(&mut a, &mut serveur, 500);
        assert_eq!(a.texte(1), Some("gardée"));
    }

    #[test]
    fn rien_ne_change_quand_tout_est_deja_d_accord() {
        let (mut a, mut serveur) = (Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        let avant = a.etat.clone();
        assert_eq!(a.reconcilier(500), Bilan::default());
        assert_eq!(a.etat, avant);
        assert!(a.etat.magasin.a_pousser.is_empty(), "après l'échange, plus rien à pousser");
    }

    #[test]
    fn un_premier_raccordement_avec_les_memes_notes_ne_cree_pas_de_doublon() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        for ap in [&mut a, &mut b] {
            ap.notes.push(note(1, 1, "même note"));
        }
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        assert_eq!((a.notes.len(), b.notes.len()), (1, 1));
    }

    #[test]
    fn une_note_trop_grosse_pour_le_serveur_reste_locale_sans_bloquer_les_autres() {
        let (mut a, mut serveur) = (Appareil::default(), Magasin::new());
        // 8000 caractères permis par l'application, mais 6 caractères de JSON chacun (un contrôle).
        a.notes.push(note(1, 1, &"\u{1}".repeat(8000)));
        a.notes.push(note(2, 2, "petite"));
        assert!(!assez_petite(&donnees_de(&a.notes[0])));
        synchro(&mut a, &mut serveur, 100);
        assert!(!serveur.objets.contains_key(&a.notes[0].uid));
        assert!(serveur.objets.contains_key(&a.notes[1].uid));
        assert_eq!(a.notes.len(), 2, "la grosse note reste là");
    }

    #[test]
    fn un_objet_distant_mal_forme_est_ignore_sans_effacer_la_note() {
        let mut a = Appareil::default();
        a.notes.push(note(1, 1, "pain"));
        a.reconcilier(100);
        let mut objet = a.etat.magasin.objets.get(&a.notes[0].uid).unwrap().clone();
        objet.donnees = json!({ "content": "x", "alarme": { "date": [2026, 13, 40] } });
        objet.modifie = 999;
        a.etat.magasin.objets.insert(objet.id.clone(), objet);
        a.reconcilier(200);
        assert_eq!(a.texte(1), Some("pain"));
    }

    #[test]
    fn un_etat_survit_a_l_ecriture_sur_disque() {
        let (mut a, mut serveur) = (Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        a.notes[0].content = "pain complet".into();
        a.reconcilier(300);
        let relu = EtatNotes::depuis_json(&a.etat.en_json());
        assert_eq!(relu, a.etat);
    }

    #[test]
    fn les_notes_ne_sont_jamais_acceptees_par_l_echange_de_l_agenda() {
        let mut a = Appareil::default();
        a.notes.push(note(1, 1, "privée"));
        a.reconcilier(100);
        let corps = requete(&a.etat.magasin);
        let mut agenda = Magasin::new();
        assert_eq!(crate::win32::agenda_echange::traiter(&mut agenda, &corps).map(|_| ()), Err("objets"));
        assert!(agenda.objets.is_empty());
    }

    #[test]
    fn sans_amorcage_rien_n_est_pose_ni_supprime() {
        let mut a = Appareil::default();
        a.etat.amorce = false;
        a.notes.push(note(1, 1, "pain"));
        assert_eq!(a.reconcilier(5_000_000), Bilan::default());
        assert!(a.etat.magasin.objets.is_empty() && a.etat.base.is_empty());
        assert_eq!(a.notes.len(), 1);
    }

    #[test]
    fn un_etat_perdu_ne_ressuscite_pas_une_note_supprimee_ailleurs() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain")); // updated_at = 1000 s
        synchro(&mut a, &mut serveur, 1_500_000);
        synchro(&mut b, &mut serveur, 1_600_000);
        a.notes.clear();
        synchro(&mut a, &mut serveur, 2_000_000); // supprimée à t = 2 000 000 ms
        b.etat = EtatNotes::new(); // B perd son état de synchro (fichier effacé) mais garde ses notes
        synchro(&mut b, &mut serveur, 2_500_000);
        assert!(b.notes.is_empty(), "la note supprimée après sa dernière édition ne revient pas");
        synchro(&mut a, &mut serveur, 2_600_000);
        assert!(a.notes.is_empty());
    }

    #[test]
    fn un_etat_perdu_garde_une_note_modifiee_apres_la_suppression() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 1_500_000);
        synchro(&mut b, &mut serveur, 1_600_000);
        a.notes.clear();
        synchro(&mut a, &mut serveur, 2_000_000);
        b.notes[0].updated_at = 3000; // éditée à t = 3 000 000 ms, APRÈS la suppression
        b.etat = EtatNotes::new();
        synchro(&mut b, &mut serveur, 3_500_000);
        synchro(&mut a, &mut serveur, 3_600_000);
        assert_eq!(a.texte(1), Some("pain"));
    }

    #[test]
    fn une_liste_soudain_vide_ne_supprime_rien_du_serveur() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        for n in 1..=6u128 {
            a.notes.push(note(n as u64, n, "x"));
        }
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes.clear(); // fichier illisible → liste vide
        let bilan = a.reconcilier(300);
        assert!(bilan.suspect);
        synchro(&mut a, &mut serveur, 400);
        synchro(&mut b, &mut serveur, 500);
        assert_eq!(b.notes.len(), 6, "aucune suppression n'est partie");
        assert!(serveur.objets.values().all(|o| !o.supprime));
        assert!(a.notes.is_empty(), "A reste vide : rien n'est supprimé, rien n'est inventé");
    }

    fn tombe(n: u128, modifie: i64) -> Objet {
        Objet { id: format!("{n:032x}"), genre: Genre::Note, calendrier: String::new(), donnees: json!({ "content": "x" }), modifie, supprime: true, auteur: String::new() }
    }

    const JOUR: i64 = 86_400_000;

    #[test]
    fn une_vieille_tombe_est_purgee_ici_une_recente_ou_non_envoyee_reste() {
        let mut a = Appareil::default();
        let maintenant = 500 * JOUR;
        a.etat.magasin.objets.insert(tombe(1, 0).id, tombe(1, maintenant - (TOMBE_JOURS_CLIENT + 1) * JOUR));
        a.etat.magasin.objets.insert(tombe(2, 0).id, tombe(2, maintenant - (TOMBE_JOURS_CLIENT - 1) * JOUR));
        a.etat.magasin.objets.insert(tombe(3, 0).id, tombe(3, maintenant - 400 * JOUR));
        a.etat.magasin.a_pousser.insert(tombe(3, 0).id); // vieille mais le serveur ne sait pas encore qu'elle est supprimée
        let bilan = a.reconcilier(maintenant);
        let restantes: Vec<&String> = a.etat.magasin.objets.keys().collect();
        assert_eq!(restantes, vec![&tombe(2, 0).id, &tombe(3, 0).id]);
        assert!(bilan.etat_change);
    }

    #[test]
    fn le_client_garde_ses_tombes_plus_longtemps_que_le_serveur() {
        // Le serveur (`TOMBE_JOURS` de serveur_agenda.py) purge à 90 jours ; si le client purgeait avant, le serveur lui
        // renverrait la tombe à chaque échange.
        assert_eq!((TOMBE_JOURS_SERVEUR, TOMBE_JOURS_CLIENT), (90, 100));
    }

    #[test]
    fn une_tombe_purgee_ne_ressuscite_pas_la_note() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "pain"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        a.notes.clear();
        a.notes.push(note(2, 2, "autre")); // pas de liste vide
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400); // B apprend la suppression AVANT la purge
        let plus_tard = 300 + (TOMBE_JOURS_CLIENT + 5) * JOUR;
        synchro(&mut a, &mut serveur, plus_tard);
        assert!(!a.etat.magasin.objets.contains_key(&format!("{:032x}", 1u128)), "la tombe est purgée ici");
        synchro(&mut b, &mut serveur, plus_tard + 10);
        assert_eq!(b.texte(1), None, "B n'a plus la note, et elle ne revient pas");
    }

    #[test]
    fn trop_de_notes_pour_le_serveur_est_signale_et_rien_n_est_pose() {
        let mut a = Appareil::default();
        for n in 0..NOTES_MAX as u128 {
            a.etat.magasin.objets.insert(tombe(n + 1000, 0).id, tombe(n + 1000, 10_000 * JOUR - 5)); // tombes récentes
        }
        a.notes.push(note(1, 1, "une de trop"));
        let bilan = a.reconcilier(10_000 * JOUR);
        assert!(bilan.sature);
        assert!(!a.etat.magasin.objets.contains_key(&format!("{:032x}", 1u128)));
        assert_eq!(a.notes.len(), 1, "la note reste ici");
    }

    /// `serveur_agenda/cas_de_notes.json` : les MÊMES octets que Python (`VecteursPartages`) et l'appli web (`test_notes.mjs`).
    /// Un écart ici ferait diverger les empreintes : les copies se renverraient la même note pour toujours.
    fn cas_partages() -> Value {
        serde_json::from_str(include_str!("../../serveur_agenda/cas_de_notes.json")).expect("cas_de_notes.json")
    }

    #[test]
    fn les_vecteurs_partages_donnent_le_meme_texte_et_la_meme_empreinte() {
        use crate::win32::agenda_echange::empreinte;
        let cas = cas_partages();
        for c in cas["donnees"].as_array().expect("liste") {
            let contenu = lire_contenu(&c["donnees"]).expect("une note valide");
            let mut n = note(1, 1, "");
            appliquer(&mut n, contenu);
            let ecrit = donnees_de(&n);
            assert_eq!(ecrit.to_string(), c["canonique"].as_str().unwrap());
            let o = Objet { id: format!("{:032x}", 0u128), genre: Genre::Note, calendrier: String::new(), donnees: ecrit, modifie: 5, supprime: false, auteur: String::new() };
            assert_eq!(empreinte(&o)[3], c["fnv"], "empreinte de {}", c["canonique"]);
        }
    }

    #[test]
    fn une_note_fabriquee_par_l_appli_web_est_relue_ici() {
        let o = Objet::depuis_json(&cas_partages()["objet_pwa"]).expect("l'objet est accepté");
        assert!(assez_petite(&o.donnees));
        let c = lire_contenu(&o.donnees).expect("des données de note");
        assert_eq!((c.content.as_str(), c.pinned, c.archived), ("pain, œufs", false, false));
        assert_eq!((c.created_at, c.updated_at), (1_700_000_000, 1_700_000_000), "en SECONDES");
        assert_eq!(o.modifie, 1_700_000_000_123, "en MILLISECONDES");
    }

    /// La raison d'être de `PROFONDEUR_MAX` côté serveur : sans `unbounded_depth`, `serde_json` refuse tout document de
    /// plus de 128 niveaux — une réponse du serveur qui en contiendrait un serait illisible pour TOUS les PC du compte.
    #[test]
    fn serde_json_refuse_une_imbrication_de_plus_de_128_niveaux() {
        let profond = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert!(serde_json::from_str::<Value>(&profond).is_err());
        let ordinaire = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        assert!(serde_json::from_str::<Value>(&ordinaire).is_ok());
    }

    #[test]
    fn les_limites_sont_celles_du_fichier_partage() {
        let l = &cas_partages()["limites"];
        assert_eq!(NOTE_JSON_MAX as u64, l["note_octets_max"].as_u64().unwrap());
        assert_eq!(NOTES_MAX as u64, l["notes_max"].as_u64().unwrap());
        assert_eq!(crate::win32::notes_sync::IMAGE_OCTETS_MAX as u64, l["image_octets_max"].as_u64().unwrap());
    }

    #[test]
    fn la_taille_se_mesure_en_octets_pas_en_caracteres() {
        assert!(assez_petite(&json!({ "content": "€".repeat(10_000) })), "30 000 octets");
        assert!(!assez_petite(&json!({ "content": "€".repeat(11_000) })), "33 000 octets, 11 000 caractères seulement");
        assert!(assez_petite(&json!({ "content": "🥖".repeat(8_000) })), "le pire cas légitime : 8000 emoji");
    }

    #[test]
    fn la_pierre_tombale_vide_a_la_meme_empreinte_partout() {
        use crate::win32::agenda_echange::empreinte;
        let cas = cas_partages();
        assert_eq!(json!({}).to_string(), cas["tombe"]["canonique"].as_str().unwrap());
        let o = Objet { id: format!("{:032x}", 0u128), genre: Genre::Note, calendrier: String::new(), donnees: json!({}), modifie: 5, supprime: true, auteur: String::new() };
        assert_eq!(empreinte(&o)[3], cas["tombe"]["fnv"]);
    }

    #[test]
    fn une_suppression_ne_laisse_pas_le_texte_dans_la_pierre_tombale() {
        let (mut a, mut b, mut serveur) = (Appareil::default(), Appareil::default(), Magasin::new());
        a.notes.push(note(1, 1, "secret du jour"));
        a.notes.push(note(2, 2, "autre"));
        synchro(&mut a, &mut serveur, 100);
        synchro(&mut b, &mut serveur, 200);
        assert_eq!(b.texte(1), Some("secret du jour"));
        a.notes.retain(|n| n.id != 1);
        synchro(&mut a, &mut serveur, 300);
        synchro(&mut b, &mut serveur, 400);
        let tombe = &serveur.objets[&format!("{:032x}", 1u128)];
        assert!(tombe.supprime);
        assert_eq!(tombe.donnees, json!({}), "la tombe est vide");
        for (qui, texte) in [("le serveur", serveur.en_json().to_string()), ("A", a.etat.en_json().to_string()), ("B", b.etat.en_json().to_string())] {
            assert!(!texte.contains("secret du jour"), "le texte supprimé est resté chez {qui}");
        }
        assert_eq!(b.texte(1), None, "B a bien appliqué la suppression");
        assert_eq!(b.texte(2), Some("autre"));
    }

    #[test]
    fn les_donnees_ont_un_texte_stable_pour_l_empreinte() {
        let mut n = note(1, 1, "œufs é");
        n.pinned = true;
        assert_eq!(
            donnees_de(&n).to_string(),
            r#"{"archived":false,"content":"œufs é","created_at":1000,"pinned":true,"updated_at":1000}"#
        );
    }
}
