//! ⭐ **BANC `ServeurFtpDisque` + TESTS DU CLIENT FTP** — un serveur FTP minimal
//! IN-PROCESS sur 127.0.0.1:0, modèle `ServeurDisque` de `ssh::tests`.
//!
//! ⛔ **JAMAIS DE VRAI SERVEUR** : le plan (`docs/plans/ftp.md`) l'interdit
//! formellement, et rien ici ne touche au réseau extérieur — tout passe par une
//! socket tokio liée sur 127.0.0.1 avec un port éphémère.
//!
//! Le banc sert exactement le sous-ensemble de FTP que `suppaftp` exige (contrat
//! vérifié dans les sources de la crate) : salutation 220, USER 331 / PASS 230|530,
//! SYST 215, TYPE 200, NOOP 200, PWD 257 (dossier ENTRE GUILLEMETS), CWD/CDUP,
//! MKD, RMD, DELE, RNFR 350 + RNTO, SIZE 213|550, et les transferts
//! PASV 227 `(127,0,0,1,msb,lsb)` avec un VRAI écouteur lié → RETR/STOR/LIST/MLSD
//! (150, données, fermeture, 226). MLSD rend `type=Dir; {nom}` /
//! `type=File;size={n}; {nom}` ; LIST rend des lignes compatibles avec la regex
//! POSIX de `suppaftp`. Les arguments de commande ne sont JAMAIS entre guillemets
//! (vérifié : `LIST {x}`, `RETR {p}` — un espace interne survit).

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::{
    connecter, fermer, ftp, lister_local, runtime, Cible, Etat, EVENEMENTS, Evenement, Reponse,
    Requete, Tls,
};

/// Un serveur FTP de test : un dossier servi sur 127.0.0.1, avec un mot de passe.
struct ServeurFtpDisque {
    racine: PathBuf,
    port: u16,
}

impl ServeurFtpDisque {
    /// Démarre sur un dossier neuf (`nd-ftp-{nom}-{pid}` dans le temporaire).
    fn demarrer(nom: &str, mot_de_passe: &str) -> Self {
        Self::sur(&dossier_essai(nom), mot_de_passe, false)
    }

    /// ⚠️ `sans_mlsd` : le serveur REFUSE MLSD (500) — prouve le repli sur LIST.
    fn sur(racine: &Path, mot_de_passe: &str, sans_mlsd: bool) -> Self {
        let ecoute = runtime()
            .block_on(TcpListener::bind("127.0.0.1:0"))
            .expect("le banc ne peut pas lier un port");
        let port = ecoute.local_addr().expect("adresse locale du banc").port();
        let racine_servie = racine.to_path_buf();
        let mot_de_passe = mot_de_passe.to_string();
        runtime().spawn(async move {
            loop {
                let Ok((flux, _)) = ecoute.accept().await else { break };
                tokio::spawn(connexion(flux, racine_servie.clone(), mot_de_passe.clone(), sans_mlsd));
            }
        });
        Self { racine: racine.to_path_buf(), port }
    }
}

