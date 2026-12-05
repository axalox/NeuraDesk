//! **LES CONFIGURATIONS DE REMAPPAGE, NOMMÉES ET CHARGÉES À LA DEMANDE** (lot 1, 2026-12-04).
//!
//! Une configuration = un fichier `%APPDATA%\NeuraDesk\touches\<nom>.toml` :
//!
//! ```toml
//! nom = "Jeu"
//!
//! [[regle]]
//! de = "VerrMaj"
//! vers = "Ctrl"
//!
//! [[regle]]          # facultatif : `dans` OU `sauf` (nom de l'exécutable)
//! de = "F13"
//! vers = "Ctrl+Maj+T"
//! dans = "code.exe"
//!
//! [[regle]]          # facultatif : `repetition = "aucune"` OU `rafale = <ms>` (10 à 1000)
//! de = "X2"
//! vers = "Entrée"
//! rafale = 40
//!
//! [[regle]]          # un TEXTE (kaomoji, caractères spéciaux) écrit à l'appui, sans touche
//! de = "F13"
//! texte = "(╯°□°)╯︵ ┻━┻"   # `vers` devient facultatif
//!
//! [[regle]]          # une SÉQUENCE avec temporisations (voir `remappage_sequence`)
//! de = "F13"
//! sequence = "Ctrl+C; attendre:200; A:80; Entrée"   # `A:80` = tenue 80 ms
//! boucle = true      # facultatif : recommence tant que le bouton est tenu
//!
//! [[regle]]          # facultatif : `maintenu` = ce qu'on envoie quand on GARDE le bouton
//! de = "X1"
//! vers = "A"         # à l'appui
//! maintenu = "B"     # puis, tenu : B (répétée, ou en rafale selon `rafale`)
//! ```
//!
//! La configuration ACTIVE est retenue dans `touches_active.txt`. Les fonctions qui touchent au
//! disque prennent le DOSSIER en argument (les tests utilisent un dossier temporaire) ; les
//! enveloppes `*_ici` visent le vrai dossier.
//!
//! ⛔ **L'ANALYSE EST TOLÉRANTE** : une règle mal formée est écartée et COMPTÉE, jamais fatale —
//! un fichier abîmé ne doit pas empêcher de charger les autres règles, ni de lire les autres
//! configurations. ⛔ **Le nom d'un fichier ne vient jamais d'un nom saisi tel quel** : `ficher`
//! réduit le nom à des caractères sûrs (pas de chemin, pas de `..`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::win32::remappage_sequence::{ecrire_sequence, lire_sequence};
use crate::win32::remappage_touches::{
    ecrire_combinaison, lire_combinaison, DoubleRole, Portee, Regle, Repetition, Touche, DOUBLE_DELAI_DEFAUT_MS,
};

/// Le fichier de la configuration active (dans le dossier de configuration, pas dans `touches\`).
const FICHIER_ACTIVE: &str = "touches_active.txt";
/// Garde-fou : une configuration qui dépasse ces bornes n'est pas une configuration à la main.
const REGLES_MAX: usize = 500;
const OCTETS_MAX: usize = 256 * 1024;
const NOM_MAX: usize = 40;

/// Une configuration lue : son nom, ses règles valides, et ce qu'on a écarté (avec la raison).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Configuration {
    pub nom: String,
    pub regles: Vec<Regle>,
    pub ecartees: Vec<String>,
}

/// Le nom réduit à un nom de fichier sûr : lettres, chiffres, `-` et `_` ; le reste devient `-`.
/// `None` si rien d'utilisable ne reste. PUR.
pub fn ficher(nom: &str) -> Option<String> {
    let sur: String = nom
        .trim()
        .chars()
        .take(NOM_MAX)
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '-' })
        .collect();
    let sur = sur.trim_matches('-').to_string();
    (!sur.is_empty()).then_some(sur)
}

