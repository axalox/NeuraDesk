//! **CE QU'ON LANCE DEPUIS LE DASH** (`usage.toml`) : le poids de chaque application, qui
//! diminue de moitié tous les quatorze jours, et ce qui a été choisi pour chaque saisie.
//!
//! Trois tables :
//! - `[launches]` : l'ancien compteur cumulé, **toujours tenu** (entiers ; un flottant y serait
//!   ignoré par `as_integer`, et l'entrée disparaîtrait en silence) ;
//! - `[poids]` : `"nom" = { p = 3.5, t = 1790000000 }` ;
//! - `[choix]` : `"saisie" = { t = …, apps = { "nom" = 2 } }`.

use std::collections::HashMap;
use toml::{Table, Value};

const DEMI_VIE_S: f64 = 14.0 * 86_400.0;
/// Ce qu'on reprend au plus de l'ancien compteur : des mois d'habitudes anciennes ne doivent
/// pas écraser ce qu'on lance maintenant.
const AMORCE_MAX: i64 = 10;
const SAISIES_MAX: usize = 200;

pub struct Usage {
    poids: HashMap<String, f64>,
    /// saisie pliée → nom en minuscules → nombre de choix.
    pub choix: HashMap<String, HashMap<String, i64>>,
}

impl Usage {
    /// Les poids en dixièmes, la forme que `apps::cles_frequentes` classe. Un usage éteint sort.
    pub fn poids_du_moment(&self) -> HashMap<String, u64> {
        self.poids
            .iter()
            .map(|(nom, p)| (nom.clone(), (p * 10.0).round() as u64))
            .filter(|(_, p)| *p > 0)
            .collect()
    }
}

fn maintenant() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn charger() -> Usage {
    lire(&crate::config::load_usage_table(), maintenant())
}

/// Un lancement réel depuis le Dash. `saisie` est vide quand rien n'était tapé.
pub fn noter(nom: &str, saisie: &str) {
    // Un fichier illisible reste tel quel : mieux vaut perdre ce lancement que l'historique.
    let Some(mut table) = crate::config::lire_usage_table() else { return };
    inscrire(&mut table, nom, saisie, maintenant());
    crate::config::write_usage_table(&table);
}

fn decroissance(p: f64, depuis: i64, a: i64) -> f64 {
    p * 0.5f64.powf((a - depuis).max(0) as f64 / DEMI_VIE_S)
}

fn amorces(table: &Table) -> impl Iterator<Item = (String, f64)> + '_ {
    table
        .get("launches")
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(|(nom, n)| Some((nom.to_lowercase(), n.as_integer()?.clamp(0, AMORCE_MAX) as f64)))
}

fn entree(p: f64, t: i64) -> Value {
    Value::Table(Table::from_iter([("p".to_string(), Value::Float(p)), ("t".to_string(), Value::Integer(t))]))
}

fn lire(table: &Table, a: i64) -> Usage {
    let poids = match table.get("poids").and_then(Value::as_table) {
        Some(poids) => poids
            .iter()
            .filter_map(|(nom, v)| {
                let v = v.as_table()?;
                Some((nom.clone(), decroissance(v.get("p")?.as_float()?, v.get("t")?.as_integer()?, a)))
            })
            .collect(),
        None => amorces(table).collect(),
    };
    let choix = table
        .get("choix")
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(|(saisie, v)| {
            let apps = v.as_table()?.get("apps")?.as_table()?;
            let apps = apps.iter().filter_map(|(n, c)| Some((n.clone(), c.as_integer()?))).collect();
            Some((saisie.clone(), apps))
        })
        .collect();
    Usage { poids, choix }
}

fn sous_table<'a>(table: &'a mut Table, cle: &str) -> Option<&'a mut Table> {
    table.entry(cle.to_string()).or_insert_with(|| Value::Table(Table::new())).as_table_mut()
}

fn inscrire(table: &mut Table, nom: &str, saisie: &str, a: i64) {
    let cle = nom.to_lowercase();
    // La première fois, on date l'amorce : sans date, elle ne vieillirait jamais.
    if !table.contains_key("poids") {
        let amorce: Table = amorces(table).map(|(n, p)| (n, entree(p, a))).collect();
        table.insert("poids".to_string(), Value::Table(amorce));
    }
    let ancien = lire(table, a).poids.get(&cle).copied().unwrap_or(0.0);
    if let Some(poids) = sous_table(table, "poids") {
        poids.insert(cle.clone(), entree(ancien + 1.0, a));
    }
    if let Some(lancements) = sous_table(table, "launches") {
        let n = lancements.get(&cle).and_then(Value::as_integer).unwrap_or(0);
        lancements.insert(cle.clone(), Value::Integer(n + 1));
    }
    if saisie.is_empty() || saisie.chars().count() > 40 {
        return;
    }
    let Some(choix) = sous_table(table, "choix") else { return };
    if let Some(une) = sous_table(choix, saisie) {
        une.insert("t".to_string(), Value::Integer(a));
        if let Some(apps) = sous_table(une, "apps") {
            let n = apps.get(&cle).and_then(Value::as_integer).unwrap_or(0);
            apps.insert(cle, Value::Integer(n + 1));
        }
    }
    while choix.len() > SAISIES_MAX {
        let date = |v: &Value| v.get("t").and_then(Value::as_integer).unwrap_or(0);
        let Some(vieille) = choix.iter().min_by_key(|(_, v)| date(v)).map(|(k, _)| k.clone()) else { break };
        choix.remove(&vieille);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOUR: i64 = 86_400;

    #[test]
    fn les_anciens_compteurs_amorcent_les_poids_sans_disparaitre() {
        let mut t: Table = "[launches]\nvieux = 500\nrare = 2\n".parse().unwrap();
        assert_eq!(lire(&t, 0).poids_du_moment()["vieux"], 100, "plafonné à 10");
        inscrire(&mut t, "Neuf", "", JOUR);
        let relu: Table = t.to_string().parse().unwrap();
        assert_eq!(relu["launches"]["vieux"].as_integer(), Some(500));
        assert_eq!(relu["launches"]["neuf"].as_integer(), Some(1));
        assert_eq!(lire(&relu, JOUR).poids_du_moment()["rare"], 20);
    }

    #[test]
    fn un_poids_diminue_de_moitie_en_quatorze_jours() {
        let mut t = Table::new();
        for _ in 0..8 {
            inscrire(&mut t, "Ancien", "", 0);
        }
        for _ in 0..3 {
            inscrire(&mut t, "Actuel", "", 60 * JOUR);
        }
        assert_eq!(lire(&t, 14 * JOUR).poids_du_moment()["ancien"], 40);
        let p = lire(&t, 60 * JOUR).poids_du_moment();
        assert!(p["actuel"] > p["ancien"], "{p:?}");
    }

    #[test]
    fn la_saisie_est_retenue_et_bornee() {
        let mut t = Table::new();
        inscrire(&mut t, "Windows PowerShell", "power", 1);
        inscrire(&mut t, "Windows PowerShell", "power", 2);
        assert_eq!(lire(&t, 2).choix["power"]["windows powershell"], 2);
        for i in 0..SAISIES_MAX as i64 + 5 {
            inscrire(&mut t, "A", &format!("s{i} a/b\"c"), 10 + i);
        }
        let relu: Table = t.to_string().parse().unwrap();
        let u = lire(&relu, 0);
        assert_eq!(u.choix.len(), SAISIES_MAX);
        assert!(!u.choix.contains_key("power"), "la plus ancienne sort");
    }
}
