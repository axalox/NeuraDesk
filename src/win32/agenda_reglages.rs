//! **LES RÉGLAGES DE SYNCHRONISATION DE L'AGENDA** : avec qui on s'échange l'agenda, sous quel
//! jeton, et si ce PC écoute. Pur et testé ; `agenda_sync` s'occupe du disque (DPAPI) et du réseau.
//!
//! ⭐ **DEUX MODES, UNE SEULE LISTE** : un serveur (le LXC) et un autre PC sont tous deux des
//! « cibles » `hôte:port` ; la différence est seulement que le serveur est toujours allumé.
//! - `cibles` : ce que l'INVITATION a donné (de confiance : l'utilisateur l'a collée) ;
//! - `pairs` : les PC APPRIS au fil des échanges. ⛔ Ils viennent d'un autre PC, donc seule la
//!   forme `100.64.0.0/10:port` (Tailscale) est acceptée, et la liste est bornée : sinon quiconque
//!   a le jeton ferait envoyer ce jeton (`Bearer`) à des hôtes de son choix.
//!
//! ⭐ **L'INVITATION EST UN CODE À COLLER** : `NDAG1.` + base64 d'un JSON `{jeton, cibles}`.

use std::net::{Ipv4Addr, SocketAddrV4};

use base64::Engine;
use serde_json::{json, Value};

/// Le port d'écoute par défaut d'un PC.
pub const PORT_DEFAUT: u16 = 8766;
/// Au plus ce nombre de PC appris.
pub const PAIRS_MAX: usize = 16;
/// Au plus ce nombre de cibles dans une invitation.
pub const CIBLES_MAX: usize = 8;
const PREFIXE_INVITATION: &str = "NDAG1.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reglages {
    /// Le jeton du groupe (clair en mémoire, chiffré par DPAPI sur le disque).
    pub jeton: String,
    pub cibles: Vec<String>,
    pub pairs: Vec<String>,
    /// Ce PC reçoit-il les échanges des autres PC ?
    pub ecoute: bool,
    pub port: u16,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages { jeton: String::new(), cibles: Vec::new(), pairs: Vec::new(), ecoute: false, port: PORT_DEFAUT }
    }
}

/// Adresse de Tailscale : `100.64.0.0/10`.
pub fn est_tailscale(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

/// Un PC appris : `a.b.c.d:port` avec une adresse Tailscale, rien d'autre.
pub fn pair_valide(texte: &str) -> Option<SocketAddrV4> {
    let adresse: SocketAddrV4 = texte.trim().parse().ok()?;
    (est_tailscale(*adresse.ip()) && adresse.port() >= 1024).then_some(adresse)
}

/// Une cible collée dans une invitation ou saisie : `hôte:port`, l'hôte en lettres, chiffres,
/// points et tirets (un nom MagicDNS ou une adresse). Ni schéma, ni chemin, ni identifiants.
pub fn cible_valide(texte: &str) -> Option<String> {
    let texte = texte.trim().to_ascii_lowercase();
    let (hote, port) = texte.rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|p| *p >= 1024)?;
    let hote_ok = !hote.is_empty()
        && hote.len() <= 100
        && !hote.starts_with(['.', '-'])
        && hote.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-');
    hote_ok.then(|| format!("{hote}:{port}"))
}

impl Reglages {
    /// Toutes les adresses à contacter, sans doublon, sauf `moi` (`ip:port` de ce PC).
    pub fn destinations(&self, moi: Option<&str>) -> Vec<String> {
        let mut vues: Vec<String> = Vec::new();
        for adresse in self.cibles.iter().chain(&self.pairs) {
            if Some(adresse.as_str()) != moi && !vues.contains(adresse) {
                vues.push(adresse.clone());
            }
        }
        vues
    }

    /// Retient un PC appris (rend `true` s'il est nouveau). Refuse ce qui n'a pas la forme Tailscale,
    /// ce PC lui-même, et au-delà de `PAIRS_MAX`.
    pub fn apprendre(&mut self, texte: &str, moi: Option<&str>) -> bool {
        let Some(adresse) = pair_valide(texte) else { return false };
        let adresse = adresse.to_string();
        if Some(adresse.as_str()) == moi || self.pairs.contains(&adresse) || self.cibles.contains(&adresse) || self.pairs.len() >= PAIRS_MAX {
            return false;
        }
        self.pairs.push(adresse);
        true
    }

    pub fn invitation(&self, moi: Option<&str>) -> String {
        // Le PC qui invite se donne comme cible s'il écoute ; ses propres cibles suivent.
        let mut cibles: Vec<String> = moi.filter(|_| self.ecoute).map(str::to_string).into_iter().collect();
        for c in self.destinations(moi) {
            if !cibles.contains(&c) {
                cibles.push(c);
            }
        }
        cibles.truncate(CIBLES_MAX);
        let corps = json!({ "jeton": self.jeton, "cibles": cibles }).to_string();
        format!("{PREFIXE_INVITATION}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(corps))
    }

    /// Lit un code d'invitation (espaces et retours à la ligne ignorés : un code collé depuis un
    /// message est souvent coupé).
    pub fn depuis_invitation(code: &str) -> Option<Reglages> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let brut = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(code.strip_prefix(PREFIXE_INVITATION)?).ok()?;
        let v: Value = serde_json::from_slice(&brut).ok()?;
        let jeton = v.get("jeton")?.as_str().filter(|j| jeton_valide(j))?.to_string();
        let cibles: Vec<String> = v.get("cibles")?.as_array()?.iter().filter_map(Value::as_str).filter_map(cible_valide).take(CIBLES_MAX).collect();
        (!cibles.is_empty()).then(|| Reglages { jeton, cibles, ..Reglages::default() })
    }
}

