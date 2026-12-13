//! ⭐ **L'APPLET « LECTURE À VOIX HAUTE » : L'INTERRUPTEUR** — DEMANDE (2026-12-03) :
//! « pouvoir facilement l'activer, désactiver depuis une applet dans la zone intégrée de la
//! barre de droite et avoir accès à ces réglages depuis le clic droit sur son applet ».
//!
//! - **Clic gauche** : bascule la lecture (persistée). ⛔ Tant que le moteur n'est pas installé,
//!   le clic n'allume RIEN en silence : il ouvre les Réglages sur la rubrique d'installation
//!   (la lecture n'est JAMAIS installée d'office, voir `tts_installation`).
//! - **Clic droit** : les Réglages, sur la même rubrique (même geste que l'applet Mascotte).
//!
//! Ce module ne lit rien à voix haute : il ne tient que l'état « allumée / éteinte ». Les sources
//! (notifications, presse-papiers, notes, fenêtre de collage) viendront le consulter.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::win32::lecture_voix_reglages::{self as reglages_voix, Reglages};
use crate::win32::{tts, tts_catalogue as catalogue, tts_installation as installation, tts_lecteur};

/// Le réglage persisté : la lecture est-elle allumée ? Éteinte par défaut.
pub const CLE_ACTIVE: &str = "lecture_voix_active";

/// Le titre FRANÇAIS de la rubrique des Réglages (voir `cef_settings::ouvrir_sur_rubrique`).
pub const RUBRIQUE: &str = "Lecture à voix haute";

const INCONNU: u8 = 0;
const ETEINTE: u8 = 1;
const ALLUMEE: u8 = 2;

/// Lu dans la config au premier accès, puis tenu à jour par `basculer`.
static ETAT: AtomicU8 = AtomicU8::new(INCONNU);

/// Ce que fait un clic sur l'applet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bascule {
    /// La lecture vient d'être allumée.
    Allumee,
    /// La lecture vient d'être éteinte.
    Eteinte,
    /// Le moteur n'est pas installé : rien ne change, l'appelant ouvre les Réglages.
    NonInstalle,
}

/// La décision d'un clic. PURE : `installe` (le moteur est sur le disque) et `allumee` (l'état
/// actuel) donnent le résultat. Éteindre reste possible sans moteur (il a pu être désinstallé).
pub fn decider(installe: bool, allumee: bool) -> Bascule {
    match (allumee, installe) {
        (true, _) => Bascule::Eteinte,
        (false, true) => Bascule::Allumee,
        (false, false) => Bascule::NonInstalle,
    }
}

fn moteur_installe() -> bool {
    crate::win32::tts::dossier_tts().is_some_and(|base| crate::win32::tts::moteur_installe(&base))
}

/// La lecture est-elle allumée ? Faux dès que le moteur n'est plus sur le disque, quel que soit
/// le réglage enregistré : une lecture « allumée » qui ne peut rien dire serait un mensonge.
pub fn est_allumee() -> bool {
    let etat = match ETAT.load(Ordering::Relaxed) {
        INCONNU => {
            let lu = if crate::config::load_bool_setting(CLE_ACTIVE) { ALLUMEE } else { ETEINTE };
            ETAT.store(lu, Ordering::Relaxed);
            lu
        }
        deja => deja,
    };
    etat == ALLUMEE && moteur_installe()
}

/// Le clic gauche : bascule et persiste, ou dit qu'il faut d'abord installer.
pub fn basculer() -> Bascule {
    let decision = decider(moteur_installe(), est_allumee());
    let nouvel_etat = match decision {
        Bascule::Allumee => ALLUMEE,
        Bascule::Eteinte => ETEINTE,
        Bascule::NonInstalle => return decision,
    };
    ETAT.store(nouvel_etat, Ordering::Relaxed);
    crate::config::save_bool_setting(CLE_ACTIVE, nouvel_etat == ALLUMEE);
    decision
}

/// Le texte de l'infobulle : il dit l'état ET ce que fait chaque clic.
pub fn libelle_infobulle() -> String {
    if !moteur_installe() {
        "Lecture à voix haute — non installée (clic : ouvrir les réglages)".to_string()
    } else if est_allumee() {
        "Lecture à voix haute — activée (clic : désactiver, clic droit : réglages)".to_string()
    } else {
        "Lecture à voix haute — désactivée (clic : activer, clic droit : réglages)".to_string()
    }
}

// ─── LES CHOIX (voix par langue, repli, sorties) ─────────────────────────────

static REGLAGES: Mutex<Option<Reglages>> = Mutex::new(None);

fn verrou<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Les réglages courants (lus dans le fichier au premier accès).
pub fn reglages() -> Reglages {
    verrou(&REGLAGES).get_or_insert_with(reglages_voix::charger).clone()
}

/// Applique `f` aux réglages ; ils ne sont ENREGISTRÉS que si elle répond `true` (un choix refusé
/// n'écrit rien).
fn modifier(f: impl FnOnce(&mut Reglages) -> bool) {
    let mut garde = verrou(&REGLAGES);
    let r = garde.get_or_insert_with(reglages_voix::charger);
    if f(r) {
        reglages_voix::enregistrer(r);
    }
}

/// Choisit la voix d'une langue. ⛔ L'identifiant vient de la page : il ne sert qu'à CHERCHER dans
/// le catalogue (`Reglages::choisir_voix`), et la voix doit être INSTALLÉE.
pub fn choisir_voix(langue: &str, id: &str) {
    if !installation::voix_installees().iter().any(|v| v == id) {
        crate::diag!("[tts] voix non installée refusée : {id:?}");
        return;
    }
    modifier(|r| r.choisir_voix(langue, id));
}

pub fn choisir_repli(id: &str) {
    if !installation::voix_installees().iter().any(|v| v == id) {
        crate::diag!("[tts] voix de repli non installée refusée : {id:?}");
        return;
    }
    modifier(|r| r.choisir_repli(id));
}

/// Coche/décoche une sortie. ⛔ L'identifiant doit être une sortie ACTUELLEMENT connue de Windows :
/// la page ne peut pas faire écrire autre chose dans le fichier — sauf pour DÉCOCHER une sortie
/// débranchée (déjà choisie), ce qui doit rester possible.
pub fn basculer_sortie(id: &str) {
    let deja_choisie = reglages().sorties.iter().any(|s| s == id);
    if !deja_choisie && !sorties_connues().iter().any(|(i, _)| i == id) {
        crate::diag!("[tts] sortie inconnue refusée : {id:?}");
        return;
    }
    modifier(|r| {
        r.basculer_sortie(id);
        true
    });
}

// ─── LA LECTURE : FILE D'ATTENTE, LANGUE, VOIX, SORTIES ──────────────────────

/// Au plus autant de textes en attente : au-delà, les plus anciens sont jetés (une rafale de
/// notifications ne doit pas parler pendant une minute après coup).
const FILE_MAX: usize = 5;
/// Un texte plus long est coupé : une page entière lue d'un trait bloquerait la synthèse.
pub const CARACTERES_MAX: usize = 4000;

static FILE: Mutex<std::collections::VecDeque<String>> = Mutex::new(std::collections::VecDeque::new());
static LECTEUR_LANCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DERNIERE_LANGUE: Mutex<Option<String>> = Mutex::new(None);
/// La lecture EN COURS, pour pouvoir la couper.
static EN_COURS: Mutex<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> = Mutex::new(None);

/// Nettoie un texte avant de le lire : espaces compactés, longueur bornée (à la frontière d'un
/// caractère). Rend `None` s'il ne reste rien à dire. PUR.
pub fn preparer_texte(texte: &str) -> Option<String> {
    nettoyer_texte(texte).map(|t| t.chars().take(CARACTERES_MAX).collect())
}

