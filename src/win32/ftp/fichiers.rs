//! ⭐ **Les opérations fichier du client FTP** — portage direct de
//! [`crate::win32::ssh::fichiers`](crate::win32::ssh::fichiers), mêmes messages,
//! mêmes garde-fous. La différence de fond vient du protocole : FTP n'a ni
//! `try_exists` ni `chmod`, et pas de `lstat`.
//!
//! - **TYPE détecté par SIZE puis listage** : `SIZE` réussi ⇒ fichier ; sinon le
//!   dossier est listé — les deux échouent ⇒ l'entrée n'existe pas (⚠️ certains
//!   serveurs refusent SIZE même sur un fichier : le repli par listage les
//!   rattrape). Un dossier se télécharge par ses enfants, PAS par RETR.
//! - ⛔ **Jamais de lien suivi** : un lien signalé par le listage est supprimé
//!   lui-même (`DELE`), jamais descendu ; les liens des sous-dossiers sont
//!   filtrés À L'EXPANSION — la pile de téléchargement n'en contient jamais.
//! - **Refus d'écrasement** : `SIZE` sur la destination avant l'envoi (pas
//!   d'`EXCLUDE` comme sur SFTP — le contrôle est ici, best effort).

use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use suppaftp::list::ListParser;
use suppaftp::tokio::{ImplAsyncFtpStream, TokioTlsStream};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::{
    emettre, texte_erreur, EntreeFtp, Evenement, Reponse, Requete, CADENCE_PROGRES, MORCEAU,
};

/// **UNE REQUÊTE, UNE RÉPONSE** — jamais de `Err` : la page reçoit toujours un
/// [`Reponse`], et un échec voyage dans `Reponse::Erreur`.
pub(super) async fn traiter<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    requete: Requete,
) -> Reponse {
    let resultat = match requete {
        Requete::Lister { chemin } => lister(ftp, chemin).await,
        Requete::Telecharger { distants, dossier_local } => {
            telecharger(ftp, onglet, distants, dossier_local).await
        }
        Requete::Televerser { locaux, dossier_distant } => {
            televerser(ftp, onglet, locaux, dossier_distant).await
        }
        Requete::CreerDossier { dossier, nom } => creer_dossier(ftp, dossier, nom).await,
        Requete::Renommer { chemin, nom } => renommer(ftp, chemin, nom).await,
        Requete::Supprimer { chemins } => supprimer(ftp, chemins).await,
    };
    resultat.unwrap_or_else(|message| Reponse::Erreur { message })
}

fn fait(message: String) -> Reponse {
    Reponse::Fait { message, erreurs: Vec::new() }
}

/// Combine un dossier et un nom en chemin DISTANT (les chemins FTP sont
/// toujours `/`-séparés, quel que soit le serveur).
fn joindre(dossier: &str, nom: &str) -> String {
    if dossier.ends_with('/') {
        format!("{dossier}{nom}")
    } else {
        format!("{dossier}/{nom}")
    }
}

/// Le dossier parent d'un chemin distant (`/a/b` → `/a`, `/a` → `/`).
fn parent(chemin: &str) -> &str {
    match chemin.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((dossier, _)) => dossier,
    }
}

/// Le dernier élément d'un chemin distant (`/a/b` → `b`).
fn dernier(chemin: &str) -> &str {
    chemin.trim_end_matches('/').rsplit('/').next().unwrap_or(chemin)
}

/// Un nom SAISI par l'utilisateur est un seul élément — pas un chemin.
pub fn nom_distant(nom: &str) -> Result<&str, String> {
    let nom = nom.trim();
    if nom.is_empty() || nom == "." || nom == ".." {
        return Err("Nom invalide.".to_string());
    }
    if nom.contains('/') || nom.contains('\0') {
        return Err("Un nom ne peut pas contenir « / ».".to_string());
    }
    Ok(nom)
}

