//! **LA RECHERCHE UNIQUE** — DEMANDE (2026-12-03), idée n°5 du relevé de PearUI :
//! « une recherche unique : applis, fichiers, réglages, commandes, calculs ». Les FICHIERS
//! restent à Everything (`win32::everything`) ; ce module ajoute, au-dessus d'eux, ce qui
//! se calcule ici et tout de suite :
//!
//! * **un calcul** (`win32::calculatrice::evaluer`) — « 12*(3+4) » donne « = 84 », qu'Entrée copie ;
//! * **les applications** du menu Démarrer (le cache `apps_cache.toml`, jamais un balayage) ;
//! * **les pages des Paramètres Windows** (une table fixe d'URI `ms-settings:`) ;
//! * **les commandes d'alimentation** — verrouiller, veille, redémarrer, éteindre, déconnecter.
//!
//! ⛔ **LA PAGE NE DÉSIGNE JAMAIS UNE CIBLE LIBRE** : elle renvoie un NOM d'application, un
//! IDENTIFIANT de page ou de commande, que `cef_recherche` retrouve dans les tables d'ici. Un
//! `ms-settings:` ou une commande qui n'est pas dans la table est refusé — la page ne peut pas
//! faire lancer autre chose que ce que ce module a proposé.
//!
//! ⚠️ **LES COMMANDES DESTRUCTRICES DEMANDENT CONFIRMATION** — c'est `power::execute` qui la
//! pose (redémarrer, éteindre, déconnecter) ; verrouiller et la veille restent immédiates,
//! comme dans le menu Alimentation.

use crate::win32::calculatrice::{self, Angle};

/// Combien de lignes de chaque genre, au plus : la liste des fichiers ne doit pas disparaître.
const MAX_APPLIS: usize = 6;
const MAX_REGLAGES: usize = 4;
const MAX_COMMANDES: usize = 3;
/// Réglages et commandes ne se proposent qu'à partir de ce nombre de caractères : une seule
/// lettre les ferait tous apparaître.
const MIN_CARACTERES_REGLAGES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Calcul,
    Appli,
    Reglage,
    Commande,
}

impl Genre {
    pub fn nom(self) -> &'static str {
        match self {
            Genre::Calcul => "calcul",
            Genre::Appli => "appli",
            Genre::Reglage => "reglage",
            Genre::Commande => "commande",
        }
    }
}

/// Une ligne proposée. `arg` est ce que la page renvoie telle quelle : le résultat à copier,
/// le nom de l'application, l'identifiant du réglage ou de la commande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    pub genre: Genre,
    pub titre: String,
    pub detail: String,
    pub arg: String,
    /// Clé d'icône de `cef_recherche` (`fichier:<chemin>`), ou vide : l'emoji du genre reste.
    pub icone: String,
}

// ---------------------------------------------------------------------------
// LES TABLES
// ---------------------------------------------------------------------------