/// Le même nettoyage, SANS borne de longueur (l'enregistrement MP3 découpe en blocs). PUR.
fn nettoyer_texte(texte: &str) -> Option<String> {
    // ⭐ LES SAUTS DE LIGNE SONT GARDÉS : ils font une pause (voir `lecture_voix_pauses`), et une puce
    // ou un vers sans point final se lirait sinon d'une traite. Les espaces d'une ligne sont
    // compactés ; plusieurs lignes vides n'en font qu'une (un paragraphe) ; ni début ni fin vides.
    let mut lignes: Vec<String> = Vec::new();
    for ligne in texte.lines() {
        let ligne = ligne.split_whitespace().collect::<Vec<_>>().join(" ");
        if !ligne.is_empty() {
            lignes.push(ligne);
        } else if lignes.last().is_some_and(|derniere| !derniere.is_empty()) {
            lignes.push(String::new());
        }
    }
    while lignes.last().is_some_and(String::is_empty) {
        lignes.pop();
    }
    let compact = lignes.join("\n");
    if !compact.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(compact)
}

/// Taille d'un bloc synthétisé d'un seul tenant pour un long texte.
const BLOC_MP3: usize = 3000;
/// Au-delà, on refuse : ≈ 4 h de parole, déjà plus qu'un livre court.
const CARACTERES_MP3_MAX: usize = 300_000;

/// **DÉCOUPE UN LONG TEXTE EN BLOCS** de `max` caractères au plus, aux fins de ligne d'abord, puis
/// aux fins de phrase, puis aux espaces, et en dernier recours à la longueur exacte. Aucun
/// caractère n'est perdu ni inventé (hors les sauts de ligne qui séparent les blocs). PUR.
pub fn decouper_en_blocs(texte: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut blocs: Vec<String> = Vec::new();
    let mut courant = String::new();
    let mut taille = 0usize;
    for ligne in texte.lines() {
        // ⛔ UNE LIGNE VIDE EST UNE PAUSE DE PARAGRAPHE : `couper_ligne("")` ne rend rien, et sans cette
        // pièce vide les paragraphes d'un MP3 devenaient de simples fins de ligne (380 ms au lieu de 750).
        let pieces = if ligne.is_empty() { vec![String::new()] } else { couper_ligne(ligne, max) };
        for piece in pieces {
            let n = piece.chars().count();
            // Une pièce vide (paragraphe) ne coupe jamais : elle ferme le bloc en cours d'un `\n` de plus
            // (qui ne compte pas dans la borne), et `pause_apres_bloc` y lit la pause de paragraphe.
            if taille > 0 && n > 0 && taille + 1 + n > max {
                blocs.push(std::mem::take(&mut courant));
                taille = 0;
            }
            if taille > 0 {
                courant.push('\n');
                taille += 1;
            }
            courant.push_str(&piece);
            taille += n;
        }
    }
    if !courant.is_empty() {
        blocs.push(courant);
    }
    blocs
}

/// Une ligne coupée en morceaux de `max` caractères au plus (phrase, puis espace, puis longueur).
fn couper_ligne(ligne: &str, max: usize) -> Vec<String> {
    let c: Vec<char> = ligne.chars().collect();
    let mut morceaux = Vec::new();
    let mut debut = 0;
    while c.len() - debut > max {
        let fenetre = &c[debut..debut + max];
        let coupe = (1..fenetre.len())
            .rev()
            .find(|&i| fenetre[i].is_whitespace() && matches!(fenetre[i - 1], '.' | '!' | '?' | '…'))
            .or_else(|| (1..fenetre.len()).rev().find(|&i| fenetre[i].is_whitespace()))
            .unwrap_or(max);
        morceaux.push(c[debut..debut + coupe].iter().collect::<String>().trim_end().to_string());
        debut += coupe;
        while debut < c.len() && c[debut].is_whitespace() {
            debut += 1;
        }
    }
    if debut < c.len() {
        morceaux.push(c[debut..].iter().collect());
    }
    morceaux
}

/// Le texte à dire d'une note Markdown : sans images, sans marques (`#`, `>`, `*`, `` ` ``, cases à
/// cocher), un lien `[mot](adresse)` devenant `mot`. PUR.
pub fn texte_de_note(markdown: &str) -> String {
    let mut sortie = Vec::new();
    for ligne in markdown.lines() {
        let ligne = ligne.trim();
        if ligne.starts_with("![") {
            continue;
        }
        let ligne = ligne.trim_start_matches(|c| c == '#' || c == '>' || c == ' ');
        let ligne = ligne
            .strip_prefix("- [ ] ")
            .or_else(|| ligne.strip_prefix("- [x] "))
            .or_else(|| ligne.strip_prefix("- "))
            .unwrap_or(ligne);
        sortie.push(sans_lien_ni_marque(ligne));
    }
    sortie.join(". ").replace("..", ".")
}

fn sans_lien_ni_marque(ligne: &str) -> String {
    let mut resultat = String::new();
    let mut reste = ligne;
    while let Some(debut) = reste.find('[') {
        let (avant, apres) = reste.split_at(debut);
        let lien = apres.find("](").and_then(|m| apres[m..].find(')').map(|f| (m, m + f)));
        match lien {
            Some((milieu, fin)) => {
                resultat.push_str(avant);
                resultat.push_str(&apres[1..milieu]);
                reste = &apres[fin + 1..];
            }
            None => {
                resultat.push_str(&reste[..=debut]);
                reste = &reste[debut + 1..];
            }
        }
    }
    resultat.push_str(reste);
    resultat.chars().filter(|c| !matches!(c, '*' | '`')).collect()
}

/// Ajoute à la file en jetant les plus anciens au-delà de `FILE_MAX`. PUR (sur la file donnée).
fn empiler(file: &mut std::collections::VecDeque<String>, texte: String) {
    file.push_back(texte);
    while file.len() > FILE_MAX {
        file.pop_front();
    }
}

/// **LIT UN TEXTE** (notification, presse-papiers, note, fenêtre de collage), s'il y a lieu :
/// la lecture doit être ALLUMÉE et une voix installée. Rend tout de suite : la synthèse et la
/// lecture se font sur un fil à part. Rend `true` si le texte est en file.
pub fn lire(texte: &str) -> bool {
    est_allumee() && mettre_en_file(texte)
}

/// Lecture DEMANDÉE par un geste explicite (bouton « Lire », fenêtre de collage) : elle marche
/// même interrupteur éteint — l'interrupteur gouverne la lecture AUTOMATIQUE, pas un clic.
pub fn lire_sur_demande(texte: &str) -> bool {
    mettre_en_file(texte)
}

fn mettre_en_file(texte: &str) -> bool {
    if installation::voix_installees().is_empty() {
        return false;
    }
    let Some(texte) = preparer_texte(texte) else { return false };
    empiler(&mut verrou(&FILE), texte);
    demarrer_le_lecteur();
    true
}

/// Un texte vient d'être COPIÉ : on le lit si l'interrupteur est allumé ET que la lecture du
/// presse-papiers est voulue (éteinte par défaut — voir `Reglages::lire_le_presse_papiers`).
pub fn lire_presse_papiers(texte: &str) {
    // La copie faite par Ctrl+Alt+L est lue par `lire_selection` : pas deux fois.
    if verrou(&SELECTION_LUE_A).is_some_and(|a| a.elapsed() < Duration::from_millis(2000)) {
        return;
    }
    if reglages().lire_le_presse_papiers {
        let _ = lire(texte);
    }
}

static SELECTION_LUE_A: Mutex<Option<Instant>> = Mutex::new(None);

