//! **REPÉRER LES INFORMATIONS PRIVÉES DANS UN TEXTE LU PAR OCR** — la partie PURE
//! du « masquage automatique » de l'éditeur d'image (idée d'OddSnap, 2026-12-22).
//!
//! Entrée : les lignes lues par `ocr_mots` (chaque mot avec son rectangle, en
//! pixels de l'image). Sortie : les rectangles à noircir.
//!
//! ⭐ **LA DÉTECTION SE FAIT PAR LIGNE, SUR LE TEXTE RECOLLÉ.** Un numéro de
//! téléphone « 06 12 34 56 78 » est cinq mots pour l'OCR ; chercher mot à mot ne
//! le verrait jamais. On joint donc les mots par une espace, on cherche dans la
//! chaîne, puis on remonte des positions de caractères aux mots recouverts, dont
//! on prend l'union des rectangles.
//!
//! ⛔ **LE FAUX POSITIF EST BÉNIN, L'OUBLI NON** — mais un masque partout rend
//! l'outil inutilisable. D'où les validations : somme de contrôle de l'IBAN
//! (mod 97) et des cartes (Luhn), clés repérées par leur préfixe ET une longueur
//! minimale, bornes de mot vérifiées à la main (`regex` n'a pas d'arrière-regard).
//!
//! ⚠️ L'OCR se trompe (un « 0 » lu « O ») : ce repérage aide, il ne **garantit
//! pas** — la page montre les rectangles posés, modifiables avant l'envoi.

use regex::Regex;
use std::sync::OnceLock;

/// Marge ajoutée autour d'un rectangle noirci : l'OCR rend des boîtes serrées.
const MARGE_PX: f32 = 2.0;

/// Un rectangle en pixels de l'image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub l: f32,
    pub h: f32,
}

impl Rect {
    fn union(self, autre: Rect) -> Rect {
        let x = self.x.min(autre.x);
        let y = self.y.min(autre.y);
        let droite = (self.x + self.l).max(autre.x + autre.l);
        let bas = (self.y + self.h).max(autre.y + autre.h);
        Rect { x, y, l: droite - x, h: bas - y }
    }

    fn avec_marge(self) -> Rect {
        Rect { x: self.x - MARGE_PX, y: self.y - MARGE_PX, l: self.l + 2.0 * MARGE_PX, h: self.h + 2.0 * MARGE_PX }
    }
}

/// Un mot lu par l'OCR et sa boîte.
#[derive(Clone, Debug, PartialEq)]
pub struct Mot {
    pub texte: String,
    pub rect: Rect,
}

/// Les motifs reconnus, par ordre : nom (pour le journal), expression, validation.
struct Motif {
    nom: &'static str,
    regex: Regex,
    valide: fn(&str) -> bool,
}

fn toujours(_: &str) -> bool {
    true
}

fn motifs() -> &'static [Motif] {
    static MOTIFS: OnceLock<Vec<Motif>> = OnceLock::new();
    MOTIFS.get_or_init(|| {
        let faire = |nom, expression: &str, valide: fn(&str) -> bool| Motif {
            nom,
            regex: Regex::new(expression).expect("motif de donnée privée invalide"),
            valide,
        };
        vec![
            faire("e-mail", r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}", toujours),
            // France : 0X XX XX XX XX, +33 X XX XX XX XX, 0033…
            faire("téléphone", r"(?:\+33|0033|0)[ .\-]?[1-9](?:[ .\-]?\d{2}){4}", toujours),
            // International : +CC puis au moins 8 chiffres.
            faire("téléphone international", r"\+\d{1,3}(?:[ .\-]?\d){8,12}", toujours),
            faire("IBAN", r"[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?", iban_valide),
            faire("carte bancaire", r"\d(?:[ \-]?\d){12,18}", luhn_valide),
            // Numéro de sécurité sociale : 1 ou 2, année, mois, département, commune, ordre (+ clé).
            faire("sécurité sociale", r"[12] ?\d{2} ?(?:0[1-9]|1[0-2]) ?(?:\d{2}|2[AB]) ?\d{3} ?\d{3}(?: ?\d{2})?", toujours),
            faire("clé API", r"sk-[A-Za-z0-9_\-]{20,}", toujours),
            faire("clé GitHub", r"gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}", toujours),
            faire("clé AWS", r"AKIA[0-9A-Z]{16}", toujours),
            faire("clé Slack", r"xox[baprs]-[A-Za-z0-9\-]{10,}", toujours),
            faire("clé Google", r"AIza[0-9A-Za-z_\-]{35}", toujours),
            faire("jeton JWT", r"eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{5,}", toujours),
        ]
    })
}

