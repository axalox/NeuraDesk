//! LES ARTICLES RÉCENTS DE « FLUX RSS » POUR LA PAGE WEB (famille `rssflux` de `fichiers_sync`, même compte personnel que les
//! notes). Le téléphone ne peut pas lire les flux lui-même (CORS) : c'est le PC qui les publie. Logique pure + une boîte aux
//! lettres + une lecture du disque mise en cache.
//!
//! * Un objet PAR abonnement (`f-<identifiant>` : titre, dossier, au plus 30 articles récents avec un texte brut de 1 500
//!   signes) et UN objet `etat` (identifiants des articles lus et favoris). 600 articles au plus en tout.
//! * ⛔ Ce qui sort est du texte brut : jamais de HTML ni de script (la page web ne l'afficherait de toute façon que par
//!   `textContent`). Les articles des abonnements suspendus ne sortent pas.
//! * Les textes sont DÉTERMINISTES (triés, sans champ volatil) : sans changement réel, la synchro n'envoie rien.
//! * Le téléphone ne modifie que `etat` ; ce qu'il écrit arrive ici dans la boîte (`deposer_l_etat`) et le fil de l'interface
//!   l'applique à la base (`Base::appliquer_l_etat`), qui lui appartient. Les objets d'abonnement venus d'ailleurs sont ignorés.
//! * ⛔ Rien venu du serveur n'est cru : l'état n'agit que sur les articles qu'on publie, jamais sur le reste de la base.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::SystemTime;

use serde_json::{json, Value};

use crate::win32::rss_base::{Article, Base};
use crate::win32::rss_flux;

pub const REFERENCE_ETAT: &str = "etat";
pub const ARTICLES_PAR_FLUX: usize = 30;
pub const ARTICLES_MAX: usize = 600;
pub const TEXTE_ARTICLE_MAX: usize = 1500;
/// Un objet d'abonnement ne dépasse pas cela (le serveur accepte 320 Ko, la synchro 256 Ko).
const FLUX_OCTETS_MAX: usize = 200_000;
/// Un état au-delà de cela est refusé en bloc.
const IDENTIFIANTS_MAX: usize = 2000;

pub fn reference_de_flux(id: &str) -> String {
    format!("f-{id}")
}