/// La sélection copiée par Ctrl+Alt+L : geste explicite, lue même interrupteur éteint.
pub fn lire_selection(texte: &str) {
    *verrou(&SELECTION_LUE_A) = Some(Instant::now());
    let _ = lire_sur_demande(texte);
}

pub fn basculer_lecture_du_presse_papiers() {
    modifier(|r| {
        r.lire_le_presse_papiers = !r.lire_le_presse_papiers;
        true
    });
}

// ─── LES NOTIFICATIONS WINDOWS ───────────────────────────────────────────────

/// Ce que dit une notification : le titre, puis le message. PUR. `None` si elle n'a pas de texte.
pub fn texte_de_notification(titre: &str, message: &str) -> Option<String> {
    let (titre, message) = (titre.trim(), message.trim());
    match (titre.is_empty(), message.is_empty()) {
        (true, true) => None,
        (false, true) => Some(titre.to_string()),
        (true, false) => Some(message.to_string()),
        (false, false) => Some(format!("{titre}. {message}")),
    }
}

/// Les applications dont on a vu une notification dans cette session : `(identifiant, nom)`, la
/// plus récente en tête. Sert à la liste « qui peut parler » des Réglages.
static APPS_VUES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
const APPS_VUES_MAX: usize = 20;

fn noter_app_vue(aumid: &str) {
    let mut vues = verrou(&APPS_VUES);
    vues.retain(|(id, _)| id != aumid);
    vues.insert(0, (aumid.to_string(), crate::win32::toast_veille::nom_de_repli(aumid)));
    vues.truncate(APPS_VUES_MAX);
}

thread_local! {
    static CURSEUR: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    static DERNIER_RELEVE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}
const CADENCE_DES_NOTIFICATIONS: Duration = Duration::from_secs(1);

/// **LA VEILLE DES NOTIFICATIONS, À CHAQUE FRAME** (même route que `toast_veille` : la base
/// `wpndatabase.db`, voir `notification`). Elle ne touche la base que si la lecture est ALLUMÉE
/// et qu'une voix est installée — éteinte, la base n'est même pas ouverte. Son curseur est le
/// SIEN : elle ne dépend pas de la fonction « toasts sous la barre ».
///
/// Le premier relevé AMORCE (rien n'est lu) : sinon tout le centre de notifications parlerait au
/// moment d'allumer. Éteindre remet le curseur à zéro pour la même raison.
pub fn surveiller_notifications() {
    if !est_allumee() {
        CURSEUR.with(|c| c.set(None));
        return;
    }
    let maintenant = Instant::now();
    if DERNIER_RELEVE.with(|c| matches!(c.get(), Some(d) if maintenant.duration_since(d) < CADENCE_DES_NOTIFICATIONS)) {
        return;
    }
    DERNIER_RELEVE.with(|c| c.set(Some(maintenant)));
    let curseur = CURSEUR.with(std::cell::Cell::get);
    let Some(toasts) = crate::win32::notification::toasts_depuis(curseur.unwrap_or(0)) else { return };
    let (nouveau, a_lire) = crate::win32::toast_veille::a_montrer(curseur, &toasts);
    CURSEUR.with(|c| c.set(nouveau));
    let r = reglages();
    for toast in a_lire {
        if toast.titre.is_empty() && toast.message.is_empty() {
            continue;
        }
        noter_app_vue(&toast.aumid);
        if !r.notification_a_lire(&toast.aumid) {
            continue;
        }
        if let Some(texte) = texte_de_notification(&toast.titre, &toast.message) {
            // ⚠️ La trace ne porte que des longueurs : le contenu d'un message n'a rien à faire
            // dans un fichier journal.
            crate::diag!("[tts] notification à lire : {} caractères", texte.chars().count());
            let _ = lire(&texte);
        }
    }
}

pub fn basculer_notifications() {
    modifier(|r| {
        r.sans_notifications = !r.sans_notifications;
        true
    });
}

/// Rend la parole à une application ou la lui retire. ⛔ L'identifiant doit être UNE APPLICATION VUE
/// cette session, ou déjà muette (pour la rendre) : la page ne peut pas faire écrire n'importe quoi.
pub fn basculer_app_muette(aumid: &str) {
    let deja_muette = reglages().apps_muettes.iter().any(|a| a == aumid);
    if !deja_muette && !verrou(&APPS_VUES).iter().any(|(id, _)| id == aumid) {
        crate::diag!("[tts] application inconnue refusée : {aumid:?}");
        return;
    }
    modifier(|r| {
        r.basculer_app_muette(aumid);
        true
    });
}

/// Les applications à lister : les vues cette session, plus les muettes d'avant (pour pouvoir
/// leur rendre la parole). `(identifiant, nom, muette)`.
fn apps_a_lister(r: &Reglages) -> Vec<(String, String, bool)> {
    let mut liste: Vec<(String, String, bool)> = verrou(&APPS_VUES)
        .iter()
        .map(|(id, nom)| (id.clone(), nom.clone(), r.apps_muettes.contains(id)))
        .collect();
    for muette in &r.apps_muettes {
        if !liste.iter().any(|(id, _, _)| id == muette) {
            liste.push((muette.clone(), crate::win32::toast_veille::nom_de_repli(muette), true));
        }
    }
    liste
}

// ─── L'ENREGISTREMENT EN MP3 ─────────────────────────────────────────────────

/// L'état du dernier enregistrement, pour la page (même forme que l'essai sonore).
static MP3: Mutex<Essai> = Mutex::new(Essai::Aucun);

/// Un nom de fichier proposé pour un texte : ses premiers mots, réduits à ce que Windows accepte
/// (les caractères interdits deviennent des `-`), 40 caractères au plus, `lecture` si rien ne
/// reste. SANS extension. PUR.
pub fn nom_mp3_propose(texte: &str) -> String {
    let debut: String = texte
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '-' } else { c })
        .take(40)
        .collect();
    let debut = debut.trim().trim_matches(|c| c == '.' || c == '-').trim().to_string();
    if debut.is_empty() { "lecture".to_string() } else { debut }
}

/// Choisit les deux raccourcis globaux (`aucun` = pas de raccourci). ⛔ Rien n'est écrit si l'un des
/// deux est illisible ou si les deux sont identiques ; l'erreur est montrée dans la page.
pub fn choisir_raccourcis(lire: &str, mp3: &str) {
    let (lire, mp3) = (lire.trim(), mp3.trim());
    if let Err(e) = crate::win32::raccourci_lecture::verifier_les_choix(lire, mp3) {
        *verrou(&ERREUR_RACCOURCIS) = Some(e);
        return;
    }
    *verrou(&ERREUR_RACCOURCIS) = None;
    modifier(|r| {
        r.raccourci_lire = Some(lire.to_string());
        r.raccourci_mp3 = Some(mp3.to_string());
        true
    });
    crate::win32::raccourci_lecture::recharger();
}

static ERREUR_RACCOURCIS: Mutex<Option<String>> = Mutex::new(None);

/// Montre une erreur d'enregistrement MP3 à la page (rien n'a démarré).
pub fn signaler_echec_mp3(message: &str) {
    *verrou(&MP3) = Essai::Echec(message.to_string());
}

/// **ENREGISTRE LE TEXTE EN MP3** dans `chemin`, avec la voix de sa langue. Rend tout de suite :
/// la synthèse (≈ 0,13 × la durée du son) et l'encodage se font sur un fil à part, et la page lit
/// l'avancement dans `etat_json`. Sans effet si un enregistrement est déjà en cours.
/// ⛔ Le fichier est écrit à côté PUIS renommé : un enregistrement interrompu ne laisse pas un
/// `.mp3` tronqué sous le nom voulu.
pub fn enregistrer_mp3(texte: &str, chemin: std::path::PathBuf) {
    lancer_mp3(texte, chemin, false);
}

