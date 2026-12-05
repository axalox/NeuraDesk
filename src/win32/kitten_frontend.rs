//! Le FRONTAL de Kitten TTS 2 : du texte aux identifiants que le modèle comprend.
//!
//! C'est le portage fidèle (et PUR : aucun accès à espeak, au disque, au réseau)
//! de ce que fait le paquet Python `kittenml` pour les langues autres que
//! l'anglais — `phonemizer` (découpe à la ponctuation, restitution des marques,
//! phonèmes « en contexte » entre guillemets et parenthèses), puis `EspeakG2P`
//! de misaki (liaisons `^`, parenthèses), puis `phonemize_v1` (repli des
//! symboles hors vocabulaire), enfin la coupe à 350 phonèmes de `front_end`.
//!
//! ⛔ Ne rien « améliorer » ici : le modèle a été ENTRAÎNÉ sur cette sortie
//! exacte. Les tests rejouent `tools/kitten/references.json` (produit par le
//! vrai code Python, voir `generer_references.py`) et exigent l'identité OCTET
//! POUR OCTET des phonèmes et des jetons.
//!
//! L'appel à espeak lui-même est fourni par l'appelant ([`Phonemiseur`]) : en
//! production, `kitten_espeak` ; dans les tests, les réponses enregistrées.

use std::collections::HashMap;

/// Au-delà, le texte est coupé aux fins de phrase (p90 des listes d'entraînement).
pub const PHONEMES_MAX: usize = 350;
/// Le jeton de fin d'énoncé, entre la dernière lettre et le blanc final.
const JETON_FIN: i64 = 10;
/// Les marques qui ne coupent pas l'énoncé : guillemets et parenthèses.
const MARQUES_EN_LIGNE: &str = "\"«»“”‘’„‹›()[]{}";
/// Les marques de `phonemizer` (hors `,` et `.`, traités à part : pas entre deux chiffres).
const MARQUES_SIMPLES: &str = ";:!?¡¿—…\"«»“”(){}[]";

/// L'appel à espeak : `espeak_TextToPhonemes` en boucle jusqu'à la fin du texte,
/// les morceaux joints par une espace, liaisons marquées par U+0361. Brut.
pub trait Phonemiseur {
    fn phonemes(&mut self, texte: &str) -> String;
}

// ─── LA DÉCOUPE À LA PONCTUATION (phonemizer.punctuation) ────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Partie {
    /// Un morceau de texte entre deux marques (son numéro).
    Morceau(usize),
    /// Une marque, avec les blancs qui l'entourent.
    Marque(String),
}

fn est_marque(c: &[char], i: usize) -> bool {
    if MARQUES_SIMPLES.contains(c[i]) {
        return true;
    }
    if c[i] != ',' && c[i] != '.' {
        return false;
    }
    // Un séparateur décimal (3,5 — 1.000) n'est PAS une marque.
    let avant_chiffre = i > 0 && c[i - 1].is_ascii_digit();
    let apres_chiffre = c.get(i + 1).is_some_and(char::is_ascii_digit);
    !(avant_chiffre && apres_chiffre)
}

/// Découpe `texte` en morceaux et marques, comme `Punctuation.preserve`.
fn decouper_marques(texte: &str) -> (Vec<String>, Vec<Partie>) {
    let c: Vec<char> = texte.chars().collect();
    let (mut morceaux, mut parties) = (Vec::new(), Vec::new());
    let (mut curseur, mut i) = (0, 0);
    while i < c.len() {
        if !(c[i].is_whitespace() || est_marque(&c, i)) {
            i += 1;
            continue;
        }
        // Une suite maximale de blancs et de marques ; elle compte si elle a une marque.
        let mut fin = i;
        let mut a_une_marque = false;
        while fin < c.len() && (c[fin].is_whitespace() || est_marque(&c, fin)) {
            a_une_marque |= !c[fin].is_whitespace();
            fin += 1;
        }
        if a_une_marque {
            if curseur < i {
                parties.push(Partie::Morceau(morceaux.len()));
                morceaux.push(c[curseur..i].iter().collect());
            }
            parties.push(Partie::Marque(c[i..fin].iter().collect()));
            curseur = fin;
        }
        i = fin;
    }
    if curseur < c.len() {
        parties.push(Partie::Morceau(morceaux.len()));
        morceaux.push(c[curseur..].iter().collect());
    }
    (morceaux, parties)
}

