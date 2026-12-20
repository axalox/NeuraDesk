//! LA BASE DE L'APPLET « FLUX RSS » : les abonnements, les articles et leur état (lu, favori, étiquettes), la fusion d'un flux
//! relevé, le langage de requêtes et la sérialisation. Que de la logique pure — pas de réseau, pas de disque (voir
//! `win32::rss_reseau` et `win32::cef_rss`).
//!
//! ⚠️ **L'IDENTITÉ D'UN ARTICLE EST `hash(flux, guid)`** : relever deux fois le même flux ne crée jamais de doublon et ne perd
//! jamais l'état « lu » / « favori ».

use serde_json::{json, Map, Value};

use crate::win32::rss_flux::{self, ArticleBrut, FluxBrut};

/// Au plus ce nombre d'articles gardés par abonnement (les plus anciens non favoris partent d'abord).
pub const ARTICLES_MAX_PAR_FLUX: usize = 300;
/// Un contenu au-delà de ce nombre d'octets est coupé : la base reste de taille raisonnable.
const CONTENU_MAX: usize = 200_000;
const ETIQUETTES_MAX: usize = 12;
const TEXTE_MAX: usize = 300;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Abonnement {
    pub id: String,
    pub url: String,
    /// Le titre donné par le flux.
    pub titre: String,
    /// Le nom choisi par l'utilisateur ; vide : on montre `titre`.
    pub nom: String,
    pub site: String,
    pub dossier: String,
    pub actif: bool,
    /// La dernière erreur de relevé (vide si tout va bien).
    pub erreur: String,
    /// Le dernier relevé réussi (secondes), 0 si jamais.
    pub releve: i64,
}

