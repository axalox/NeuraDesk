//! Les SERVEURS ENREGISTRÉS de l'applet FTP (voir `win32::ftp`, qui porte le
//! client, et `docs/plans/ftp.md`) — `ftp.toml`.
//!
//! ⛔ **LE MOT DE PASSE NE QUITTE JAMAIS RUST EN CLAIR.** Chiffré par **DPAPI**
//! (`CryptProtectData`, lié à la session Windows de l'utilisateur) avant d'être
//! écrit, jamais renvoyé à la page (elle ne reçoit que `motDePasseDefini`),
//! jamais journalisé, jamais dans une URL. Le chiffrement lui-même est celui de
//! `ssh_serveurs` (DRY — une seule copie de `CryptProtectData`).
//!
//! Modèle : `ssh_serveurs`, mot pour mot. La différence vient du protocole :
//! pas de méthode d'authentification ni de clé, à la place le CHOIX TLS par
//! serveur (`clair` | `explicite`) et `ignorer_certificat` — un choix EXPLICITE,
//! jamais un TOFU implicite.

use std::cell::RefCell;

use crate::config;
use crate::win32::ftp::{Cible, Tls};
use crate::win32::ssh_serveurs::{chiffrer, dechiffrer};

const FICHIER: &str = "ftp.toml";
pub const PORT_DEFAUT: u16 = 21;

/// `clair` | `explicite` — les deux mots que la page envoie et que `ftp.toml`
/// écrit. ⛔ Jamais de FTPS implicite (port 990), donc jamais de troisième mot.
pub fn nom_de_tls(tls: Tls) -> &'static str {
    match tls {
        Tls::Clair => "clair",
        Tls::Explicite => "explicite",
    }
}

