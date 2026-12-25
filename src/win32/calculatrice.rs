//! La CALCULATRICE — le modèle de l'applet (voir `win32::cef_calculatrice`,
//! le panneau, et `assets/popups/calculatrice.html`).
//!
//! DEMANDE EXPLICITE (2026-09-26) : « une applet de calculatrice proposant les
//! fonctions principales avec un historique permettant de récupérer les
//! valeurs ou calculs écrits pour les réutiliser ».
//! DEMANDE EXPLICITE (2026-12-07) : s'inspirer de SpeedCrunch et intégrer la
//! HAUTE PRÉCISION (voir `calcul_nombre`).
//!
//! L'évaluateur est dans `calcul_eval`, les fonctions dans `calcul_fonctions`,
//! les nombres dans `calcul_nombre`. Ce module porte l'HISTORIQUE, les
//! définitions de l'utilisateur et les réglages d'affichage, rangés dans
//! `%APPDATA%\NeuraDesk\calculatrice.toml`.

use std::cell::RefCell;

use crate::config;
pub use crate::win32::calcul_eval::{Definition, Definitions, FonctionUtilisateur, Reglages};
use crate::win32::calcul_eval::{afficher_brut, calculer_ligne, echantillonner, evaluer_simple, formater_f64, formule_de};
use crate::win32::calcul_nombre::{borner_chiffres, Base, Notation};

const FICHIER: &str = "calculatrice.toml";
/// Au-delà, les plus anciennes entrées tombent.
pub const HISTORIQUE_MAX: usize = 200;

/// L'unité des fonctions trigonométriques.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Angle {
    #[default]
    Degres,
    Radians,
    /// Le grade : 400 pour un tour.
    Grades,
    Tours,
}

impl Angle {
    pub fn nom(self) -> &'static str {
        match self {
            Angle::Degres => "deg",
            Angle::Radians => "rad",
            Angle::Grades => "grad",
            Angle::Tours => "turn",
        }
    }

    pub fn depuis_nom(nom: &str) -> Option<Self> {
        match nom {
            "deg" => Some(Angle::Degres),
            "rad" => Some(Angle::Radians),
            "grad" => Some(Angle::Grades),
            "turn" => Some(Angle::Tours),
            _ => None,
        }
    }
}

/// Évalue `texte` en `f64` — pour `conversion` et la recherche unique, qui
/// n'ont besoin ni de définitions ni de la précision.
pub fn evaluer(texte: &str, angle: Angle, ans: f64) -> Result<f64, String> {
    evaluer_simple(texte, angle, ans)
}

/// Un `f64` à 12 chiffres significatifs, virgule décimale.
pub fn formater(valeur: f64) -> String {
    formater_f64(valeur)
}

// ---------------------------------------------------------------------------
// L'HISTORIQUE
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Entree {
    pub expression: String,
    pub resultat: String,
}

/// Le dernier calcul demandé — la page le reconnaît à `numero`, qui change à
/// chaque demande, même répétée.
#[derive(Clone, Debug, PartialEq)]
pub struct Dernier {
    pub numero: u64,
    pub expression: String,
    pub reponse: Result<String, String>,
}

/// Nombre de points d'une courbe, et nombre de courbes du graphique.
pub const POINTS_TRACE: usize = 601;
pub const COURBES_MAX: usize = 6;

/// Une courbe : `y[i]` est la valeur en `x[i]`.
#[derive(Clone, PartialEq)]
pub struct Courbe {
    pub expression: String,
    /// Abscisses des points (irrégulières : échantillonnage adaptatif).
    pub x: Vec<f64>,
    pub y: Vec<Option<f64>>,
    /// `i` : une asymptote verticale passe entre `y[i]` et `y[i+1]`.
    pub poles: Vec<usize>,
    pub erreur: Option<String>,
}

/// Le dernier tracé demandé — la page le reconnaît à `numero`.
#[derive(Clone, PartialEq)]
pub struct Trace {
    pub numero: u64,
    pub xmin: f64,
    pub xmax: f64,
    pub courbes: Vec<Courbe>,
}

/// Les points de chaque expression (au plus `COURBES_MAX`), sans toucher à aucun état : la calculatrice et l'applet
/// « Équations » tracent avec le même moteur.
pub fn courbes_de(angle: Angle, definitions: &Definitions, xmin: f64, xmax: f64, expressions: &[String]) -> Vec<Courbe> {
    expressions
        .iter()
        .map(|e| e.trim())
        .filter(|e| !e.is_empty())
        .take(COURBES_MAX)
        .map(|expression| {
            let resolue = match formule_de(expression, angle, definitions) {
                Some(formule) => formule,
                None => Ok(expression.to_string()),
            };
            match resolue.and_then(|e| echantillonner(&e, angle, definitions, xmin, xmax, POINTS_TRACE)) {
                Ok(e) => Courbe { expression: expression.to_string(), x: e.x, y: e.y, poles: e.poles, erreur: None },
                Err(erreur) => Courbe { expression: expression.to_string(), x: Vec::new(), y: Vec::new(), poles: Vec::new(), erreur: Some(erreur) },
            }
        })
        .collect()
}

