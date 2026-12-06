//! ⭐ **LES CHOIX DE LA LECTURE À VOIX HAUTE** — DEMANDE (2026-12-03) : « choisir la voix dans les
//! réglages et changer de voix suivant la langue du texte à lire », et « choisir sur quelles sorties
//! audio envoyer le son ». Ce module ne tient que le FORMAT du fichier et la RÈGLE DE CHOIX, purs
//! et testés ; l'état vivant et l'essai sonore sont dans `lecture_voix`.
//!
//! Le fichier `lecture_voix.txt` (dossier de configuration) : une ligne `clé=valeur` chacune.
//!
//! ```text
//! voix.fr=fr_FR-siwis-medium
//! repli=en_US-lessac-medium
//! sortie={0.0.0.00000000}.{guid}
//! ```
//!
//! ⛔ Une ligne inconnue ou mal formée est IGNORÉE, jamais fatale : le fichier peut venir d'une
//! autre version, et une lecture qui ne démarre plus pour une ligne de trop serait pire que la ligne.

use std::collections::BTreeMap;

use crate::win32::tts_catalogue as catalogue;

/// Le nom du fichier, dans le dossier de configuration.
pub const FICHIER: &str = "lecture_voix.txt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reglages {
    /// Langue (`fr`, `en`…) → identifiant de la voix choisie pour elle.
    pub voix_par_langue: BTreeMap<String, String>,
    /// La voix des langues dont aucune voix n'est installée.
    pub repli: Option<String>,
    /// Les sorties audio choisies, par identifiant Windows. VIDE = la sortie par défaut.
    pub sorties: Vec<String>,
    /// Lire à voix haute chaque texte COPIÉ. ⛔ ÉTEINT par défaut : on copie des mots de passe,
    /// des adresses, des choses privées — rien ne doit parler sans que l'utilisateur l'ait voulu.
    pub lire_le_presse_papiers: bool,
    /// ⚠️ INVERSÉ À DESSEIN : la lecture des notifications est le but de la fonction, elle est donc
    /// ACTIVE par défaut (interrupteur allumé) ; ce drapeau, faux par défaut, la coupe.
    pub sans_notifications: bool,
    /// Applications (identifiant Windows) dont les notifications NE sont PAS lues.
    pub apps_muettes: Vec<String>,
    /// Les raccourcis globaux (voir `raccourci_lecture`) : `None` = le défaut, `aucun` = désactivé.
    pub raccourci_lire: Option<String>,
    pub raccourci_mp3: Option<String>,
}

fn ligne_valide(valeur: &str) -> bool {
    !valeur.is_empty() && !valeur.chars().any(char::is_control)
}

/// Lit le fichier. Tolérant : voir la doc du module.
pub fn analyser(texte: &str) -> Reglages {
    let mut r = Reglages::default();
    for ligne in texte.lines() {
        let Some((cle, valeur)) = ligne.split_once('=') else { continue };
        let (cle, valeur) = (cle.trim(), valeur.trim());
        if !ligne_valide(valeur) {
            continue;
        }
        if let Some(langue) = cle.strip_prefix("voix.") {
            if !langue.is_empty() {
                r.voix_par_langue.insert(langue.to_string(), valeur.to_string());
            }
        } else if cle == "repli" {
            r.repli = Some(valeur.to_string());
        } else if cle == "notifications" {
            r.sans_notifications = valeur == "non";
        } else if cle == "muette" && !r.apps_muettes.iter().any(|a| a == valeur) {
            r.apps_muettes.push(valeur.to_string());
        } else if cle == "raccourci_lire" {
            r.raccourci_lire = Some(valeur.to_string());
        } else if cle == "raccourci_mp3" {
            r.raccourci_mp3 = Some(valeur.to_string());
        } else if cle == "presse_papiers" {
            r.lire_le_presse_papiers = valeur == "oui";
        } else if cle == "sortie" && !r.sorties.iter().any(|s| s == valeur) {
            r.sorties.push(valeur.to_string());
        }
    }
    r
}

/// Le contenu du fichier. `analyser(&serialiser(r)) == r` pour tout réglage valide.
pub fn serialiser(r: &Reglages) -> String {
    let mut sortie = String::new();
    for (langue, id) in &r.voix_par_langue {
        sortie.push_str(&format!("voix.{langue}={id}\n"));
    }
    if let Some(id) = &r.repli {
        sortie.push_str(&format!("repli={id}\n"));
    }
    for id in &r.sorties {
        sortie.push_str(&format!("sortie={id}\n"));
    }
    if r.lire_le_presse_papiers {
        sortie.push_str("presse_papiers=oui\n");
    }
    if r.sans_notifications {
        sortie.push_str("notifications=non\n");
    }
    for app in &r.apps_muettes {
        sortie.push_str(&format!("muette={app}\n"));
    }
    if let Some(c) = &r.raccourci_lire {
        sortie.push_str(&format!("raccourci_lire={c}\n"));
    }
    if let Some(c) = &r.raccourci_mp3 {
        sortie.push_str(&format!("raccourci_mp3={c}\n"));
    }
    sortie
}

