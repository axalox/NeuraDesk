//! La RECHERCHE SUR LE WEB depuis un texte surligné du Lecteur.
//!
//! ⛔ **LA PAGE NE DONNE JAMAIS L'ADRESSE** : elle donne un identifiant de moteur et le texte ; l'adresse est construite ICI,
//! à partir de la table [`MOTEURS`], puis ouverte dans le navigateur par défaut. Un identifiant inconnu vaut le moteur par défaut.
//!
//! La même table existe en JavaScript (`assets/popups/lecteur/recherche.js`), partagée avec la page web du serveur ;
//! le test `la_table_js_est_la_meme` les garde identiques.
//!
//! ⚠️ Le texte sélectionné PART chez le moteur de recherche : c'est un geste de l'utilisateur (un clic), jamais automatique.

pub const TEXTE_MAX: usize = 200;
pub const DEFAUT: &str = "duckduckgo";

/// `(identifiant, libellé, début de l'adresse — la requête encodée vient juste après)`.
pub const MOTEURS: [(&str, &str, &str); 4] = [
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("wikipedia", "Wikipédia", "https://fr.wikipedia.org/w/index.php?search="),
    ("google", "Google", "https://www.google.com/search?q="),
    ("qwant", "Qwant", "https://www.qwant.com/?q="),
];

pub fn moteur_valide(id: &str) -> &str {
    if MOTEURS.iter().any(|m| m.0 == id) { id } else { DEFAUT }
}

/// Le texte tel qu'il part : caractères de contrôle et blancs multiples ramenés à une espace, borné en CARACTÈRES.
pub fn nettoyer(texte: &str) -> String {
    let net: String = texte.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect();
    net.chars().take(TEXTE_MAX).collect::<String>().trim().to_string()
}

/// Encodage de pourcentage (tout sauf les signes non réservés RFC 3986), sur les octets UTF-8.
fn encoder(texte: &str) -> String {
    let mut sortie = String::new();
    for octet in texte.bytes() {
        if octet.is_ascii_alphanumeric() || matches!(octet, b'-' | b'.' | b'_' | b'~') {
            sortie.push(octet as char);
        } else {
            sortie.push_str(&format!("%{octet:02X}"));
        }
    }
    sortie
}

/// L'adresse à ouvrir, ou `None` si le texte est vide une fois nettoyé.
pub fn adresse(moteur: &str, texte: &str) -> Option<String> {
    let texte = nettoyer(texte);
    if texte.is_empty() {
        return None;
    }
    let debut = MOTEURS.iter().find(|m| m.0 == moteur_valide(moteur)).map(|m| m.2)?;
    Some(format!("{debut}{}", encoder(&texte)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_adresse_encode_les_accents_les_espaces_et_les_signes_dangereux() {
        assert_eq!(adresse("duckduckgo", "forêt & œuvre #1"), Some("https://duckduckgo.com/?q=for%C3%AAt%20%26%20%C5%93uvre%20%231".to_string()));
        let a = adresse("google", "a&b=c?d/e").unwrap();
        assert!(!a["https://www.google.com/search?q=".len()..].contains(['&', '=', '?', '/']), "{a}");
    }

    #[test]
    fn un_moteur_inconnu_vaut_le_defaut_et_jamais_une_adresse_de_la_page() {
        assert!(adresse("https://pirate.example/?x=", "mot").unwrap().starts_with("https://duckduckgo.com/"));
        assert_eq!(moteur_valide("qwant"), "qwant");
        assert_eq!(moteur_valide(""), DEFAUT);
    }

    #[test]
    fn le_texte_est_nettoye_et_borne() {
        assert_eq!(nettoyer("  un \n\t mot\u{7} de  plus "), "un mot de plus");
        assert_eq!(adresse("qwant", " \n\t "), None);
        assert_eq!(nettoyer(&"é".repeat(TEXTE_MAX + 40)).chars().count(), TEXTE_MAX);
    }

    #[test]
    fn la_table_js_est_la_meme() {
        let js = include_str!("../../assets/popups/lecteur/recherche.js");
        for (id, libelle, debut) in MOTEURS {
            assert!(js.contains(&format!("id: \"{id}\"")), "moteur {id} absent de recherche.js");
            assert!(js.contains(&format!("libelle: \"{libelle}\"")), "libellé {libelle} absent de recherche.js");
            assert!(js.contains(&format!("debut: \"{debut}\"")), "adresse de {id} différente dans recherche.js");
        }
        assert_eq!(js.matches("debut: \"").count(), MOTEURS.len(), "recherche.js a un moteur de plus ou de moins");
        assert!(js.contains(&format!("DEFAUT = \"{DEFAUT}\"")));
    }
}
