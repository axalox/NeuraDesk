//! **L'ÉCHANGE DE L'AGENDA PARTAGÉ** — le protocole que parlent le serveur du LXC ET les PC
//! entre eux, pur et testé (ni réseau ni disque : voir `agenda_sync`).
//!
//! DEMANDE (2026-12-01) : « synchroniser entre utilisateurs sans passer par le serveur s'il n'y
//! en a pas » ⇒ **DEUX MODES, UN SEUL PROTOCOLE** : un serveur n'est qu'un pair toujours
//! allumé.
//!
//! ⭐ **`POST /v1/echanger`** (jeton `Bearer`, voir `agenda_sync`) :
//! - requête  `{ objets: [mes objets à pousser], resume: { id: empreinte }, ... }` ;
//! - réponse `{ objets: [ceux que l'hôte a plus récents ou que je n'ai pas],
//!   voulus: [ids que j'ai plus récents ou que l'hôte n'a pas] }` ;
//! - si `voulus` n'est pas vide, un SECOND POST (sans `resume`) apporte ces objets.
//!
//! ⭐ **ÉTAT, PAS JOURNAL** : on compare des empreintes d'objets, pas des numéros de révision.
//! Chaque copie reçoit donc tout ce qui lui manque, quel que soit le chemin (A↔B puis B↔C
//! suffit à A↔C) et même si `a_pousser` a été vidé par un autre échange : `a_pousser` n'est
//! qu'une optimisation de ce qu'on envoie d'emblée.
//!
//! ⛔ **L'EMPREINTE PORTE TOUT L'ORDRE DE `l_emporte_sur`** (`modifie`, `auteur`, `supprime`,
//! contenu). Un `resume` qui n'aurait que `modifie` laisserait deux copies de même `modifie`
//! et de contenu différent s'ignorer à jamais. Quand les trois premiers champs sont égaux et
//! que seul le contenu diffère, l'hôte ne sait pas qui gagne : il envoie SA copie ET la
//! demande (`voulus`) ; chacun applique l'ordre total et les deux convergent.
//! ⛔ Le serveur Python reproduit ce calcul à l'identique (`donnees.to_string()` : clés
//! triées, sans espace ; FNV-1a 64 bits) — les cas de `serveur_agenda/cas_de_fusion.json`
//! sont lus par les deux côtés.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::win32::agenda_partage::{Genre, Magasin, Objet};

/// Au plus ce nombre d'objets dans une requête ou une réponse.
pub const OBJETS_MAX: usize = 5000;

/// FNV-1a 64 bits : simple, identique en Python, et suffisant (ce n'est pas de la sécurité,
/// seulement « le contenu est-il le même ? »).
fn fnv1a(octets: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for o in octets {
        h ^= u64::from(*o);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// `[modifie, auteur, supprime, empreinte du contenu en hexadécimal]`.
pub fn empreinte(o: &Objet) -> Value {
    json!([o.modifie, o.auteur, o.supprime, format!("{:016x}", fnv1a(o.donnees.to_string().as_bytes()))])
}

/// Une empreinte lue (`None` si mal formée).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Empreinte {
    modifie: i64,
    auteur: String,
    supprime: bool,
    contenu: String,
}

impl Empreinte {
    fn lire(v: &Value) -> Option<Empreinte> {
        let t = v.as_array().filter(|t| t.len() == 4)?;
        Some(Empreinte {
            modifie: t[0].as_i64().filter(|m| *m >= 0)?,
            auteur: t[1].as_str()?.chars().take(60).collect(),
            supprime: t[2].as_bool()?,
            contenu: t[3].as_str()?.chars().take(16).collect(),
        })
    }

    fn de(o: &Objet) -> Empreinte {
        Empreinte::lire(&empreinte(o)).unwrap_or(Empreinte { modifie: 0, auteur: String::new(), supprime: false, contenu: String::new() })
    }
}

/// Ce que l'hôte conclut en comparant sa copie à l'empreinte du client.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Egal,
    HoteGagne,
    ClientGagne,
    /// Mêmes `modifie`/`auteur`/`supprime`, contenu différent : seul l'ordre sur le contenu
    /// tranche, et l'hôte n'a pas celui du client.
    Indecis,
}

