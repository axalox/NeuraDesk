//! **LES SYMBOLES PHONÉTIQUES, EN DEUX LANGUES.** La fenêtre qui les montre est
//! `win32::cef_phonetique` — une page CEF de la famille des kaomojis : un clic
//! FRAPPE le symbole dans la dernière fenêtre étrangère (voir
//! `win32::cible_de_frappe`), un clic droit le COPIE.
//!
//! DEMANDE EXPLICITE (2026-10-11) : « une applet qui ouvre une fenêtre pour les
//! symboles de phonétique en deux onglets, un pour le français inspiré de […] Le
//! Robert, et un pour l'anglais inspiré de […] Cambridge ; il faut que les symboles
//! soient cliquables pour les insérer facilement dans un autre programme ».
//!
//! ⭐ **LES DEUX TABLES SONT RELEVÉES, PAS RECONSTITUÉES** (2026-10-11) — ⚠️ pour les SYMBOLES et leur
//! ordre ; les MOTS D'EXEMPLE ont été complétés à la main le 2026-12-05 (au moins quatre par symbole,
//! à la demande de l'utilisateur : le bouton d'écoute les lit tous), donc au-delà du premier ou des
//! deux que donne la source, ils ne sont PAS ceux du Robert ou de Cambridge :
//!   - français : `grandrobert.lerobert.com/AideGR/Pages/TableAPI.html` — l'ordre et
//!     les exemples de la page, plus `ʀ` que sa remarque 4 donne pour `[x]` ;
//!   - anglais : `dictionary.cambridge.org/help/phonetics.html` — l'ordre de la page,
//!     avec ses marques UK / US, et la marque de longueur `ː` en plus.
//!
//! ⚠️ **LES DEUX DICTIONNAIRES ÉCRIVENT `g` ET `r` EN ASCII**, pas `ɡ` (U+0261) ni
//! `ʁ` : c'est leur notation, et c'est elle qu'on reproduit. Le Robert écrit même le
//! r français en CAPITALE (`[R]`).
//!
//! ⚠️ **SIX SYMBOLES PORTENT UN DIACRITIQUE COMBINANT** (`ɛ̃`, `ɑ̃`, `ɔ̃`, `œ̃` en
//! français, `t̬` et `ɒ̃` en anglais) : la chaîne fait deux points de code, et elle
//! part EN UNE FOIS — `caracteres::frapper` prend une chaîne entière.

/// **UN SYMBOLE** : ce qui est inséré, l'exemple qui le fait entendre, et une note
/// courte (« UK », « US », « e fermé ») — vide s'il n'y en a pas.
pub struct Symbole {
    pub symbole: &'static str,
    pub exemple: &'static str,
    pub note: &'static str,
}

/// Un groupe de la fenêtre : son nom affiché, et ses symboles dans l'ordre de la page.
pub struct Groupe {
    pub nom: &'static str,
    pub symboles: &'static [Symbole],
}

/// Un onglet : sa langue, et ses groupes.
pub struct Langue {
    pub nom: &'static str,
    /// Le code ISO 639-1 : il choisit la VOIX du bouton d'écoute, jamais la détection — qui se
    /// tromperait sur un mot seul (« ship », « épi »).
    pub code: &'static str,
    /// Ce que dit la note de bas d'onglet — d'où vient la table.
    pub source: &'static str,
    pub groupes: &'static [Groupe],
}

const fn s(symbole: &'static str, exemple: &'static str, note: &'static str) -> Symbole {
    Symbole { symbole, exemple, note }
}