impl Abonnement {
    pub fn titre_affiche(&self) -> &str {
        [self.nom.as_str(), self.titre.as_str(), self.url.as_str()].into_iter().find(|t| !t.is_empty()).unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Article {
    pub id: String,
    pub flux: String,
    pub guid: String,
    pub titre: String,
    pub lien: String,
    pub resume: String,
    pub contenu: String,
    pub date: i64,
    pub auteur: String,
    pub image: String,
    /// La pièce jointe audio ou vidéo (podcast), ou vide.
    pub media: String,
    /// Le dernier résumé par l'IA locale (gardé pour ne pas recalculer), ou vide.
    pub synthese: String,
    pub lu: bool,
    pub favori: bool,
    pub etiquettes: Vec<String>,
    /// Quand cet article a été vu pour la première fois (« nouveautés depuis la dernière fois »).
    pub vu: i64,
    /// Le texte à chercher, en minuscules (titre, auteur, texte) — recalculé, jamais écrit.
    pub index: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Base {
    pub abonnements: Vec<Abonnement>,
    pub articles: Vec<Article>,
}

fn fnv(texte: &str) -> u64 {
    texte.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, o| (h ^ u64::from(o)).wrapping_mul(0x0100_0000_01b3))
}

/// L'identité d'une adresse de flux : insensible à la casse du schéma/de l'hôte et au `/` final.
pub fn id_de_l_abonnement(url: &str) -> String {
    format!("{:016x}", fnv(url.trim().trim_end_matches('/').to_ascii_lowercase().as_str()))
}

pub fn id_de_l_article(flux: &str, guid: &str) -> String {
    format!("{:016x}", fnv(&format!("{flux}\u{1}{guid}")))
}

fn couper(texte: &str, max: usize) -> String {
    if texte.len() <= max {
        return texte.to_string();
    }
    let mut fin = max;
    while !texte.is_char_boundary(fin) {
        fin -= 1;
    }
    texte[..fin].to_string()
}

fn indexer(a: &Article) -> String {
    let corps = if a.contenu.is_empty() { &a.resume } else { &a.contenu };
    format!("{} {} {}", a.titre, a.auteur, rss_flux::texte_brut(&couper(corps, 60_000))).to_lowercase()
}

impl Base {
    /// Ajoute un abonnement ; `Err` s'il existe déjà (même adresse).
    pub fn ajouter(&mut self, url: &str, titre: &str, site: &str, dossier: &str) -> Result<String, String> {
        let id = id_de_l_abonnement(url);
        if self.abonnements.iter().any(|a| a.id == id) {
            return Err("Vous êtes déjà abonné à ce flux.".into());
        }
        self.abonnements.push(Abonnement {
            id: id.clone(),
            url: url.trim().to_string(),
            titre: couper(titre, TEXTE_MAX),
            site: couper(site, 500),
            dossier: couper(dossier.trim(), 80),
            actif: true,
            ..Default::default()
        });
        Ok(id)
    }

    pub fn abonnement(&self, id: &str) -> Option<&Abonnement> {
        self.abonnements.iter().find(|a| a.id == id)
    }

    fn abonnement_mut(&mut self, id: &str) -> Option<&mut Abonnement> {
        self.abonnements.iter_mut().find(|a| a.id == id)
    }

    /// Désabonne ET efface les articles (pour garder l'historique : `activer(id, false)`).
    pub fn supprimer_l_abonnement(&mut self, id: &str) {
        self.abonnements.retain(|a| a.id != id);
        self.articles.retain(|a| a.flux != id);
    }

    pub fn renommer(&mut self, id: &str, nom: &str) {
        if let Some(a) = self.abonnement_mut(id) {
            a.nom = couper(nom.trim(), TEXTE_MAX);
        }
    }

    pub fn deplacer(&mut self, id: &str, dossier: &str) {
        if let Some(a) = self.abonnement_mut(id) {
            a.dossier = couper(dossier.trim(), 80);
        }
    }

    pub fn activer(&mut self, id: &str, actif: bool) {
        if let Some(a) = self.abonnement_mut(id) {
            a.actif = actif;
        }
    }

    pub fn noter_l_erreur(&mut self, id: &str, erreur: &str) {
        if let Some(a) = self.abonnement_mut(id) {
            a.erreur = couper(erreur, 200);
        }
    }

    /// Renomme un dossier (ou le supprime si `nouveau` est vide : ses flux passent à la racine).
    pub fn renommer_le_dossier(&mut self, ancien: &str, nouveau: &str) {
        let nouveau = couper(nouveau.trim(), 80);
        for a in self.abonnements.iter_mut().filter(|a| a.dossier == ancien) {
            a.dossier = nouveau.clone();
        }
    }

    /// Les dossiers, triés, sans doublon ni vide.
    pub fn dossiers(&self) -> Vec<String> {
        let mut d: Vec<String> = self.abonnements.iter().map(|a| a.dossier.clone()).filter(|d| !d.is_empty()).collect();
        d.sort_by_key(|x| x.to_lowercase());
        d.dedup();
        d
    }

    /// Fusionne un relevé : les articles inconnus sont ajoutés (non lus), ceux qu'on a déjà gardent leur état.
    /// Rend les articles NOUVEAUX (identité, titre), du plus récent au plus ancien.
    pub fn fusionner(&mut self, id: &str, flux: &FluxBrut, maintenant: i64) -> Vec<(String, String)> {
        let Some(abonnement) = self.abonnement_mut(id) else { return Vec::new() };
        if abonnement.titre.is_empty() || abonnement.titre != flux.titre && !flux.titre.is_empty() {
            abonnement.titre = couper(&flux.titre, TEXTE_MAX);
        }
        if abonnement.site.is_empty() {
            abonnement.site = couper(&flux.site, 500);
        }
        abonnement.erreur.clear();
        abonnement.releve = maintenant;
        let mut nouveaux = Vec::new();
        for brut in &flux.articles {
            let guid = if brut.guid.is_empty() { brut.lien.clone() } else { brut.guid.clone() };
            if guid.is_empty() && brut.titre.is_empty() {
                continue;
            }
            let guid = if guid.is_empty() { brut.titre.clone() } else { guid };
            let article_id = id_de_l_article(id, &guid);
            if self.articles.iter().any(|a| a.id == article_id) {
                continue;
            }
            let mut article = article_depuis(id, &guid, brut, maintenant);
            article.index = indexer(&article);
            nouveaux.push((article.date, article_id, article.titre.clone()));
            self.articles.push(article);
        }
        self.elaguer(id);
        nouveaux.sort_by_key(|n| std::cmp::Reverse(n.0));
        nouveaux.into_iter().map(|(_, i, t)| (i, t)).filter(|(i, _)| self.articles.iter().any(|a| a.id == *i)).collect()
    }

    /// Ne garde que `ARTICLES_MAX_PAR_FLUX` articles de cet abonnement : les favoris restent, puis les plus récents.
    fn elaguer(&mut self, flux: &str) {
        let total = self.articles.iter().filter(|a| a.flux == flux).count();
        if total <= ARTICLES_MAX_PAR_FLUX {
            return;
        }
        let mut ordre: Vec<(bool, i64, String)> = self.articles.iter().filter(|a| a.flux == flux).map(|a| (a.favori, a.date, a.id.clone())).collect();
        ordre.sort_by_key(|(favori, date, _)| (std::cmp::Reverse(*favori), std::cmp::Reverse(*date)));
        let gardes: std::collections::HashSet<String> = ordre.into_iter().take(ARTICLES_MAX_PAR_FLUX).map(|(_, _, i)| i).collect();
        self.articles.retain(|a| a.flux != flux || gardes.contains(&a.id));
    }

    pub fn article(&self, id: &str) -> Option<&Article> {
        self.articles.iter().find(|a| a.id == id)
    }

    pub fn article_mut(&mut self, id: &str) -> Option<&mut Article> {
        self.articles.iter_mut().find(|a| a.id == id)
    }

    pub fn marquer_lu(&mut self, id: &str, lu: bool) {
        if let Some(a) = self.article_mut(id) {
            a.lu = lu;
        }
    }

    pub fn basculer_favori(&mut self, id: &str) {
        if let Some(a) = self.article_mut(id) {
            a.favori = !a.favori;
        }
    }

    /// Ajoute (`pose`) ou retire une étiquette ; elle est nettoyée (espaces, minuscules, sans `:` ni espace interne).
    pub fn etiqueter(&mut self, id: &str, etiquette: &str, pose: bool) {
        let e = nettoyer_l_etiquette(etiquette);
        if e.is_empty() {
            return;
        }
        if let Some(a) = self.article_mut(id) {
            a.etiquettes.retain(|x| *x != e);
            if pose && a.etiquettes.len() < ETIQUETTES_MAX {
                a.etiquettes.push(e);
                a.etiquettes.sort();
            }
        }
    }

    /// Marque lus tous les articles que ce filtre montre (hors son critère « non lus »). Rend leur nombre.
    pub fn tout_marquer_lu(&mut self, filtre: &Filtre, maintenant: i64) -> usize {
        let ids: Vec<String> = self.filtrer(filtre, maintenant).iter().map(|a| a.id.clone()).collect();
        let mut n = 0;
        for id in ids {
            if let Some(a) = self.article_mut(&id) {
                if !a.lu {
                    a.lu = true;
                    n += 1;
                }
            }
        }
        n
    }

    /// Les articles d'un filtre, du plus récent au plus ancien (ou l'inverse).
    pub fn filtrer(&self, filtre: &Filtre, maintenant: i64) -> Vec<&Article> {
        let dossier_de = |flux: &str| self.abonnement(flux).map(|a| a.dossier.as_str()).unwrap_or("");
        let mut liste: Vec<&Article> = self
            .articles
            .iter()
            .filter(|a| {
                let Some(abo) = self.abonnement(&a.flux) else { return false };
                let portee = match &filtre.portee {
                    Portee::Tout => true,
                    Portee::Flux(id) => a.flux == *id,
                    Portee::Dossier(d) => dossier_de(&a.flux) == d,
                };
                portee && (!filtre.non_lus || !a.lu) && (!filtre.favoris || a.favori) && filtre.requete.accepte(a, abo, maintenant)
            })
            .collect();
        liste.sort_by(|x, y| if filtre.croissant { x.date.cmp(&y.date) } else { y.date.cmp(&x.date) }.then_with(|| x.id.cmp(&y.id)));
        liste
    }

    pub fn non_lus_du_flux(&self, flux: &str) -> usize {
        self.articles.iter().filter(|a| a.flux == flux && !a.lu).count()
    }

    /// Le nombre d'articles non lus des abonnements ACTIFS.
    pub fn non_lus(&self) -> usize {
        self.articles.iter().filter(|a| !a.lu && self.abonnement(&a.flux).is_some_and(|f| f.actif)).count()
    }

    pub fn favoris(&self) -> usize {
        self.articles.iter().filter(|a| a.favori).count()
    }

    /// Les étiquettes utilisées, triées, sans doublon.
    pub fn etiquettes(&self) -> Vec<String> {
        let mut e: Vec<String> = self.articles.iter().flat_map(|a| a.etiquettes.iter().cloned()).collect();
        e.sort();
        e.dedup();
        e
    }

    // ─────────────── sérialisation ───────────────

    pub fn abonnements_en_json(&self) -> Value {
        Value::Array(
            self.abonnements
                .iter()
                .map(|a| {
                    json!({ "id": a.id, "url": a.url, "titre": a.titre, "nom": a.nom, "site": a.site, "dossier": a.dossier,
                    "actif": a.actif, "erreur": a.erreur, "releve": a.releve })
                })
                .collect(),
        )
    }

    pub fn articles_en_json(&self) -> Value {
        Value::Array(
            self.articles
                .iter()
                .map(|a| {
                    json!({ "id": a.id, "flux": a.flux, "guid": a.guid, "titre": a.titre, "lien": a.lien, "resume": a.resume, "contenu": a.contenu,
                    "date": a.date, "auteur": a.auteur, "image": a.image, "media": a.media, "synthese": a.synthese, "lu": a.lu, "favori": a.favori, "etiquettes": a.etiquettes, "vu": a.vu })
                })
                .collect(),
        )
    }

    /// Relit une base. Tout est assaini : une valeur de mauvais type, trop longue ou orpheline est écartée, jamais crue.
    pub fn depuis_json(abonnements: &Value, articles: &Value) -> Base {
        let texte = |o: &Map<String, Value>, k: &str, max: usize| couper(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
        let entier = |o: &Map<String, Value>, k: &str| o.get(k).and_then(Value::as_i64).unwrap_or(0);
        let booleen = |o: &Map<String, Value>, k: &str, defaut: bool| o.get(k).and_then(Value::as_bool).unwrap_or(defaut);
        let mut base = Base::default();
        for v in abonnements.as_array().into_iter().flatten().filter_map(Value::as_object) {
            let url = texte(v, "url", 2000);
            if url.is_empty() {
                continue;
            }
            let id = id_de_l_abonnement(&url);
            if base.abonnements.iter().any(|a| a.id == id) {
                continue;
            }
            base.abonnements.push(Abonnement {
                id,
                url,
                titre: texte(v, "titre", TEXTE_MAX),
                nom: texte(v, "nom", TEXTE_MAX),
                site: texte(v, "site", 500),
                dossier: texte(v, "dossier", 80),
                actif: booleen(v, "actif", true),
                erreur: texte(v, "erreur", 200),
                releve: entier(v, "releve"),
            });
        }
        for v in articles.as_array().into_iter().flatten().filter_map(Value::as_object) {
            let flux = texte(v, "flux", 40);
            let guid = texte(v, "guid", 2000);
            if base.abonnement(&flux).is_none() || guid.is_empty() {
                continue;
            }
            let id = id_de_l_article(&flux, &guid);
            if base.articles.iter().any(|a| a.id == id) {
                continue;
            }
            let mut a = Article {
                id,
                flux,
                guid,
                titre: texte(v, "titre", TEXTE_MAX * 2),
                lien: texte(v, "lien", 2000),
                resume: texte(v, "resume", CONTENU_MAX),
                contenu: texte(v, "contenu", CONTENU_MAX),
                date: entier(v, "date"),
                auteur: texte(v, "auteur", TEXTE_MAX),
                image: texte(v, "image", 2000),
                media: texte(v, "media", 2000),
                synthese: texte(v, "synthese", 4000),
                lu: booleen(v, "lu", false),
                favori: booleen(v, "favori", false),
                etiquettes: v
                    .get("etiquettes")
                    .and_then(Value::as_array)
                    .map(|l| l.iter().filter_map(Value::as_str).map(nettoyer_l_etiquette).filter(|e| !e.is_empty()).take(ETIQUETTES_MAX).collect())
                    .unwrap_or_default(),
                vu: entier(v, "vu"),
                index: String::new(),
            };
            a.index = indexer(&a);
            base.articles.push(a);
        }
        base
    }
}

fn article_depuis(flux: &str, guid: &str, brut: &ArticleBrut, maintenant: i64) -> Article {
    Article {
        id: id_de_l_article(flux, guid),
        flux: flux.to_string(),
        guid: couper(guid, 2000),
        titre: couper(&rss_flux::decoder_entites(&brut.titre), TEXTE_MAX * 2),
        lien: couper(&brut.lien, 2000),
        resume: couper(&brut.resume, CONTENU_MAX),
        contenu: couper(&brut.contenu, CONTENU_MAX),
        date: if brut.date > 0 { brut.date } else { maintenant },
        auteur: couper(&brut.auteur, TEXTE_MAX),
        image: couper(&brut.image, 2000),
        media: couper(&brut.media, 2000),
        synthese: String::new(),
        lu: false,
        favori: false,
        etiquettes: Vec::new(),
        vu: maintenant,
        index: String::new(),
    }
}

pub fn nettoyer_l_etiquette(e: &str) -> String {
    e.trim().to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != ':' && *c != '"').take(30).collect()
}

// ───────────────────────────── filtres et requêtes ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Portee {
    #[default]
    Tout,
    Flux(String),
    Dossier(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filtre {
    pub portee: Portee,
    pub non_lus: bool,
    pub favoris: bool,
    pub requete: Requete,
    pub croissant: bool,
}

/// Une condition de la requête ; `negatif` : le « - » devant.
#[derive(Debug, Clone, PartialEq)]
enum Condition {
    Mot(String),
    Etat(Etat),
    Flux(String),
    Dossier(String),
    Etiquette(String),
    Auteur(String),
    /// Plus récent que ce nombre de secondes.
    Recent(i64),
    /// Plus ancien que ce nombre de secondes.
    Ancien(i64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Etat {
    NonLu,
    Lu,
    Favori,
}

/// Le LANGAGE DE REQUÊTES : des mots (tous requis, `"entre guillemets"` pour une expression), et des filtres
/// `is:unread|read|starred`, `feed:…`, `folder:…`, `tag:…`, `author:…`, `age:<7d` (plus récent que 7 jours), `age:>2w` (plus
/// ancien que 2 semaines) ; `-` devant un terme l'inverse. Les mots français `non-lu`, `lu`, `favori`, `flux`, `dossier`,
/// `etiquette`, `auteur` sont acceptés aussi.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Requete {
    conditions: Vec<(bool, Condition)>,
}

fn decouper_les_termes(texte: &str) -> Vec<String> {
    let (mut termes, mut courant, mut guillemets) = (Vec::new(), String::new(), false);
    for c in texte.chars() {
        match c {
            '"' => guillemets = !guillemets,
            c if c.is_whitespace() && !guillemets => {
                if !courant.is_empty() {
                    termes.push(std::mem::take(&mut courant));
                }
            }
            c => courant.push(c),
        }
    }
    if !courant.is_empty() {
        termes.push(courant);
    }
    termes
}

/// `7d`, `12h`, `2w`, `1m` (mois de 30 jours), `3` (jours) → secondes.
fn duree(texte: &str) -> Option<i64> {
    let t = texte.trim();
    let (nombre, unite) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: i64 = nombre.parse().ok()?;
    let seconde = match unite {
        "" | "d" | "j" => 86_400,
        "h" => 3_600,
        "w" | "s" => 7 * 86_400,
        "m" => 30 * 86_400,
        "y" | "a" => 365 * 86_400,
        _ => return None,
    };
    Some(n.checked_mul(seconde)?)
}

impl Requete {
    pub fn analyser(texte: &str) -> Requete {
        let mut conditions = Vec::new();
        for terme in decouper_les_termes(texte) {
            let (negatif, terme) = terme.strip_prefix('-').filter(|r| !r.is_empty()).map_or((false, terme.as_str()), |r| (true, r));
            let minuscule = terme.to_lowercase();
            let condition = match minuscule.split_once(':') {
                Some((cle, valeur)) if !valeur.is_empty() => match cle {
                    "is" | "est" => match valeur {
                        "unread" | "non-lu" | "nonlu" => Some(Condition::Etat(Etat::NonLu)),
                        "read" | "lu" => Some(Condition::Etat(Etat::Lu)),
                        "starred" | "favori" | "fav" => Some(Condition::Etat(Etat::Favori)),
                        _ => None,
                    },
                    "feed" | "flux" => Some(Condition::Flux(valeur.to_string())),
                    "folder" | "dossier" => Some(Condition::Dossier(valeur.to_string())),
                    "tag" | "etiquette" | "étiquette" => Some(Condition::Etiquette(nettoyer_l_etiquette(valeur))),
                    "author" | "auteur" => Some(Condition::Auteur(valeur.to_string())),
                    "age" | "âge" => {
                        if let Some(d) = valeur.strip_prefix('<') {
                            duree(d).map(Condition::Recent)
                        } else {
                            valeur.strip_prefix('>').and_then(duree).map(Condition::Ancien)
                        }
                    }
                    _ => None,
                },
                _ => None,
            };
            let condition = condition.unwrap_or_else(|| Condition::Mot(minuscule.clone()));
            conditions.push((negatif, condition));
        }
        Requete { conditions }
    }

    pub fn est_vide(&self) -> bool {
        self.conditions.is_empty()
    }

    fn accepte(&self, a: &Article, abo: &Abonnement, maintenant: i64) -> bool {
        self.conditions.iter().all(|(negatif, c)| {
            let ok = match c {
                Condition::Mot(m) => a.index.contains(m.as_str()),
                Condition::Etat(Etat::NonLu) => !a.lu,
                Condition::Etat(Etat::Lu) => a.lu,
                Condition::Etat(Etat::Favori) => a.favori,
                Condition::Flux(f) => abo.titre_affiche().to_lowercase().contains(f.as_str()),
                Condition::Dossier(d) => abo.dossier.to_lowercase().contains(d.as_str()),
                Condition::Etiquette(e) => a.etiquettes.iter().any(|x| x == e),
                Condition::Auteur(u) => a.auteur.to_lowercase().contains(u.as_str()),
                Condition::Recent(s) => maintenant - a.date <= *s,
                Condition::Ancien(s) => maintenant - a.date > *s,
            };
            ok != *negatif
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brut(guid: &str, titre: &str, date: i64) -> ArticleBrut {
        ArticleBrut { guid: guid.into(), titre: titre.into(), lien: format!("https://s.fr/{guid}"), resume: format!("<p>texte de {titre}</p>"), date, ..Default::default() }
    }

    fn flux(titre: &str, articles: Vec<ArticleBrut>) -> FluxBrut {
        FluxBrut { titre: titre.into(), site: "https://s.fr".into(), articles }
    }

    fn base_de_test() -> (Base, String, String) {
        let mut b = Base::default();
        let a = b.ajouter("https://a.fr/rss", "", "", "Tech").unwrap();
        let c = b.ajouter("https://c.fr/rss", "", "", "").unwrap();
        b.fusionner(&a, &flux("Alpha", vec![brut("1", "Rust 2030", 1000), brut("2", "Café noir", 2000)]), 5000);
        b.fusionner(&c, &flux("Charlie", vec![brut("1", "Rust et café", 3000)]), 5000);
        (b, a, c)
    }

    #[test]
    fn un_releve_repete_ne_cree_pas_de_doublon_et_garde_l_etat() {
        let (mut b, a, _) = base_de_test();
        let id = b.articles.iter().find(|x| x.titre == "Rust 2030").unwrap().id.clone();
        b.marquer_lu(&id, true);
        b.basculer_favori(&id);
        let nouveaux = b.fusionner(&a, &flux("Alpha", vec![brut("1", "Rust 2030", 1000), brut("3", "Nouveau", 4000)]), 6000);
        assert_eq!(nouveaux.len(), 1);
        assert_eq!(nouveaux[0].1, "Nouveau");
        assert_eq!(b.articles.len(), 4);
        let garde = b.article(&id).unwrap();
        assert!(garde.lu && garde.favori);
    }

    #[test]
    fn le_meme_guid_dans_deux_flux_fait_deux_articles() {
        let (b, _, _) = base_de_test();
        assert_eq!(b.articles.iter().filter(|a| a.guid == "1").count(), 2);
    }

    #[test]
    fn une_date_inconnue_prend_l_heure_du_releve() {
        let mut b = Base::default();
        let id = b.ajouter("https://x.fr/f", "", "", "").unwrap();
        b.fusionner(&id, &flux("X", vec![brut("1", "Sans date", 0)]), 9999);
        assert_eq!(b.articles[0].date, 9999);
    }

    #[test]
    fn on_ne_s_abonne_pas_deux_fois() {
        let mut b = Base::default();
        b.ajouter("https://x.fr/f", "", "", "").unwrap();
        assert!(b.ajouter("HTTPS://X.FR/f/", "", "", "").is_err());
    }

    #[test]
    fn l_elagage_garde_les_favoris_puis_les_plus_recents() {
        let mut b = Base::default();
        let id = b.ajouter("https://x.fr/f", "", "", "").unwrap();
        let articles: Vec<ArticleBrut> = (0..ARTICLES_MAX_PAR_FLUX as i64 + 20).map(|i| brut(&i.to_string(), &format!("t{i}"), 100 + i)).collect();
        b.fusionner(&id, &flux("X", articles[..ARTICLES_MAX_PAR_FLUX].to_vec()), 1);
        let plus_ancien = b.articles.iter().min_by_key(|a| a.date).unwrap().id.clone();
        b.basculer_favori(&plus_ancien);
        b.fusionner(&id, &flux("X", articles), 2);
        assert_eq!(b.articles.len(), ARTICLES_MAX_PAR_FLUX);
        assert!(b.article(&plus_ancien).is_some(), "le favori le plus ancien reste");
    }

    #[test]
    fn la_requete_combine_mots_etats_et_filtres() {
        let (mut b, a, _) = base_de_test();
        let id = b.articles.iter().find(|x| x.titre == "Café noir").unwrap().id.clone();
        b.marquer_lu(&id, true);
        b.etiqueter(&id, "À Lire", true);
        let titres = |q: &str, b: &Base| {
            let f = Filtre { requete: Requete::analyser(q), ..Default::default() };
            b.filtrer(&f, 5000).iter().map(|x| x.titre.clone()).collect::<Vec<_>>()
        };
        assert_eq!(titres("café", &b), vec!["Rust et café", "Café noir"]);
        assert_eq!(titres("café is:unread", &b), vec!["Rust et café"]);
        assert_eq!(titres("café -is:unread", &b), vec!["Café noir"]);
        assert_eq!(titres("\"rust 2030\"", &b), vec!["Rust 2030"]);
        assert_eq!(titres("feed:charlie", &b), vec!["Rust et café"]);
        assert_eq!(titres("folder:tech", &b), vec!["Café noir", "Rust 2030"]);
        assert_eq!(titres("tag:àlire", &b), vec!["Café noir"]);
        assert_eq!(titres("age:<1h", &b).len(), 2);
        assert_eq!(titres("age:<2000", &b).len(), 3, "un nombre seul est en jours");
        assert_eq!(titres("rust age:>1h", &b), vec!["Rust 2030"], "seul le plus ancien a plus d'une heure");
        let _ = a;
    }

    #[test]
    fn les_filtres_de_portee_et_d_etat() {
        let (mut b, a, _) = base_de_test();
        let id = b.articles.iter().find(|x| x.titre == "Rust 2030").unwrap().id.clone();
        b.basculer_favori(&id);
        let n = |f: Filtre, b: &Base| b.filtrer(&f, 0).len();
        assert_eq!(n(Filtre { portee: Portee::Flux(a.clone()), ..Default::default() }, &b), 2);
        assert_eq!(n(Filtre { portee: Portee::Dossier("Tech".into()), ..Default::default() }, &b), 2);
        assert_eq!(n(Filtre { favoris: true, ..Default::default() }, &b), 1);
        b.marquer_lu(&id, true);
        assert_eq!(n(Filtre { non_lus: true, ..Default::default() }, &b), 2);
        assert_eq!(b.non_lus(), 2);
        let croissant = b.filtrer(&Filtre { croissant: true, ..Default::default() }, 0);
        assert_eq!(croissant[0].date, 1000);
    }

    #[test]
    fn tout_marquer_lu_respecte_la_portee() {
        let (mut b, a, _) = base_de_test();
        let n = b.tout_marquer_lu(&Filtre { portee: Portee::Flux(a.clone()), ..Default::default() }, 0);
        assert_eq!(n, 2);
        assert_eq!(b.non_lus_du_flux(&a), 0);
        assert_eq!(b.non_lus(), 1);
    }

    #[test]
    fn un_flux_desactive_ne_compte_pas_dans_les_non_lus_mais_garde_son_historique() {
        let (mut b, a, _) = base_de_test();
        b.activer(&a, false);
        assert_eq!(b.non_lus(), 1);
        assert_eq!(b.articles.len(), 3);
        b.supprimer_l_abonnement(&a);
        assert_eq!(b.articles.len(), 1);
    }

    #[test]
    fn les_dossiers_se_renomment_et_se_dissolvent() {
        let (mut b, a, _) = base_de_test();
        b.renommer_le_dossier("Tech", "Informatique");
        assert_eq!(b.dossiers(), vec!["Informatique".to_string()]);
        b.renommer_le_dossier("Informatique", "");
        assert!(b.dossiers().is_empty());
        b.renommer(&a, "  Mon Alpha ");
        assert_eq!(b.abonnement(&a).unwrap().titre_affiche(), "Mon Alpha");
    }

    #[test]
    fn la_serialisation_revient_identique_et_assainit() {
        let (mut b, _, _) = base_de_test();
        let id = b.articles[0].id.clone();
        b.etiqueter(&id, "Idée", true);
        b.basculer_favori(&id);
        let relue = Base::depuis_json(&b.abonnements_en_json(), &b.articles_en_json());
        assert_eq!(relue, b);
        // Un article orphelin, un guid vide et une mauvaise forme sont écartés.
        let abos = b.abonnements_en_json();
        let mauvais = json!([{"flux": "inconnu", "guid": "x"}, {"flux": b.abonnements[0].id, "guid": ""}, 42, "texte"]);
        assert!(Base::depuis_json(&abos, &mauvais).articles.is_empty());
        assert!(Base::depuis_json(&json!("pas une liste"), &json!(null)).abonnements.is_empty());
    }

    #[test]
    fn la_duree_comprend_les_unites() {
        assert_eq!(duree("7d"), Some(7 * 86_400));
        assert_eq!(duree("2w"), Some(14 * 86_400));
        assert_eq!(duree("12h"), Some(43_200));
        assert_eq!(duree("3"), Some(3 * 86_400));
        assert_eq!(duree("abc"), None);
    }

    #[test]
    fn les_nouveaux_sont_rendus_du_plus_recent_au_plus_ancien() {
        let mut b = Base::default();
        let id = b.ajouter("https://x.fr/f", "", "", "").unwrap();
        let n = b.fusionner(&id, &flux("X", vec![brut("1", "vieux", 10), brut("2", "récent", 30), brut("3", "milieu", 20)]), 99);
        assert_eq!(n.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), vec!["récent", "milieu", "vieux"]);
    }
}