fn comparer(hote: &Empreinte, client: &Empreinte) -> Verdict {
    if hote == client {
        return Verdict::Egal;
    }
    match (hote.modifie, &hote.auteur, hote.supprime).cmp(&(client.modifie, &client.auteur, client.supprime)) {
        Ordering::Greater => Verdict::HoteGagne,
        Ordering::Less => Verdict::ClientGagne,
        Ordering::Equal => Verdict::Indecis,
    }
}

// ───────────────────────────── côté client ─────────────────────────────

/// La première requête : mes objets « à pousser » + l'empreinte de TOUS mes objets.
pub fn requete(m: &Magasin) -> Value {
    let objets: Vec<Value> = m.objets_a_pousser().iter().take(OBJETS_MAX).map(Objet::en_json).collect();
    let resume: serde_json::Map<String, Value> = m.objets.values().take(OBJETS_MAX).map(|o| (o.id.clone(), empreinte(o))).collect();
    json!({ "objets": objets, "resume": resume })
}

/// Les objets de ces `ids` (la seconde requête : pas de `resume`, donc pas de diff).
pub fn requete_des_voulus(m: &Magasin, ids: &[String]) -> Value {
    let objets: Vec<Value> = ids.iter().filter_map(|id| m.objets.get(id)).take(OBJETS_MAX).map(Objet::en_json).collect();
    json!({ "objets": objets })
}

/// Ce qu'une réponse change ici.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Appliquee {
    /// Le nombre d'objets changés dans la copie locale.
    pub changes: usize,
    /// Les ids que l'hôte veut recevoir (à envoyer dans un second POST).
    pub voulus: Vec<String>,
}

/// Applique la réponse : `envoyes` sont les objets de la requête (ils ne sont plus « à
/// pousser » s'ils n'ont pas changé depuis). `Err` si la réponse n'est pas du bon format.
pub fn appliquer_la_reponse(m: &mut Magasin, envoyes: &[Objet], reponse: &Value) -> Result<Appliquee, &'static str> {
    appliquer_portee(m, envoyes, reponse, Portee::Agenda)
}

/// Comme `appliquer_la_reponse`, pour le magasin des NOTES (réponse de `/v1/notes/echanger`).
pub fn appliquer_la_reponse_notes(m: &mut Magasin, envoyes: &[Objet], reponse: &Value) -> Result<Appliquee, &'static str> {
    appliquer_portee(m, envoyes, reponse, Portee::Notes)
}

/// Comme `appliquer_la_reponse`, pour le magasin des FICHIERS (réponse de `/v1/fichiers/echanger`).
pub fn appliquer_la_reponse_fichiers(m: &mut Magasin, envoyes: &[Objet], reponse: &Value) -> Result<Appliquee, &'static str> {
    appliquer_portee(m, envoyes, reponse, Portee::Fichiers)
}

/// Comme `appliquer_la_reponse`, pour le magasin des LIVRES du Lecteur (réponse de `/v1/livres/echanger`).
pub fn appliquer_la_reponse_livres(m: &mut Magasin, envoyes: &[Objet], reponse: &Value) -> Result<Appliquee, &'static str> {
    appliquer_portee(m, envoyes, reponse, Portee::Livres)
}

/// Les quatre espaces d'objets, étanches entre eux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Portee {
    Agenda,
    Notes,
    Fichiers,
    Livres,
}

impl Portee {
    fn accepte(self, genre: Genre) -> bool {
        match self {
            // ⛔ LISTE POSITIVE : l'agenda se joint par le jeton du GROUPE (la famille, des pairs sur Tailscale) ; une liste
            // négative (« tout sauf notes et fichiers ») laisserait entrer chaque genre qu'on ajoutera, livres compris.
            Portee::Agenda => matches!(genre, Genre::Calendrier | Genre::Evenement | Genre::Commentaire | Genre::Memo),
            Portee::Notes => genre == Genre::Note,
            Portee::Fichiers => genre == Genre::Fichier,
            Portee::Livres => matches!(genre, Genre::Livre | Genre::Annotation),
        }
    }
}

