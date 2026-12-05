//! **LE REMAPPAGE DE TOUCHES — LE MOTEUR PUR** (lot 1, 2026-12-04). Aucun appel Win32 ici : le
//! moteur reçoit « cette touche est montée/descendue » et rend « avale-la, et envoie ceci ». Le
//! crochet (lot 2) n'est qu'un tuyau autour de lui, donc TOUT ce qui peut coincer un clavier se
//! teste sans toucher aux touches de l'utilisateur.
//!
//! # Les garanties que les tests tiennent
//! * ⛔ **Pas de touche collée** : quand une source est relâchée, on relâche EXACTEMENT les cibles
//!   qu'on avait pressées pour elle (table `tenues`), même si les règles ont changé entre-temps ou
//!   si le remappage a été coupé. `desactiver` relâche tout ce qui est tenu.
//! * ⛔ **La combinaison de secours passe AVANT toute règle** et se lit sur les touches PHYSIQUES
//!   (suivies même quand on les remappe) : elle coupe le moteur et relâche tout.
//! * **Rien d'autre que ce qui est dans une règle n'est avalé.** Une touche sans règle passe.
//! * ⛔ **Les clics gauche et droit** (`ClicGauche`, `ClicDroit`) ne se programment QUE dans un
//!   programme choisi (`Portee::Dans`, jamais dans NeuraDesk) : une règle globale pourrait vous
//!   couper la souris (`Regle::verifier`, appliqué à la lecture, à la saisie ET au chargement dans
//!   le moteur).
//!
//! Les touches sont désignées par leur **code virtuel** tel que le crochet bas niveau le donne
//! (gauche/droite distingués : `LCtrl` ≠ `RCtrl`). « Ctrl », « Maj », « Alt » et « Win » seuls
//! désignent la touche GAUCHE.

use std::collections::{HashMap, HashSet};

use crate::win32::remappage_sequence::{valider_sequence, Etape, Execution};

/// Un bouton de souris remappable. ⛔ `Gauche` et `Droit` ne se programment que dans un programme
/// choisi (voir l'en-tête du module).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bouton {
    Milieu,
    X1,
    X2,
    Gauche,
    Droit,
}

impl Bouton {
    /// Les deux boutons dont une règle globale couperait la souris.
    pub fn est_principal(self) -> bool {
        matches!(self, Bouton::Gauche | Bouton::Droit)
    }
}

impl Touche {
    /// Le clic gauche ou droit ?
    pub fn est_clic_principal(self) -> bool {
        matches!(self, Touche::Souris(b) if b.est_principal())
    }
}

/// Le programme où l'on ne programme JAMAIS un clic : NeuraDesk lui-même (les Réglages ne
/// seraient plus cliquables pour défaire la règle).
pub const PROGRAMME_INTERDIT_AU_CLIC: &str = "neuradesk.exe";

/// Une entrée physique ou synthétique : une touche du clavier (code virtuel) ou un bouton.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Touche {
    Clavier(u16),
    Souris(Bouton),
}

/// Les noms de touches, le **canonique en premier** pour chaque code (celui qu'on réécrit).
const NOMS: &[(&str, u16)] = &[
    ("Échap", 0x1B), ("Esc", 0x1B), ("Tab", 0x09), ("VerrMaj", 0x14), ("CapsLock", 0x14),
    ("Espace", 0x20), ("Space", 0x20), ("Entrée", 0x0D), ("Enter", 0x0D), ("Retour", 0x08), ("Backspace", 0x08),
    ("Suppr", 0x2E), ("Delete", 0x2E), ("Inser", 0x2D), ("Insert", 0x2D),
    ("Début", 0x24), ("Home", 0x24), ("Fin", 0x23), ("End", 0x23),
    ("PageHaut", 0x21), ("PageUp", 0x21), ("PageBas", 0x22), ("PageDown", 0x22),
    ("Gauche", 0x25), ("Left", 0x25), ("Haut", 0x26), ("Up", 0x26), ("Droite", 0x27), ("Right", 0x27), ("Bas", 0x28), ("Down", 0x28),
    ("LCtrl", 0xA2), ("Ctrl", 0xA2), ("RCtrl", 0xA3), ("LMaj", 0xA0), ("LShift", 0xA0), ("Maj", 0xA0), ("Shift", 0xA0),
    ("RMaj", 0xA1), ("RShift", 0xA1), ("LAlt", 0xA4), ("Alt", 0xA4), ("RAlt", 0xA5), ("AltGr", 0xA5),
    ("LWin", 0x5B), ("Win", 0x5B), ("RWin", 0x5C), ("Menu", 0x5D),
    ("Pause", 0x13), ("ImprÉcran", 0x2C), ("PrintScreen", 0x2C), ("VerrNum", 0x90), ("NumLock", 0x90),
    ("ArrêtDéfil", 0x91), ("ScrollLock", 0x91),
    ("VolumePlus", 0xAF), ("VolumeUp", 0xAF), ("VolumeMoins", 0xAE), ("VolumeDown", 0xAE), ("Muet", 0xAD), ("Mute", 0xAD),
    ("MédiaLecture", 0xB3), ("MediaPlay", 0xB3), ("MédiaSuivant", 0xB0), ("MediaNext", 0xB0),
    ("MédiaPrécédent", 0xB1), ("MediaPrev", 0xB1), ("MédiaStop", 0xB2), ("MediaStop", 0xB2),
];

/// Les touches qui, tenues ensemble, coupent le remappage : Ctrl + Maj + Alt + Échap. Un groupe =
/// « l'une ou l'autre » (gauche ou droite).
const SECOURS: &[&[u16]] = &[&[0xA2, 0xA3], &[0xA0, 0xA1], &[0xA4, 0xA5], &[0x1B]];

impl Touche {
    /// Le nom écrit dans les fichiers. Un code sans nom s'écrit `VK3F` (relu par `depuis_nom`).
    pub fn nom(self) -> String {
        match self {
            Touche::Souris(Bouton::Milieu) => "Milieu".to_string(),
            Touche::Souris(Bouton::X1) => "X1".to_string(),
            Touche::Souris(Bouton::X2) => "X2".to_string(),
            Touche::Souris(Bouton::Gauche) => "ClicGauche".to_string(),
            Touche::Souris(Bouton::Droit) => "ClicDroit".to_string(),
            Touche::Clavier(vk) => nom_clavier(vk),
        }
    }

    /// Lit un nom (casse et accents indifférents pour les noms de la table). Rend `None` pour tout
    /// ce qui n'est pas reconnu. ⛔ `Gauche`/`Droite` seuls sont les FLÈCHES : le clic s'écrit
    /// `ClicGauche`/`ClicDroit` (ou `LButton`/`RButton`).
    pub fn depuis_nom(texte: &str) -> Option<Touche> {
        let t = texte.trim();
        match t.to_lowercase().as_str() {
            "milieu" | "molette" | "middle" => return Some(Touche::Souris(Bouton::Milieu)),
            "x1" | "précédent" | "back" => return Some(Touche::Souris(Bouton::X1)),
            "x2" | "suivant" | "forward" => return Some(Touche::Souris(Bouton::X2)),
            "clicgauche" | "lbutton" | "buttonleft" => return Some(Touche::Souris(Bouton::Gauche)),
            "clicdroit" | "rbutton" | "buttonright" => return Some(Touche::Souris(Bouton::Droit)),
            _ => {}
        }
        if let Some(vk) = nom_vers_code(t) {
            return Some(Touche::Clavier(vk));
        }
        None
    }
}

fn nom_clavier(vk: u16) -> String {
    if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        return (vk as u8 as char).to_string();
    }
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x6F);
    }
    if (0x60..=0x69).contains(&vk) {
        return format!("Pav{}", vk - 0x60);
    }
    NOMS.iter().find(|(_, c)| *c == vk).map_or_else(|| format!("VK{vk:02X}"), |(n, _)| (*n).to_string())
}

fn nom_vers_code(t: &str) -> Option<u16> {
    let bas = t.to_lowercase();
    let mut car = bas.chars();
    if let (Some(c), None) = (car.next(), car.next()) {
        if c.is_ascii_lowercase() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    if let Some(n) = bas.strip_prefix('f').and_then(|r| r.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    if let Some(n) = bas.strip_prefix("pav").and_then(|r| r.parse::<u16>().ok()) {
        return (n <= 9).then_some(0x60 + n);
    }
    if let Some(hex) = bas.strip_prefix("vk") {
        return u16::from_str_radix(hex, 16).ok().filter(|v| (1..=0xFE).contains(v));
    }
    NOMS.iter().find(|(n, _)| n.to_lowercase() == bas).map(|(_, c)| *c)
}

/// Lit « Ctrl+Maj+T » : une ou plusieurs touches séparées par `+`. `None` si une partie est
/// inconnue ou si la liste est vide.
pub fn lire_combinaison(texte: &str) -> Option<Vec<Touche>> {
    let parties: Vec<Touche> = texte.split('+').map(Touche::depuis_nom).collect::<Option<_>>()?;
    (!parties.is_empty()).then_some(parties)
}

/// Écrit une combinaison comme `lire_combinaison` la relit.
pub fn ecrire_combinaison(touches: &[Touche]) -> String {
    touches.iter().map(|t| t.nom()).collect::<Vec<_>>().join("+")
}

/// ⭐ **OÙ UNE RÈGLE S'APPLIQUE** (lot 4, 2026-12-04) : partout, seulement dans un programme, ou
/// partout SAUF dans un programme. Le programme est le nom de son exécutable, en minuscules et
/// terminé par `.exe` (`code.exe`) — voir `nom_de_programme`.
///
/// ⛔ **EN CAS DE DOUTE, ELLE NE S'APPLIQUE PAS** : si le programme au premier plan est inconnu
/// (fenêtre lancée en administrateur, processus protégé), seules les règles « partout » jouent.
/// Une règle « sauf dans le jeu » ne doit jamais tomber dans le jeu parce qu'on n'a pas su le lire.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Portee {
    #[default]
    Partout,
    Dans(String),
    Sauf(String),
}

/// Réduit un nom de programme à sa forme canonique : le nom du fichier seul (un chemin complet est
/// accepté), en minuscules, terminé par `.exe`. `None` si rien d'utilisable. PUR.
pub fn nom_de_programme(texte: &str) -> Option<String> {
    let fichier = texte.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    let base = fichier.strip_suffix(".exe").unwrap_or(&fichier);
    let valide = !base.is_empty()
        && base.chars().count() <= 64
        && !base.chars().any(|c| c.is_control() || ":*?\"<>|".contains(c))
        && base != "."
        && base != "..";
    valide.then(|| format!("{base}.exe"))
}

impl Portee {
    /// Lit les deux champs d'une règle (`dans`, `sauf`). Les deux ensemble n'ont pas de sens. PUR.
    pub fn lire(dans: Option<&str>, sauf: Option<&str>) -> Result<Portee, String> {
        let nom = |t: &str| nom_de_programme(t).ok_or_else(|| format!("programme invalide « {t} »"));
        match (dans, sauf) {
            (Some(_), Some(_)) => Err("« dans » et « sauf » ensemble n'ont pas de sens".to_string()),
            (Some(d), None) => Ok(Portee::Dans(nom(d)?)),
            (None, Some(x)) => Ok(Portee::Sauf(nom(x)?)),
            (None, None) => Ok(Portee::Partout),
        }
    }

    /// Le rang de cette portée pour le programme `programme` (déjà canonique, vide = inconnu) :
    /// `None` = elle ne s'applique pas ; sinon le plus grand rang gagne (dans > sauf > partout). PUR.
    pub fn rang(&self, programme: &str) -> Option<u8> {
        match self {
            Portee::Partout => Some(0),
            Portee::Dans(p) => (!programme.is_empty() && programme == p).then_some(2),
            Portee::Sauf(p) => (!programme.is_empty() && programme != p).then_some(1),
        }
    }

    pub fn programme(&self) -> Option<&str> {
        match self {
            Portee::Partout => None,
            Portee::Dans(p) | Portee::Sauf(p) => Some(p),
        }
    }
}

/// ⭐ **CE QUE FAIT LA RÈGLE QUAND ON GARDE LE BOUTON ENFONCÉ** (lot 5, 2026-12-04).
///
/// Dans tous les cas, la source tenue TIENT ses cibles : `X1 → Alt+Tab` garde Alt enfoncée tant que
/// X1 l'est, et rend Alt à son relâchement.
/// * `Maintien` (défaut) : la DERNIÈRE touche de la cible se répète comme sur un clavier (délai puis
///   cadence du système) — Alt reste tenue et Tab défile. Aucune répétition pour un modificateur
///   ou un bouton de souris.
/// * `Aucune` : une seule pression, tenue sans répétition.
/// * `Rafale(ms)` : la dernière touche est TAPÉE (relâchée puis renfoncée) toutes les `ms`
///   millisecondes, tant que la source est tenue — boutons de souris compris. Bornée à
///   `RAFALE_MIN_MS..=RAFALE_MAX_MS` : en dessous, un pilote ou une application noie sa file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Repetition {
    #[default]
    Maintien,
    Aucune,
    Rafale(u32),
}