/// **LA SÉLECTION D'UNE AUTRE APPLICATION EN MP3** (raccourci global, voir `raccourci_lecture`) :
/// le fichier va dans `Musique\NeuraDesk`, nommé d'après les premiers mots, et un toast annonce la fin
/// (un clic ouvre le fichier, un bouton le dossier). Pas de boîte de dialogue : elle prendrait le
/// premier plan à l'application où l'on lit.
pub fn enregistrer_selection_mp3(texte: &str) {
    let Some(dossier) = crate::win32::ssh::local::dossier_connu(&windows::Win32::UI::Shell::FOLDERID_Music)
        .or_else(|| Some(crate::win32::ssh::local::dossier_documents()))
        .map(|d| d.join("NeuraDesk"))
    else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dossier) {
        crate::win32::bulle::notifier("MP3 impossible", &format!("dossier « {} » : {e}", dossier.display()));
        return;
    }
    let nom = nom_mp3_propose(texte);
    let mut chemin = dossier.join(format!("{nom}.mp3"));
    for n in 2..1000 {
        if !chemin.exists() {
            break;
        }
        chemin = dossier.join(format!("{nom} ({n}).mp3"));
    }
    lancer_mp3(texte, chemin, true);
}

/// `avis` : annonce la fin (réussite ou échec) par un toast — pour le raccourci, que personne ne
/// regarde dans les Réglages.
fn lancer_mp3(texte: &str, chemin: std::path::PathBuf, avis: bool) {
    let Some(texte) = nettoyer_texte(texte) else {
        *verrou(&MP3) = Essai::Echec("le texte est vide".to_string());
        return;
    };
    if texte.chars().count() > CARACTERES_MP3_MAX {
        let message = format!("texte trop long : {CARACTERES_MP3_MAX} caractères au plus");
        if avis {
            crate::win32::bulle::notifier("MP3 impossible", &message);
        }
        *verrou(&MP3) = Essai::Echec(message);
        return;
    }
    {
        let mut etat = verrou(&MP3);
        if *etat == Essai::EnCours {
            if avis {
                crate::win32::bulle::notifier("MP3 déjà en cours", "Un enregistrement est déjà en cours : attendez sa fin.");
            }
            return;
        }
        *etat = Essai::EnCours;
    }
    let _ = std::thread::Builder::new().name("lecture-voix-mp3".into()).spawn(move || {
        let resultat = ecrire_le_mp3(&texte, &chemin);
        match &resultat {
            Ok(m) => crate::diag!("[tts] mp3 : {m}"),
            Err(e) => crate::diag!("[tts] ⛔ mp3 : {e}"),
        }
        if avis {
            annoncer_le_mp3(&resultat, &chemin);
        }
        *verrou(&MP3) = match resultat {
            Ok(m) => Essai::Termine(m),
            Err(e) => Essai::Echec(e),
        };
    });
}

fn annoncer_le_mp3(resultat: &Result<String, String>, chemin: &std::path::Path) {
    use crate::win32::bulle;
    match resultat {
        Ok(message) => {
            let fichier = bulle::url_de_fichier(chemin);
            let dossier = chemin.parent().map(bulle::url_de_fichier).unwrap_or_default();
            let mut boutons = vec![bulle::Lien { libelle: "Ouvrir", url: &fichier }];
            if !dossier.is_empty() {
                boutons.push(bulle::Lien { libelle: "Ouvrir le dossier", url: &dossier });
            }
            bulle::notifier_avec_liens("Lecture enregistrée en MP3", message, Some(&fichier), &boutons);
        }
        Err(erreur) => {
            bulle::notifier("MP3 impossible", erreur);
        }
    }
}

/// Le silence entre un bloc et le suivant : la lecture ne le voit pas (le dernier morceau d'un bloc
/// n'a pas de pause), il faut donc le rétablir. Un bloc fini par une ligne vide coupe un paragraphe.
/// PUR.
fn pause_apres_bloc(bloc: &str) -> u32 {
    use crate::win32::lecture_voix_pauses::{PAUSE_LIGNE_MS, PAUSE_PARAGRAPHE_MS};
    if bloc.ends_with('\n') { PAUSE_PARAGRAPHE_MS } else { PAUSE_LIGNE_MS }
}

fn ecrire_le_mp3(texte: &str, chemin: &std::path::Path) -> Result<String, String> {
    let precedente = verrou(&DERNIERE_LANGUE).clone();
    let langue = crate::win32::lecture_voix_langue::langue_effective(texte, precedente.as_deref(), crate::ui::langue::courante().code());
    let id = reglages().voix_pour(&langue, &installation::voix_installees()).ok_or("aucune voix installée")?;
    // Un bloc après l'autre : la synthèse et l'encodage restent bornés quelle que soit la longueur.
    let mut flux: Option<(crate::win32::tts_mp3::Flux, u32)> = None;
    let mut echantillons_total = 0usize;
    let blocs = decouper_en_blocs(texte, BLOC_MP3);
    for (i, bloc) in blocs.iter().enumerate() {
        let audio = synthetiser(&id, bloc)?;
        if flux.is_none() {
            flux = Some((crate::win32::tts_mp3::Flux::nouveau(audio.hz)?, audio.hz));
        }
        let (encodeur, hz) = flux.as_mut().ok_or("encodeur MP3 indisponible")?;
        if audio.hz != *hz {
            return Err("la voix a changé de fréquence en cours de route".to_string());
        }
        if i > 0 {
            let silence = vec![0.0f32; *hz as usize * pause_apres_bloc(&blocs[i - 1]) as usize / 1000];
            encodeur.ajouter(&silence)?;
            echantillons_total += silence.len();
        }
        encodeur.ajouter(&audio.echantillons)?;
        echantillons_total += audio.echantillons.len();
    }
    *verrou(&DERNIERE_LANGUE) = Some(langue);
    let (encodeur, hz) = flux.ok_or("aucun son à enregistrer")?;
    let mp3 = encodeur.terminer()?;
    let mut temporaire = chemin.as_os_str().to_owned();
    temporaire.push(".neuf");
    let temporaire = std::path::PathBuf::from(temporaire);
    std::fs::write(&temporaire, &mp3).map_err(|e| format!("écriture de « {} » : {e}", chemin.display()))?;
    std::fs::rename(&temporaire, chemin).map_err(|e| {
        let _ = std::fs::remove_file(&temporaire);
        format!("création de « {} » : {e}", chemin.display())
    })?;
    let secondes = echantillons_total as f32 / hz as f32;
    Ok(format!("Enregistré : {} ({secondes:.0} s, {} Ko).", chemin.display(), mp3.len() / 1024))
}

// ─── LE BOUTON D'ÉCOUTE DE LA FENÊTRE PHONÉTIQUE ─────────────────────────────

/// La voix à employer pour `langue` : celle des Réglages si elle est de CETTE langue et installée,
/// sinon la première installée de cette langue. `None` s'il n'y en a aucune.
///
/// ⛔ Ce n'est PAS `Reglages::voix_pour` : celui-ci retombe sur n'importe quelle voix installée, et
/// « ship » serait lu par une voix française sans que personne le sache. PUR.
pub fn voix_de_langue(langue: &str, installees: &[String], preferee: Option<&str>) -> Option<String> {
    let de_la_langue = |id: &str| installees.iter().any(|i| i == id) && catalogue::voix_par_id(id).is_some_and(|v| v.langue == langue);
    preferee
        .filter(|id| de_la_langue(id))
        .map(str::to_string)
        .or_else(|| catalogue::voix_de_la_langue(langue).map(|v| v.id).find(|id| de_la_langue(id)).map(str::to_string))
}