fn appliquer_portee(m: &mut Magasin, envoyes: &[Objet], reponse: &Value, notes: Portee) -> Result<Appliquee, &'static str> {
    let recus = lire_objets_de(reponse.get("objets"), notes).ok_or("objets")?;
    let voulus = lire_ids(reponse.get("voulus")).ok_or("voulus")?;
    // Confirmer AVANT de fusionner : un objet de l'hôte qui l'emporte doit vider `a_pousser`.
    m.confirmer(envoyes);
    let changes = m.fusionner(recus);
    Ok(Appliquee { changes, voulus })
}

/// Confirme un envoi sans rien recevoir (la réponse du second POST).
pub fn confirmer_l_envoi(m: &mut Magasin, envoyes: &[Objet]) {
    m.confirmer(envoyes);
}

// ───────────────────────────── côté hôte ─────────────────────────────

fn lire_objets(v: Option<&Value>) -> Option<Vec<Objet>> {
    lire_objets_de(v, Portee::Agenda)
}

/// `notes` : on attend des NOTES (la portée des notes privées) ou, sinon, tout sauf des notes.
/// ⛔ Les deux portées ne se mélangent jamais : un pair de l'agenda ne dépose pas de note dans le
/// magasin partagé, et la réponse du serveur des notes ne remplit pas l'agenda.
fn lire_objets_de(v: Option<&Value>, portee: Portee) -> Option<Vec<Objet>> {
    let liste = v?.as_array().filter(|l| l.len() <= OBJETS_MAX)?;
    // Un objet mal formé fait refuser TOUTE la requête : mieux vaut une erreur visible qu'un
    // agenda qui perd en silence des morceaux.
    liste.iter().map(|o| Objet::depuis_json(o).filter(|o| portee.accepte(o.genre))).collect()
}

pub(crate) fn lire_ids(v: Option<&Value>) -> Option<Vec<String>> {
    let liste = v?.as_array().filter(|l| l.len() <= OBJETS_MAX)?;
    liste.iter().map(|i| i.as_str().filter(|i| crate::win32::agenda_partage::id_valide(i)).map(str::to_string)).collect()
}

/// Traite une requête d'échange : fusionne ce que le client pousse, puis dit ce que l'hôte a
/// de plus (`objets`) et ce qu'il veut (`voulus`). Rend aussi le nombre d'objets changés ici.
/// `Err` : le corps n'est pas une requête valide (rien n'est alors modifié).
pub fn traiter(m: &mut Magasin, requete: &Value) -> Result<(Value, usize), &'static str> {
    traiter_portee(m, requete, Portee::Agenda)
}

/// Comme `traiter`, pour un magasin de NOTES (l'hôte des notes : le serveur Python en vrai, et les tests ici).
pub fn traiter_notes(m: &mut Magasin, requete: &Value) -> Result<(Value, usize), &'static str> {
    traiter_portee(m, requete, Portee::Notes)
}

/// Comme `traiter`, pour un magasin de FICHIERS (les tests ici ; le serveur Python en vrai).
pub fn traiter_fichiers(m: &mut Magasin, requete: &Value) -> Result<(Value, usize), &'static str> {
    traiter_portee(m, requete, Portee::Fichiers)
}

/// Comme `traiter`, pour un magasin de LIVRES (les tests ici ; le serveur Python en vrai).
pub fn traiter_livres(m: &mut Magasin, requete: &Value) -> Result<(Value, usize), &'static str> {
    traiter_portee(m, requete, Portee::Livres)
}

