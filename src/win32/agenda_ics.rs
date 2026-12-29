//! **IMPORT / EXPORT `.ics`** de l'agenda partagé — pur et testé. Seuls les VEVENT sont
//! lus : titre, début/fin, lieu, note, répétition simple (FREQ/INTERVAL/UNTIL).
//!
//! - Le calendrier garde des heures « flottantes » (l'heure de ce PC). À l'import, une heure
//!   en UTC (`…Z`) ou d'un fuseau nommé (`TZID=`) y est CONVERTIE (voir `fuseau`) ; une heure
//!   sans fuseau, ou d'un fuseau inconnu, reste telle quelle. Une journée entière ne bouge pas.
//!   Pour une répétition, seule la première occurrence sert au calcul.
//! - Un événement « toute la journée » a un `DTEND` EXCLUSIF dans le `.ics`, alors que le
//!   modèle garde une fin INCLUSIVE : la conversion se fait ici, dans les deux sens.
//! - ⛔ Un `.ics` vient d'ailleurs : tout est borné (`EVENEMENTS_MAX`) et validé par
//!   `Evenement::depuis_donnees`, qui rejette ce qui est invalide.

use super::agenda_partage::{jours_depuis_epoque, Date, Evenement, Frequence, Repetition};
use super::fuseau::Fuseau;
use serde_json::Value;

/// Au plus ce nombre d'événements importés d'un fichier.
pub const EVENEMENTS_MAX: usize = 5000;
/// Longueur maximale d'une ligne de contenu avant repli (octets, RFC 5545).
const LIGNE_MAX: usize = 75;

fn echapper(texte: &str) -> String {
    let mut s = String::with_capacity(texte.len());
    for c in texte.chars() {
        match c {
            '\\' => s.push_str("\\\\"),
            ';' => s.push_str("\\;"),
            ',' => s.push_str("\\,"),
            '\n' => s.push_str("\\n"),
            '\r' => {}
            c => s.push(c),
        }
    }
    s
}

fn desechapper(texte: &str) -> String {
    let mut s = String::with_capacity(texte.len());
    let mut it = texte.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            s.push(c);
            continue;
        }
        match it.next() {
            Some('n') | Some('N') => s.push('\n'),
            Some(autre) => s.push(autre),
            None => {}
        }
    }
    s
}

/// Une ligne repliée à 75 octets (la suite commence par une espace), sans couper un caractère.
fn replier(ligne: &str, sortie: &mut String) {
    let mut taille = 0;
    for c in ligne.chars() {
        let l = c.len_utf8();
        if taille + l > LIGNE_MAX {
            sortie.push_str("\r\n ");
            taille = 1;
        }
        sortie.push(c);
        taille += l;
    }
    sortie.push_str("\r\n");
}

fn compact(d: Date) -> String {
    format!("{:04}{:02}{:02}", d.an, d.mois, d.jour)
}

fn compact_heure(date: Date, minutes: u32) -> String {
    format!("{}T{:02}{:02}00", compact(date), minutes / 60, minutes % 60)
}

/// Les événements (avec leur identifiant) en texte `.ics`.
pub fn exporter(evenements: &[(String, Evenement)]) -> String {
    let mut s = String::new();
    s.push_str("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//NeuraDesk//Agenda partage//FR\r\nCALSCALE:GREGORIAN\r\n");
    for (id, e) in evenements {
        s.push_str("BEGIN:VEVENT\r\n");
        replier(&format!("UID:{id}@neuradesk"), &mut s);
        replier(&format!("SUMMARY:{}", echapper(&e.titre)), &mut s);
        match e.heure {
            None => {
                replier(&format!("DTSTART;VALUE=DATE:{}", compact(e.debut)), &mut s);
                replier(&format!("DTEND;VALUE=DATE:{}", compact(e.fin.plus_jours(1))), &mut s);
            }
            Some(h) => {
                replier(&format!("DTSTART:{}", compact_heure(e.debut, h)), &mut s);
                replier(&format!("DTEND:{}", compact_heure(e.fin, e.heure_fin.unwrap_or(h))), &mut s);
            }
        }
        if !e.lieu.is_empty() {
            replier(&format!("LOCATION:{}", echapper(&e.lieu)), &mut s);
        }
        if !e.note.is_empty() {
            replier(&format!("DESCRIPTION:{}", echapper(&e.note)), &mut s);
        }
        if let Some(r) = e.repetition {
            let freq = match r.frequence {
                Frequence::Jour => "DAILY",
                Frequence::Semaine => "WEEKLY",
                Frequence::Mois => "MONTHLY",
                Frequence::An => "YEARLY",
            };
            let fin = r.jusqu.map(|j| format!(";UNTIL={}", compact(j))).unwrap_or_default();
            replier(&format!("RRULE:FREQ={freq};INTERVAL={}{fin}", r.pas), &mut s);
        }
        s.push_str("END:VEVENT\r\n");
    }
    s.push_str("END:VCALENDAR\r\n");
    s
}