/// **LES DEUX ONGLETS, DANS L'ORDRE DE LA FENÊTRE.** L'ordre EST celui que la page
/// relit au clic (voir `cef_phonetique::symbole_par_index`).
pub const LANGUES: &[Langue] = &[
    Langue {
        nom: "Français",
        code: "fr",
        source: "D'après la table de l'alphabet phonétique du Grand Robert · sons : Wikimedia Commons (CC BY-SA)",
        groupes: &[
            Groupe {
                nom: "Voyelles orales",
                symboles: &[
                    s("i", "épi, il, lyre, midi", ""),
                    s("e", "aller, blé, chez, nez", "e fermé"),
                    s("ɛ", "merci, lait, fête, belle", "e ouvert"),
                    s("a", "ami, patte, salle, là", "a antérieur"),
                    s("ɑ", "pâte, pas, âme, gâteau", "a postérieur"),
                    s("ɔ", "fort, donner, sol, porte", "o ouvert"),
                    s("o", "mot, dôme, eau, beau", "o fermé"),
                    s("u", "genou, roue, loup, rouge", ""),
                    s("y", "rue, vêtu, mur, lune", ""),
                    s("ø", "peu, deux, feu, queue", ""),
                    s("œ", "peur, meuble, fleur, sœur", ""),
                    s("ə", "premier, le, de, ce", "e caduc"),
                ],
            },
            Groupe {
                nom: "Voyelles nasales",
                symboles: &[
                    s("ɛ̃", "bain, brin, plein, vin", ""),
                    s("ɑ̃", "sans, vent, dans, enfant", ""),
                    s("ɔ̃", "bonté, ton, ombre, mon", ""),
                    s("œ̃", "lundi, brun, parfum, un", ""),
                ],
            },
            Groupe {
                nom: "Semi-consonnes",
                symboles: &[
                    s("j", "paille, yeux, pied, panier", ""),
                    s("w", "oui, fouet, joua, joie", ""),
                    s("ɥ", "huile, lui, nuit, cuir", ""),
                ],
            },
            Groupe {
                nom: "Consonnes",
                symboles: &[
                    s("p", "père, soupe, pomme, lapin", ""),
                    s("t", "terre, vite, tapis, botte", ""),
                    s("k", "cou, qui, sac, képi", ""),
                    s("b", "bon, robe, balle, abri", ""),
                    s("d", "dans, aide, doux, madame", ""),
                    s("g", "gare, bague, gui, gomme", ""),
                    s("f", "feu, neuf, photo, fille", ""),
                    s("s", "sale, celui, ça, tasse", ""),
                    s("ʃ", "chat, tache, schéma, chose", ""),
                    s("v", "vous, rêve, vache, avion", ""),
                    s("z", "zéro, maison, rose, zoo", ""),
                    s("ʒ", "gilet, je, geôle, jambe", ""),
                    s("l", "lent, sol, lire, ballon", ""),
                    s("R", "rue, venir, rond, car", ""),
                    s("m", "mot, flamme, mer, pomme", ""),
                    s("n", "nous, tonne, animal, nid", ""),
                    s("ɲ", "agneau, vigne, montagne, peigne", ""),
                    s("ŋ", "camping, parking, shopping, meeting", "mots anglais"),
                    s("x", "jota, khamsin, jamón, mejor", "mots espagnols, arabes"),
                    s("h", "hop !, hé !, ha !, holà !", "exclamatif"),
                ],
            },
            Groupe {
                nom: "Signes",
                symboles: &[
                    s("'", "le héros, les onze, le haricot, la haine", "ni liaison ni élision"),
                    s("ʀ", "remplace parfois [x]", ""),
                ],
            },
        ],
    },
    Langue {
        nom: "Anglais",
        code: "en",
        source: "D'après la table des symboles phonétiques du Cambridge Dictionary · sons : Wikimedia Commons (CC BY-SA)",
        groupes: &[
            Groupe {
                nom: "Voyelles",
                symboles: &[
                    s("iː", "sheep, see, team, green", ""),
                    s("ɪ", "ship, sit, big, gym", ""),
                    s("ɑː", "father, car, start, calm", ""),
                    s("æ", "hat, cat, map, apple", ""),
                    s("ʌ", "cup, bus, love, much", ""),
                    s("ɔː", "horse, door, ball, thought", ""),
                    s("ɒ", "sock, hot, dog, want", "UK"),
                    s("uː", "blue, food, moon, true", ""),
                    s("ʊ", "foot, book, good, woman", ""),
                    s("e", "head, bed, red, said", ""),
                    s("ɜː", "bird, girl, nurse, turn", "UK"),
                    s("ɝː", "bird, girl, nurse, turn", "US"),
                    s("ə", "above, about, banana, sofa", ""),
                    s("ɚ", "mother, teacher, sugar, doctor", "US"),
                ],
            },
            Groupe {
                nom: "Diphtongues",
                symboles: &[
                    s("eɪ", "day, rain, make, eight", ""),
                    s("aɪ", "eye, my, time, night", ""),
                    s("ɔɪ", "boy, toy, coin, voice", ""),
                    s("əʊ", "nose, go, home, boat", "UK"),
                    s("oʊ", "nose, go, home, boat", "US"),
                    s("aʊ", "mouth, now, house, brown", ""),
                    s("ɪə", "ear, here, beer, idea", "UK"),
                    s("eə", "hair, there, care, square", "UK"),
                    s("ʊə", "pure, tour, cure, jury", "UK"),
                    s("aɪə", "fire, tired, higher, wire", "UK"),
                    s("aʊə", "hour, flower, power, tower", "UK"),
                ],
            },
            Groupe {
                nom: "Consonnes",
                symboles: &[
                    s("p", "pen, pot, happy, stop", ""),
                    s("b", "book, baby, job, rubber", ""),
                    s("t", "town, tea, stop, cat", ""),
                    s("t̬", "cutting, water, city, better", "US"),
                    s("d", "day, dog, ladder, bad", ""),
                    s("k", "cat, kind, back, school", ""),
                    s("g", "give, go, bag, begin", ""),
                    s("f", "fish, phone, laugh, coffee", ""),
                    s("v", "very, voice, have, never", ""),
                    s("θ", "think, three, bath, tooth", ""),
                    s("ð", "this, that, mother, with", ""),
                    s("s", "say, city, bus, miss", ""),
                    s("z", "zoo, size, rose, buzz", ""),
                    s("ʃ", "she, shoe, nation, wish", ""),
                    s("ʒ", "vision, measure, usual, garage", ""),
                    s("tʃ", "cheese, church, match, chair", ""),
                    s("dʒ", "jump, judge, giant, orange", ""),
                    s("m", "moon, man, summer, home", ""),
                    s("n", "name, night, dinner, sun", ""),
                    s("ŋ", "sing, long, finger, thank", ""),
                    s("l", "look, love, hello, ball", ""),
                    s("r", "run, red, sorry, write", ""),
                    s("w", "we, water, one, queen", ""),
                    s("j", "yes, you, use, year", ""),
                    s("h", "hand, hot, who, behind", ""),
                ],
            },
            Groupe {
                nom: "Autres sons",
                symboles: &[
                    s("i", "happy, city, money, baby", "inaccentué"),
                    s("u", "situation, actual, influence, annual", "inaccentué"),
                    s("ɒ̃", "croissant, en route, restaurant, bon voyage", "emprunt"),
                    s("x", "loch, Bach, chutzpah, Hanukkah", "emprunt"),
                    s("əl", "label, bottle, little, apple", ""),
                    s("əm", "criticism, rhythm, bottom, prism", ""),
                    s("ən", "sudden, button, kitten, listen", ""),
                    s("ər", "dictionary, ordinary, category, secretary", "UK"),
                    s("ʳ", "four apples, far away, more or less, after all", "UK, r de liaison"),
                ],
            },
            Groupe {
                nom: "Accent et syllabes",
                symboles: &[
                    s("ˈ", "surprise, about, begin, again", "accent principal"),
                    s("ˌ", "retell, rewrite, rebuild, replay", "accent secondaire"),
                    s(".", "sys.tem, pro.gram, com.pu.ter, mu.sic", "coupe syllabique"),
                    s("·", "sys·tem, pro·gram, com·pu·ter, mu·sic", "coupe, US"),
                    s("ː", "sheep, blue, horse, father", "voyelle longue"),
                ],
            },
        ],
    },
];

