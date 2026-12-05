//! **LA BATTERIE DES PÉRIPHÉRIQUES SANS FIL** — DEMANDE (2026-12-03) : l'applet
//! « Batterie » de la barre du bas, idée n°2 du relevé de Muelle / BatteryHub.
//!
//! ⛔ **UNE SOURIS LOGITECH LIGHTSPEED N'EST PAS UN APPAREIL BLUETOOTH.** Elle parle
//! au récepteur USB (VID 046D, PID C547 pour la G502 X PLUS mesurée), donc ni la
//! propriété batterie de PnP ni le service GATT n'existent pour elle : seul le
//! protocole **HID++ 2.0** de Logitech donne son niveau. Mesuré le 2026-12-03 :
//! `IRoot::GetFeature(0x1004)` → index 6, puis fonction 1 → `2F 04 00` = 47 %,
//! « ne charge pas ».
//!
//! * Interface utilisée : collection `0xFF00` / usage `0x0002` du récepteur (rapports
//!   LONGS, identifiant `0x11`, 20 octets). Elle s'ouvre malgré G HUB.
//! * Lecture SEULE : on pose des questions, on ne règle rien sur la souris.
//! * ⛔ Une lecture prend jusqu'à ~400 ms par appareil absent : elle vit sur **son
//!   propre fil** (`demarrer`), jamais sur celui du dessin. `instantane()` ne lit
//!   qu'un verrou.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use super::batterie_historique::{self, Historique};
use super::{batterie_alerte, batterie_reglages};

const VENDEUR_LOGITECH: u16 = 0x046D;
const PAGE_HIDPP: u16 = 0xFF00;
const USAGE_RAPPORT_LONG: u16 = 0x0002;
/// Identifiant de rapport HID++ « long » (20 octets).
const RAPPORT_LONG: u8 = 0x11;
/// Notre identifiant logiciel : distinct de ceux de G HUB pour ne pas lire ses réponses.
const ID_LOGICIEL: u8 = 0x0B;
const DELAI_REPONSE: Duration = Duration::from_millis(400);
/// Combien de fois une question restée SANS réponse est reposée.
const ESSAIS_PAR_QUESTION: u8 = 3;
/// Un récepteur LIGHTSPEED / Unifying porte jusqu'à six appareils (index 1 à 6).
const APPAREILS_PAR_RECEPTEUR: u8 = 6;

const FONCTION_BATTERIE_UNIFIEE: u16 = 0x1004;
const FONCTION_ETAT_BATTERIE: u16 = 0x1000;
const FONCTION_NOM: u16 = 0x0005;

/// Ce que l'appareil fait au moment du relevé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Il répond : son niveau (s'il y en a un) est celui d'à l'instant.
    Actif,
    /// Il ne répond pas pour l'instant (souris au repos…) : le niveau, s'il est affiché, est le dernier connu.
    Veille,
    /// Le récepteur est là mais l'appareil est éteint.
    Eteint,
}

/// Un appareil sans fil et ce qu'on en sait à ce relevé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Niveau {
    /// ⭐ L'IDENTITÉ STABLE (`hub:logi:unit:…` pour les pilotes) : les réglages, l'alerte et
    /// l'historique de décharge s'y accrochent. Voir `batterie_reglages` pour le piège de la clé du repli.
    pub cle: String,
    pub nom: String,
    /// Le nom a été CHOISI par l'utilisateur : on ne lui retire pas de « marque » pour l'affichage court.
    pub renomme: bool,
    /// `None` : le niveau est inconnu à cet instant (et on n'a pas de dernier niveau à montrer).
    pub pourcent: Option<u8>,
    pub en_charge: bool,
    pub presence: Presence,
    /// Secondes restantes estimées (`batterie_historique`), seulement pour une lecture fraîche en décharge.
    pub reste_s: Option<u64>,
}

impl Niveau {
    /// Un appareil actif dont le niveau est lu.
    pub fn lu(cle: &str, nom: &str, pourcent: u8, en_charge: bool) -> Self {
        Self {
            cle: cle.to_string(),
            nom: nom.to_string(),
            renomme: false,
            pourcent: Some(pourcent),
            en_charge,
            presence: Presence::Actif,
            reste_s: None,
        }
    }