/// Lit le texte d'une configuration. `defaut` sert de nom si le fichier n'en porte pas. PUR.
pub fn analyser(texte: &str, defaut: &str) -> Result<Configuration, String> {
    if texte.len() > OCTETS_MAX {
        return Err("le fichier est trop gros pour une configuration de touches".to_string());
    }
    let table: toml::Table = texte.parse().map_err(|e| format!("fichier illisible : {e}"))?;
    let nom = table.get("nom").and_then(|v| v.as_str()).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(defaut);
    let mut config = Configuration { nom: nom.chars().take(NOM_MAX).collect(), ..Default::default() };
    let lignes = table.get("regle").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for (i, ligne) in lignes.iter().enumerate() {
        if config.regles.len() >= REGLES_MAX {
            config.ecartees.push(format!("règle {} : au-delà de {REGLES_MAX} règles", i + 1));
            continue;
        }
        match lire_regle(ligne) {
            Ok(r) if config.regles.iter().any(|x| x.de == r.de && x.portee == r.portee && x.couche == r.couche) => {
                config.ecartees.push(format!("règle {} : « {} » a déjà une règle ici", i + 1, r.de.nom()));
            }
            Ok(r) => config.regles.push(r),
            Err(raison) => config.ecartees.push(format!("règle {} : {raison}", i + 1)),
        }
    }
    Ok(config)
}

fn lire_regle(v: &toml::Value) -> Result<Regle, String> {
    let champ = |cle: &str| v.get(cle).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
    let de_texte = champ("de").ok_or("« de » manque")?;
    let texte = match v.get("texte") {
        Some(x) => x.as_str().ok_or("« texte » doit être une chaîne")?.to_string(),
        None => String::new(),
    };
    let sequence = match champ("sequence") {
        Some(t) => lire_sequence(t).map_err(|e| format!("séquence : {e}"))?,
        None => Vec::new(),
    };
    let boucle = match v.get("boucle") {
        Some(x) => x.as_bool().ok_or("« boucle » doit valoir true ou false")?,
        None => false,
    };
    // `tenu = ""` est permis (tenir n'envoie rien, la couche agit) : on teste la PRÉSENCE de la clé.
    let double = match v.get("tenu").and_then(|x| x.as_str()).map(str::trim) {
        Some(t) => {
            let tenu = if t.is_empty() { Vec::new() } else { lire_combinaison(t).ok_or_else(|| format!("tenu inconnu « {t} »"))? };
            let delai_ms = match v.get("delai") {
                Some(x) => x
                    .as_integer()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("« delai » doit être un nombre de millisecondes")?,
                None => DOUBLE_DELAI_DEFAUT_MS,
            };
            let interruption = match v.get("interruption") {
                Some(x) => x.as_bool().ok_or("« interruption » doit valoir true ou false")?,
                None => true,
            };
            Some(DoubleRole { tenu, delai_ms, interruption })
        }
        None => None,
    };
    if champ("vers").is_none() && texte.is_empty() && sequence.is_empty() && double.is_none() {
        return Err("« vers » (ou « texte », ou « sequence ») manque".to_string());
    }
    let de = Touche::depuis_nom(de_texte).ok_or_else(|| format!("touche inconnue « {de_texte} »"))?;
    let vers = match champ("vers") {
        Some(t) => lire_combinaison(t).ok_or_else(|| format!("cible inconnue « {t} »"))?,
        None => Vec::new(),
    };
    if vers == [de] {
        return Err(format!("« {de_texte} » vers elle-même ne fait rien"));
    }
    let bascule = match v.get("bascule") {
        Some(x) => x.as_bool().ok_or("« bascule » doit valoir true ou false")?,
        None => false,
    };
    let couche = match champ("couche") {
        Some(t) => Some(Touche::depuis_nom(t).ok_or_else(|| format!("couche inconnue « {t} »"))?),
        None => None,
    };
    let portee = Portee::lire(champ("dans"), champ("sauf"))?;
    let repetition = match (champ("repetition"), v.get("rafale")) {
        (_, Some(ms)) => {
            let ms = ms.as_integer().ok_or("« rafale » doit être un nombre de millisecondes")?;
            if champ("repetition").is_some_and(|r| !r.eq_ignore_ascii_case("rafale")) {
                return Err("« repetition » et « rafale » ensemble n'ont pas de sens".to_string());
            }
            Repetition::lire(&format!("rafale:{ms}"))?
        }
        (Some(r), None) => Repetition::lire(r)?,
        (None, None) => Repetition::default(),
    };
    let maintenu = match champ("maintenu") {
        Some(texte) => lire_combinaison(texte).ok_or_else(|| format!("maintenu inconnu « {texte} »"))?,
        None => Vec::new(),
    };
    let regle = Regle { de, vers, portee, repetition, maintenu, texte, sequence, boucle, double, couche, bascule };
    regle.verifier()?;
    Ok(regle)
}