impl Reglages {
    /// **LA VOIX POUR UNE LANGUE**, parmi les voix `installees` :
    /// 1. celle que l'utilisateur a choisie pour cette langue, si elle est installée ;
    /// 2. sinon la première voix installée de cette langue (ordre du catalogue) ;
    /// 3. sinon la voix de repli, si elle est installée ;
    /// 4. sinon n'importe quelle voix installée (ordre du catalogue) ;
    /// 5. `None` si aucune voix n'est installée.
    ///
    /// Une langue SANS voix tombe donc sur le repli plutôt que sur le silence.
    pub fn voix_pour(&self, langue: &str, installees: &[String]) -> Option<String> {
        let est_installee = |id: &str| installees.iter().any(|i| i == id);
        if let Some(id) = self.voix_par_langue.get(langue).filter(|id| est_installee(id)) {
            return Some(id.clone());
        }
        if let Some(v) = catalogue::voix_de_la_langue(langue).find(|v| est_installee(v.id)) {
            return Some(v.id.to_string());
        }
        if let Some(id) = self.repli.as_ref().filter(|id| est_installee(id)) {
            return Some(id.clone());
        }
        catalogue::toutes().find(|v| est_installee(v.id)).map(|v| v.id.to_string())
    }

    /// La voix de repli EFFECTIVE : le choix s'il est installé, sinon la première installée.
    pub fn repli_effectif(&self, installees: &[String]) -> Option<String> {
        let est_installee = |id: &str| installees.iter().any(|i| i == id);
        self.repli
            .as_ref()
            .filter(|id| est_installee(id))
            .cloned()
            .or_else(|| catalogue::toutes().find(|v| est_installee(v.id)).map(|v| v.id.to_string()))
    }

    /// Choisit la voix d'une langue. Refuse (`false`) un identifiant inconnu ou d'une AUTRE langue.
    pub fn choisir_voix(&mut self, langue: &str, id: &str) -> bool {
        match catalogue::voix_par_id(id) {
            Some(v) if v.langue == langue => {
                self.voix_par_langue.insert(langue.to_string(), id.to_string());
                true
            }
            _ => false,
        }
    }

    /// Choisit la voix de repli. Refuse un identifiant inconnu.
    pub fn choisir_repli(&mut self, id: &str) -> bool {
        if catalogue::voix_par_id(id).is_none() {
            return false;
        }
        self.repli = Some(id.to_string());
        true
    }

    /// Rend (ou retire) la parole à une application. Rend `true` si elle est MUETTE après le geste.
    pub fn basculer_app_muette(&mut self, aumid: &str) -> bool {
        if let Some(position) = self.apps_muettes.iter().position(|a| a == aumid) {
            self.apps_muettes.remove(position);
            false
        } else {
            self.apps_muettes.push(aumid.to_string());
            true
        }
    }

    /// Cette notification doit-elle être lue ? Non si les notifications sont coupées ou si
    /// l'application est muette.
    pub fn notification_a_lire(&self, aumid: &str) -> bool {
        !self.sans_notifications && !self.apps_muettes.iter().any(|a| a == aumid)
    }

    /// Coche ou décoche une sortie. Rend `true` si elle est choisie APRÈS le geste.
    pub fn basculer_sortie(&mut self, id: &str) -> bool {
        if let Some(position) = self.sorties.iter().position(|s| s == id) {
            self.sorties.remove(position);
            false
        } else {
            self.sorties.push(id.to_string());
            true
        }
    }
}

/// La phrase de l'essai sonore (« Écouter »), dans la langue de la voix.
pub fn phrase_d_essai(langue: &str) -> &'static str {
    match langue {
        "fr" => "Bonjour, ceci est un essai de la lecture à voix haute.",
        "es" => "Hola, esta es una prueba de la lectura en voz alta.",
        "de" => "Hallo, das ist ein Test der Vorlesefunktion.",
        "it" => "Ciao, questa è una prova della lettura ad alta voce.",
        "pt" => "Olá, este é um teste da leitura em voz alta.",
        "nl" => "Hallo, dit is een test van de voorleesfunctie.",
        "ru" => "Здравствуйте, это проверка чтения вслух.",
        "ar" => "مرحبا، هذه تجربة للقراءة بصوت عال.",
        "zh" => "你好，这是朗读功能的测试。",
        "hi" => "नमस्ते, यह पढ़कर सुनाने की सुविधा का परीक्षण है।",
        _ => "Hello, this is a test of the read aloud feature.",
    }
}

pub fn charger() -> Reglages {
    crate::config::config_path(FICHIER)
        .and_then(|chemin| std::fs::read_to_string(chemin).ok())
        .map(|texte| analyser(&texte))
        .unwrap_or_default()
}