    /// Ce niveau vient-il d'une lecture d'à l'instant (donc fiable pour une alerte, une estimation) ?
    pub fn est_frais(&self) -> bool {
        self.presence == Presence::Actif && self.pourcent.is_some()
    }
}

/// Combien de relevés CONSÉCUTIFS ratés un appareil connu supporte avant de disparaître.
/// ⛔ Un relevé isolé qui échoue (souris endormie, G HUB qui occupe le récepteur, nom
/// illisible) ne doit pas faire clignoter l'indicateur : avec un relevé par minute, la
/// souris vraiment éteinte disparaît après `MAX_RELEVES_RATES` minutes.
const MAX_RELEVES_RATES: u8 = 5;
/// Le nom de repli quand celui de l'appareil ne se lit pas.
const NOM_PAR_DEFAUT: &str = "Logitech";

/// Un appareil suivi d'un relevé à l'autre. La clé (`niveau.cle`) ne change pas quand le nom,
/// lui, ne se lit pas.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Suivi {
    niveau: Niveau,
    rates: u8,
}

/// Fusionne un relevé dans ce qui était connu : un appareil lu est mis à jour (et garde son
/// vrai nom si le nouveau est le nom de repli), un appareil absent est conservé jusqu'à
/// `MAX_RELEVES_RATES` relevés ratés d'affilée. Trié par clé : l'ordre affiché est stable.
///
/// Un appareil ENDORMI ou ÉTEINT dont le niveau est illisible garde son DERNIER niveau connu
/// (« 47 %, en veille ») plutôt que de passer à « inconnu » : c'est ce qu'une souris au repos
/// fait la moitié du temps.
fn fusionner(avant: &[Suivi], releve: Vec<Niveau>) -> Vec<Suivi> {
    let mut suite: Vec<Suivi> = releve
        .into_iter()
        .map(|mut niveau| {
            if let Some(connu) = avant.iter().find(|a| a.niveau.cle == niveau.cle) {
                if niveau.nom == NOM_PAR_DEFAUT {
                    niveau.nom = connu.niveau.nom.clone();
                }
                if niveau.pourcent.is_none() && niveau.presence != Presence::Actif {
                    niveau.pourcent = connu.niveau.pourcent;
                }
            }
            Suivi { niveau, rates: 0 }
        })
        .collect();
    for ancien in avant {
        if !suite.iter().any(|n| n.niveau.cle == ancien.niveau.cle) && ancien.rates < MAX_RELEVES_RATES {
            // ⛔ Gardé faute de réponse : son niveau est PÉRIMÉ. Il passe en « veille » pour que ni
            // l'alerte ni l'estimation du temps restant ne le prennent pour une lecture d'à l'instant.
            let mut niveau = ancien.niveau.clone();
            if niveau.presence == Presence::Actif {
                niveau.presence = Presence::Veille;
            }
            niveau.reste_s = None;
            suite.push(Suivi { niveau, rates: ancien.rates + 1 });
        }
    }
    suite.sort_by(|a, b| a.niveau.cle.cmp(&b.niveau.cle));
    suite
}

/// Décode la réponse de `0x1004` (batterie unifiée, fonction 1) : octet 0 = charge
/// en %, octet 2 = état (0 décharge, 1 à 3 charge ou pleine, 4 erreur).
pub fn decoder_batterie_unifiee(reponse: &[u8]) -> Option<(u8, bool)> {
    let (&pourcent, &etat) = (reponse.first()?, reponse.get(2)?);
    if pourcent > 100 || etat == 4 {
        return None;
    }
    Some((pourcent, (1..=3).contains(&etat)))
}

/// Décode la réponse de `0x1000` (état de la batterie, fonction 0) : octet 0 = charge
/// en %, octet 2 = état (0 décharge, 1 à 4 charge ou pleine).
pub fn decoder_etat_batterie(reponse: &[u8]) -> Option<(u8, bool)> {
    let (&pourcent, &etat) = (reponse.first()?, reponse.get(2)?);
    if pourcent > 100 {
        return None;
    }
    Some((pourcent, (1..=4).contains(&etat)))
}