/// Une voix de `langue` est-elle installée (et le moteur avec elle) ?
pub fn voix_disponible(langue: &str) -> bool {
    let installees = installation::voix_installees();
    let preferee = reglages().voix_pour(langue, &installees);
    voix_de_langue(langue, &installees, preferee.as_deref()).is_some()
}

/// Numéro de la dernière demande d'écoute : une synthèse qui n'est plus la dernière ne joue pas.
static ECOUTE_COURANTE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// **DIT UN MOT DANS UNE LANGUE IMPOSÉE** (bouton d'écoute de la fenêtre phonétique). Geste
/// explicite : marche interrupteur éteint. La langue vient de l'onglet, pas de la détection. Coupe
/// ce qui parlait, et un clic plus récent annule une synthèse encore en cours. Rend `false` s'il n'y
/// a pas de voix de cette langue (la page propose alors de l'installer).
pub fn dire_un_mot(texte: &str, langue: &str) -> bool {
    let installees = installation::voix_installees();
    let preferee = reglages().voix_pour(langue, &installees);
    let Some(id) = voix_de_langue(langue, &installees, preferee.as_deref()) else { return false };
    let Some(texte) = preparer_texte(texte) else { return false };
    faire_taire();
    let numero = ECOUTE_COURANTE.fetch_add(1, Ordering::AcqRel) + 1;
    let sorties = reglages().sorties;
    let lance = std::thread::Builder::new().name("lecture-voix-mot".into()).spawn(move || {
        let audio = match synthetiser(&id, &texte) {
            Ok(a) => a,
            Err(e) => return crate::diag!("[tts] ⛔ mot {texte:?} : {e}"),
        };
        if ECOUTE_COURANTE.load(Ordering::Acquire) != numero {
            return;
        }
        let lecture = tts_lecteur::jouer(&sorties, &audio.echantillons, audio.hz);
        *verrou(&EN_COURS) = Some(lecture.poignee_d_arret());
        let bilan = lecture.attendre();
        *verrou(&EN_COURS) = None;
        crate::diag!("[tts] lu (mot {texte:?}) : voix {id}, {} sortie(s) demandée(s)", sorties.len());
        if !bilan.erreurs.is_empty() {
            crate::diag!("[tts] ⛔ mot {texte:?} : {}", bilan.erreurs.join(" ; "));
        }
    });
    lance.is_ok()
}

/// Combien de textes restent à dire : ceux de la file, plus celui qu'on synthétise ou joue en ce moment (le fil de lecture
/// est lancé tant qu'il y en a un). Sert au Lecteur de livres pour savoir où en est la lecture.
pub fn restants() -> usize {
    verrou(&FILE).len() + usize::from(LECTEUR_LANCE.load(Ordering::Acquire))
}

/// Coupe la lecture en cours et vide la file.
pub fn faire_taire() {
    verrou(&FILE).clear();
    if let Some(arret) = verrou(&EN_COURS).take() {
        arret.store(true, Ordering::Relaxed);
    }
}

fn demarrer_le_lecteur() {
    if LECTEUR_LANCE.swap(true, Ordering::AcqRel) {
        return;
    }
    let lance = std::thread::Builder::new().name("lecture-voix".into()).spawn(|| {
        // Le fil s'arrête quand la file est vide : le moteur, lui, reste vivant (voir `MOTEUR`).
        while let Some(texte) = verrou(&FILE).pop_front() {
            if let Err(e) = lire_un_texte(&texte) {
                crate::diag!("[tts] ⛔ lecture : {e}");
            }
        }
        LECTEUR_LANCE.store(false, Ordering::Release);
        // Un texte arrivé entre le dernier `pop_front` et le `store` ne doit pas rester sans fil.
        if !verrou(&FILE).is_empty() {
            demarrer_le_lecteur();
        }
    });
    if lance.is_err() {
        LECTEUR_LANCE.store(false, Ordering::Release);
    }
}

fn lire_un_texte(texte: &str) -> Result<(), String> {
    let r = reglages();
    let precedente = verrou(&DERNIERE_LANGUE).clone();
    let langue = crate::win32::lecture_voix_langue::langue_effective(
        texte,
        precedente.as_deref(),
        crate::ui::langue::courante().code(),
    );
    let installees = installation::voix_installees();
    let id = r.voix_pour(&langue, &installees).ok_or("aucune voix installée")?;
    let audio = synthetiser(&id, texte)?;
    *verrou(&DERNIERE_LANGUE) = Some(langue.clone());
    let lecture = tts_lecteur::jouer(&r.sorties, &audio.echantillons, audio.hz);
    *verrou(&EN_COURS) = Some(lecture.poignee_d_arret());
    let bilan = lecture.attendre();
    *verrou(&EN_COURS) = None;
    crate::diag!("[tts] lu ({} caractères) : langue {langue}, voix {id}, {} sortie(s) demandée(s)", texte.chars().count(), r.sorties.len());
    if bilan.erreurs.is_empty() {
        Ok(())
    } else {
        Err(bilan.erreurs.join(" ; "))
    }
}

/// Synthèse sur le moteur hébergé (démarré au besoin ; un moteur en panne repart de zéro).
fn synthetiser(id_voix: &str, texte: &str) -> Result<crate::win32::tts_moteur::Audio, String> {
    use crate::win32::lecture_voix_pauses as pauses;
    let morceaux = pauses::decouper(texte);
    // Un texte sans ponctuation interne (un mot, une phrase sans coupe) : UN seul appel, comme avant.
    if morceaux.len() <= 1 {
        return synthetiser_un_morceau(id_voix, texte);
    }
    let mut hz = 0;
    let mut sons: Vec<(Vec<f32>, u32)> = Vec::with_capacity(morceaux.len());
    for morceau in &morceaux {
        let audio = synthetiser_un_morceau(id_voix, &morceau.texte)?;
        hz = audio.hz;
        sons.push((pauses::rogner(&audio.echantillons, audio.hz).to_vec(), morceau.pause_ms));
    }
    Ok(crate::win32::tts_moteur::Audio { echantillons: pauses::assembler(&sons, hz), hz })
}

/// Un seul appel au moteur (démarré au besoin ; un moteur en panne repart de zéro).
fn synthetiser_un_morceau(id_voix: &str, texte: &str) -> Result<crate::win32::tts_moteur::Audio, String> {
    synthetiser_avec_le_moteur(id_voix, texte)
}

/// Le point UNIQUE d'accès au sous-processus : le démarre au besoin, date l'usage, et fait
/// veiller [`gardien_du_moteur`] pour qu'il ne reste pas résident (~700 Mo mesurés) une fois
/// la lecture finie.
fn synthetiser_avec_le_moteur(id_voix: &str, texte: &str) -> Result<crate::win32::tts_moteur::Audio, String> {
    let base = tts::dossier_tts().ok_or("dossier de configuration introuvable")?;
    let mut garde = verrou(&MOTEUR);
    if garde.is_none() {
        *garde = Some(tts::Synthetiseur::demarrer(&base)?);
    }
    // Sous le verrou : le gardien efface son drapeau sous ce même verrou, donc aucun
    // moteur vivant ne peut se retrouver sans gardien.
    if !GARDIEN_ACTIF.swap(true, Ordering::AcqRel) {
        std::thread::spawn(gardien_du_moteur);
    }
    let moteur = garde.as_mut().ok_or("moteur indisponible")?;
    let resultat = moteur.synthetiser(id_voix, texte, 1.0, 0);
    if resultat.is_err() {
        *garde = None;
    }
    *verrou(&DERNIER_USAGE) = Some(Instant::now());
    resultat
}