/// ⭐ **UN NOM DE SERVEUR DEVIENT UN NOM WINDOWS SÛR** — un serveur malveillant
/// peut nommer un fichier `..\..\x` ou `con.txt` : le nom assaini ne peut pas
/// s'échapper du dossier choisi. `None` = aucun nom utilisable.
fn nom_local(nom: &str) -> Option<String> {
    let assaini: String = nom
        .chars()
        .map(|c| if c < ' ' || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let assaini = assaini.trim_end_matches(['.', ' ']);
    if assaini.is_empty() {
        return None;
    }
    // Noms réservés DOS : CON, PRN, AUX, NUL, COM1… — on préfixe d'un `_`.
    let base = assaini.split('.').next().unwrap_or(assaini).to_uppercase();
    let reserve = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit());
    if reserve {
        Some(format!("_{assaini}"))
    } else {
        Some(assaini.to_string())
    }
}

/// **LA PREMIÈRE PLACE LIBRE** dans le dossier local — numérotation `(1)`,
/// `(2)`… si le nom est déjà pris.
fn libre(dossier: &Path, nom: &str) -> PathBuf {
    let candidat = dossier.join(nom);
    if !candidat.exists() {
        return candidat;
    }
    let (base, extension) = match nom.rsplit_once('.') {
        Some((base, extension)) if !base.is_empty() => (base, format!(".{extension}")),
        _ => (nom, String::new()),
    };
    (1..)
        .map(|n| dossier.join(format!("{base} ({n}){extension}")))
        .find(|candidat| !candidat.exists())
        .unwrap_or(candidat)
}

/// **LE CONTENU D'UN DOSSIER, MLSD D'ABORD PUIS LIST** — chaque format de ligne
/// est essayé (MLSD, POSIX, DOS) ; une ligne illisible est SAUTÉE, pas refusée :
/// une liste incomplète vaut mieux qu'un refus.
async fn entrees_du_dossier<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    chemin: &str,
) -> Result<Vec<EntreeFtp>, String> {
    // ⛔ Le format dépend de la commande : une ligne POSIX passe pour du MLSD
    // (le nom serait toute la ligne), donc on n'essaie MLSD que sur du MLSD.
    let (lignes, via_mlsd) = match ftp.mlsd(Some(chemin)).await {
        Ok(lignes) => (lignes, true),
        Err(_) => {
            let lignes = ftp.list(Some(chemin)).await.map_err(texte_erreur).map_err(|message| {
                format!("Impossible de lister {chemin} : {message}")
            })?;
            (lignes, false)
        }
    };
    let mut entrees = Vec::new();
    for ligne in &lignes {
        let fichier = if via_mlsd {
            ListParser::parse_mlsd(ligne).ok()
        } else {
            ListParser::parse_posix(ligne).or_else(|_| ListParser::parse_dos(ligne)).ok()
        };
        let Some(fichier) = fichier else { continue };
        let nom = fichier.name();
        if nom == "." || nom == ".." {
            continue;
        }
        let modifie = fichier
            .modified()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entrees.push(EntreeFtp {
            nom: nom.to_string(),
            dossier: fichier.is_directory(),
            lien: fichier.is_symlink(),
            taille: fichier.size() as u64,
            modifie: modifie.min(u32::MAX as u64) as u32,
        });
    }
    // Dossiers d'abord, puis par nom sans casse — l'ordre de tout gestionnaire.
    entrees.sort_by(|a, b| b.dossier.cmp(&a.dossier).then_with(|| a.nom.to_lowercase().cmp(&b.nom.to_lowercase())));
    Ok(entrees)
}

/// `Lister` — un chemin vide demande le dossier courant (`PWD`, repli `.`).
async fn lister<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    chemin: String,
) -> Result<Reponse, String> {
    let chemin = if chemin.is_empty() {
        ftp.pwd().await.unwrap_or_else(|_| ".".to_string())
    } else {
        chemin
    };
    let entrees = entrees_du_dossier(ftp, &chemin).await?;
    Ok(Reponse::Liste { chemin, entrees })
}