pub const RAFALE_MIN_MS: u32 = 10;
pub const RAFALE_MAX_MS: u32 = 1000;

impl Repetition {
    /// `maintien`, `aucune` ou `rafale:<ms>`. ⛔ Tout le reste est refusé, jamais pris pour le défaut. PUR.
    pub fn lire(texte: &str) -> Result<Repetition, String> {
        let t = texte.trim().to_lowercase();
        match t.as_str() {
            "maintien" | "" => Ok(Repetition::Maintien),
            "aucune" => Ok(Repetition::Aucune),
            _ => {
                let ms = t
                    .strip_prefix("rafale:")
                    .and_then(|n| n.trim().parse::<u32>().ok())
                    .ok_or_else(|| format!("répétition inconnue « {} »", texte.trim()))?;
                if (RAFALE_MIN_MS..=RAFALE_MAX_MS).contains(&ms) {
                    Ok(Repetition::Rafale(ms))
                } else {
                    Err(format!("une rafale va de {RAFALE_MIN_MS} à {RAFALE_MAX_MS} ms (reçu {ms})"))
                }
            }
        }
    }

    /// Le texte que `lire` relit. PUR.
    pub fn ecrire(self) -> String {
        match self {
            Repetition::Maintien => "maintien".to_string(),
            Repetition::Aucune => "aucune".to_string(),
            Repetition::Rafale(ms) => format!("rafale:{ms}"),
        }
    }
}

/// Une règle : quand `de` est enfoncée, on envoie `vers` (une touche ou une combinaison, dans
/// l'ordre d'appui), là où `portee` le permet, et `repetition` dit ce qui se passe tant qu'on la tient.
///
/// ⭐ **`maintenu` : CE QUI S'ENVOIE QUAND ON GARDE LE BOUTON** (lot 6, 2026-12-04). Vide, c'est la
/// dernière touche de `vers` qui se répète. Rempli, `vers` reste tenue et, une fois le délai du clavier
/// passé, `maintenu` est pressée (toutes ses touches, une fois) puis RÉPÉTÉE ou tapée en rafale selon
/// `repetition`. Exemple : `de = X1`, `vers = A`, `maintenu = B` écrit « a » à l'appui puis « bbbb… »
/// tant qu'on tient. Au relâchement, tout ce qui a été pressé est relâché.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Regle {
    pub de: Touche,
    pub vers: Vec<Touche>,
    pub portee: Portee,
    pub repetition: Repetition,
    pub maintenu: Vec<Touche>,
    /// ⭐ **Un TEXTE à écrire à l'appui** (caractères spéciaux, kaomojis, émojis) : tapé UNE fois,
    /// avant `vers`, comme du Unicode (pas par des touches : il ne dépend pas de la disposition du
    /// clavier). Seul, il remplace `vers` (qui peut alors être vide). Jamais répété en tenant.
    pub texte: String,
    /// ⭐ **Une SÉQUENCE avec temporisations** (voir `remappage_sequence`) jouée à l'appui. Elle
    /// REMPLACE `vers` et `maintenu` (refusé ensemble). Sans `boucle`, elle va jusqu'au bout même si
    /// on relâche le bouton ; avec, elle recommence tant qu'on le tient et s'arrête (en relâchant ce
    /// qu'elle tenait) quand on le lâche.
    pub sequence: Vec<Etape>,
    pub boucle: bool,
    /// ⭐ **Un DOUBLE RÔLE** (lot 8, 2026-12-04) : tapée, la source produit `vers` (et/ou `texte`) ;
    /// TENUE, elle produit `double.tenu`. Ex. VerrMaj : Échap au tap, Ctrl en tenant.
    pub double: Option<DoubleRole>,
    /// ⭐ **UNE COUCHE** (lot 9, 2026-12-04) : la règle n'existe QUE tant que cette touche est tenue
    /// (ex. VerrMaj tenue : H devient une flèche). Sans règle propre, la touche de couche est avalée
    /// et ne fait rien d'autre. Une règle de couche l'emporte sur une règle ordinaire de même source.
    pub couche: Option<Touche>,
    /// ⭐ **UNE BASCULE** (lot 12, 2026-12-05) : un appui PRESSE `vers` et la garde tenue (même quand
    /// on lâche la source), l'appui suivant la RELÂCHE. Ex. X1 → W : marcher sans garder le doigt.
    /// ⛔ Ce qui est verrouillé se relâche si on coupe le moteur ou par le secours.
    pub bascule: bool,
}

/// Une touche de couche ne peut être ni un modificateur ni Échap (les avaler casserait tout le
/// clavier ou le secours), ni un clic principal. PUR.
fn touche_de_couche_permise(t: Touche) -> bool {
    !t.est_clic_principal() && !matches!(t, Touche::Clavier(0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0x1B))
}

/// Les bornes du délai d'un double rôle (ms) et sa valeur par défaut.
pub const DOUBLE_DELAI_MIN_MS: u32 = 50;
pub const DOUBLE_DELAI_MAX_MS: u32 = 2000;
pub const DOUBLE_DELAI_DEFAUT_MS: u32 = 200;

/// Le côté « tenu » d'une règle à double rôle. La source est avalée à l'appui : on ne sait pas encore
/// si c'est un tap ou un maintien. Au relâchement AVANT `delai_ms`, c'est un tap (`vers`/`texte` de
/// la règle, pressés puis relâchés aussitôt). Passé `delai_ms`, `tenu` est pressée et reste tenue
/// jusqu'au relâchement. Avec `interruption`, une AUTRE touche pressée pendant l'attente vaut
/// maintien tout de suite (indispensable pour VerrMaj → Ctrl : sans cela, Ctrl+C attendrait
/// `delai_ms` avant de marcher) ; sans, seule la durée compte (lettres du rang central).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DoubleRole {
    pub tenu: Vec<Touche>,
    pub delai_ms: u32,
    pub interruption: bool,
}

impl DoubleRole {
    /// Le double rôle par défaut : 200 ms, une autre touche vaut maintien.
    pub fn nouveau(tenu: Vec<Touche>) -> Self {
        DoubleRole { tenu, delai_ms: DOUBLE_DELAI_DEFAUT_MS, interruption: true }
    }
}

/// La longueur maximale d'un texte (en caractères) : un kaomoji ou une formule, pas un document.
pub const TEXTE_MAX_CARS: usize = 200;

/// ⛔ Un texte n'a AUCUN caractère de contrôle (ni retour à la ligne, ni tabulation, ni écho) :
/// pour valider une saisie, on ajoute la touche `Entrée` dans `vers`. PUR.
pub fn valider_texte(texte: &str) -> Result<(), String> {
    if texte.chars().count() > TEXTE_MAX_CARS {
        return Err(format!("un texte tient en {TEXTE_MAX_CARS} caractères au plus"));
    }
    if texte.chars().any(char::is_control) {
        return Err("le texte ne peut pas contenir de retour à la ligne ni de caractère de contrôle (utilisez la touche Entrée dans « Produire »)".to_string());
    }
    Ok(())
}

impl Regle {
    /// ⛔ **UNE RÈGLE QUI TOUCHE UN CLIC GAUCHE OU DROIT DOIT ÊTRE `Dans` UN PROGRAMME CHOISI** (et
    /// pas NeuraDesk). `Partout` et `Sauf` s'appliqueraient presque partout : un clic remappé à tort
    /// couperait la souris. Vaut pour la source, la cible et le maintien. PUR.
    pub fn verifier(&self) -> Result<(), String> {
        if let Some(c) = self.couche {
            if c == self.de {
                return Err("la touche de couche ne peut pas être la touche remappée".to_string());
            }
            if !touche_de_couche_permise(c) {
                return Err("la touche de couche ne peut être ni un modificateur (Ctrl, Maj, Alt, Windows), ni Échap, ni un clic gauche ou droit".to_string());
            }
        }
        if self.bascule {
            if self.vers.is_empty() {
                return Err("une bascule tient une touche : indiquez « Produire »".to_string());
            }
            if !self.maintenu.is_empty() || !self.sequence.is_empty() || self.boucle || self.double.is_some() {
                return Err("la bascule ne se combine ni avec « Puis, bouton tenu », ni avec une séquence, ni avec un double rôle".to_string());
            }
            if self.repetition != Repetition::default() {
                return Err("la répétition ne s'applique pas à une bascule".to_string());
            }
        }
        valider_texte(&self.texte)?;
        valider_sequence(&self.sequence)?;
        if let Some(d) = &self.double {
            // Une touche tenue VIDE est permise : tenir n'envoie rien (c'est alors la couche de cette
            // touche qui agit), mais il faut alors un tap à produire.
            if d.tenu.is_empty() && self.vers.is_empty() && self.texte.is_empty() {
                return Err("double rôle : indiquez ce que produit le tap ou la touche tenue".to_string());
            }
            if !(DOUBLE_DELAI_MIN_MS..=DOUBLE_DELAI_MAX_MS).contains(&d.delai_ms) {
                return Err(format!(
                    "le délai d'un double rôle va de {DOUBLE_DELAI_MIN_MS} à {DOUBLE_DELAI_MAX_MS} ms (reçu {})",
                    d.delai_ms
                ));
            }
            if !self.maintenu.is_empty() || !self.sequence.is_empty() || self.boucle {
                return Err("le double rôle ne se combine pas avec « Puis, bouton tenu » ni avec une séquence".to_string());
            }
            if self.repetition != Repetition::default() {
                return Err("la répétition ne s'applique pas à un double rôle".to_string());
            }
        } else if self.vers.is_empty() && self.texte.is_empty() && self.sequence.is_empty() {
            return Err("rien à envoyer : indiquez une touche, un texte ou une séquence".to_string());
        }
        if !self.sequence.is_empty() && !(self.vers.is_empty() && self.maintenu.is_empty()) {
            return Err("une séquence remplace « Produire » et « Puis, bouton tenu » : videz-les".to_string());
        }
        if self.boucle && self.sequence.is_empty() {
            return Err("« recommencer tant que tenu » n'a de sens qu'avec une séquence".to_string());
        }
        let touche_un_clic = self.de.est_clic_principal()
            || self
                .vers
                .iter()
                .chain(&self.maintenu)
                .chain(self.sequence.iter().flat_map(Etape::touches))
                .chain(self.double.iter().flat_map(|d| d.tenu.iter()))
                .any(|t| t.est_clic_principal());
        if !touche_un_clic {
            return Ok(());
        }
        match &self.portee {
            Portee::Dans(p) if p == PROGRAMME_INTERDIT_AU_CLIC => {
                Err("pas de clic gauche ou droit dans NeuraDesk : les Réglages ne seraient plus cliquables".to_string())
            }
            Portee::Dans(_) => Ok(()),
            _ => Err("un clic gauche ou droit ne se programme que « seulement dans » un programme choisi".to_string()),
        }
    }