/// ⚠️ SANS les points : `cef_calculatrice::push_state` formate `{c:?}` à chaque
/// image pour savoir si l'état a changé.
impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Trace#{}", self.numero)
    }
}

#[derive(Debug)]
pub struct Calculatrice {
    /// Le tracé en cours (non enregistré : il se redemande à l'ouverture).
    pub trace: Option<Trace>,
    /// Le plus récent en premier.
    pub historique: Vec<Entree>,
    pub angle: Angle,
    pub dernier: Option<Dernier>,
    /// La valeur de `ans` — le dernier résultat RÉUSSI, à pleine précision.
    pub ans: String,
    pub reglages: Reglages,
    /// Le fond du graphique : `None` = celui du thème, 0 à 11 = du blanc au noir (`courbes.js`).
    pub fond_graphe: Option<u8>,
    /// La zone de dessin des courbes est carrée.
    pub graphe_carre: bool,
    pub definitions: Definitions,
}

impl Default for Calculatrice {
    fn default() -> Self {
        Calculatrice {
            trace: None,
            historique: Vec::new(),
            angle: Angle::default(),
            dernier: None,
            ans: "0".into(),
            reglages: Reglages::nouveau(),
            fond_graphe: None,
            graphe_carre: false,
            definitions: Definitions::default(),
        }
    }
}

impl Calculatrice {
    /// Calcule `expression` ; un succès entre dans l'historique (sauf s'il
    /// répète exactement l'entrée la plus récente) et devient `ans`.
    pub fn calculer(&mut self, expression: &str) {
        let expression = expression.trim().to_string();
        let numero = self.dernier.as_ref().map_or(1, |d| d.numero + 1);
        let reponse = self.evaluer_ligne(&expression);
        if let Ok(resultat) = &reponse {
            let entree = Entree { expression: expression.clone(), resultat: resultat.clone() };
            if self.historique.first() != Some(&entree) {
                self.historique.insert(0, entree);
                self.historique.truncate(HISTORIQUE_MAX);
            }
        }
        self.dernier = Some(Dernier { numero, expression, reponse });
    }

    fn evaluer_ligne(&mut self, expression: &str) -> Result<String, String> {
        // ⭐ UNE CONVERSION (« 12 in en cm », voir `win32::conversion`) rend un
        // résultat SUIVI DE SON UNITÉ : `ans` en prend la valeur, pas le texte.
        let ans_f64 = evaluer_simple(&self.ans, self.angle, 0.0).unwrap_or(0.0);
        if let Some(conversion) = crate::win32::conversion::convertir(expression, self.angle, ans_f64) {
            let (valeur, texte) = conversion?;
            self.ans = format!("{valeur:e}");
            return Ok(texte);
        }
        let sortie = calculer_ligne(expression, self.angle, &self.ans, &self.reglages, &self.definitions)?;
        match sortie.definition {
            Some(Definition::Variable(nom, brut)) => {
                self.definitions.variables.insert(nom, brut);
                self.ans = sortie.brut;
            }
            Some(Definition::Fonction(nom, f)) => {
                self.definitions.fonctions.insert(nom, f);
            }
            // Une FORMULE (`diff(x^2; x)`) n'a pas de valeur : `ans` ne bouge pas.
            None if sortie.brut.is_empty() => {}
            None => self.ans = sortie.brut,
        }
        Ok(sortie.affichage)
    }

    /// Échantillonne chaque expression sur `[xmin ; xmax]`. Une FORMULE
    /// (`diff(x^2; x)`) est d'abord réduite, puis tracée.
    pub fn tracer(&mut self, xmin: f64, xmax: f64, expressions: &[String]) {
        let numero = self.trace.as_ref().map_or(1, |t| t.numero + 1);
        let courbes = courbes_de(self.angle, &self.definitions, xmin, xmax, expressions);
        self.trace = Some(Trace { numero, xmin, xmax, courbes });
    }

    pub fn supprimer(&mut self, index: usize) {
        if index < self.historique.len() {
            self.historique.remove(index);
        }
    }

    pub fn vider(&mut self) {
        self.historique.clear();
    }

    pub fn regler_chiffres(&mut self, chiffres: usize) {
        self.reglages.chiffres = borner_chiffres(chiffres);
    }

    pub fn oublier_variable(&mut self, nom: &str) {
        self.definitions.variables.remove(nom);
        self.definitions.fonctions.remove(nom);
    }

    /// Une variable rangée, écrite selon les réglages d'affichage.
    pub fn afficher_variable(&self, brut: &str) -> String {
        afficher_brut(brut, &self.reglages)
    }
}