/// `(identifiant, libellé, URI, mots-clés)` — les mots-clés sont en minuscules sans accent.
const REGLAGES: &[(&str, &str, &str, &str)] = &[
    ("affichage", "Affichage", "ms-settings:display", "ecran resolution luminosite display moniteur"),
    ("son", "Son", "ms-settings:sound", "audio volume sound haut-parleur micro"),
    ("notifications", "Notifications", "ms-settings:notifications", "alertes notifications focus"),
    ("alimentation", "Alimentation et batterie", "ms-settings:powersleep", "veille batterie energie power sleep"),
    ("stockage", "Stockage", "ms-settings:storagesense", "disque espace storage nettoyage"),
    ("bluetooth", "Bluetooth et appareils", "ms-settings:bluetooth", "appareils peripheriques bluetooth devices"),
    ("imprimantes", "Imprimantes et scanners", "ms-settings:printers", "imprimante scanner printer"),
    ("souris", "Souris", "ms-settings:mousetouchpad", "pointeur curseur mouse pave tactile touchpad"),
    ("clavier", "Saisie et clavier", "ms-settings:typing", "clavier saisie typing keyboard"),
    ("reseau", "Réseau et Internet", "ms-settings:network", "internet network ethernet connexion"),
    ("wifi", "Wi-Fi", "ms-settings:network-wifi", "wifi sans fil wireless"),
    ("vpn", "VPN", "ms-settings:network-vpn", "vpn reseau prive"),
    ("avion", "Mode avion", "ms-settings:network-airplanemode", "airplane radio"),
    ("fond", "Arrière-plan", "ms-settings:personalization-background", "fond ecran wallpaper background bureau"),
    ("couleurs", "Couleurs", "ms-settings:colors", "theme sombre clair dark mode accent colors"),
    ("themes", "Thèmes", "ms-settings:themes", "themes personnalisation"),
    ("verrouillage", "Écran de verrouillage", "ms-settings:lockscreen", "lock ecran verrouillage"),
    ("barre", "Barre des tâches", "ms-settings:taskbar", "taskbar taches barre"),
    ("applis", "Applications installées", "ms-settings:appsfeatures", "programmes desinstaller apps features"),
    ("defaut", "Applications par défaut", "ms-settings:defaultapps", "default navigateur ouvrir avec"),
    ("demarrage", "Applications au démarrage", "ms-settings:startupapps", "startup lancement automatique"),
    ("comptes", "Comptes", "ms-settings:yourinfo", "utilisateur compte profil account"),
    ("heure", "Date et heure", "ms-settings:dateandtime", "fuseau horaire time zone clock"),
    ("langue", "Langue et région", "ms-settings:regionlanguage", "region language clavier format"),
    ("accessibilite", "Accessibilité", "ms-settings:easeofaccess", "accessibility narrateur loupe contraste"),
    ("confidentialite", "Confidentialité et sécurité", "ms-settings:privacy", "privacy securite permissions"),
    ("localisation", "Localisation", "ms-settings:privacy-location", "location gps position"),
    ("microphone", "Confidentialité du microphone", "ms-settings:privacy-microphone", "micro privacy"),
    ("camera", "Confidentialité de la caméra", "ms-settings:privacy-webcam", "webcam privacy"),
    ("update", "Windows Update", "ms-settings:windowsupdate", "mises a jour update"),
    ("sauvegarde", "Sauvegarde", "ms-settings:backup", "backup restauration"),
    ("recuperation", "Récupération", "ms-settings:recovery", "recovery reinitialiser reset"),
    ("facultatives", "Fonctionnalités facultatives", "ms-settings:optionalfeatures", "optional features"),
    ("apropos", "À propos de votre PC", "ms-settings:about", "about version windows nom du pc specifications"),
];

/// `(identifiant, libellé, mots-clés)`.
const COMMANDES: &[(&str, &str, &str)] = &[
    ("verrouiller", "Verrouiller la session", "lock bloquer"),
    ("veille", "Mettre en veille", "sleep suspendre"),
    ("redemarrer", "Redémarrer", "restart reboot relancer"),
    ("eteindre", "Éteindre", "shutdown arreter power off"),
    ("deconnecter", "Se déconnecter", "logoff fermer la session sign out"),
];

/// L'URI de la page de réglages `id` — `None` si elle n'est pas dans la table.
pub fn uri_du_reglage(id: &str) -> Option<&'static str> {
    REGLAGES.iter().find(|r| r.0 == id).map(|r| r.2)
}

/// Vrai si `id` est une commande de la table.
pub fn commande_connue(id: &str) -> bool {
    COMMANDES.iter().any(|c| c.0 == id)
}

// ---------------------------------------------------------------------------
// LA CORRESPONDANCE
// ---------------------------------------------------------------------------

/// Minuscules et sans accent : « Éteindre » et « eteindre » se valent.
pub fn normaliser(texte: &str) -> String {
    texte
        .chars()
        .flat_map(|c| c.to_lowercase())
        .flat_map(|c| match c {
            'à' | 'â' | 'ä' => "a".chars().collect::<Vec<_>>(),
            'é' | 'è' | 'ê' | 'ë' => vec!['e'],
            'î' | 'ï' => vec!['i'],
            'ô' | 'ö' => vec!['o'],
            'ù' | 'û' | 'ü' => vec!['u'],
            'ç' => vec!['c'],
            'œ' => vec!['o', 'e'],
            autre => vec![autre],
        })
        .collect()
}

