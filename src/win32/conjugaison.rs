//! La conjugaison des verbes français, pour l'applet « Conjugaison » (`cef_conjugaison`).
//!
//! Les données sont celles de Verbiste (Pierre Sarrazin, GPL-2.0 ou ultérieure), embarquées telles quelles :
//! chaque verbe nomme un modèle « radical:terminaisons » (`aim:er`), et le modèle donne les temps SIMPLES.
//! Les temps composés (auxiliaire + participe), l'élision et les pronominaux sont construits ici.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

const VERBES: &str = include_str!("../../assets/conjugaison/verbs-fr.xml");
const MODELES: &str = include_str!("../../assets/conjugaison/conjugation-fr.xml");

/// Toujours conjugués avec « être ».
const AVEC_ETRE: &[&str] = &[
    "advenir", "aller", "arriver", "décéder", "devenir", "échoir", "entrer", "intervenir", "mourir", "naître",
    "partir", "parvenir", "provenir", "redevenir", "renaître", "repartir", "rester", "retomber", "revenir",
    "survenir", "tomber", "venir",
];
/// « être » sans complément d'objet, « avoir » avec (il est monté / il a monté la valise).
const LES_DEUX: &[&str] = &[
    "accourir", "apparaître", "descendre", "monter", "passer", "redescendre", "remonter", "rentrer", "repasser",
    "ressortir", "retourner", "sortir",
];

/// Une case d'un temps : les variantes (« paie », « paye ») ; vide pour un verbe défectif.
type Case = Vec<String>;
/// Les terminaisons d'un modèle, par « mode/temps ».
type Modele = HashMap<String, Vec<Case>>;

struct Verbe {
    modele: String,
    h_aspire: bool,
}

struct Base {
    verbes: BTreeMap<String, Verbe>,
    modeles: HashMap<String, Modele>,
}

fn base() -> &'static Base {
    static BASE: OnceLock<Base> = OnceLock::new();
    BASE.get_or_init(|| lire_la_base(VERBES, MODELES).unwrap_or_else(|e| {
        crate::diag!("[conjugaison] données illisibles : {e}");
        Base { verbes: BTreeMap::new(), modeles: HashMap::new() }
    }))
}

fn lire_la_base(verbes: &str, modeles: &str) -> Result<Base, roxmltree::Error> {
    let options = || roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(verbes, options())?;
    let verbes = doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("v"))
        .filter_map(|v| {
            let texte = |nom| v.children().find(|c| c.has_tag_name(nom)).and_then(|c| c.text());
            let h_aspire = v.children().any(|c| c.has_tag_name("aspirate-h"));
            Some((texte("i")?.to_string(), Verbe { modele: texte("t")?.to_string(), h_aspire }))
        })
        .collect();
    let doc = roxmltree::Document::parse_with_options(modeles, options())?;
    let modeles = doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("template"))
        .filter_map(|t| {
            let mut temps = Modele::new();
            for mode in t.children().filter(|n| n.is_element()) {
                for tps in mode.children().filter(|n| n.is_element()) {
                    let cases = tps
                        .children()
                        .filter(|n| n.has_tag_name("p"))
                        .map(|p| p.children().filter(|n| n.has_tag_name("i")).map(|i| i.text().unwrap_or("").to_string()).collect())
                        .collect();
                    temps.insert(format!("{}/{}", mode.tag_name().name(), tps.tag_name().name()), cases);
                }
            }
            Some((t.attribute("name")?.to_string(), temps))
        })
        .collect();
    Ok(Base { verbes, modeles })
}

/// Les formes d'un temps simple de `infinitif` : radical + terminaisons.
fn formes(base: &Base, infinitif: &str, cle: &str) -> Vec<Case> {
    let Some(verbe) = base.verbes.get(infinitif) else { return Vec::new() };
    let Some((_, fin)) = verbe.modele.split_once(':') else { return Vec::new() };
    let Some(radical) = infinitif.strip_suffix(fin) else { return Vec::new() };
    let Some(cases) = base.modeles.get(&verbe.modele).and_then(|m| m.get(cle)) else { return Vec::new() };
    cases.iter().map(|c| c.iter().map(|t| format!("{radical}{t}")).collect()).collect()
}