/// Copie un flux vers un autre par morceaux, en annonçant l'avancement toutes
/// les [`CADENCE_PROGRES`]. ⚠️ Contrairement au portage SSH, PAS de `shutdown`
/// ici : c'est l'appelant qui termine le transfert (`finish`), qui lit la
/// réponse du serveur.
async fn copier<L: AsyncRead + Unpin, E: AsyncWrite + Unpin>(
    onglet: u32,
    nom: &str,
    total: u64,
    lecture: &mut L,
    ecriture: &mut E,
) -> std::io::Result<()> {
    let mut tampon = vec![0u8; MORCEAU];
    let mut fait = 0u64;
    let mut annonce = Instant::now();
    while let Ok(lu) = lecture.read(&mut tampon).await {
        if lu == 0 {
            break;
        }
        ecriture.write_all(&tampon[..lu]).await?;
        fait += lu as u64;
        if annonce.elapsed() >= CADENCE_PROGRES {
            annonce = Instant::now();
            emettre(Evenement::Ftp {
                onglet,
                reponse: Reponse::Progres { nom: nom.to_string(), fait, total },
            });
        }
    }
    Ok(())
}

fn pluriel(nombre: usize, mot: &str) -> String {
    format!("{nombre} {mot}{}", if nombre > 1 { "s" } else { "" })
}

/// Ce que devient une entrée pendant le téléchargement : un fichier à copier,
/// ou un dossier à créer puis à remplir.
enum Telecharge {
    Fichier,
    Dossier(PathBuf, Vec<String>),
}

/// **TÉLÉCHARGEMENT RÉCURSIF** — une pile plutôt qu'une récursion : une
/// fonction `async` récursive demanderait d'emballer chaque niveau.
async fn telecharger<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    distants: Vec<String>,
    dossier_local: PathBuf,
) -> Result<Reponse, String> {
    if !dossier_local.is_dir() {
        return Err("Le dossier local de destination n'existe pas.".to_string());
    }
    let mut pile: Vec<(String, PathBuf, bool)> =
        distants.into_iter().map(|distant| (distant, dossier_local.clone(), false)).collect();
    let mut fichiers = 0usize;
    while let Some((distant, dossier, choisi)) = pile.pop() {
        let element = telecharger_element(ftp, onglet, distant, dossier, choisi).await?;
        fichiers += usize::from(matches!(element, Telecharge::Fichier));
        if let Telecharge::Dossier(dossier, enfants) = element {
            pile.extend(enfants.into_iter().map(|enfant| (enfant, dossier.clone(), false)));
        }
    }
    Ok(fait(format!(
        "{} téléchargé(s) dans {}",
        pluriel(fichiers, "fichier"),
        dossier_local.display()
    )))
}