    /// Une règle qui s'applique partout, avec la répétition par défaut et rien de spécial à tenir.
    pub fn partout(de: Touche, vers: Vec<Touche>) -> Self {
        Regle { de, vers, portee: Portee::Partout, repetition: Repetition::default(), maintenu: Vec::new(), texte: String::new(), sequence: Vec::new(), boucle: false, double: None, couche: None, bascule: false }
    }
}

/// Une touche qui se répète quand on la tient : ni modificateur, ni bouton de souris. PUR.
fn est_repetable(touche: Touche) -> bool {
    match touche {
        Touche::Souris(_) => false,
        Touche::Clavier(vk) => !matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0x14 | 0x90 | 0x91),
    }
}

/// Ce que le moteur tient pour une source enfoncée.
#[derive(Clone, Debug)]
struct Tenue {
    cibles: Vec<Touche>,
    /// Ce qu'on envoie une fois le délai passé (vide = la dernière touche de `cibles` se répète).
    maintenu: Vec<Touche>,
    /// `maintenu` a-t-elle été pressée ? (alors son relâchement fait partie de celui de la source)
    pose: bool,
    repetition: Repetition,
    /// Quand émettre la prochaine répétition (ms), `None` = rien à répéter. Pour un double rôle en
    /// attente, c'est l'échéance du maintien.
    prochain: Option<u64>,
    /// Un double rôle dont on ne sait pas encore si c'est un tap ou un maintien.
    attente: Option<Attente>,
}

/// Un double rôle en attente de décision (voir `DoubleRole`).
#[derive(Clone, Debug)]
struct Attente {
    echeance: u64,
    tap: Vec<Touche>,
    texte: String,
    tenu: Vec<Touche>,
    interruption: bool,
}

impl Tenue {
    /// Les relâchements de tout ce qu'on a pressé pour cette source : `maintenu` d'abord (si posée),
    /// puis les cibles, chacune UNE fois (une touche commune aux deux n'est relâchée qu'une fois).
    fn relachements(&self) -> Vec<Sortie> {
        let posees: &[Touche] = if self.pose { &self.maintenu } else { &[] };
        posees
            .iter()
            .rev()
            .chain(self.cibles.iter().rev().filter(|c| !posees.contains(c)))
            .map(|&touche| Sortie { touche, bas: false })
            .collect()
    }
}

/// Le délai avant répétition (ms) d'après le réglage Windows `SPI_GETKEYBOARDDELAY` (0 à 3). PUR.
pub fn delai_systeme(reglage: u32) -> u64 {
    250 * (u64::from(reglage.min(3)) + 1)
}

/// L'intervalle entre deux répétitions (ms) d'après `SPI_GETKEYBOARDSPEED` (0 à 31 : de ~2,5 à
/// 30 caractères par seconde). PUR.
pub fn intervalle_systeme(reglage: u32) -> u64 {
    let cadence = 2.5 + f64::from(reglage.min(31)) * (27.5 / 31.0);
    (1000.0 / cadence).round() as u64
}

/// Une touche à envoyer : `bas` = appui, sinon relâchement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sortie {
    pub touche: Touche,
    pub bas: bool,
}

/// Ce que le crochet doit faire d'un événement.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Decision {
    /// L'événement d'origine ne doit PAS arriver aux applications.
    pub avaler: bool,
    /// Les touches à envoyer à la place, dans l'ordre.
    pub sorties: Vec<Sortie>,
    /// Le texte à écrire (Unicode) AVANT les touches de `sorties` ; vide le plus souvent.
    pub texte: String,
    /// La combinaison de secours vient d'être reconnue : le moteur s'est coupé.
    pub secours: bool,
}

/// L'état du remappage.
#[derive(Default)]
pub struct Moteur {
    regles: Vec<Regle>,
    /// Le programme au premier plan (canonique, vide = inconnu) — posé par le crochet avant chaque
    /// événement SEULEMENT si une règle a une portée (`a_des_portees`).
    programme: String,
    /// Source tenue → les cibles qu'on a pressées pour elle (c'est CELLES-là qu'on relâchera) et sa
    /// répétition (celle de la règle APPLIQUÉE à l'appui, même si les règles changent ensuite).
    tenues: HashMap<Touche, Tenue>,
    /// Les séquences en cours, par source (au plus UNE par source), dans l'ordre de départ.
    sequences: Vec<(Touche, Execution)>,
    /// Les bascules verrouillées : source → les touches pressées et gardées tenues.
    verrouilles: HashMap<Touche, Vec<Touche>>,
    /// L'heure (ms) du dernier événement ou tic, posée par le crochet. Sert à dater les répétitions.
    maintenant: u64,
    delai_ms: u64,
    intervalle_ms: u64,
    /// Les touches physiquement enfoncées (suivies même si on les remappe).
    physiques: HashSet<Touche>,
    actif: bool,
}

impl Moteur {
    /// Un moteur ÉTEINT, sans règle.
    pub fn nouveau() -> Self {
        Moteur { delai_ms: 500, intervalle_ms: 33, ..Self::default() }
    }

    pub fn est_actif(&self) -> bool {
        self.actif
    }

    /// Pose la cadence de répétition du clavier (délai avant, intervalle entre).
    pub fn definir_cadence(&mut self, delai_ms: u64, intervalle_ms: u64) {
        self.delai_ms = delai_ms;
        self.intervalle_ms = intervalle_ms.max(1);
    }

    /// Pose l'heure (ms) avant un événement.
    pub fn definir_temps(&mut self, maintenant: u64) {
        self.maintenant = maintenant;
    }

    /// Une source tenue attend-elle une répétition ? Le crochet n'arme sa minuterie que dans ce cas.
    pub fn a_des_repetitions(&self) -> bool {
        !self.sequences.is_empty() || self.tenues.values().any(|t| t.prochain.is_some())
    }

    /// ⭐ **LE TIC** : les touches à envoyer à l'heure `maintenant` pour les sources tenues. Une
    /// seule émission par source et par tic (un retard ne déclenche JAMAIS une rafale de rattrapage).
    pub fn tic(&mut self, maintenant: u64) -> Vec<Sortie> {
        self.maintenant = maintenant;
        if !self.actif {
            return Vec::new();
        }
        let intervalle = self.intervalle_ms.max(1);
        let mut sorties = Vec::new();
        for tenue in self.tenues.values_mut() {
            let Some(prochain) = tenue.prochain else { continue };
            if maintenant < prochain {
                continue;
            }
            if let Some(a) = tenue.attente.take() {
                // Le délai est passé sans relâchement : c'est un MAINTIEN.
                sorties.extend(a.tenu.iter().map(|&touche| Sortie { touche, bas: true }));
                tenue.cibles = a.tenu;
                tenue.prochain = None;
                continue;
            }
            let cible_de_la_repetition = if tenue.maintenu.is_empty() { &tenue.cibles } else { &tenue.maintenu };
            let Some(&dernier) = cible_de_la_repetition.last() else { continue };
            if !tenue.maintenu.is_empty() && !tenue.pose {
                // Le bouton est tenu depuis le délai : on presse `maintenu` (une fois), puis la
                // répétition choisie prend le relais.
                tenue.pose = true;
                sorties.extend(tenue.maintenu.iter().map(|&touche| Sortie { touche, bas: true }));
                tenue.prochain = match tenue.repetition {
                    Repetition::Maintien => est_repetable(dernier).then(|| maintenant + intervalle),
                    Repetition::Rafale(ms) => Some(maintenant + u64::from(ms)),
                    Repetition::Aucune => None,
                };
                continue;
            }
            match tenue.repetition {
                Repetition::Maintien => {
                    sorties.push(Sortie { touche: dernier, bas: true });
                    tenue.prochain = Some(maintenant + intervalle);
                }
                Repetition::Rafale(ms) => {
                    sorties.push(Sortie { touche: dernier, bas: false });
                    sorties.push(Sortie { touche: dernier, bas: true });
                    tenue.prochain = Some(maintenant + u64::from(ms));
                }
                Repetition::Aucune => tenue.prochain = None,
            }
        }
        for (_, execution) in &mut self.sequences {
            sorties.extend(execution.avancer(maintenant));
        }
        self.sequences.retain(|(_, e)| !e.est_finie());
        sorties
    }

    /// Remplace les règles (le chargement d'une autre configuration). ⛔ Ne touche PAS à `tenues` :
    /// une touche déjà enfoncée sous l'ancienne règle se relâchera sous l'ancienne règle. En cas de
    /// doublon de source, la PREMIÈRE règle gagne.
    pub fn remplacer_regles(&mut self, regles: &[Regle]) {
        self.regles.clear();
        for r in regles {
            // Ceinture et bretelles : une règle de clic hors programme choisi n'entre JAMAIS dans le moteur.
            if r.verifier().is_err() {
                continue;
            }
            if !self.regles.iter().any(|x| x.de == r.de && x.portee == r.portee && x.couche == r.couche) {
                self.regles.push(r.clone());
            }
        }
    }

    /// Une règle dépend-elle du programme ? Sinon le crochet n'a pas à le chercher.
    pub fn a_des_portees(&self) -> bool {
        self.regles.iter().any(|r| r.portee != Portee::Partout)
    }

    /// Pose le programme au premier plan (canonique ; vide = inconnu).
    pub fn definir_programme(&mut self, nom: &str) {
        if self.programme != nom {
            self.programme = nom.to_string();
        }
    }

    /// La règle qui s'applique à `source` ici et maintenant : le plus grand rang, puis l'ordre.
    fn regle_pour(&self, source: Touche) -> Option<&Regle> {
        let mut meilleure: Option<((bool, u8), &Regle)> = None;
        let couche_tenue = |r: &Regle| r.couche.is_none_or(|c| self.physiques.contains(&c));
        for r in self.regles.iter().filter(|r| r.de == source && couche_tenue(r)) {
            if let Some(rang) = r.portee.rang(&self.programme) {
                let cle = (r.couche.is_some(), rang);
                if meilleure.is_none_or(|(m, _)| cle > m) {
                    meilleure = Some((cle, r));
                }
            }
        }
        meilleure.map(|(_, r)| r)
    }

    pub fn activer(&mut self) {
        self.actif = true;
    }

    /// Éteint le moteur et rend les relâchements de tout ce qu'il tenait.
    pub fn desactiver(&mut self) -> Vec<Sortie> {
        self.actif = false;
        self.tout_relacher()
    }

    fn tout_relacher(&mut self) -> Vec<Sortie> {
        let mut sorties = Vec::new();
        for (_, tenue) in self.tenues.drain() {
            sorties.extend(tenue.relachements());
        }
        for (_, mut execution) in self.sequences.drain(..) {
            sorties.extend(execution.annuler());
        }
        for (_, cibles) in self.verrouilles.drain() {
            sorties.extend(cibles.iter().rev().map(|&touche| Sortie { touche, bas: false }));
        }
        sorties
    }

    fn secours_complet(&self) -> bool {
        SECOURS.iter().all(|groupe| groupe.iter().any(|&vk| self.physiques.contains(&Touche::Clavier(vk))))
    }

    /// Décide de l'événement `touche` (`bas` = enfoncée). À n'appeler QUE pour les événements
    /// physiques : le crochet laisse passer les siens (voir le lot 2).
    pub fn evenement(&mut self, touche: Touche, bas: bool) -> Decision {
        // Une touche DÉJÀ enfoncée qui revient (autorépétition) n'est pas une nouvelle pression.
        let deja_physique = self.physiques.contains(&touche);
        if bas {
            self.physiques.insert(touche);
        } else {
            self.physiques.remove(&touche);
        }
        // Seulement quand le moteur tourne : éteint, il n'y a rien à couper, et la combinaison encore
        // tenue ne doit pas re-signaler « secours » à chaque touche suivante.
        if bas && self.actif && self.secours_complet() {
            self.actif = false;
            let sorties = self.tout_relacher();
            return Decision { avaler: false, sorties, secours: true, ..Decision::default() };
        }
        if !self.actif {
            return Decision::default();
        }
        if bas {
            // ⭐ Une AUTRE touche pressée pendant l'attente d'un double rôle à `interruption` le
            // fait passer en maintien : on presse `tenu`, PUIS la touche (avalée et renvoyée par nous
            // pour garantir l'ordre : jamais la touche avant le modificateur).
            if !deja_physique && !self.tenues.contains_key(&touche) {
                let tenues = self.resoudre_en_tenu();
                if !tenues.is_empty() {
                    return self.appui_apres_interruption(touche, tenues);
                }
            }
            self.appui(touche)
        } else {
            self.relachement(touche)
        }
    }