/// Le rang d'un mot de la recherche dans un champ : 0 = le champ entier, 1 = son début,
/// 2 = le début d'un de ses mots, 3 = ailleurs dedans. `None` : absent.
fn rang_du_mot(champ: &str, mot: &str) -> Option<u8> {
    if champ == mot {
        return Some(0);
    }
    if champ.starts_with(mot) {
        return Some(1);
    }
    let debut_de_mot = champ.match_indices(mot).any(|(i, _)| {
        champ[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric())
    });
    if debut_de_mot {
        return Some(2);
    }
    champ.contains(mot).then_some(3)
}

/// Le rang d'une entrée pour la recherche : CHAQUE mot doit se trouver dans le titre ou
/// dans les mots-clés ; le rang est celui du moins bon mot (un mot trouvé seulement dans les
/// mots-clés compte 4). `None` si un mot manque.
fn rang(titre: &str, mots_cles: &str, mots: &[String]) -> Option<u8> {
    let titre = normaliser(titre);
    let mut pire = 0;
    for mot in mots {
        let meilleur = rang_du_mot(&titre, mot).or_else(|| mots_cles.contains(mot.as_str()).then_some(4))?;
        pire = pire.max(meilleur);
    }
    Some(pire)
}

fn les_mots(recherche: &str) -> Vec<String> {
    normaliser(recherche).split_whitespace().map(str::to_string).collect()
}

/// Les `max` meilleures entrées : par rang, puis par ordre alphabétique du titre.
fn meilleures<T>(mut candidats: Vec<(u8, String, T)>, max: usize) -> Vec<T> {
    candidats.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidats.into_iter().take(max).map(|c| c.2).collect()
}

// ---------------------------------------------------------------------------
// LE CALCUL
// ---------------------------------------------------------------------------

/// Vrai si `texte` ressemble à un calcul : un chiffre, et autre chose qu'un nombre seul
/// (« 42 » et « -3 » ne sont pas des calculs ; « 2+2 », « sqrt(9) », « 5! » le sont).
fn ressemble_a_un_calcul(texte: &str) -> bool {
    let t = texte.trim();
    t.chars().any(|c| c.is_ascii_digit())
        && t.trim_start_matches(['-', '+']).chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '(' | '!' | '%' | '×' | '÷'))
}

/// Le calcul de `texte`, s'il en est un et qu'il s'évalue.
pub fn calcul(texte: &str) -> Option<Local> {
    if !ressemble_a_un_calcul(texte) {
        return None;
    }
    let valeur = calculatrice::evaluer(texte.trim(), Angle::Degres, 0.0).ok()?;
    let resultat = calculatrice::formater(valeur);
    Some(Local {
        genre: Genre::Calcul,
        titre: format!("= {resultat}"),
        detail: format!("{} — Entrée copie le résultat", texte.trim()),
        arg: resultat,
        icone: String::new(),
    })
}

// ---------------------------------------------------------------------------
// LES RÉGLAGES ET LES COMMANDES
// ---------------------------------------------------------------------------

pub fn reglages(recherche: &str) -> Vec<Local> {
    let mots = les_mots(recherche);
    if mots.is_empty() || recherche.trim().chars().count() < MIN_CARACTERES_REGLAGES {
        return Vec::new();
    }
    let candidats = REGLAGES
        .iter()
        .filter_map(|&(id, titre, _, cles)| {
            let r = rang(titre, cles, &mots)?;
            let local = Local {
                genre: Genre::Reglage,
                titre: titre.to_string(),
                detail: "Paramètres Windows".to_string(),
                arg: id.to_string(),
                icone: String::new(),
            };
            Some((r, titre.to_string(), local))
        })
        .collect();
    meilleures(candidats, MAX_REGLAGES)
}

