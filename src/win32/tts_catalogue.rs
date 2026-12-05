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
    /// L'empreinte SHA-256 de l'archive, en hexadécimal minuscule. Vide pour une voix
    /// Kitten : son paquet a plusieurs fichiers, chacun avec la sienne (`PaquetKitten`).
    pub sha256: &'static str,
    pub famille: Famille,
    /// Le locuteur dans le paquet (Kitten : `juliette`) ; vide pour Piper.
    pub locuteur: &'static str,
    /// Piper, voix qui partage l'archive d'une autre (upmc : Jessica et Pierre) : l'identifiant de
    /// cette archive. Vide : la voix est sa propre archive. Alors `locuteur` est le numéro (`sid`).
    pub archive: &'static str,
}

/// Le moteur qui dit la voix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Famille {
    /// Piper (VITS), par sherpa-onnx : une archive par voix.
    Piper,
    /// Kitten TTS 2 nano : un paquet par LANGUE, plusieurs locuteurs.
    Kitten,
}

impl Voix {
    /// Le numéro de locuteur d'une voix Piper à plusieurs voix ; 0 sinon.
    pub fn sid(&self) -> i32 {
        if self.famille == Famille::Piper { self.locuteur.parse().unwrap_or(0) } else { 0 }
    }

    /// La clé de ce qu'on installe : la voix Piper elle-même, ou le paquet de langue Kitten
    /// (partagé par tous ses locuteurs).
    pub fn cle_paquet(&self) -> String {
        match self.famille {
            Famille::Piper if self.archive.is_empty() => self.id.to_string(),
            Famille::Piper => self.archive.to_string(),
            Famille::Kitten => format!("kitten-{}", self.langue),
        }
    }
}

/// L'archive du moteur.
pub const URL_MOTEUR: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.12.40/sherpa-onnx-v1.12.40-win-x64-shared-MD-Release-lib.tar.bz2";
pub const OCTETS_MOTEUR: u64 = 6_807_733;
pub const SHA256_MOTEUR: &str = "8a2793d2b89f642b4b86703b8850d3f7851b5eedb30e039c8a4119ce546d05a6";