/// Après combien de repos le moteur est arrêté (il repart à la demande : ~1,2 s de chargement).
const REPOS_AVANT_ARRET_DU_MOTEUR: Duration = Duration::from_secs(180);
const PERIODE_DU_GARDIEN: Duration = Duration::from_secs(15);
static GARDIEN_ACTIF: AtomicBool = AtomicBool::new(false);
static DERNIER_USAGE: Mutex<Option<Instant>> = Mutex::new(None);

/// Arrête le moteur après [`REPOS_AVANT_ARRET_DU_MOTEUR`] sans synthèse, puis se termine.
/// Un verrou tenu (synthèse en cours) vaut « en usage » : on ne l'attend pas.
fn gardien_du_moteur() {
    loop {
        std::thread::sleep(PERIODE_DU_GARDIEN);
        let mut garde = match MOTEUR.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => continue,
        };
        let au_repos = verrou(&DERNIER_USAGE).is_none_or(|t| t.elapsed() >= REPOS_AVANT_ARRET_DU_MOTEUR);
        if garde.is_none() || au_repos {
            *garde = None;
            GARDIEN_ACTIF.store(false, Ordering::Release);
            return;
        }
    }
}

// ─── LES SORTIES AUDIO, EN CACHE ─────────────────────────────────────────────

const PEREMPTION_DES_SORTIES: Duration = Duration::from_secs(3);
static SORTIES: Mutex<Option<(Instant, Vec<(String, String)>)>> = Mutex::new(None);

/// `(identifiant, nom)` des sorties actives. En cache : la page est poussée à CHAQUE image et
/// l'énumération COM n'a pas à se refaire à chacune.
pub fn sorties_connues() -> Vec<(String, String)> {
    let mut garde = verrou(&SORTIES);
    if let Some((pris_a, liste)) = garde.as_ref() {
        if pris_a.elapsed() < PEREMPTION_DES_SORTIES {
            return liste.clone();
        }
    }
    let liste: Vec<(String, String)> =
        crate::win32::audio::list_outputs().into_iter().map(|d| (d.id, d.name)).collect();
    *garde = Some((Instant::now(), liste.clone()));
    liste
}

// ─── LE MOTEUR HÉBERGÉ ET L'ESSAI SONORE ─────────────────────────────────────

/// Le sous-processus de synthèse, démarré au premier besoin et gardé vivant (le chargement d'une
/// voix coûte ~1,2 s). ⛔ Il TIENT LES DLL du moteur : il faut l'arrêter AVANT de désinstaller.
static MOTEUR: Mutex<Option<tts::Synthetiseur>> = Mutex::new(None);

/// Arrête le sous-processus (sans effet s'il ne tourne pas). Appelée avant toute désinstallation.
pub fn arreter_le_moteur() {
    *verrou(&MOTEUR) = None;
}

/// Ce que dit la page de l'essai sonore.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Essai {
    Aucun,
    EnCours,
    Termine(String),
    Echec(String),
}

static ESSAI: Mutex<Essai> = Mutex::new(Essai::Aucun);

/// Le message d'un essai terminé : dit sur combien de sorties, et si Windows a dû se rabattre sur
/// la sortie par défaut. PUR. ⛔ « Sans erreur » ne veut pas dire « entendu » : on dit où ça a joué.
pub fn message_d_essai(sorties_demandees: usize, replis: usize, erreurs: &[String]) -> Result<String, String> {
    if !erreurs.is_empty() {
        return Err(erreurs.join(" ; "));
    }
    let cible = if sorties_demandees == 0 {
        "sur la sortie par défaut".to_string()
    } else if replis == 0 {
        format!("sur {sorties_demandees} sortie(s)")
    } else {
        format!("sur {sorties_demandees} sortie(s), dont {replis} remplacée(s) par la sortie par défaut (introuvable)")
    };
    Ok(format!("Lu {cible}."))
}

fn jouer_l_essai(id_voix: &str) -> Result<String, String> {
    let voix = catalogue::voix_par_id(id_voix).ok_or("voix inconnue")?;
    let audio = synthetiser_avec_le_moteur(id_voix, reglages_voix::phrase_d_essai(voix.langue))?;
    let sorties = reglages().sorties;
    let bilan = tts_lecteur::jouer(&sorties, &audio.echantillons, audio.hz).attendre();
    message_d_essai(sorties.len(), bilan.replis, &bilan.erreurs)
}

/// « Écouter » une voix : synthèse puis lecture sur les sorties choisies, sur un fil à part.
/// Sans effet si un essai tourne déjà ou si la voix n'est pas installée.
pub fn ecouter(id_voix: &str) {
    if !installation::voix_installees().iter().any(|v| v == id_voix) {
        crate::diag!("[tts] essai d'une voix non installée refusé : {id_voix:?}");
        return;
    }
    {
        let mut essai = verrou(&ESSAI);
        if *essai == Essai::EnCours {
            return;
        }
        *essai = Essai::EnCours;
    }
    let id = id_voix.to_string();
    let _ = std::thread::Builder::new().name("lecture-voix-essai".into()).spawn(move || {
        let resultat = jouer_l_essai(&id);
        match &resultat {
            Ok(m) => crate::diag!("[tts] essai {id} : {m}"),
            Err(e) => crate::diag!("[tts] ⛔ essai {id} : {e}"),
        }
        *verrou(&ESSAI) = match resultat {
            Ok(m) => Essai::Termine(m),
            Err(e) => Essai::Echec(e),
        };
    });
}

/// Allume ou éteint depuis les Réglages (même geste que le clic sur l'applet, sans l'ouverture
/// des Réglages : on y est déjà).
pub fn allumer_ou_eteindre() {
    let _ = basculer();
}