pub fn commandes(recherche: &str) -> Vec<Local> {
    let mots = les_mots(recherche);
    if mots.is_empty() || recherche.trim().chars().count() < MIN_CARACTERES_REGLAGES {
        return Vec::new();
    }
    let candidats = COMMANDES
        .iter()
        .filter_map(|&(id, titre, cles)| {
            let r = rang(titre, cles, &mots)?;
            let confirmation = matches!(id, "redemarrer" | "eteindre" | "deconnecter");
            let local = Local {
                genre: Genre::Commande,
                titre: titre.to_string(),
                detail: if confirmation { "Commande — demande confirmation" } else { "Commande" }.to_string(),
                arg: id.to_string(),
                icone: String::new(),
            };
            Some((r, titre.to_string(), local))
        })
        .collect();
    meilleures(candidats, MAX_COMMANDES)
}

// ---------------------------------------------------------------------------
// LES APPLICATIONS
// ---------------------------------------------------------------------------

/// `(nom, description, chemin du raccourci s'il y en a un)` — de quoi chercher sans garder
/// les `AppEntry` entiers (ni leurs icônes) dans cette couche testable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliConnue {
    pub nom: String,
    pub description: String,
    pub raccourci: Option<String>,
}

pub fn applis(recherche: &str, connues: &[AppliConnue]) -> Vec<Local> {
    let mots = les_mots(recherche);
    if mots.is_empty() {
        return Vec::new();
    }
    let candidats = connues
        .iter()
        .filter_map(|a| {
            let r = rang(&a.nom, &normaliser(&a.description), &mots)?;
            let local = Local {
                genre: Genre::Appli,
                titre: a.nom.clone(),
                detail: if a.description.is_empty() { "Application".to_string() } else { a.description.clone() },
                arg: a.nom.clone(),
                icone: a.raccourci.as_ref().map(|c| format!("fichier:{c}")).unwrap_or_default(),
            };
            Some((r, normaliser(&a.nom), local))
        })
        .collect();
    meilleures(candidats, MAX_APPLIS)
}

