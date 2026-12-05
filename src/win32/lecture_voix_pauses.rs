//! **LES PONCTUATIONS DE LA LECTURE À VOIX HAUTE** : un silence de durée RÉGLÉE à chaque virgule,
//! point, point-virgule, saut de ligne.
//!
//! DEMANDE EXPLICITE (2026-12-05) : « faire respecter les ponctuations au tts ».
//!
//! ⛔ **MESURÉ le 2026-12-05 sur Piper (voix `fr_FR-siwis-medium`)** : « épi, il, lyre, midi » ne
//! met que ~120 ms de silence après une virgule, « épi. il. lyre. midi. » ~35 ms après un point, et
//! un saut de ligne ~80 ms — à peine plus que des mots séparés par des espaces (~60 ms). Le moteur
//! ne « respecte » donc pas la ponctuation : on la respecte NOUS-MÊMES. Le texte est coupé à chaque
//! signe, chaque morceau est synthétisé (le signe reste collé au morceau : « ça va ? » garde son
//! intonation montante), puis les morceaux sont recollés avec un silence que NOUS fixons. Pour que le
//! silence soit exact, les silences que le moteur ajoute au début et à la fin de chaque morceau
//! sont rognés (`rogner`).
//!
//! Tout est PUR : la synthèse est dans `lecture_voix::synthetiser`.

/// Un morceau de texte à synthétiser, et le silence qui le suit.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Segment {
    pub texte: String,
    pub pause_ms: u32,
}

/// Les durées, en millisecondes. Choisies pour qu'une liste de mots (« épi, il, lyre ») s'entende
/// comme des mots séparés sans traîner ; à ajuster à l'oreille.
pub const PAUSE_VIRGULE_MS: u32 = 230;
pub const PAUSE_POINT_VIRGULE_MS: u32 = 330;
pub const PAUSE_PHRASE_MS: u32 = 480;
pub const PAUSE_SUSPENSION_MS: u32 = 520;
pub const PAUSE_LIGNE_MS: u32 = 380;
pub const PAUSE_PARAGRAPHE_MS: u32 = 750;

/// Amplitude (échantillons f32 entre -1 et 1) sous laquelle on tient un échantillon pour du silence.
const SEUIL_SILENCE: f32 = 0.01;
/// Ce qu'on garde de silence autour de la parole rognée : un départ ou une fin trop secs claquent.
const MARGE_MS: u32 = 15;

/// Les abréviations après lesquelles un point ne finit PAS la phrase (« M. Dupont »).
const ABREVIATIONS: &[&str] = &["m", "mme", "mlle", "mr", "dr", "pr", "st", "ste", "vs", "n", "p", "cf", "env"];

fn est_fermant(c: char) -> bool {
    matches!(c, ')' | ']' | '»' | '"' | '”' | '\'' | '’')
}

/// Le dernier mot de `texte` (lettres seulement), en minuscules.
fn dernier_mot(texte: &str) -> String {
    let fin: Vec<char> = texte.chars().rev().skip_while(|c| !c.is_alphabetic()).take_while(|c| c.is_alphabetic()).collect();
    fin.into_iter().rev().collect::<String>().to_lowercase()
}

/// Le signe en `i` finit-il un morceau ? Un signe collé à ce qui suit (« 3.5 », « 1,5 », « 12:30 »,
/// « a.b ») n'en est pas un : il faut une espace, une fin de ligne, ou la fin du texte derrière lui.
fn est_une_coupe(signe: char, apres: &[char], avant: &str) -> bool {
    let mut suite = apres.iter().copied().skip_while(|c| est_fermant(*c));
    let prochain = suite.next();
    if prochain.is_some_and(|c| !c.is_whitespace()) {
        return false;
    }
    if signe == '.' {
        // « etc. et » : une minuscule derrière un point, c'est la même phrase ; « M. Dupont » aussi.
        // ⚠️ Mais un point suivi d'un SAUT DE LIGNE finit la ligne, quelle que soit la suivante
        // (« fin.⏎suite » : une puce ou un vers commence souvent par une minuscule).
        let saut_de_ligne = apres.iter().take_while(|c| c.is_whitespace()).any(|c| *c == '\n');
        let apres_espaces = apres.iter().copied().find(|c| !c.is_whitespace() && !est_fermant(*c));
        let minuscule = !saut_de_ligne && apres_espaces.is_some_and(char::is_lowercase);
        if minuscule || ABREVIATIONS.contains(&dernier_mot(avant).as_str()) {
            return false;
        }
    }
    true
}