fn tls_depuis_nom(nom: &str) -> Option<Tls> {
    match nom {
        "clair" => Some(Tls::Clair),
        "explicite" => Some(Tls::Explicite),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Serveur {
    pub id: u32,
    pub nom: String,
    pub hote: String,
    pub port: u16,
    pub utilisateur: String,
    pub tls: Tls,
    /// Accepter n'importe quel certificat — choix EXPLICITE par serveur, pour
    /// les vieilles box à certificat auto-signé. Jamais implicite.
    pub ignorer_certificat: bool,
    /// Mot de passe, CHIFFRÉ DPAPI puis base64 — tel qu'écrit dans `ftp.toml`.
    secret: Option<String>,
}

impl Serveur {
    pub fn mot_de_passe_defini(&self) -> bool {
        self.secret.is_some()
    }

    /// Le libellé d'un onglet : le nom donné, à défaut `utilisateur@hôte`.
    pub fn libelle(&self) -> String {
        if self.nom.trim().is_empty() {
            format!("{}@{}", self.utilisateur, self.hote)
        } else {
            self.nom.clone()
        }
    }

    /// La cible de connexion. `secret_saisi` (tapé à la connexion, jamais
    /// enregistré) passe avant le secret enregistré. `Err` : il manque le mot de
    /// passe — la page doit le demander.
    pub fn cible(&self, secret_saisi: Option<String>) -> Result<Cible, String> {
        let mot_de_passe = secret_saisi
            .or_else(|| self.secret.as_deref().and_then(dechiffrer))
            .ok_or("Mot de passe requis.")?;
        Ok(Cible {
            hote: self.hote.trim().to_string(),
            port: self.port,
            utilisateur: self.utilisateur.trim().to_string(),
            mot_de_passe,
            tls: self.tls,
            ignorer_certificat: self.ignorer_certificat,
        })
    }
}

/// Ce que le formulaire de la page envoie (JSON, par le canal POST — jamais
/// dans une URL, qui passerait par le journal).
#[derive(Debug, Default, PartialEq)]
pub struct Fiche {
    /// 0 = nouveau serveur.
    pub id: u32,
    pub nom: String,
    pub hote: String,
    pub port: Option<u16>,
    pub utilisateur: String,
    /// `clair` | `explicite` (vide ⇒ `clair`).
    pub tls: String,
    pub ignorer_certificat: bool,
    /// `None` : garder le mot de passe enregistré ; `Some("")` : l'effacer.
    pub secret: Option<String>,
}

impl Fiche {
    pub fn depuis_json(octets: &[u8]) -> Result<Fiche, String> {
        let v: serde_json::Value =
            serde_json::from_slice(octets).map_err(|_| "Formulaire illisible.".to_string())?;
        let texte = |cle: &str| v.get(cle).and_then(|x| x.as_str()).unwrap_or("").to_string();
        Ok(Fiche {
            id: v.get("id").and_then(|x| x.as_u64()).and_then(|x| u32::try_from(x).ok()).unwrap_or(0),
            nom: texte("nom"),
            hote: texte("hote"),
            port: match v.get("port") {
                None | Some(serde_json::Value::Null) => None,
                Some(p) => Some(
                    p.as_u64()
                        .or_else(|| p.as_str().and_then(|s| s.trim().parse().ok()))
                        .and_then(|p| u16::try_from(p).ok())
                        .ok_or("Port invalide (1 à 65535).")?,
                ),
            },
            utilisateur: texte("utilisateur"),
            tls: texte("tls"),
            ignorer_certificat: v.get("ignorerCertificat").and_then(|x| x.as_bool()).unwrap_or(false),
            secret: v.get("secret").and_then(|x| x.as_str()).map(str::to_string),
        })
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Serveurs {
    pub liste: Vec<Serveur>,
}

impl Serveurs {
    pub fn trouver(&self, id: u32) -> Option<&Serveur> {
        self.liste.iter().find(|s| s.id == id)
    }

    /// Ajoute (`id == 0`) ou modifie un serveur ; rend son numéro.
    pub fn enregistrer(&mut self, fiche: Fiche) -> Result<u32, String> {
        let hote = fiche.hote.trim().to_string();
        let utilisateur = fiche.utilisateur.trim().to_string();
        if hote.is_empty() {
            return Err("Indiquez l'adresse du serveur.".into());
        }
        if hote.contains(char::is_whitespace) {
            return Err("L'adresse du serveur ne peut pas contenir d'espace.".into());
        }
        if utilisateur.is_empty() {
            return Err("Indiquez l'identifiant.".into());
        }
        let tls = if fiche.tls.trim().is_empty() {
            Tls::default()
        } else {
            tls_depuis_nom(fiche.tls.trim()).ok_or("Sécurité inconnue.")?
        };
        let port = fiche.port.filter(|&p| p != 0).unwrap_or(PORT_DEFAUT);
        let secret = match fiche.secret {
            None => None,
            Some(s) if s.is_empty() => Some(None),
            Some(s) => Some(Some(chiffrer(&s).ok_or("Le mot de passe n'a pas pu être chiffré.")?)),
        };
        let id =
            if fiche.id == 0 { self.liste.iter().map(|s| s.id).max().unwrap_or(0) + 1 } else { fiche.id };
        let existant = self.liste.iter().position(|s| s.id == id);
        if fiche.id != 0 && existant.is_none() {
            return Err("Ce serveur n'existe plus.".into());
        }
        let ancien_secret = existant.and_then(|i| self.liste[i].secret.clone());
        let serveur = Serveur {
            id,
            nom: fiche.nom.trim().to_string(),
            hote,
            port,
            utilisateur,
            tls,
            ignorer_certificat: fiche.ignorer_certificat,
            secret: secret.unwrap_or(ancien_secret),
        };
        match existant {
            Some(i) => self.liste[i] = serveur,
            None => self.liste.push(serveur),
        }
        Ok(id)
    }

    pub fn supprimer(&mut self, id: u32) {
        self.liste.retain(|s| s.id != id);
    }
}

// ---------------------------------------------------------------------------
// ftp.toml
// ---------------------------------------------------------------------------

fn depuis_toml(texte: &str) -> Serveurs {
    let Ok(table) = texte.parse::<toml::Table>() else { return Serveurs::default() };
    let s = |v: &toml::Value, cle: &str| v.get(cle).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let liste = table
        .get("serveurs")
        .and_then(|v| v.as_array())
        .map(|lignes| {
            lignes
                .iter()
                .filter_map(|v| {
                    let id = u32::try_from(v.get("id")?.as_integer()?).ok().filter(|&id| id != 0)?;
                    Some(Serveur {
                        id,
                        nom: s(v, "nom"),
                        hote: s(v, "hote"),
                        port: v
                            .get("port")
                            .and_then(|x| x.as_integer())
                            .and_then(|p| u16::try_from(p).ok())
                            .unwrap_or(PORT_DEFAUT),
                        utilisateur: s(v, "utilisateur"),
                        tls: tls_depuis_nom(&s(v, "tls")).unwrap_or_default(),
                        ignorer_certificat: v.get("ignorer_certificat").and_then(|x| x.as_bool()).unwrap_or(false),
                        secret: Some(s(v, "secret")).filter(|x| !x.is_empty()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Serveurs { liste }
}

fn vers_toml(serveurs: &Serveurs) -> String {
    use toml::Value;
    let lignes = serveurs
        .liste
        .iter()
        .map(|s| {
            let mut t = toml::Table::new();
            t.insert("id".into(), Value::Integer(s.id as i64));
            t.insert("nom".into(), Value::String(s.nom.clone()));
            t.insert("hote".into(), Value::String(s.hote.clone()));
            t.insert("port".into(), Value::Integer(s.port as i64));
            t.insert("utilisateur".into(), Value::String(s.utilisateur.clone()));
            t.insert("tls".into(), Value::String(nom_de_tls(s.tls).into()));
            t.insert("ignorer_certificat".into(), Value::Boolean(s.ignorer_certificat));
            if let Some(secret) = &s.secret {
                t.insert("secret".into(), Value::String(secret.clone()));
            }
            Value::Table(t)
        })
        .collect();
    let mut table = toml::Table::new();
    table.insert("serveurs".into(), Value::Array(lignes));
    toml::to_string(&table).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// L'ÉTAT DE L'APPLICATION
// ---------------------------------------------------------------------------

thread_local! {
    static ETAT: RefCell<Serveurs> = RefCell::new(Serveurs::default());
}

/// Relit `ftp.toml` — une fois, au démarrage (voir `app::run`).
pub fn charger() {
    let texte =
        config::config_path(FICHIER).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    ETAT.with(|e| *e.borrow_mut() = depuis_toml(&texte));
}

pub fn lire<R>(f: impl FnOnce(&Serveurs) -> R) -> R {
    ETAT.with(|e| f(&e.borrow()))
}

/// Modifie l'état PUIS l'enregistre — le seul chemin d'écriture.
pub fn modifier<R>(f: impl FnOnce(&mut Serveurs) -> R) -> R {
    ETAT.with(|e| {
        let mut serveurs = e.borrow_mut();
        let r = f(&mut serveurs);
        if !config::write_config_atomique(FICHIER, vers_toml(&serveurs)) {
            crate::diag!("[ftp] ftp.toml n'a pas pu être écrit");
        }
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fiche(id: u32, secret: Option<&str>) -> Fiche {
        Fiche {
            id,
            nom: "Maison".into(),
            hote: " box.local ".into(),
            port: None,
            utilisateur: "moi".into(),
            tls: "clair".into(),
            ignorer_certificat: false,
            secret: secret.map(str::to_string),
        }
    }

    #[test]
    fn ajouter_modifier_et_garder_le_mot_de_passe() {
        let mut serveurs = Serveurs::default();
        let id = serveurs.enregistrer(fiche(0, Some("sésame"))).unwrap();
        assert_eq!(id, 1);
        let s = serveurs.trouver(1).unwrap();
        assert_eq!((s.hote.as_str(), s.port), ("box.local", PORT_DEFAUT), "adresse rognée, port 21");
        assert!(s.mot_de_passe_defini());

        // Modifier sans renvoyer le secret le GARDE.
        let mut modif = fiche(1, None);
        modif.port = Some(2121);
        serveurs.enregistrer(modif).unwrap();
        assert_eq!(serveurs.trouver(1).unwrap().port, 2121);
        assert_eq!(serveurs.trouver(1).unwrap().cible(None).unwrap().mot_de_passe, "sésame");

        // Un secret vide l'EFFACE ; la connexion le demande alors.
        serveurs.enregistrer(fiche(1, Some(""))).unwrap();
        assert!(!serveurs.trouver(1).unwrap().mot_de_passe_defini());
        assert!(serveurs.trouver(1).unwrap().cible(None).is_err());
        assert!(serveurs.trouver(1).unwrap().cible(Some("tapé".into())).is_ok());

        assert_eq!(serveurs.enregistrer(fiche(0, None)).unwrap(), 2, "numéro suivant");
        serveurs.supprimer(1);
        assert_eq!(serveurs.liste.iter().map(|s| s.id).collect::<Vec<_>>(), vec![2]);
        assert!(serveurs.enregistrer(fiche(1, None)).is_err(), "modifier un serveur supprimé");
    }

    #[test]
    fn le_choix_tls_et_le_certificat_voyagent_avec_le_serveur() {
        let mut serveurs = Serveurs::default();
        let mut f = fiche(0, Some("sésame"));
        f.tls = "explicite".into();
        f.ignorer_certificat = true;
        serveurs.enregistrer(f).unwrap();
        let cible = serveurs.trouver(1).unwrap().cible(None).unwrap();
        assert_eq!(cible.tls, Tls::Explicite);
        assert!(cible.ignorer_certificat);

        // Un nom de sécurité inconnu est refusé, pas avalé en silence.
        let mut f = fiche(0, None);
        f.tls = "tls implicite".into();
        assert_eq!(serveurs.enregistrer(f).unwrap_err(), "Sécurité inconnue.");
        assert_eq!(serveurs.liste.len(), 1);
    }

    #[test]
    fn la_fiche_se_lit_depuis_le_json_de_la_page() {
        let f = Fiche::depuis_json(
            br#"{"id":3,"nom":"Box","hote":"box","port":"2121","utilisateur":"moi","tls":"explicite","ignorerCertificat":true,"secret":null}"#,
        )
        .unwrap();
        assert_eq!((f.id, f.port, f.secret), (3, Some(2121), None));
        assert_eq!(f.tls, "explicite");
        assert!(f.ignorer_certificat);
        assert_eq!(Fiche::depuis_json(br#"{"port":""}"#).unwrap_err(), "Port invalide (1 à 65535).");
        assert_eq!(Fiche::depuis_json(br#"{"port":70000}"#).unwrap_err(), "Port invalide (1 à 65535).");
        assert_eq!(Fiche::depuis_json(br#"{"secret":""}"#).unwrap().secret.as_deref(), Some(""));
        // Sans `ignorerCertificat`, le choix par défaut est « non ».
        assert!(!Fiche::depuis_json(br#"{"tls":"clair"}"#).unwrap().ignorer_certificat);
        assert!(Fiche::depuis_json(b"pas du json").is_err());
    }

    #[test]
    fn une_fiche_incomplete_est_refusee() {
        let mut serveurs = Serveurs::default();
        let mut f = fiche(0, None);
        f.hote = "  ".into();
        assert!(serveurs.enregistrer(f).is_err());
        let mut f = fiche(0, None);
        f.hote = "deux mots".into();
        assert!(serveurs.enregistrer(f).is_err());
        let mut f = fiche(0, None);
        f.utilisateur.clear();
        assert!(serveurs.enregistrer(f).is_err());
        assert!(serveurs.liste.is_empty());
    }

    #[test]
    fn ftp_toml_fait_l_aller_retour_sans_le_mot_de_passe_en_clair() {
        let mut serveurs = Serveurs::default();
        serveurs.enregistrer(fiche(0, Some("sésame"))).unwrap();
        let mut explicite = fiche(0, Some("autre"));
        explicite.tls = "explicite".into();
        explicite.ignorer_certificat = true;
        serveurs.enregistrer(explicite).unwrap();
        let texte = vers_toml(&serveurs);
        assert!(!texte.contains("sésame") && !texte.contains("autre"));
        assert!(texte.contains("explicite"));
        assert_eq!(depuis_toml(&texte), serveurs);
        let cible = depuis_toml(&texte).trouver(2).unwrap().cible(None).unwrap();
        assert_eq!(cible.mot_de_passe, "autre");
        assert_eq!(cible.tls, Tls::Explicite);
        assert!(cible.ignorer_certificat);
        assert_eq!(depuis_toml("n'importe quoi"), Serveurs::default());
    }

    #[test]
    fn le_debug_de_la_cible_masque_le_mot_de_passe() {
        let mut serveurs = Serveurs::default();
        serveurs.enregistrer(fiche(0, Some("sésame"))).unwrap();
        let cible = serveurs.trouver(1).unwrap().cible(None).unwrap();
        assert!(!format!("{cible:?}").contains("sésame"));
    }
}