/// Une question HID++ 2.0 : `[0x11, appareil, fonctionnalité, fonction<<4 | id, params…]`.
fn construire_requete(appareil: u8, index: u8, fonction: u8, params: &[u8]) -> [u8; 20] {
    let mut message = [0u8; 20];
    message[0] = RAPPORT_LONG;
    message[1] = appareil;
    message[2] = index;
    message[3] = (fonction << 4) | ID_LOGICIEL;
    let n = params.len().min(16);
    message[4..4 + n].copy_from_slice(&params[..n]);
    message
}

/// Vrai si `rapport` est la réponse à une question posée avec ces paramètres.
fn est_la_reponse(rapport: &[u8], appareil: u8, index: u8, fonction: u8) -> bool {
    rapport.len() >= 4
        && rapport[1] == appareil
        && rapport[2] == index
        && rapport[3] == ((fonction << 4) | ID_LOGICIEL)
}

/// Vrai si `rapport` est l'erreur HID++ (`0xFF`) de cet appareil.
fn est_une_erreur(rapport: &[u8], appareil: u8) -> bool {
    rapport.len() >= 4 && rapport[1] == appareil && rapport[2] == 0xFF
}

fn interroger(
    interface: &HidDevice,
    appareil: u8,
    index: u8,
    fonction: u8,
    params: &[u8],
) -> Option<Vec<u8>> {
    // ⛔ Une souris qui dort répond tard, ou pas à la première question (mesuré : environ un
    // relevé sur deux sans rien du tout). Un silence se redemande ; une ERREUR de l'appareil
    // (index inconnu, fonction absente) est une vraie réponse : on ne la redemande pas.
    for _ in 0..ESSAIS_PAR_QUESTION {
        interface.write(&construire_requete(appareil, index, fonction, params)).ok()?;
        let fin = Instant::now() + DELAI_REPONSE;
        while Instant::now() < fin {
            let mut rapport = [0u8; 20];
            let lus = interface.read_timeout(&mut rapport, 50).ok()?;
            if lus == 0 {
                continue;
            }
            let rapport = &rapport[..lus];
            if est_la_reponse(rapport, appareil, index, fonction) {
                return Some(rapport[4..].to_vec());
            }
            if est_une_erreur(rapport, appareil) {
                return None;
            }
        }
    }
    None
}

/// L'index d'une fonctionnalité dans la table de l'appareil (`IRoot`, index 0).
fn index_de(interface: &HidDevice, appareil: u8, identifiant: u16) -> Option<u8> {
    cherche_la_fonction(interface, appareil, identifiant)?
}

/// `None` : l'appareil n'a PAS répondu (endormi) ; `Some(None)` : il a répondu que la
/// fonctionnalité n'existe pas ; `Some(Some(i))` : elle est à l'index `i`.
fn cherche_la_fonction(interface: &HidDevice, appareil: u8, identifiant: u16) -> Option<Option<u8>> {
    let reponse = interroger(interface, appareil, 0x00, 0, &identifiant.to_be_bytes())?;
    Some(reponse.first().copied().filter(|&index| index != 0))
}

fn lire_nom(interface: &HidDevice, appareil: u8) -> Option<String> {
    let index = index_de(interface, appareil, FONCTION_NOM)?;
    let longueur = *interroger(interface, appareil, index, 0, &[])?.first()? as usize;
    let mut octets: Vec<u8> = Vec::new();
    while octets.len() < longueur {
        let morceau = interroger(interface, appareil, index, 1, &[octets.len() as u8])?;
        let avant = octets.len();
        octets.extend(morceau.iter().take_while(|&&c| c != 0).take(longueur - avant));
        if octets.len() == avant {
            break;
        }
    }
    let nom = String::from_utf8_lossy(&octets).trim().to_string();
    (!nom.is_empty()).then_some(nom)
}