/// Sans accents ni majuscules, pour chercher « etre » et trouver « être ».
fn plier(mot: &str) -> String {
    mot.trim()
        .to_lowercase()
        .chars()
        .flat_map(|c| match c {
            'à' | 'â' | 'ä' => vec!['a'],
            'ç' => vec!['c'],
            'é' | 'è' | 'ê' | 'ë' => vec!['e'],
            'î' | 'ï' => vec!['i'],
            'ô' | 'ö' => vec!['o'],
            'ù' | 'û' | 'ü' => vec!['u'],
            'œ' => vec!['o', 'e'],
            '’' => vec!['\''],
            c => vec![c],
        })
        .collect()
}

/// « se laver » → (« laver », vrai).
fn sans_pronom(saisie: &str) -> (&str, bool) {
    let s = saisie.trim();
    for pronom in ["se ", "s'", "s’"] {
        if let Some(reste) = s.strip_prefix(pronom) {
            return (reste.trim(), true);
        }
    }
    (s, false)
}

/// Les infinitifs qui commencent comme la saisie (sans tenir compte des accents), au plus `maximum`.
pub fn suggestions(saisie: &str, maximum: usize) -> Vec<String> {
    let minuscules = saisie.to_lowercase();
    let (mot, pronominal) = sans_pronom(&minuscules);
    let cherche = plier(mot);
    if cherche.is_empty() {
        return Vec::new();
    }
    let mut trouves: Vec<&String> = base().verbes.keys().filter(|v| plier(v).starts_with(&cherche)).collect();
    // Le mot exact d'abord, puis les plus courts : « aller » avant « allaiter ».
    trouves.sort_by_key(|v| (plier(v) != cherche, v.chars().count(), plier(v)));
    // « se lav » propose « se laver » : le pronom tapé reste.
    let avec_pronom = |v: &String| {
        let h = base().verbes.get(v).is_some_and(|x| x.h_aspire);
        if pronominal { lier("se", v, h) } else { v.clone() }
    };
    trouves.into_iter().take(maximum).map(avec_pronom).collect()
}

/// L'infinitif connu que désigne la saisie : tel quel, sinon aux accents près.
fn trouver(saisie: &str) -> Option<&'static str> {
    let base = base();
    if let Some((cle, _)) = base.verbes.get_key_value(saisie) {
        return Some(cle);
    }
    let cherche = plier(saisie);
    base.verbes.keys().find(|v| plier(v) == cherche).map(String::as_str)
}

fn commence_par_voyelle(forme: &str, h_aspire: bool) -> bool {
    match forme.chars().next() {
        Some('h') => !h_aspire,
        Some(c) => "aâàeéèêëiîïoôöuûùœæ".contains(c),
        None => false,
    }
}

