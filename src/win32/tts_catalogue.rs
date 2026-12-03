//! Le CATALOGUE de la lecture à voix haute : le moteur et les voix proposées.
//!
//! Tout est ÉPINGLÉ : l'URL, la taille et l'empreinte SHA-256 de chaque archive.
//! Ce qu'on télécharge n'est jamais « la dernière version de quelque chose » :
//! c'est un fichier précis, vérifié à l'arrivée (voir `tts_installation`).
//!
//! * **Le moteur** : sherpa-onnx v1.12.40, paquet `-lib` (celui qui contient
//!   `sherpa-onnx-c-api.dll`). ⛔ La v2.0 retire espeak-ng et Piper n'y marche
//!   plus : ne pas monter de version sans re-mesurer (voir `tts_moteur`).
//! * **Les voix** : Piper, variante `int8` (~20 Mo), une à trois par langue.
//! * **Les empreintes** viennent du champ `digest` de l'API des releases GitHub ;
//!   elles ont été recoupées avec un SHA-256 calculé localement (moteur et voix
//!   `fr_FR-siwis-medium`, 2026-12-03). Si l'amont ré-envoie un fichier sous le
//!   même nom, l'empreinte ne correspond plus : c'est annoncé comme tel, pas comme
//!   une panne réseau.
//! * ⚠️ `tts-models` est une release « glissante » (600+ fichiers) : ajouter une
//!   voix = relever son `digest` (`gh api` ou l'API REST) et l'ajouter ici.

/// Une voix du catalogue.
#[derive(Debug, PartialEq, Eq)]
pub struct Voix {
    /// L'identifiant : `<langue>_<PAYS>-<nom>-<qualité>`. Aussi le nom du dossier.
    pub id: &'static str,
    /// La langue (ISO 639-1) : sert à choisir la voix d'après la langue du texte.
    pub langue: &'static str,
    /// Le nom affiché dans les Réglages.
    pub nom: &'static str,
    /// La taille de l'archive à télécharger, en octets.
    pub octets: u64,
    /// L'empreinte SHA-256 de l'archive, en hexadécimal minuscule.
    pub sha256: &'static str,
}

/// L'archive du moteur.
pub const URL_MOTEUR: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.12.40/sherpa-onnx-v1.12.40-win-x64-shared-MD-Release-lib.tar.bz2";
pub const OCTETS_MOTEUR: u64 = 6_807_733;
pub const SHA256_MOTEUR: &str = "8a2793d2b89f642b4b86703b8850d3f7851b5eedb30e039c8a4119ce546d05a6";