fn lire_batterie(interface: &HidDevice, appareil: u8) -> Option<(u8, bool)> {
    // ⛔ Le repli sur `0x1000` n'est permis QUE si l'appareil a répondu qu'il n'a pas `0x1004`.
    // Mesuré sur la G502 X PLUS : si `0x1004` reste sans réponse, `0x1000` donne « 15 % en
    // charge » alors que la souris est à 46 % — l'indicateur sautait d'une valeur à l'autre.
    match cherche_la_fonction(interface, appareil, FONCTION_BATTERIE_UNIFIEE)? {
        Some(index) => return decoder_batterie_unifiee(&interroger(interface, appareil, index, 1, &[])?),
        None => {}
    }
    let index = index_de(interface, appareil, FONCTION_ETAT_BATTERIE)?;
    decoder_etat_batterie(&interroger(interface, appareil, index, 0, &[])?)
}

/// Les niveaux de tous les appareils joignables (un appareil endormi ou éteint ne répond
/// pas : il est simplement absent de la liste).
pub fn lire_logitech() -> Vec<Niveau> {
    lire_hidpp_avec_cles()
}

/// Le relevé de tous les appareils sans fil, avec la clé de chaque appareil.
///
/// ⛔ UN SEUL LECTEUR PAR RELEVÉ, jamais les deux : deux lecteurs sur le même récepteur
/// Logitech entrelaceraient leurs réponses. Les pilotes multi-marques (`batterie_lecteur`,
/// exécutable à part) d'abord ; s'il manque, plante ou dépasse son délai, la lecture HID++
/// interne ci-dessous prend le relais — c'est elle qui a été mesurée sur la G502 X PLUS.
fn lire_avec_cles() -> (SourceReleve, Vec<Niveau>) {
    match super::batterie_lecteur::lire() {
        Some(releve) => (SourceReleve::Pilotes, releve),
        None => (SourceReleve::Interne, lire_hidpp_avec_cles()),
    }
}

/// Qui a répondu à un relevé : les clés des deux lecteurs n'ont PAS le même format
/// (`hub:logi:unit:…` contre `0:1`), donc la même souris y a deux identités.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceReleve {
    Pilotes,
    Interne,
}

/// Ce que `fusionner` doit prendre pour « avant ». ⛔ Quand la source CHANGE (l'exécutable des
/// pilotes a raté ce relevé-ci, ou revient), on repart de zéro : sinon la même souris resterait
/// listée sous ses deux identités jusqu'à `MAX_RELEVES_RATES` relevés — deux lignes dans l'infobulle.
fn avant_pour<'a>(derniere: Option<SourceReleve>, source: SourceReleve, suivis: &'a [Suivi]) -> &'a [Suivi] {
    if derniere == Some(source) { suivis } else { &[] }
}

/// La lecture HID++ interne (récepteurs Logitech seulement), clé = récepteur + index.
fn lire_hidpp_avec_cles() -> Vec<Niveau> {
    let Ok(api) = HidApi::new() else { return Vec::new() };
    let mut niveaux = Vec::new();
    let interfaces = api.device_list().filter(|i| {
        i.vendor_id() == VENDEUR_LOGITECH && i.usage_page() == PAGE_HIDPP && i.usage() == USAGE_RAPPORT_LONG
    });
    for (numero, info) in interfaces.enumerate() {
        let Ok(interface) = info.open_device(&api) else { continue };
        for appareil in 1..=APPAREILS_PAR_RECEPTEUR {
            let Some((pourcent, en_charge)) = lire_batterie(&interface, appareil) else { continue };
            let nom = lire_nom(&interface, appareil).unwrap_or_else(|| NOM_PAR_DEFAUT.to_string());
            niveaux.push(Niveau::lu(&format!("{numero}:{appareil}"), &nom, pourcent, en_charge));
        }
    }
    niveaux
}

fn niveaux_partages() -> &'static Mutex<Vec<Niveau>> {
    static NIVEAUX: OnceLock<Mutex<Vec<Niveau>>> = OnceLock::new();
    NIVEAUX.get_or_init(|| Mutex::new(Vec::new()))
}

static EN_COURS: AtomicBool = AtomicBool::new(false);
static RELEVE_DEMANDE: AtomicBool = AtomicBool::new(false);

