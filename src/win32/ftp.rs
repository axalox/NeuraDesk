//! ⭐ **Cœur du client FTP/FTPS de l'applet « FTP »** (`docs/plans/ftp.md`),
//! via `suppaftp` sur un runtime tokio à part.
//!
//! Modèle : [`crate::win32::ssh`], mot pour mot — même file d'événements
//! ([`EVENEMENTS`], drainée par `relayer_evenements` à chaque frame), même file
//! de commande par onglet ([`SESSIONS`]), même runtime paresseux propre à
//! l'applet. Les différences viennent du protocole :
//!
//! - **Pas de terminal, pas de frappe clavier** : SSH survit grâce aux
//!   entrées clavier ; ici les requêtes sont traitées **séquenciellement**
//!   ([`boucle`]) — une connexion de contrôle ne peut pas entrelacer deux
//!   commandes en toute sûreté, et rien d'autre ne la tient éveillée.
//! - **TLS explicite** (`AUTH TLS`, même port 21), choisi par serveur —
//!   jamais de FTPS implicite (port 990). Le mot de passe ne va **jamais** à
//!   la page (seulement `motDePasseDefini: bool`), jamais dans une URL,
//!   jamais dans les journaux : [`Cible`] masque son secret au `Debug`.
//! - ⛔ **Jamais de test contre un vrai serveur** : banc in-process
//!   [`ServeurFtpDisque`](tests::ServeurFtpDisque) dans `tests.rs`.
//!
//! Garde-fous (voir [`fichiers`]) : un nom rendu par le serveur ne peut pas
//! s'échapper du dossier local choisi (`nom_local`), un téléversement n'écrase
//! jamais (`EXCLUDE` côté serveur, refus avant si le fichier existe), une
//! suppression récursive ne suit jamais les liens.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use suppaftp::tokio::{
    AsyncFtpStream, AsyncRustlsConnector, AsyncRustlsFtpStream, ImplAsyncFtpStream, TokioTlsStream,
};

// Import rustls pour la nouvelle API 0.23
// Note : WebPkiRootsCertVerifier a été supprimé en rustls 0.23 ; on utilise
// maintenant le provider par défaut qui inclut déjà les racines webpki.
use suppaftp::types::FileType;
use tokio::sync::mpsc;

mod fichiers;
use fichiers::traiter;

/// Combien de temps la connexion (et le handshake TLS) peut-elle traîner avant
/// d'être déclarée perdue ? Comme SSH : au-delà, le serveur est mort ou
/// inatteignable, pas « lent ».
const DELAI_CONNEXION: Duration = Duration::from_secs(15);
/// Taille des morceaux lors d'un transfert (comme SSH).
const MORCEAU: usize = 256 * 1024;
/// À quelle cadence la page est-elle prévenue de l'avancement ? Comme SSH :
/// 250 ms — plus souvent noierait la file d'événements.
const CADENCE_PROGRES: Duration = Duration::from_millis(250);

/// Le choix TLS du serveur : FTP clair (port 21, identifiants en clair — le
/// choix du serveur, pas du client) ou FTPS explicite (`AUTH TLS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tls {
    #[default]
    Clair,
    Explicite,
}

/// Où se connecter, et comment. ⛔ **JAMAIS LE SECRET DANS UN `{:?}`** — un
/// `diag!` de la cible l'écrirait en clair dans le journal : le mot de passe a
/// un `Debug` masqué, comme [`Authentification`](crate::win32::ssh) chez SSH.
#[derive(Clone)]
pub struct Cible {
    pub hote: String,
    pub port: u16,
    pub utilisateur: String,
    pub mot_de_passe: String,
    pub tls: Tls,
    /// Accepter n'importe quel certificat — choix EXPLICITE par serveur
    /// (`ignorer_certificat`), jamais un TOFU implicite.
    pub ignorer_certificat: bool,
}

impl std::fmt::Debug for Cible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cible")
            .field("hote", &self.hote)
            .field("port", &self.port)
            .field("utilisateur", &self.utilisateur)
            .field("mot_de_passe", &"<masqué>")
            .field("tls", &self.tls)
            .field("ignorer_certificat", &self.ignorer_certificat)
            .finish()
    }
}