/// Un jeton : 16 à 128 caractères sans espace ni caractère de contrôle.
pub fn jeton_valide(j: &str) -> bool {
    (16..=128).contains(&j.len()) && j.bytes().all(|c| c.is_ascii_graphic())
}

/// Un nouveau jeton de groupe (deux GUID).
pub fn nouveau_jeton() -> String {
    format!("{}{}", crate::win32::agenda_partage::nouvel_id(), crate::win32::agenda_partage::nouvel_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jeton() -> String {
        "a".repeat(32)
    }

    #[test]
    fn seules_les_adresses_tailscale_sont_apprises() {
        assert!(pair_valide("100.64.0.1:8766").is_some());
        assert!(pair_valide("100.127.255.254:9000").is_some());
        for mauvaise in ["100.128.0.1:8766", "100.63.0.1:8766", "192.168.1.5:8766", "10.0.0.1:8766", "127.0.0.1:8766", "100.64.0.1", "100.64.0.1:80", "evil.example:8766", "http://100.64.0.1:8766"] {
            assert!(pair_valide(mauvaise).is_none(), "{mauvaise}");
        }
    }

    #[test]
    fn une_cible_est_un_hote_et_un_port_sans_rien_d_autre() {
        assert_eq!(cible_valide("  Agenda.Tail1234.ts.net:8765 ").as_deref(), Some("agenda.tail1234.ts.net:8765"));
        assert_eq!(cible_valide("100.64.0.9:8766").as_deref(), Some("100.64.0.9:8766"));
        for mauvaise in ["http://x:8765", "x:80", "x", ":8765", "x/y:8765", "u@x:8765", "-x:8765", "x y:8765", "x:99999"] {
            assert!(cible_valide(mauvaise).is_none(), "{mauvaise}");
        }
    }

    #[test]
    fn l_invitation_fait_l_aller_retour_meme_coupee_en_lignes() {
        let r = Reglages { jeton: jeton(), cibles: vec!["100.64.0.2:8766".into()], ecoute: true, ..Reglages::default() };
        let code = r.invitation(Some("100.64.0.1:8766"));
        assert!(code.starts_with("NDAG1."));
        let coupe = format!("  {}\n{}\r\n", &code[..20], &code[20..]);
        let lu = Reglages::depuis_invitation(&coupe).unwrap();
        assert_eq!(lu.jeton, jeton());
        assert_eq!(lu.cibles, vec!["100.64.0.1:8766".to_string(), "100.64.0.2:8766".to_string()]);
    }

    #[test]
    fn un_pc_qui_n_ecoute_pas_ne_se_donne_pas_en_cible() {
        let r = Reglages { jeton: jeton(), cibles: vec!["agenda.ts.net:8765".into()], ecoute: false, ..Reglages::default() };
        let lu = Reglages::depuis_invitation(&r.invitation(Some("100.64.0.1:8766"))).unwrap();
        assert_eq!(lu.cibles, vec!["agenda.ts.net:8765".to_string()]);
    }

    #[test]
    fn une_invitation_abimee_est_refusee() {
        for mauvais in ["", "NDAG1.", "NDAG1.!!!", "AUTRE.eyJ9", "NDAG1.e30"] {
            assert!(Reglages::depuis_invitation(mauvais).is_none(), "{mauvais}");
        }
        let b = |v: Value| format!("NDAG1.{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string()));
        assert!(Reglages::depuis_invitation(&b(json!({ "jeton": "court", "cibles": ["x.ts.net:8765"] }))).is_none());
        assert!(Reglages::depuis_invitation(&b(json!({ "jeton": jeton(), "cibles": [] }))).is_none());
        assert!(Reglages::depuis_invitation(&b(json!({ "jeton": jeton(), "cibles": ["http://evil/"] }))).is_none());
        assert!(Reglages::depuis_invitation(&b(json!({ "jeton": jeton(), "cibles": ["x.ts.net:8765"] }))).is_some());
    }

    #[test]
    fn les_pairs_appris_sont_bornes_sans_doublon_et_sans_soi_meme() {
        let mut r = Reglages::default();
        assert!(r.apprendre("100.64.0.2:8766", Some("100.64.0.1:8766")));
        assert!(!r.apprendre("100.64.0.2:8766", None), "doublon");
        assert!(!r.apprendre("100.64.0.1:8766", Some("100.64.0.1:8766")), "soi-même");
        assert!(!r.apprendre("8.8.8.8:8766", None));
        for i in 3..40 {
            r.apprendre(&format!("100.64.0.{i}:8766"), None);
        }
        assert_eq!(r.pairs.len(), PAIRS_MAX);
    }

    #[test]
    fn les_destinations_n_ont_ni_doublon_ni_soi() {
        let r = Reglages { cibles: vec!["a.ts.net:8765".into(), "100.64.0.1:8766".into()], pairs: vec!["100.64.0.1:8766".into(), "100.64.0.2:8766".into()], ..Reglages::default() };
        assert_eq!(r.destinations(Some("100.64.0.2:8766")), vec!["a.ts.net:8765".to_string(), "100.64.0.1:8766".to_string()]);
    }

    #[test]
    fn un_jeton_neuf_est_valide() {
        assert!(jeton_valide(&nouveau_jeton()));
        assert_ne!(nouveau_jeton(), nouveau_jeton());
        assert!(!jeton_valide("a b c d e f g h i j k l m n o p"));
    }
}
