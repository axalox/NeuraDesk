//! **LES PROCESSUS LES PLUS GOURMANDS, MINUTE PAR MINUTE** — ce que l'historique du moniteur ne
//! disait pas : « qui a fait monter la courbe à 3 h ? ». Un SEUL instantané par minute (voir
//! `moniteur_systeme::fil_de_mesure`) : la différence des temps processeur cumulés donne la
//! consommation moyenne de la minute écoulée. ⚠️ Un processus né ET mort dans la même minute manque.
//!
//! **UN FICHIER À PART**, `moniteur/processus.txt` : `historique.bin` ne change pas d'un octet.
//! Une ligne par minute, `instant<TAB>nom<TAB>cpu<TAB>nom<TAB>cpu…` — une ligne tronquée par un arrêt
//! brutal se perd seule. Gardé aussi longtemps que les courbes (`CONSERVATION_S`), sur cette machine.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::System::Threading::{GetActiveProcessorCount, ALL_PROCESSOR_GROUPS};

use crate::config;
use crate::win32::moniteur_systeme::CONSERVATION_S;
use crate::win32::moniteur_taches::{self, classer};

/// Combien de programmes on garde par minute.
pub const NB_GARDES: usize = 5;
/// Au-delà de cet écart (veille, fil retardé), la différence ne décrit plus « la minute ».
const ECART_MAX_S: u64 = 90;
const FICHIER: &str = "processus.txt";

#[derive(Clone, Debug, PartialEq)]
pub struct Releve {
    /// Le début de la minute (secondes Unix).
    pub instant_s: u32,
    /// `(programme, % de la machine)`, du plus au moins gourmand.
    pub programmes: Vec<(String, f32)>,
}

/// Ce que la page montre d'une portion de courbe.
#[derive(Clone, Debug, PartialEq)]
pub struct Resume {
    /// Combien de minutes enregistrées couvrent la portion.
    pub minutes: u32,
    /// `(programme, moyenne sur ces minutes, plus forte minute)`.
    pub programmes: Vec<(String, f32, f32)>,
}

/// PURE.
pub fn encoder(releve: &Releve) -> String {
    let mut ligne = releve.instant_s.to_string();
    for (nom, cpu) in &releve.programmes {
        let nom: String = nom.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        ligne.push_str(&format!("\t{nom}\t{cpu:.1}"));
    }
    ligne.push('\n');
    ligne
}

/// PURE : les lignes illisibles sont ignorées ; le désordre (horloge reculée) est trié.
pub fn decoder(texte: &str) -> Vec<Releve> {
    let mut releves: Vec<Releve> = texte
        .split_inclusive('\n')
        // La dernière ligne sans saut est une écriture interrompue.
        .filter_map(|l| l.strip_suffix('\n'))
        .filter_map(|ligne| {
            let mut champs = ligne.trim_end_matches('\r').split('\t');
            let instant_s = champs.next()?.parse().ok()?;
            let reste: Vec<&str> = champs.collect();
            let programmes = reste
                .chunks_exact(2)
                .filter_map(|c| c[1].parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| (c[0].to_string(), v)))
                .collect();
            Some(Releve { instant_s, programmes })
        })
        .collect();
    releves.sort_by_key(|r| r.instant_s);
    releves
}

/// PURE : les minutes qui recouvrent `[debut_s, fin_s[`. Un programme absent des cinq premiers d'une
/// minute y compte pour zéro : la moyenne est donc un PLANCHER.
pub fn resumer(releves: &[Releve], debut_s: u32, fin_s: u32) -> Resume {
    let mut cumul: HashMap<&str, (f32, f32)> = HashMap::new();
    let mut minutes = 0u32;
    for r in releves.iter().filter(|r| r.instant_s.saturating_add(60) > debut_s && r.instant_s < fin_s) {
        minutes += 1;
        for (nom, cpu) in &r.programmes {
            let c = cumul.entry(nom.as_str()).or_insert((0.0, 0.0));
            c.0 += cpu;
            c.1 = c.1.max(*cpu);
        }
    }
    let mut programmes: Vec<(String, f32, f32)> =
        cumul.into_iter().map(|(nom, (somme, max))| (nom.to_string(), somme / minutes as f32, max)).collect();
    programmes.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    programmes.truncate(NB_GARDES);
    Resume { minutes, programmes }
}