fn pause_du_signe(signe: char) -> u32 {
    match signe {
        ',' => PAUSE_VIRGULE_MS,
        ';' | ':' => PAUSE_POINT_VIRGULE_MS,
        '…' => PAUSE_SUSPENSION_MS,
        _ => PAUSE_PHRASE_MS,
    }
}

/// Ajoute un morceau ; un morceau sans lettre ni chiffre (« — », « ? » seul) n'est pas dit : sa pause
/// s'ajoute au précédent s'il y en a un (la plus longue des deux).
fn pousser(sortie: &mut Vec<Segment>, texte: &str, pause_ms: u32) {
    let texte = texte.split_whitespace().collect::<Vec<_>>().join(" ");
    if texte.chars().any(char::is_alphanumeric) {
        sortie.push(Segment { texte, pause_ms });
    } else if let Some(dernier) = sortie.last_mut() {
        dernier.pause_ms = dernier.pause_ms.max(pause_ms);
    }
}

/// Un guillemet ou une parenthèse FERMANTE reste avec sa phrase : collé au signe (« oui.» ), ou après
/// une espace pour ceux qui ne s'ouvrent jamais (« oui. » ). ⚠️ Pas `"` ni `'` après une espace : à ce
/// rang-là, c'est une OUVERTURE (« il dit. "Bonjour" »). Rend l'index où reprendre.
fn rattacher_les_fermants(caracteres: &[char], mut fin: usize, courant: &mut String) -> usize {
    let mut j = fin;
    while j < caracteres.len() && caracteres[j] == ' ' {
        j += 1;
    }
    let apres_espace = j > fin && j < caracteres.len() && matches!(caracteres[j], '»' | '”' | ')' | ']');
    if apres_espace {
        fin = j;
    }
    while fin < caracteres.len() && est_fermant(caracteres[fin]) && (apres_espace || fin == j) {
        courant.push(caracteres[fin]);
        fin += 1;
    }
    fin
}

/// **COUPE UN TEXTE À SES PONCTUATIONS.** Le signe reste collé à son morceau ; le dernier morceau n'a
/// pas de pause. Un saut de ligne vaut une pause de ligne, une ligne vide une pause de paragraphe ; il
/// ne s'ajoute pas à la pause d'un signe qui le précède (« fin.⏎ » : une seule pause, la plus longue).
/// Un texte sans ponctuation donne UN seul morceau. PUR.
pub fn decouper(texte: &str) -> Vec<Segment> {
    let caracteres: Vec<char> = texte.chars().collect();
    let mut sortie: Vec<Segment> = Vec::new();
    let mut courant = String::new();
    let mut sauts = 0u32;
    let mut i = 0;
    while i < caracteres.len() {
        let c = caracteres[i];
        if c == '\n' {
            sauts += 1;
            if courant.chars().any(char::is_alphanumeric) {
                pousser(&mut sortie, &courant, PAUSE_LIGNE_MS);
                courant.clear();
            } else if sauts >= 2 {
                if let Some(dernier) = sortie.last_mut() {
                    dernier.pause_ms = dernier.pause_ms.max(PAUSE_PARAGRAPHE_MS);
                }
            }
            i += 1;
            continue;
        }
        sauts = 0;
        let avant_signe = courant.len();
        courant.push(c);
        if matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…') {
            // Une suite de signes (« ?! », « ... ») est UNE coupe : on les avale tous.
            let mut fin = i + 1;
            while fin < caracteres.len() && matches!(caracteres[fin], '.' | '!' | '?' | '…') && matches!(c, '.' | '!' | '?' | '…') {
                courant.push(caracteres[fin]);
                fin += 1;
            }
            let signe = if courant.ends_with("...") || courant.ends_with('…') { '…' } else { c };
            if est_une_coupe(signe, &caracteres[fin..], &courant[..avant_signe]) {
                fin = rattacher_les_fermants(&caracteres, fin, &mut courant);
                pousser(&mut sortie, &courant, pause_du_signe(signe));
                courant.clear();
            }
            i = fin;
            continue;
        }
        i += 1;
    }
    pousser(&mut sortie, &courant, 0);
    if let Some(dernier) = sortie.last_mut() {
        dernier.pause_ms = 0;
    }
    sortie
}

