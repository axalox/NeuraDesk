//! LA SYNCHRONISATION DES ABONNEMENTS de l'applet « Flux RSS » avec le serveur (famille `rss` de `fichiers_sync`, même compte
//! personnel que les notes). Que de la logique pure + une boîte aux lettres : ni réseau, ni disque de la base.
//!
//! * Ce qui voyage : la LISTE des abonnements (adresse, nom, titre, site, dossier, actif) — JAMAIS les articles, ni leur état
//!   (lu, favori, étiquettes), ni les erreurs et dates de relevé : chaque PC retélécharge ses articles.
//! * Le texte est DÉTERMINISTE (trié par identifiant, sans champ volatil) : deux PC qui ont les mêmes abonnements envoient le
//!   même texte, donc la synchro ne voit pas de « changement » à chaque cycle.
//! * ⛔ **Rien venu du serveur n'est cru** : chaque adresse doit être http(s) vers un hôte PUBLIC (un serveur compromis ne doit
//!   pas pouvoir faire relever `http://192.168.…`), la liste est bornée, et une liste VIDE reçue ne vide jamais la nôtre.
//! * La synchro tourne sur son fil ; la base appartient au fil de l'interface. Le texte reçu attend donc ici
//!   (`deposer_l_entrant`) que `cef_rss` le prenne et l'applique (`Base::appliquer_les_abonnements`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::win32::rss_base::{id_de_l_abonnement, Abonnement, Base};
use crate::win32::rss_reseau;

/// Plus que cela dans un texte reçu : refusé en bloc.
pub const ABONNEMENTS_MAX: usize = 1000;
const TEXTE_MAX: usize = 300;

/// Le texte échangé : JSON compact, abonnements triés par identifiant.
pub fn texte_de_synchro(abonnements: &[Abonnement]) -> String {
    let tries: BTreeMap<&str, &Abonnement> = abonnements.iter().map(|a| (a.id.as_str(), a)).collect();
    let liste: Vec<Value> = tries
        .values()
        .map(|a| json!({ "url": a.url, "nom": a.nom, "titre": a.titre, "site": a.site, "dossier": a.dossier, "actif": a.actif }))
        .collect();
    json!({ "version": 1, "abonnements": liste }).to_string()
}

fn couper(t: &str, max: usize) -> String {
    t.chars().take(max).collect()
}