/// **CE QUE LE BOUTON D'ÉCOUTE (le haut-parleur) FAIT DIRE** : TOUS les mots d'exemple de la case, pas le
/// son nu. Le SON SEUL a son propre bouton (▶) : voir `phonetique_sons` — une consonne entre deux `a`, une
/// voyelle seule, par un texte ordinaire qui produit ce son (les modèles ne lisent pas les phonèmes), comme Wikipédia (2026-12-18).
///
/// ⚠️ Une synthèse Piper à qui l'on donne la LETTRE ou le symbole ne prononce pas proprement un phonème isolé
/// (« p » donnerait « pé ») : d'où les mots d'exemple, qui contiennent le son et se comprennent. Le son seul
/// ne passe pas par le texte : il donne des PHONÈMES. Les mots restent séparés par une virgule : la synthèse y fait une
/// courte pause, donc « épi, il, lyre » s'entend comme trois mots. `None` quand l'exemple n'est pas
/// fait de mots à dire (« remplace parfois [x] » pour `ʀ`). Les coupes `.` et `·` de « sys.tem » sont
/// ôtées, le « ! » de « hop ! » aussi. PUR.
pub fn texte_a_lire(e: &Symbole) -> Option<String> {
    if e.exemple.contains(['[', ']']) {
        return None;
    }
    let mots: Vec<String> = e
        .exemple
        .split(',')
        .map(|m| m.chars().filter(|c| !matches!(c, '.' | '·' | '!')).collect::<String>())
        .map(|m| m.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|m| m.chars().any(char::is_alphabetic))
        .collect();
    (!mots.is_empty()).then(|| mots.join(", "))
}