fn traiter_portee(m: &mut Magasin, requete: &Value, notes: Portee) -> Result<(Value, usize), &'static str> {
    let poussés = lire_objets_de(requete.get("objets"), notes).ok_or("objets")?;
    let resume = match requete.get("resume") {
        None | Some(Value::Null) => None,
        Some(Value::Object(carte)) if carte.len() <= OBJETS_MAX => {
            let lues: Option<BTreeMap<&str, Empreinte>> = carte
                .iter()
                .map(|(id, e)| crate::win32::agenda_partage::id_valide(id).then(|| Empreinte::lire(e)).flatten().map(|e| (id.as_str(), e)))
                .collect();
            Some(lues.ok_or("resume")?)
        }
        Some(_) => return Err("resume"),
    };

    // 1. Fusionner d'abord ce que le client pousse (sinon on le lui renverrait).
    let changes = m.fusionner(poussés);

    // 2. Sans `resume` (second POST), il n'y a rien à comparer.
    let Some(resume) = resume else {
        return Ok((json!({ "objets": [], "voulus": [] }), changes));
    };

    let mut a_envoyer: Vec<Value> = Vec::new();
    let mut voulus: Vec<&str> = Vec::new();
    for (id, du_client) in &resume {
        match m.objets.get(*id) {
            None => voulus.push(id),
            Some(local) => match comparer(&Empreinte::de(local), du_client) {
                Verdict::Egal => {}
                Verdict::HoteGagne => a_envoyer.push(local.en_json()),
                Verdict::ClientGagne => voulus.push(id),
                Verdict::Indecis => {
                    a_envoyer.push(local.en_json());
                    voulus.push(id);
                }
            },
        }
    }
    for (id, local) in &m.objets {
        if !resume.contains_key(id.as_str()) {
            a_envoyer.push(local.en_json());
        }
    }
    a_envoyer.truncate(OBJETS_MAX);
    voulus.truncate(OBJETS_MAX);
    Ok((json!({ "objets": a_envoyer, "voulus": voulus }), changes))
}

// ───────────────────────────── un échange complet (tests, et la logique du client) ─────────────────────────────