/// Une entrée du serveur, telle que la rend [`lister`](fichiers). ⚠️ Pas de
/// `droits` comme chez SSH : FTP n'a pas de `chmod`.
#[derive(Clone, Debug, PartialEq)]
pub struct EntreeFtp {
    pub nom: String,
    pub dossier: bool,
    pub lien: bool,
    pub taille: u64,
    /// Secondes depuis 1970 (0 si inconnu).
    pub modifie: u32,
}

/// Les requêtes de la page. Les chemins DISTANTS sont absolus (ceux que rend
/// [`Lister`](Requete::Lister)) ; un NOM est un seul élément, saisi par
/// l'utilisateur, vérifié par [`nom_distant`](fichiers::nom_distant).
#[derive(Clone, Debug)]
pub enum Requete {
    Lister { chemin: String },
    Telecharger { distants: Vec<String>, dossier_local: PathBuf },
    Televerser { locaux: Vec<PathBuf>, dossier_distant: String },
    CreerDossier { dossier: String, nom: String },
    Renommer { chemin: String, nom: String },
    Supprimer { chemins: Vec<String> },
}

/// Ce qui revient à la page après une requête.
#[derive(Clone, Debug, PartialEq)]
pub enum Reponse {
    Liste { chemin: String, entrees: Vec<EntreeFtp> },
    Fait { message: String, erreurs: Vec<String> },
    Progres { nom: String, fait: u64, total: u64 },
    Erreur { message: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Etat {
    Connexion,
    Authentification,
    Ouvert,
    Ferme,
}

/// Ce que la page reçoit, par onglet. Pas de `Sortie` ni de `CleInconnue`
/// comme chez SSH : pas de terminal, pas de clé.
#[derive(Clone, Debug)]
pub enum Evenement {
    Etat { onglet: u32, etat: Etat },
    Erreur { onglet: u32, message: String },
    Ftp { onglet: u32, reponse: Reponse },
    Local { onglet: u32, reponse: Result<crate::win32::ssh::local::ListeLocale, String> },
}

/// Une requête en attente, ou l'ordre de fermer.
enum Commande {
    Ftp(Requete),
    Fermer,
}

static EVENEMENTS: Mutex<Vec<Evenement>> = Mutex::new(Vec::new());
static SESSIONS: Mutex<Option<HashMap<u32, mpsc::UnboundedSender<Commande>>>> = Mutex::new(None);

/// Le runtime tokio de l'applet FTP — séparé de celui de SSH (une applet qui
/// traîne ne doit pas bloquer l'autre). Initialisé paresseusement, comme SSH.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ftp")
            .enable_all()
            .build()
            .expect("runtime tokio de l'applet FTP")
    })
}

fn emettre(evenement: Evenement) {
    if let Ok(mut file) = EVENEMENTS.lock() {
        file.push(evenement);
    }
}

/// Drainé par `relayer_evenements` à chaque frame (comme `ssh::prendre_evenements`).
pub fn prendre_evenements() -> Vec<Evenement> {
    EVENEMENTS.lock().map(|mut file| std::mem::take(&mut *file)).unwrap_or_default()
}

fn envoyer(onglet: u32, commande: Commande) -> bool {
    let Ok(sessions) = SESSIONS.lock() else { return false };
    sessions
        .as_ref()
        .and_then(|table| table.get(&onglet))
        .is_some_and(|file| file.send(commande).is_ok())
}

/// Ouvre une session sur l'onglet — en ferme d'abord une éventuelle (un
/// onglet ne porte qu'une connexion). Le résultat de la connexion arrive par
/// [`Evenement::Erreur`] puis [`Evenement::Etat`] `Ferme`, comme SSH.
pub fn connecter(onglet: u32, cible: Cible) {
    fermer(onglet);
    let (envoi, reception) = mpsc::unbounded_channel();
    if let Ok(mut sessions) = SESSIONS.lock() {
        sessions.get_or_insert_with(HashMap::new).insert(onglet, envoi.clone());
    }
    runtime().spawn(async move {
        let resultat = mener(onglet, cible, reception).await;
        // Ne retirer QUE notre propre file : une reconnexion a pu la remplacer.
        if let Ok(mut sessions) = SESSIONS.lock() {
            if let Some(table) = sessions.as_mut() {
                if table.get(&onglet).is_some_and(|file| file.same_channel(&envoi)) {
                    table.remove(&onglet);
                }
            }
        }
        if let Err(message) = resultat {
            emettre(Evenement::Erreur { onglet, message });
        }
        emettre(Evenement::Etat { onglet, etat: Etat::Ferme });
    });
}