/// Les voix proposées (seule la première de chaque langue est installée d'office
/// quand l'utilisateur demande l'installation).
pub const VOIX: &[Voix] = &[
    Voix { id: "fr_FR-siwis-medium", langue: "fr", nom: "Siwis", octets: 20914888, sha256: "3909cff9b3cfd4820c66aa13bf554315c82e34899c161f0b446ece372bc4b5ec" },
    Voix { id: "fr_FR-tom-medium", langue: "fr", nom: "Tom", octets: 21019617, sha256: "b158f884eb4231b8dddd372c3dc506949630c992a8e48ca692a90323e8bb4e09" },
    Voix { id: "en_US-lessac-medium", langue: "en", nom: "Lessac (US)", octets: 20969179, sha256: "f1c6d0295cf16087b05f80fdca5b44daca5cd78e2c425d419a42ba34929805f9" },
    Voix { id: "en_US-ryan-medium", langue: "en", nom: "Ryan (US)", octets: 21083446, sha256: "376eb489d42e98cb49f0e13a633e8d88580bd247ed8aacc298a733210404f771" },
    Voix { id: "en_GB-alba-medium", langue: "en", nom: "Alba (GB)", octets: 21104326, sha256: "f7581d123ae977f64f3032bb247d4deeac8440e881d918d36fdd36d8f1030fb7" },
    Voix { id: "en_GB-alan-medium", langue: "en", nom: "Alan (GB)", octets: 21103831, sha256: "f0b2526c9600657141ccbbe412f6159dceedab5bab4ba4e8857d9443acb50de4" },
    Voix { id: "es_ES-davefx-medium", langue: "es", nom: "Davefx (Espagne)", octets: 21171632, sha256: "8bb8ac1cefb727caec9bd9c6c3185c673c8b42c53bd29bb25d5a7715dac37125" },
    Voix { id: "es_MX-ald-medium", langue: "es", nom: "Ald (Mexique)", octets: 21283187, sha256: "447e82d080719409db08e54a4b6eec2e4b6ba850b98dcaf09d3fc67bf30ff692" },
    Voix { id: "de_DE-thorsten-medium", langue: "de", nom: "Thorsten", octets: 20949833, sha256: "07e240b7b9c1fc9211d5a69512f8cbe11b3286c2ed79c15c076ac6ed427fdf13" },
    Voix { id: "de_DE-kerstin-low", langue: "de", nom: "Kerstin", octets: 21174728, sha256: "bcd8039667940cf2efc939b844f4b33d0823096572fcc1a8caaa2faa77f3379c" },
    Voix { id: "it_IT-paola-medium", langue: "it", nom: "Paola", octets: 21143212, sha256: "2b975ed305391c056944a4dde67ee754dd824099503a860295bb4c1d724662d8" },
    Voix { id: "it_IT-riccardo-x_low", langue: "it", nom: "Riccardo", octets: 13329285, sha256: "afc2ea457fd45420dbdd87db4b3927b4fc97b00511964d474bb43e03092d37c1" },
    Voix { id: "pt_BR-faber-medium", langue: "pt", nom: "Faber (Brésil)", octets: 21336772, sha256: "dbc8b1d7d729fd417ea78a350ed35696c928770ac93513d3f507bd4e88eee3fd" },
    Voix { id: "pt_PT-tugao-medium", langue: "pt", nom: "Tugão (Portugal)", octets: 21253211, sha256: "8f4c5e4a5994d0d1a2c10fb3035631add0460ea5c776f5ea40d3d6051140dbc3" },
    Voix { id: "nl_NL-ronnie-medium", langue: "nl", nom: "Ronnie", octets: 21158108, sha256: "eb16022c9c8ee48b75dc833e8a8b04e08730929ea68cde9b67e2dc712f988978" },
    Voix { id: "nl_NL-alex-medium", langue: "nl", nom: "Alex", octets: 21188402, sha256: "ea4f024bf5e113435d70d828586b9f7153100d8365eb8d93236ccaf069045bb9" },
    Voix { id: "ru_RU-irina-medium", langue: "ru", nom: "Irina", octets: 21149417, sha256: "b0000a509f7551a80742eed5c43b8eb03f469cb9f0a42f6feee96ce0da0ebab8" },
    Voix { id: "ru_RU-denis-medium", langue: "ru", nom: "Denis", octets: 21058905, sha256: "d710e29eb7854c42461d16d65d3cef753cc559639ca75806edc75ba71f23af66" },
    Voix { id: "ar_JO-kareem-medium", langue: "ar", nom: "Kareem", octets: 20968771, sha256: "215910431bbe8236b77242b19d869a4eda6073e9cd424bec45b6d4a59a790d82" },
    Voix { id: "zh_CN-xiao_ya-medium", langue: "zh", nom: "Xiao Ya", octets: 14016124, sha256: "eab027e194e70289233cf12308373611fa4e2e96ef2d97354ef433ab663d831f" },
];

/// Le nom d'une langue du catalogue, tel que la page l'affiche (en français ; la
/// page traduit elle-même vers l'anglais).
pub fn nom_langue(code: &str) -> &'static str {
    match code {
        "fr" => "Français",
        "en" => "Anglais",
        "es" => "Espagnol",
        "de" => "Allemand",
        "it" => "Italien",
        "pt" => "Portugais",
        "nl" => "Néerlandais",
        "ru" => "Russe",
        "ar" => "Arabe",
        "zh" => "Chinois",
        _ => "Autre",
    }
}