/// **ROGNE LES SILENCES du début et de la fin** d'un morceau synthétisé, en gardant `MARGE_MS` de
/// chaque côté. Un morceau entièrement silencieux est rendu tel quel. PUR.
pub fn rogner(echantillons: &[f32], hz: u32) -> &[f32] {
    let marge = (hz as usize * MARGE_MS as usize) / 1000;
    let Some(debut) = echantillons.iter().position(|e| e.abs() > SEUIL_SILENCE) else { return echantillons };
    let fin = echantillons.iter().rposition(|e| e.abs() > SEUIL_SILENCE).map_or(echantillons.len(), |f| f + 1);
    &echantillons[debut.saturating_sub(marge)..(fin + marge).min(echantillons.len())]
}

/// **RECOLLE** les morceaux (échantillons, pause en ms) en un seul son, avec le silence demandé
/// après chacun. PUR.
pub fn assembler(morceaux: &[(Vec<f32>, u32)], hz: u32) -> Vec<f32> {
    let mut sortie = Vec::with_capacity(morceaux.iter().map(|(e, p)| e.len() + (hz as usize * *p as usize) / 1000).sum());
    for (echantillons, pause_ms) in morceaux {
        sortie.extend_from_slice(echantillons);
        sortie.resize(sortie.len() + (hz as usize * *pause_ms as usize) / 1000, 0.0);
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(texte: &str, pause_ms: u32) -> Segment {
        Segment { texte: texte.to_string(), pause_ms }
    }

    /// ⭐ La liste d'exemples du bouton d'écoute : un morceau par mot, une virgule entre chaque.
    #[test]
    fn une_liste_de_mots_donne_un_morceau_par_mot() {
        assert_eq!(
            decouper("épi, il, lyre, midi"),
            [seg("épi,", 230), seg("il,", 230), seg("lyre,", 230), seg("midi", 0)]
        );
    }

    #[test]
    fn chaque_signe_a_sa_pause_et_reste_colle_a_son_morceau() {
        assert_eq!(decouper("Bonjour, monde. Ça va ? Oui ; non : peut-être !"), [
            seg("Bonjour,", PAUSE_VIRGULE_MS),
            seg("monde.", PAUSE_PHRASE_MS),
            seg("Ça va ?", PAUSE_PHRASE_MS),
            seg("Oui ;", PAUSE_POINT_VIRGULE_MS),
            seg("non :", PAUSE_POINT_VIRGULE_MS),
            seg("peut-être !", 0),
        ]);
    }

    /// ⭐ **UN SIGNE COLLÉ À CE QUI SUIT N'EST PAS UNE COUPE** : « 3.5 », « 1,5 », « 12:30 » se disent
    /// d'un trait — couper ici ferait lire « trois… cinq ».
    #[test]
    fn les_nombres_et_les_heures_ne_sont_pas_coupes() {
        assert_eq!(decouper("rendez-vous à 12:30 pour 3.5 ou 1,5 km"), [seg("rendez-vous à 12:30 pour 3.5 ou 1,5 km", 0)]);
        assert_eq!(decouper("voir a.b.c"), [seg("voir a.b.c", 0)]);
    }

    /// Un point derrière une abréviation ou devant une minuscule n'achève pas la phrase.
    #[test]
    fn les_abreviations_ne_finissent_pas_une_phrase() {
        assert_eq!(decouper("M. Dupont arrive. Il parle"), [seg("M. Dupont arrive.", PAUSE_PHRASE_MS), seg("Il parle", 0)]);
        assert_eq!(decouper("pain, lait, etc. et fruits"), [seg("pain,", 230), seg("lait,", 230), seg("etc. et fruits", 0)]);
    }

    #[test]
    fn une_suite_de_signes_est_une_seule_coupe() {
        assert_eq!(decouper("Vraiment ?! Oui..."), [seg("Vraiment ?!", PAUSE_PHRASE_MS), seg("Oui...", 0)]);
        assert_eq!(decouper("Attends... et voilà"), [seg("Attends...", PAUSE_SUSPENSION_MS), seg("et voilà", 0)]);
    }

    /// Un saut de ligne fait une pause de ligne ; une ligne vide, une pause de paragraphe ; et il ne
    /// s'ajoute pas à celle d'un point qui le précède.
    #[test]
    fn les_sauts_de_ligne_font_des_pauses() {
        assert_eq!(decouper("un\ndeux"), [seg("un", PAUSE_LIGNE_MS), seg("deux", 0)]);
        assert_eq!(decouper("un\n\ndeux"), [seg("un", PAUSE_PARAGRAPHE_MS), seg("deux", 0)]);
        assert_eq!(decouper("fin.\nsuite"), [seg("fin.", PAUSE_PHRASE_MS), seg("suite", 0)]);
        assert_eq!(decouper("fin.\n\nsuite"), [seg("fin.", PAUSE_PARAGRAPHE_MS), seg("suite", 0)]);
        assert_eq!(decouper("a\r\nb"), [seg("a", PAUSE_LIGNE_MS), seg("b", 0)], "le retour chariot de Windows");
    }

    #[test]
    fn un_texte_simple_ou_vide_donne_au_plus_un_morceau() {
        assert_eq!(decouper("Bonjour tout le monde"), [seg("Bonjour tout le monde", 0)]);
        assert_eq!(decouper("Bonjour."), [seg("Bonjour.", 0)], "pas de pause après la fin");
        assert_eq!(decouper(""), Vec::<Segment>::new());
        assert_eq!(decouper(" , . ? "), Vec::<Segment>::new(), "rien à dire");
    }

    /// Un guillemet fermant reste avec sa phrase.
    #[test]
    fn un_guillemet_ferme_la_phrase_avec_elle() {
        assert_eq!(decouper("Il dit « oui. » Puis part"), [seg("Il dit « oui.»", PAUSE_PHRASE_MS), seg("Puis part", 0)]);
    }

    #[test]
    fn rogner_garde_la_parole_et_une_marge() {
        let hz = 1000; // 1 échantillon = 1 ms : la marge de 15 ms = 15 échantillons.
        let mut son = vec![0.0; 100];
        son.extend(vec![0.5; 50]);
        son.extend(vec![0.0; 100]);
        assert_eq!(rogner(&son, hz).len(), 50 + 2 * 15);
        let silence = vec![0.0; 40];
        assert_eq!(rogner(&silence, hz).len(), 40, "un morceau muet est rendu tel quel");
    }

    #[test]
    fn assembler_place_les_silences_demandes() {
        let hz = 1000;
        let son = assembler(&[(vec![1.0; 10], 230), (vec![1.0; 10], 0)], hz);
        assert_eq!(son.len(), 10 + 230 + 10);
        assert!(son[10..240].iter().all(|e| *e == 0.0));
        assert_eq!(assembler(&[], hz), Vec::<f32>::new());
    }
}