/// Les lignes de contenu dépliées.
fn deplier(texte: &str) -> Vec<String> {
    let mut lignes: Vec<String> = Vec::new();
    for brute in texte.trim_start_matches('\u{feff}').lines() {
        if (brute.starts_with(' ') || brute.starts_with('\t')) && !lignes.is_empty() {
            if let Some(derniere) = lignes.last_mut() {
                derniere.push_str(&brute[1..]);
            }
        } else {
            lignes.push(brute.to_string());
        }
    }
    lignes
}

/// `(nom en majuscules, paramètres tels quels, valeur)`. Le `:` qui sépare la valeur est le premier
/// HORS guillemets : Outlook écrit des fuseaux comme `TZID="(UTC+01:00) Paris"`.
fn decouper(ligne: &str) -> Option<(String, &str, &str)> {
    let mut guillemets = false;
    let coupe = ligne.char_indices().find(|&(_, c)| {
        guillemets ^= c == '"';
        c == ':' && !guillemets
    })?.0;
    let (gauche, valeur) = (&ligne[..coupe], &ligne[coupe + 1..]);
    let (nom, params) = gauche.split_once(';').unwrap_or((gauche, ""));
    Some((nom.to_ascii_uppercase(), params, valeur))
}

/// La valeur de `TZID=` parmi les paramètres, sans ses guillemets.
fn tzid(params: &str) -> Option<&str> {
    params.split(';').find_map(|p| {
        let (cle, v) = p.split_once('=')?;
        cle.eq_ignore_ascii_case("TZID").then(|| v.trim_matches('"'))
    })
}

/// Lit une date-heure et la ramène à l'heure de `cible` si elle porte un fuseau.
fn lire_dans(valeur: &str, params: &str, cible: Option<&Fuseau>) -> Option<(Date, Option<u32>)> {
    let (date, minutes) = lire_date_heure(valeur)?;
    let converti = || {
        let origine = if valeur.trim().ends_with(['Z', 'z']) {
            Fuseau::nomme("Etc/UTC")?
        } else {
            Fuseau::nomme(tzid(params)?)?
        };
        let local = cible?.horloge(origine.utc(jours_depuis_epoque(date) * 1440 + i64::from(minutes?))?)?;
        Some((Date::depuis_jours(local.div_euclid(1440)), Some(local.rem_euclid(1440) as u32)))
    };
    Some(converti().unwrap_or((date, minutes)))
}

/// `AAAAMMJJ` ou `AAAAMMJJTHHMMSS[Z]` → (date, minutes depuis minuit si heure).
fn lire_date_heure(valeur: &str) -> Option<(Date, Option<u32>)> {
    let v = valeur.trim().trim_end_matches(['Z', 'z']);
    let (jour, heure) = match v.split_once('T') {
        Some((j, h)) => (j, Some(h)),
        None => (v, None),
    };
    if jour.len() != 8 || !jour.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let date = Date::nouvelle(jour[..4].parse().ok()?, jour[4..6].parse().ok()?, jour[6..8].parse().ok()?)?;
    let minutes = match heure {
        None => None,
        Some(h) => {
            if h.len() < 4 || !h.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let (hh, mm): (u32, u32) = (h[..2].parse().ok()?, h[2..4].parse().ok()?);
            if hh > 23 || mm > 59 {
                return None;
            }
            Some(hh * 60 + mm)
        }
    };
    Some((date, minutes))
}

fn lire_rrule(valeur: &str, cible: Option<&Fuseau>) -> Option<Repetition> {
    let mut frequence = None;
    let (mut pas, mut jusqu) = (1u32, None);
    for morceau in valeur.split(';') {
        let (cle, v) = morceau.split_once('=')?;
        match cle.to_ascii_uppercase().as_str() {
            "FREQ" => {
                frequence = Some(match v.to_ascii_uppercase().as_str() {
                    "DAILY" => Frequence::Jour,
                    "WEEKLY" => Frequence::Semaine,
                    "MONTHLY" => Frequence::Mois,
                    "YEARLY" => Frequence::An,
                    _ => return None,
                })
            }
            "INTERVAL" => pas = v.parse::<u32>().ok()?.clamp(1, 366),
            "UNTIL" => jusqu = lire_dans(v, "", cible).map(|(d, _)| d),
            // COUNT, BYDAY… : non gérés, la répétition simple est conservée sans eux.
            _ => {}
        }
    }
    Some(Repetition { frequence: frequence?, pas, jusqu })
}

