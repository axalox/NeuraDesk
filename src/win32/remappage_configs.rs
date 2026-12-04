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

use crate::win32::remappage_touches::{ecrire_combinaison, lire_combinaison, Regle, Touche};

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
            Ok(r) if config.regles.iter().any(|x| x.de == r.de) => {
                config.ecartees.push(format!("règle {} : « {} » a déjà une règle", i + 1, r.de.nom()));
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
    let vers_texte = champ("vers").ok_or("« vers » manque")?;
    let de = Touche::depuis_nom(de_texte).ok_or_else(|| format!("touche inconnue « {de_texte} »"))?;
    let vers = lire_combinaison(vers_texte).ok_or_else(|| format!("cible inconnue « {vers_texte} »"))?;
    if vers == [de] {
        return Err(format!("« {de_texte} » vers elle-même ne fait rien"));
    }
    Ok(Regle { de, vers })
}

/// Écrit une configuration. ⚠️ À la main, pas par `toml::to_string` : le tableau de tables serait
/// réécrit en forme imbriquée, et on veut le même texte qu'un humain écrirait. PUR.
pub fn serialiser(config: &Configuration) -> String {
    let mut s = format!("nom = {}\n", toml::Value::String(config.nom.clone()));
    for r in &config.regles {
        s.push_str(&format!(
            "\n[[regle]]\nde = {}\nvers = {}\n",
            toml::Value::String(r.de.nom()),
            toml::Value::String(ecrire_combinaison(&r.vers))
        ));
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
        Regle { de: Touche::depuis_nom(de).unwrap(), vers: lire_combinaison(vers).unwrap() }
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
    fn les_boutons_gauche_et_droit_ne_sont_jamais_une_source() {
        let c = analyser("[[regle]]\nde = \"ClicGauche\"\nvers = \"A\"\n[[regle]]\nde = \"RButton\"\nvers = \"A\"\n", "x").unwrap();
        assert!(c.regles.is_empty() && c.ecartees.len() == 2);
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