fn est_un_identifiant(t: &str) -> bool {
    t.len() == 16 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn reference_valide(reference: &str) -> bool {
    reference == REFERENCE_ETAT || reference.strip_prefix("f-").is_some_and(est_un_identifiant)
}

fn couper(t: &str, max: usize) -> String {
    t.chars().take(max).collect()
}

fn lien_web(l: &str) -> &str {
    if l.starts_with("http://") || l.starts_with("https://") {
        l
    } else {
        ""
    }
}

/// Les articles publiés : ceux des abonnements actifs, 30 par abonnement et 600 en tout, les plus récents d'abord.
pub fn publies(base: &Base) -> Vec<&Article> {
    let actifs: BTreeSet<&str> = base.abonnements.iter().filter(|a| a.actif).map(|a| a.id.as_str()).collect();
    let mut tous: Vec<&Article> = base.articles.iter().filter(|a| actifs.contains(a.flux.as_str())).collect();
    tous.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    let mut par_flux: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sortie = Vec::new();
    for a in tous {
        let n = par_flux.entry(a.flux.as_str()).or_insert(0);
        if *n >= ARTICLES_PAR_FLUX {
            continue;
        }
        *n += 1;
        sortie.push(a);
        if sortie.len() >= ARTICLES_MAX {
            break;
        }
    }
    sortie
}

fn texte_de_l_article(a: &Article) -> Value {
    let corps = if a.contenu.is_empty() { &a.resume } else { &a.contenu };
    json!({
        "id": a.id, "titre": couper(&a.titre, 300), "date": a.date, "auteur": couper(&a.auteur, 120),
        "lien": lien_web(&a.lien), "image": lien_web(&a.image),
        "texte": couper(&rss_flux::texte_brut(&corps.chars().take(20_000).collect::<String>()), TEXTE_ARTICLE_MAX),
    })
}

/// Les textes à publier : `(référence, texte)`, par abonnement puis l'état. Vide s'il n'y a aucun article à publier.
pub fn textes_a_publier(base: &Base) -> Vec<(String, String)> {
    let choisis = publies(base);
    let mut sortie = Vec::new();
    for abo in base.abonnements.iter().filter(|a| a.actif) {
        let mut articles: Vec<Value> = Vec::new();
        let mut octets = 0;
        for a in choisis.iter().filter(|a| a.flux == abo.id) {
            let v = texte_de_l_article(a);
            octets += v.to_string().len();
            if octets > FLUX_OCTETS_MAX {
                break;
            }
            articles.push(v);
        }
        if articles.is_empty() {
            continue;
        }
        let titre = couper(abo.titre_affiche(), 300);
        let t = json!({ "version": 1, "id": abo.id, "titre": titre, "dossier": abo.dossier, "site": lien_web(&abo.site), "articles": articles });
        sortie.push((reference_de_flux(&abo.id), t.to_string()));
    }
    if sortie.is_empty() {
        return sortie;
    }
    sortie.sort();
    let ids = |f: fn(&Article) -> bool| -> Vec<&str> {
        let mut v: Vec<&str> = choisis.iter().filter(|a| f(a)).map(|a| a.id.as_str()).collect();
        v.sort_unstable();
        v
    };
    let etat = json!({ "version": 1, "lus": ids(|a| a.lu), "favoris": ids(|a| a.favori) });
    sortie.push((REFERENCE_ETAT.to_string(), etat.to_string()));
    sortie
}

/// Lus et favoris d'un texte d'état, ou `None` s'il est illisible ou démesuré.
pub fn etat_de_synchro(texte: &str) -> Option<(BTreeSet<String>, BTreeSet<String>)> {
    let v: Value = serde_json::from_str(texte.trim_start_matches('\u{feff}')).ok()?;
    let liste = |k: &str| -> Option<BTreeSet<String>> {
        let l = v.get(k)?.as_array()?;
        if l.len() > IDENTIFIANTS_MAX {
            return None;
        }
        l.iter().map(|x| x.as_str().filter(|s| est_un_identifiant(s)).map(str::to_string)).collect()
    };
    Some((liste("lus")?, liste("favoris")?))
}

/// Un texte reçu est-il acceptable pour cette référence ? (Les objets d'abonnement d'un autre PC ne sont jamais appliqués ici ;
/// on exige seulement qu'ils soient bien formés.)
pub fn texte_valide(reference: &str, texte: &str) -> bool {
    if reference == REFERENCE_ETAT {
        return etat_de_synchro(texte).is_some();
    }
    serde_json::from_str::<Value>(texte.trim_start_matches('\u{feff}')).is_ok_and(|v| v.get("articles").is_some_and(Value::is_array))
}

impl Base {
    /// Aligne « lu » et « favori » des articles PUBLIÉS sur cet état. `true` si quelque chose a changé. Les autres articles ne
    /// bougent pas : l'état ne parle que de ce qu'on a publié.
    pub fn appliquer_l_etat(&mut self, lus: &BTreeSet<String>, favoris: &BTreeSet<String>) -> bool {
        let ids: BTreeSet<String> = publies(self).iter().map(|a| a.id.clone()).collect();
        let mut change = false;
        for a in self.articles.iter_mut().filter(|a| ids.contains(&a.id)) {
            let (lu, favori) = (lus.contains(&a.id), favoris.contains(&a.id));
            if (a.lu, a.favori) != (lu, favori) {
                a.lu = lu;
                a.favori = favori;
                change = true;
            }
        }
        change
    }
}

// ───────────────────────────── le disque (mis en cache) ─────────────────────────────

type Signature = (SystemTime, u64);
static CACHE: Mutex<Option<(Signature, Vec<(String, String)>)>> = Mutex::new(None);

/// Ce que la base DU DISQUE publierait, avec sa date de modification (ms). `None` si le fichier manque ou est illisible : la
/// synchro saute alors sa passe (un fichier illisible ne doit pas passer pour « tout supprimé »). Relu seulement quand le
/// fichier a changé.
pub fn lire_du_disque() -> Option<(Vec<(String, String)>, i64)> {
    let chemin = crate::win32::rss_synchro::chemin()?;
    let meta = match std::fs::metadata(&chemin) {
        Ok(m) => m,
        // Pas encore de base (applet jamais utilisée) : rien à publier, ce n'est pas une erreur.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some((Vec::new(), 0)),
        Err(_) => return None,
    };
    let modifie = meta.modified().ok()?;
    let ms = modifie.duration_since(std::time::UNIX_EPOCH).ok().map_or(0, |d| d.as_millis() as i64);
    let signature = (modifie, meta.len());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, liste)) = cache.as_ref() {
        if *s == signature {
            return Some((liste.clone(), ms));
        }
    }
    let brut = std::fs::read_to_string(&chemin).ok()?;
    let v: Value = serde_json::from_str(brut.trim_start_matches('\u{feff}')).ok()?;
    let base = Base::depuis_json(v.get("abonnements").unwrap_or(&Value::Null), v.get("articles").unwrap_or(&Value::Null));
    let liste = textes_a_publier(&base);
    *cache = Some((signature, liste.clone()));
    Some((liste, ms))
}