fn depuis_toml(texte: &str) -> Calculatrice {
    let Ok(table) = texte.parse::<toml::Table>() else { return Calculatrice::default() };
    let texte_de = |cle: &str| table.get(cle).and_then(|v| v.as_str());
    let angle = texte_de("angle").and_then(Angle::depuis_nom).unwrap_or_default();
    let historique: Vec<Entree> = table
        .get("historique")
        .and_then(|v| v.as_array())
        .map(|entrees| {
            entrees
                .iter()
                .filter_map(|e| {
                    Some(Entree {
                        expression: e.get("expression")?.as_str()?.to_string(),
                        resultat: e.get("resultat")?.as_str()?.to_string(),
                    })
                })
                .take(HISTORIQUE_MAX)
                .collect()
        })
        .unwrap_or_default();
    let mut reglages = Reglages::nouveau();
    if let Some(c) = table.get("chiffres").and_then(|v| v.as_integer()).and_then(|c| usize::try_from(c).ok()) {
        reglages.chiffres = borner_chiffres(c);
    }
    reglages.notation = texte_de("notation").and_then(Notation::depuis_nom).unwrap_or_default();
    reglages.base = texte_de("base").and_then(Base::depuis_nom).unwrap_or_default();
    let mut definitions = Definitions::default();
    if let Some(variables) = table.get("variables").and_then(|v| v.as_table()) {
        for (nom, valeur) in variables {
            if let Some(brut) = valeur.as_str() {
                definitions.variables.insert(nom.clone(), brut.to_string());
            }
        }
    }
    if let Some(fonctions) = table.get("fonctions").and_then(|v| v.as_table()) {
        for (nom, f) in fonctions {
            let parametres = f.get("parametres").and_then(|p| p.as_str());
            let corps = f.get("corps").and_then(|c| c.as_str());
            if let (Some(parametres), Some(corps)) = (parametres, corps) {
                let parametres = parametres.split(';').filter(|p| !p.is_empty()).map(str::to_string).collect();
                definitions.fonctions.insert(nom.clone(), FonctionUtilisateur { parametres, corps: corps.to_string() });
            }
        }
    }
    let ans = texte_de("ans").unwrap_or("0").to_string();
    let fond_graphe = table.get("fond_graphe").and_then(|v| v.as_integer()).and_then(fond_valide);
    let graphe_carre = table.get("graphe_carre").and_then(|v| v.as_bool()).unwrap_or(false);
    Calculatrice { trace: None, historique, angle, dernier: None, ans, reglages, fond_graphe, graphe_carre, definitions }
}

/// Un numéro de nuance, ou rien.
pub fn fond_valide(n: i64) -> Option<u8> {
    u8::try_from(n).ok().filter(|n| *n < 12)
}