    /// Fait passer en maintien les doubles rôles en attente qui l'acceptent (`interruption`). Rend
    /// les pressions de leur `tenu`, dans l'ordre où leur attente a commencé.
    fn resoudre_en_tenu(&mut self) -> Vec<Sortie> {
        let mut en_attente: Vec<(u64, Touche)> = self
            .tenues
            .iter()
            .filter_map(|(&source, t)| t.attente.as_ref().filter(|a| a.interruption).map(|a| (a.echeance, source)))
            .collect();
        en_attente.sort_by_key(|&(echeance, _)| echeance);
        let mut sorties = Vec::new();
        for (_, source) in en_attente {
            let Some(tenue) = self.tenues.get_mut(&source) else { continue };
            let Some(a) = tenue.attente.take() else { continue };
            sorties.extend(a.tenu.iter().map(|&touche| Sortie { touche, bas: true }));
            tenue.cibles = a.tenu;
            tenue.prochain = None;
        }
        sorties
    }

    /// La touche qui a interrompu : on la traite (sa règle, ou — sans règle — un envoi transparent),
    /// APRÈS les pressions de `tenu`.
    fn appui_apres_interruption(&mut self, touche: Touche, mut sorties: Vec<Sortie>) -> Decision {
        let mut d = self.appui(touche);
        if !d.avaler {
            d = self.appui_transparent(touche);
        }
        sorties.extend(d.sorties);
        Decision { avaler: true, sorties, ..d }
    }

    /// Une touche sans règle, avalée puis renvoyée à l'identique (pour passer APRÈS un modificateur
    /// qu'on vient de presser). Elle se répète comme au clavier, et son relâchement est renvoyé.
    fn appui_transparent(&mut self, touche: Touche) -> Decision {
        let prochain = est_repetable(touche).then(|| self.maintenant + self.delai_ms);
        let tenue = Tenue {
            cibles: vec![touche],
            maintenu: Vec::new(),
            pose: false,
            repetition: Repetition::Maintien,
            prochain,
            attente: None,
        };
        self.tenues.insert(touche, tenue);
        Decision { avaler: true, sorties: vec![Sortie { touche, bas: true }], ..Decision::default() }
    }

    fn appui(&mut self, source: Touche) -> Decision {
        if self.tenues.contains_key(&source) {
            // L'autorépétition PHYSIQUE de la source est avalée sans rien envoyer : la répétition
            // est celle du moteur (`tic`), la même pour un bouton de souris que pour une touche.
            return Decision { avaler: true, ..Decision::default() };
        }
        let Some((cibles, repetition, maintenu, texte, sequence, boucle, double, bascule)) = self.regle_pour(source).map(|r| {
            (r.vers.clone(), r.repetition, r.maintenu.clone(), r.texte.clone(), r.sequence.clone(), r.boucle, r.double.clone(), r.bascule)
        }) else {
            if self.regles.iter().any(|r| r.couche == Some(source)) {
                return self.appui_de_couche(source);
            }
            return Decision::default();
        };
        if bascule {
            return self.appui_bascule(source, cibles, texte);
        }
        if let Some(d) = double {
            return self.appui_double(source, cibles, texte, d);
        }
        if !sequence.is_empty() {
            return self.appui_sequence(source, sequence, boucle, texte);
        }
        let sorties = cibles.iter().map(|&touche| Sortie { touche, bas: true }).collect();
        let prochain = if !maintenu.is_empty() {
            // Avec `maintenu`, le délai du clavier sépare l'appui de ce qu'on envoie en tenant.
            Some(self.maintenant + self.delai_ms)
        } else {
            match (repetition, cibles.last()) {
                (Repetition::Maintien, Some(&dernier)) => est_repetable(dernier).then(|| self.maintenant + self.delai_ms),
                (Repetition::Rafale(ms), Some(_)) => Some(self.maintenant + u64::from(ms)),
                _ => None,
            }
        };
        self.tenues.insert(source, Tenue { cibles, maintenu, pose: false, repetition, prochain, attente: None });
        Decision { avaler: true, sorties, texte, secours: false }
    }

    /// L'appui d'une bascule : verrouillée, il la relâche ; sinon il presse `cibles` et les garde.
    /// La source est suivie (sans cible) pour que son autorépétition et son relâchement soient avalés.
    fn appui_bascule(&mut self, source: Touche, cibles: Vec<Touche>, texte: String) -> Decision {
        let tenue = Tenue {
            cibles: Vec::new(),
            maintenu: Vec::new(),
            pose: false,
            repetition: Repetition::Aucune,
            prochain: None,
            attente: None,
        };
        self.tenues.insert(source, tenue);
        if let Some(verrouillees) = self.verrouilles.remove(&source) {
            let sorties = verrouillees.iter().rev().map(|&touche| Sortie { touche, bas: false }).collect();
            return Decision { avaler: true, sorties, ..Decision::default() };
        }
        let sorties = cibles.iter().map(|&touche| Sortie { touche, bas: true }).collect();
        self.verrouilles.insert(source, cibles);
        Decision { avaler: true, sorties, texte, ..Decision::default() }
    }

    /// La touche d'une couche, sans règle propre : avalée (elle ne fait rien), suivie pour que son
    /// autorépétition et son relâchement soient avalés aussi.
    fn appui_de_couche(&mut self, source: Touche) -> Decision {
        let tenue = Tenue {
            cibles: Vec::new(),
            maintenu: Vec::new(),
            pose: false,
            repetition: Repetition::Aucune,
            prochain: None,
            attente: None,
        };
        self.tenues.insert(source, tenue);
        Decision { avaler: true, ..Decision::default() }
    }

    /// L'appui d'une source dont la règle est une séquence. La source est suivie dans `tenues`
    /// (sans cible) pour que son autorépétition et son relâchement soient avalés ; la séquence, elle,
    /// vit dans `sequences`. Un appui pendant qu'elle joue encore est avalé sans la relancer.
    fn appui_sequence(&mut self, source: Touche, etapes: Vec<Etape>, boucle: bool, texte: String) -> Decision {
        let tenue = Tenue {
            cibles: Vec::new(),
            maintenu: Vec::new(),
            pose: false,
            repetition: Repetition::Aucune,
            prochain: None,
            attente: None,
        };
        self.tenues.insert(source, tenue);
        if self.sequences.iter().any(|(s, _)| *s == source) {
            return Decision { avaler: true, ..Decision::default() };
        }
        let mut execution = Execution::nouvelle(etapes, boucle, self.maintenant);
        let sorties = execution.avancer(self.maintenant);
        if !execution.est_finie() {
            self.sequences.push((source, execution));
        }
        Decision { avaler: true, sorties, texte, ..Decision::default() }
    }

    /// L'appui d'une source à double rôle : rien ne part encore (tap ou maintien ?), la source est
    /// avalée avec son autorépétition, et l'échéance du maintien est inscrite (la minuterie tourne).
    fn appui_double(&mut self, source: Touche, tap: Vec<Touche>, texte: String, double: DoubleRole) -> Decision {
        let echeance = self.maintenant + u64::from(double.delai_ms);
        let attente = Attente { echeance, tap, texte, tenu: double.tenu, interruption: double.interruption };
        let tenue = Tenue {
            cibles: Vec::new(),
            maintenu: Vec::new(),
            pose: false,
            repetition: Repetition::Aucune,
            prochain: Some(echeance),
            attente: Some(attente),
        };
        self.tenues.insert(source, tenue);
        Decision { avaler: true, ..Decision::default() }
    }