/// Envoie une requête fichier/téléversement à la session de l'onglet.
pub fn ftp(onglet: u32, requete: Requete) -> bool {
    envoyer(onglet, Commande::Ftp(requete))
}

/// Le volet « ce PC » : le MÊME liseur que celui de SSH (`ssh::local`), sur un
/// blocant du runtime FTP pour ne pas gêner la session.
pub fn lister_local(onglet: u32, chemin: String) {
    runtime().spawn_blocking(move || {
        emettre(Evenement::Local { onglet, reponse: crate::win32::ssh::local::lister(&chemin) })
    });
}

/// Demande la fermeture de la session (le `Fermer` arrive après la commande en
/// cours, puis [`quit`](ImplAsyncFtpStream::quit) est envoyé au serveur).
pub fn fermer(onglet: u32) {
    envoyer(onglet, Commande::Fermer);
    if let Ok(mut sessions) = SESSIONS.lock() {
        if let Some(table) = sessions.as_mut() {
            table.remove(&onglet);
        }
    }
}

/// Frenches les erreurs de `suppaftp` — la page ne doit jamais lire un
/// `ConnectionError(io::Error)` nu.
fn texte_erreur(erreur: suppaftp::FtpError) -> String {
    match erreur {
        suppaftp::FtpError::ConnectionError(e) => format!("Connexion impossible : {e}"),
        suppaftp::FtpError::SecureError(message) => {
            format!("Connexion sécurisée refusée : {message}")
        }
        suppaftp::FtpError::UnexpectedResponse(reponse) => {
            texte_reponse(reponse.status as u16, &reponse.body)
        }
        suppaftp::FtpError::BadResponse => "Réponse illisible du serveur.".to_string(),
        suppaftp::FtpError::InvalidAddress(e) => format!("Adresse invalide : {e}"),
        suppaftp::FtpError::DataConnectionAlreadyOpen => {
            "Un transfert est déjà en cours sur cette connexion.".to_string()
        }
    }
}

fn texte_reponse(code: u16, corps: &[u8]) -> String {
    let texte = String::from_utf8_lossy(corps).trim().to_string();
    if texte.is_empty() {
        format!("Le serveur a répondu {code}.")
    } else {
        format!("Le serveur a répondu {code} : {texte}")
    }
}

/// Vérificateur « tout accepter » — UNIQUEMENT pour un serveur dont l'utilisateur
/// a coché `ignorer_certificat` (auto-signés des vieilles box). Les signatures
/// restent vérifiées par le provider ; seule la chaîne de confiance est ignorée.
#[derive(Debug)]
struct TousCertificats(rustls::crypto::CryptoProvider);