fn vers_toml(c: &Calculatrice) -> String {
    use toml::Value;
    let mut table = toml::Table::new();
    table.insert("angle".into(), Value::String(c.angle.nom().into()));
    table.insert("chiffres".into(), Value::Integer(c.reglages.chiffres as i64));
    table.insert("notation".into(), Value::String(c.reglages.notation.nom().into()));
    table.insert("base".into(), Value::String(c.reglages.base.nom().into()));
    table.insert("ans".into(), Value::String(c.ans.clone()));
    table.insert("graphe_carre".into(), Value::Boolean(c.graphe_carre));
    if let Some(n) = c.fond_graphe {
        table.insert("fond_graphe".into(), Value::Integer(n.into()));
    }
    let entrees = c
        .historique
        .iter()
        .map(|e| {
            let mut t = toml::Table::new();
            t.insert("expression".into(), Value::String(e.expression.clone()));
            t.insert("resultat".into(), Value::String(e.resultat.clone()));
            Value::Table(t)
        })
        .collect();
    table.insert("historique".into(), Value::Array(entrees));
    let variables = c.definitions.variables.iter().map(|(n, v)| (n.clone(), Value::String(v.clone()))).collect();
    table.insert("variables".into(), Value::Table(variables));
    let fonctions = c
        .definitions
        .fonctions
        .iter()
        .map(|(n, f)| {
            let mut t = toml::Table::new();
            t.insert("parametres".into(), Value::String(f.parametres.join(";")));
            t.insert("corps".into(), Value::String(f.corps.clone()));
            (n.clone(), Value::Table(t))
        })
        .collect();
    table.insert("fonctions".into(), Value::Table(fonctions));
    toml::to_string(&table).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// L'ÉTAT DE L'APPLICATION
// ---------------------------------------------------------------------------

thread_local! {
    static ETAT: RefCell<Calculatrice> = RefCell::new(Calculatrice::default());
}

/// Relit `calculatrice.toml` — une fois, au démarrage (voir `app::run`).
pub fn charger() {
    let texte = config::config_path(FICHIER).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    ETAT.with(|e| *e.borrow_mut() = depuis_toml(&texte));
}

fn enregistrer(c: &Calculatrice) {
    if !config::write_config_atomique(FICHIER, vers_toml(c)) {
        crate::diag!("[calculatrice] calculatrice.toml n'a pas pu être écrit");
    }
}

pub fn lire<R>(f: impl FnOnce(&Calculatrice) -> R) -> R {
    ETAT.with(|e| f(&e.borrow()))
}

/// Modifie l'état SANS l'enregistrer — le tracé change à chaque déplacement de
/// la souris, et n'a rien à faire dans `calculatrice.toml`.
pub fn modifier_sans_enregistrer<R>(f: impl FnOnce(&mut Calculatrice) -> R) -> R {
    ETAT.with(|e| f(&mut e.borrow_mut()))
}

/// Modifie l'état PUIS l'enregistre — le seul chemin d'écriture.
pub fn modifier<R>(f: impl FnOnce(&mut Calculatrice) -> R) -> R {
    ETAT.with(|e| {
        let mut c = e.borrow_mut();
        let r = f(&mut c);
        enregistrer(&c);
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(texte: &str) -> Result<String, String> {
        let mut c = Calculatrice::default();
        c.evaluer_ligne(texte)
    }

    fn calc_rad(texte: &str) -> Result<String, String> {
        let mut c = Calculatrice { angle: Angle::Radians, ..Default::default() };
        c.evaluer_ligne(texte)
    }

    #[test]
    fn les_quatre_operations_respectent_les_priorites() {
        assert_eq!(calc("2+3*4"), Ok("14".into()));
        assert_eq!(calc("(2+3)*4"), Ok("20".into()));
        assert_eq!(calc("10-4-3"), Ok("3".into()));
        assert_eq!(calc("100/10/5"), Ok("2".into()));
        assert_eq!(calc("7 × 6 ÷ 2 − 1"), Ok("20".into()));
    }

    #[test]
    fn la_virgule_et_le_point_sont_decimaux_et_l_affichage_rend_la_virgule() {
        assert_eq!(calc("1,5+1.25"), Ok("2,75".into()));
        assert_eq!(calc("0,1+0,2"), Ok("0,3".into()), "l'arrondi efface l'erreur binaire");
        assert_eq!(calc(",5*2"), Ok("1".into()));
        assert!(calc("1,2,3").is_err());
    }

    #[test]
    fn la_haute_precision_donne_vingt_chiffres() {
        assert_eq!(calc("1/3"), Ok("0,33333333333333333333".into()));
        assert_eq!(calc("√2"), Ok("1,4142135623730950488".into()));
        assert_eq!(calc("2^100"), Ok("1,2676506002282294015e30".into()));
        assert_eq!(calc("2^40"), Ok("1099511627776".into()), "un entier court reste exact");
        assert_eq!(calc("π"), Ok("3,1415926535897932385".into()));
    }

    #[test]
    fn puissance_signe_et_suffixes() {
        assert_eq!(calc("-2^2"), Ok("-4".into()), "le signe unaire passe APRÈS la puissance");
        assert_eq!(calc("2^3^2"), Ok("512".into()), "la puissance est associative à droite");
        assert_eq!(calc("2^-1"), Ok("0,5".into()));
        assert_eq!(calc("5!"), Ok("120".into()));
        assert_eq!(calc("3²+4²"), Ok("25".into()));
        assert_eq!(calc("√16+√(9)"), Ok("7".into()));
    }

    #[test]
    fn le_pourcentage_suit_la_convention_des_calculatrices() {
        assert_eq!(calc("200+10%"), Ok("220".into()));
        assert_eq!(calc("200-25%"), Ok("150".into()));
        assert_eq!(calc("50%"), Ok("0,5".into()));
        assert_eq!(calc("200*10%"), Ok("20".into()));
    }

    #[test]
    fn multiplication_implicite_constantes_et_fonctions() {
        assert_eq!(calc("2π"), Ok("6,2831853071795864769".into()));
        assert_eq!(calc("3(1+1)"), Ok("6".into()));
        assert_eq!(calc("(1+1)(2+2)"), Ok("8".into()));
        assert_eq!(calc("sin(30)"), Ok("0,5".into()), "degrés par défaut");
        assert_eq!(calc("2 cos 60"), Ok("1".into()));
        assert_eq!(calc("sin 180"), Ok("0".into()));
        assert_eq!(calc("sin -30"), Ok("-0,5".into()), "un signe en tête appartient à l'argument");
        assert_eq!(calc_rad("sin(pi)"), Ok("0".into()));
        assert_eq!(calc("log(1000)+ln(e)"), Ok("4".into()));
        assert_eq!(calc("abs(-3)"), Ok("3".into()));
        assert_eq!(calc("acos(0)"), Ok("90".into()));
        assert_eq!(calc_rad("sin(pi/2)"), Ok("1".into()));
        assert_eq!(calc("sin(30)^2"), Ok("0,25".into()), "la parenthèse ferme l'appel");
    }

    #[test]
    fn un_exposant_se_distingue_de_la_constante_e() {
        assert_eq!(calc("1,5e3"), Ok("1500".into()));
        assert_eq!(calc("2e-3"), Ok("0,002".into()));
        assert_eq!(calc("2e"), Ok("5,4365636569180904707".into()));
    }

    #[test]
    fn ans_vaut_le_dernier_resultat_a_pleine_precision() {
        let mut c = Calculatrice::default();
        c.calculer("1/3");
        c.calculer("ans*3");
        assert_eq!(c.historique[0].resultat, "1", "ans garde plus de chiffres que l'affichage");
    }

    #[test]
    fn une_parenthese_ouverte_en_fin_est_fermee_d_office() {
        assert_eq!(calc("2*(3+4"), Ok("14".into()));
        assert_eq!(calc("√(2+2"), Ok("2".into()));
        assert_eq!(calc("max(1;5;3"), Ok("5".into()));
    }

    #[test]
    fn les_erreurs_sont_nommees() {
        assert_eq!(calc("1/0"), Err("division par zéro".into()));
        assert_eq!(calc("√-4"), Err("racine d'un nombre négatif".into()));
        assert_eq!(calc("ln(0)"), Err("logarithme d'un nombre ≤ 0".into()));
        assert_eq!(calc("tan(90)"), Err("tangente non définie".into()));
        assert_eq!(calc("2,5!"), Err("factorielle d'un entier positif seulement".into()));
        assert_eq!(calc("10001!"), Err("nombre trop grand".into()));
        assert_eq!(calc("2+"), Err("expression incomplète".into()));
        assert_eq!(calc("2)"), Err("parenthèse fermante en trop".into()));
        assert_eq!(calc(""), Err("expression vide".into()));
        assert_eq!(calc("2$3"), Err("caractère inattendu : « $ »".into()));
        assert_eq!(calc("truc(2)"), Err("nom inconnu : « truc »".into()));
        assert_eq!(calc("gcd(1;2;"), Err("expression incomplète".into()), "un argument manque après le « ; »");
        assert!(calc("sin(1;2)").is_err());
    }

    #[test]
    fn les_fonctions_a_plusieurs_arguments_se_separent_par_point_virgule() {
        assert_eq!(calc("gcd(12;18)"), Ok("6".into()));
        assert_eq!(calc("round(3,14159;2)"), Ok("3,14".into()), "la virgule reste décimale");
        assert_eq!(calc("average(1;2;3;4)"), Ok("2,5".into()));
        assert_eq!(calc("2*max(3;4)+1"), Ok("9".into()));
        assert_eq!(calc("binomial(5;2)"), Ok("10".into()));
    }

    #[test]
    fn les_bases_et_les_operations_sur_les_bits() {
        assert_eq!(calc("0xFF"), Ok("255".into()));
        assert_eq!(calc("0b1010+0o17"), Ok("25".into()));
        assert_eq!(calc("12 and 10"), Ok("8".into()));
        assert_eq!(calc("12 | 3"), Ok("15".into()));
        assert_eq!(calc("5 xor 1"), Ok("4".into()));
        assert_eq!(calc("1 << 4"), Ok("16".into()));
        assert_eq!(calc("256 shr 4"), Ok("16".into()));
        assert_eq!(calc("17 mod 5"), Ok("2".into()));
        assert_eq!(calc("1+2 and 3"), Ok("3".into()), "les bits passent APRÈS l'addition");
        assert!(calc("1,5 and 1").is_err());
    }

    #[test]
    fn l_affichage_en_base_et_en_notation() {
        let mut c = Calculatrice::default();
        c.reglages.base = Base::Hexa;
        assert_eq!(c.evaluer_ligne("255"), Ok("0xFF".into()));
        assert_eq!(c.evaluer_ligne("0xFF+1"), Ok("0x100".into()), "un résultat affiché se relit");
        c.reglages.base = Base::Decimale;
        c.reglages.notation = Notation::Scientifique;
        assert_eq!(c.evaluer_ligne("12345"), Ok("1,2345e4".into()));
        c.reglages.notation = Notation::Ingenieur;
        assert_eq!(c.evaluer_ligne("12345"), Ok("12,345e3".into()));
        c.reglages.notation = Notation::Auto;
        c.regler_chiffres(5);
        assert_eq!(c.evaluer_ligne("1/3"), Ok("0,333333".into()), "6 chiffres au minimum");
    }

    #[test]
    fn les_variables_et_les_fonctions_de_l_utilisateur() {
        let mut c = Calculatrice::default();
        assert_eq!(c.evaluer_ligne("x = 5"), Ok("5".into()));
        assert_eq!(c.evaluer_ligne("x^2+1"), Ok("26".into()));
        assert_eq!(c.evaluer_ligne("f(a) = a^2 + x"), Ok("f(a) = a^2 + x".into()));
        assert_eq!(c.evaluer_ligne("f(3)"), Ok("14".into()));
        assert_eq!(c.evaluer_ligne("g(a;b) = f(a)*b"), Ok("g(a ; b) = f(a)*b".into()));
        assert_eq!(c.evaluer_ligne("g(2;10)"), Ok("90".into()));
        assert!(c.evaluer_ligne("f(1;2)").is_err(), "mauvais nombre d'arguments");
        assert!(c.evaluer_ligne("sin = 3").is_err());
        assert!(c.evaluer_ligne("pi = 3").is_err());
        assert!(c.evaluer_ligne("f = 3").is_err(), "f est déjà une fonction");
        assert_eq!(c.evaluer_ligne("r(n) = r(n)"), Ok("r(n) = r(n)".into()));
        assert_eq!(c.evaluer_ligne("r(1)"), Err("« r » s'appelle sans fin".into()));
        c.oublier_variable("x");
        assert_eq!(c.evaluer_ligne("x"), Err("nom inconnu : « x »".into()));
    }

    #[test]
    fn les_constantes_scientifiques() {
        assert_eq!(calc("lumiere"), Ok("299792458".into()));
        assert_eq!(calc("phi"), Ok("1,6180339887498948482".into()));
        assert_eq!(calc("avogadro*2"), Ok("1,204428152e24".into()));
    }

    #[test]
    fn grades_et_tours() {
        let mut c = Calculatrice { angle: Angle::Grades, ..Default::default() };
        assert_eq!(c.evaluer_ligne("sin(100)"), Ok("1".into()));
        c.angle = Angle::Tours;
        assert_eq!(c.evaluer_ligne("cos(0,5)"), Ok("-1".into()));
        assert_eq!(c.evaluer_ligne("asin(1)"), Ok("0,25".into()));
    }

    #[test]
    fn les_nombres_complexes() {
        assert_eq!(calc("3+4j"), Ok("3+4j".into()));
        assert_eq!(calc("(3+4j)*(1-2j)"), Ok("11-2j".into()));
        assert_eq!(calc("(3+4j)/(1-2j)"), Ok("-1+2j".into()));
        assert_eq!(calc("j^2"), Ok("-1".into()));
        assert_eq!(calc("2i"), Ok("2j".into()), "i et j sont la même unité");
        assert_eq!(calc("abs(3+4j)"), Ok("5".into()));
        assert_eq!(calc("re(3+4j)+im(3+4j)"), Ok("7".into()));
        assert_eq!(calc("conj(3+4j)"), Ok("3-4j".into()));
        assert_eq!(calc("sqrt(-4+0j)"), Ok("2j".into()));
        assert_eq!(calc("sqrt(-4)"), Err("racine d'un nombre négatif".into()), "un calcul réel reste réel");
        assert_eq!(calc("(1+j)^8"), Ok("16".into()));
        assert_eq!(calc("exp(j*π)"), Ok("-1".into()), "Euler");
        assert_eq!(calc("arg(j)"), Ok("90".into()));
        assert!(calc("gcd(3+j;2)").is_err());
        assert!(calc("5! + j!").is_err());
        assert!(calc("(3+j) and 1").is_err());
    }

    #[test]
    fn un_complexe_se_garde_dans_ans_et_les_variables() {
        let mut c = Calculatrice::default();
        c.calculer("z = 1/3+2j");
        assert_eq!(c.evaluer_ligne("z*3"), Ok("1+6j".into()));
        c.calculer("z");
        c.calculer("ans*j");
        assert_eq!(c.historique[0].resultat, "-2+0,33333333333333333333j", "ans garde la pleine précision d'un complexe");
        let relu = depuis_toml(&vers_toml(&c));
        assert_eq!(relu.definitions, c.definitions);
        assert!(evaluer("1+j", Angle::Degres, 0.0).is_err(), "les appelants en f64 refusent un complexe");
        assert!(calc("j = 3").is_err(), "j est réservé");
    }

    #[test]
    fn derivee_et_integrale_numeriques() {
        assert_eq!(calc("diff(x^2; x; 3)"), Ok("6".into()));
        assert_eq!(calc("derive(x^3 + 2x; x; 2)"), Ok("14".into()));
        assert_eq!(calc("diff(exp(x); x; 1)"), Ok("2,7182818284590452354".into()));
        assert_eq!(calc("diff(sin(x); x; 0)"), Ok("0,017453292519943295769".into()), "en degrés, d/dx sin(x°) = π/180");
        assert_eq!(calc_rad("diff(sin(x); x; 0)"), Ok("1".into()));
        assert_eq!(calc("integral(x^2; x; 0; 3)"), Ok("9".into()));
        assert_eq!(calc_rad("integral(sin(x); x; 0; π)"), Ok("2".into()));
        assert_eq!(calc("integrale(1/x; x; 1; e)"), Ok("1".into()));
        assert_eq!(calc("integral(x; x; 3; 0)"), Ok("-4,5".into()));
        assert_eq!(calc("2*integral(x; x; 0; 2)+1"), Ok("5".into()));
        assert_eq!(calc("integral(integral(x*y; y; 0; 2); x; 0; 3)"), Ok("9".into()), "intégrale double");
        assert!(calc("integral(1/x; x; 0; 1)").is_err());
        assert!(calc("diff(x^2; 3; 3)").is_err(), "le deuxième argument est un nom");
        assert!(calc("1+diff(x^2; x)").is_err(), "une formule ne se mêle pas à un calcul");
        assert!(calc("diff(x^2)").is_err());
    }

    #[test]
    fn la_derivee_utilise_les_fonctions_et_variables_de_l_utilisateur() {
        let mut c = Calculatrice::default();
        c.calculer("a = 5");
        c.calculer("f(t) = a*t^2");
        assert_eq!(c.evaluer_ligne("diff(f(x); x; 3)"), Ok("30".into()));
        assert_eq!(c.evaluer_ligne("g(m) = diff(m^3; m; 2)"), Ok("g(m) = diff(m^3; m; 2)".into()));
        assert_eq!(c.evaluer_ligne("g(0)"), Ok("12".into()));
        assert_eq!(c.evaluer_ligne("h(k) = integral(k*x; x; 0; 2)"), Ok("h(k) = integral(k*x; x; 0; 2)".into()));
        assert_eq!(c.evaluer_ligne("h(5)"), Ok("10".into()), "un paramètre reste visible dans l'intégrale");
    }

    #[test]
    fn le_calcul_symbolique_rend_une_formule_et_laisse_ans_en_paix() {
        let mut c = Calculatrice { angle: Angle::Radians, ..Default::default() };
        c.calculer("6*7");
        assert_eq!(c.evaluer_ligne("diff(x^2; x)"), Ok("2x".into()));
        assert_eq!(c.evaluer_ligne("derive(sin(x)*x; x)"), Ok("x*cos(x) + sin(x)".into()));
        assert_eq!(c.evaluer_ligne("integral(3x^2; x)"), Ok("x^3".into()));
        assert_eq!(c.evaluer_ligne("integrale(1/x; x)"), Ok("ln(abs(x))".into()));
        assert_eq!(c.evaluer_ligne("ans"), Ok("42".into()), "une formule ne remplace pas ans");
        assert_eq!(c.evaluer_ligne("diff(x^2; x; 3)"), Ok("6".into()), "trois arguments : la valeur en un point");
        assert!(c.evaluer_ligne("diff(sin(x)/x; 3; 1)").is_err());
        assert!(c.evaluer_ligne("integral(sin(x)/x; x)").is_err());
        assert!(c.evaluer_ligne("diff(x^2; 2)").is_err(), "le deuxième argument est un nom");
        assert!(c.evaluer_ligne("2*diff(x^2; x)").is_err(), "une formule est seule sur sa ligne");
    }

    #[test]
    fn le_trace_echantillonne_les_courbes() {
        let mut c = Calculatrice { angle: Angle::Radians, ..Default::default() };
        c.calculer("f(t) = t^2 + 1");
        c.tracer(-2.0, 2.0, &["x^2".into(), "1/x".into(), "f(x)".into(), "  ".into(), "sin(x)".into()]);
        let t = c.trace.as_ref().unwrap();
        assert_eq!((t.numero, t.courbes.len()), (1, 4), "les expressions vides sont ignorées");
        // Valeur de la courbe `k` au point d'abscisse `x` (les abscisses sont irrégulières).
        let en = |k: usize, x: f64| {
            let c = &t.courbes[k];
            c.x.iter().position(|&v| (v - x).abs() < 1e-9).map(|i| c.y[i])
        };
        assert_eq!(en(0, -2.0), Some(Some(4.0)));
        assert_eq!(en(0, 0.0), Some(Some(0.0)));
        assert_eq!(en(1, 0.0), Some(None), "1/x n'est pas défini en 0");
        assert_eq!(en(2, 2.0), Some(Some(5.0)), "une fonction de l'utilisateur se trace");
        assert_eq!(t.courbes[0].x.len(), POINTS_TRACE, "x² est lisse : pas de raffinement");
        assert!(t.courbes[1].x.windows(2).all(|w| w[0] < w[1]), "abscisses croissantes");
        assert_eq!(t.courbes[1].poles.len(), 1, "1/x : une asymptote");
        let i = t.courbes[1].poles[0];
        assert!(t.courbes[1].x[i] < 0.0 && t.courbes[1].x[i + 1] >= 0.0, "…de part et d'autre de 0");
        assert!(t.courbes[0].poles.is_empty() && t.courbes[2].poles.is_empty(), "x² et f n'ont pas de pôle");
        c.tracer(0.0, 1.0, &["truc(x)".into()]);
        let t = c.trace.as_ref().unwrap();
        assert_eq!(t.numero, 2);
        assert_eq!(t.courbes[0].erreur.as_deref(), Some("nom inconnu : « truc »"));
        c.tracer(0.0, 1.0, &["x+j".into()]);
        assert!(c.trace.as_ref().unwrap().courbes[0].erreur.is_some(), "un complexe ne se trace pas");
    }

    #[test]
    fn les_poles_se_detectent_a_toute_echelle_de_zoom() {
        let mut c = Calculatrice { angle: Angle::Degres, ..Default::default() };
        // tan en degrés : pôles à 90 + 180k. Sur [−360 ; 360] : −270, −90, 90, 270.
        c.tracer(-360.0, 360.0, &["tan(x)".into(), "sin(x)".into(), "1/(x-1)".into()]);
        let t = c.trace.as_ref().unwrap();
        assert_eq!(t.courbes[0].poles.len(), 4, "quatre pôles de tan");
        assert!(t.courbes[1].poles.is_empty(), "les zéros de sin ne sont pas des pôles");
        assert_eq!(t.courbes[2].poles.len(), 1);
        // Zoom très serré sur un pôle, puis très large : le résultat reste juste.
        c.tracer(89.99, 90.01, &["tan(x)".into()]);
        assert_eq!(c.trace.as_ref().unwrap().courbes[0].poles.len(), 1);
        c.tracer(-18000.0, 18000.0, &["tan(x)".into()]);
        assert!(c.trace.as_ref().unwrap().courbes[0].poles.len() >= 100, "beaucoup de pôles, tous repérés");
        c.tracer(0.0, 3.0, &["tan(x)".into()]);
        assert!(c.trace.as_ref().unwrap().courbes[0].poles.is_empty(), "pas de pôle dans [0 ; 3]°");
    }

    #[test]
    fn six_courbes_au_plus() {
        let mut c = Calculatrice::default();
        let huit: Vec<String> = (1..=8).map(|k| format!("{k}x")).collect();
        c.tracer(0.0, 1.0, &huit);
        assert_eq!(c.trace.as_ref().unwrap().courbes.len(), COURBES_MAX);
        assert_eq!(COURBES_MAX, 6);
    }

    #[test]
    fn une_courbe_qui_oscille_plus_vite_que_la_grille_est_raffinee() {
        let mut c = Calculatrice { angle: Angle::Degres, ..Default::default() };
        c.tracer(-360.0, 360.0, &["tan(x^2)".into(), "sin(x)".into()]);
        let t = c.trace.as_ref().unwrap();
        let (rapide, lente) = (&t.courbes[0], &t.courbes[1]);
        assert!(rapide.x.len() > POINTS_TRACE * 2, "tan(x²) est raffinée : {} points", rapide.x.len());
        assert!(rapide.x.len() <= 4000, "plafond de points");
        assert!(rapide.x.windows(2).all(|w| w[0] < w[1]), "abscisses croissantes");
        assert_eq!((rapide.x.len(), rapide.y.len()), (rapide.x.len(), rapide.x.len()));
        assert_eq!(lente.x.len(), POINTS_TRACE, "sin(x) n'a pas besoin de raffinement");
    }

    #[test]
    fn une_formule_se_trace_apres_reduction() {
        let mut c = Calculatrice { angle: Angle::Radians, ..Default::default() };
        c.tracer(0.0, 3.0, &["diff(x^2; x)".into(), "integral(x; x)".into()]);
        let t = c.trace.as_ref().unwrap();
        assert_eq!(t.courbes[0].y.last(), Some(&Some(6.0)), "d/dx x² = 2x vaut 6 en 3");
        assert_eq!(t.courbes[1].y.last(), Some(&Some(4.5)), "∫x = x²/2 vaut 4,5 en 3");
        assert_eq!(c.historique.len(), 0, "le tracé n'écrit pas dans l'historique");
        assert_eq!(format!("{:?}", c.trace.as_ref().unwrap()), "Trace#1", "le Debug ne liste pas les points");
    }

    #[test]
    fn le_format_f64_se_relit_tel_quel() {
        for valeur in [0.0, -0.0, 1.0 / 3.0, -2.5, 1e20, 1.5e-12, 123_456_789.125, 1e15] {
            let texte = formater(valeur);
            let relu = evaluer(&texte, Angle::Degres, 0.0).unwrap();
            assert_eq!(formater(relu), texte, "{valeur} → {texte}");
        }
        assert_eq!(formater(-0.0), "0");
        assert_eq!(formater(1e20), "1e20");
        assert_eq!(formater(1.5e-12), "1,5e-12");
        assert_eq!(formater(1.0 / 3.0), "0,333333333333");
        assert_eq!(evaluer("ans*2", Angle::Degres, 21.0), Ok(42.0));
    }

    #[test]
    fn l_historique_garde_les_succes_sans_repeter_le_plus_recent() {
        let mut c = Calculatrice::default();
        c.calculer("2+2");
        c.calculer("2+2");
        c.calculer("1/0");
        c.calculer("ans*10");
        assert_eq!(
            c.historique,
            vec![
                Entree { expression: "ans*10".into(), resultat: "40".into() },
                Entree { expression: "2+2".into(), resultat: "4".into() },
            ]
        );
        let dernier = c.dernier.as_ref().unwrap();
        assert_eq!(dernier.numero, 4, "chaque demande a son numéro, même répétée");
        assert_eq!(dernier.reponse, Ok("40".into()));
        c.supprimer(0);
        c.supprimer(9);
        assert_eq!(c.historique.len(), 1);
        c.vider();
        assert!(c.historique.is_empty());
    }

    #[test]
    fn l_historique_est_borne() {
        let mut c = Calculatrice::default();
        for k in 0..HISTORIQUE_MAX + 5 {
            c.calculer(&format!("{k}+1"));
        }
        assert_eq!(c.historique.len(), HISTORIQUE_MAX);
        assert_eq!(c.historique[0].expression, format!("{}+1", HISTORIQUE_MAX + 4));
    }

    #[test]
    fn le_toml_fait_l_aller_retour() {
        let mut c = Calculatrice { angle: Angle::Radians, ..Default::default() };
        c.regler_chiffres(30);
        c.reglages.notation = Notation::Ingenieur;
        c.reglages.base = Base::Hexa;
        c.fond_graphe = Some(8);
        c.graphe_carre = true;
        c.calculer("v = 1/3");
        c.calculer("h(t) = t*v");
        c.calculer("6*7");
        let relu = depuis_toml(&vers_toml(&c));
        assert_eq!(relu.historique, c.historique);
        assert_eq!(relu.angle, Angle::Radians);
        assert_eq!(relu.reglages.chiffres, 30);
        assert_eq!(relu.reglages.notation, Notation::Ingenieur);
        assert_eq!(relu.reglages.base, Base::Hexa);
        assert_eq!(relu.fond_graphe, Some(8));
        assert!(relu.graphe_carre);
        assert_eq!((fond_valide(-1), fond_valide(11), fond_valide(12)), (None, Some(11), None));
        assert_eq!(relu.definitions, c.definitions);
        assert_eq!(relu.ans, c.ans);
        assert!(depuis_toml("n'importe quoi").historique.is_empty());
    }
}