/// UN ÉCHANGE ENTRE DEUX COPIES, comme le font `agenda_sync` (côté client) et l'hôte : le
/// client envoie sa requête, applique la réponse, puis apporte les `voulus`.
/// Rend `true` si quelque chose a changé d'un côté ou de l'autre.
pub fn echanger(client: &mut Magasin, hote: &mut Magasin) -> Result<bool, &'static str> {
    let corps = requete(client);
    let envoyes = lire_objets(corps.get("objets")).ok_or("objets")?;
    let (reponse, mut changes) = traiter(hote, &corps)?;
    let appliquee = appliquer_la_reponse(client, &envoyes, &reponse)?;
    changes += appliquee.changes;
    if !appliquee.voulus.is_empty() {
        let second = requete_des_voulus(client, &appliquee.voulus);
        let envoyes = lire_objets(second.get("objets")).ok_or("objets")?;
        let (_, c) = traiter(hote, &second)?;
        changes += c;
        confirmer_l_envoi(client, &envoyes);
    }
    Ok(changes > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::agenda_partage::{id_valide, Genre};

    fn id(n: u32) -> String {
        format!("{n:032x}")
    }

    fn objet(n: u32, modifie: i64, auteur: &str, texte: &str) -> Objet {
        Objet { id: id(n), genre: Genre::Memo, calendrier: String::new(), donnees: json!({ "texte": texte }), modifie, supprime: false, auteur: auteur.into() }
    }

    /// Un générateur congruentiel : des « hasards » reproductibles, sans dépendance.
    struct Hasard(u64);
    impl Hasard {
        fn suivant(&mut self, borne: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % borne
        }
    }

    fn instantane(m: &Magasin) -> Vec<(String, Value)> {
        m.objets.values().map(|o| (o.id.clone(), o.en_json())).collect()
    }

    #[test]
    fn deux_copies_vides_ne_changent_rien() {
        let (mut a, mut b) = (Magasin::default(), Magasin::default());
        assert_eq!(echanger(&mut a, &mut b), Ok(false));
    }

    #[test]
    fn un_objet_neuf_va_chez_l_hote_et_un_objet_de_l_hote_vient_chez_le_client() {
        let (mut a, mut b) = (Magasin::default(), Magasin::default());
        a.poser(objet(1, 10, "anne", "pain"));
        b.poser(objet(2, 20, "bob", "lait"));
        assert_eq!(echanger(&mut a, &mut b), Ok(true));
        assert_eq!(instantane(&a), instantane(&b));
        assert_eq!(a.objets.len(), 2);
        // Seul le CLIENT sait que son envoi est arrivé : l'hôte garde ses propres « à pousser » (pour ses autres cibles).
        assert!(a.a_pousser.is_empty(), "plus rien à pousser côté client : {:?}", a.a_pousser);
        assert_eq!(echanger(&mut a, &mut b), Ok(false), "un second échange ne change plus rien");
    }

    #[test]
    fn a_modifie_egal_et_contenu_different_les_deux_copies_convergent() {
        // ⛔ Le cas qu'un `resume` réduit à `modifie` raterait.
        let (mut a, mut b) = (Magasin::default(), Magasin::default());
        a.poser(objet(1, 10, "anne", "pain"));
        b.poser(objet(1, 10, "anne", "beurre"));
        echanger(&mut a, &mut b).unwrap();
        assert_eq!(instantane(&a), instantane(&b));
        // Le contenu qui l'emporte est le plus grand (ordre de `l_emporte_sur`).
        assert_eq!(a.objets[&id(1)].donnees["texte"], "pain".max("beurre"));
    }

    #[test]
    fn le_plus_recent_gagne_dans_les_deux_sens() {
        let (mut a, mut b) = (Magasin::default(), Magasin::default());
        a.poser(objet(1, 10, "anne", "vieux"));
        b.poser(objet(1, 30, "bob", "neuf"));
        echanger(&mut a, &mut b).unwrap();
        assert_eq!(a.objets[&id(1)].donnees["texte"], "neuf");
        assert_eq!(b.objets[&id(1)].donnees["texte"], "neuf");
    }

    #[test]
    fn une_requete_sans_resume_ne_renvoie_rien() {
        let mut hote = Magasin::default();
        hote.poser(objet(1, 10, "anne", "pain"));
        let (reponse, changes) = traiter(&mut hote, &json!({ "objets": [objet(2, 5, "bob", "lait").en_json()] })).unwrap();
        assert_eq!((reponse["objets"].as_array().unwrap().len(), reponse["voulus"].as_array().unwrap().len(), changes), (0, 0, 1));
    }

    #[test]
    fn une_requete_mal_formee_ne_modifie_rien() {
        let mut hote = Magasin::default();
        hote.poser(objet(1, 10, "anne", "pain"));
        let avant = instantane(&hote);
        let bon = objet(2, 5, "bob", "lait").en_json();
        let mauvais = json!({ "id": "pas-un-id", "genre": "memo", "modifie": 1 });
        for requete in [
            json!({ "objets": [bon.clone(), mauvais] }),
            json!({ "objets": "oui" }),
            json!({ "resume": {} }),
            json!({ "objets": [], "resume": { "xx": [1, "a", false, "00"] } }),
            json!({ "objets": [], "resume": { id(3): [1, "a"] } }),
            json!({ "objets": [bon], "resume": 7 }),
        ] {
            assert!(traiter(&mut hote, &requete).is_err(), "devait être refusée : {requete}");
            assert_eq!(instantane(&hote), avant);
        }
        assert!(id_valide(&id(1)));
    }

    #[test]
    fn trois_copies_aux_modifications_croisees_convergent_dans_tous_les_ordres() {
        // Trois copies, des modifications au hasard (dont des égalités de `modifie`, des
        // suppressions), échangées dans plusieurs ordres : TOUTES finissent identiques.
        let ordres: [&[(usize, usize)]; 4] = [
            &[(0, 1), (1, 2), (0, 2)],
            &[(2, 0), (1, 0), (2, 1)],
            &[(0, 1), (0, 2)],
            &[(1, 2), (2, 0), (0, 1), (1, 2)],
        ];
        for (graine, ordre) in ordres.iter().enumerate() {
            let mut hasard = Hasard(graine as u64 + 1);
            let mut copies = [Magasin::default(), Magasin::default(), Magasin::default()];
            for _ in 0..60 {
                let qui = hasard.suivant(3) as usize;
                let n = hasard.suivant(12) as u32 + 1;
                let modifie = hasard.suivant(6) as i64 * 10; // beaucoup d'égalités
                let auteur = ["anne", "bob", "chloé"][hasard.suivant(3) as usize];
                let texte = ["pain", "lait", "œufs", "café"][hasard.suivant(4) as usize];
                if hasard.suivant(5) == 0 && copies[qui].objets.contains_key(&id(n)) {
                    copies[qui].supprimer(&id(n), auteur, modifie);
                } else {
                    copies[qui].poser(objet(n, modifie, auteur, texte));
                }
            }
            // Deux tours suffisent : le premier propage, le second finit les `voulus`.
            for _ in 0..2 {
                for &(c, h) in *ordre {
                    let mut client = std::mem::take(&mut copies[c]);
                    let mut hote = std::mem::take(&mut copies[h]);
                    echanger(&mut client, &mut hote).unwrap();
                    copies[c] = client;
                    copies[h] = hote;
                }
            }
            // Un dernier tour complet pour les ordres incomplets (0↔1, 0↔2 seulement).
            for &(c, h) in &[(0, 1), (0, 2), (1, 2), (0, 1)] {
                let mut client = std::mem::take(&mut copies[c]);
                let mut hote = std::mem::take(&mut copies[h]);
                echanger(&mut client, &mut hote).unwrap();
                copies[c] = client;
                copies[h] = hote;
            }
            assert_eq!(instantane(&copies[0]), instantane(&copies[1]), "ordre {graine} : 0 ≠ 1");
            assert_eq!(instantane(&copies[1]), instantane(&copies[2]), "ordre {graine} : 1 ≠ 2");
        }
    }

    #[test]
    fn un_changement_arrive_a_c_par_b_meme_si_a_pousser_est_vide() {
        // A→B vide `a_pousser` de A ; C ne reçoit pourtant le changement que par B.
        let (mut a, mut b, mut c) = (Magasin::default(), Magasin::default(), Magasin::default());
        a.poser(objet(1, 10, "anne", "pain"));
        echanger(&mut a, &mut b).unwrap();
        assert!(a.a_pousser.is_empty());
        echanger(&mut c, &mut b).unwrap();
        assert_eq!(instantane(&c), instantane(&a));
    }

    #[test]
    fn supprimer_un_evenement_se_propage_avec_ses_commentaires() {
        let (mut a, mut b) = (Magasin::default(), Magasin::default());
        let mut evenement = objet(1, 10, "anne", "x");
        evenement.genre = Genre::Evenement;
        a.poser(evenement);
        let mut commentaire = objet(2, 11, "anne", "y");
        commentaire.genre = Genre::Commentaire;
        commentaire.donnees = json!({ "evenement": id(1), "texte": "y" });
        a.poser(commentaire);
        echanger(&mut a, &mut b).unwrap();
        b.supprimer(&id(1), "bob", 50);
        echanger(&mut a, &mut b).unwrap();
        assert!(a.objets[&id(1)].supprime && a.objets[&id(2)].supprime);
    }

    #[test]
    fn l_empreinte_d_un_contenu_accentue_est_celle_du_serveur_python() {
        // La MÊME valeur est fixée dans `serveur_agenda/test_serveur_agenda.py` : si l'une des deux
        // sérialisations dérive (échappements, ordre des clés, Unicode), un des deux tests casse.
        let donnees = json!({ "texte": "\u{153}ufs \u{e9} \"x\"\n\t\u{1} \u{65e5}\u{672c}", "n": 3, "b": [1, { "z": null, "a": true }] });
        let attendu = "{\"b\":[1,{\"a\":true,\"z\":null}],\"n\":3,\"texte\":\"\u{153}ufs \u{e9} \\\"x\\\"\\n\\t\\u0001 \u{65e5}\u{672c}\"}";
        assert_eq!(donnees.to_string(), attendu);
        assert_eq!(format!("{:016x}", fnv1a(donnees.to_string().as_bytes())), "62dfc4c40f2b927d");
    }

    #[test]
    fn l_empreinte_est_stable() {
        // Valeurs de référence de FNV-1a 64 : le serveur Python doit donner les mêmes.
        assert_eq!(format!("{:016x}", fnv1a(b"")), "cbf29ce484222325");
        assert_eq!(format!("{:016x}", fnv1a(b"a")), "af63dc4c8601ec8c");
    }

    // ───────── les LIVRES du Lecteur : un espace de plus, étanche aux autres ─────────

    fn objet_livre(n: u32, genre: Genre) -> Objet {
        Objet { id: id(n), genre, calendrier: String::new(), donnees: json!({ "sha": "a".repeat(64) }), modifie: 10, supprime: false, auteur: "pc".into() }
    }

    /// ⛔ L'agenda se joint par le jeton du GROUPE : aucun genre d'un autre espace n'y entre. La liste est POSITIVE — un genre
    /// ajouté plus tard n'y entrerait pas par défaut.
    #[test]
    fn l_agenda_n_accepte_que_ses_propres_genres() {
        for genre in [Genre::Livre, Genre::Annotation, Genre::Note, Genre::Fichier] {
            let requete = json!({ "objets": [objet_livre(1, genre).en_json()] });
            assert!(traiter(&mut Magasin::default(), &requete).is_err(), "l'agenda a accepté {genre:?}");
        }
        for genre in [Genre::Calendrier, Genre::Evenement, Genre::Commentaire, Genre::Memo] {
            assert!(traiter(&mut Magasin::default(), &json!({ "objets": [objet_livre(1, genre).en_json()] })).is_ok(), "l'agenda a refusé {genre:?}");
        }
    }

    #[test]
    fn l_espace_des_livres_n_accepte_que_livres_et_annotations_et_eux_seuls() {
        for genre in [Genre::Livre, Genre::Annotation] {
            let mut m = Magasin::default();
            assert!(traiter_livres(&mut m, &json!({ "objets": [objet_livre(1, genre).en_json()] })).is_ok());
            assert_eq!(m.objets.len(), 1);
        }
        for genre in [Genre::Memo, Genre::Note, Genre::Fichier, Genre::Calendrier] {
            let mut m = Magasin::default();
            assert!(traiter_livres(&mut m, &json!({ "objets": [objet_livre(1, genre).en_json()] })).is_err(), "les livres ont accepté {genre:?}");
            assert!(m.objets.is_empty());
        }
        // et les autres espaces refusent un livre
        let livre = json!({ "objets": [objet_livre(1, Genre::Livre).en_json()] });
        assert!(traiter_notes(&mut Magasin::default(), &livre).is_err());
        assert!(traiter_fichiers(&mut Magasin::default(), &livre).is_err());
    }

    #[test]
    fn la_reponse_des_livres_ne_remplit_pas_l_agenda() {
        let reponse = json!({ "objets": [objet_livre(1, Genre::Livre).en_json()], "voulus": [] });
        let mut agenda = Magasin::default();
        assert!(appliquer_la_reponse(&mut agenda, &[], &reponse).is_err());
        assert!(agenda.objets.is_empty());
        let mut livres = Magasin::default();
        assert_eq!(appliquer_la_reponse_livres(&mut livres, &[], &reponse).map(|a| a.changes), Ok(1));
    }

    /// Les plafonds du serveur Python (`cas_de_livres.json`) sont ceux d'ici : un objet qui dépasserait serait refusé d'un côté seulement.
    #[test]
    fn les_plafonds_des_livres_sont_ceux_du_serveur() {
        let cas: Value = serde_json::from_str(include_str!("../../serveur_agenda/cas_de_livres.json")).unwrap();
        assert_eq!(cas["limites"]["objet_octets_max"].as_u64(), Some(crate::win32::agenda_partage::LIVRE_JSON_MAX as u64));
        assert_eq!(cas["limites"]["objets_max_protocole"].as_u64(), Some(OBJETS_MAX as u64));
        assert!(cas["limites"]["livres_objets_max"].as_u64().unwrap() < OBJETS_MAX as u64);
    }
}