/// Les choix et l'essai, pour la page des Réglages.
pub fn etat_json() -> Value {
    let r = reglages();
    let installees = installation::voix_installees();
    let voix_par_langue: serde_json::Map<String, Value> = catalogue::langues()
        .iter()
        .filter_map(|l| r.voix_pour(l, &installees).filter(|id| catalogue::voix_par_id(id).is_some_and(|v| v.langue == *l)).map(|id| (l.to_string(), json!(id))))
        .collect();
    let sorties: Vec<Value> = sorties_connues()
        .into_iter()
        .map(|(id, nom)| json!({ "id": id, "nom": nom, "choisie": r.sorties.contains(&id) }))
        .collect();
    let essai = match &*verrou(&ESSAI) {
        Essai::Aucun => json!({ "etat": "aucun" }),
        Essai::EnCours => json!({ "etat": "encours" }),
        Essai::Termine(m) => json!({ "etat": "termine", "message": m }),
        Essai::Echec(e) => json!({ "etat": "echec", "message": e }),
    };
    let mp3 = match &*verrou(&MP3) {
        Essai::Aucun => json!({ "etat": "aucun" }),
        Essai::EnCours => json!({ "etat": "encours" }),
        Essai::Termine(m) => json!({ "etat": "termine", "message": m }),
        Essai::Echec(e) => json!({ "etat": "echec", "message": e }),
    };
    let etats = crate::win32::raccourci_lecture::etats();
    let raccourcis = json!({
        "lire": crate::win32::raccourci_lecture::effectif(&r.raccourci_lire, crate::win32::raccourci_lecture::DEFAUT_LIRE).unwrap_or_else(|| "aucun".to_string()),
        "mp3": crate::win32::raccourci_lecture::effectif(&r.raccourci_mp3, crate::win32::raccourci_lecture::DEFAUT_MP3).unwrap_or_else(|| "aucun".to_string()),
        "etatLire": etats[0],
        "etatMp3": etats[1],
        "erreur": verrou(&ERREUR_RACCOURCIS).clone(),
    });
    json!({
        "raccourcis": raccourcis,
        "mp3": mp3,
        "allumee": est_allumee(),
        "pressePapiers": r.lire_le_presse_papiers,
        "notifications": !r.sans_notifications,
        "apps": apps_a_lister(&r).into_iter().map(|(id, nom, muette)| json!({ "id": id, "nom": nom, "muette": muette })).collect::<Vec<_>>(),
        "voixParLangue": voix_par_langue,
        "repli": r.repli_effectif(&installees),
        "sorties": sorties,
        "essai": essai,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les silences INTERNES d'au moins `min_ms` dans un son (fenêtres de 10 ms sous 2 % de la crête).
    fn silences_internes(son: &[f32], hz: u32, min_ms: u32) -> Vec<u32> {
        let fenetre = (hz / 100).max(1) as usize;
        let rms: Vec<f32> = son.chunks(fenetre).map(|c| (c.iter().map(|e| e * e).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let crete = rms.iter().copied().fold(0.0f32, f32::max);
        let parle: Vec<bool> = rms.iter().map(|r| *r > 0.02 * crete).collect();
        let (Some(debut), Some(fin)) = (parle.iter().position(|p| *p), parle.iter().rposition(|p| *p)) else { return vec![] };
        let (mut sorties, mut serie) = (vec![], 0u32);
        for p in &parle[debut..=fin] {
            if *p {
                if serie * 10 >= min_ms {
                    sorties.push(serie * 10);
                }
                serie = 0;
            } else {
                serie += 1;
            }
        }
        sorties
    }

    /// ⭐ **SUR LE VRAI MOTEUR** — `cargo test --bins essai_reel_pauses -- --ignored --nocapture` :
    /// « épi, il, lyre, midi » doit avoir TROIS vrais silences (≥ 150 ms), un par virgule. Avec le texte
    /// envoyé d'un bloc, le moteur n'en met aucun (mesuré : ~120 ms au mieux, ~35 ms après un point).
    #[test]
    #[ignore]
    fn essai_reel_pauses() {
        use crate::win32::{lecture_voix_pauses as pauses, tts::{dossier_moteur, dossier_tts}, tts_moteur::Moteur};
        let base = dossier_tts().expect("dossier d'installation");
        let mut moteur = Moteur::charger(&dossier_moteur(&base)).expect("moteur");
        let voix = base.join("voix").join("fr_FR-siwis-medium");
        let mut dire = |texte: &str| -> (Vec<f32>, u32) {
            let mut sons = Vec::new();
            let mut hz = 0;
            for m in pauses::decouper(texte) {
                let a = moteur.synthetiser(&voix, &m.texte, 1.0, 0).expect("synthèse");
                hz = a.hz;
                sons.push((pauses::rogner(&a.echantillons, a.hz).to_vec(), m.pause_ms));
            }
            (pauses::assembler(&sons, hz), hz)
        };
        let (liste, hz) = dire("épi, il, lyre, midi");
        let trous = silences_internes(&liste, hz, 150);
        println!("liste : {:.2} s, silences {trous:?} ms", liste.len() as f32 / hz as f32);
        assert_eq!(trous.len(), 3, "un silence par virgule : {trous:?}");
        assert!(trous.iter().all(|t| (200..=330).contains(t)), "durée voulue 230 ms : {trous:?}");
        let (phrases, hz) = dire("Il fait beau. Nous sortons ; tu viens ?\nOui !");
        let trous = silences_internes(&phrases, hz, 150);
        println!("phrases : {:.2} s, silences {trous:?} ms", phrases.len() as f32 / hz as f32);
        assert_eq!(trous.len(), 3, "point, point-virgule, point d'interrogation : {trous:?}");
    }

    fn v(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    /// ⭐ **« ship » N'EST JAMAIS LU PAR UNE VOIX FRANÇAISE** : sans voix anglaise installée, il n'y a
    /// pas de voix — le bouton propose l'installation au lieu de mal prononcer.
    #[test]
    fn une_voix_de_langue_ne_retombe_pas_sur_une_autre_langue() {
        let seulement_francais = v(&["fr_FR-siwis-medium"]);
        assert_eq!(voix_de_langue("en", &seulement_francais, Some("fr_FR-siwis-medium")), None);
        assert_eq!(voix_de_langue("fr", &seulement_francais, None).as_deref(), Some("fr_FR-siwis-medium"));
        assert_eq!(voix_de_langue("fr", &[], None), None);
    }

    /// La voix choisie dans les Réglages passe si elle est de la langue ET installée ; sinon, la
    /// première installée de la langue (pas la « voix par défaut » du catalogue, qui peut manquer).
    #[test]
    fn la_voix_preferee_passe_sinon_la_premiere_installee_de_la_langue() {
        let installees = v(&["fr_FR-tom-medium", "en_GB-alba-medium"]);
        assert_eq!(voix_de_langue("fr", &installees, Some("fr_FR-tom-medium")).as_deref(), Some("fr_FR-tom-medium"));
        assert_eq!(voix_de_langue("fr", &installees, Some("fr_FR-siwis-medium")).as_deref(), Some("fr_FR-tom-medium"), "préférée non installée");
        assert_eq!(voix_de_langue("en", &installees, Some("fr_FR-tom-medium")).as_deref(), Some("en_GB-alba-medium"), "préférée d'une autre langue");
    }

    #[test]
    fn sans_moteur_un_clic_ne_peut_pas_allumer() {
        assert_eq!(decider(false, false), Bascule::NonInstalle);
    }

    #[test]
    fn avec_le_moteur_un_clic_allume_puis_eteint() {
        assert_eq!(decider(true, false), Bascule::Allumee);
        assert_eq!(decider(true, true), Bascule::Eteinte);
    }

    #[test]
    fn on_peut_toujours_eteindre_meme_si_le_moteur_a_disparu() {
        assert_eq!(decider(false, true), Bascule::Eteinte);
    }

    #[test]
    fn les_trois_etats_ont_une_infobulle_distincte_qui_cite_le_clic_droit_ou_les_reglages() {
        let libelles = [
            "Lecture à voix haute — non installée (clic : ouvrir les réglages)",
            "Lecture à voix haute — activée (clic : désactiver, clic droit : réglages)",
            "Lecture à voix haute — désactivée (clic : activer, clic droit : réglages)",
        ];
        let dictionnaire = include_str!("../../assets/i18n/en.tsv");
        for libelle in libelles {
            assert!(dictionnaire.contains(&format!("{libelle}	")), "pas de traduction anglaise : {libelle}");
        }
    }

    #[test]
    fn la_rubrique_visee_est_celle_de_la_page_des_reglages() {
        const PAGE: &str = include_str!("../../assets/popups/settings.html");
        assert!(PAGE.contains(&format!("el(\"h2\", {{}}, [\"{RUBRIQUE}\"])")));
    }

    #[test]
    fn le_message_d_essai_dit_ou_ca_a_joue() {
        assert_eq!(message_d_essai(0, 0, &[]).unwrap(), "Lu sur la sortie par défaut.");
        assert_eq!(message_d_essai(2, 0, &[]).unwrap(), "Lu sur 2 sortie(s).");
        let m = message_d_essai(2, 1, &[]).unwrap();
        assert!(m.contains("1 remplacée(s) par la sortie par défaut"), "{m}");
    }

    #[test]
    fn une_erreur_de_lecture_l_emporte_sur_le_succes() {
        let e = message_d_essai(1, 0, &["ouverture de la sortie : 0x8889000A".to_string()]).unwrap_err();
        assert!(e.contains("0x8889000A"));
    }

    #[test]
    fn une_voix_non_installee_n_est_pas_ecoutee_ni_choisie() {
        ecouter("voix-qui-n-existe-pas");
        assert_eq!(*verrou(&ESSAI), Essai::Aucun, "aucun essai lancé pour une voix absente");
    }

    #[test]
    fn l_etat_pousse_a_la_page_porte_les_cles_attendues() {
        let etat = etat_json();
        for cle in ["mp3", "allumee", "notifications", "apps", "pressePapiers", "voixParLangue", "repli", "sorties", "essai"] {
            assert!(etat.get(cle).is_some(), "clé manquante : {cle}");
        }
    }

    #[test]
    fn une_note_markdown_est_nettoyee_avant_d_etre_lue() {
        let note = "# Courses
![photo](a.png)
- [ ] du **pain**
- [x] voir [le site](https://exemple.fr) demain
> `code` fin";
        assert_eq!(texte_de_note(note), "Courses. du pain. voir le site demain. code fin");
    }

    #[test]
    fn un_crochet_sans_lien_est_conserve() {
        assert_eq!(texte_de_note("a [b] c"), "a [b] c");
        assert_eq!(texte_de_note("[mal](fermé"), "[mal](fermé");
    }

    #[test]
    fn une_notification_se_dit_titre_puis_message() {
        assert_eq!(texte_de_notification("Discord", "Salut !").as_deref(), Some("Discord. Salut !"));
        assert_eq!(texte_de_notification("  ", "Seul").as_deref(), Some("Seul"));
        assert_eq!(texte_de_notification("Titre", "").as_deref(), Some("Titre"));
        assert_eq!(texte_de_notification("", "  "), None);
    }

    #[test]
    fn le_nom_de_fichier_propose_est_valide_sous_windows() {
        assert_eq!(nom_mp3_propose("Bonjour le monde"), "Bonjour le monde");
        assert_eq!(nom_mp3_propose("a/b:c*d?e"), "a-b-c-d-e");
        assert_eq!(nom_mp3_propose("  ...  "), "lecture");
        assert_eq!(nom_mp3_propose(""), "lecture");
        assert!(nom_mp3_propose(&"x".repeat(200)).chars().count() <= 40);
        for interdit in ['\\', '/', ':', '*', '?', '"', '<', '>', '|'] {
            assert!(!nom_mp3_propose(&format!("a{interdit}b")).contains(interdit), "{interdit}");
        }
    }

    #[test]
    fn un_texte_vide_n_est_pas_enregistre() {
        enregistrer_mp3("  ", std::path::PathBuf::from("inutile.mp3"));
        assert!(matches!(&*verrou(&MP3), Essai::Echec(_)));
        *verrou(&MP3) = Essai::Aucun;
    }

    #[test]
    fn un_long_texte_est_coupe_en_blocs_sans_rien_perdre() {
        let paragraphe = "Une phrase assez longue pour compter. Une autre phrase la suit ! Et une troisieme ? Oui.";
        let texte = std::iter::repeat(paragraphe).take(200).collect::<Vec<_>>().join("

");
        let blocs = decouper_en_blocs(&texte, 500);
        assert!(blocs.len() > 10);
        assert!(blocs.iter().all(|b| b.chars().count() <= 500), "un bloc dépasse la borne");
        let mots = |s: &str| s.split_whitespace().count();
        assert_eq!(blocs.iter().map(|b| mots(b)).sum::<usize>(), mots(&texte), "des mots ont disparu");
    }

    /// ⭐ Un texte qui tient dans un bloc DOIT en ressortir intact : les lignes vides (pause de
    /// paragraphe, 750 ms) ne doivent pas devenir de simples sauts de ligne (380 ms) — sinon le MP3
    /// n'a pas le rythme de la lecture à voix haute.
    #[test]
    fn un_texte_court_garde_ses_paragraphes_dans_son_bloc() {
        let texte = "un\n\ndeux\ntrois\n\nquatre";
        assert_eq!(decouper_en_blocs(texte, 3000), vec![texte.to_string()]);
        let pauses = |t: &str| crate::win32::lecture_voix_pauses::decouper(t).iter().map(|s| s.pause_ms).collect::<Vec<_>>();
        assert_eq!(pauses(&decouper_en_blocs(texte, 3000).join("\n")), pauses(texte));
    }

    /// Le silence posé ENTRE deux blocs reprend celui du texte : un paragraphe coupé là vaut une
    /// pause de paragraphe, une fin de ligne une pause de ligne.
    #[test]
    fn la_pause_entre_deux_blocs_suit_la_coupe() {
        use crate::win32::lecture_voix_pauses::{PAUSE_LIGNE_MS, PAUSE_PARAGRAPHE_MS};
        let blocs = decouper_en_blocs("aaaa\n\nbbbb", 4);
        assert_eq!(blocs, vec!["aaaa\n".to_string(), "bbbb".to_string()]);
        assert_eq!(pause_apres_bloc(&blocs[0]), PAUSE_PARAGRAPHE_MS);
        assert_eq!(pause_apres_bloc("aaaa"), PAUSE_LIGNE_MS);
    }

    #[test]
    fn une_ligne_sans_espace_est_coupee_a_la_longueur_exacte() {
        let blocs = decouper_en_blocs(&"x".repeat(1050), 500);
        assert_eq!(blocs.iter().map(|b| b.chars().count()).collect::<Vec<_>>(), vec![500, 500, 50]);
    }

    #[test]
    fn une_ligne_trop_longue_est_coupee_de_preference_a_une_fin_de_phrase() {
        let blocs = decouper_en_blocs("Premiere phrase ici. Deuxieme phrase la suite", 30);
        assert_eq!(blocs[0], "Premiere phrase ici.");
        assert!(decouper_en_blocs("", 10).is_empty());
    }

    #[test]
    fn le_texte_est_compacte_et_borne() {
        assert_eq!(preparer_texte("  Bonjour   toi \n\n\n  le   monde \n").as_deref(), Some("Bonjour toi\n\nle monde"), "espaces compactés, sauts gardés, lignes vides fondues en une");
        assert_eq!(preparer_texte("a\r\nb").as_deref(), Some("a\nb"));
        let long = "a ".repeat(CARACTERES_MAX);
        assert_eq!(preparer_texte(&long).unwrap().chars().count(), CARACTERES_MAX);
        let accents = "é".repeat(CARACTERES_MAX + 10);
        assert_eq!(preparer_texte(&accents).unwrap().chars().count(), CARACTERES_MAX, "coupe sur une frontière de caractère");
    }

    #[test]
    fn un_texte_sans_rien_a_dire_n_est_pas_lu() {
        for t in ["", "   ", "…", "!!! ??? ---", "
	"] {
            assert_eq!(preparer_texte(t), None, "{t:?}");
        }
    }

    #[test]
    fn la_file_jette_les_plus_anciens() {
        let mut f = std::collections::VecDeque::new();
        for i in 0..(FILE_MAX + 3) {
            empiler(&mut f, format!("t{i}"));
        }
        assert_eq!(f.len(), FILE_MAX);
        assert_eq!(f.front().map(String::as_str), Some("t3"));
        assert_eq!(f.back().map(String::as_str), Some("t7"));
    }

    #[test]
    fn lire_ne_fait_rien_quand_la_lecture_est_eteinte() {
        // Aucun interrupteur allumé dans les tests : rien ne doit entrer en file.
        if !est_allumee() {
            assert!(!lire("Bonjour tout le monde"));
        }
    }
}
