//! La lecture à voix haute — l'hôte et le sous-processus de synthèse.
//!
//! **FACULTATIVE, NON INSTALLÉE PAR DÉFAUT** (décision de l'utilisateur,
//! 2026-12-03) : tant que l'utilisateur n'a pas demandé l'installation dans les
//! Réglages, rien de ce module ne touche le disque ni ne lance de processus, et
//! `neuradesk.exe` ne dépend d'AUCUNE DLL de synthèse (voir `tts_moteur`).
//!
//! ## Architecture (étape 1)
//!
//! ```text
//!  application ──stdin: une requête JSON par ligne──▶ neuradesk.exe --tts-worker
//!       ▲                                                   │ charge sherpa-onnx
//!       └──stdout: une réponse JSON par ligne◀──────────────┘ garde 2 voix en mémoire
//!       │          l'audio passe par un FICHIER f32 (pas par stdout : une
//!       │          bibliothèque native qui écrit sur stdout corromprait le flux)
//!       └─▶ `tts_lecteur` joue le tampon sur les sorties choisies
//! ```
//!
//! Le sous-processus reste vivant entre deux lectures : charger une voix coûte
//! ~1 s (mesuré, Piper `fr_FR-siwis-medium` int8), la synthèse elle-même tourne
//! à ~0,1× le temps réel sur CPU.
//!
//! ## Disposition sur le disque
//!
//! `%LOCALAPPDATA%\NeuraDesk\tts\` (ou `NEURADESK_TTS_DIR`, pour les essais) :
//! `moteur\` (les DLL, ~18 Mo installés) et `voix\<id>\` (une voix Piper, ~20 Mo).

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

use super::tts_moteur::{Audio, Moteur, DLL_MOTEUR};

/// Le drapeau du sous-processus de synthèse : `neuradesk.exe --tts-worker <moteur>`.
pub const DRAPEAU_WORKER: &str = "--tts-worker";

/// Le mode de diagnostic : `--tts-dire <id_voix> <texte> [id_sortie…]`.
pub const DRAPEAU_DIRE: &str = "--tts-dire";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Variable d'environnement qui remplace le dossier d'installation (essais).
pub const VARIABLE_DOSSIER: &str = "NEURADESK_TTS_DIR";

// ─── LES CHEMINS ─────────────────────────────────────────────────────────────

/// Le dossier d'installation de la synthèse, qu'il existe ou non.
pub fn dossier_tts() -> Option<PathBuf> {
    if let Some(dossier) = std::env::var_os(VARIABLE_DOSSIER).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dossier));
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("NeuraDesk").join("tts"))
}

pub fn dossier_moteur(base: &Path) -> PathBuf {
    base.join("moteur")
}

/// Le dossier d'une voix. L'identifiant vient du catalogue (jamais d'une saisie
/// libre), mais on refuse quand même tout ce qui sortirait du dossier `voix\`.
pub fn dossier_voix(base: &Path, id: &str) -> Option<PathBuf> {
    let valide = !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !id.starts_with('.');
    valide.then(|| base.join("voix").join(id))
}

/// Le moteur est-il installé ? (la DLL de l'API C est là)
pub fn moteur_installe(base: &Path) -> bool {
    dossier_moteur(base).join(DLL_MOTEUR).is_file()
}

// ─── LE PROTOCOLE ────────────────────────────────────────────────────────────

/// Une demande de synthèse.
#[derive(Debug, PartialEq)]
pub struct Requete {
    pub voix: PathBuf,
    pub texte: String,
    pub vitesse: f32,
    pub sid: i32,
    /// Le fichier où le sous-processus écrit les échantillons (f32 petit-boutiste).
    pub sortie: PathBuf,
}

pub fn ligne_requete(r: &Requete) -> String {
    json!({
        "cmd": "dire",
        "voix": r.voix.to_string_lossy(),
        "texte": r.texte,
        "vitesse": r.vitesse,
        "sid": r.sid,
        "sortie": r.sortie.to_string_lossy(),
    })
    .to_string()
}