/// Un dossier jetable, neuf, pour chaque test.
fn dossier_essai(nom: &str) -> PathBuf {
    let dossier = std::env::temp_dir().join(format!("nd-ftp-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dossier);
    std::fs::create_dir_all(&dossier).expect("dossier d'essai créé");
    dossier
}

/// ⭐ **UNE CONNEXION, UNE BOUCLE DE COMMANDES** — le protocole tel que `suppaftp`
/// l'attend, vérifié source par source.
async fn connexion(flux: TcpStream, racine: PathBuf, mot_de_passe: String, sans_mlsd: bool) {
    let (lecture, mut ecriture) = flux.into_split();
    let mut lecteur = BufReader::new(lecture);
    repondre(&mut ecriture, "220 NeuraDesk — FTP banc.").await;

    let mut courant = racine.clone();
    let mut authentifie = false;
    let mut renomme_depuis: Option<PathBuf> = None;
    let mut en_attente: Option<TcpListener> = None;
    let mut ligne = String::new();

    loop {
        ligne.clear();
        match lecteur.read_line(&mut ligne).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let ligne = ligne.trim_end_matches(['\r', '\n']);
        // ⭐ Les arguments ne sont JAMAIS entre guillemets : on coupe au PREMIER
        // espace, le reste (espaces internes compris) est le chemin.
        let (mot, argument) = match ligne.split_once(' ') {
            Some((mot, suite)) => (mot.to_uppercase(), suite.trim().to_string()),
            None => (ligne.to_uppercase(), String::new()),
        };
        if !authentifie && !matches!(mot.as_str(), "USER" | "PASS" | "QUIT" | "FEAT" | "SYST") {
            repondre(&mut ecriture, "530 Accès d'abord.").await;
            continue;
        }
        match mot.as_str() {
            "USER" if argument.is_empty() => repondre(&mut ecriture, "500 Identifiant.").await,
            "USER" => repondre(&mut ecriture, "331 Mot de passe requis.").await,
            "PASS" => {
                if argument == mot_de_passe {
                    authentifie = true;
                    repondre(&mut ecriture, "230 Bienvenue.").await;
                } else {
                    repondre(&mut ecriture, "530 Identifiants refusés.").await;
                }
            }
            "QUIT" => {
                repondre(&mut ecriture, "221 À bientôt.").await;
                break;
            }
            "FEAT" => {
                let _ = ecriture.write_all(b"211-Features:\r\n SIZE\r\n MDTM\r\n211 Fin\r\n");
            }
            "SYST" => repondre(&mut ecriture, "215 UNIX Type: L8").await,
            "TYPE" => repondre(&mut ecriture, "200 Type mis à jour.").await,
            "NOOP" => repondre(&mut ecriture, "200 OK").await,
            // ⭐ Le dossier va ENTRE GUILLEMETS — sans cela `pwd` échoue.
            "PWD" => {
                let ligne = format!("257 \"{}\" is the root.", relatif(&racine, &courant));
                repondre(&mut ecriture, &ligne).await;
            }
            "CWD" => {
                match reel(&racine, &courant, &argument) {
                    Some(cible) if cible.is_dir() => {
                        courant = cible;
                        repondre(&mut ecriture, "250 Fait.").await;
                    }
                    _ => repondre(&mut ecriture, "550 Dossier introuvable.").await,
                }
            }
            "CDUP" => {
                courant = parent_distant(&racine, &courant);
                repondre(&mut ecriture, "250 Fait.").await;
            }
            "MKD" => match reel(&racine, &courant, &argument) {
                Some(cible) => match tokio::fs::create_dir(&cible).await {
                    Ok(_) => {
                        let ligne = format!("257 \"{}\" créé.", relatif(&racine, &cible));
                        repondre(&mut ecriture, &ligne).await;
                    }
                    Err(_) => repondre(&mut ecriture, "550 Refusé.").await,
                },
                None => repondre(&mut ecriture, "550 Refusé.").await,
            },
            "RMD" => match reel(&racine, &courant, &argument) {
                Some(cible) if cible.is_dir() => match tokio::fs::remove_dir(&cible).await {
                    Ok(_) => repondre(&mut ecriture, "250 Fait.").await,
                    Err(_) => repondre(&mut ecriture, "550 Refusé.").await,
                },
                _ => repondre(&mut ecriture, "550 Refusé.").await,
            },
            "DELE" => match reel(&racine, &courant, &argument) {
                Some(cible) if cible.is_file() => match tokio::fs::remove_file(&cible).await {
                    Ok(_) => repondre(&mut ecriture, "250 Fait.").await,
                    Err(_) => repondre(&mut ecriture, "550 Refusé.").await,
                },
                _ => repondre(&mut ecriture, "550 Refusé.").await,
            },
            "RNFR" => match reel(&racine, &courant, &argument) {
                Some(cible) if cible.exists() => {
                    renomme_depuis = Some(cible);
                    repondre(&mut ecriture, "350 Refusé.").await;
                }
                _ => {
                    renomme_depuis = None;
                    repondre(&mut ecriture, "550 Refusé.").await;
                }
            },
            "RNTO" => match (renomme_depuis.take(), reel(&racine, &courant, &argument)) {
                (Some(de), Some(a)) => match tokio::fs::rename(&de, &a).await {
                    Ok(_) => repondre(&mut ecriture, "250 Fait.").await,
                    Err(_) => repondre(&mut ecriture, "550 Refusé.").await,
                },
                _ => repondre(&mut ecriture, "550 Refusé.").await,
            },
            "SIZE" => match reel(&racine, &courant, &argument) {
                Some(cible) if cible.is_file() => match tokio::fs::metadata(&cible).await {
                    Ok(metadata) => {
                        let ligne = format!("213 {}", metadata.len());
                        repondre(&mut ecriture, &ligne).await;
                    }
                    Err(_) => repondre(&mut ecriture, "550 Refusé.").await,
                },
                _ => repondre(&mut ecriture, "550 Refusé.").await,
            },
            "PASV" => match TcpListener::bind("127.0.0.1:0").await {
                Ok(ecoute) => {
                    let port = ecoute.local_addr().expect("port de l'écouteur passif").port();
                    en_attente = Some(ecoute);
                    let ligne = format!("227 Entering Passive Mode (127,0,0,1,{},{})", port >> 8, port & 0xFF);
                    repondre(&mut ecriture, &ligne).await;
                }
                Err(_) => repondre(&mut ecriture, "425 Refusé.").await,
            },
            "EPSV" => match TcpListener::bind("127.0.0.1:0").await {
                Ok(ecoute) => {
                    let port = ecoute.local_addr().expect("port de l'écouteur étendu").port();
                    en_attente = Some(ecoute);
                    let ligne = format!("229 Entering Extended Passive Mode (|||{port}|)");
                    repondre(&mut ecriture, &ligne).await;
                }
                Err(_) => repondre(&mut ecriture, "425 Refusé.").await,
            },
            "RETR" | "STOR" | "LIST" | "MLSD" => {
                transfert(&mut ecriture, &mut en_attente, &mot, &argument, &racine, &courant, sans_mlsd).await;
            }
            _ => repondre(&mut ecriture, "500 Commande inconnue.").await,
        }
    }
}

/// Un transfert : l'écouteur passif pendu par PASV, puis 150, les données, la
/// fermeture, 226. Un échec AVANT l'acceptation répond 550/500 SANS consommer
/// l'écouteur (le suivant le remplacera).
async fn transfert(
    ecriture: &mut tokio::net::tcp::OwnedWriteHalf,
    en_attente: &mut Option<TcpListener>,
    commande: &str,
    argument: &str,
    racine: &Path,
    courant: &Path,
    sans_mlsd: bool,
) {
    if commande == "MLSD" && sans_mlsd {
        repondre(ecriture, "500 MLSD non pris.").await;
        return;
    }
    let Some(cible) = reel(racine, courant, argument) else {
        repondre(ecriture, "550 Introuvable.").await;
        return;
    };
    let Some(ecoute) = en_attente.take() else {
        repondre(ecriture, "425 Pas de connexion de données.").await;
        return;
    };
    let Ok((mut donnees, _)) = ecoute.accept().await else {
        repondre(ecriture, "425 Refusé.").await;
        return;
    };
    match commande {
        "RETR" => {
            if !cible.is_file() {
                repondre(ecriture, "550 Refusé.").await;
                return;
            }
            repondre(ecriture, "150 Ouverture du transfert.").await;
            match tokio::fs::File::open(&cible).await {
                Ok(mut fichier) => {
                    if tokio::io::copy(&mut fichier, &mut donnees).await.is_ok() {
                        donnees.shutdown().await.ok();
                        repondre(ecriture, "226 Transfert terminé.").await;
                    } else {
                        repondre(ecriture, "426 Refusé.").await;
                    }
                }
                Err(_) => repondre(ecriture, "451 Refusé.").await,
            }
        }
        "STOR" => {
            repondre(ecriture, "150 Ouverture du transfert.").await;
            match tokio::fs::File::create(&cible).await
            {
                Ok(mut fichier) => {
                    if tokio::io::copy(&mut donnees, &mut fichier).await.is_ok() {
                        donnees.shutdown().await.ok();
                        repondre(ecriture, "226 Transfert terminé.").await;
                    } else {
                        repondre(ecriture, "426 Refusé.").await;
                    }
                }
                Err(_) => {
                    donnees.shutdown().await.ok();
                    repondre(ecriture, "550 Refusé.").await;
                }
            }
        }
        "LIST" => {
            if !cible.is_dir() {
                repondre(ecriture, "550 Refusé.").await;
                return;
            }
            repondre(ecriture, "150 Ouverture du listage.").await;
            let lignes = listing_lignes_posix(&cible).await;
            let mut texte = lignes.join("\r\n");
            if !texte.is_empty() {
                texte.push_str("\r\n");
            }
            let _ = donnees.write_all(texte.as_bytes()).await;
            donnees.shutdown().await.ok();
            repondre(ecriture, "226 Transfert terminé.").await;
        }
        "MLSD" => {
            if !cible.is_dir() {
                repondre(ecriture, "550 Refusé.").await;
                return;
            }
            repondre(ecriture, "150 Ouverture du listage.").await;
            let Ok(mut dossier) = tokio::fs::read_dir(&cible).await else {
                repondre(ecriture, "550 Refusé.").await;
                return;
            };
            let mut lignes = Vec::new();
            while let Ok(Some(entree)) = dossier.next_entry().await {
                let nom = entree.file_name().to_string_lossy().to_string();
                let metadata = entree.metadata().await.ok();
                let est_dossier = metadata.as_ref().is_some_and(|m| m.is_dir());
                if est_dossier {
                    lignes.push(format!("type=Dir; {nom}"));
                } else {
                    let taille = metadata.map(|m| m.len()).unwrap_or(0);
                    lignes.push(format!("type=File;size={taille}; {nom}"));
                }
            }
            let mut texte = lignes.join("\r\n");
            if !texte.is_empty() {
                texte.push_str("\r\n");
            }
            let _ = donnees.write_all(texte.as_bytes()).await;
            donnees.shutdown().await.ok();
            repondre(ecriture, "226 Transfert terminé.").await;
        }
        _ => {}
    }
}

/// Une ligne de réponse FTP : le texte, puis CRLF.
async fn repondre(ecriture: &mut (impl AsyncWriteExt + Unpin), ligne: &str) {
    let _ = ecriture.write_all(ligne.as_bytes()).await;
    let _ = ecriture.write_all(b"\r\n").await;
}

/// Le chemin RÉEL d'un argument de commande : vide ⇒ le dossier courant,
/// absolu (`/…`) ⇒ sous la racine, sinon relatif au courant. ⛔ Jamais hors
/// racine : tout `..` est refusé.
fn reel(racine: &Path, courant: &Path, argument: &str) -> Option<PathBuf> {
    let cible = if argument.is_empty() {
        courant.to_path_buf()
    } else if let Some(absolu) = argument.strip_prefix('/') {
        racine.join(absolu)
    } else {
        courant.join(argument)
    };
    if cible.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    cible.starts_with(racine).then_some(cible)
}

/// Le parent d'un dossier distant, jamais au-dessus de la racine.
fn parent_distant(racine: &Path, courant: &Path) -> PathBuf {
    if courant == racine {
        return racine.to_path_buf();
    }
    courant
        .parent()
        .filter(|parent| parent.starts_with(racine))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| racine.to_path_buf())
}

/// Le chemin distant AFFICHÉ (entre guillemets dans PWD/MKD) : `/…` ou `/`.
fn relatif(racine: &Path, courant: &Path) -> String {
    match courant.strip_prefix(racine) {
        Ok(reste) => {
            let texte = reste.to_string_lossy().replace('\\', "/");
            if texte.is_empty() {
                "/".to_string()
            } else {
                format!("/{texte}")
            }
        }
        Err(_) => "/".to_string(),
    }
}

/// Des lignes LIST au format POSIX que la regex de `suppaftp` reconnaît :
/// `-rw-r--r-- 1 ftp ftp {taille} Jan 01 00:00 {nom}` (dossier : `drwxr-xr-x`).
async fn listing_lignes_posix(dossier: &Path) -> Vec<String> {
    let Ok(mut lecture) = tokio::fs::read_dir(dossier).await else { return Vec::new() };
    let mut entrees = Vec::new();
    while let Ok(Some(entree)) = lecture.next_entry().await {
        let nom = entree.file_name().to_string_lossy().to_string();
        let metadata = entree.metadata().await.ok();
        let est_dossier = metadata.as_ref().is_some_and(|m| m.is_dir());
        let taille = if est_dossier { 0 } else { metadata.map(|m| m.len()).unwrap_or(0) };
        entrees.push((nom, est_dossier, taille));
    }
    entrees.sort();
    entrees
        .into_iter()
        .map(|(nom, est_dossier, taille)| {
            let (lettre, permissions) =
                if est_dossier { ('d', "rwxr-xr-x") } else { ('-', "rw-r--r--") };
            format!("{lettre}{permissions} 1 ftp ftp {taille} Jan 01 00:00 {nom}")
        })
        .collect()
}

// ——— Les aides des tests ———

/// Attend un événement de l'onglet (10 s maximum). Rend les événements de
/// l'onglet jusqu'à celui qui convient ; tout le reste (autres onglets, suite)
/// RESTE dans la file.
fn attendre(onglet: u32, fini: impl Fn(&Evenement) -> bool) -> Vec<Evenement> {
    let limite = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(mut file) = EVENEMENTS.lock() {
            let position = file.iter().position(|e| onglet_de(e) == onglet && fini(e));
            if let Some(position) = position {
                let mut pris = Vec::new();
                let mut gardes = Vec::new();
                for (index, evenement) in file.drain(..).enumerate() {
                    if index <= position && onglet_de(&evenement) == onglet {
                        pris.push(evenement);
                    } else {
                        gardes.push(evenement);
                    }
                }
                *file = gardes;
                return pris;
            }
        }
        if Instant::now() >= limite {
            let vus = EVENEMENTS.lock().map(|f| f.clone()).unwrap_or_default();
            panic!("onglet {onglet} : délai dépassé ; file : {vus:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// De quel onglet parle cet événement ?
fn onglet_de(evenement: &Evenement) -> u32 {
    match evenement {
        Evenement::Etat { onglet, .. }
        | Evenement::Erreur { onglet, .. }
        | Evenement::Ftp { onglet, .. }
        | Evenement::Local { onglet, .. } => *onglet,
    }
}

/// Envoie une requête et rend sa réponse FTP.
fn demander(onglet: u32, requete: Requete) -> Reponse {
    assert!(ftp(onglet, requete), "la session de l'onglet {onglet} doit exister");
    let evenements = attendre(onglet, |evenement| matches!(evenement, Evenement::Ftp { .. }));
    evenements
        .into_iter()
        .find_map(|evenement| {
            if let Evenement::Ftp { reponse, .. } = evenement {
                Some(reponse)
            } else {
                None
            }
        })
        .expect("un événement Ftp est arrivé")
}

/// Ouvre une session claire sur le banc, et attend qu'elle soit OUVERTE.
fn ouvrir(onglet: u32, serveur: &ServeurFtpDisque, mot_de_passe: &str) {
    connecter(
        onglet,
        Cible {
            hote: "127.0.0.1".to_string(),
            port: serveur.port,
            utilisateur: "ftp".to_string(),
            mot_de_passe: mot_de_passe.to_string(),
            tls: Tls::Clair,
            ignorer_certificat: false,
        },
    );
    attendre(onglet, |evenement| {
        matches!(evenement, Evenement::Etat { etat: Etat::Ouvert, .. })
    });
}

// ——— Les tests ———

/// Un port fermé : `Erreur` en français, puis `Ferme`.
#[test]
fn connexion_refusee() {
    let ecoute = std::net::TcpListener::bind("127.0.0.1:0").expect("port libre");
    let port = ecoute.local_addr().expect("adresse").port();
    drop(ecoute);
    connecter(
        901,
        Cible {
            hote: "127.0.0.1".to_string(),
            port,
            utilisateur: "ftp".to_string(),
            mot_de_passe: "secret".to_string(),
            tls: Tls::Clair,
            ignorer_certificat: false,
        },
    );
    let evenements = attendre(901, |evenement| matches!(evenement, Evenement::Erreur { .. }));
    let message = evenements
        .iter()
        .find_map(|evenement| {
            if let Evenement::Erreur { message, .. } = evenement {
                Some(message)
            } else {
                None
            }
        })
        .expect("une erreur est arrivée");
    assert!(
        message.contains("Connexion impossible"),
        "« {message} » doit parler d'une connexion impossible"
    );
    attendre(901, |evenement| {
        matches!(evenement, Evenement::Etat { etat: Etat::Ferme, .. })
    });
}

/// Mauvais mot de passe : 530 du banc, traduit en français, puis `Ferme`.
#[test]
fn mauvais_mot_de_passe() {
    let serveur = ServeurFtpDisque::demarrer("mauvais-mot-de-passe", "secret");
    connecter(
        902,
        Cible {
            hote: "127.0.0.1".to_string(),
            port: serveur.port,
            utilisateur: "ftp".to_string(),
            mot_de_passe: "faux".to_string(),
            tls: Tls::Clair,
            ignorer_certificat: false,
        },
    );
    let evenements = attendre(902, |evenement| matches!(evenement, Evenement::Erreur { .. }));
    let message = evenements
        .iter()
        .find_map(|evenement| {
            if let Evenement::Erreur { message, .. } = evenement {
                Some(message)
            } else {
                None
            }
        })
        .expect("une erreur est arrivée");
    assert!(
        message.contains("530"),
        "« {message} » doit rapporter le refus du serveur"
    );
    attendre(902, |evenement| {
        matches!(evenement, Evenement::Etat { etat: Etat::Ferme, .. })
    });
}

/// Un dossier vide : une liste vide, sans erreur.
#[test]
fn une_liste_vide() {
    let serveur = ServeurFtpDisque::demarrer("liste-vide", "secret");
    ouvrir(903, &serveur, "secret");
    let reponse = demander(903, Requete::Lister { chemin: "/".to_string() });
    match reponse {
        Reponse::Liste { entrees, .. } => {
            assert!(entrees.is_empty(), "la liste doit être vide : {entrees:?}")
        }
        autre => panic!("une réponse de type Liste est attendue, reçue : {autre:?}"),
    }
    fermer(903);
}

/// Un dossier aux ESPACES et aux ACCENTS, puis un fichier dedans : les
/// arguments ne sont jamais entre guillemets, un espace interne doit survivre.
#[test]
fn un_dossier_avec_espaces_et_accents() {
    let racine = dossier_essai("accents");
    let dossier = racine.join("dossier avec é spaces");
    std::fs::create_dir(&dossier).expect("dossier créé");
    std::fs::write(racine.join("à lire.txt"), "contenu").expect("fichier écrit");
    std::fs::write(dossier.join("café.txt"), "café").expect("fichier écrit");
    let serveur = ServeurFtpDisque::sur(&racine, "secret", false);
    ouvrir(904, &serveur, "secret");

    let reponse = demander(904, Requete::Lister { chemin: "/".to_string() });
    let entrees = match reponse {
        Reponse::Liste { entrees, .. } => entrees,
        autre => panic!("une réponse de type Liste est attendue, reçue : {autre:?}"),
    };
    assert_eq!(entrees.len(), 2, "deux entrées attendues : {entrees:?}");
    assert!(entrees[0].dossier, "les dossiers passent d'abord : {entrees:?}");
    assert_eq!(entrees[0].nom, "dossier avec é spaces");
    assert_eq!(entrees[1].nom, "à lire.txt");
    assert_eq!(entrees[1].taille, 7, "« contenu » fait 7 octets");

    let reponse = demander(
        904,
        Requete::Lister { chemin: "/dossier avec é spaces".to_string() },
    );
    let entrees = match reponse {
        Reponse::Liste { entrees, .. } => entrees,
        autre => panic!("une réponse de type Liste est attendue, reçue : {autre:?}"),
    };
    assert_eq!(entrees.len(), 1, "une entrée attendue : {entrees:?}");
    assert_eq!(entrees[0].nom, "café.txt");
    assert_eq!(entrees[0].taille, 5, "« café » fait 5 octets en UTF-8");
    fermer(904);
}

/// ⭐ **UN ALLER-RETOUR COMPLET** : télécharger un fichier, télécharger un dossier
/// vide, créer un dossier, téléverser, ⛔ refuser le second téléversement,
/// renommer, supprimer. Chaque garde-fou du client est touché une fois.
#[test]
fn un_aller_retour_complet() {
    let racine = dossier_essai("allers-retours");
    std::fs::write(racine.join("source.txt"), "contenu à garder".repeat(10))
        .expect("fichier écrit");
    std::fs::create_dir(racine.join("vide")).expect("dossier créé");
    let local = dossier_essai("allers-retours-local");
    let serveur = ServeurFtpDisque::sur(&racine, "secret", false);
    ouvrir(905, &serveur, "secret");

    // (a) Télécharger un fichier, octet pour octet.
    let reponse = demander(
        905,
        Requete::Telecharger {
            distants: vec!["/source.txt".to_string()],
            dossier_local: local.clone(),
        },
    );
    match reponse {
        Reponse::Fait { message, erreurs } => {
            assert!(message.contains("1 fichier"), "« {message} »");
            assert!(erreurs.is_empty(), "aucune erreur attendue : {erreurs:?}");
        }
        autre => panic!("un Fait est attendu, reçue : {autre:?}"),
    }
    assert_eq!(
        std::fs::read(local.join("source.txt")).expect("fichier téléchargé"),
        std::fs::read(racine.join("source.txt")).expect("fichier source"),
        "le contenu doit être identique"
    );

    // (b) Télécharger un dossier vide : recréé, sans fichier compté.
    let reponse = demander(
        905,
        Requete::Telecharger { distants: vec!["/vide".to_string()], dossier_local: local.clone() },
    );
    match reponse {
        Reponse::Fait { message, .. } => {
            assert!(message.contains("0 fichier"), "« {message} »")
        }
        autre => panic!("un Fait est attendu, reçue : {autre:?}"),
    }
    assert!(local.join("vide").is_dir(), "le dossier vide doit être recréé");

    // (c) Créer un dossier.
    let reponse = demander(
        905,
        Requete::CreerDossier { dossier: "/".to_string(), nom: "depot".to_string() },
    );
    match reponse {
        Reponse::Fait { message, .. } => assert!(message.contains("depot"), "« {message} »"),
        autre => panic!("un Fait est attendu pour la création, reçue : {autre:?}"),
    }

    // (d) Téléverser le fichier dans « depot ».
    let reponse = demander(
        905,
        Requete::Televerser {
            locaux: vec![local.join("source.txt")],
            dossier_distant: "/depot".to_string(),
        },
    );
    match reponse {
        Reponse::Fait { message, .. } => assert!(message.contains("1 fichier"), "« {message} »"),
        Reponse::Erreur { message } => panic!("le téléversement a échoué : {message}"),
        autre => panic!("un Fait est attendu, reçue : {autre:?}"),
    }
    assert_eq!(
        std::fs::read(racine.join("depot").join("source.txt")).expect("fichier téléversé"),
        std::fs::read(local.join("source.txt")).expect("fichier local"),
        "le contenu doit être identique"
    );

    // ⛔ (e) Un SECOND téléversement du MÊME fichier est refusé — jamais
    // d'écrasement, c'est la règle du client.
    let reponse = demander(
        905,
        Requete::Televerser {
            locaux: vec![local.join("source.txt")],
            dossier_distant: "/depot".to_string(),
        },
    );
    assert!(
        matches!(&reponse, Reponse::Erreur { message } if message.contains("existe déjà")),
        "un fichier existant ne doit jamais être écrasé : {reponse:?}"
    );

    // (f) Renommer.
    let reponse = demander(
        905,
        Requete::Renommer {
            chemin: "/depot/source.txt".to_string(),
            nom: "copie.txt".to_string(),
        },
    );
    match reponse {
        Reponse::Fait { message, .. } => assert!(message.contains("copie.txt"), "« {message} »"),
        autre => panic!("un Fait est attendu pour le renommage, reçue : {autre:?}"),
    }
    assert!(!racine.join("depot").join("source.txt").exists(), "l'ancien nom a disparu");
    assert!(
        racine.join("depot").join("copie.txt").is_file(),
        "le nouveau nom est là"
    );

    // (g) Supprimer le dossier NON VIDE : récursif, les deux éléments comptés.
    let reponse = demander(905, Requete::Supprimer { chemins: vec!["/depot".to_string()] });
    match reponse {
        Reponse::Fait { message, erreurs } => {
            assert!(message.contains("2 éléments"), "« {message} »");
            assert!(erreurs.is_empty(), "aucune erreur attendue : {erreurs:?}");
        }
        autre => panic!("un Fait est attendu pour la suppression, reçue : {autre:?}"),
    }
    assert!(!racine.join("depot").exists(), "le dossier est supprimé");
    fermer(905);
}

/// Un chemin qui n'existe pas : ni liste vide ni plantage — une Erreur qui dit
/// qu'elle n'a pas pu lister.
#[test]
fn un_chemin_fantome_est_refuse() {
    let serveur = ServeurFtpDisque::demarrer("fantome", "secret");
    ouvrir(906, &serveur, "secret");
    let reponse = demander(906, Requete::Lister { chemin: "/fantome".to_string() });
    assert!(
        matches!(&reponse, Reponse::Erreur { message } if message.contains("Impossible de lister")),
        "une Erreur de listage est attendue : {reponse:?}"
    );
    fermer(906);
}

/// ⭐ **LE REPLI SUR LIST** : un serveur qui refuse MLSD (500) doit quand même
/// donner la MÊME liste, lue dans les lignes POSIX que rend `list`.
#[test]
fn le_repli_sur_list_fonctionne() {
    let racine = dossier_essai("sans-mlsd");
    std::fs::write(racine.join("à lire.txt"), "contenu").expect("fichier écrit");
    std::fs::create_dir(racine.join("dossier")).expect("dossier créé");
    let serveur = ServeurFtpDisque::sur(&racine, "secret", true);
    ouvrir(907, &serveur, "secret");
    let reponse = demander(907, Requete::Lister { chemin: "/".to_string() });
    let entrees = match reponse {
        Reponse::Liste { entrees, .. } => entrees,
        autre => panic!("une réponse de type Liste est attendue, reçue : {autre:?}"),
    };
    assert_eq!(entrees.len(), 2, "deux entrées attendues : {entrees:?}");
    assert!(entrees[0].dossier, "les dossiers passent d'abord : {entrees:?}");
    assert_eq!(entrees[0].nom, "dossier");
    assert_eq!(entrees[1].nom, "à lire.txt");
    assert_eq!(entrees[1].taille, 7, "« contenu » fait 7 octets");
    fermer(907);
}

/// Le volet « ce PC » : le MÊME liseur que SSH, sur la file d'événements FTP.
#[test]
fn le_volet_local_repond() {
    let dossier = dossier_essai("local");
    lister_local(908, dossier.to_string_lossy().to_string());
    let evenements = attendre(908, |evenement| matches!(evenement, Evenement::Local { .. }));
    let reponse = evenements
        .into_iter()
        .find_map(|evenement| {
            if let Evenement::Local { reponse, .. } = evenement {
                Some(reponse)
            } else {
                None
            }
        })
        .expect("un événement Local est arrivé");
    let liste = reponse.expect("le dossier d'essai doit se lister");
    assert!(liste.entrees.is_empty(), "le dossier neuf est vide : {liste:?}");
}