/// Tout ce qui s'ajoute aux fichiers pour `recherche`, dans l'ordre d'affichage : le calcul,
/// les applications, les réglages, les commandes.
pub fn tout(recherche: &str, connues: &[AppliConnue]) -> Vec<Local> {
    let mut lignes: Vec<Local> = calcul(recherche).into_iter().collect();
    lignes.extend(applis(recherche, connues));
    lignes.extend(reglages(recherche));
    lignes.extend(commandes(recherche));
    lignes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appli(nom: &str, description: &str) -> AppliConnue {
        AppliConnue { nom: nom.into(), description: description.into(), raccourci: Some(format!(r"C:\Menu\{nom}.lnk")) }
    }

    fn titres(l: &[Local]) -> Vec<&str> {
        l.iter().map(|x| x.titre.as_str()).collect()
    }

    #[test]
    fn la_normalisation_ignore_la_casse_et_les_accents() {
        assert_eq!(normaliser("Éteindre l'Écran"), "eteindre l'ecran");
        assert_eq!(normaliser("Cœur ÇA"), "coeur ca");
    }

    #[test]
    fn un_calcul_s_evalue_et_un_nombre_seul_n_en_est_pas_un() {
        let c = calcul("12*(3+4)").expect("un calcul");
        assert_eq!(c.titre, "= 84");
        assert_eq!(c.arg, "84");
        assert_eq!(c.genre, Genre::Calcul);
        assert!(calcul("42").is_none(), "un nombre seul");
        assert!(calcul("-3").is_none(), "un nombre signé");
        assert!(calcul("firefox").is_none(), "un mot");
        assert!(calcul("2+").is_none(), "expression mal formée");
        assert!(calcul("1/0").is_none(), "résultat infini");
    }

    #[test]
    fn les_applis_se_trouvent_par_le_debut_d_un_mot_avant_le_milieu() {
        let connues = [appli("Notepad++", ""), appli("Éditeur de texte", "Notes rapides"), appli("Bloc-notes", "")];
        let r = applis("note", &connues);
        assert_eq!(titres(&r), vec!["Notepad++", "Bloc-notes", "Éditeur de texte"], "début, début de mot, mots-clés");
        assert_eq!(r[0].arg, "Notepad++");
        assert_eq!(r[0].icone, r"fichier:C:\Menu\Notepad++.lnk");
    }

    #[test]
    fn chaque_mot_de_la_recherche_doit_correspondre() {
        let connues = [appli("Visual Studio Code", ""), appli("Visual Studio", "")];
        assert_eq!(titres(&applis("visual code", &connues)), vec!["Visual Studio Code"]);
        assert!(applis("visual zzz", &connues).is_empty());
        assert!(applis("   ", &connues).is_empty());
    }

    #[test]
    fn les_applis_sont_limitees_pour_laisser_la_place_aux_fichiers() {
        let connues: Vec<AppliConnue> = (0..20).map(|i| appli(&format!("Outil {i:02}"), "")).collect();
        assert_eq!(applis("outil", &connues).len(), MAX_APPLIS);
    }

    #[test]
    fn les_reglages_se_trouvent_par_le_titre_ou_les_mots_cles() {
        assert_eq!(titres(&reglages("bluetooth"))[0], "Bluetooth et appareils");
        assert!(titres(&reglages("wifi")).contains(&"Wi-Fi"));
        assert!(titres(&reglages("ecran")).contains(&"Affichage"), "mot-clé sans accent");
        assert!(titres(&reglages("écran")).contains(&"Affichage"), "avec accent");
        assert!(reglages("b").is_empty(), "une lettre ne propose rien");
        assert!(reglages("zzzzzz").is_empty());
    }

    #[test]
    fn la_page_ne_peut_viser_que_la_table() {
        assert_eq!(uri_du_reglage("wifi"), Some("ms-settings:network-wifi"));
        assert_eq!(uri_du_reglage("calc.exe"), None);
        assert_eq!(uri_du_reglage("ms-settings:display"), None, "l'identifiant, pas l'URI");
        assert!(commande_connue("verrouiller"));
        assert!(!commande_connue("format c:"));
    }

    #[test]
    fn les_commandes_destructrices_le_disent() {
        let c = commandes("eteindre");
        assert_eq!(titres(&c), vec!["Éteindre"]);
        assert!(c[0].detail.contains("confirmation"));
        let v = commandes("verrou");
        assert_eq!(v[0].arg, "verrouiller");
        assert!(!v[0].detail.contains("confirmation"));
    }

    /// Chaque identifiant de la table est unique, et chaque URI est un `ms-settings:` : une
    /// faute de frappe se verrait sinon à l'usage, pas à la compilation.
    #[test]
    fn les_tables_sont_sans_doublon_et_bien_formees() {
        let mut ids: Vec<&str> = REGLAGES.iter().map(|r| r.0).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "identifiants de réglages uniques");
        assert!(REGLAGES.iter().all(|r| r.2.starts_with("ms-settings:")));
        assert!(REGLAGES.iter().all(|r| r.3 == normaliser(r.3)), "mots-clés déjà normalisés");
        let mut cmds: Vec<&str> = COMMANDES.iter().map(|c| c.0).collect();
        cmds.sort();
        let m = cmds.len();
        cmds.dedup();
        assert_eq!(cmds.len(), m, "identifiants de commandes uniques");
        assert!(COMMANDES.iter().all(|c| c.2 == normaliser(c.2)));
    }

    #[test]
    fn tout_range_le_calcul_puis_les_applis_les_reglages_et_les_commandes() {
        let connues = [appli("Sonic", "")];
        let l = tout("son", &connues);
        let genres: Vec<Genre> = l.iter().map(|x| x.genre).collect();
        assert_eq!(genres.first(), Some(&Genre::Appli), "pas de calcul pour « son »");
        let ordre = |g: Genre| genres.iter().position(|x| *x == g);
        assert!(ordre(Genre::Appli) < ordre(Genre::Reglage));
        assert!(tout("2+2", &[])[0].genre == Genre::Calcul);
        assert!(tout("", &connues).is_empty());
    }
}