/// `Ok(None)` pour la demande d'arrêt.
pub fn analyser_requete(ligne: &str) -> Result<Option<Requete>, String> {
    let v: Value = serde_json::from_str(ligne).map_err(|e| format!("requête illisible : {e}"))?;
    match v.get("cmd").and_then(Value::as_str) {
        Some("quitter") => Ok(None),
        Some("dire") => {
            let texte = |cle: &str| v.get(cle).and_then(Value::as_str).map(str::to_owned);
            Ok(Some(Requete {
                voix: texte("voix").ok_or("requête sans voix")?.into(),
                texte: texte("texte").ok_or("requête sans texte")?,
                vitesse: v.get("vitesse").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                sid: v.get("sid").and_then(Value::as_i64).unwrap_or(0) as i32,
                sortie: texte("sortie").ok_or("requête sans sortie")?.into(),
            }))
        }
        _ => Err("commande inconnue".into()),
    }
}

pub fn ligne_reponse_ok(hz: u32, echantillons: usize) -> String {
    json!({ "ok": true, "hz": hz, "n": echantillons }).to_string()
}

pub fn ligne_reponse_erreur(message: &str) -> String {
    json!({ "ok": false, "erreur": message }).to_string()
}

/// `Some` seulement pour une ligne qui est bien UNE RÉPONSE (objet JSON avec
/// `ok`) : toute autre ligne — une bibliothèque native qui bavarde sur stdout —
/// est ignorée par l'appelant.
pub fn analyser_reponse(ligne: &str) -> Option<Result<(u32, usize), String>> {
    let v: Value = serde_json::from_str(ligne.trim()).ok()?;
    let ok = v.get("ok")?.as_bool()?;
    if !ok {
        let message = v.get("erreur").and_then(Value::as_str).unwrap_or("erreur inconnue");
        return Some(Err(message.to_owned()));
    }
    let hz = v.get("hz").and_then(Value::as_u64)? as u32;
    let n = v.get("n").and_then(Value::as_u64)? as usize;
    Some(Ok((hz, n)))
}

pub fn ecrire_echantillons(chemin: &Path, echantillons: &[f32]) -> std::io::Result<()> {
    let mut octets = Vec::with_capacity(echantillons.len() * 4);
    for e in echantillons {
        octets.extend_from_slice(&e.to_le_bytes());
    }
    std::fs::write(chemin, octets)
}