fn marque_en_ligne(marque: &str) -> bool {
    let utile: Vec<char> = marque.chars().filter(|c| !c.is_whitespace()).collect();
    !utile.is_empty() && utile.iter().all(|c| MARQUES_EN_LIGNE.contains(*c))
}

/// Les suites de morceaux séparés par des marques en ligne seulement : elles sont
/// aussi phonémisées d'un bloc, pour que les mots se prononcent en contexte.
fn groupes_en_ligne(parties: &[Partie]) -> Vec<Vec<usize>> {
    let (mut groupes, mut groupe): (Vec<Vec<usize>>, Vec<usize>) = (Vec::new(), Vec::new());
    for (n, partie) in parties.iter().enumerate() {
        let Partie::Morceau(k) = partie else { continue };
        let colle = n >= 2
            && groupe.last().is_some_and(|d| parties[n - 2] == Partie::Morceau(*d))
            && matches!(&parties[n - 1], Partie::Marque(m) if marque_en_ligne(m));
        if colle {
            groupe.push(*k);
        } else {
            if groupe.len() > 1 {
                groupes.push(std::mem::take(&mut groupe));
            }
            groupe = vec![*k];
        }
    }
    if groupe.len() > 1 {
        groupes.push(groupe);
    }
    groupes
}

fn mots(texte: &str) -> Vec<&str> {
    texte.split(' ').filter(|m| !m.is_empty()).collect()
}

/// Redécoupe un groupe phonémisé d'un bloc en un morceau par segment d'origine, si
/// le nombre de mots est le même qu'en phonémisant chaque segment seul.
fn decouper_le_groupe(seuls: &[String], groupe: &[usize], bloc: &str) -> Option<Vec<String>> {
    let comptes: Vec<usize> = groupe.iter().map(|&k| mots(&seuls[k]).len()).collect();
    if comptes.contains(&0) || mots(bloc).len() != comptes.iter().sum::<usize>() {
        return None;
    }
    let mut debuts = Vec::new();
    let mut cumul = 0;
    for n in &comptes[..comptes.len() - 1] {
        cumul += n;
        debuts.push(cumul);
    }
    let morceaux: Vec<&str> = bloc.split(' ').collect();
    let (mut coupes, mut vus) = (vec![0usize], 0usize);
    for (n, m) in morceaux.iter().enumerate() {
        if !m.is_empty() {
            if debuts.contains(&vus) {
                coupes.push(n);
            }
            vus += 1;
        }
    }
    coupes.push(morceaux.len());
    Some(coupes.windows(2).map(|f| morceaux[f[0]..f[1]].join(" ")).collect())
}

/// Recolle morceaux phonémisés et marques, comme `Punctuation.restore`.
fn restaurer(seuls: &[String], parties: &[Partie], contexte: &[(Vec<usize>, String)]) -> String {
    let place = |k: usize| parties.iter().position(|p| *p == Partie::Morceau(k));
    let mut en_contexte: HashMap<usize, String> = HashMap::new();
    for (groupe, bloc) in contexte {
        let places: Vec<Option<usize>> = groupe.iter().map(|&k| place(k)).collect();
        let colles = places.windows(2).all(|f| match (f[0], f[1]) {
            (Some(a), Some(b)) => b == a + 2 && matches!(&parties[a + 1], Partie::Marque(m) if marque_en_ligne(m)),
            _ => false,
        });
        if places.contains(&None) || !colles {
            continue;
        }
        if let Some(coupes) = decouper_le_groupe(seuls, groupe, bloc) {
            en_contexte.extend(groupe.iter().copied().zip(coupes));
        }
    }
    let (mut sortie, mut marque): (String, Option<&str>) = (String::new(), None);
    for partie in parties {
        match partie {
            Partie::Marque(m) => {
                if sortie.ends_with(' ') {
                    sortie.pop();
                }
                sortie.push_str(m);
                marque = Some(m);
            }
            Partie::Morceau(k) => {
                let morceau = en_contexte.get(k).unwrap_or(&seuls[*k]);
                if !morceau.is_empty() {
                    sortie.push_str(morceau);
                    marque = None;
                }
            }
        }
    }
    if marque.is_some_and(|m| !m.ends_with(' ')) {
        sortie.push(' ');
    }
    sortie
}