pub fn enregistrer(r: &Reglages) {
    crate::config::write_config(FICHIER, serialiser(r));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_raccourcis_choisis_survivent_au_rechargement() {
        let r = Reglages { raccourci_lire: Some("Ctrl+Maj+Y".into()), raccourci_mp3: Some("aucun".into()), ..Reglages::default() };
        assert_eq!(analyser(&serialiser(&r)), r);
        assert_eq!(analyser("").raccourci_lire, None, "rien d'écrit : le défaut");
    }

    fn ids(liste: &[&str]) -> Vec<String> {
        liste.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn le_fichier_fait_l_aller_retour() {
        let mut r = Reglages::default();
        assert!(r.choisir_voix("fr", "fr_FR-tom-medium"));
        assert!(r.choisir_repli("en_US-lessac-medium"));
        r.basculer_sortie("{0.0.0.00000000}.{abc}");
        r.basculer_sortie("{0.0.0.00000000}.{def}");
        assert_eq!(analyser(&serialiser(&r)), r);
    }

    #[test]
    fn un_fichier_abime_ne_casse_rien() {
        let r = analyser("n'importe quoi\nvoix.fr=\n=x\nrepli=ok\nsortie=a\nsortie=a\ninconnu=1\nvoix.=x\n");
        assert_eq!(r.repli.as_deref(), Some("ok"));
        assert_eq!(r.sorties, ids(&["a"]), "une sortie citée deux fois n'est gardée qu'une fois");
        assert!(r.voix_par_langue.is_empty());
    }

    #[test]
    fn le_choix_de_l_utilisateur_gagne_s_il_est_installe() {
        let mut r = Reglages::default();
        r.choisir_voix("fr", "fr_FR-tom-medium");
        let installees = ids(&["fr_FR-siwis-medium", "fr_FR-tom-medium"]);
        assert_eq!(r.voix_pour("fr", &installees).as_deref(), Some("fr_FR-tom-medium"));
    }

    #[test]
    fn un_choix_desinstalle_retombe_sur_une_voix_de_la_meme_langue() {
        let mut r = Reglages::default();
        r.choisir_voix("fr", "fr_FR-tom-medium");
        let installees = ids(&["fr_FR-siwis-medium"]);
        assert_eq!(r.voix_pour("fr", &installees).as_deref(), Some("fr_FR-siwis-medium"));
    }

    #[test]
    fn une_langue_sans_voix_prend_le_repli_puis_n_importe_quelle_voix() {
        let mut r = Reglages::default();
        let installees = ids(&["fr_FR-siwis-medium", "en_US-lessac-medium"]);
        assert_eq!(r.voix_pour("de", &installees).as_deref(), Some("fr_FR-siwis-medium"), "sans repli : la première installée");
        r.choisir_repli("en_US-lessac-medium");
        assert_eq!(r.voix_pour("de", &installees).as_deref(), Some("en_US-lessac-medium"));
        assert_eq!(r.voix_pour("de", &[]), None, "rien d'installé : pas de voix");
    }

    #[test]
    fn on_ne_choisit_pas_la_voix_d_une_autre_langue_ni_une_voix_inconnue() {
        let mut r = Reglages::default();
        assert!(!r.choisir_voix("fr", "en_US-lessac-medium"));
        assert!(!r.choisir_voix("fr", "voix-inventee"));
        assert!(!r.choisir_repli("voix-inventee"));
        assert_eq!(r, Reglages::default());
    }

    #[test]
    fn le_presse_papiers_est_eteint_par_defaut_et_fait_l_aller_retour() {
        assert!(!Reglages::default().lire_le_presse_papiers);
        assert!(!analyser("").lire_le_presse_papiers);
        assert!(!analyser("presse_papiers=peut-etre").lire_le_presse_papiers);
        let r = Reglages { lire_le_presse_papiers: true, ..Reglages::default() };
        assert!(analyser(&serialiser(&r)).lire_le_presse_papiers);
    }

    #[test]
    fn les_notifications_sont_lues_par_defaut_sauf_application_muette() {
        let mut r = Reglages::default();
        assert!(r.notification_a_lire("Discord"));
        assert!(r.basculer_app_muette("Discord"));
        assert!(!r.notification_a_lire("Discord"));
        assert!(r.notification_a_lire("Autre"));
        assert_eq!(analyser(&serialiser(&r)), r, "le silence d'une application survit au rechargement");
        assert!(!r.basculer_app_muette("Discord"));
        r.sans_notifications = true;
        assert!(!r.notification_a_lire("Autre"), "notifications coupées : aucune application n'est lue");
        assert_eq!(analyser(&serialiser(&r)), r);
    }

    #[test]
    fn cocher_deux_fois_une_sortie_la_decoche() {
        let mut r = Reglages::default();
        assert!(r.basculer_sortie("x"));
        assert!(!r.basculer_sortie("x"));
        assert!(r.sorties.is_empty());
    }

    #[test]
    fn chaque_langue_du_catalogue_a_sa_phrase_d_essai() {
        for langue in catalogue::langues() {
            let phrase = phrase_d_essai(langue);
            assert!(!phrase.is_empty());
            if langue != "en" {
                assert_ne!(phrase, phrase_d_essai("en"), "la phrase de {langue} est celle de l'anglais");
            }
        }
    }
}