/// PURE : `(exécutable, % de la machine)` entre deux instantanés `(pid, exe, création, temps)`. Un
/// processus né depuis le précédent (`avant_ft`, en FILETIME) compte pour tout son temps.
pub fn consommations(
    avant: &HashMap<u32, (u64, u64)>,
    avant_ft: u64,
    liste: &[(u32, String, u64, u64)],
    capacite: f64,
) -> Vec<(String, f32)> {
    if capacite <= 0.0 {
        return Vec::new();
    }
    liste
        .iter()
        .filter_map(|(pid, exe, creation, temps)| {
            let reference = match avant.get(pid).filter(|(c, _)| c == creation) {
                Some(&(_, t)) => t,
                None if *creation >= avant_ft => 0,
                None => return None,
            };
            let cpu = (temps.saturating_sub(reference) as f64 * 100.0 / capacite).min(100.0) as f32;
            Some((exe.clone(), cpu))
        })
        .collect()
}

/// L'instant présent en FILETIME (centaines de ns depuis 1601), l'unité des heures de création.
fn maintenant_ft() -> u64 {
    const DE_1601_A_1970: u64 = 116_444_736_000_000_000;
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| (d.as_nanos() / 100) as u64 + DE_1601_A_1970).unwrap_or(0)
}

/// Garde l'instantané précédent.
#[derive(Default)]
pub struct Releveur {
    precedents: HashMap<u32, (u64, u64)>,
    quand: Option<(Instant, u64)>,
}

impl Releveur {
    /// Les programmes les plus gourmands depuis l'appel précédent — vide au premier, ou après un
    /// trop long écart.
    pub fn relever(&mut self) -> Vec<(String, f32)> {
        let maintenant = (Instant::now(), maintenant_ft());
        let liste = moniteur_taches::instantane();
        let precedents = std::mem::take(&mut self.precedents);
        self.precedents = liste.iter().map(|(pid, _, creation, temps)| (*pid, (*creation, *temps))).collect();
        let avant = self.quand.replace(maintenant);
        let Some((quand, avant_ft)) = avant.filter(|(q, _)| q.elapsed().as_secs() <= ECART_MAX_S) else {
            return Vec::new();
        };
        // SAFETY : sans argument pointeur.
        let coeurs = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1);
        let capacite = quand.elapsed().as_nanos() as f64 / 100.0 * f64::from(coeurs);
        classer(consommations(&precedents, avant_ft, &liste, capacite), NB_GARDES)
            .into_iter()
            .filter(|t| t.cpu >= 0.05)
            .map(|t| (t.nom, t.cpu))
            .collect()
    }
}

fn chemin() -> Option<PathBuf> {
    Some(config::config_path("moniteur")?.join(FICHIER))
}

pub fn ajouter(releve: &Releve) {
    let Some(chemin) = chemin() else { return };
    if let Some(dossier) = chemin.parent() {
        let _ = std::fs::create_dir_all(dossier);
    }
    let ecrit = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&chemin)
        .and_then(|mut f| f.write_all(encoder(releve).as_bytes()));
    if let Err(e) = ecrit {
        crate::diag!("[moniteur] écriture des programmes impossible : {e}");
    }
}

pub fn relire() -> Vec<Releve> {
    chemin().and_then(|c| std::fs::read(c).ok()).map(|o| decoder(&String::from_utf8_lossy(&o))).unwrap_or_default()
}