// ─── LA SORTIE D'ESPEAK, APRÈS COUP (phonemizer.backend.espeak) ──────────────

/// Retire les drapeaux de changement de langue `(en)` : l'expression `\(.+?\)`.
fn sans_drapeaux(ligne: &str) -> String {
    let c: Vec<char> = ligne.chars().collect();
    let mut sortie = String::new();
    let mut i = 0;
    while i < c.len() {
        let fermeture = (c[i] == '(').then(|| (i + 2..c.len()).take_while(|&j| c[j - 1] != '\n').find(|&j| c[j] == ')')).flatten();
        match fermeture {
            Some(j) => i = j + 1,
            None => {
                sortie.push(c[i]);
                i += 1;
            }
        }
    }
    sortie
}

/// `_postprocess_line` : une ligne d'espeak devient « mots séparés par une
/// espace, liaisons en `^`, une espace à la fin ».
fn apres_espeak(brut: &str) -> String {
    let mut ligne = brut.trim().replace('\n', " ").replace("  ", " ");
    if ligne.contains("__") {
        while ligne.contains("__") {
            ligne = ligne.replace("__", "_");
        }
    }
    let ligne = sans_drapeaux(&ligne.replace("_ ", " "));
    if ligne.is_empty() {
        return String::new();
    }
    let mots: Vec<String> = ligne.split(' ').map(|m| m.trim().replace('\u{361}', "^")).collect();
    format!("{} ", mots.join(" "))
}

/// `phonemizer.phonemize([texte], preserve_punctuation, with_stress, tie='^',
/// language_switch='remove-flags')[0]`.
fn phonemiser_la_ligne(esp: &mut dyn Phonemiseur, texte: &str) -> String {
    let (morceaux, parties) = decouper_marques(texte);
    let groupes = groupes_en_ligne(&parties);
    let blocs: Vec<String> = groupes
        .iter()
        .map(|g| g.iter().map(|&k| morceaux[k].as_str()).collect::<Vec<_>>().join(" "))
        .collect();
    let seuls: Vec<String> = morceaux.iter().map(|m| apres_espeak(&esp.phonemes(m))).collect();
    let contexte: Vec<(Vec<usize>, String)> =
        groupes.into_iter().zip(blocs).map(|(g, b)| (g, apres_espeak(&esp.phonemes(&b)))).collect();
    restaurer(&seuls, &parties, &contexte)
}

// ─── DE LA LIGNE AUX SYMBOLES DU MODÈLE (misaki EspeakG2P + phonemize_v1) ────

const LIAISONS: [(&str, &str); 11] = [
    ("a^ɪ", "I"),
    ("a^ʊ", "W"),
    ("d^z", "ʣ"),
    ("d^ʒ", "ʤ"),
    ("e^ɪ", "A"),
    ("o^ʊ", "O"),
    ("s^s", "S"),
    ("t^s", "ʦ"),
    ("t^ʃ", "ʧ"),
    ("ɔ^ɪ", "Y"),
    ("ə^ʊ", "Q"),
];

/// Les symboles qu'espeak émet et que le vocabulaire n'a pas, repliés sur le plus proche.
const REPLIS: [(&str, &str); 18] = [
    ("\u{32a}", ""),
    ("\u{329}", ""),
    ("\u{30d}", ""),
    ("\u{32f}", ""),
    ("\u{26d}", "l"),
    ("\u{26b}", "l"),
    ("\u{275}", "\u{f8}"),
    ("\u{3b5}", "\u{25b}"),
    ("\u{5}", ""),
    ("\u{6}", ""),
    ("\u{7}", ""),
    ("\u{8}", ""),
    ("{", ""),
    ("}", ""),
    ("[", ""),
    ("]", ""),
    ("\u{bf}", ""),
    ("\u{a1}", ""),
];