/// Les voix proposées (seule la première de chaque langue est installée d'office
/// quand l'utilisateur demande l'installation).
pub const VOIX: &[Voix] = &[
    Voix { id: "fr_FR-siwis-medium", langue: "fr", nom: "Siwis", octets: 20914888, sha256: "3909cff9b3cfd4820c66aa13bf554315c82e34899c161f0b446ece372bc4b5ec", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "fr_FR-tom-medium", langue: "fr", nom: "Tom", octets: 21019617, sha256: "b158f884eb4231b8dddd372c3dc506949630c992a8e48ca692a90323e8bb4e09", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "fr_FR-upmc-medium", langue: "fr", nom: "Jessica", octets: 22588190, sha256: "ec4930dd3778e19e6ea2bc0d16c5a50a82f428ba7ee43dceab1df7efbaf9f1d3", famille: Famille::Piper, locuteur: "0", archive: "" },
    Voix { id: "fr_FR-upmc-medium-pierre", langue: "fr", nom: "Pierre", octets: 22588190, sha256: "ec4930dd3778e19e6ea2bc0d16c5a50a82f428ba7ee43dceab1df7efbaf9f1d3", famille: Famille::Piper, locuteur: "1", archive: "fr_FR-upmc-medium" },
    Voix { id: "en_US-lessac-medium", langue: "en", nom: "Lessac (US)", octets: 20969179, sha256: "f1c6d0295cf16087b05f80fdca5b44daca5cd78e2c425d419a42ba34929805f9", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "en_US-ryan-medium", langue: "en", nom: "Ryan (US)", octets: 21083446, sha256: "376eb489d42e98cb49f0e13a633e8d88580bd247ed8aacc298a733210404f771", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "en_GB-alba-medium", langue: "en", nom: "Alba (GB)", octets: 21104326, sha256: "f7581d123ae977f64f3032bb247d4deeac8440e881d918d36fdd36d8f1030fb7", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "en_GB-alan-medium", langue: "en", nom: "Alan (GB)", octets: 21103831, sha256: "f0b2526c9600657141ccbbe412f6159dceedab5bab4ba4e8857d9443acb50de4", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "es_ES-davefx-medium", langue: "es", nom: "Davefx (Espagne)", octets: 21171632, sha256: "8bb8ac1cefb727caec9bd9c6c3185c673c8b42c53bd29bb25d5a7715dac37125", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "es_MX-ald-medium", langue: "es", nom: "Ald (Mexique)", octets: 21283187, sha256: "447e82d080719409db08e54a4b6eec2e4b6ba850b98dcaf09d3fc67bf30ff692", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "de_DE-thorsten-medium", langue: "de", nom: "Thorsten", octets: 20949833, sha256: "07e240b7b9c1fc9211d5a69512f8cbe11b3286c2ed79c15c076ac6ed427fdf13", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "de_DE-kerstin-low", langue: "de", nom: "Kerstin", octets: 21174728, sha256: "bcd8039667940cf2efc939b844f4b33d0823096572fcc1a8caaa2faa77f3379c", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "it_IT-paola-medium", langue: "it", nom: "Paola", octets: 21143212, sha256: "2b975ed305391c056944a4dde67ee754dd824099503a860295bb4c1d724662d8", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "it_IT-riccardo-x_low", langue: "it", nom: "Riccardo", octets: 13329285, sha256: "afc2ea457fd45420dbdd87db4b3927b4fc97b00511964d474bb43e03092d37c1", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "pt_BR-faber-medium", langue: "pt", nom: "Faber (Brésil)", octets: 21336772, sha256: "dbc8b1d7d729fd417ea78a350ed35696c928770ac93513d3f507bd4e88eee3fd", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "pt_PT-tugao-medium", langue: "pt", nom: "Tugão (Portugal)", octets: 21253211, sha256: "8f4c5e4a5994d0d1a2c10fb3035631add0460ea5c776f5ea40d3d6051140dbc3", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "nl_NL-ronnie-medium", langue: "nl", nom: "Ronnie", octets: 21158108, sha256: "eb16022c9c8ee48b75dc833e8a8b04e08730929ea68cde9b67e2dc712f988978", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "nl_NL-alex-medium", langue: "nl", nom: "Alex", octets: 21188402, sha256: "ea4f024bf5e113435d70d828586b9f7153100d8365eb8d93236ccaf069045bb9", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "ru_RU-irina-medium", langue: "ru", nom: "Irina", octets: 21149417, sha256: "b0000a509f7551a80742eed5c43b8eb03f469cb9f0a42f6feee96ce0da0ebab8", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "ru_RU-denis-medium", langue: "ru", nom: "Denis", octets: 21058905, sha256: "d710e29eb7854c42461d16d65d3cef753cc559639ca75806edc75ba71f23af66", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "ar_JO-kareem-medium", langue: "ar", nom: "Kareem", octets: 20968771, sha256: "215910431bbe8236b77242b19d869a4eda6073e9cd424bec45b6d4a59a790d82", famille: Famille::Piper, locuteur: "", archive: "" },
    Voix { id: "zh_CN-xiao_ya-medium", langue: "zh", nom: "Xiao Ya", octets: 14016124, sha256: "eab027e194e70289233cf12308373611fa4e2e96ef2d97354ef433ab663d831f", famille: Famille::Piper, locuteur: "", archive: "" },
];

// ─── KITTEN TTS 2 NANO ───────────────────────────────────────────────────────

/// Un fichier téléchargé tel quel (pas une archive) : taille et empreinte épinglées.
#[derive(Debug, PartialEq, Eq)]
pub struct FichierDistant {
    pub nom: &'static str,
    pub octets: u64,
    pub sha256: &'static str,
}

/// Un fichier (ou une archive dont on ne garde que des morceaux) hors du dépôt Kitten.
#[derive(Debug, PartialEq, Eq)]
pub struct Complement {
    pub url: &'static str,
    pub octets: u64,
    pub sha256: &'static str,
    pub pieces: &'static [Piece],
}