pub fn lire_echantillons(chemin: &Path) -> std::io::Result<Vec<f32>> {
    let octets = std::fs::read(chemin)?;
    Ok(octets.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

// ─── LE SOUS-PROCESSUS ───────────────────────────────────────────────────────

/// À appeler EN TÊTE de `main()` : si le processus a été lancé en
/// `--tts-worker`, il sert les requêtes puis SORT, sans jamais revenir.
pub fn executer_si_demande() {
    let arguments: Vec<_> = std::env::args_os().collect();
    let code = match arguments.get(1).and_then(|a| a.to_str()) {
        Some(DRAPEAU_WORKER) => match arguments.get(2) {
            Some(moteur) => servir(Path::new(moteur)),
            None => 2,
        },
        Some(DRAPEAU_DIRE) => {
            let texte = |i: usize| arguments.get(i).and_then(|a| a.to_str()).map(str::to_owned);
            match (texte(2), texte(3)) {
                (Some(voix), Some(phrase)) => {
                    let sorties: Vec<String> = (4..arguments.len()).filter_map(texte).collect();
                    dire_en_ligne_de_commande(&voix, &phrase, &sorties)
                }
                _ => 2,
            }
        }
        _ => return,
    };
    std::process::exit(code);
}

/// `neuradesk.exe --tts-dire <id_voix> <texte> [id_sortie…]` — DIAGNOSTIC : passe
/// par tout le chemin (hôte, sous-processus, lecteur) et affiche les mesures.
fn dire_en_ligne_de_commande(voix: &str, texte: &str, sorties: &[String]) -> i32 {
    let Some(base) = dossier_tts() else { return 2 };
    let debut = std::time::Instant::now();
    let resultat = Synthetiseur::demarrer(&base).and_then(|mut s| {
        let a = s.synthetiser(voix, texte, 1.0, 0)?;
        let premiere = debut.elapsed();
        let b = s.synthetiser(voix, texte, 1.0, 0)?;
        Ok((a, premiere, debut.elapsed() - premiere, b.echantillons.len()))
    });
    match resultat {
        Ok((audio, premiere, seconde, n_seconde)) => {
            println!(
                "ok : {} échantillons à {} Hz ; 1re {premiere:?}, 2e {seconde:?} ({n_seconde} échantillons)",
                audio.echantillons.len(),
                audio.hz
            );
            let bilan = super::tts_lecteur::jouer(sorties, &audio.echantillons, audio.hz).attendre();
            for e in &bilan.erreurs {
                println!("lecture : {e}");
            }
            println!("sorties demandées : {} ; replis sur la sortie par défaut : {}", sorties.len(), bilan.replis);
            i32::from(!bilan.erreurs.is_empty())
        }
        Err(e) => {
            println!("échec : {e}");
            1
        }
    }
}

fn repondre(ligne: &str) {
    let mut sortie = std::io::stdout().lock();
    let _ = writeln!(sortie, "{ligne}");
    let _ = sortie.flush();
}

/// Sert les requêtes de l'entrée standard jusqu'à `quitter` ou sa fermeture
/// (l'application est partie : on part avec elle).
fn servir(dossier_moteur: &Path) -> i32 {
    let mut moteur = match Moteur::charger(dossier_moteur) {
        Ok(m) => m,
        Err(e) => {
            repondre(&ligne_reponse_erreur(&e));
            return 1;
        }
    };
    for ligne in std::io::stdin().lock().lines() {
        let Ok(ligne) = ligne else { break };
        if ligne.trim().is_empty() {
            continue;
        }
        let requete = match analyser_requete(&ligne) {
            Ok(Some(r)) => r,
            Ok(None) => break,
            Err(e) => {
                repondre(&ligne_reponse_erreur(&e));
                continue;
            }
        };
        let resultat = moteur
            .synthetiser(&requete.voix, &requete.texte, requete.vitesse, requete.sid)
            .and_then(|audio| {
                ecrire_echantillons(&requete.sortie, &audio.echantillons)
                    .map(|()| (audio.hz, audio.echantillons.len()))
                    .map_err(|e| format!("écriture de l'audio : {e}"))
            });
        repondre(&match resultat {
            Ok((hz, n)) => ligne_reponse_ok(hz, n),
            Err(e) => ligne_reponse_erreur(&e),
        });
    }
    0
}

// ─── L'HÔTE ──────────────────────────────────────────────────────────────────

/// Le sous-processus de synthèse, vu de l'application. **BLOQUANT** : à utiliser
/// depuis un fil dédié, jamais depuis le fil de rendu.
pub struct Synthetiseur {
    enfant: Child,
    entree: ChildStdin,
    sortie: BufReader<ChildStdout>,
    base: PathBuf,
    compteur: u32,
}

impl Synthetiseur {
    pub fn demarrer(base: &Path) -> Result<Synthetiseur, String> {
        if !moteur_installe(base) {
            return Err("la synthèse vocale n'est pas installée".into());
        }
        let exe = std::env::current_exe().map_err(|e| format!("exécutable introuvable : {e}"))?;
        let mut enfant = Command::new(exe)
            .arg(DRAPEAU_WORKER)
            .arg(dossier_moteur(base))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("lancement du moteur : {e}"))?;
        let entree = enfant.stdin.take().ok_or("entrée du moteur indisponible")?;
        let sortie = BufReader::new(enfant.stdout.take().ok_or("sortie du moteur indisponible")?);
        let temp = base.join("tmp");
        std::fs::create_dir_all(&temp).map_err(|e| format!("dossier temporaire : {e}"))?;
        Ok(Synthetiseur { enfant, entree, sortie, base: base.to_path_buf(), compteur: 0 })
    }

    /// Synthétise `texte` avec la voix `id_voix` (une entrée du catalogue).
    pub fn synthetiser(&mut self, id_voix: &str, texte: &str, vitesse: f32, sid: i32) -> Result<Audio, String> {
        let voix = dossier_voix(&self.base, id_voix).ok_or("identifiant de voix invalide")?;
        self.compteur = self.compteur.wrapping_add(1);
        let fichier = self.base.join("tmp").join(format!("sortie-{}-{}.f32", std::process::id(), self.compteur));
        let requete = Requete { voix, texte: texte.to_owned(), vitesse, sid, sortie: fichier.clone() };
        writeln!(self.entree, "{}", ligne_requete(&requete))
            .and_then(|()| self.entree.flush())
            .map_err(|e| format!("le moteur ne répond plus : {e}"))?;
        let (hz, n) = self.lire_reponse()?;
        let echantillons = lire_echantillons(&fichier).map_err(|e| format!("audio illisible : {e}"));
        let _ = std::fs::remove_file(&fichier);
        let echantillons = echantillons?;
        if echantillons.len() != n {
            return Err(format!("audio tronqué : {} échantillons sur {n}", echantillons.len()));
        }
        Ok(Audio { echantillons, hz })
    }

    fn lire_reponse(&mut self) -> Result<(u32, usize), String> {
        let mut ligne = String::new();
        loop {
            ligne.clear();
            match self.sortie.read_line(&mut ligne) {
                Ok(0) | Err(_) => return Err("le moteur s'est arrêté".into()),
                Ok(_) => {}
            }
            if let Some(reponse) = analyser_reponse(&ligne) {
                return reponse;
            }
        }
    }
}

impl Drop for Synthetiseur {
    fn drop(&mut self) {
        let _ = writeln!(self.entree, "{}", json!({ "cmd": "quitter" }));
        let _ = self.entree.flush();
        // Pas d'attente : si le moteur est bloqué dans onnxruntime, on le tue.
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_requete_fait_l_aller_retour_avec_accents_et_guillemets() {
        let r = Requete {
            voix: PathBuf::from(r"C:\tts\voix\fr_FR-siwis-medium"),
            texte: "Il a dit « bonjour »\net \"salut\" à tous".into(),
            vitesse: 1.25,
            sid: 3,
            sortie: PathBuf::from(r"C:\tts\tmp\sortie.f32"),
        };
        let ligne = ligne_requete(&r);
        assert!(!ligne.contains('\n'), "une requête doit tenir sur UNE ligne : {ligne}");
        assert_eq!(analyser_requete(&ligne).unwrap(), Some(r));
    }

    #[test]
    fn quitter_est_reconnu_et_une_commande_inconnue_refusee() {
        assert_eq!(analyser_requete(r#"{"cmd":"quitter"}"#).unwrap(), None);
        assert!(analyser_requete(r#"{"cmd":"danser"}"#).is_err());
        assert!(analyser_requete("pas du json").is_err());
        assert!(analyser_requete(r#"{"cmd":"dire","voix":"v"}"#).is_err());
    }

    #[test]
    fn la_reponse_ok_et_l_erreur_sont_relues() {
        assert_eq!(analyser_reponse(&ligne_reponse_ok(22050, 128_000)), Some(Ok((22050, 128_000))));
        assert_eq!(analyser_reponse(&ligne_reponse_erreur("boum")), Some(Err("boum".to_string())));
    }

    #[test]
    fn une_ligne_parasite_n_est_pas_une_reponse() {
        // Une bibliothèque native qui bavarde sur stdout ne doit pas casser le flux.
        assert_eq!(analyser_reponse("onnxruntime: loading model"), None);
        assert_eq!(analyser_reponse(r#"{"message":"autre chose"}"#), None);
        assert_eq!(analyser_reponse(""), None);
    }

    #[test]
    fn les_echantillons_font_l_aller_retour_par_fichier() {
        let chemin = std::env::temp_dir().join(format!("nd-tts-f32-{}.bin", std::process::id()));
        let source = [0.0, 0.5, -0.5, 1.0, -1.0, 0.123456];
        ecrire_echantillons(&chemin, &source).unwrap();
        assert_eq!(lire_echantillons(&chemin).unwrap(), source);
        let _ = std::fs::remove_file(&chemin);
    }

    #[test]
    fn un_identifiant_de_voix_ne_sort_jamais_du_dossier_des_voix() {
        let base = Path::new(r"C:\tts");
        assert!(dossier_voix(base, "fr_FR-siwis-medium").is_some());
        for mauvais in ["", "..", "../x", r"..\x", "a/b", r"a\b", ".cache", "voix:flux", "é"] {
            assert!(dossier_voix(base, mauvais).is_none(), "{mauvais:?} aurait dû être refusé");
        }
    }

    #[test]
    fn le_moteur_n_est_installe_que_si_la_dll_est_la() {
        let base = std::env::temp_dir().join(format!("nd-tts-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert!(!moteur_installe(&base));
        std::fs::create_dir_all(dossier_moteur(&base)).unwrap();
        assert!(!moteur_installe(&base), "un dossier vide n'est pas un moteur");
        std::fs::write(dossier_moteur(&base).join(DLL_MOTEUR), b"x").unwrap();
        assert!(moteur_installe(&base));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn demarrer_refuse_quand_rien_n_est_installe() {
        let base = std::env::temp_dir().join("nd-tts-rien-installe");
        let erreur = Synthetiseur::demarrer(&base).err().expect("doit refuser");
        assert!(erreur.contains("pas installée"), "{erreur}");
    }
}