/// Tous les symboles, dans l'ordre de la fenêtre : onglets, puis groupes — c'est
/// l'INDEX GLOBAL que la page émet au clic.
pub fn entrees() -> impl Iterator<Item = &'static Symbole> {
    LANGUES.iter().flat_map(|l| l.groupes.iter()).flat_map(|g| g.symboles.iter())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les comptes des deux pages, figés : un symbole perdu en recopiant ne se
    /// verrait qu'à l'usage.
    #[test]
    fn les_deux_tables_ont_les_comptes_de_leur_source() {
        let compte = |l: &Langue| l.groupes.iter().map(|g| g.symboles.len()).sum::<usize>();
        // Le Robert : 16 voyelles, 3 semi-consonnes, 20 consonnes, `'` — plus `ʀ`.
        assert_eq!(compte(&LANGUES[0]), 41);
        // Cambridge : 25 voyelles et diphtongues, 25 consonnes, 9 autres sons,
        // 4 marques d'accent et de syllabe — plus `ː`.
        assert_eq!(compte(&LANGUES[1]), 64);
    }

    /// ⛔ Une case vide, ou un symbole en `[…]` ou `/…/` : le clic insérerait les
    /// délimiteurs avec, ce que personne ne veut au milieu d'une transcription.
    #[test]
    fn aucun_symbole_vide_ni_delimite() {
        for e in entrees() {
            assert!(!e.symbole.trim().is_empty(), "symbole vide ({})", e.exemple);
            assert!(!e.exemple.trim().is_empty(), "exemple vide pour {:?}", e.symbole);
            assert!(!e.symbole.contains(['[', ']', '/']), "délimiteur dans {:?}", e.symbole);
        }
    }

    /// Les diacritiques COMBINANTS sont bien là — une saisie qui les aurait perdus
    /// donnerait un `ɑ` à la place du `ɑ̃` de « sans », sans que l'œil le voie dans
    /// le source.
    #[test]
    fn les_nasales_portent_leur_tilde_combinant() {
        let combinants: Vec<&str> =
            entrees().map(|e| e.symbole).filter(|s| s.chars().any(|c| ('\u{300}'..='\u{36F}').contains(&c))).collect();
        assert_eq!(combinants, ["ɛ̃", "ɑ̃", "ɔ̃", "œ̃", "t̬", "ɒ̃"]);
    }

    /// Dans un groupe, un symbole n'apparaît qu'une fois — sauf les marques UK/US,
    /// qui distinguent deux cases au même symbole d'exemple, jamais au même symbole.
    #[test]
    fn pas_de_doublon_dans_un_groupe() {
        for l in LANGUES {
            for g in l.groupes {
                let vus: std::collections::BTreeSet<&str> = g.symboles.iter().map(|e| e.symbole).collect();
                assert_eq!(vus.len(), g.symboles.len(), "doublon dans « {} » ({})", g.nom, l.nom);
            }
        }
    }

    #[test]
    fn chaque_onglet_a_son_code_de_langue() {
        assert_eq!(LANGUES.iter().map(|l| l.code).collect::<Vec<_>>(), ["fr", "en"]);
    }

    /// Le bouton lit TOUS les mots d'exemple, nettoyés et séparés par une virgule ; `ʀ` n'a rien à dire.
    #[test]
    fn le_texte_a_lire_est_tous_les_mots_propres() {
        let de = |symbole: &str| entrees().find(|e| e.symbole == symbole).and_then(texte_a_lire);
        assert_eq!(de("i").as_deref(), Some("épi, il, lyre, midi"));
        assert_eq!(de("s").as_deref(), Some("sale, celui, ça, tasse"));
        assert_eq!(de("'").as_deref(), Some("le héros, les onze, le haricot, la haine"), "deux mots d'un même exemple");
        assert_eq!(de("h").as_deref(), Some("hop, hé, ha, holà"), "le « ! » est ôté");
        assert_eq!(de(".").as_deref(), Some("system, program, computer, music"), "les coupes sont ôtées");
        assert_eq!(de("·").as_deref(), Some("system, program, computer, music"));
        assert_eq!(de("ʳ").as_deref(), Some("four apples, far away, more or less, after all"));
        assert_eq!(de("ʀ"), None, "« remplace parfois [x] » n'est pas un mot");
    }

    /// ⭐ **AU MOINS QUATRE MOTS D'EXEMPLE PAR SYMBOLE, dans les deux langues** (demande de
    /// l'utilisateur, 2026-12-05) — sauf `ʀ`, dont l'« exemple » est une remarque. Sans doublon dans
    /// une même case : un mot répété ne ferait pas un exemple de plus.
    #[test]
    fn chaque_symbole_a_au_moins_quatre_mots_d_exemple() {
        for l in LANGUES {
            for e in l.groupes.iter().flat_map(|g| g.symboles.iter()) {
                let Some(texte) = texte_a_lire(e) else { continue };
                let mots: Vec<&str> = texte.split(", ").collect();
                let uniques: std::collections::BTreeSet<&str> = mots.iter().copied().collect();
                assert!(mots.len() >= 4, "« {} » ({}) n'a que {} mot(s) : {texte}", e.symbole, l.nom, mots.len());
                assert_eq!(uniques.len(), mots.len(), "doublon dans les exemples de « {} » ({})", e.symbole, l.nom);
            }
        }
    }

    /// Tout le reste de la table a un mot à dire : un bouton muet serait un piège.
    #[test]
    fn un_seul_symbole_n_a_rien_a_dire() {
        let muets: Vec<&str> = entrees().filter(|e| texte_a_lire(e).is_none()).map(|e| e.symbole).collect();
        assert_eq!(muets, ["ʀ"]);
    }
}