/// Un morceau posé dans le dossier du paquet : `membre` est son chemin dans l'archive (vide : le
/// fichier téléchargé lui-même).
#[derive(Debug, PartialEq, Eq)]
pub struct Piece {
    pub membre: &'static str,
    pub destination: &'static str,
}

/// Le paquet d'une langue de Kitten : le modèle int8, ses voix, le vocabulaire.
#[derive(Debug, PartialEq, Eq)]
pub struct PaquetKitten {
    pub langue: &'static str,
    pub fichiers: &'static [FichierDistant],
    /// Ce qui vient d'ailleurs que de Hugging Face (l'anglais : lexiques de misaki, modèle de spaCy).
    pub complements: &'static [Complement],
}

impl PaquetKitten {
    /// Tout ce qu'il faut télécharger pour ce paquet, en octets.
    pub fn octets(&self) -> u64 {
        self.fichiers.iter().map(|f| f.octets).sum::<u64>() + self.complements.iter().map(|c| c.octets).sum::<u64>()
    }
}

/// ⛔ La RÉVISION de `KittenML/kitten-tts-2-nano` (Apache-2.0) : `main` bouge, une
/// révision non. Changer de révision = relever TOUTES les tailles et empreintes.
pub const REVISION_KITTEN: &str = "0843ae614780b04e4260c91b601e374c4b81250d";

/// Les données d'espeak-ng (les mêmes que celles des voix Piper), partagées par
/// tous les paquets Kitten : elles se posent avec le premier.
pub const URL_ESPEAK: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/espeak-ng-data.zip";
pub const OCTETS_ESPEAK: u64 = 9037020;
pub const SHA256_ESPEAK: &str = "bc4525eafe31b4e3f5e43aea495f3169e97dd2544f1bbfe95514ce8a61baee39";

/// L'anglais n'utilise pas espeak : misaki (lexiques `us_gold` et `us_silver`, Apache-2.0, commit
/// épinglé) et spaCy `en_core_web_sm` 3.8.0 (MIT, roue officielle) refont ce que Kitten a appris.
pub const URL_MISAKI_OR: &str = "https://raw.githubusercontent.com/hexgrad/misaki/e820629b96334db28227df37f280e4836d46fadb/misaki/data/us_gold.json";
pub const URL_MISAKI_ARGENT: &str = "https://raw.githubusercontent.com/hexgrad/misaki/e820629b96334db28227df37f280e4836d46fadb/misaki/data/us_silver.json";
pub const URL_SPACY: &str = "https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-3.8.0/en_core_web_sm-3.8.0-py3-none-any.whl";