/// Vrai si le texte entre `debut` et `fin` n'est pas collé à un autre caractère
/// de mot (« x06 12… » n'est pas un téléphone).
fn bornes_ok(ligne: &str, debut: usize, fin: usize) -> bool {
    let avant = ligne[..debut].chars().next_back();
    let apres = ligne[fin..].chars().next();
    let colle = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    !colle(avant) && !colle(apres)
}

/// Somme de contrôle d'un IBAN (ISO 13616) : déplacer les 4 premiers caractères
/// à la fin, remplacer les lettres par 10..35, le reste de la division par 97 vaut 1.
fn iban_valide(texte: &str) -> bool {
    let net: String = texte.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&net.len()) {
        return false;
    }
    let tourne = format!("{}{}", &net[4..], &net[..4]);
    let mut reste: u32 = 0;
    for c in tourne.chars() {
        let Some(v) = c.to_digit(36) else { return false };
        reste = if v >= 10 { (reste * 100 + v) % 97 } else { (reste * 10 + v) % 97 };
    }
    reste == 1
}

/// Algorithme de Luhn sur les chiffres du texte (13 à 19).
fn luhn_valide(texte: &str) -> bool {
    let chiffres: Vec<u32> = texte.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&chiffres.len()) {
        return false;
    }
    let somme: u32 = chiffres
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| if i % 2 == 1 { let double = d * 2; if double > 9 { double - 9 } else { double } } else { d })
        .sum();
    somme % 10 == 0
}

/// Les plages d'octets de la ligne recollée, mot par mot.
fn plages_des_mots(mots: &[Mot]) -> (String, Vec<(usize, usize)>) {
    let mut ligne = String::new();
    let mut plages = Vec::with_capacity(mots.len());
    for (i, mot) in mots.iter().enumerate() {
        if i > 0 {
            ligne.push(' ');
        }
        let debut = ligne.len();
        ligne.push_str(&mot.texte);
        plages.push((debut, ligne.len()));
    }
    (ligne, plages)
}

/// L'union des rectangles des mots que recouvre `[debut, fin)`.
fn rect_des_mots_recouverts(mots: &[Mot], plages: &[(usize, usize)], debut: usize, fin: usize) -> Option<Rect> {
    mots.iter()
        .zip(plages)
        .filter(|(_, (d, f))| *d < fin && *f > debut)
        .map(|(mot, _)| mot.rect)
        .reduce(Rect::union)
}

/// Les mots personnels de l'utilisateur, en minuscules, 2 caractères au moins.
fn mots_perso_utiles(perso: &[String]) -> Vec<String> {
    perso.iter().map(|m| m.trim().to_lowercase()).filter(|m| m.chars().count() >= 2).collect()
}