/// Les événements d'un texte `.ics`. Un VEVENT illisible est ignoré (compté dans le 2ᵉ
/// résultat) ; au plus `EVENEMENTS_MAX` sont rendus.
pub fn importer(texte: &str) -> (Vec<Evenement>, usize) {
    importer_dans(texte, Fuseau::du_pc().as_ref())
}

/// `importer` avec le fuseau d'arrivée donné, pour que les essais ne dépendent pas de ce PC.
fn importer_dans(texte: &str, cible: Option<&Fuseau>) -> (Vec<Evenement>, usize) {
    let (mut evenements, mut ignores) = (Vec::new(), 0);
    let mut courant: Option<Vec<String>> = None;
    for ligne in deplier(texte) {
        let majuscule = ligne.trim().to_ascii_uppercase();
        if majuscule == "BEGIN:VEVENT" {
            courant = Some(Vec::new());
        } else if majuscule == "END:VEVENT" {
            if let Some(lignes) = courant.take() {
                match evenement_de(&lignes, cible) {
                    Some(e) if evenements.len() < EVENEMENTS_MAX => evenements.push(e),
                    _ => ignores += 1,
                }
            }
        } else if let Some(lignes) = courant.as_mut() {
            if lignes.len() < 200 {
                lignes.push(ligne);
            }
        }
    }
    (evenements, ignores)
}