impl rustls::client::danger::ServerCertVerifier for TousCertificats {
    fn verify_server_cert(
        &self,
        _fin: &rustls::pki_types::CertificateDer<'_>,
        _intermediaires: &[rustls::pki_types::CertificateDer<'_>],
        _nom: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _maintenant: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Connecteur rustls : racines webpki, ou TOUT accepter si `ignorer` — choix
/// EXPLICITE par serveur (`ignorer_certificat`), jamais un TOFU implicite.
fn connecteur_rustls(ignorer: bool) -> AsyncRustlsConnector {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let constructeur = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("les versions de protocole par défaut de rustls existent");
    let config = if ignorer {
        constructeur
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(TousCertificats((*provider).clone())))
            .with_no_client_auth()
    } else {
        let mut racines = rustls::RootCertStore::empty();
        racines.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        constructeur.with_root_certificates(racines).with_no_client_auth()
    };
    AsyncRustlsConnector::from(suppaftp::tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// Se connecte selon le choix du serveur (`tls`), puis mène la session. Le
/// timeout ne couvre que la connexion (et le handshake TLS) : une fois ouvert,
/// la session vit tant que l'onglet.
async fn mener(
    onglet: u32,
    cible: Cible,
    commandes: mpsc::UnboundedReceiver<Commande>,
) -> Result<(), String> {
    emettre(Evenement::Etat { onglet, etat: Etat::Connexion });
    match cible.tls {
        Tls::Clair => mener_clair(onglet, cible, commandes).await,
        Tls::Explicite => mener_explicite(onglet, cible, commandes).await,
    }
}

/// FTP clair : `connect` résout le nom ASYNCHRONEMENTE (le `ToSocketAddrs` de
/// tokio), donc un nom qui ne répond pas nebloque pas le runtime — le timeout
/// global suffit, pas besoin de `connect_timeout`.
async fn mener_clair(
    onglet: u32,
    cible: Cible,
    commandes: mpsc::UnboundedReceiver<Commande>,
) -> Result<(), String> {
    let connexion =
        tokio::time::timeout(DELAI_CONNEXION, AsyncFtpStream::connect((cible.hote.as_str(), cible.port)));
    let mut ftp = match connexion.await {
        Err(_) => return Err(format!("{}:{} ne répond pas.", cible.hote, cible.port)),
        Ok(resultat) => resultat.map_err(texte_erreur)?,
    };
    ouvrir(&mut ftp, onglet, &cible).await?;
    boucle(&mut ftp, onglet, commandes).await
}

/// FTPS explicite : connexion claire puis `AUTH TLS` → handshake rustls →
/// `PBSZ 0` → `PROT P`, le tout dans le MÊME timeout (le handshake peut
/// traîner sur un certificat qui expire mal).
async fn mener_explicite(
    onglet: u32,
    cible: Cible,
    commandes: mpsc::UnboundedReceiver<Commande>,
) -> Result<(), String> {
    let connecteur = connecteur_rustls(cible.ignorer_certificat);
    let connexion = tokio::time::timeout(DELAI_CONNEXION, async {
        let clair = AsyncRustlsFtpStream::connect((cible.hote.as_str(), cible.port)).await?;
        clair.into_secure(connecteur, cible.hote.as_str()).await
    });
    let mut ftp = match connexion.await {
        Err(_) => return Err(format!("{}:{} ne répond pas.", cible.hote, cible.port)),
        Ok(resultat) => resultat.map_err(texte_erreur)?,
    };
    ouvrir(&mut ftp, onglet, &cible).await?;
    boucle(&mut ftp, onglet, commandes).await
}

/// Identification, puis MODE BINAIRE : suppaftp démarre en ASCII, qui
/// corromprait n'importe quel fichier non textuel.
async fn ouvrir<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    cible: &Cible,
) -> Result<(), String> {
    emettre(Evenement::Etat { onglet, etat: Etat::Authentification });
    ftp.login(cible.utilisateur.as_str(), cible.mot_de_passe.as_str())
        .await
        .map_err(texte_erreur)?;
    ftp.transfer_type(FileType::Image).await.map_err(texte_erreur)?;
    emettre(Evenement::Etat { onglet, etat: Etat::Ouvert });
    Ok(())
}

/// **Boucle de requêtes séquentielle** : la connexion de contrôle ne peut pas
/// entrelacer deux commandes, et FTP n'a pas d'entrées à relayer entre elles.
/// Un `Fermer` pendant un transfert prend effet à sa fin — un
/// `TransferStream` inachevé bloque de toute façon la connexion
/// (`DataConnectionAlreadyOpen`), c'est le prix du protocole.
async fn boucle<T: TokioTlsStream + Send>(
    ftp: &mut ImplAsyncFtpStream<T>,
    onglet: u32,
    mut commandes: mpsc::UnboundedReceiver<Commande>,
) -> Result<(), String> {
    while let Some(commande) = commandes.recv().await {
        match commande {
            Commande::Fermer => break,
            Commande::Ftp(requete) => {
                let reponse = traiter(ftp, onglet, requete).await;
                emettre(Evenement::Ftp { onglet, reponse });
            }
        }
    }
    let _ = ftp.quit().await;
    Ok(())
}

#[cfg(test)]
mod tests;