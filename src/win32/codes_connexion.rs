//! **LES CODES DE CONNEXION REÇUS EN NOTIFICATION** — les repérer dans le texte
//! pour proposer de les copier. Tout se passe sur la machine.
//!
//! D'après `fursonek/smooth` (GPL-3.0), `crates/core/src/codes.rs`, complété
//! pour le français.
//!
//! ⚠️ Éteint par défaut : c'est lire les messages reçus (voir la frontière de
//! confidentialité de `notification`).

/// Le réglage, dans le dossier de configuration.
pub const REGLAGE: &str = "codes_de_connexion";

pub fn est_actif() -> bool {
    crate::config::load_bool_setting(REGLAGE)
}

/// Sans l'un de ces mots, un nombre n'est pas un code.
const INDICES: &[&str] = &[
    "code", "otp", "one-time", "one time", "passcode", "verification", "vérification", "verify", "login", "log in",
    "sign in", "sign-in", "2fa", "connexion", "authentification", "validation", "sécurité", "securite", "confirmation",
    "kod", "weryfik", "logowani", "autoryz", "código", "codigo", "codice", "bestätigung", "bestatigung",
];

/// Des « codes » qui n'en sont pas.
const FAUX_AMIS: &[&str] = &["code promo", "code de réduction", "code de reduction", "code postal", "promo code", "zip code"];

fn plausible(mot: &str) -> bool {
    let n = mot.chars().count();
    let chiffres = mot.chars().filter(char::is_ascii_digit).count();
    if chiffres == n {
        let annee = n == 4 && (mot.starts_with("19") || mot.starts_with("20"));
        return (4..=8).contains(&n) && !annee;
    }
    // Code mêlé : 6 à 8 caractères, majuscules et au moins un chiffre.
    (6..=8).contains(&n) && chiffres >= 1 && mot.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

struct Mot {
    debut: usize,
    texte: String,
    /// Collé à un signe qui en fait un montant, une heure, une adresse…
    ecarte: bool,
}

fn decouper(lettres: &[char]) -> Vec<Mot> {
    let mut mots = Vec::new();
    let mut i = 0;
    while i < lettres.len() {
        if !lettres[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let debut = i;
        while i < lettres.len() && lettres[i].is_ascii_alphanumeric() {
            i += 1;
        }
        let avant = debut.checked_sub(1).map(|j| lettres[j]);
        let apres = lettres.get(i).copied();
        let decimale = matches!(apres, Some('.' | ',')) && lettres.get(i + 1).is_some_and(char::is_ascii_digit);
        // « code:482913 » ou « code : 482913 » reste un code ; « 14:30 » non.
        let etiquette = avant == Some(':') && (debut < 2 || !lettres[debut - 2].is_ascii_digit());
        let colle = matches!(avant, Some('$' | '€' | '£' | '#' | '.' | ',' | ':' | '/' | '+' | '@'))
            || matches!(apres, Some('/' | '%' | '@' | '€' | '$'))
            || (apres == Some(':') && lettres.get(i + 1).is_some_and(char::is_ascii_digit))
            || decimale;
        mots.push(Mot { debut, texte: lettres[debut..i].iter().collect(), ecarte: colle && !etiquette });
    }
    mots
}

/// Le code que porte ce texte, s'il en porte un.
pub fn trouver(texte: &str) -> Option<String> {
    let bas = texte.to_lowercase();
    if FAUX_AMIS.iter().any(|f| bas.contains(f)) {
        return None;
    }
    // Position en CARACTÈRES, comme celles des mots.
    let indice = INDICES.iter().filter_map(|i| bas.find(i)).min().map(|octet| bas[..octet].chars().count())?;
    let lettres: Vec<char> = texte.chars().collect();
    let mots = decouper(&lettres);
    let trois = |m: &Mot| !m.ecarte && m.texte.len() == 3 && m.texte.bytes().all(|c| c.is_ascii_digit());
    // « 482 913 » et « 482-913 » sont un seul code.
    let coupes = mots
        .windows(2)
        .filter(|p| trois(&p[0]) && trois(&p[1]) && p[1].debut == p[0].debut + 4)
        .map(|p| (p[0].debut, format!("{}{}", p[0].texte, p[1].texte)));
    let entiers = mots.iter().filter(|m| !m.ecarte && plausible(&m.texte)).map(|m| (m.debut, m.texte.clone()));
    coupes
        .chain(entiers)
        .min_by_key(|(debut, code)| (code.len() != 6, debut.abs_diff(indice)))
        .map(|(_, code)| code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trouve_les_codes() {
        for (texte, code) in [
            ("Votre code de vérification est 482913", "482913"),
            ("482 913 est votre code de connexion", "482913"),
            ("Votre code : 0042. Valable 10 minutes.", "0042"),
            ("Code:582931", "582931"),
            ("Saisissez 7KQ2XM pour valider la connexion", "7KQ2XM"),
            ("G-123456 is your Google verification code", "123456"),
            ("Authentification : utilisez 90 secondes, code 661204", "661204"),
        ] {
            assert_eq!(trouver(texte).as_deref(), Some(code), "{texte}");
        }
    }

    #[test]
    fn ignore_ce_qui_n_en_est_pas() {
        for texte in [
            "Réunion à 14:30 salle 204512",
            "Votre code promo PROMO2026 vous attend",
            "Code postal 75001 mis à jour",
            "Connexion depuis 192.168.1.10",
            "Commande #123456 : connexion requise",
            "Code de sécurité : montant 1999,99 €",
            "Revue de code terminée en 2026",
            "Il vous reste 482913 points",
        ] {
            assert_eq!(trouver(texte), None, "{texte}");
        }
    }
}