fn evenement_de(lignes: &[String], cible: Option<&Fuseau>) -> Option<Evenement> {
    let (mut titre, mut lieu, mut note) = (String::new(), String::new(), String::new());
    let (mut debut, mut fin, mut repetition) = (None, None, None);
    for ligne in lignes {
        let Some((nom, params, valeur)) = decouper(ligne) else { continue };
        match nom.as_str() {
            "SUMMARY" => titre = desechapper(valeur),
            "LOCATION" => lieu = desechapper(valeur),
            "DESCRIPTION" => note = desechapper(valeur),
            "DTSTART" => debut = lire_dans(valeur, params, cible),
            "DTEND" => fin = lire_dans(valeur, params, cible),
            "RRULE" => repetition = lire_rrule(valeur, cible),
            _ => {}
        }
    }
    let (date_debut, heure) = debut?;
    let (date_fin, heure_fin) = match (fin, heure) {
        // Journée entière : DTEND exclusif → fin inclusive, jamais avant le début.
        (Some((d, None)), None) => (d.plus_jours(-1).max(date_debut), None),
        (Some((d, h)), Some(_)) => (d, h),
        _ => (date_debut, None),
    };
    let donnees = Evenement {
        titre: titre.trim().to_string(),
        debut: date_debut,
        heure,
        fin: date_fin,
        heure_fin,
        lieu,
        note,
        repetition,
        rappel: None,
    }
    .en_donnees();
    // Repasse par la validation commune (bornes de texte, fin ≥ début).
    Evenement::depuis_donnees(&Value::from(donnees))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(an: i32, mois: u32, jour: u32) -> Date {
        Date::nouvelle(an, mois, jour).unwrap()
    }

    fn e(titre: &str, debut: Date, heure: Option<u32>) -> Evenement {
        Evenement { titre: titre.into(), debut, heure, fin: debut, heure_fin: heure.map(|h| h + 60), lieu: String::new(), note: String::new(), repetition: None, rappel: None }
    }

    #[test]
    fn un_export_se_relit_a_l_identique() {
        let mut a = e("Dîner, chez Anna; 19h", d(2026, 12, 5), Some(19 * 60));
        a.lieu = "12 rue\\des Lilas".into();
        a.note = "Apporter:\nle dessert".into();
        a.repetition = Some(Repetition { frequence: Frequence::Mois, pas: 2, jusqu: Some(d(2027, 6, 1)) });
        let mut b = e("Vacances", d(2026, 12, 24), None);
        b.fin = d(2026, 12, 26);
        let texte = exporter(&[("a".repeat(32), a.clone()), ("b".repeat(32), b.clone())]);
        let (relus, ignores) = importer(&texte);
        assert_eq!(ignores, 0);
        assert_eq!(relus, vec![a, b]);
    }

    #[test]
    fn une_journee_entiere_a_un_dtend_exclusif() {
        let mut b = e("Vacances", d(2026, 12, 24), None);
        b.fin = d(2026, 12, 26);
        let texte = exporter(&[("b".repeat(32), b)]);
        assert!(texte.contains("DTEND;VALUE=DATE:20261227"));
    }

    #[test]
    fn les_lignes_longues_sont_repliees_et_depliees() {
        let long = "é".repeat(100);
        let texte = exporter(&[("a".repeat(32), e(&long, d(2026, 1, 1), None))]);
        assert!(texte.split("\r\n").all(|l| l.len() <= LIGNE_MAX));
        assert_eq!(importer(&texte).0[0].titre, long);
    }

    #[test]
    fn un_ics_etranger_est_lu() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Réunion\nDTSTART:20261210T093000Z\nDTEND:20261210T103000Z\nRRULE:FREQ=WEEKLY;COUNT=4;BYDAY=TH\nEND:VEVENT\nEND:VCALENDAR\n";
        let (liste, ignores) = importer_dans(ics, Fuseau::nomme("Europe/Paris").as_ref());
        assert_eq!(ignores, 0);
        assert_eq!(liste[0].heure, Some(10 * 60 + 30));
        assert_eq!(liste[0].heure_fin, Some(11 * 60 + 30));
        assert_eq!(liste[0].repetition.unwrap().frequence, Frequence::Semaine);
    }

    #[test]
    fn un_evenement_illisible_est_ignore_sans_arreter_les_autres() {
        let ics = "BEGIN:VEVENT\nSUMMARY:Sans date\nEND:VEVENT\nBEGIN:VEVENT\nSUMMARY:Date folle\nDTSTART:20269999\nEND:VEVENT\nBEGIN:VEVENT\nSUMMARY:Bon\nDTSTART;VALUE=DATE:20261201\nEND:VEVENT\n";
        let (liste, ignores) = importer(ics);
        assert_eq!((liste.len(), ignores), (1, 2));
        assert_eq!(liste[0].titre, "Bon");
    }

    #[test]
    fn un_fichier_hostile_ne_fait_pas_exploser_la_memoire() {
        let un = "BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261201\nEND:VEVENT\n";
        let (liste, ignores) = importer(&un.repeat(EVENEMENTS_MAX + 10));
        assert_eq!(liste.len(), EVENEMENTS_MAX);
        assert_eq!(ignores, 10);
        assert_eq!(importer("n'importe quoi\n\u{0}\u{1}").0.len(), 0);
    }

    fn importe_a_paris(lignes: &str) -> Evenement {
        let paris = Fuseau::nomme("Europe/Paris");
        let texte = format!("BEGIN:VEVENT\nSUMMARY:x\n{lignes}\nEND:VEVENT\n");
        importer_dans(&texte, paris.as_ref()).0.remove(0)
    }

    #[test]
    fn une_heure_utc_prend_le_decalage_de_sa_date() {
        let ete = importe_a_paris("DTSTART:20260715T120000Z\nDTEND:20260715T130000Z");
        assert_eq!((ete.heure, ete.heure_fin), (Some(14 * 60), Some(15 * 60)));
        let hiver = importe_a_paris("DTSTART:20260115T120000Z");
        assert_eq!(hiver.heure, Some(13 * 60));
    }

    #[test]
    fn le_jour_change_quand_la_conversion_passe_minuit() {
        let e = importe_a_paris("DTSTART:20261231T233000Z");
        assert_eq!((e.debut, e.heure), (d(2027, 1, 1), Some(30)));
    }

    #[test]
    fn un_fuseau_nomme_iana_ou_windows_est_converti() {
        for tz in ["TZID=America/New_York", "TZID=\"Eastern Standard Time\""] {
            let e = importe_a_paris(&format!("DTSTART;{tz}:20260715T090000"));
            assert_eq!(e.heure, Some(15 * 60), "{tz}");
        }
    }

    #[test]
    fn sans_fuseau_fuseau_inconnu_et_journee_entiere_ne_bougent_pas() {
        for ligne in ["DTSTART:20260715T090000", "DTSTART;TZID=\"(UTC+01:00) Ailleurs\":20260715T090000"] {
            assert_eq!(importe_a_paris(ligne).heure, Some(9 * 60), "{ligne}");
        }
        let journee = importe_a_paris("DTSTART;VALUE=DATE:20260715");
        assert_eq!((journee.debut, journee.heure), (d(2026, 7, 15), None));
    }

}