/// Ajoute au relevé fusionné ce qui s'en déduit : l'historique de décharge et le temps restant.
/// Rend les niveaux à publier et `true` si l'historique a changé (donc à sauvegarder).
///
/// Seule une lecture FRAÎCHE (`est_frais`) alimente l'historique : un appareil gardé faute de
/// réponse est en « veille » (voir `fusionner`), son niveau est périmé.
fn completer(suivis: &[Suivi], historique: &mut Historique, maintenant: i64) -> (Vec<Niveau>, bool) {
    let mut change = false;
    let niveaux = suivis
        .iter()
        .map(|suivi| {
            let mut niveau = suivi.niveau.clone();
            niveau.reste_s = None;
            if let (true, Some(pourcent)) = (niveau.est_frais(), niveau.pourcent) {
                change |= historique.noter(&niveau.cle, maintenant, pourcent, niveau.en_charge);
                if !niveau.en_charge {
                    niveau.reste_s = historique.estimer(&niveau.cle, maintenant);
                }
            }
            niveau
        })
        .collect();
    (niveaux, change)
}

fn maintenant_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Lance le fil de relevé (une seule fois, quels que soient les appels).
pub fn demarrer() {
    if EN_COURS.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("batterie-peripheriques".into()).spawn(|| {
        let mut suivis: Vec<Suivi> = Vec::new();
        let mut derniere: Option<SourceReleve> = None;
        let mut historique = batterie_historique::charger();
        let mut declenchees: HashSet<String> = HashSet::new();
        loop {
            let (source, releve) = lire_avec_cles();
            suivis = fusionner(avant_pour(derniere, source, &suivis), releve);
            derniere = Some(source);
            let (niveaux, change) = completer(&suivis, &mut historique, maintenant_unix());
            if change {
                batterie_historique::sauver(&historique);
            }
            // L'alerte juge ce que l'utilisateur VOIT : un appareil masqué ne fait pas de bruit.
            let alertes = batterie_alerte::evaluer(
                &mut declenchees,
                &batterie_reglages::appliquer_courants(&niveaux),
                batterie_reglages::seuil_courant(),
            );
            batterie_alerte::deposer(alertes);
            if let Ok(mut partage) = niveaux_partages().lock() {
                *partage = niveaux;
            }
            // ⭐ La période est relue À CHAQUE TOUR d'attente : la changer dans les Réglages prend
            // effet tout de suite, pas après la fin de l'ancienne attente (jusqu'à 30 min).
            let debut = Instant::now();
            while debut.elapsed() < batterie_reglages::periode_courante() && !RELEVE_DEMANDE.swap(false, Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    });
}

/// Demande un relevé immédiat (clic sur l'applet) au lieu d'attendre la minute.
pub fn actualiser() {
    RELEVE_DEMANDE.store(true, Ordering::SeqCst);
}

/// Le dernier relevé connu, TOUS appareils (masqués compris) — ne lit qu'un verrou, sans toucher
/// au matériel. C'est ce que la page des Réglages liste ; l'affichage passe par `affichables`.
pub fn instantane() -> Vec<Niveau> {
    niveaux_partages().lock().map(|n| n.clone()).unwrap_or_default()
}

/// Ce que la barre du bas et l'infobulle montrent : le dernier relevé, appareils masqués ôtés et
/// noms choisis appliqués. Recalculé à chaque appel pour qu'un réglage agisse tout de suite.
pub fn affichables() -> Vec<Niveau> {
    batterie_reglages::appliquer_courants(&instantane())
}

/// Le plus bas des niveaux CONNUS d'appareils qui ne sont pas éteints, celui que l'icône met en avant.
pub fn le_plus_bas(niveaux: &[Niveau]) -> Option<&Niveau> {
    niveaux.iter().filter(|n| n.presence != Presence::Eteint && n.pourcent.is_some()).min_by_key(|n| n.pourcent)
}

fn mot(francais: &str) -> String {
    crate::ui::langue::traduire(francais).into_owned()
}

/// Une ligne de l'infobulle. Chaque morceau de phrase est traduit SÉPARÉMENT : le dictionnaire
/// reconnaît une phrase entière, et une infobulle de plusieurs appareils n'en est jamais une.
fn ligne(n: &Niveau) -> String {
    let etat = match (n.presence, n.pourcent) {
        (Presence::Eteint, _) => mot("éteint"),
        (Presence::Veille, Some(p)) => format!("{p} % ({})", mot("en veille")),
        (Presence::Veille, None) => mot("en veille"),
        (Presence::Actif, Some(p)) => {
            let mut texte = format!("{p} %");
            if n.en_charge {
                texte.push_str(&format!(" ({})", mot("en charge")));
            }
            if let Some(reste) = n.reste_s {
                texte.push_str(&format!(", {}", batterie_historique::texte_restant(reste)));
            }
            texte
        }
        (Presence::Actif, None) => mot("niveau inconnu"),
    };
    format!("{} : {etat}", n.nom)
}

/// Le texte de l'infobulle : un appareil par ligne.
pub fn libelle(niveaux: &[Niveau]) -> String {
    if niveaux.is_empty() {
        return mot("Batterie : aucun appareil sans fil détecté");
    }
    niveaux.iter().map(ligne).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_reponse_mesuree_de_la_g502_donne_47_pour_cent_sans_charge() {
        assert_eq!(decoder_batterie_unifiee(&[0x2F, 0x04, 0x00, 0x00]), Some((47, false)));
    }

    #[test]
    fn un_etat_de_charge_est_reconnu_pour_les_deux_fonctionnalites() {
        assert_eq!(decoder_batterie_unifiee(&[80, 4, 1]), Some((80, true)));
        assert_eq!(decoder_etat_batterie(&[100, 0, 3]), Some((100, true)));
        assert_eq!(decoder_etat_batterie(&[30, 0, 0]), Some((30, false)));
    }

    #[test]
    fn une_erreur_materielle_ou_un_pourcentage_absurde_ne_donne_rien() {
        assert_eq!(decoder_batterie_unifiee(&[50, 4, 4]), None);
        assert_eq!(decoder_batterie_unifiee(&[101, 4, 0]), None);
        assert_eq!(decoder_etat_batterie(&[200, 0, 0]), None);
    }

    #[test]
    fn une_reponse_trop_courte_ne_donne_rien() {
        assert_eq!(decoder_batterie_unifiee(&[50]), None);
        assert_eq!(decoder_etat_batterie(&[]), None);
    }

    #[test]
    fn un_changement_de_source_ne_liste_pas_la_meme_souris_deux_fois() {
        let souris = |cle: &str, nom: &str| Niveau::lu(cle, nom, 47, false);
        let par_les_pilotes = fusionner(&[], vec![souris("hub:logi:unit:3B980E70", "Logitech G502 X PLUS")]);
        // Le relevé suivant vient de la lecture interne : autre clé pour la même souris.
        let avant = avant_pour(Some(SourceReleve::Pilotes), SourceReleve::Interne, &par_les_pilotes);
        let ensuite = fusionner(avant, vec![souris("0:1", "G502 X PLUS")]);
        assert_eq!(ensuite.len(), 1);
        // Tant que la source reste la même, un relevé raté est bien toléré.
        let meme = avant_pour(Some(SourceReleve::Pilotes), SourceReleve::Pilotes, &par_les_pilotes);
        assert_eq!(fusionner(meme, Vec::new()).len(), 1);
    }

    #[test]
    fn la_requete_porte_l_appareil_la_fonction_et_notre_identifiant() {
        let m = construire_requete(1, 6, 1, &[0xAA]);
        assert_eq!(&m[..5], &[0x11, 1, 6, 0x1B, 0xAA]);
        assert_eq!(m.len(), 20);
    }

    #[test]
    fn seule_la_reponse_a_notre_question_est_retenue() {
        let mut r = [0u8; 20];
        r[0] = 0x11;
        r[1] = 1;
        r[2] = 6;
        r[3] = 0x1B;
        assert!(est_la_reponse(&r, 1, 6, 1));
        assert!(!est_la_reponse(&r, 2, 6, 1), "autre appareil");
        r[3] = 0x17;
        assert!(!est_la_reponse(&r, 1, 6, 1), "l'identifiant d'un autre logiciel (G HUB)");
        r[2] = 0xFF;
        assert!(est_une_erreur(&r, 1));
    }

    #[test]
    fn le_plus_bas_gagne_et_l_infobulle_liste_chaque_appareil() {
        crate::ui::langue::sans_traduction(|| {
            let niveaux = vec![Niveau::lu("a", "G502 X PLUS", 47, false), Niveau::lu("b", "Casque", 12, true)];
            assert_eq!(le_plus_bas(&niveaux).and_then(|n| n.pourcent), Some(12));
            assert_eq!(libelle(&niveaux), "G502 X PLUS : 47 %\nCasque : 12 % (en charge)");
            assert!(libelle(&[]).contains("aucun appareil"));
        });
    }

    fn etat(cle: &str, nom: &str, pourcent: Option<u8>, presence: Presence) -> Niveau {
        Niveau { pourcent, presence, ..Niveau::lu(cle, nom, 0, false) }
    }

    /// ⭐ L'infobulle dit l'état de CHAQUE appareil, y compris ceux dont on n'a pas de niveau.
    #[test]
    fn l_infobulle_dit_veille_eteint_et_niveau_inconnu() {
        crate::ui::langue::sans_traduction(|| {
            let niveaux = vec![
                etat("a", "Souris", Some(47), Presence::Veille),
                etat("b", "Casque", Some(80), Presence::Eteint),
                etat("c", "Enceinte", None, Presence::Actif),
                etat("d", "Clavier", None, Presence::Veille),
            ];
            assert_eq!(
                libelle(&niveaux),
                "Souris : 47 % (en veille)\nCasque : éteint\nEnceinte : niveau inconnu\nClavier : en veille"
            );
        });
    }

    #[test]
    fn l_infobulle_ajoute_le_temps_restant_quand_il_est_connu() {
        crate::ui::langue::sans_traduction(|| {
            let niveau = Niveau { reste_s: Some(3 * 86400), ..Niveau::lu("a", "Souris", 47, false) };
            assert_eq!(libelle(&[niveau]), "Souris : 47 %, environ 3 j restants");
        });
    }

    /// ⛔ Le plus bas ne compte que des niveaux CONNUS d'appareils ALLUMÉS : un casque éteint à 3 %
    /// (dernier niveau gardé) ne doit pas faire croire que la batterie est faible.
    #[test]
    fn le_plus_bas_ignore_les_inconnus_et_les_appareils_eteints() {
        let niveaux = vec![
            etat("a", "Casque", Some(3), Presence::Eteint),
            etat("b", "Enceinte", None, Presence::Actif),
            etat("c", "Souris", Some(60), Presence::Veille),
        ];
        assert_eq!(le_plus_bas(&niveaux).map(|n| n.nom.as_str()), Some("Souris"));
        assert!(le_plus_bas(&niveaux[..2]).is_none(), "plus aucun niveau connu : rien à mettre en avant");
    }

    /// ⛔ Un appareil gardé faute de réponse a un niveau PÉRIMÉ : il passe en « veille », sinon
    /// l'alerte et l'estimation le prendraient pour une lecture d'à l'instant.
    #[test]
    fn un_appareil_garde_faute_de_reponse_n_est_plus_une_lecture_fraiche() {
        let suivis = fusionner(&[], vec![Niveau { reste_s: Some(5), ..Niveau::lu("a", "Souris", 47, false) }]);
        assert!(suivis[0].niveau.est_frais());
        let ensuite = fusionner(&suivis, Vec::new());
        assert_eq!((ensuite[0].niveau.pourcent, ensuite[0].niveau.presence), (Some(47), Presence::Veille));
        assert!(!ensuite[0].niveau.est_frais());
        assert_eq!(ensuite[0].niveau.reste_s, None);
    }

    #[test]
    fn un_appareil_endormi_garde_son_dernier_niveau_connu() {
        let suivis = fusionner(&[], vec![Niveau::lu("a", "Souris", 47, false)]);
        let dort = etat("a", "Souris", None, Presence::Veille);
        assert_eq!(fusionner(&suivis, vec![dort])[0].niveau.pourcent, Some(47));
        // Mais un appareil ACTIF sans niveau reste « inconnu » : on ne lui invente pas de niveau.
        let muet = etat("a", "Souris", None, Presence::Actif);
        assert_eq!(fusionner(&suivis, vec![muet])[0].niveau.pourcent, None);
    }

    /// ⭐ L'estimation naît de l'historique, et seulement d'une lecture fraîche.
    #[test]
    fn le_temps_restant_vient_de_l_historique_d_une_lecture_fraiche() {
        const H: i64 = 3600;
        let mut historique = Historique::default();
        let mut suivis = fusionner(&[], vec![Niveau::lu("a", "Souris", 50, false)]);
        let _ = completer(&suivis, &mut historique, 0);
        for (t, p) in [(10 * H, 49), (30 * H, 47)] {
            suivis = fusionner(&suivis, vec![Niveau::lu("a", "Souris", p, false)]);
            let (niveaux, change) = completer(&suivis, &mut historique, t);
            assert!(change);
            if p == 47 {
                assert_eq!(niveaux[0].reste_s, Some(470 * 3600), "2 points en 20 h, 47 % restants");
            }
        }
        // Un relevé raté : l'appareil est gardé en veille, sans estimation ni nouvel échantillon.
        suivis = fusionner(&suivis, Vec::new());
        let (niveaux, change) = completer(&suivis, &mut historique, 31 * H);
        assert!(!change);
        assert_eq!(niveaux[0].reste_s, None);
        // En charge : l'historique est effacé et aucune estimation n'est donnée.
        suivis = fusionner(&suivis, vec![Niveau::lu("a", "Souris", 60, true)]);
        let (niveaux, change) = completer(&suivis, &mut historique, 40 * H);
        assert!(change);
        assert_eq!(niveaux[0].reste_s, None);
    }

    fn lu(cle: &str, nom: &str, pourcent: u8) -> Niveau {
        Niveau::lu(cle, nom, pourcent, false)
    }

    /// ⛔ LE BUG : un relevé qui ne trouve rien faisait disparaître l'indicateur jusqu'au
    /// relevé suivant. Un appareil connu survit à `MAX_RELEVES_RATES` relevés vides, pas à un de plus.
    #[test]
    fn un_releve_rate_ne_fait_pas_disparaitre_un_appareil_connu() {
        let mut suivis = fusionner(&[], vec![lu("0:1", "G502", 47)]);
        for _ in 0..MAX_RELEVES_RATES {
            suivis = fusionner(&suivis, Vec::new());
            assert_eq!(suivis.len(), 1, "encore affiché");
            assert_eq!(suivis[0].niveau.pourcent, Some(47), "dernier niveau connu");
        }
        suivis = fusionner(&suivis, Vec::new());
        assert!(suivis.is_empty(), "vraiment absent : retiré");
    }

    #[test]
    fn un_releve_reussi_remet_le_compteur_a_zero_et_met_le_niveau_a_jour() {
        let mut suivis = fusionner(&[], vec![lu("0:1", "G502", 47)]);
        suivis = fusionner(&suivis, Vec::new());
        suivis = fusionner(&suivis, vec![lu("0:1", "G502", 45)]);
        assert_eq!((suivis[0].niveau.pourcent, suivis[0].rates), (Some(45), 0));
    }

    #[test]
    fn un_nom_illisible_ne_remplace_pas_le_vrai_nom() {
        let suivis = fusionner(&[], vec![lu("0:1", "G502 X PLUS", 47)]);
        let suivis = fusionner(&suivis, vec![lu("0:1", NOM_PAR_DEFAUT, 46)]);
        assert_eq!(suivis[0].niveau.nom, "G502 X PLUS");
        assert_eq!(suivis[0].niveau.pourcent, Some(46));
    }

    #[test]
    fn l_ordre_des_appareils_est_stable() {
        let suivis = fusionner(&[], vec![lu("0:2", "Casque", 12), lu("0:1", "G502", 47)]);
        let suivis = fusionner(&suivis, vec![lu("0:1", "G502", 47)]);
        let noms: Vec<&str> = suivis.iter().map(|s| s.niveau.nom.as_str()).collect();
        assert_eq!(noms, vec!["G502", "Casque"]);
    }

    /// Essai MATÉRIEL, à lancer à la main : `cargo test essai_reel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn essai_reel_qui_lit_la_souris() {
        let niveaux = lire_logitech();
        println!("{niveaux:?}");
        assert!(!niveaux.is_empty(), "aucun appareil Logitech n'a répondu");
    }
}
