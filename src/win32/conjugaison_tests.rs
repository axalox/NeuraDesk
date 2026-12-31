use super::*;

fn temps(verbe: &str, mode: &str, nom: &str) -> Vec<String> {
    let c = conjuguer(verbe).unwrap_or_else(|| panic!("{verbe} inconnu"));
    c.modes
        .into_iter()
        .find(|m| m.nom == mode)
        .and_then(|m| m.temps.into_iter().find(|t| t.nom == nom))
        .map(|t| t.lignes)
        .unwrap_or_default()
}

fn premiere(verbe: &str, mode: &str, nom: &str) -> String {
    temps(verbe, mode, nom).first().cloned().unwrap_or_default()
}

#[test]
fn chaque_verbe_des_donnees_a_un_modele_qui_lui_va() {
    let base = base();
    assert!(base.verbes.len() > 7000);
    let perdus: Vec<&String> = base
        .verbes
        .iter()
        .filter(|(infinitif, v)| {
            !base.modeles.contains_key(&v.modele)
                || v.modele.split_once(':').is_none_or(|(_, fin)| !infinitif.ends_with(fin))
        })
        .map(|(i, _)| i)
        .collect();
    assert!(perdus.is_empty(), "{perdus:?}");
}

#[test]
fn les_temps_simples_et_l_elision() {
    assert_eq!(premiere("habiter", "Indicatif", "Présent"), "j'habite");
    assert_eq!(premiere("haïr", "Indicatif", "Présent"), "je hais");
    assert_eq!(premiere("haïr", "Indicatif", "Passé composé"), "j'ai haï");
    assert_eq!(premiere("aimer", "Subjonctif", "Présent"), "que j'aime");
    assert_eq!(temps("aimer", "Subjonctif", "Présent")[2], "qu'il aime");
    assert_eq!(temps("manger", "Indicatif", "Présent")[3], "nous mangeons");
    assert_eq!(premiere("placer", "Indicatif", "Imparfait"), "je plaçais");
    assert_eq!(temps("appeler", "Indicatif", "Présent")[2], "il appelle");
    assert_eq!(premiere("payer", "Indicatif", "Présent"), "je paie / paye");
    assert_eq!(premiere("être", "Indicatif", "Présent"), "je suis");
}

#[test]
fn l_auxiliaire_et_l_accord() {
    assert_eq!(premiere("aller", "Indicatif", "Passé composé"), "je suis allé");
    assert_eq!(temps("aller", "Indicatif", "Passé composé")[3], "nous sommes allés");
    assert_eq!(premiere("avoir", "Indicatif", "Passé composé"), "j'ai eu");
    assert_eq!(temps("être", "Indicatif", "Passé composé")[3], "nous avons été");
    assert_eq!(conjuguer("monter").map(|c| c.auxiliaire), Some("avoir ou être"));
}

#[test]
fn les_verbes_pronominaux() {
    assert_eq!(premiere("se laver", "Indicatif", "Présent"), "je me lave");
    assert_eq!(premiere("s'habiller", "Indicatif", "Présent"), "je m'habille");
    assert_eq!(temps("se laver", "Indicatif", "Passé composé")[5], "ils se sont lavés");
    assert_eq!(premiere("se laver", "Impératif", "Présent"), "lave-toi");
    assert_eq!(premiere("s'habiller", "Participe", "Présent"), "s'habillant");
}

#[test]
fn un_verbe_defectif_n_a_que_ses_personnes() {
    assert_eq!(temps("falloir", "Indicatif", "Présent"), ["il faut"]);
    assert_eq!(temps("falloir", "Indicatif", "Passé composé"), ["il a fallu"]);
    assert!(temps("falloir", "Impératif", "Présent").is_empty());
}

#[test]
fn un_present_incomplet_ne_tronque_pas_les_temps_composes() {
    assert_eq!(temps("frire", "Indicatif", "Passé composé").get(3).map(String::as_str), Some("nous avons frit"));
    assert_eq!(temps("clore", "Indicatif", "Passé composé").get(3).map(String::as_str), Some("nous avons clos"));
}

#[test]
fn une_proposition_garde_le_pronom_tape() {
    assert!(suggestions("se lav", 5).contains(&"se laver".to_string()));
    assert!(suggestions("s'habil", 5).contains(&"s'habiller".to_string()));
}

#[test]
fn la_liste_des_temps_a_choisir_est_celle_qu_on_conjugue() {
    let c = conjuguer("aimer").expect("aimer");
    let conjugues: Vec<(&str, Vec<&str>)> =
        c.modes.iter().map(|m| (m.nom, m.temps.iter().map(|t| t.nom).collect())).collect();
    let choisis: Vec<(&str, Vec<&str>)> = TEMPS.iter().map(|(m, t)| (*m, t.to_vec())).collect();
    assert_eq!(conjugues, choisis);
}

#[test]
fn la_recherche_ignore_les_accents() {
    assert_eq!(conjuguer("Etre").map(|c| c.infinitif), Some("être".to_string()));
    assert_eq!(suggestions("all", 5).first().map(String::as_str), Some("aller"));
    assert!(suggestions("a", 5).len() == 5);
    assert!(suggestions("  ", 5).is_empty());
    assert!(conjuguer("zzz").is_none());
}