/// Écrit une configuration. ⚠️ À la main, pas par `toml::to_string` : le tableau de tables serait
/// réécrit en forme imbriquée, et on veut le même texte qu'un humain écrirait. PUR.
pub fn serialiser(config: &Configuration) -> String {
    let mut s = format!("nom = {}\n", toml::Value::String(config.nom.clone()));
    for r in &config.regles {
        s.push_str(&format!("\n[[regle]]\nde = {}\n", toml::Value::String(r.de.nom())));
        if !r.vers.is_empty() {
            s.push_str(&format!("vers = {}\n", toml::Value::String(ecrire_combinaison(&r.vers))));
        }
        if !r.texte.is_empty() {
            s.push_str(&format!("texte = {}\n", toml::Value::String(r.texte.clone())));
        }
        if !r.sequence.is_empty() {
            s.push_str(&format!("sequence = {}\n", toml::Value::String(ecrire_sequence(&r.sequence))));
            if r.boucle {
                s.push_str("boucle = true\n");
            }
        }
        if r.bascule {
            s.push_str("bascule = true\n");
        }
        if let Some(c) = r.couche {
            s.push_str(&format!("couche = {}\n", toml::Value::String(c.nom())));
        }
        if let Some(d) = &r.double {
            s.push_str(&format!("tenu = {}
", toml::Value::String(ecrire_combinaison(&d.tenu))));
            s.push_str(&format!("delai = {}
", d.delai_ms));
            if !d.interruption {
                s.push_str("interruption = false
");
            }
        }
        if !r.maintenu.is_empty() {
            s.push_str(&format!("maintenu = {}\n", toml::Value::String(ecrire_combinaison(&r.maintenu))));
        }
        match r.repetition {
            Repetition::Maintien => {}
            Repetition::Aucune => s.push_str("repetition = \"aucune\"\n"),
            Repetition::Rafale(ms) => s.push_str(&format!("rafale = {ms}\n")),
        }
        match &r.portee {
            Portee::Partout => {}
            Portee::Dans(p) => s.push_str(&format!("dans = {}\n", toml::Value::String(p.clone()))),
            Portee::Sauf(p) => s.push_str(&format!("sauf = {}\n", toml::Value::String(p.clone()))),
        }
    }
    s
}

fn chemin(dossier: &Path, nom: &str) -> Option<PathBuf> {
    Some(dossier.join(format!("{}.toml", ficher(nom)?)))
}

/// Les noms des configurations du dossier, triés. Un fichier illisible est listé sous son nom de
/// fichier plutôt que d'être caché.
pub fn lister(dossier: &Path) -> Vec<String> {
    let Ok(entrees) = fs::read_dir(dossier) else { return Vec::new() };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x == "toml")).then(|| p.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    noms.sort();
    noms
}

pub fn charger(dossier: &Path, nom: &str) -> Result<Configuration, String> {
    let p = chemin(dossier, nom).ok_or("nom de configuration invalide")?;
    let texte = fs::read_to_string(&p).map_err(|e| format!("lecture de « {nom} » : {e}"))?;
    analyser(&texte, nom)
}

/// Enregistre (écriture atomique). ⛔ Le fichier prend le nom RÉDUIT : deux noms qui se réduisent
/// pareil désignent la même configuration.
pub fn enregistrer(dossier: &Path, config: &Configuration) -> Result<(), String> {
    let p = chemin(dossier, &config.nom).ok_or("nom de configuration invalide")?;
    if config.regles.len() > REGLES_MAX {
        return Err(format!("plus de {REGLES_MAX} règles"));
    }
    if crate::config::write_atomique(&p, serialiser(config)) {
        Ok(())
    } else {
        Err(format!("écriture de « {} » impossible", config.nom))
    }
}

pub fn supprimer(dossier: &Path, nom: &str) -> Result<(), String> {
    let p = chemin(dossier, nom).ok_or("nom de configuration invalide")?;
    fs::remove_file(&p).map_err(|e| format!("suppression de « {nom} » : {e}"))
}

/// Copie une configuration sous un autre nom. Refuse d'écraser.
pub fn dupliquer(dossier: &Path, depuis: &str, vers: &str) -> Result<(), String> {
    let cible = chemin(dossier, vers).ok_or("nom de configuration invalide")?;
    if cible.exists() {
        return Err(format!("« {vers} » existe déjà"));
    }
    let mut config = charger(dossier, depuis)?;
    config.nom = vers.trim().chars().take(NOM_MAX).collect();
    enregistrer(dossier, &config)
}

/// Renomme : copie puis supprime l'ancienne (jamais l'inverse, pour ne rien perdre en cas d'échec).
pub fn renommer(dossier: &Path, depuis: &str, vers: &str) -> Result<(), String> {
    if ficher(depuis) == ficher(vers) {
        return Err("le nouveau nom désigne la même configuration".to_string());
    }
    dupliquer(dossier, depuis, vers)?;
    supprimer(dossier, depuis)
}

// ─── Le vrai dossier ─────────────────────────────────────────────────────────

/// `%APPDATA%\NeuraDesk\touches\`.
pub fn dossier_ici() -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("touches"))
}

/// Le nom de la configuration active, s'il y en a une ET qu'elle existe encore.
pub fn active_ici() -> Option<String> {
    let nom = crate::config::config_path(FICHIER_ACTIVE).and_then(|p| fs::read_to_string(p).ok())?;
    let nom = nom.trim().to_string();
    let existe = lister(&dossier_ici()?).iter().any(|n| Some(n.as_str()) == ficher(&nom).as_deref());
    existe.then_some(nom)
}

pub fn choisir_active_ici(nom: &str) {
    crate::config::write_config(FICHIER_ACTIVE, nom.trim().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::remappage_touches::lire_combinaison;

    fn regle(de: &str, vers: &str) -> Regle {
        Regle::partout(Touche::depuis_nom(de).unwrap(), lire_combinaison(vers).unwrap())
    }

    /// Un double rôle dont la touche tenue est vide (couche seule) fait l'aller-retour.
    #[test]
    fn un_double_role_sans_touche_tenue_fait_l_aller_retour() {
        let mut r = regle("VerrMaj", "Échap");
        r.double = Some(DoubleRole { tenu: Vec::new(), delai_ms: 200, interruption: true });
        let config = Configuration { nom: "T".to_string(), regles: vec![r], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("tenu = \"\""), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, config.regles);
    }

    /// Une bascule fait l'aller-retour du fichier ; combinée à un double rôle, la règle est écartée.
    #[test]
    fn une_bascule_fait_l_aller_retour_du_fichier() {
        let mut r = regle("X1", "W");
        r.bascule = true;
        let config = Configuration { nom: "T".to_string(), regles: vec![r], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("bascule = true"), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, config.regles);
        let melange = format!("{texte}tenu = \"Ctrl\"\n");
        assert_eq!(analyser(&melange, "T").unwrap().ecartees.len(), 1);
    }

    /// Une couche fait l'aller-retour du fichier ; deux règles de même source dans deux couches cohabitent.
    #[test]
    fn une_couche_fait_l_aller_retour_du_fichier() {
        let mut a = regle("H", "B");
        a.couche = Touche::depuis_nom("VerrMaj");
        let mut b = regle("H", "C");
        b.couche = Touche::depuis_nom("F13");
        let config = Configuration { nom: "T".to_string(), regles: vec![a, b, regle("H", "A")], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("couche = \"VerrMaj\""), "{texte}");
        let relue = analyser(&texte, "T").unwrap();
        assert_eq!(relue.regles, config.regles);
        assert!(relue.ecartees.is_empty(), "{:?}", relue.ecartees);
        assert!(analyser(&texte.replace("VerrMaj", "Ctrl"), "T").unwrap().ecartees.len() == 1, "un modificateur est refusé");
    }

    /// Un double rôle fait l'aller-retour du fichier ; un délai hors bornes écarte la règle.
    #[test]
    fn un_double_role_fait_l_aller_retour_du_fichier() {
        let mut r = regle("VerrMaj", "Échap");
        r.double = Some(DoubleRole { tenu: lire_combinaison("Ctrl").unwrap(), delai_ms: 250, interruption: false });
        let config = Configuration { nom: "Test".to_string(), regles: vec![r.clone()], ..Default::default() };
        let texte = serialiser(&config);
        assert!(texte.contains("tenu = ") && texte.contains("delai = 250") && texte.contains("interruption = false"), "{texte}");
        assert_eq!(analyser(&texte, "T").unwrap().regles, vec![r]);
        let trop_court = texte.replace("delai = 250", "delai = 5");
        let relue = analyser(&trop_court, "T").unwrap();
        assert!(relue.regles.is_empty() && relue.ecartees.len() == 1, "{:?}", relue.ecartees);
        let d_office = analyser("nom = \"T\"\n[[regle]]\nde = \"VerrMaj\"\ntenu = \"Ctrl\"\n", "T").unwrap();
        let double = d_office.regles[0].double.clone().unwrap();
        assert_eq!((double.delai_ms, double.interruption), (200, true), "valeurs par défaut");
    }

    #[test]
    fn un_texte_s_ecrit_et_se_relit_avec_ses_caracteres_speciaux() {
        let mut c = Configuration { nom: "T".into(), ..Default::default() };
        for (de, texte) in [("F13", "¯\\_(ツ)_/¯"), ("F14", "  (╯°□°)╯︵ ┻━┻ \"guillemets\" 😀")] {
            c.regles.push(Regle { vers: Vec::new(), texte: texte.to_string(), ..regle(de, "A") });
        }
        c.regles.push(Regle { texte: "ok".into(), ..regle("F15", "Ctrl+V") });
        let relue = analyser(&serialiser(&c), "T").unwrap();
        assert_eq!(relue.regles, c.regles, "{}", serialiser(&c));
        assert!(relue.ecartees.is_empty());
        let mauvais = "[[regle]]\nde = \"F13\"\n\n[[regle]]\nde = \"F14\"\ntexte = \"a\\nb\"\n\n[[regle]]\nde = \"F15\"\ntexte = 3\n";
        let c = analyser(mauvais, "T").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 3, "{:?}", c.ecartees);
    }

    #[test]
    fn une_sequence_s_ecrit_et_se_relit_et_une_etape_illisible_ecarte_la_regle() {
        let mut c = Configuration { nom: "S".into(), ..Default::default() };
        c.regles.push(Regle { vers: Vec::new(), sequence: lire_sequence("Ctrl+C; attendre:200; A:80").unwrap(), boucle: true, ..regle("F13", "A") });
        c.regles.push(Regle { vers: Vec::new(), sequence: lire_sequence("B").unwrap(), ..regle("F14", "A") });
        let texte = serialiser(&c);
        assert!(texte.contains("boucle = true") && texte.contains("A:80"), "{texte}");
        assert_eq!(analyser(&texte, "S").unwrap().regles, c.regles);
        let mauvais = "[[regle]]\nde = \"F13\"\nsequence = \"A; Inconnue\"\n\n[[regle]]\nde = \"F14\"\nsequence = \"A:0\"\n\n[[regle]]\nde = \"F15\"\nvers = \"B\"\nsequence = \"A\"\n\n[[regle]]\nde = \"F16\"\nvers = \"B\"\nboucle = true\n";
        let c = analyser(mauvais, "S").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 4, "{:?}", c.ecartees);
    }

    #[test]
    fn le_maintien_s_ecrit_et_se_relit_et_un_nom_inconnu_ecarte_la_regle() {
        let mut c = Configuration { nom: "M".into(), ..Default::default() };
        c.regles.push(Regle { maintenu: lire_combinaison("Ctrl+V").unwrap(), repetition: Repetition::Rafale(40), ..regle("X1", "A") });
        c.regles.push(regle("X2", "Tab"));
        let texte = serialiser(&c);
        assert!(texte.contains("maintenu = ") && texte.contains("Ctrl+V"), "{texte}");
        assert_eq!(analyser(&texte, "M").unwrap().regles, c.regles);
        let mauvais = "[[regle]]\nde = \"A\"\nvers = \"B\"\nmaintenu = \"Ctrl+Inconnue\"\n";
        let c = analyser(mauvais, "M").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 1);
    }

    #[test]
    fn la_repetition_s_ecrit_et_se_relit_et_une_valeur_folle_ecarte_la_regle() {
        let mut c = Configuration { nom: "R".into(), ..Default::default() };
        c.regles.push(Regle { repetition: Repetition::Rafale(40), ..regle("X2", "Entrée") });
        c.regles.push(Regle { repetition: Repetition::Aucune, ..regle("X1", "Tab") });
        c.regles.push(regle("F13", "Ctrl"));
        let texte = serialiser(&c);
        assert!(texte.contains("rafale = 40") && texte.contains("repetition = \"aucune\""));
        assert_eq!(analyser(&texte, "R").unwrap().regles, c.regles);
        for mauvais in ["rafale = 5", "rafale = 100000", "rafale = \"vite\"", "repetition = \"turbo\"", "repetition = \"aucune\"\nrafale = 40"] {
            let t = format!("[[regle]]\nde = \"A\"\nvers = \"B\"\n{mauvais}\n");
            let c = analyser(&t, "R").unwrap();
            assert!(c.regles.is_empty() && c.ecartees.len() == 1, "{mauvais}");
        }
    }

    #[test]
    fn la_portee_s_ecrit_et_se_relit_et_une_portee_invalide_ecarte_la_regle() {
        let mut c = Configuration { nom: "P".into(), ..Default::default() };
        c.regles.push(regle("F13", "Ctrl"));
        c.regles.push(Regle { portee: Portee::Dans("code.exe".into()), ..regle("F13", "Alt") });
        c.regles.push(Regle { portee: Portee::Sauf("jeu.exe".into()), ..regle("F14", "Maj") });
        let relu = analyser(&serialiser(&c), "P").unwrap();
        assert_eq!(relu.regles, c.regles, "même touche, portées différentes : trois règles");
        assert!(relu.ecartees.is_empty());
        let texte = "[[regle]]\nde = \"A\"\nvers = \"B\"\ndans = \"x.exe\"\nsauf = \"y.exe\"\n\n[[regle]]\nde = \"A\"\nvers = \"B\"\ndans = \"a:b\"\n";
        let c = analyser(texte, "P").unwrap();
        assert!(c.regles.is_empty());
        assert_eq!(c.ecartees.len(), 2);
    }

    /// Un dossier temporaire PROPRE À CE TEST (les tests tournent en parallèle).
    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neuradesk-touches-test-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn un_nom_ne_devient_jamais_un_chemin() {
        for dangereux in ["..\\..\\Windows\\x", "../a", "C:\\a", "a/b", "  ", "...", "\\"] {
            let f = ficher(dangereux);
            assert!(f.as_deref().is_none_or(|n| !n.contains(['/', '\\', ':', '.'])), "{dangereux:?} → {f:?}");
        }
        assert_eq!(ficher("Jeu rapide").as_deref(), Some("Jeu-rapide"));
        assert_eq!(ficher("Écriture_2").as_deref(), Some("Écriture_2"));
        assert_eq!(ficher("").as_deref(), None);
    }

    #[test]
    fn une_configuration_s_ecrit_et_se_relit_a_l_identique() {
        let c = Configuration {
            nom: "Mon \"jeu\"".to_string(),
            regles: vec![regle("CapsLock", "Ctrl"), regle("F13", "Ctrl+Maj+T"), regle("X1", "Alt+Gauche")],
            ecartees: vec![],
        };
        assert_eq!(analyser(&serialiser(&c), "x").unwrap(), c);
    }

    #[test]
    fn une_regle_mal_formee_est_ecartee_et_ne_fait_perdre_qu_elle() {
        let texte = r#"
nom = "Test"
[[regle]]
de = "CapsLock"
vers = "Ctrl"
[[regle]]
de = "ToucheQuiNExistePas"
vers = "A"
[[regle]]
de = "F13"
[[regle]]
de = "A"
vers = "A"
[[regle]]
de = "CapsLock"
vers = "Alt"
[[regle]]
de = "F14"
vers = "Ctrl+Inconnue"
[[regle]]
de = "F15"
vers = "B"
"#;
        let c = analyser(texte, "x").unwrap();
        assert_eq!(c.regles, vec![regle("CapsLock", "Ctrl"), regle("F15", "B")]);
        assert_eq!(c.ecartees.len(), 5, "{:?}", c.ecartees);
    }

    #[test]
    fn un_fichier_illisible_ou_trop_gros_est_refuse_sans_planter() {
        assert!(analyser("ceci n'est pas du toml [[", "x").is_err());
        assert!(analyser(&"#".repeat(OCTETS_MAX + 1), "x").is_err());
        let vide = analyser("", "Défaut").unwrap();
        assert_eq!((vide.nom.as_str(), vide.regles.len()), ("Défaut", 0));
    }

    #[test]
    fn les_clics_gauche_et_droit_ne_sont_acceptes_que_dans_un_programme_choisi() {
        let refuses = "[[regle]]\nde = \"ClicGauche\"\nvers = \"A\"\n\n[[regle]]\nde = \"RButton\"\nvers = \"A\"\nsauf = \"jeu.exe\"\n\n[[regle]]\nde = \"X1\"\nvers = \"ClicDroit\"\n\n[[regle]]\nde = \"ClicGauche\"\nvers = \"A\"\ndans = \"neuradesk.exe\"\n";
        let c = analyser(refuses, "x").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 4, "{:?}", c.ecartees);
        let permis = "[[regle]]\nde = \"ClicGauche\"\nvers = \"X1\"\ndans = \"jeu.exe\"\nrafale = 30\n";
        let c = analyser(permis, "x").unwrap();
        assert_eq!(c.regles.len(), 1, "{:?}", c.ecartees);
        assert_eq!(analyser(&serialiser(&c), "x").unwrap().regles, c.regles);
    }

    #[test]
    fn enregistrer_lister_charger_dupliquer_renommer_supprimer() {
        let d = dossier("cycle");
        let c = Configuration { nom: "Jeu".into(), regles: vec![regle("CapsLock", "Ctrl")], ecartees: vec![] };
        enregistrer(&d, &c).unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string()]);
        assert_eq!(charger(&d, "Jeu").unwrap(), c);

        dupliquer(&d, "Jeu", "Bureau").unwrap();
        assert_eq!(lister(&d), vec!["Bureau".to_string(), "Jeu".to_string()]);
        assert_eq!(charger(&d, "Bureau").unwrap().nom, "Bureau");
        assert!(dupliquer(&d, "Jeu", "Bureau").unwrap_err().contains("existe déjà"), "jamais d'écrasement");

        renommer(&d, "Bureau", "Travail").unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string(), "Travail".to_string()]);
        assert!(renommer(&d, "Jeu", "jeu").is_err(), "même nom réduit ≠ un nouveau nom");

        supprimer(&d, "Travail").unwrap();
        assert_eq!(lister(&d), vec!["Jeu".to_string()]);
        assert!(charger(&d, "Travail").is_err());
        assert!(charger(&d, "..\\..\\autre").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_dossier_absent_donne_une_liste_vide() {
        assert!(lister(Path::new("Z:\\n-existe-pas\\touches")).is_empty());
    }
}