/// L'adresse de l'archive d'une voix.
pub fn url_voix(voix: &Voix) -> String {
    format!(
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-{}-int8.tar.bz2",
        voix.id
    )
}

pub fn voix_par_id(id: &str) -> Option<&'static Voix> {
    VOIX.iter().find(|v| v.id == id)
}

/// Les voix d'une langue, dans l'ordre du catalogue.
pub fn voix_de_la_langue(langue: &str) -> impl Iterator<Item = &'static Voix> + '_ {
    VOIX.iter().filter(move |v| v.langue == langue)
}

/// Les langues proposées, dans l'ordre d'apparition, sans doublon.
pub fn langues() -> Vec<&'static str> {
    let mut vues: Vec<&'static str> = Vec::new();
    for v in VOIX {
        if !vues.contains(&v.langue) {
            vues.push(v.langue);
        }
    }
    vues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn est_sha256(s: &str) -> bool {
        s.len() == 64 && s.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    }

    #[test]
    fn chaque_voix_a_un_identifiant_sur_une_empreinte_et_une_taille_plausibles() {
        for v in VOIX {
            assert!(super::super::tts::dossier_voix(std::path::Path::new("x"), v.id).is_some(), "id refusé : {}", v.id);
            assert!(est_sha256(v.sha256), "empreinte invalide pour {}", v.id);
            assert!((1_000_000..200_000_000).contains(&v.octets), "taille suspecte pour {} : {}", v.id, v.octets);
            assert!(v.id.starts_with(v.langue), "{} ne commence pas par sa langue {}", v.id, v.langue);
            assert!(!v.nom.is_empty());
        }
        assert!(est_sha256(SHA256_MOTEUR));
    }

    #[test]
    fn chaque_langue_du_catalogue_a_un_nom_lisible() {
        for code in langues() {
            assert_ne!(nom_langue(code), "Autre", "langue sans nom : {code}");
        }
    }

    #[test]
    fn les_identifiants_sont_uniques() {
        let mut ids: Vec<_> = VOIX.iter().map(|v| v.id).collect();
        ids.sort_unstable();
        let avant = ids.len();
        ids.dedup();
        assert_eq!(avant, ids.len(), "identifiant en double dans le catalogue");
    }

    #[test]
    fn les_langues_promises_sont_toutes_la() {
        let langues = langues();
        for attendue in ["fr", "en", "es", "de", "it", "pt", "nl", "ru", "ar", "zh"] {
            assert!(langues.contains(&attendue), "langue absente : {attendue}");
        }
        assert_eq!(langues[0], "fr", "le français vient en premier (c'est la langue de l'interface)");
    }

    #[test]
    fn l_adresse_d_une_voix_est_celle_de_l_amont_en_https() {
        let siwis = voix_par_id("fr_FR-siwis-medium").expect("voix de référence");
        let url = url_voix(siwis);
        assert!(url.starts_with("https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/"));
        assert!(url.ends_with("vits-piper-fr_FR-siwis-medium-int8.tar.bz2"));
        assert!(URL_MOTEUR.starts_with("https://") && URL_MOTEUR.contains("v1.12.40"));
    }

    #[test]
    fn la_voix_de_reference_a_l_empreinte_mesuree_localement() {
        // Recoupée avec un SHA-256 calculé sur le fichier téléchargé (2026-12-03).
        assert_eq!(
            voix_par_id("fr_FR-siwis-medium").unwrap().sha256,
            "3909cff9b3cfd4820c66aa13bf554315c82e34899c161f0b446ece372bc4b5ec"
        );
        assert_eq!(SHA256_MOTEUR, "8a2793d2b89f642b4b86703b8850d3f7851b5eedb30e039c8a4119ce546d05a6");
    }
}