    fn relachement(&mut self, source: Touche) -> Decision {
        let Some(mut tenue) = self.tenues.remove(&source) else { return Decision::default() };
        if let Some(a) = tenue.attente.take() {
            // Relâchée AVANT le délai : c'est un TAP — pressé puis relâché aussitôt (ordre inverse).
            let mut sorties: Vec<Sortie> = a.tap.iter().map(|&touche| Sortie { touche, bas: true }).collect();
            sorties.extend(a.tap.iter().rev().map(|&touche| Sortie { touche, bas: false }));
            return Decision { avaler: true, sorties, texte: a.texte, ..Decision::default() };
        }
        let mut sorties = tenue.relachements();
        // Une séquence en boucle s'arrête avec le bouton ; une séquence simple va jusqu'au bout.
        if let Some(i) = self.sequences.iter().position(|(s, e)| *s == source && e.est_en_boucle()) {
            let (_, mut execution) = self.sequences.remove(i);
            sorties.extend(execution.annuler());
        }
        Decision { avaler: true, sorties, ..Decision::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(nom: &str) -> Touche {
        Touche::depuis_nom(nom).unwrap_or_else(|| panic!("nom inconnu : {nom}"))
    }

    fn regle(de: &str, vers: &str) -> Regle {
        Regle::partout(k(de), lire_combinaison(vers).unwrap())
    }

    fn moteur(regles: &[Regle]) -> Moteur {
        let mut m = Moteur::nouveau();
        m.remplacer_regles(regles);
        m.activer();
        m
    }

    fn bas(t: Touche) -> Sortie {
        Sortie { touche: t, bas: true }
    }
    fn haut(t: Touche) -> Sortie {
        Sortie { touche: t, bas: false }
    }

    fn regle_dans(de: &str, vers: &str, portee: Portee) -> Regle {
        Regle { portee, ..regle(de, vers) }
    }

    #[test]
    fn un_nom_de_programme_se_reduit_a_sa_forme_canonique() {
        assert_eq!(nom_de_programme("Code.EXE").as_deref(), Some("code.exe"));
        assert_eq!(nom_de_programme("code").as_deref(), Some("code.exe"));
        assert_eq!(nom_de_programme(r"C:\Program Files\Microsoft VS Code\Code.exe").as_deref(), Some("code.exe"));
        assert_eq!(nom_de_programme("/usr/bin/vim").as_deref(), Some("vim.exe"));
        for mauvais in ["", "  ", ".exe", "..", "a:b", "a*b", "a|b", "x\u{7}y", r"C:\dossier\"] {
            assert_eq!(nom_de_programme(mauvais), None, "{mauvais:?}");
        }
        assert_eq!(nom_de_programme(&"a".repeat(65)), None);
    }

    #[test]
    fn la_portee_se_lit_depuis_les_deux_champs() {
        assert_eq!(Portee::lire(None, None), Ok(Portee::Partout));
        assert_eq!(Portee::lire(Some("Code"), None), Ok(Portee::Dans("code.exe".into())));
        assert_eq!(Portee::lire(None, Some("jeu.exe")), Ok(Portee::Sauf("jeu.exe".into())));
        assert!(Portee::lire(Some("a"), Some("b")).is_err());
        assert!(Portee::lire(Some("a:b"), None).is_err());
    }

    #[test]
    fn une_regle_propre_au_programme_passe_avant_la_generale() {
        let mut m = moteur(&[
            regle("CapsLock", "Ctrl"),
            regle_dans("CapsLock", "Alt", Portee::Dans("code.exe".into())),
            regle_dans("CapsLock", "Maj", Portee::Sauf("jeu.exe".into())),
        ]);
        let cible = |m: &mut Moteur, prog: &str| {
            m.definir_programme(prog);
            let d = m.evenement(k("CapsLock"), true);
            m.evenement(k("CapsLock"), false);
            d.sorties[0].touche
        };
        assert_eq!(cible(&mut m, "code.exe"), k("Alt"), "dans > sauf > partout");
        assert_eq!(cible(&mut m, "notepad.exe"), k("Maj"), "sauf s'applique hors du jeu");
        assert_eq!(cible(&mut m, "jeu.exe"), k("Ctrl"), "dans le jeu, retour à la règle générale");
    }

    /// ⛔ Programme inconnu : ni « dans » ni « sauf » ne s'appliquent, seule la règle « partout » joue.
    #[test]
    fn un_programme_inconnu_n_applique_que_les_regles_partout() {
        let mut m = moteur(&[
            regle_dans("F13", "A", Portee::Dans("x.exe".into())),
            regle_dans("F14", "B", Portee::Sauf("jeu.exe".into())),
            regle("F15", "C"),
        ]);
        m.definir_programme("");
        assert_eq!(m.evenement(k("F13"), true), Decision::default());
        assert_eq!(m.evenement(k("F14"), true), Decision::default());
        assert!(m.evenement(k("F15"), true).avaler);
    }

    /// ⛔ La règle appliquée à l'appui est celle qu'on relâche, même si on a changé de fenêtre.
    #[test]
    fn changer_de_fenetre_entre_l_appui_et_le_relachement_ne_colle_rien() {
        let mut m = moteur(&[regle_dans("CapsLock", "Ctrl", Portee::Dans("code.exe".into()))]);
        m.definir_programme("code.exe");
        assert_eq!(m.evenement(k("CapsLock"), true).sorties, vec![bas(k("Ctrl"))]);
        m.definir_programme("autre.exe");
        let d = m.evenement(k("CapsLock"), false);
        assert!(d.avaler);
        assert_eq!(d.sorties, vec![haut(k("Ctrl"))]);
    }

    #[test]
    fn les_doublons_ne_comptent_que_a_portee_egale() {
        let mut m = Moteur::nouveau();
        m.remplacer_regles(&[regle("A", "B"), regle("A", "C"), regle_dans("A", "D", Portee::Dans("x.exe".into()))]);
        assert!(m.a_des_portees());
        assert_eq!(m.regles.len(), 2, "la première « partout » gagne, la règle « dans » reste");
        let mut sans = Moteur::nouveau();
        sans.remplacer_regles(&[regle("A", "B")]);
        assert!(!sans.a_des_portees());
    }

    #[test]
    fn les_noms_font_l_aller_retour() {
        for nom in ["A", "7", "F13", "Échap", "CapsLock", "LCtrl", "RAlt", "Pav3", "X1", "X2", "Milieu", "VK3F"] {
            let t = k(nom);
            assert_eq!(Touche::depuis_nom(&t.nom()), Some(t), "{nom}");
        }
        assert_eq!(k("ctrl"), k("LCtrl"));
        assert_eq!(k("échap"), k("Esc"));
        assert_eq!(k("CapsLock").nom(), "VerrMaj", "le nom canonique est le premier de la table");
    }

    #[test]
    fn les_boutons_gauche_et_droit_n_existent_pas() {
        for nom in ["Clic", "Bouton", "", "Ctrl+", "n'importe quoi"] {
            assert_eq!(Touche::depuis_nom(nom), None, "{nom:?}");
        }
        assert_eq!(lire_combinaison("Ctrl+Inconnue"), None);
        assert_eq!(lire_combinaison(""), None);
    }

    #[test]
    fn une_combinaison_s_ecrit_et_se_relit() {
        let c = lire_combinaison("Ctrl+Maj+T").unwrap();
        assert_eq!(c.len(), 3);
        assert_eq!(lire_combinaison(&ecrire_combinaison(&c)), Some(c));
    }

    #[test]
    fn une_touche_sans_regle_passe_et_un_moteur_eteint_ne_fait_rien() {
        let mut m = moteur(&[regle("CapsLock", "Ctrl")]);
        assert_eq!(m.evenement(k("A"), true), Decision::default());
        assert_eq!(m.evenement(k("A"), false), Decision::default());
        let mut eteint = Moteur::nouveau();
        eteint.remplacer_regles(&[regle("CapsLock", "Ctrl")]);
        assert_eq!(eteint.evenement(k("CapsLock"), true), Decision::default());
    }

    #[test]
    fn une_touche_remappee_est_avalee_et_remplacee() {
        let mut m = moteur(&[regle("CapsLock", "Ctrl")]);
        let d = m.evenement(k("CapsLock"), true);
        assert!(d.avaler);
        assert_eq!(d.sorties, vec![bas(k("Ctrl"))]);
        let d = m.evenement(k("CapsLock"), false);
        assert!(d.avaler);
        assert_eq!(d.sorties, vec![haut(k("Ctrl"))]);
    }

    #[test]
    fn une_combinaison_s_appuie_dans_l_ordre_et_se_relache_a_l_envers() {
        let mut m = moteur(&[regle("F13", "Ctrl+Maj+T")]);
        let d = m.evenement(k("F13"), true);
        assert_eq!(d.sorties, vec![bas(k("Ctrl")), bas(k("Maj")), bas(k("T"))]);
        let d = m.evenement(k("F13"), false);
        assert_eq!(d.sorties, vec![haut(k("T")), haut(k("Maj")), haut(k("Ctrl"))]);
    }

    #[test]
    fn un_bouton_de_souris_peut_etre_la_source() {
        let mut m = moteur(&[regle("X1", "Alt+Gauche")]);
        assert!(m.evenement(k("X1"), true).avaler);
        assert!(m.evenement(k("X1"), false).avaler);
        assert_eq!(m.evenement(k("X2"), true), Decision::default());
    }

    /// ⛔ La garantie centrale : on relâche ce qu'on a PRESSÉ, pas ce que les règles disent à
    /// l'instant du relâchement.
    #[test]
    fn la_cible_relachee_est_celle_qui_a_ete_pressee_meme_si_les_regles_changent() {
        let mut m = moteur(&[regle("CapsLock", "Ctrl")]);
        m.evenement(k("CapsLock"), true);
        m.remplacer_regles(&[regle("CapsLock", "Alt")]);
        let d = m.evenement(k("CapsLock"), false);
        assert_eq!(d.sorties, vec![haut(k("Ctrl"))], "Ctrl a été pressé : c'est Ctrl qu'on relâche");
        // et la règle neuve s'applique à l'appui suivant
        assert_eq!(m.evenement(k("CapsLock"), true).sorties, vec![bas(k("Alt"))]);
    }

    #[test]
    fn un_relachement_sans_appui_vu_passe_tel_quel() {
        let mut m = moteur(&[regle("CapsLock", "Ctrl")]);
        assert_eq!(m.evenement(k("CapsLock"), false), Decision::default());
    }

    #[test]
    fn couper_le_moteur_relache_tout_ce_qui_est_tenu() {
        let mut m = moteur(&[regle("F13", "Ctrl+T"), regle("CapsLock", "Maj")]);
        m.evenement(k("F13"), true);
        m.evenement(k("CapsLock"), true);
        let sorties = m.desactiver();
        assert!(!m.est_actif());
        for t in ["Ctrl", "T", "Maj"] {
            assert!(sorties.contains(&haut(k(t))), "{t} doit être relâchée");
        }
        assert!(sorties.iter().all(|s| !s.bas));
        // plus rien n'est tenu : un second arrêt ne rend rien
        assert!(m.desactiver().is_empty());
    }

    /// L'autorépétition physique de la source est avalée : la répétition est celle du moteur.
    #[test]
    fn l_autorepetition_physique_de_la_source_est_avalee_sans_rien_envoyer() {
        let mut m = moteur(&[regle("F13", "Ctrl+T")]);
        m.evenement(k("F13"), true);
        let d = m.evenement(k("F13"), true);
        assert!(d.avaler && d.sorties.is_empty());
    }

    /// ⭐ `X1 → Alt+Tab` : Alt reste tenue, Tab défile après le délai puis à la cadence, même si la
    /// source est un bouton de souris (qui n'a pas d'autorépétition).
    #[test]
    fn maintenir_le_bouton_repete_la_derniere_touche_alt_reste_tenue() {
        let mut m = moteur(&[regle("X1", "Alt+Tab")]);
        m.definir_cadence(400, 50);
        m.definir_temps(1000);
        assert_eq!(m.evenement(k("X1"), true).sorties, vec![bas(k("Alt")), bas(k("Tab"))]);
        assert!(m.a_des_repetitions());
        assert!(m.tic(1399).is_empty(), "pas avant le délai");
        assert_eq!(m.tic(1400), vec![bas(k("Tab"))], "Tab seule, Alt n'est pas rejouée");
        assert!(m.tic(1449).is_empty(), "pas avant l'intervalle");
        assert_eq!(m.tic(1450), vec![bas(k("Tab"))]);
        // un gros retard ne rattrape PAS : une seule répétition
        assert_eq!(m.tic(5000), vec![bas(k("Tab"))]);
        assert!(m.tic(5000).is_empty());
        // le relâchement rend Tab puis Alt, et plus rien ne se répète
        let d = m.evenement(k("X1"), false);
        assert_eq!(d.sorties, vec![haut(k("Tab")), haut(k("Alt"))]);
        assert!(!m.a_des_repetitions());
        assert!(m.tic(9000).is_empty());
    }

    /// Ni un modificateur ni un bouton de souris ne se répètent en « maintien » (pas de rafale de
    /// clics sans l'avoir demandée).
    #[test]
    fn le_maintien_ne_repete_ni_un_modificateur_ni_un_bouton() {
        let mut m = moteur(&[regle("F13", "Ctrl"), regle("F14", "Milieu"), regle("F15", "Ctrl+T")]);
        m.definir_temps(0);
        for source in ["F13", "F14"] {
            m.evenement(k(source), true);
        }
        assert!(!m.a_des_repetitions());
        assert!(m.tic(100_000).is_empty());
        m.evenement(k("F15"), true);
        assert!(m.a_des_repetitions());
    }

    #[test]
    fn sans_repetition_la_touche_est_tenue_sans_se_repeter() {
        let mut m = moteur(&[Regle { repetition: Repetition::Aucune, ..regle("F13", "Tab") }]);
        m.evenement(k("F13"), true);
        assert!(!m.a_des_repetitions());
        assert!(m.tic(100_000).is_empty());
    }

    /// ⭐ La RAFALE tape la dernière touche (relâche puis renfonce) à chaque période, modificateurs tenus,
    /// et fonctionne aussi pour un bouton de souris : c'est ce qu'on a demandé en nommant la rafale.
    #[test]
    fn la_rafale_tape_la_derniere_touche_a_chaque_periode() {
        let mut m = moteur(&[
            Regle { repetition: Repetition::Rafale(40), ..regle("F13", "Ctrl+T") },
            Regle { repetition: Repetition::Rafale(25), ..regle("F14", "Milieu") },
        ]);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("F13"), true).sorties, vec![bas(k("Ctrl")), bas(k("T"))]);
        assert!(m.tic(39).is_empty());
        assert_eq!(m.tic(40), vec![haut(k("T")), bas(k("T"))], "Ctrl reste tenue");
        assert_eq!(m.tic(80), vec![haut(k("T")), bas(k("T"))]);
        assert_eq!(m.evenement(k("F13"), false).sorties, vec![haut(k("T")), haut(k("Ctrl"))], "finit relâchée proprement");
        m.evenement(k("F14"), true);
        assert_eq!(m.tic(105), vec![haut(k("Milieu")), bas(k("Milieu"))], "un bouton de souris se rafale");
        assert!(m.desactiver().contains(&haut(k("Milieu"))));
        assert!(!m.a_des_repetitions());
    }

    fn avec_maintenu(de: &str, vers: &str, maintenu: &str, repetition: Repetition) -> Regle {
        Regle { maintenu: lire_combinaison(maintenu).unwrap(), repetition, ..regle(de, vers) }
    }