/// « je » + « aime » → « j'aime ».
fn lier(mot: &str, suite: &str, h_aspire: bool) -> String {
    if ["je", "me", "te", "se", "que"].contains(&mot) && commence_par_voyelle(suite, h_aspire) {
        let sans_e = &mot[..mot.len() - 1];
        format!("{sans_e}'{suite}")
    } else {
        format!("{mot} {suite}")
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Devant {
    Indicatif,
    Subjonctif,
}

/// La ligne d'une personne : « que nous nous lavions ».
fn ligne(personne: usize, forme: &str, devant: Devant, pronominal: bool, h_aspire: bool) -> String {
    const SUJETS: [&str; 6] = ["je", "tu", "il", "nous", "vous", "ils"];
    const REFLECHIS: [&str; 6] = ["me", "te", "se", "nous", "vous", "se"];
    let sujet = SUJETS[personne];
    let groupe = if pronominal { lier(REFLECHIS[personne], forme, h_aspire) } else { forme.to_string() };
    // Un pronom réfléchi commence par une consonne : « je me… », jamais d'élision du sujet devant lui.
    let avec_sujet = lier(sujet, &groupe, h_aspire && !pronominal);
    match devant {
        Devant::Indicatif => avec_sujet,
        Devant::Subjonctif if sujet.starts_with('i') => format!("qu'{avec_sujet}"),
        Devant::Subjonctif => format!("que {avec_sujet}"),
    }
}

/// Tous les temps, par mode, dans l'ordre affiché : ce qu'on peut choisir de montrer.
pub const TEMPS: &[(&str, &[&str])] = &[
    ("Indicatif", &[
        "Présent", "Passé composé", "Imparfait", "Plus-que-parfait", "Passé simple", "Passé antérieur", "Futur simple",
        "Futur antérieur",
    ]),
    ("Conditionnel", &["Présent", "Passé"]),
    ("Subjonctif", &["Présent", "Passé", "Imparfait", "Plus-que-parfait"]),
    ("Impératif", &["Présent", "Passé"]),
    ("Participe", &["Présent", "Passé", "Passé composé"]),
    ("Infinitif", &["Présent", "Passé"]),
];

pub struct Temps {
    pub nom: &'static str,
    pub lignes: Vec<String>,
}

pub struct Mode {
    pub nom: &'static str,
    pub temps: Vec<Temps>,
}

pub struct Conjugaison {
    /// « se laver », « habiter ».
    pub infinitif: String,
    /// « avoir », « être » ou « avoir ou être ».
    pub auxiliaire: &'static str,
    pub modes: Vec<Mode>,
}

/// Le participe passé [masculin singulier, masculin pluriel].
fn participe(base: &Base, infinitif: &str) -> [String; 2] {
    let cases = formes(base, infinitif, "participle/past-participle");
    let singulier = cases.first().and_then(|c| c.first()).cloned().unwrap_or_default();
    let pluriel = cases.get(1).and_then(|c| c.first()).cloned().unwrap_or_else(|| singulier.clone());
    [singulier, pluriel]
}

/// Un temps simple, avec ses pronoms. Les personnes qui manquent au verbe sont omises.
fn simple(cases: &[Case], devant: Devant, pronominal: bool, h: bool) -> Vec<String> {
    cases
        .iter()
        .enumerate()
        .take(6)
        .filter(|(_, c)| !c.is_empty())
        .map(|(p, c)| {
            let premiere = ligne(p, &c[0], devant, pronominal, h);
            c[1..].iter().fold(premiere, |l, autre| format!("{l} / {autre}"))
        })
        .collect()
}

pub fn conjuguer(saisie: &str) -> Option<Conjugaison> {
    let minuscules = saisie.to_lowercase();
    let (mot, pronominal) = sans_pronom(&minuscules);
    let infinitif = trouver(mot)?;
    let base = base();
    let h = base.verbes.get(infinitif)?.h_aspire;

    let avec_etre = pronominal || AVEC_ETRE.contains(&infinitif);
    let aux = if avec_etre || LES_DEUX.contains(&infinitif) { "être" } else { "avoir" };
    let auxiliaire = if !pronominal && LES_DEUX.contains(&infinitif) { "avoir ou être" } else { aux };
    let [pp_singulier, pp_pluriel] = participe(base, infinitif);
    // Les personnes que le verbe a, à un temps ou à un autre : « nous fris » n'existe pas, « nous avons frit » si.
    // « falloir », lui, reste à « il ».
    const PERSONNELS: [&str; 5] = [
        "indicative/present", "indicative/imperfect", "indicative/future", "indicative/simple-past", "conditional/present",
    ];
    let mut presentes = [false; 6];
    for cle in PERSONNELS {
        for (p, c) in formes(base, infinitif, cle).iter().enumerate().take(6) {
            presentes[p] |= !c.is_empty();
        }
    }

    let compose = |cle: &str, devant: Devant| -> Vec<String> {
        if pp_singulier.is_empty() {
            return Vec::new();
        }
        formes(base, aux, cle)
            .iter()
            .enumerate()
            .take(6)
            .filter(|(p, c)| !c.is_empty() && presentes.get(*p).copied().unwrap_or(false))
            .map(|(p, c)| {
                // Avec « être », le participe s'accorde (masculin montré).
                let pp = if aux == "être" && p >= 3 { &pp_pluriel } else { &pp_singulier };
                // Le h aspiré concerne le verbe, pas l'auxiliaire : « j'ai haï ».
                format!("{} {pp}", ligne(p, &c[0], devant, pronominal, false))
            })
            .collect()
    };
    let de = |cle: &str, devant: Devant| simple(&formes(base, infinitif, cle), devant, pronominal, h);
    let temps = |nom, lignes: Vec<String>| Temps { nom, lignes };

    // Impératif : tu, nous, vous, sans sujet.
    let imperatif = |v: &str| -> Vec<Case> { formes(base, v, "imperative/imperative-present") };
    let present_imperatif: Vec<String> = imperatif(infinitif)
        .iter()
        .zip(["toi", "nous", "vous"])
        .filter(|(c, _)| !c.is_empty())
        .map(|(c, pronom)| {
            let formes: Vec<String> =
                c.iter().map(|f| if pronominal { format!("{f}-{pronom}") } else { f.clone() }).collect();
            formes.join(" / ")
        })
        .collect();
    let passe_imperatif: Vec<String> = if pronominal || pp_singulier.is_empty() {
        Vec::new()
    } else {
        let a_la_personne = imperatif(infinitif);
        imperatif(aux)
            .iter()
            .enumerate()
            .filter(|(p, c)| !c.is_empty() && a_la_personne.get(*p).is_some_and(|x| !x.is_empty()))
            .map(|(p, c)| format!("{} {}", c[0], if aux == "être" && p > 0 { &pp_pluriel } else { &pp_singulier }))
            .collect()
    };

    let nom_infinitif = if pronominal { lier("se", infinitif, h) } else { infinitif.to_string() };
    let reflechi = if pronominal { "s'" } else { "" };
    let un_mot = |cle: &str| -> Vec<String> {
        formes(base, infinitif, cle)
            .first()
            .filter(|c| !c.is_empty())
            .map(|c| if pronominal { c.iter().map(|f| lier("se", f, h)).collect() } else { c.clone() })
            .map(|c: Vec<String>| vec![c.join(" / ")])
            .unwrap_or_default()
    };
    let passe_de = |auxiliaire_non_conjugue: String| -> Vec<String> {
        if pp_singulier.is_empty() { Vec::new() } else { vec![format!("{auxiliaire_non_conjugue} {pp_singulier}")] }
    };
    let infinitif_passe = if pronominal { "s'être".to_string() } else { aux.to_string() };
    let participe_compose = format!("{reflechi}{}", if aux == "être" { "étant" } else { "ayant" });

    use Devant::{Indicatif, Subjonctif};
    let mut modes = vec![
        Mode {
            nom: "Indicatif",
            temps: vec![
                temps("Présent", de("indicative/present", Indicatif)),
                temps("Passé composé", compose("indicative/present", Indicatif)),
                temps("Imparfait", de("indicative/imperfect", Indicatif)),
                temps("Plus-que-parfait", compose("indicative/imperfect", Indicatif)),
                temps("Passé simple", de("indicative/simple-past", Indicatif)),
                temps("Passé antérieur", compose("indicative/simple-past", Indicatif)),
                temps("Futur simple", de("indicative/future", Indicatif)),
                temps("Futur antérieur", compose("indicative/future", Indicatif)),
            ],
        },
        Mode {
            nom: "Conditionnel",
            temps: vec![
                temps("Présent", de("conditional/present", Indicatif)),
                temps("Passé", compose("conditional/present", Indicatif)),
            ],
        },
        Mode {
            nom: "Subjonctif",
            temps: vec![
                temps("Présent", de("subjunctive/present", Subjonctif)),
                temps("Passé", compose("subjunctive/present", Subjonctif)),
                temps("Imparfait", de("subjunctive/imperfect", Subjonctif)),
                temps("Plus-que-parfait", compose("subjunctive/imperfect", Subjonctif)),
            ],
        },
        Mode { nom: "Impératif", temps: vec![temps("Présent", present_imperatif), temps("Passé", passe_imperatif)] },
        Mode {
            nom: "Participe",
            temps: vec![
                temps("Présent", un_mot("participle/present-participle")),
                temps("Passé", if pp_singulier.is_empty() { Vec::new() } else { vec![pp_singulier.clone()] }),
                temps("Passé composé", passe_de(participe_compose)),
            ],
        },
        Mode {
            nom: "Infinitif",
            temps: vec![temps("Présent", vec![nom_infinitif.clone()]), temps("Passé", passe_de(infinitif_passe))],
        },
    ];
    for mode in &mut modes {
        mode.temps.retain(|t| !t.lignes.is_empty());
    }
    modes.retain(|m| !m.temps.is_empty());
    Some(Conjugaison { infinitif: nom_infinitif, auxiliaire, modes })
}

#[cfg(test)]
#[path = "conjugaison_tests.rs"]
mod tests;
