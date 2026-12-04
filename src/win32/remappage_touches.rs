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
//! * Les boutons gauche et droit de la souris n'ont PAS de nom : on ne peut pas les prendre pour
//!   source, donc on ne peut pas se couper la souris.
//!
//! Les touches sont désignées par leur **code virtuel** tel que le crochet bas niveau le donne
//! (gauche/droite distingués : `LCtrl` ≠ `RCtrl`). « Ctrl », « Maj », « Alt » et « Win » seuls
//! désignent la touche GAUCHE.

use std::collections::{HashMap, HashSet};

/// Un bouton de souris remappable. Gauche et droit sont EXCLUS (voir l'en-tête du module).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bouton {
    Milieu,
    X1,
    X2,
}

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
            Touche::Clavier(vk) => nom_clavier(vk),
        }
    }

    /// Lit un nom (casse et accents indifférents pour les noms de la table). Rend `None` pour tout
    /// ce qui n'est pas reconnu — ⛔ y compris `Gauche`-souris et `Droit`-souris, qui n'existent pas.
    pub fn depuis_nom(texte: &str) -> Option<Touche> {
        let t = texte.trim();
        match t.to_lowercase().as_str() {
            "milieu" | "molette" | "middle" => return Some(Touche::Souris(Bouton::Milieu)),
            "x1" | "précédent" | "back" => return Some(Touche::Souris(Bouton::X1)),
            "x2" | "suivant" | "forward" => return Some(Touche::Souris(Bouton::X2)),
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

/// Une règle : quand `de` est enfoncée, on envoie `vers` (une touche ou une combinaison, dans
/// l'ordre d'appui).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Regle {
    pub de: Touche,
    pub vers: Vec<Touche>,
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
    /// La combinaison de secours vient d'être reconnue : le moteur s'est coupé.
    pub secours: bool,
}

/// L'état du remappage.
#[derive(Default)]
pub struct Moteur {
    regles: HashMap<Touche, Vec<Touche>>,
    /// Source tenue → les cibles qu'on a pressées pour elle (c'est CELLES-là qu'on relâchera).
    tenues: HashMap<Touche, Vec<Touche>>,
    /// Les touches physiquement enfoncées (suivies même si on les remappe).
    physiques: HashSet<Touche>,
    actif: bool,
}

impl Moteur {
    /// Un moteur ÉTEINT, sans règle.
    pub fn nouveau() -> Self {
        Self::default()
    }

    pub fn est_actif(&self) -> bool {
        self.actif
    }

    /// Remplace les règles (le chargement d'une autre configuration). ⛔ Ne touche PAS à `tenues` :
    /// une touche déjà enfoncée sous l'ancienne règle se relâchera sous l'ancienne règle. En cas de
    /// doublon de source, la PREMIÈRE règle gagne.
    pub fn remplacer_regles(&mut self, regles: &[Regle]) {
        self.regles.clear();
        for r in regles {
            self.regles.entry(r.de).or_insert_with(|| r.vers.clone());
        }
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
        for (_, cibles) in self.tenues.drain() {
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
            return Decision { avaler: false, sorties, secours: true };
        }
        if !self.actif {
            return Decision::default();
        }
        if bas {
            self.appui(touche)
        } else {
            self.relachement(touche)
        }
    }

    fn appui(&mut self, source: Touche) -> Decision {
        if let Some(cibles) = self.tenues.get(&source) {
            // Répétition automatique : on répète la DERNIÈRE touche de la cible (comme un vrai
            // clavier), jamais un bouton de souris (une rafale de clics serait un défaut).
            let sorties = match cibles.last() {
                Some(&dernier @ Touche::Clavier(_)) => vec![Sortie { touche: dernier, bas: true }],
                _ => Vec::new(),
            };
            return Decision { avaler: true, sorties, secours: false };
        }
        let Some(cibles) = self.regles.get(&source).cloned() else {
            return Decision::default();
        };
        let sorties = cibles.iter().map(|&touche| Sortie { touche, bas: true }).collect();
        self.tenues.insert(source, cibles);
        Decision { avaler: true, sorties, secours: false }
    }

    fn relachement(&mut self, source: Touche) -> Decision {
        match self.tenues.remove(&source) {
            Some(cibles) => Decision {
                avaler: true,
                sorties: cibles.iter().rev().map(|&touche| Sortie { touche, bas: false }).collect(),
                secours: false,
            },
            None => Decision::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(nom: &str) -> Touche {
        Touche::depuis_nom(nom).unwrap_or_else(|| panic!("nom inconnu : {nom}"))
    }

    fn regle(de: &str, vers: &str) -> Regle {
        Regle { de: k(de), vers: lire_combinaison(vers).unwrap() }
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
        for nom in ["Clic", "ButtonLeft", "ClicGauche", "LButton", "RButton", "", "Ctrl+", "n'importe quoi"] {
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

    #[test]
    fn la_repetition_automatique_repete_la_derniere_touche_et_jamais_un_bouton() {
        let mut m = moteur(&[regle("F13", "Ctrl+T"), regle("F14", "Milieu")]);
        m.evenement(k("F13"), true);
        let d = m.evenement(k("F13"), true);
        assert!(d.avaler);
        assert_eq!(d.sorties, vec![bas(k("T"))]);
        m.evenement(k("F14"), true);
        let d = m.evenement(k("F14"), true);
        assert!(d.avaler && d.sorties.is_empty(), "pas de rafale de clics");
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