/// Télécharge UNE entrée : fichier → copie ; dossier → création + enfants.
/// ⭐ **RETR D'ABORD** : `SIZE` ne fait que le total (0 si le serveur refuse),
/// puis RETR tranche — réussi, fichier ; refusé, on liste : un dossier se
/// descend, sinon c'est l'erreur de RETR qui compte.
async fn telecharger_element<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    distant: String,
    dossier: PathBuf,
    choisi: bool,
) -> Result<Telecharge, String> {
    let nom = dernier(&distant);
    let Some(nom_local) = nom_local(nom) else {
        return Err(format!("{nom} : nom inutilisable sous Windows"));
    };
    let total = ftp.size(&distant).await.unwrap_or(0) as u64;
    match ftp.retr_as_stream(&distant).await {
        Ok(mut flux) => {
            let local = libre(&dossier, &nom_local);
            let fichier = std::fs::File::create(&local)
                .map_err(|e| format!("{} : impossible de créer {} — {e}", local.display(), nom))?;
            let mut ecriture = tokio::fs::File::from_std(fichier);
            if let Err(erreur) = copier(onglet, &nom_local, total, &mut flux, &mut ecriture).await
            {
                // Un fichier à moitié écrit ne doit pas passer pour une copie.
                drop(ecriture);
                let _ = std::fs::remove_file(&local);
                return Err(format!("{nom} : {erreur}"));
            }
            flux.finish().await.map_err(|e| format!("{nom} : transfert inachevé — {e}"))?;
            Ok(Telecharge::Fichier)
        }
        Err(erreur_retr) => match entrees_du_dossier(ftp, &distant).await {
            Ok(entrees) => {
                let local = libre(&dossier, &nom_local);
                std::fs::create_dir_all(&local)
                    .map_err(|e| format!("{} : impossible de créer le dossier — {e}", local.display()))?;
                // ⛔ Les liens sont filtrés À L'EXPANSION : la pile ne contient
                // jamais un lien, quel que soit le serveur.
                let enfants: Vec<String> = entrees
                    .into_iter()
                    .filter(|entree| !entree.lien)
                    .map(|entree| joindre(&distant, &entree.nom))
                    .collect();
                Ok(Telecharge::Dossier(local, enfants))
            }
            Err(_) => Err(format!("{nom} : {}", texte_erreur(erreur_retr))),
        },
    }
}

/// Ce que devient une entrée locale pendant le téléversement.
enum Televerse {
    Fichier,
    Dossier(String, Vec<PathBuf>),
}

/// **TÉLÉVERSEMENT RÉCURSIF** — même pile que le téléchargement, dans l'autre
/// sens. ⛔ **Refus d'écrasement** : un fichier déjà présent sur le serveur
/// arrête l'opération (le `SIZE` fait office d'`EXCLUDE`, best effort).
async fn televerser<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    locaux: Vec<PathBuf>,
    dossier_distant: String,
) -> Result<Reponse, String> {
    let mut pile: Vec<(PathBuf, String, bool)> =
        locaux.into_iter().map(|local| (local, dossier_distant.clone(), false)).collect();
    let mut fichiers = 0usize;
    while let Some((local, distant, choisi)) = pile.pop() {
        let element = televerser_element(ftp, onglet, local, distant, choisi).await?;
        fichiers += usize::from(matches!(element, Televerse::Fichier));
        if let Televerse::Dossier(distant, enfants) = element {
            pile.extend(enfants.into_iter().map(|enfant| (enfant, distant.clone(), false)));
        }
    }
    Ok(fait(format!(
        "{} téléversé(s) dans {dossier_distant}",
        pluriel(fichiers, "fichier")
    )))
}

/// Téléverse UNE entrée locale : fichier → envoi ; dossier → `MKD` + enfants.
async fn televerser_element<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    local: PathBuf,
    dossier_distant: String,
    _choisi: bool,
) -> Result<Televerse, String> {
    let nom = local
        .file_name()
        .map(|nom| nom.to_string_lossy().to_string())
        .unwrap_or_else(|| local.display().to_string());
    let nom_distant = nom_distant(&nom).map_err(|erreur| format!("{} : {erreur}", local.display()))?;
    let distant = joindre(&dossier_distant, nom_distant);
    let metadata = std::fs::symlink_metadata(&local)
        .map_err(|e| format!("{} : illisible — {e}", local.display()))?;
    if metadata.is_dir() {
        ftp.mkdir(&distant).await.map_err(|e| format!("{nom} : {}", texte_erreur(e)))?;
        let enfants = std::fs::read_dir(&local)
            .map_err(|e| format!("{} : {} — {e}", local.display(), nom))?
            .filter_map(Result::ok)
            .map(|entree| entree.path())
            .collect();
        return Ok(Televerse::Dossier(distant, enfants));
    }
    // ⛔ Refus d'écrasement : SIZE réussi ⇒ le fichier existe déjà.
    if ftp.size(&distant).await.is_ok() {
        return Err(format!("{nom} : existe déjà sur le serveur"));
    }
    televerser_fichier(ftp, onglet, &local, distant).await.map(|()| Televerse::Fichier)
}