    /// ⭐ « À l'appui A, puis B tant que je tiens » : A à l'appui et tenue, rien avant le délai, puis B
    /// pressée et répétée ; au relâchement tout est rendu, B puis A.
    #[test]
    fn l_appui_envoie_vers_puis_le_maintien_envoie_autre_chose() {
        let mut m = moteur(&[avec_maintenu("X1", "A", "B", Repetition::Maintien)]);
        m.definir_cadence(400, 50);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("X1"), true).sorties, vec![bas(k("A"))]);
        assert!(m.a_des_repetitions());
        assert!(m.tic(399).is_empty(), "rien avant le délai : A seule a été envoyée");
        assert_eq!(m.tic(400), vec![bas(k("B"))], "B est pressée une fois au bout du délai");
        assert_eq!(m.tic(450), vec![bas(k("B"))], "puis répétée à la cadence");
        assert_eq!(m.tic(500), vec![bas(k("B"))]);
        assert_eq!(m.evenement(k("X1"), false).sorties, vec![haut(k("B")), haut(k("A"))]);
        assert!(!m.a_des_repetitions());
    }

    /// Relâcher AVANT le délai : `maintenu` n'a jamais été pressée, donc rien n'est relâché en trop.
    #[test]
    fn un_appui_bref_n_envoie_jamais_ce_qui_est_prevu_pour_le_maintien() {
        let mut m = moteur(&[avec_maintenu("X1", "A", "B", Repetition::Maintien)]);
        m.definir_cadence(400, 50);
        m.definir_temps(0);
        m.evenement(k("X1"), true);
        assert!(m.tic(399).is_empty());
        assert_eq!(m.evenement(k("X1"), false).sorties, vec![haut(k("A"))]);
        assert!(m.tic(10_000).is_empty());
    }

    /// Une combinaison tenue : ses modificateurs sont pressés une fois, la dernière touche se répète,
    /// et une touche commune à `vers` et `maintenu` n'est relâchée qu'UNE fois.
    #[test]
    fn le_maintien_peut_etre_une_combinaison_et_une_touche_commune_n_est_relachee_qu_une_fois() {
        let mut m = moteur(&[avec_maintenu("X1", "Alt+Tab", "Tab", Repetition::Maintien)]);
        m.definir_cadence(300, 40);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("X1"), true).sorties, vec![bas(k("Alt")), bas(k("Tab"))]);
        assert_eq!(m.tic(300), vec![bas(k("Tab"))]);
        assert_eq!(m.evenement(k("X1"), false).sorties, vec![haut(k("Tab")), haut(k("Alt"))]);
        let mut c = moteur(&[avec_maintenu("X2", "A", "Ctrl+V", Repetition::Maintien)]);
        c.definir_cadence(300, 40);
        c.definir_temps(0);
        c.evenement(k("X2"), true);
        assert_eq!(c.tic(300), vec![bas(k("Ctrl")), bas(k("V"))], "tout est pressé une fois");
        assert_eq!(c.tic(340), vec![bas(k("V"))], "seule la dernière se répète");
        assert_eq!(c.evenement(k("X2"), false).sorties, vec![haut(k("V")), haut(k("Ctrl")), haut(k("A"))]);
    }

    /// Un maintien qui n'est pas répétable (modificateur, bouton) est pressé UNE fois et tenu ;
    /// en rafale, le maintien est tapé à la période demandée une fois le délai passé.
    #[test]
    fn le_maintien_se_tient_ou_se_rafale_selon_la_repetition() {
        let mut m = moteur(&[
            avec_maintenu("F13", "A", "Maj", Repetition::Maintien),
            avec_maintenu("F14", "A", "Milieu", Repetition::Aucune),
            avec_maintenu("F15", "A", "B", Repetition::Rafale(30)),
        ]);
        m.definir_cadence(200, 40);
        m.definir_temps(0);
        for s in ["F13", "F14", "F15"] {
            m.evenement(k(s), true);
        }
        let mut pressees = m.tic(200);
        pressees.sort_by_key(|s| s.touche.nom());
        assert_eq!(pressees, vec![bas(k("B")), bas(k("Maj")), bas(k("Milieu"))]);
        assert_eq!(m.tic(230), vec![haut(k("B")), bas(k("B"))], "seule la rafale continue");
        assert!(m.tic(100_000).len() == 2);
        let mut fin = m.desactiver();
        fin.sort_by_key(|s| s.touche.nom());
        assert!(fin.iter().all(|s| !s.bas));
        for t in ["A", "B", "Maj", "Milieu"] {
            assert!(fin.iter().any(|s| s.touche == k(t)), "{t} doit être relâchée");
        }
    }

    #[test]
    fn les_clics_gauche_et_droit_ont_un_nom_distinct_des_fleches() {
        assert_eq!(k("ClicGauche"), Touche::Souris(Bouton::Gauche));
        assert_eq!(k("RButton"), Touche::Souris(Bouton::Droit));
        assert_eq!(k("Gauche"), Touche::Clavier(0x25), "« Gauche » seul reste la flèche");
        for t in [Touche::Souris(Bouton::Gauche), Touche::Souris(Bouton::Droit)] {
            assert_eq!(Touche::depuis_nom(&t.nom()), Some(t));
        }
    }

    /// ⛔ Un clic gauche/droit (source, cible OU maintien) n'est permis que `Dans` un programme choisi.
    #[test]
    fn un_clic_ne_se_programme_que_dans_un_programme_choisi() {
        let dans = |p: &str| Portee::Dans(p.to_string());
        let sources = [
            regle("ClicGauche", "A"),
            regle("X1", "ClicDroit"),
            Regle { maintenu: lire_combinaison("ClicGauche").unwrap(), ..regle("X1", "A") },
        ];
        for r in &sources {
            assert!(r.verifier().is_err(), "partout : {r:?}");
            assert!(Regle { portee: Portee::Sauf("jeu.exe".into()), ..r.clone() }.verifier().is_err(), "sauf : {r:?}");
            assert!(Regle { portee: dans("jeu.exe"), ..r.clone() }.verifier().is_ok(), "dans : {r:?}");
            assert!(Regle { portee: dans("neuradesk.exe"), ..r.clone() }.verifier().is_err(), "jamais dans NeuraDesk : {r:?}");
        }
        assert!(regle("X1", "Ctrl").verifier().is_ok(), "une règle sans clic reste libre");
    }

    /// Même si une règle de clic « partout » arrivait au moteur par un autre chemin, il l'écarte.
    #[test]
    fn le_moteur_refuse_une_regle_de_clic_hors_programme_choisi() {
        let mut m = moteur(&[regle("ClicGauche", "A")]);
        m.definir_programme("jeu.exe");
        assert_eq!(m.evenement(k("ClicGauche"), true), Decision::default(), "le clic passe");
        let mut ok = moteur(&[regle_dans("ClicGauche", "A", Portee::Dans("jeu.exe".into()))]);
        ok.definir_programme("jeu.exe");
        assert!(ok.evenement(k("ClicGauche"), true).avaler);
        ok.evenement(k("ClicGauche"), false);
        ok.definir_programme("autre.exe");
        assert_eq!(ok.evenement(k("ClicGauche"), true), Decision::default(), "hors du programme, le clic passe");
    }

    fn avec_texte(de: &str, vers: &str, texte: &str) -> Regle {
        let vers = if vers.is_empty() { Vec::new() } else { lire_combinaison(vers).unwrap() };
        Regle { vers, texte: texte.to_string(), ..regle(de, "A") }
    }

    /// ⭐ Un texte (kaomoji, caractères spéciaux) est écrit UNE fois à l'appui ; la source est avalée
    /// avec son relâchement, sans touche à rendre ; la répétition physique n'écrit rien de plus.
    #[test]
    fn un_texte_s_ecrit_une_fois_a_l_appui_sans_touche() {
        let kaomoji = "(╯°□°)╯︵ ┻━┻";
        let mut m = moteur(&[avec_texte("F13", "", kaomoji)]);
        m.definir_temps(0);
        let d = m.evenement(k("F13"), true);
        assert!(d.avaler);
        assert_eq!(d.texte, kaomoji);
        assert!(d.sorties.is_empty());
        assert!(!m.a_des_repetitions(), "un texte ne se répète pas en tenant");
        let encore = m.evenement(k("F13"), true);
        assert!(encore.avaler && encore.texte.is_empty(), "l'autorépétition physique n'écrit rien");
        let fin = m.evenement(k("F13"), false);
        assert!(fin.avaler && fin.texte.is_empty() && fin.sorties.is_empty());
        assert_eq!(m.evenement(k("F13"), true).texte, kaomoji, "un nouvel appui récrit le texte");
    }

    /// Texte ET touches : le texte part d'abord, les touches restent tenues comme d'habitude.
    #[test]
    fn le_texte_peut_accompagner_des_touches() {
        let mut m = moteur(&[avec_texte("F13", "Ctrl+C", "ok ✓")]);
        let d = m.evenement(k("F13"), true);
        assert_eq!(d.texte, "ok ✓");
        assert_eq!(d.sorties, vec![bas(k("Ctrl")), bas(k("C"))]);
        assert_eq!(m.evenement(k("F13"), false).sorties, vec![haut(k("C")), haut(k("Ctrl"))]);
    }

    /// ⛔ Une règle sans touche ni texte, ou avec un caractère de contrôle, ou trop longue, est refusée.
    #[test]
    fn un_texte_est_borne_et_sans_caractere_de_controle() {
        assert!(avec_texte("F13", "", "").verifier().is_err(), "rien à envoyer");
        assert!(avec_texte("F13", "", "a\nb").verifier().is_err());
        assert!(avec_texte("F13", "", "a\tb").verifier().is_err());
        assert!(avec_texte("F13", "", &"é".repeat(TEXTE_MAX_CARS + 1)).verifier().is_err());
        assert!(avec_texte("F13", "", &"é".repeat(TEXTE_MAX_CARS)).verifier().is_ok());
        assert!(avec_texte("F13", "", "  ¯\\_(ツ)_/¯ 😀").verifier().is_ok());
        // Le moteur ne charge jamais une règle que `verifier` refuse.
        let mut m = moteur(&[avec_texte("F13", "", "a\nb")]);
        assert_eq!(m.evenement(k("F13"), true), Decision::default());
    }

    fn double(de: &str, tap: &str, tenu: &str, delai: u32, interruption: bool) -> Regle {
        let vers = if tap.is_empty() { Vec::new() } else { lire_combinaison(tap).unwrap() };
        let double = Some(DoubleRole { tenu: lire_combinaison(tenu).unwrap(), delai_ms: delai, interruption });
        Regle { vers, double, ..regle(de, "A") }
    }

    /// ⭐ Un TAP (relâché avant le délai) produit `vers`, pressé puis relâché ; rien n'est parti avant.
    #[test]
    fn un_appui_court_est_un_tap() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        m.definir_temps(0);
        let d = m.evenement(k("VerrMaj"), true);
        assert!(d.avaler && d.sorties.is_empty(), "rien ne part avant de savoir : {d:?}");
        assert!(m.a_des_repetitions(), "la minuterie doit tourner pour l'échéance");
        m.definir_temps(150);
        let fin = m.evenement(k("VerrMaj"), false);
        assert!(fin.avaler);
        assert_eq!(fin.sorties, vec![bas(k("Échap")), haut(k("Échap"))]);
        assert!(!m.a_des_repetitions());
        assert!(m.tic(10_000).is_empty(), "plus rien après le tap");
    }

    /// ⭐ Tenue jusqu'à l'échéance (sans autre touche) : `tenu` est pressée, rendue au relâchement,
    /// et le tap n'a JAMAIS lieu.
    #[test]
    fn un_appui_long_tient_la_touche_prevue_et_ne_produit_pas_le_tap() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        m.definir_temps(0);
        m.evenement(k("VerrMaj"), true);
        assert!(m.tic(199).is_empty());
        assert_eq!(m.tic(200), vec![bas(k("Ctrl"))]);
        assert!(m.tic(5000).is_empty(), "tenue, pas répétée");
        assert!(!m.a_des_repetitions());
        let fin = m.evenement(k("VerrMaj"), false);
        assert_eq!(fin.sorties, vec![haut(k("Ctrl"))]);
    }

    /// ⭐ Une AUTRE touche pressée pendant l'attente = maintien tout de suite, et `tenu` part AVANT
    /// elle (la touche est avalée puis renvoyée) ; ses relâchements suivent.
    #[test]
    fn une_autre_touche_pendant_l_attente_vaut_maintien_et_passe_apres_le_modificateur() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        m.definir_cadence(400, 50);
        m.definir_temps(0);
        m.evenement(k("VerrMaj"), true);
        m.definir_temps(50);
        let d = m.evenement(k("C"), true);
        assert!(d.avaler, "C est avalée puis renvoyée par nous, pour l'ordre");
        assert_eq!(d.sorties, vec![bas(k("Ctrl")), bas(k("C"))]);
        m.definir_temps(60);
        assert_eq!(m.evenement(k("C"), false).sorties, vec![haut(k("C"))]);
        m.definir_temps(100);
        let fin = m.evenement(k("VerrMaj"), false);
        assert_eq!(fin.sorties, vec![haut(k("Ctrl"))], "pas de tap après un maintien");
        assert!(!m.a_des_repetitions());
    }

    /// La touche qui interrompt garde sa règle si elle en a une, et se répète comme au clavier sinon.
    #[test]
    fn la_touche_qui_interrompt_garde_sa_regle_et_se_repete_sinon() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true), regle("A", "B")]);
        m.definir_cadence(400, 50);
        m.definir_temps(0);
        m.evenement(k("VerrMaj"), true);
        m.definir_temps(10);
        assert_eq!(m.evenement(k("A"), true).sorties, vec![bas(k("Ctrl")), bas(k("B"))], "la règle de A s'applique");
        let mut n = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        n.definir_cadence(400, 50);
        n.definir_temps(0);
        n.evenement(k("VerrMaj"), true);
        n.definir_temps(50);
        n.evenement(k("D"), true);
        assert!(n.tic(449).is_empty());
        assert_eq!(n.tic(450), vec![bas(k("D"))], "D se répète après le délai du clavier");
        assert!(n.evenement(k("D"), true).avaler, "son autorépétition physique est avalée");
    }

    /// Sans `interruption`, seule la durée compte : une autre touche passe telle quelle.
    #[test]
    fn sans_interruption_une_autre_touche_ne_change_rien_au_delai() {
        let mut m = moteur(&[double("F", "F", "Maj", 200, false)]);
        m.definir_temps(0);
        m.evenement(k("F"), true);
        m.definir_temps(50);
        assert_eq!(m.evenement(k("J"), true), Decision::default(), "J passe sans être touchée");
        assert!(m.tic(199).is_empty());
        assert_eq!(m.tic(200), vec![bas(k("Maj"))]);
        assert_eq!(m.evenement(k("J"), false), Decision::default());
        assert_eq!(m.evenement(k("F"), false).sorties, vec![haut(k("Maj"))]);
    }

    /// L'autorépétition d'une touche tenue AVANT la source n'est pas une interruption ; celle de la
    /// source est avalée sans rien envoyer.
    #[test]
    fn l_autorepetition_ne_declenche_ni_maintien_ni_envoi() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("A"), true), Decision::default());
        m.definir_temps(10);
        m.evenement(k("VerrMaj"), true);
        m.definir_temps(20);
        assert_eq!(m.evenement(k("A"), true), Decision::default(), "A déjà enfoncée : pas une interruption");
        let encore = m.evenement(k("VerrMaj"), true);
        assert!(encore.avaler && encore.sorties.is_empty(), "l'autorépétition de la source est avalée");
        m.definir_temps(30);
        assert_eq!(m.evenement(k("VerrMaj"), false).sorties, vec![bas(k("Échap")), haut(k("Échap"))], "toujours un tap");
    }

    /// Le tap peut n'écrire qu'un texte, ou rien du tout (la source ne sert alors qu'à son maintien).
    #[test]
    fn le_tap_peut_ecrire_un_texte_ou_ne_rien_faire() {
        let mut m = moteur(&[Regle { texte: "(ツ)".into(), ..double("F13", "", "Ctrl", 200, true) }, double("F14", "", "Alt", 200, true)]);
        m.definir_temps(0);
        m.evenement(k("F13"), true);
        let tap = m.evenement(k("F13"), false);
        assert!(tap.avaler && tap.sorties.is_empty());
        assert_eq!(tap.texte, "(ツ)");
        m.evenement(k("F14"), true);
        let rien = m.evenement(k("F14"), false);
        assert!(rien.avaler && rien.sorties.is_empty() && rien.texte.is_empty());
    }

    /// ⛔ Couper le moteur (ou le secours) en pleine attente n'envoie aucun tap ; en plein maintien,
    /// il relâche `tenu`.
    #[test]
    fn couper_le_moteur_pendant_un_double_role_ne_laisse_rien_enfonce() {
        let mut m = moteur(&[double("VerrMaj", "Échap", "Ctrl", 200, true)]);
        m.definir_temps(0);
        m.evenement(k("VerrMaj"), true);
        assert!(m.desactiver().is_empty(), "en attente : rien n'a été pressé, rien à rendre");
        m.activer();
        m.definir_temps(1000);
        m.evenement(k("VerrMaj"), true);
        assert_eq!(m.tic(1200), vec![bas(k("Ctrl"))]);
        assert_eq!(m.desactiver(), vec![haut(k("Ctrl"))]);
        assert!(!m.a_des_repetitions());
    }

    /// Le délai, la combinaison avec le reste d'une règle et les clics sont contrôlés.
    #[test]
    fn un_double_role_est_borne_et_ne_se_melange_pas() {
        assert!(double("VerrMaj", "Échap", "Ctrl", 200, true).verifier().is_ok());
        assert!(double("VerrMaj", "", "Ctrl", 200, true).verifier().is_ok(), "un tap vide est permis");
        for delai in [0, 49, 2001, 100_000] {
            assert!(double("VerrMaj", "Échap", "Ctrl", delai, true).verifier().is_err(), "{delai}");
        }
        for delai in [50, 2000] {
            assert!(double("VerrMaj", "Échap", "Ctrl", delai, true).verifier().is_ok(), "{delai}");
        }
        let base = double("VerrMaj", "Échap", "Ctrl", 200, true);
        assert!(Regle { maintenu: vec![k("B")], ..base.clone() }.verifier().is_err());
        assert!(Regle { sequence: crate::win32::remappage_sequence::lire_sequence("A").unwrap(), ..base.clone() }.verifier().is_err());
        assert!(Regle { repetition: Repetition::Rafale(30), ..base.clone() }.verifier().is_err());
        let vide = Some(DoubleRole { tenu: vec![], ..DoubleRole::nouveau(vec![k("A")]) });
        assert!(Regle { double: vide.clone(), ..base.clone() }.verifier().is_ok(), "tenir sans rien produire : permis avec un tap");
        assert!(Regle { double: vide, vers: vec![], ..base.clone() }.verifier().is_err(), "ni tap ni tenu : rien à faire");
        assert!(double("F13", "A", "ClicGauche", 200, true).verifier().is_err(), "un clic exige un programme choisi");
        assert!(Regle { portee: Portee::Dans("jeu.exe".into()), ..double("F13", "A", "ClicGauche", 200, true) }
            .verifier()
            .is_ok());
    }

    fn en_couche(de: &str, vers: &str, couche: &str) -> Regle {
        Regle { couche: Some(k(couche)), ..regle(de, vers) }
    }

    /// ⭐ Une règle de couche n'agit que tant que la touche de couche est tenue ; celle-ci est avalée.
    #[test]
    fn une_couche_ne_vaut_que_tant_que_sa_touche_est_tenue() {
        let mut m = moteur(&[en_couche("H", "B", "VerrMaj")]);
        assert_eq!(m.evenement(k("H"), true), Decision::default(), "hors couche, H passe");
        m.evenement(k("H"), false);
        let c = m.evenement(k("VerrMaj"), true);
        assert!(c.avaler && c.sorties.is_empty(), "la touche de couche ne fait rien : {c:?}");
        assert!(m.evenement(k("VerrMaj"), true).avaler, "son autorépétition est avalée");
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("B"))]);
        assert_eq!(m.evenement(k("H"), false).sorties, vec![haut(k("B"))]);
        let fin = m.evenement(k("VerrMaj"), false);
        assert!(fin.avaler && fin.sorties.is_empty());
        assert_eq!(m.evenement(k("H"), true), Decision::default(), "couche quittée : H passe de nouveau");
    }

    /// Lâcher la couche avant la touche remappée relâche quand même ce qui avait été pressé.
    #[test]
    fn lacher_la_couche_avant_la_touche_ne_laisse_rien_enfonce() {
        let mut m = moteur(&[en_couche("H", "B", "VerrMaj")]);
        m.evenement(k("VerrMaj"), true);
        m.evenement(k("H"), true);
        m.evenement(k("VerrMaj"), false);
        assert_eq!(m.evenement(k("H"), false).sorties, vec![haut(k("B"))]);
    }

    /// La règle de couche l'emporte sur la règle ordinaire ; sans couche, l'ordinaire reprend.
    #[test]
    fn la_regle_de_couche_l_emporte_sur_la_regle_ordinaire() {
        let mut m = moteur(&[regle("H", "A"), en_couche("H", "B", "VerrMaj")]);
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("A"))]);
        m.evenement(k("H"), false);
        m.evenement(k("VerrMaj"), true);
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("B"))]);
    }

    /// Une touche de couche qui a sa propre règle la garde (pas avalée en plus).
    #[test]
    fn la_touche_de_couche_garde_sa_propre_regle() {
        let mut m = moteur(&[regle("VerrMaj", "F13"), en_couche("H", "B", "VerrMaj")]);
        assert_eq!(m.evenement(k("VerrMaj"), true).sorties, vec![bas(k("F13"))]);
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("B"))]);
    }

    /// La touche de couche ne peut pas être n'importe quoi ; deux couches pour une même source cohabitent.
    #[test]
    fn la_touche_de_couche_est_controlee() {
        assert!(en_couche("H", "B", "VerrMaj").verifier().is_ok());
        assert!(en_couche("H", "B", "H").verifier().is_err(), "couche = source");
        for t in ["Ctrl", "Maj", "Alt", "Échap"] {
            assert!(en_couche("H", "B", t).verifier().is_err(), "{t}");
        }
        assert!(en_couche("H", "B", "ClicGauche").verifier().is_err());
        let mut m = moteur(&[en_couche("H", "B", "VerrMaj"), en_couche("H", "C", "F13")]);
        m.evenement(k("F13"), true);
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("C"))], "la couche tenue choisit la règle");
    }

    /// ⭐ Tap = Échap, tenir = couche seule (rien n'est envoyé) : H devient B tant qu'on tient VerrMaj,
    /// sans modificateur ajouté et sans tap à la fin.
    #[test]
    fn le_double_role_et_la_couche_partagent_la_meme_touche() {
        let mut ordre = double("VerrMaj", "Échap", "Ctrl", 200, true);
        ordre.double = Some(DoubleRole { tenu: vec![], delai_ms: 200, interruption: true });
        let regles = [ordre, en_couche("H", "B", "VerrMaj")];
        // 1. Un tap donne Échap.
        let mut m = moteur(&regles);
        m.definir_temps(0);
        m.evenement(k("VerrMaj"), true);
        assert_eq!(m.evenement(k("VerrMaj"), false).sorties, vec![bas(k("Échap")), haut(k("Échap"))]);
        // 2. Une autre touche pendant l'attente : la couche agit, aucun modificateur, aucun tap après.
        m.definir_temps(1000);
        m.evenement(k("VerrMaj"), true);
        m.definir_temps(1050);
        assert_eq!(m.evenement(k("H"), true).sorties, vec![bas(k("B"))], "pas de Ctrl devant B");
        assert_eq!(m.evenement(k("H"), false).sorties, vec![haut(k("B"))]);
        m.definir_temps(1100);
        let fin = m.evenement(k("VerrMaj"), false);
        assert!(fin.avaler && fin.sorties.is_empty(), "plus de tap après avoir servi de couche : {fin:?}");
        // 3. Tenue longtemps sans rien d'autre : aucun envoi, aucun tap.
        m.definir_temps(2000);
        m.evenement(k("VerrMaj"), true);
        assert!(m.tic(2300).is_empty());
        assert!(!m.a_des_repetitions());
        assert!(m.evenement(k("VerrMaj"), false).sorties.is_empty());
    }

    fn bascule(de: &str, vers: &str) -> Regle {
        Regle { bascule: true, ..regle(de, vers) }
    }

    /// ⭐ Un appui verrouille la cible (elle reste tenue quand on lâche la source), le suivant la relâche.
    #[test]
    fn une_bascule_verrouille_puis_relache() {
        let mut m = moteur(&[bascule("X1", "W")]);
        let appui = m.evenement(k("X1"), true);
        assert!(appui.avaler);
        assert_eq!(appui.sorties, vec![bas(k("W"))]);
        assert!(m.evenement(k("X1"), true).sorties.is_empty(), "l'autorépétition de la source est avalée");
        let lache = m.evenement(k("X1"), false);
        assert!(lache.avaler && lache.sorties.is_empty(), "lâcher la source ne relâche pas W : {lache:?}");
        assert!(!m.a_des_repetitions(), "rien ne se répète : W reste simplement tenue");
        let second = m.evenement(k("X1"), true);
        assert_eq!(second.sorties, vec![haut(k("W"))], "le second appui relâche");
        assert!(m.evenement(k("X1"), false).sorties.is_empty());
        assert_eq!(m.evenement(k("X1"), true).sorties, vec![bas(k("W"))], "et le troisième reverrouille");
    }

    /// ⛔ Couper le moteur (ou le secours) relâche ce qui était verrouillé.
    #[test]
    fn couper_le_moteur_relache_ce_qui_est_verrouille() {
        let mut m = moteur(&[bascule("X1", "Ctrl+W")]);
        m.evenement(k("X1"), true);
        m.evenement(k("X1"), false);
        assert_eq!(m.desactiver(), vec![haut(k("W")), haut(k("Ctrl"))]);
        m.activer();
        assert_eq!(m.evenement(k("X1"), true).sorties, vec![bas(k("Ctrl")), bas(k("W"))], "repart de zéro");
    }

    #[test]
    fn la_bascule_est_controlee() {
        assert!(bascule("X1", "W").verifier().is_ok());
        assert!(Regle { vers: vec![], texte: "x".into(), ..bascule("X1", "W") }.verifier().is_err(), "il faut une touche");
        assert!(Regle { maintenu: vec![k("B")], ..bascule("X1", "W") }.verifier().is_err());
        assert!(Regle { repetition: Repetition::Rafale(30), ..bascule("X1", "W") }.verifier().is_err());
        assert!(Regle { double: Some(DoubleRole::nouveau(vec![k("A")])), ..bascule("X1", "W") }.verifier().is_err());
        assert!(bascule("X1", "ClicGauche").verifier().is_err(), "un clic exige un programme choisi");
    }

    fn avec_sequence(de: &str, sequence: &str, boucle: bool) -> Regle {
        Regle { vers: Vec::new(), sequence: crate::win32::remappage_sequence::lire_sequence(sequence).unwrap(), boucle, ..regle(de, "A") }
    }

    /// ⭐ La séquence part à l'appui (première étape tout de suite), se poursuit au fil des tics avec
    /// ses pauses, et la source est avalée avec son relâchement.
    #[test]
    fn une_sequence_se_joue_dans_le_temps_a_partir_de_l_appui() {
        let mut m = moteur(&[avec_sequence("F13", "A; attendre:200; B:50; C", false)]);
        m.definir_temps(1000);
        let d = m.evenement(k("F13"), true);
        assert!(d.avaler);
        assert_eq!(d.sorties, vec![bas(k("A")), haut(k("A"))], "la première étape part avec l'appui");
        assert!(m.a_des_repetitions(), "la minuterie doit tourner");
        assert!(m.tic(1000).is_empty(), "l'étape « attendre »");
        assert!(m.tic(1199).is_empty());
        assert_eq!(m.tic(1200), vec![bas(k("B"))]);
        assert!(m.tic(1249).is_empty());
        assert_eq!(m.tic(1250), vec![haut(k("B"))]);
        assert_eq!(m.tic(1250), vec![bas(k("C")), haut(k("C"))]);
        assert!(!m.a_des_repetitions(), "la séquence est finie : plus de minuterie");
        let fin = m.evenement(k("F13"), false);
        assert!(fin.avaler && fin.sorties.is_empty());
    }

    /// Sans boucle, relâcher le bouton NE coupe PAS la séquence ; un nouvel appui pendant qu'elle
    /// joue est avalé sans la relancer, et son relâchement aussi.
    #[test]
    fn relacher_ne_coupe_pas_une_sequence_simple_et_un_appui_pendant_la_lecture_est_ignore() {
        let mut m = moteur(&[avec_sequence("F13", "A; attendre:100; B", false)]);
        m.definir_temps(0);
        m.evenement(k("F13"), true);
        let lache = m.evenement(k("F13"), false);
        assert!(lache.avaler && lache.sorties.is_empty());
        let encore = m.evenement(k("F13"), true);
        assert!(encore.avaler && encore.sorties.is_empty(), "pas de seconde lecture en même temps");
        assert!(m.evenement(k("F13"), false).avaler, "son relâchement est avalé aussi");
        m.tic(0);
        assert_eq!(m.tic(100), vec![bas(k("B")), haut(k("B"))], "la séquence est allée au bout");
        assert_eq!(m.evenement(k("F13"), true).sorties, vec![bas(k("A")), haut(k("A"))], "elle peut repartir");
    }

    /// ⭐ En boucle : elle recommence tant que le bouton est tenu ; le lâcher l'arrête et relâche ce
    /// qu'elle tenait.
    #[test]
    fn une_boucle_dure_tant_que_le_bouton_est_tenu_et_relache_ce_qu_elle_tient() {
        let mut m = moteur(&[avec_sequence("F13", "A:300", true)]);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("F13"), true).sorties, vec![bas(k("A"))]);
        assert_eq!(m.tic(300), vec![haut(k("A"))]);
        assert_eq!(m.tic(300), vec![bas(k("A"))], "elle recommence");
        let fin = m.evenement(k("F13"), false);
        assert_eq!(fin.sorties, vec![haut(k("A"))], "le lâcher rend la touche tenue");
        assert!(!m.a_des_repetitions());
        assert!(m.tic(10_000).is_empty());
    }

    /// ⛔ La combinaison de secours et la coupure du moteur arrêtent TOUTES les séquences et relâchent
    /// ce qu'elles tenaient.
    #[test]
    fn le_secours_et_l_extinction_coupent_les_sequences() {
        let mut m = moteur(&[avec_sequence("F13", "Ctrl+A:5000", true)]);
        m.definir_temps(0);
        m.evenement(k("F13"), true);
        let mut sorties = m.desactiver();
        sorties.sort_by_key(|s| s.touche.nom());
        assert_eq!(sorties, vec![haut(k("A")), haut(k("Ctrl"))]);
        assert!(!m.a_des_repetitions());
        let mut s = moteur(&[avec_sequence("F13", "A:5000", true)]);
        s.definir_temps(0);
        s.evenement(k("F13"), true);
        let d = appuyer_secours(&mut s);
        assert!(d.secours && d.sorties.contains(&haut(k("A"))), "{d:?}");
        assert!(!s.a_des_repetitions());
    }

    /// Une séquence ne se mélange pas à « Produire » / « tenu », et rien à envoyer est refusé ; un clic
    /// dans une séquence exige un programme choisi.
    #[test]
    fn une_sequence_exclut_vers_et_maintenu_et_un_clic_exige_un_programme() {
        let s = avec_sequence("F13", "A", false);
        assert!(s.verifier().is_ok());
        assert!(Regle { vers: vec![k("B")], ..s.clone() }.verifier().is_err());
        assert!(Regle { maintenu: vec![k("B")], ..s.clone() }.verifier().is_err());
        assert!(Regle { boucle: true, ..regle("F13", "A") }.verifier().is_err(), "boucle sans séquence");
        assert!(avec_sequence("F13", "ClicGauche:30; attendre:100", true).verifier().is_err(), "clic partout");
        assert!(Regle { portee: Portee::Dans("jeu.exe".into()), ..avec_sequence("F13", "ClicGauche:30; attendre:100", true) }
            .verifier()
            .is_ok());
        let mut m = moteur(&[Regle { texte: "ok".into(), ..avec_sequence("F14", "A", false) }]);
        m.definir_temps(0);
        assert_eq!(m.evenement(k("F14"), true).texte, "ok", "texte puis séquence");
    }

    #[test]
    fn la_repetition_se_lit_et_s_ecrit_et_refuse_ce_qu_elle_ne_comprend_pas() {
        for r in [Repetition::Maintien, Repetition::Aucune, Repetition::Rafale(10), Repetition::Rafale(1000)] {
            assert_eq!(Repetition::lire(&r.ecrire()), Ok(r));
        }
        assert_eq!(Repetition::lire(""), Ok(Repetition::Maintien));
        assert_eq!(Repetition::lire(" RAFALE:50 "), Ok(Repetition::Rafale(50)));
        for mauvais in ["rafale", "rafale:", "rafale:9", "rafale:1001", "rafale:-5", "rafale:abc", "turbo", "rafale:5 0"] {
            assert!(Repetition::lire(mauvais).is_err(), "{mauvais:?}");
        }
    }

    #[test]
    fn la_cadence_suit_les_reglages_du_clavier_de_windows() {
        assert_eq!([0, 1, 2, 3, 9].map(delai_systeme), [250, 500, 750, 1000, 1000]);
        assert_eq!(intervalle_systeme(0), 400, "2,5 caractères par seconde");
        assert_eq!(intervalle_systeme(31), 33, "30 caractères par seconde");
        assert!(intervalle_systeme(15) > intervalle_systeme(16));
    }

    /// La répétition de la règle APPLIQUÉE à l'appui reste la même si on change de règles.
    #[test]
    fn changer_les_regles_ne_change_pas_la_repetition_d_une_touche_tenue() {
        let mut m = moteur(&[Regle { repetition: Repetition::Rafale(20), ..regle("F13", "T") }]);
        m.definir_temps(0);
        m.evenement(k("F13"), true);
        m.remplacer_regles(&[regle("F13", "T")]);
        assert_eq!(m.tic(20), vec![haut(k("T")), bas(k("T"))]);
    }

    #[test]
    fn la_premiere_regle_gagne_en_cas_de_doublon() {
        let mut m = moteur(&[regle("CapsLock", "Ctrl"), regle("CapsLock", "Alt")]);
        assert_eq!(m.evenement(k("CapsLock"), true).sorties, vec![bas(k("Ctrl"))]);
    }

    fn appuyer_secours(m: &mut Moteur) -> Decision {
        m.evenement(k("LCtrl"), true);
        m.evenement(k("RAlt"), true); // la droite compte comme la gauche
        m.evenement(k("LMaj"), true);
        m.evenement(k("Échap"), true)
    }

    #[test]
    fn la_combinaison_de_secours_coupe_le_moteur_et_relache_tout() {
        let mut m = moteur(&[regle("F13", "T")]);
        m.evenement(k("F13"), true);
        let d = appuyer_secours(&mut m);
        assert!(d.secours);
        assert!(!m.est_actif());
        assert!(d.sorties.contains(&haut(k("T"))));
        // le moteur éteint laisse tout passer
        assert_eq!(m.evenement(k("F13"), true), Decision::default());
    }

    /// ⛔ Remapper Ctrl ou Échap ne désarme pas le secours : il se lit sur les touches PHYSIQUES.
    #[test]
    fn le_secours_marche_meme_si_ses_touches_sont_remappees() {
        let mut m = moteur(&[regle("LCtrl", "F13"), regle("Échap", "F14"), regle("LMaj", "F15")]);
        assert!(appuyer_secours(&mut m).secours);
    }

    #[test]
    fn la_combinaison_incomplete_ne_declenche_rien() {
        let mut m = moteur(&[regle("F13", "T")]);
        m.evenement(k("LCtrl"), true);
        m.evenement(k("LMaj"), true);
        let d = m.evenement(k("Échap"), true);
        assert!(!d.secours && m.est_actif());
        // une touche relâchée n'est plus comptée
        m.evenement(k("LCtrl"), false);
        m.evenement(k("Échap"), false);
        m.evenement(k("LAlt"), true);
        assert!(!m.evenement(k("Échap"), true).secours);
    }
}