/// Au démarrage : oublie ce qui a dépassé la conservation (et une ligne interrompue).
pub fn elaguer(maintenant_s: u32) {
    let Some(chemin) = chemin() else { return };
    let Ok(octets) = std::fs::read(&chemin) else { return };
    let limite = maintenant_s.saturating_sub(CONSERVATION_S);
    let contenu: String =
        decoder(&String::from_utf8_lossy(&octets)).iter().filter(|r| r.instant_s >= limite).map(encoder).collect();
    if contenu.len() == octets.len() {
        return;
    }
    let temporaire = chemin.with_extension("txt.tmp");
    let reecrit = std::fs::write(&temporaire, contenu).and_then(|()| std::fs::rename(&temporaire, &chemin));
    if let Err(e) = reecrit {
        let _ = std::fs::remove_file(&temporaire);
        crate::diag!("[moniteur] élagage des programmes impossible : {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(instant_s: u32, programmes: &[(&str, f32)]) -> Releve {
        Releve { instant_s, programmes: programmes.iter().map(|(n, c)| (n.to_string(), *c)).collect() }
    }

    #[test]
    fn une_minute_fait_l_aller_retour_et_une_ligne_interrompue_se_perd_seule() {
        let a = r(60, &[("chrome", 12.5), ("Mon Programme é", 3.0)]);
        let b = r(120, &[]);
        let texte = format!("{}{}", encoder(&b), encoder(&a));
        assert_eq!(decoder(&texte), [a.clone(), b.clone()], "triées");
        assert_eq!(decoder(&(texte.clone() + "180\tcode\t4")), [a, b], "sans saut final : écriture interrompue");
        assert_eq!(decoder("abc\n60\tx\tNaN\n"), [r(60, &[])], "illisible et non fini ignorés");
        assert_eq!(encoder(&r(1, &[("a\tb\n", 1.0)])), "1\ta b \t1.0\n");
    }

    #[test]
    fn une_portion_de_courbe_moyenne_les_minutes_qu_elle_touche() {
        let releves = [r(0, &[("a", 50.0)]), r(60, &[("a", 10.0), ("b", 30.0)]), r(120, &[("b", 2.0)]), r(180, &[("c", 90.0)])];
        let resume = resumer(&releves, 90, 180);
        assert_eq!(resume.minutes, 2, "les minutes 60 et 120");
        assert_eq!(resume.programmes, [("b".to_string(), 16.0, 30.0), ("a".to_string(), 5.0, 10.0)]);
        assert_eq!(resumer(&releves, 1000, 2000), Resume { minutes: 0, programmes: vec![] });
    }

    #[test]
    fn un_processus_ne_dans_la_minute_compte_et_un_inconnu_ancien_non() {
        let avant = HashMap::from([(1, (10, 100))]);
        let liste = [(1, "a".to_string(), 10, 300), (2, "neuf".to_string(), 600, 100), (3, "ancien".to_string(), 20, 900)];
        assert_eq!(consommations(&avant, 500, &liste, 1000.0), [("a".to_string(), 20.0), ("neuf".to_string(), 10.0)]);
        assert!(consommations(&avant, 500, &liste, 0.0).is_empty());
    }

    /// Le coût du relevé permanent sur cette machine.
    #[test]
    #[ignore = "sonde : mesure le coût d'un instantané"]
    fn sonde_le_cout_du_releve() {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let processeur = || {
            let (mut c, mut f, mut n, mut u) = Default::default();
            // SAFETY : pseudo-descripteur du processus courant.
            unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut f, &mut n, &mut u).unwrap() };
            let en = |t: windows::Win32::Foundation::FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
            en(n) + en(u)
        };
        let mut releveur = Releveur::default();
        releveur.relever();
        const FOIS: u32 = 60;
        let (avant, debut) = (processeur(), Instant::now());
        let mut dernier = Vec::new();
        for _ in 0..FOIS {
            dernier = releveur.relever();
        }
        println!(
            "{} processus ; par relevé : {:.1} ms écoulées, {:.1} ms de processeur ; {dernier:?}",
            moniteur_taches::instantane().len(),
            debut.elapsed().as_secs_f64() * 1000.0 / f64::from(FOIS),
            (processeur() - avant) as f64 / 10_000.0 / f64::from(FOIS),
        );
    }
}