/// Le texte d'une langue autre que l'anglais, en symboles du vocabulaire (non filtrés).
fn symboles(esp: &mut dyn Phonemiseur, texte: &str) -> String {
    // « » deviennent des guillemets courbes, ( ) deviennent « » : espeak ne
    // lit pas les parenthèses, il lit les guillemets.
    let entree = texte.replace('«', "“").replace('»', "”").replace('(', "«").replace(')', "»");
    let mut ps = phonemiser_la_ligne(esp, &entree).trim().to_string();
    for (ancien, nouveau) in LIAISONS {
        ps = ps.replace(ancien, nouveau);
    }
    ps = ps.replace('^', "").replace('-', "").replace('«', "(").replace('»', ")");
    let mut ps = ps.trim().to_string();
    for (ancien, nouveau) in REPLIS {
        ps = ps.replace(ancien, nouveau);
    }
    ps.replace('\u{202f}', " ")
}

/// `FOLD` de `phonemize_v1` : les symboles qu'un phonétiseur émet et que le vocabulaire n'a pas.
pub(super) fn replier_les_symboles(ps: &str) -> String {
    let mut ps = ps.to_string();
    for (ancien, nouveau) in REPLIS {
        ps = ps.replace(ancien, nouveau);
    }
    ps.replace(char::from_u32(0x202f).unwrap_or(' '), " ")
}

/// Le vocabulaire du modèle : symbole → identifiant.
#[derive(Debug, Clone)]
pub struct Vocabulaire(HashMap<char, i64>);

impl Vocabulaire {
    /// Lit `vocab.json` (`{"a": 12, …}`). Une clé de plus d'un caractère ne
    /// correspondrait jamais à un phonème : elle est ignorée, comme en Python.
    pub fn depuis_json(json: &str) -> Result<Vocabulaire, String> {
        let objet: HashMap<String, i64> = serde_json::from_str(json).map_err(|e| format!("vocab.json illisible : {e}"))?;
        let table: HashMap<char, i64> = objet
            .into_iter()
            .filter_map(|(cle, id)| {
                let mut c = cle.chars();
                c.next().filter(|_| c.next().is_none()).map(|ch| (ch, id))
            })
            .collect();
        if table.len() < 50 || !table.contains_key(&',') {
            return Err("vocab.json : vocabulaire inattendu".into());
        }
        Ok(Vocabulaire(table))
    }

    pub(super) fn filtrer(&self, ps: &str) -> String {
        ps.chars().filter(|c| self.0.contains_key(c)).collect()
    }

    /// Les identifiants d'un morceau de phonèmes : `[0, …, 10, 0]`. Les
    /// parenthèses hors vocabulaire valent une virgule ; le reste est ignoré.
    pub fn jetons(&self, phonemes: &str) -> Vec<i64> {
        let mut ids = vec![0];
        for c in phonemes.chars() {
            match self.0.get(&c) {
                Some(id) => ids.push(*id),
                None if c == '(' || c == ')' => ids.extend(self.0.get(&',')),
                None => {}
            }
        }
        ids.extend([JETON_FIN, 0]);
        ids
    }
}

fn phonemes_de(esp: &mut dyn Phonemiseur, vocab: &Vocabulaire, texte: &str) -> String {
    vocab.filtrer(&symboles(esp, texte))
}

// ─── LA COUPE À 350 PHONÈMES (kittentts2_tiny.frontend) ──────────────────────

/// Coupe `texte` aux fins de phrase : `(?<=[.!?…।])\s+|(?<=[。！？])`.
pub(super) fn phrases(texte: &str) -> Vec<String> {
    let c: Vec<char> = texte.chars().collect();
    let (mut sortie, mut debut, mut i) = (Vec::new(), 0, 1);
    while i <= c.len() {
        let avant = c[i - 1];
        if i < c.len() && ".!?…।".contains(avant) && c[i].is_whitespace() {
            let mut fin = i;
            while fin < c.len() && c[fin].is_whitespace() {
                fin += 1;
            }
            sortie.push(c[debut..i].iter().collect());
            debut = fin;
            i = fin.max(i + 1);
        } else if i < c.len() && "。！？".contains(avant) {
            sortie.push(c[debut..i].iter().collect());
            debut = i;
            i += 1;
        } else {
            i += 1;
        }
    }
    sortie.push(c[debut..].iter().collect());
    sortie
}