/// Envoie UN fichier local : `STOR`, copie par morceaux, `finish`.
async fn televerser_fichier<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    local: &Path,
    distant: String,
) -> Result<(), String> {
    let nom = local
        .file_name()
        .map(|nom| nom.to_string_lossy().to_string())
        .unwrap_or_else(|| local.display().to_string());
    let fichier = std::fs::File::open(local)
        .map_err(|e| format!("{nom} : impossible d'ouvrir {} — {e}", local.display()))?;
    let total = fichier.metadata().map(|m| m.len()).unwrap_or(0);
    let mut lecture = tokio::fs::File::from_std(fichier);
    let mut flux = ftp
        .put_with_stream(&distant)
        .await
        .map_err(|e| format!("{nom} : {}", texte_erreur(e)))?;
    match copier(onglet, &nom, total, &mut lecture, &mut flux).await {
        Ok(()) => flux
            .finish()
            .await
            .map_err(|e| format!("{nom} : transfert inachevé — {e}"))?,
        Err(erreur) => {
            // ⚠️ `Drop` ferme le flux de données et la réponse du serveur est
            // relue par la commande suivante — `rm` la consomme sans effort.
            drop(flux);
            let _ = ftp.rm(&distant).await;
            return Err(format!("{nom} : {erreur}"));
        }
    }
    Ok(())
}

/// `MKD` — crée un dossier dans `dossier`.
async fn creer_dossier<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    dossier: String,
    nom: String,
) -> Result<Reponse, String> {
    let nom = nom_distant(&nom)?;
    ftp.mkdir(joindre(&dossier, nom)).await.map_err(texte_erreur)?;
    Ok(fait(format!("Dossier « {nom} » créé")))
}

/// `RNTO` — renomme une entrée dans son dossier.
async fn renommer<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    chemin: String,
    nom: String,
) -> Result<Reponse, String> {
    let nom = nom_distant(&nom)?;
    let nouveau = joindre(parent(&chemin), nom);
    // ⛔ Refus d'écrasement : SIZE réussi sur la destination ⇒ déjà prise.
    if ftp.size(&nouveau).await.is_ok() {
        return Err(format!("« {nom} » existe déjà."));
    }
    ftp.rename(&chemin, &nouveau).await.map_err(texte_erreur)?;
    Ok(fait(format!("Renommé en « {nom} »")))
}

/// **SUPPRESSION RÉCURSIVE** — une pile, le dossier APRÈS son contenu
/// (`vide` = son contenu est déjà sur la pile). ⛔ **Jamais de lien suivi** :
/// un lien signalé par le listage est supprimé lui-même, jamais descendu.
async fn supprimer<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    chemins: Vec<String>,
) -> Result<Reponse, String> {
    let mut pile: Vec<(String, bool)> = chemins.into_iter().map(|chemin| (chemin, false)).collect();
    let mut erreurs = Vec::new();
    let mut elements = 0usize;
    while let Some((chemin, vide)) = pile.pop() {
        if vide {
            if let Err(e) = ftp.rmdir(&chemin).await {
                erreurs.push(format!("{chemin} : {}", texte_erreur(e)));
            } else {
                elements += 1;
            }
            continue;
        }
        // ⛔ Lien d'abord : un lien vers un dossier se supprime lui-même ; le
        // suivre viderait le dossier pointé. Best effort — le format DOS ne
        // porte pas l'info, d'où le test SIZE après.
        if est_lien(ftp, &chemin).await {
            if ftp.rm(&chemin).await.is_ok() {
                elements += 1;
            }
            continue;
        }
        if ftp.size(&chemin).await.is_ok() {
            if let Err(e) = ftp.rm(&chemin).await {
                erreurs.push(format!("{chemin} : {}", texte_erreur(e)));
            } else {
                elements += 1;
            }
            continue;
        }
        match entrees_du_dossier(ftp, &chemin).await {
            Ok(entrees) => {
                pile.push((chemin.clone(), true));
                for entree in entrees {
                    let enfant = joindre(&chemin, &entree.nom);
                    if entree.lien {
                        if ftp.rm(&enfant).await.is_ok() {
                            elements += 1;
                        }
                    } else {
                        pile.push((enfant, false));
                    }
                }
            }
            Err(message) => erreurs.push(format!("{chemin} : {message}")),
        }
    }
    Ok(Reponse::Fait {
        message: format!("{} supprimé(s)", pluriel(elements, "élément")),
        erreurs,
    })
}