/// Les rectangles à noircir : un par information repérée, marge comprise.
///
/// `perso` : les mots de l'utilisateur (nom, adresse, projet…), cherchés sans
/// tenir compte de la casse, en mot entier.
pub fn detecter(lignes: &[Vec<Mot>], perso: &[String]) -> Vec<Rect> {
    let perso = mots_perso_utiles(perso);
    let mut rects = Vec::new();
    for mots in lignes {
        if mots.is_empty() {
            continue;
        }
        let (ligne, plages) = plages_des_mots(mots);
        for motif in motifs() {
            for trouve in motif.regex.find_iter(&ligne) {
                if !bornes_ok(&ligne, trouve.start(), trouve.end()) || !(motif.valide)(trouve.as_str()) {
                    continue;
                }
                if let Some(r) = rect_des_mots_recouverts(mots, &plages, trouve.start(), trouve.end()) {
                    crate::diag!("[masquage] {} repéré", motif.nom);
                    rects.push(r.avec_marge());
                }
            }
        }
        let minuscule = ligne.to_lowercase();
        // ⚠️ `to_lowercase` peut changer la longueur en octets (« İ ») : on ne
        // cherche dans la version minuscule que si les positions concordent.
        if minuscule.len() == ligne.len() {
            for mot in &perso {
                for (debut, _) in minuscule.match_indices(mot.as_str()) {
                    let fin = debut + mot.len();
                    if !bornes_ok(&minuscule, debut, fin) {
                        continue;
                    }
                    if let Some(r) = rect_des_mots_recouverts(mots, &plages, debut, fin) {
                        rects.push(r.avec_marge());
                    }
                }
            }
        }
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une ligne de mots de 10 px de large espacés de 20 px, hauteur 12, à `y`.
    fn ligne(texte: &str, y: f32) -> Vec<Mot> {
        texte
            .split(' ')
            .enumerate()
            .map(|(i, t)| Mot { texte: t.to_string(), rect: Rect { x: 20.0 * i as f32, y, l: 10.0, h: 12.0 } })
            .collect()
    }

    fn sans_marge(r: &Rect) -> (f32, f32, f32, f32) {
        (r.x + MARGE_PX, r.y + MARGE_PX, r.l - 2.0 * MARGE_PX, r.h - 2.0 * MARGE_PX)
    }

    #[test]
    fn un_email_est_repere_et_son_mot_seul_est_couvert() {
        let r = detecter(&[ligne("Contact : jean.dupont@exemple.fr merci", 0.0)], &[]);
        assert_eq!(r.len(), 1);
        // « jean.dupont@exemple.fr » est le 3e mot (indice 2) : x = 40.
        assert_eq!(sans_marge(&r[0]), (40.0, 0.0, 10.0, 12.0));
    }

    #[test]
    fn un_telephone_en_cinq_mots_donne_un_seul_rectangle_union() {
        let r = detecter(&[ligne("Tel 06 12 34 56 78 fin", 5.0)], &[]);
        assert_eq!(r.len(), 1);
        // Mots 1 à 5 : de x = 20 à x = 90 + 10.
        assert_eq!(sans_marge(&r[0]), (20.0, 5.0, 90.0, 12.0));
    }

    #[test]
    fn un_telephone_colle_a_une_lettre_n_est_pas_repris() {
        assert!(detecter(&[ligne("ref x0612345678", 0.0)], &[]).is_empty());
    }

    #[test]
    fn un_iban_valide_est_repere_un_faux_ne_l_est_pas() {
        let vrai = detecter(&[ligne("IBAN FR14 2004 1010 0505 0001 3M02 606", 0.0)], &[]);
        assert_eq!(vrai.len(), 1, "l'IBAN d'exemple de la Banque de France est valide");
        let faux = detecter(&[ligne("IBAN FR15 2004 1010 0505 0001 3M02 606", 0.0)], &[]);
        assert!(faux.is_empty(), "une clé fausse ne doit rien masquer");
    }

    #[test]
    fn une_carte_n_est_prise_que_si_luhn_est_bon() {
        assert_eq!(detecter(&[ligne("carte 4111 1111 1111 1111 ok", 0.0)], &[]).len(), 1);
        assert!(detecter(&[ligne("carte 4111 1111 1111 1112 ok", 0.0)], &[]).is_empty());
    }

    #[test]
    fn les_cles_se_reconnaissent_a_leur_prefixe_et_a_leur_longueur() {
        let cles = [
            "sk-abcdefghijklmnopqrstuvwx",
            "AKIAIOSFODNN7EXAMPLE",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        ];
        for cle in cles {
            assert_eq!(detecter(&[ligne(&format!("cle {cle}"), 0.0)], &[]).len(), 1, "{cle}");
        }
        assert!(detecter(&[ligne("le sk-court n'est pas une cle", 0.0)], &[]).is_empty());
    }

    #[test]
    fn les_mots_de_l_utilisateur_se_cherchent_sans_la_casse_en_mot_entier() {
        let perso = vec!["Dupont".to_string()];
        let r = detecter(&[ligne("M. DUPONT habite ici", 0.0)], &perso);
        assert_eq!(r.len(), 1);
        assert_eq!(sans_marge(&r[0]), (20.0, 0.0, 10.0, 12.0));
        assert!(detecter(&[ligne("Dupontel joue", 0.0)], &perso).is_empty(), "mot entier seulement");
    }

    #[test]
    fn un_mot_perso_trop_court_ou_vide_est_ignore() {
        let perso = vec![String::new(), " ".to_string(), "a".to_string()];
        assert!(detecter(&[ligne("a b c a", 0.0)], &perso).is_empty());
    }

    #[test]
    fn un_texte_sans_rien_de_prive_ne_donne_rien() {
        assert!(detecter(&[ligne("Bonjour tout le monde 2026", 0.0)], &[]).is_empty());
        assert!(detecter(&[], &[]).is_empty());
        assert!(detecter(&[Vec::new()], &[]).is_empty());
    }

    #[test]
    fn deux_lignes_donnent_deux_rectangles_a_leur_propre_hauteur() {
        let r = detecter(&[ligne("a@b.fr", 0.0), ligne("x y c@d.org", 40.0)], &[]);
        assert_eq!(r.len(), 2);
        assert_eq!(sans_marge(&r[1]).1, 40.0);
    }

    #[test]
    fn la_securite_sociale_est_reperee() {
        assert_eq!(detecter(&[ligne("NIR 1 85 05 78 006 084 36", 0.0)], &[]).len(), 1);
    }
}