// ───────────────────────────── la boîte aux lettres ─────────────────────────────

static ENTRANT: Mutex<Option<String>> = Mutex::new(None);

fn verrou() -> std::sync::MutexGuard<'static, Option<String>> {
    ENTRANT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn deposer_l_etat(texte: &str) {
    *verrou() = Some(texte.to_string());
}

/// Sans le retirer : la synchro le compte comme « l'état d'ici » tant qu'il n'est pas appliqué.
pub fn etat_en_attente() -> Option<String> {
    verrou().clone()
}

pub fn prendre_l_etat() -> Option<String> {
    verrou().take()
}

/// Les tests qui touchent la boîte aux lettres (une seule, pour tout le processus) s'y mettent à la queue.
#[cfg(test)]
pub static BOITE_DE_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::rss_base::id_de_l_article;

    fn base_de_test(n_articles: usize) -> (Base, String) {
        let mut b = Base::default();
        let flux = b.ajouter("https://a.example/feed", "Mon flux", "https://a.example", "Tech").unwrap();
        for i in 0..n_articles {
            let guid = format!("g{i}");
            b.articles.push(Article {
                id: id_de_l_article(&flux, &guid),
                flux: flux.clone(),
                guid,
                titre: format!("Titre {i}"),
                lien: "https://a.example/x".into(),
                contenu: format!("<p>Texte <b>{i}</b></p><script>mal()</script>"),
                date: 1000 + i as i64,
                ..Default::default()
            });
        }
        (b, flux)
    }

    #[test]
    fn au_plus_trente_articles_par_abonnement_les_plus_recents() {
        let (b, _) = base_de_test(45);
        let p = publies(&b);
        assert_eq!(p.len(), ARTICLES_PAR_FLUX);
        assert_eq!(p[0].titre, "Titre 44");
        assert_eq!(p[29].titre, "Titre 15");
    }

    #[test]
    fn six_cents_articles_au_plus_et_aucun_pour_un_abonnement_suspendu() {
        let mut b = Base::default();
        for k in 0..30 {
            let flux = b.ajouter(&format!("https://h{k}.example/f"), "F", "", "").unwrap();
            for i in 0..30 {
                let guid = format!("g{i}");
                b.articles.push(Article { id: id_de_l_article(&flux, &guid), flux: flux.clone(), guid, date: i, ..Default::default() });
            }
        }
        assert_eq!(publies(&b).len(), ARTICLES_MAX);
        let id = b.abonnements[0].id.clone();
        b.abonnements[0].actif = false;
        assert!(publies(&b).iter().all(|a| a.flux != id));
    }

    #[test]
    fn le_texte_publie_est_brut_sans_html_ni_script() {
        let (b, _) = base_de_test(2);
        let t = textes_a_publier(&b);
        let flux = &t[0].1;
        assert!(!flux.contains("<p>") && !flux.contains("mal()") && flux.contains("Texte 1"), "{flux}");
    }

    #[test]
    fn les_liens_non_http_ne_sortent_pas() {
        let (mut b, _) = base_de_test(1);
        b.articles[0].lien = "javascript:alert(1)".into();
        b.articles[0].image = "file:///c:/secret.png".into();
        let v: Value = serde_json::from_str(&textes_a_publier(&b)[0].1).unwrap();
        assert_eq!(v["articles"][0]["lien"], "");
        assert_eq!(v["articles"][0]["image"], "");
    }

    #[test]
    fn un_texte_trop_long_est_coupe() {
        let (mut b, _) = base_de_test(1);
        b.articles[0].contenu = "é".repeat(50_000);
        let v: Value = serde_json::from_str(&textes_a_publier(&b)[0].1).unwrap();
        assert_eq!(v["articles"][0]["texte"].as_str().unwrap().chars().count(), TEXTE_ARTICLE_MAX);
    }

    #[test]
    fn le_texte_ne_depend_pas_de_l_ordre_ni_des_champs_volatils() {
        let (mut a, _) = base_de_test(5);
        let (mut b, _) = base_de_test(5);
        b.articles.reverse();
        b.abonnements[0].erreur = "timeout".into();
        b.abonnements[0].releve = 99;
        b.articles[0].vu = 5;
        a.articles[0].vu = 7;
        assert_eq!(textes_a_publier(&a), textes_a_publier(&b));
    }

    #[test]
    fn lu_et_favori_ne_changent_que_l_objet_d_etat() {
        let (mut b, _) = base_de_test(3);
        let avant = textes_a_publier(&b);
        b.articles[1].lu = true;
        b.articles[2].favori = true;
        let apres = textes_a_publier(&b);
        assert_eq!(avant[0], apres[0], "l'objet de l'abonnement ne bouge pas");
        assert_ne!(avant.last(), apres.last());
        let (lus, favoris) = etat_de_synchro(&apres.last().unwrap().1).unwrap();
        assert_eq!((lus.len(), favoris.len()), (1, 1));
    }

    #[test]
    fn rien_a_publier_sans_article() {
        let (b, _) = base_de_test(0);
        assert!(textes_a_publier(&b).is_empty());
    }

    #[test]
    fn l_etat_recu_n_agit_que_sur_les_articles_publies() {
        let (mut b, _) = base_de_test(40);
        let publie = publies(&b)[0].id.clone();
        let hors = b.articles.iter().find(|a| a.titre == "Titre 0").unwrap().id.clone();
        b.article_mut(&hors).unwrap().lu = true; // hors des 30 publiés
        b.article_mut(&publie).unwrap().favori = true;
        let lus: BTreeSet<String> = [publie.clone()].into();
        assert!(b.appliquer_l_etat(&lus, &BTreeSet::new()));
        let a = b.article(&publie).unwrap();
        assert!(a.lu && !a.favori, "l'état du téléphone l'emporte sur les articles publiés");
        assert!(b.article(&hors).unwrap().lu, "un article non publié ne bouge pas");
        assert!(!b.appliquer_l_etat(&lus, &BTreeSet::new()), "rien à changer la deuxième fois");
    }

    #[test]
    fn un_etat_mal_forme_ou_demesure_est_refuse() {
        assert!(etat_de_synchro("pas du json").is_none());
        assert!(etat_de_synchro(r#"{"lus":["zz"],"favoris":[]}"#).is_none(), "identifiant invalide");
        assert!(etat_de_synchro(r#"{"lus":[]}"#).is_none());
        let trop: Vec<String> = (0..=IDENTIFIANTS_MAX).map(|i| format!("{i:016x}")).collect();
        assert!(etat_de_synchro(&json!({ "lus": trop, "favoris": [] }).to_string()).is_none());
        assert!(etat_de_synchro(r#"{"lus":["0123456789abcdef"],"favoris":[]}"#).is_some());
    }

    #[test]
    fn les_references_valides() {
        assert!(reference_valide("etat") && reference_valide("f-0123456789abcdef"));
        for r in ["", "f-", "f-XYZ", "f-0123456789abcde", "../etat", "etat/x", "F-0123456789abcdef"] {
            assert!(!reference_valide(r), "{r}");
        }
    }

    #[test]
    fn la_boite_aux_lettres_rend_l_etat_une_seule_fois() {
        let _tour = BOITE_DE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        prendre_l_etat();
        deposer_l_etat("{}");
        assert_eq!(etat_en_attente().as_deref(), Some("{}"));
        assert_eq!(prendre_l_etat().as_deref(), Some("{}"));
        assert_eq!(prendre_l_etat(), None);
    }
}