/// ⭐ **UN LIEN SIGNALE PAR LE LISTAGE DE SON DOSSIER PARENT** — best effort :
/// un serveur qui ne le dit pas sera traité par SIZE puis listage.
async fn est_lien<T: TokioTlsStream + Send>(ftp: &mut ImplAsyncFtpStream<T>, chemin: &str) -> bool {
    let nom = dernier(chemin);
    entrees_du_dossier(ftp, parent(chemin))
        .await
        .is_ok_and(|entrees| entrees.iter().any(|entree| entree.nom == nom && entree.lien))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_distants() {
        assert_eq!(joindre("/", "a"), "/a");
        assert_eq!(joindre("/home/moi", "a"), "/home/moi/a");
        assert_eq!(parent("/home/moi/a"), "/home/moi");
        assert_eq!(parent("/a"), "/");
        assert_eq!(dernier("/home/moi/a"), "a");
        assert_eq!(dernier("/home/moi/"), "moi");
    }

    #[test]
    fn un_nom_saisi_est_un_seul_element() {
        assert_eq!(nom_distant("  notes.txt ").unwrap(), "notes.txt");
        for mauvais in ["", " ", ".", "..", "a/b", "../x"] {
            assert!(nom_distant(mauvais).is_err(), "« {mauvais} » doit être refusé");
        }
    }

    /// ⛔ Le cas qui compte : un serveur malveillant qui nomme un fichier
    /// `..\..\x` ne doit rien écrire hors du dossier choisi.
    #[test]
    fn un_nom_du_serveur_ne_sort_pas_du_dossier_local() {
        assert_eq!(nom_local("rapport.pdf").as_deref(), Some("rapport.pdf"));
        assert_eq!(nom_local("..\\..\\x").as_deref(), Some(".._.._x"));
        assert_eq!(nom_local("a:b*c?").as_deref(), Some("a_b_c_"));
        assert_eq!(nom_local(".."), None);
        assert_eq!(nom_local(". ."), None);
        assert_eq!(nom_local("fin. ").as_deref(), Some("fin"));
        assert_eq!(nom_local("con.txt").as_deref(), Some("_con.txt"));
        assert_eq!(nom_local("COM1").as_deref(), Some("_COM1"));
        assert_eq!(nom_local("COMA").as_deref(), Some("COMA"));
        assert_eq!(nom_local(".bashrc").as_deref(), Some(".bashrc"));
    }

    #[test]
    fn un_nom_local_pris_est_numerote() {
        let dossier = std::env::temp_dir().join(format!("nd-ftp-libre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        assert_eq!(libre(&dossier, "a.txt"), dossier.join("a.txt"), "libre : tel quel");
        std::fs::write(dossier.join("a.txt"), b"x").unwrap();
        assert_eq!(libre(&dossier, "a.txt"), dossier.join("a (1).txt"));
        std::fs::write(dossier.join("a (1).txt"), b"x").unwrap();
        assert_eq!(libre(&dossier, "a.txt"), dossier.join("a (2).txt"));
        std::fs::write(dossier.join(".bashrc"), b"x").unwrap();
        assert_eq!(libre(&dossier, ".bashrc"), dossier.join(".bashrc (1)"));
        let _ = std::fs::remove_dir_all(&dossier);
    }
}