/// `_wrap` : coupe une chaîne trop longue aux espaces.
pub(super) fn couper_aux_espaces(ps: &str) -> Vec<String> {
    let mut reste: Vec<char> = ps.chars().collect();
    let mut sortie = Vec::new();
    while reste.len() > PHONEMES_MAX {
        let coupe = reste[..PHONEMES_MAX].iter().rposition(|&c| c == ' ').filter(|&p| p > 0).unwrap_or(PHONEMES_MAX);
        sortie.push(reste[..coupe].iter().collect());
        reste = reste[coupe..].iter().collect::<String>().trim().chars().collect();
    }
    if !reste.is_empty() {
        sortie.push(reste.into_iter().collect());
    }
    sortie
}

/// **Le point d'entrée** : le texte d'une langue autre que l'anglais, en morceaux
/// de phonèmes d'au plus [`PHONEMES_MAX`] (aucun morceau si rien ne se prononce).
pub fn morceaux_de_phonemes(esp: &mut dyn Phonemiseur, vocab: &Vocabulaire, texte: &str) -> Vec<String> {
    let entier = phonemes_de(esp, vocab, texte);
    if entier.chars().count() <= PHONEMES_MAX {
        return if entier.is_empty() { Vec::new() } else { vec![entier] };
    }
    let (mut morceaux, mut courant) = (Vec::<String>::new(), String::new());
    for phrase in phrases(texte).iter().filter(|p| !p.trim().is_empty()) {
        for ps in couper_aux_espaces(&phonemes_de(esp, vocab, phrase)) {
            if !courant.is_empty() && courant.chars().count() + 1 + ps.chars().count() > PHONEMES_MAX {
                morceaux.push(std::mem::replace(&mut courant, ps));
            } else {
                courant = format!("{courant} {ps}").trim().to_string();
            }
        }
    }
    if !courant.is_empty() {
        morceaux.push(courant);
    }
    morceaux
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const REFERENCES: &str = include_str!("../../tools/kitten/references.json");

    /// Les réponses d'espeak enregistrées pendant l'exécution du vrai code Python.
    struct Rejeu(HashMap<String, String>);

    impl Phonemiseur for Rejeu {
        fn phonemes(&mut self, texte: &str) -> String {
            self.0.get(texte).cloned().unwrap_or_else(|| panic!("appel à espeak non enregistré : {texte:?}"))
        }
    }

    fn references() -> Value {
        serde_json::from_str(REFERENCES).expect("references.json")
    }

    fn vocabulaire(r: &Value) -> Vocabulaire {
        Vocabulaire::depuis_json(&r["vocab"].to_string()).expect("vocabulaire")
    }

    #[test]
    fn les_phonemes_et_les_jetons_sont_ceux_du_code_python_octet_pour_octet() {
        let r = references();
        let vocab = vocabulaire(&r);
        let mut total = 0;
        for (langue, bloc) in r["langues"].as_object().unwrap() {
            for cas in bloc["cas"].as_array().unwrap() {
                let appels = cas["appels_espeak"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| (a["texte"].as_str().unwrap().to_string(), a["sortie"].as_str().unwrap().to_string()))
                    .collect();
                let texte = cas["texte"].as_str().unwrap();
                let obtenus = morceaux_de_phonemes(&mut Rejeu(appels), &vocab, texte);
                let attendus: Vec<&str> = cas["phonemes"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
                assert_eq!(obtenus, attendus, "phonèmes différents ({langue}) pour {texte:?}");
                let jetons: Vec<Vec<i64>> = obtenus.iter().map(|p| vocab.jetons(p)).collect();
                let attendus: Vec<Vec<i64>> = cas["jetons"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|j| j.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect())
                    .collect();
                assert_eq!(jetons, attendus, "jetons différents ({langue}) pour {texte:?}");
                total += 1;
            }
        }
        assert_eq!(total, 38, "nombre de cas rejoués");
    }

    #[test]
    fn les_decimaux_ne_sont_pas_des_marques_mais_les_virgules_oui() {
        let (morceaux, parties) = decouper_marques("Le prix est de 3,5 euros, soit 1.000 fois.");
        assert_eq!(morceaux, ["Le prix est de 3,5 euros", "soit 1.000 fois"]);
        assert_eq!(parties.len(), 4);
    }

    #[test]
    fn la_marque_garde_ses_blancs_et_ses_voisines() {
        let (morceaux, parties) = decouper_marques("Ça va ?! Oui... très bien !");
        assert_eq!(morceaux, ["Ça va", "Oui", "très bien"]);
        assert_eq!(
            parties,
            [
                Partie::Morceau(0),
                Partie::Marque(" ?! ".into()),
                Partie::Morceau(1),
                Partie::Marque("... ".into()),
                Partie::Morceau(2),
                Partie::Marque(" !".into()),
            ]
        );
    }

    #[test]
    fn les_guillemets_et_parentheses_forment_un_groupe_pas_les_virgules() {
        let (_, parties) = decouper_marques("« Bonjour » dit-il (vraiment) !");
        assert_eq!(groupes_en_ligne(&parties), vec![vec![0, 1, 2]]);
        let (_, parties) = decouper_marques("Un, deux, trois.");
        assert!(groupes_en_ligne(&parties).is_empty());
    }

    #[test]
    fn un_drapeau_de_langue_disparait() {
        assert_eq!(apres_espeak("bɔ̃ʒˈuʁ (en)haʊ ˈɑːɹ"), "bɔ̃ʒˈuʁ haʊ ˈɑːɹ ");
        assert_eq!(apres_espeak("a\u{361}b  c"), "a^b c ");
        assert_eq!(apres_espeak(""), "");
    }

    #[test]
    fn les_phrases_se_coupent_apres_le_point_et_le_danda() {
        assert_eq!(phrases("Un. Deux ! Trois"), ["Un.", "Deux !", "Trois"]);
        assert_eq!(phrases("नमस्ते। आप"), ["नमस्ते।", "आप"]);
        assert_eq!(phrases("你好。再见"), ["你好。", "再见"]);
        assert_eq!(phrases("sans fin"), ["sans fin"]);
    }

    #[test]
    fn une_longue_chaine_se_coupe_aux_espaces_sans_depasser() {
        let mot = "abcdefghi ";
        let longue = mot.repeat(60);
        let morceaux = couper_aux_espaces(longue.trim());
        assert!(morceaux.len() >= 2);
        assert!(morceaux.iter().all(|m| m.chars().count() <= PHONEMES_MAX && !m.starts_with(' ')));
        assert_eq!(morceaux.join(" "), longue.trim());
    }

    #[test]
    fn un_texte_trop_long_est_coupe_en_morceaux_de_350_au_plus() {
        let r = references();
        let vocab = vocabulaire(&r);
        struct Repete;
        impl Phonemiseur for Repete {
            fn phonemes(&mut self, texte: &str) -> String {
                texte.split(' ').map(|_| "ˈabcdef").collect::<Vec<_>>().join(" ")
            }
        }
        let phrase = "un deux trois quatre cinq six sept huit.";
        let texte = vec![phrase; 30].join(" ");
        let morceaux = morceaux_de_phonemes(&mut Repete, &vocab, &texte);
        assert!(morceaux.len() >= 2, "{} morceau(x)", morceaux.len());
        assert!(morceaux.iter().all(|m| m.chars().count() <= PHONEMES_MAX));
    }

    #[test]
    fn les_jetons_encadrent_le_texte_et_les_parentheses_valent_une_virgule() {
        let vocab = vocabulaire(&references());
        let j = vocab.jetons("a(b)");
        assert_eq!((j[0], j[j.len() - 2], j[j.len() - 1]), (0, JETON_FIN, 0));
        assert_eq!(j.len(), 1 + 4 + 2);
        assert_eq!(vocab.jetons("")[..], [0, JETON_FIN, 0]);
    }

    #[test]
    fn un_vocabulaire_absurde_est_refuse() {
        assert!(Vocabulaire::depuis_json("{}").is_err());
        assert!(Vocabulaire::depuis_json("pas du json").is_err());
    }
}