/// Les abonnements que dit ce texte, ou `None` s'il est illisible ou démesuré. Une entrée douteuse (adresse non http(s), hôte
/// local ou privé) est IGNORÉE, pas prise pour une suppression.
pub fn abonnements_de_synchro(texte: &str) -> Option<Vec<Abonnement>> {
    let v: Value = serde_json::from_str(texte.trim_start_matches('\u{feff}')).ok()?;
    let liste = v.get("abonnements")?.as_array()?;
    if liste.len() > ABONNEMENTS_MAX {
        return None;
    }
    let mut sortie: Vec<Abonnement> = Vec::new();
    for o in liste.iter().filter_map(Value::as_object) {
        let texte = |k: &str, max: usize| couper(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
        let url = texte("url", 2000).trim().to_string();
        if !rss_reseau::hote_public(&url) || url.contains(char::is_whitespace) {
            continue;
        }
        let id = id_de_l_abonnement(&url);
        if sortie.iter().any(|a| a.id == id) {
            continue;
        }
        sortie.push(Abonnement {
            id,
            url,
            titre: texte("titre", TEXTE_MAX),
            nom: texte("nom", TEXTE_MAX),
            site: texte("site", 500),
            dossier: texte("dossier", 80).trim().to_string(),
            actif: o.get("actif").and_then(Value::as_bool).unwrap_or(true),
            ..Default::default()
        });
    }
    Some(sortie)
}

pub fn texte_valide(texte: &str) -> bool {
    abonnements_de_synchro(texte).is_some()
}

impl Base {
    /// Aligne les abonnements sur la liste reçue : ajoute les nouveaux, met à jour nom/dossier/actif des existants, retire ceux
    /// qui n'y sont plus (avec leurs articles). Les relevés et erreurs d'un abonnement existant restent. `true` si quelque
    /// chose a changé. ⛔ Une liste reçue VIDE (ou dont tout a été refusé) ne change rien : elle ne détruit pas nos abonnements.
    pub fn appliquer_les_abonnements(&mut self, recus: &[Abonnement]) -> bool {
        if recus.is_empty() {
            return false;
        }
        let mut change = false;
        let absents: Vec<String> = self.abonnements.iter().filter(|a| !recus.iter().any(|r| r.id == a.id)).map(|a| a.id.clone()).collect();
        for id in absents {
            self.supprimer_l_abonnement(&id);
            change = true;
        }
        for r in recus {
            match self.abonnements.iter_mut().find(|a| a.id == r.id) {
                Some(a) => {
                    let neuf = (&r.nom, &r.dossier, r.actif, &r.site);
                    if (&a.nom, &a.dossier, a.actif, &a.site) != neuf {
                        a.nom = r.nom.clone();
                        a.dossier = r.dossier.clone();
                        a.actif = r.actif;
                        a.site = r.site.clone();
                        change = true;
                    }
                    if a.titre.is_empty() && !r.titre.is_empty() {
                        a.titre = r.titre.clone();
                        change = true;
                    }
                }
                None => {
                    self.abonnements.push(r.clone());
                    change = true;
                }
            }
        }
        change
    }
}

/// Le fichier de la base de l'applet (la synchro lit SES abonnements ; elle ne l'écrit jamais : il appartient à `cef_rss`).
pub fn chemin() -> Option<std::path::PathBuf> {
    crate::config::config_path("rss_base.json")
}

/// Le texte de synchro de la base telle qu'elle est sur le disque ; `None` si elle est illisible ou sans abonnement.
pub fn texte_du_disque() -> Option<String> {
    let brut = std::fs::read_to_string(chemin()?).ok()?;
    let v: Value = serde_json::from_str(brut.trim_start_matches('\u{feff}')).ok()?;
    let base = Base::depuis_json(v.get("abonnements").unwrap_or(&Value::Null), &Value::Null);
    (!base.abonnements.is_empty()).then(|| texte_de_synchro(&base.abonnements))
}

// ───────────────────────────── la boîte aux lettres ─────────────────────────────

static ENTRANT: Mutex<Option<String>> = Mutex::new(None);

fn verrou() -> std::sync::MutexGuard<'static, Option<String>> {
    ENTRANT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Le fil de synchro dépose le texte reçu (déjà validé).
pub fn deposer_l_entrant(texte: &str) {
    *verrou() = Some(texte.to_string());
}

/// Ce qui attend d'être appliqué, sans le retirer : le fil de synchro le compte comme « l'état local » tant qu'il n'est pas pris
/// (sinon il renverrait l'ancienne liste du disque au serveur).
pub fn entrant_en_attente() -> Option<String> {
    verrou().clone()
}

/// Le fil de l'interface prend le texte reçu pour l'appliquer.
pub fn prendre_l_entrant() -> Option<String> {
    verrou().take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abo(url: &str, nom: &str, dossier: &str) -> Abonnement {
        Abonnement { id: id_de_l_abonnement(url), url: url.into(), nom: nom.into(), dossier: dossier.into(), actif: true, ..Default::default() }
    }

    #[test]
    fn le_texte_ne_depend_ni_de_l_ordre_ni_des_champs_volatils() {
        let a = abo("https://a.example/feed", "A", "X");
        let b = abo("https://b.example/feed", "B", "");
        let mut a2 = a.clone();
        a2.erreur = "timeout".into();
        a2.releve = 12345;
        assert_eq!(texte_de_synchro(&[a.clone(), b.clone()]), texte_de_synchro(&[b, a2]));
    }

    #[test]
    fn un_aller_retour_redonne_les_memes_abonnements() {
        let liste = vec![abo("https://a.example/feed", "A", "Dossier"), Abonnement { actif: false, ..abo("https://b.example/rss", "", "") }];
        let t = texte_de_synchro(&liste);
        let mut lus = abonnements_de_synchro(&t).unwrap();
        lus.sort_by(|x, y| x.url.cmp(&y.url));
        assert_eq!(lus.len(), 2);
        assert_eq!((lus[0].nom.as_str(), lus[0].dossier.as_str(), lus[0].actif), ("A", "Dossier", true));
        assert!(!lus[1].actif);
    }

    #[test]
    fn les_adresses_locales_ou_etranges_venues_du_serveur_sont_ignorees() {
        let t = json!({ "abonnements": [
            { "url": "http://192.168.1.10/feed" }, { "url": "http://localhost/x" }, { "url": "file:///c:/secret" },
            { "url": "javascript:alert(1)" }, { "url": "https://ok.example/feed" } ] })
        .to_string();
        let lus = abonnements_de_synchro(&t).unwrap();
        assert_eq!(lus.len(), 1);
        assert_eq!(lus[0].url, "https://ok.example/feed");
    }

    #[test]
    fn un_texte_illisible_ou_demesure_est_refuse() {
        assert!(!texte_valide("pas du json"));
        assert!(!texte_valide("{}"));
        let enorme: Vec<Value> = (0..=ABONNEMENTS_MAX).map(|i| json!({ "url": format!("https://h{i}.example/f") })).collect();
        assert!(!texte_valide(&json!({ "abonnements": enorme }).to_string()));
    }

    #[test]
    fn une_liste_recue_vide_ne_detruit_pas_la_notre() {
        let mut b = Base::default();
        b.ajouter("https://a.example/feed", "A", "", "").unwrap();
        assert!(!b.appliquer_les_abonnements(&[]));
        assert_eq!(b.abonnements.len(), 1);
    }

    #[test]
    fn la_liste_recue_ajoute_met_a_jour_et_retire() {
        let mut b = Base::default();
        let a = b.ajouter("https://a.example/feed", "A", "", "").unwrap();
        let _ = b.ajouter("https://vieux.example/feed", "V", "", "").unwrap();
        b.abonnements.iter_mut().find(|x| x.id == a).unwrap().releve = 99;
        let recus = vec![abo("https://a.example/feed", "Mon A", "Tech"), abo("https://neuf.example/feed", "N", "")];
        assert!(b.appliquer_les_abonnements(&recus));
        assert_eq!(b.abonnements.len(), 2);
        assert!(b.abonnements.iter().all(|x| !x.url.contains("vieux")));
        let a = b.abonnement(&a).unwrap();
        assert_eq!((a.nom.as_str(), a.dossier.as_str(), a.releve), ("Mon A", "Tech", 99), "les relevés restent");
        assert!(!b.appliquer_les_abonnements(&recus), "rien à changer la deuxième fois");
    }

    #[test]
    fn retirer_un_abonnement_retire_aussi_ses_articles() {
        let mut b = Base::default();
        let id = b.ajouter("https://vieux.example/feed", "V", "", "").unwrap();
        b.articles.push(crate::win32::rss_base::Article { id: "1".into(), flux: id, ..Default::default() });
        b.ajouter("https://a.example/feed", "A", "", "").unwrap();
        b.appliquer_les_abonnements(&[abo("https://a.example/feed", "A", "")]);
        assert!(b.articles.is_empty());
    }

    #[test]
    fn la_boite_aux_lettres_rend_le_texte_une_seule_fois() {
        deposer_l_entrant("x");
        assert_eq!(entrant_en_attente().as_deref(), Some("x"));
        assert_eq!(prendre_l_entrant().as_deref(), Some("x"));
        assert_eq!(prendre_l_entrant(), None);
    }
}