pub const PAQUETS_KITTEN: &[PaquetKitten] = &[
    PaquetKitten { langue: "fr", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_fr.onnx", octets: 17364795, sha256: "8fa2289b36fc15108801997a76df3c36c57cfc922c6b0276aa97e75299f904c6" },
        FichierDistant { nom: "voices_fr.npz", octets: 1567482, sha256: "0ea74dde2948acc3a5e7ebb664a2cbc0e7c6d021ffdaf3edbbb1707a35355c22" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "de", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_de.onnx", octets: 17364795, sha256: "ca09996f77955c3c50ac7713f4660fb1c4aa7c691a2db97ad4161942fd1127f6" },
        FichierDistant { nom: "voices_de.npz", octets: 2089942, sha256: "6e2d792497a0097ce8deec3ec1ead649653dcaf7c1819faadc2789e89ac31827" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "es", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_es.onnx", octets: 17364795, sha256: "7efddfea453df71990aa8f89ba2cebb9d2e5cdba87175055cbb6af5e1079e9fa" },
        FichierDistant { nom: "voices_es.npz", octets: 2089950, sha256: "e88542f65387a9b00700ba0b65361ac6329cfc35a97386a6cd232267f8e50052" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "it", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_it.onnx", octets: 17364795, sha256: "eb62fe46239893884f0125eb5be738f11727136f861df5881013dbd2a3ff883b" },
        FichierDistant { nom: "voices_it.npz", octets: 2089974, sha256: "314a0321a0764c0af60b59b71db4b2df276eb0013a797e51a03fabec6fcb9355" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "pt", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_pt.onnx", octets: 17364795, sha256: "e7797db01877d02941b755801161b209884f76648386fffdefb4fd889b550152" },
        FichierDistant { nom: "voices_pt.npz", octets: 2089960, sha256: "080d85a7f4d3b3ab5deb83bd7f4ba3278ef040a0be86b743ca80ad4a9e277807" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "ru", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_ru.onnx", octets: 17364795, sha256: "b65aebabab795be6b1ee59ac351136ae880075807760b3eebc15ce6ce99c48cf" },
        FichierDistant { nom: "voices_ru.npz", octets: 2089956, sha256: "833bb1d28a719c0ce4fd969bf1377ea03099fa1e6714949e0df5b0fd5c1bebe7" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "hi", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_hi.onnx", octets: 17364795, sha256: "6345d5d67974741e7e6c60f3e90bb0df0785ee759c439150755f32b5c7e138b3" },
        FichierDistant { nom: "voices_hi.npz", octets: 2089954, sha256: "10a0e6474419bfda843adede81ca3cb22cfd428319a40979ecb26761fb2cce3d" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
    ], complements: &[] },
    PaquetKitten { langue: "en", fichiers: &[
        FichierDistant { nom: "kitten_tts_2_nano_en.onnx", octets: 17364795, sha256: "3a63a18b3f5cb1dbd99d7f53cb60fdb995e23a21e98d21f9f32d378668dab98e" },
        FichierDistant { nom: "voices_en.npz", octets: 5224846, sha256: "8dd673489b0130f23dd32d8c8b7cd49cf454cad029eaa6f0cd8c0f386c374e3e" },
        FichierDistant { nom: "vocab.json", octets: 1313, sha256: "f96ba7baac25095152c28d9d23bca33685cd7411aad802f9fb1c9a3d2b06d046" },
        FichierDistant { nom: "g2p/cmu_misaki_us.json", octets: 3418388, sha256: "ae564e1a76df3501058a5ec99d135d016759c9475042fb6c3811374daee1ef04" },
        FichierDistant { nom: "g2p/g2p_bart_en_us/config.json", octets: 1257, sha256: "8deb3537fb29c63cd9f20d75515ae06e4c92f1b6db0703a2d45bca95b33a53a4" },
        FichierDistant { nom: "g2p/g2p_bart_en_us/model.safetensors", octets: 3011692, sha256: "dc4a02e62d4fcb4bb4097ecf00db89b8e1a12a549a52ab6adfbba220b80a55c5" },
    ], complements: &[
        Complement { url: URL_MISAKI_OR, octets: 3000469, sha256: "dc414872a49a28ae6c141463d502fd945f3b2fde040484fdc47d00cc4612686f", pieces: &[Piece { membre: "", destination: "anglais/us_gold.json" }] },
        Complement { url: URL_MISAKI_ARGENT, octets: 3099517, sha256: "de8f67be911bb6c659187b4a65fd966b6a30e56350e0f790d763210b053ac475", pieces: &[Piece { membre: "", destination: "anglais/us_silver.json" }] },
        Complement { url: URL_SPACY, octets: 12806118, sha256: "1932429db727d4bff3deed6b34cfc05df17794f4a52eeb26cf8928f7c1a0fb85", pieces: &[
            Piece { membre: "en_core_web_sm/en_core_web_sm-3.8.0/tokenizer", destination: "anglais/tokenizer" },
            Piece { membre: "en_core_web_sm/en_core_web_sm-3.8.0/vocab/lookups.bin", destination: "anglais/lookups.bin" },
            Piece { membre: "en_core_web_sm/en_core_web_sm-3.8.0/tok2vec/model", destination: "anglais/tok2vec_model" },
            Piece { membre: "en_core_web_sm/en_core_web_sm-3.8.0/tagger/model", destination: "anglais/tagger_model" },
            Piece { membre: "en_core_web_sm/en_core_web_sm-3.8.0/tagger/cfg", destination: "anglais/tagger_cfg" },
        ] },
    ] },
];

/// Les voix Kitten (un locuteur = une voix du catalogue). `octets` = ce qu'il faut
/// télécharger pour la PREMIÈRE voix d'une langue : paquet + données d'espeak.
pub const VOIX_KITTEN: &[Voix] = &[
    Voix { id: "kitten-fr-juliette", langue: "fr", nom: "Juliette (Kitten)", octets: 27970610, sha256: "", famille: Famille::Kitten, locuteur: "juliette", archive: "" },
    Voix { id: "kitten-fr-gabriel", langue: "fr", nom: "Gabriel (Kitten)", octets: 27970610, sha256: "", famille: Famille::Kitten, locuteur: "gabriel", archive: "" },
    Voix { id: "kitten-fr-nicolas", langue: "fr", nom: "Nicolas (Kitten)", octets: 27970610, sha256: "", famille: Famille::Kitten, locuteur: "nicolas", archive: "" },
    Voix { id: "kitten-de-anna", langue: "de", nom: "Anna (Kitten)", octets: 28493070, sha256: "", famille: Famille::Kitten, locuteur: "anna", archive: "" },
    Voix { id: "kitten-de-mia", langue: "de", nom: "Mia (Kitten)", octets: 28493070, sha256: "", famille: Famille::Kitten, locuteur: "mia", archive: "" },
    Voix { id: "kitten-de-lukas", langue: "de", nom: "Lukas (Kitten)", octets: 28493070, sha256: "", famille: Famille::Kitten, locuteur: "lukas", archive: "" },
    Voix { id: "kitten-de-paul", langue: "de", nom: "Paul (Kitten)", octets: 28493070, sha256: "", famille: Famille::Kitten, locuteur: "paul", archive: "" },
    Voix { id: "kitten-es-sofia", langue: "es", nom: "Sofia (Kitten)", octets: 28493078, sha256: "", famille: Famille::Kitten, locuteur: "sofia", archive: "" },
    Voix { id: "kitten-es-elena", langue: "es", nom: "Elena (Kitten)", octets: 28493078, sha256: "", famille: Famille::Kitten, locuteur: "elena", archive: "" },
    Voix { id: "kitten-es-pablo", langue: "es", nom: "Pablo (Kitten)", octets: 28493078, sha256: "", famille: Famille::Kitten, locuteur: "pablo", archive: "" },
    Voix { id: "kitten-es-mateo", langue: "es", nom: "Mateo (Kitten)", octets: 28493078, sha256: "", famille: Famille::Kitten, locuteur: "mateo", archive: "" },
    Voix { id: "kitten-it-francesca", langue: "it", nom: "Francesca (Kitten)", octets: 28493102, sha256: "", famille: Famille::Kitten, locuteur: "francesca", archive: "" },
    Voix { id: "kitten-it-alessandro", langue: "it", nom: "Alessandro (Kitten)", octets: 28493102, sha256: "", famille: Famille::Kitten, locuteur: "alessandro", archive: "" },
    Voix { id: "kitten-it-giorgio", langue: "it", nom: "Giorgio (Kitten)", octets: 28493102, sha256: "", famille: Famille::Kitten, locuteur: "giorgio", archive: "" },
    Voix { id: "kitten-it-davide", langue: "it", nom: "Davide (Kitten)", octets: 28493102, sha256: "", famille: Famille::Kitten, locuteur: "davide", archive: "" },
    Voix { id: "kitten-pt-juliana", langue: "pt", nom: "Juliana (Kitten)", octets: 28493088, sha256: "", famille: Famille::Kitten, locuteur: "juliana", archive: "" },
    Voix { id: "kitten-pt-larissa", langue: "pt", nom: "Larissa (Kitten)", octets: 28493088, sha256: "", famille: Famille::Kitten, locuteur: "larissa", archive: "" },
    Voix { id: "kitten-pt-gustavo", langue: "pt", nom: "Gustavo (Kitten)", octets: 28493088, sha256: "", famille: Famille::Kitten, locuteur: "gustavo", archive: "" },
    Voix { id: "kitten-pt-caio", langue: "pt", nom: "Caio (Kitten)", octets: 28493088, sha256: "", famille: Famille::Kitten, locuteur: "caio", archive: "" },
    Voix { id: "kitten-ru-olga", langue: "ru", nom: "Olga (Kitten)", octets: 28493084, sha256: "", famille: Famille::Kitten, locuteur: "olga", archive: "" },
    Voix { id: "kitten-ru-tatiana", langue: "ru", nom: "Tatiana (Kitten)", octets: 28493084, sha256: "", famille: Famille::Kitten, locuteur: "tatiana", archive: "" },
    Voix { id: "kitten-ru-sergei", langue: "ru", nom: "Sergei (Kitten)", octets: 28493084, sha256: "", famille: Famille::Kitten, locuteur: "sergei", archive: "" },
    Voix { id: "kitten-ru-alexei", langue: "ru", nom: "Alexei (Kitten)", octets: 28493084, sha256: "", famille: Famille::Kitten, locuteur: "alexei", archive: "" },
    Voix { id: "kitten-hi-priya", langue: "hi", nom: "Priya (Kitten)", octets: 28493082, sha256: "", famille: Famille::Kitten, locuteur: "priya", archive: "" },
    Voix { id: "kitten-hi-ananya", langue: "hi", nom: "Ananya (Kitten)", octets: 28493082, sha256: "", famille: Famille::Kitten, locuteur: "ananya", archive: "" },
    Voix { id: "kitten-hi-arjun", langue: "hi", nom: "Arjun (Kitten)", octets: 28493082, sha256: "", famille: Famille::Kitten, locuteur: "arjun", archive: "" },
    Voix { id: "kitten-hi-vikram", langue: "hi", nom: "Vikram (Kitten)", octets: 28493082, sha256: "", famille: Famille::Kitten, locuteur: "vikram", archive: "" },
    Voix { id: "kitten-en-eleanor", langue: "en", nom: "Eleanor (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "eleanor", archive: "" },
    Voix { id: "kitten-en-martha", langue: "en", nom: "Martha (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "martha", archive: "" },
    Voix { id: "kitten-en-serena", langue: "en", nom: "Serena (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "serena", archive: "" },
    Voix { id: "kitten-en-iris", langue: "en", nom: "Iris (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "iris", archive: "" },
    Voix { id: "kitten-en-grace", langue: "en", nom: "Grace (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "grace", archive: "" },
    Voix { id: "kitten-en-edith", langue: "en", nom: "Edith (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "edith", archive: "" },
    Voix { id: "kitten-en-otis", langue: "en", nom: "Otis (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "otis", archive: "" },
    Voix { id: "kitten-en-vincent", langue: "en", nom: "Vincent (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "vincent", archive: "" },
    Voix { id: "kitten-en-max", langue: "en", nom: "Max (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "max", archive: "" },
    Voix { id: "kitten-en-danny", langue: "en", nom: "Danny (Kitten)", octets: 56965415, sha256: "", famille: Famille::Kitten, locuteur: "danny", archive: "" },
];

pub fn paquet_kitten(langue: &str) -> Option<&'static PaquetKitten> {
    PAQUETS_KITTEN.iter().find(|p| p.langue == langue)
}

/// L'adresse d'un fichier du paquet, à la révision épinglée.
pub fn url_kitten(nom: &str) -> String {
    format!("https://huggingface.co/KittenML/kitten-tts-2-nano/resolve/{REVISION_KITTEN}/{nom}")
}

/// Toutes les voix, Piper d'abord (la première d'une langue reste la voix par défaut).
pub fn toutes() -> impl Iterator<Item = &'static Voix> {
    VOIX.iter().chain(VOIX_KITTEN.iter())
}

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
        "hi" => "Hindi",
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
    toutes().find(|v| v.id == id)
}

/// Les voix d'une langue, dans l'ordre du catalogue.
pub fn voix_de_la_langue(langue: &str) -> impl Iterator<Item = &'static Voix> + '_ {
    toutes().filter(move |v| v.langue == langue)
}

/// Les langues proposées, dans l'ordre d'apparition, sans doublon.
pub fn langues() -> Vec<&'static str> {
    let mut vues: Vec<&'static str> = Vec::new();
    for v in toutes() {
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
    fn chaque_voix_kitten_a_son_paquet_ses_fichiers_epingles_et_un_locuteur() {
        let mut ids: Vec<_> = VOIX_KITTEN.iter().map(|v| v.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(n, ids.len(), "identifiant Kitten en double");
        for v in VOIX_KITTEN {
            assert_eq!(v.famille, Famille::Kitten);
            assert!(!v.locuteur.is_empty() && v.id == format!("kitten-{}-{}", v.langue, v.locuteur), "{}", v.id);
            assert!(super::super::tts::dossier_voix(std::path::Path::new("x"), v.id).is_some(), "id refusé : {}", v.id);
            let p = paquet_kitten(v.langue).unwrap_or_else(|| panic!("paquet absent : {}", v.langue));
            assert_eq!(v.octets, p.octets() + OCTETS_ESPEAK, "taille annoncée de {}", v.id);
            assert_eq!(v.cle_paquet(), format!("kitten-{}", v.langue));
        }
        for p in PAQUETS_KITTEN {
            let noms: Vec<_> = p.fichiers.iter().take(3).map(|f| f.nom.to_string()).collect();
            assert_eq!(noms, [format!("kitten_tts_2_nano_{}.onnx", p.langue), format!("voices_{}.npz", p.langue), "vocab.json".to_string()]);
            assert!(p.fichiers.iter().all(|f| est_sha256(f.sha256) && f.octets > 1000), "{}", p.langue);
            assert!(p.complements.iter().all(|c| est_sha256(c.sha256) && c.octets > 1000 && c.url.starts_with("https://") && !c.pieces.is_empty()), "{}", p.langue);
            assert!(p.fichiers.iter().map(|f| f.nom).chain(p.complements.iter().flat_map(|c| c.pieces.iter().map(|x| x.destination))).all(|n| !n.contains("..") && !n.starts_with('/') && !n.contains('\\')), "chemin suspect : {}", p.langue);
            assert!(VOIX_KITTEN.iter().any(|v| v.langue == p.langue), "paquet sans voix : {}", p.langue);
        }
        assert!(est_sha256(SHA256_ESPEAK));
        assert!(url_kitten("vocab.json").contains(REVISION_KITTEN) && url_kitten("vocab.json").starts_with("https://huggingface.co/"));
    }

    #[test]
    fn jessica_et_pierre_partagent_une_archive_et_ont_chacun_leur_numero() {
        let (jessica, pierre) = (voix_par_id("fr_FR-upmc-medium").unwrap(), voix_par_id("fr_FR-upmc-medium-pierre").unwrap());
        assert_eq!((jessica.sid(), pierre.sid()), (0, 1));
        assert_eq!(jessica.cle_paquet(), "fr_FR-upmc-medium");
        assert_eq!(pierre.cle_paquet(), "fr_FR-upmc-medium", "Pierre s'installe avec Jessica");
        assert_eq!((jessica.sha256, jessica.octets), (pierre.sha256, pierre.octets));
        assert_eq!(url_voix(voix_par_id(&pierre.cle_paquet()).unwrap()), "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-fr_FR-upmc-medium-int8.tar.bz2");
        assert_eq!(voix_par_id("fr_FR-siwis-medium").unwrap().sid(), 0);
    }

    #[test]
    fn le_piper_vient_avant_kitten_pour_une_langue_qui_a_les_deux() {
        assert_eq!(voix_de_la_langue("fr").next().unwrap().famille, Famille::Piper);
        assert_eq!(voix_de_la_langue("hi").next().unwrap().famille, Famille::Kitten);
        assert!(voix_par_id("kitten-fr-juliette").is_some());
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
