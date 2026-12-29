//! **LA SIGNATURE DES MISES À JOUR** — ce qui prouve qu'une archive vient bien de nous.
//!
//! Une release publie, à côté de l'archive, un MANIFESTE (version, taille, SHA-256) et sa
//! signature ECDSA P-256. La clé publique est ici ; la clé privée n'est ni dans le dépôt ni sur
//! GitHub. Un compte GitHub volé ne suffit donc plus à faire installer un programme.
//!
//! ⛔ **LA CLÉ EST OBLIGATOIRE, SANS REPLI** : une release sans manifeste signé est refusée. Le
//! `.sha256` publié à côté de l'archive ne prouve rien — qui remplace l'une remplace l'autre.
//!
//! La signature est produite par `tools/signer_publication.py` ; la procédure est dans
//! `docs/plans/mises-a-jour.md`.

/// La clé publique de publication, `X || Y`. ⛔ La changer coupe les mises à jour des versions
/// déjà installées : elles ne connaissent que celle-ci.
pub const CLE_PUBLIQUE_HEX: &str = "b2bb8a700723fa7ce821803ae4152921ac09593719d53247a5bb0d2efa1e81f9c3bec0f5b6ef9a67d6e52795b98a2a5cbeefb37570964ca4fc1323b68e9495ad";

/// Les deux assets d'une release signée.
pub const ASSET_MANIFESTE: &str = "NeuraDesk-portable.manifeste";
pub const ASSET_SIGNATURE: &str = "NeuraDesk-portable.manifeste.sig";

/// La première ligne du manifeste : elle en fixe le format.
const ENTETE: &str = "NeuraDesk-manifeste 1";

/// Ce que le manifeste affirme de l'archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifeste {
    pub version: String,
    pub taille: u64,
    pub sha256: String,
}

impl Manifeste {
    /// L'archive reçue est-elle celle qui a été signée ?
    pub fn controler(&self, taille: u64, sha256: &str) -> Result<(), String> {
        if taille != self.taille {
            return Err(format!("archive incomplète : {taille} octets au lieu de {}", self.taille));
        }
        if !sha256.eq_ignore_ascii_case(&self.sha256) {
            return Err("l'archive ne correspond pas au manifeste signé".to_string());
        }
        Ok(())
    }
}

/// **LE SEUL CHEMIN VERS UN [`Manifeste`]** : signature d'abord, sur les octets bruts, lecture
/// ensuite.
///
/// ⛔ La version signée doit être celle de la release ET plus récente que la nôtre : une ancienne
/// release, signée elle aussi, ne doit pas pouvoir être resservie sous un tag neuf.
pub fn manifeste_verifie(octets: &[u8], signature: &[u8], tag: &str, actuelle: &str) -> Result<Manifeste, String> {
    let cle = hexa::<64>(CLE_PUBLIQUE_HEX).ok_or("clé publique illisible")?;
    manifeste_verifie_avec(&cle, octets, signature, tag, actuelle)
}

fn manifeste_verifie_avec(cle: &[u8; 64], octets: &[u8], signature: &[u8], tag: &str, actuelle: &str) -> Result<Manifeste, String> {
    let signature = std::str::from_utf8(signature).ok().and_then(hexa::<64>).ok_or("signature illisible")?;
    if !signature_valide(cle, octets, &signature)? {
        return Err("la signature de la mise à jour n'est pas valide".to_string());
    }
    let manifeste = lire(octets).ok_or("manifeste illisible")?;
    if manifeste.version != tag {
        return Err(format!("le manifeste signé est celui de {}, pas de {tag}", manifeste.version));
    }
    if !super::maj::est_plus_recente(&manifeste.version, actuelle) {
        return Err(format!("{} n'est pas plus récente que {actuelle}", manifeste.version));
    }
    Ok(manifeste)
}

fn lire(octets: &[u8]) -> Option<Manifeste> {
    let mut lignes = std::str::from_utf8(octets).ok()?.lines();
    if lignes.next()? != ENTETE {
        return None;
    }
    let champs: std::collections::HashMap<&str, &str> = lignes.filter_map(|l| l.split_once(" = ")).collect();
    let sha256 = champs.get("sha256")?.to_string();
    hexa::<32>(&sha256)?;
    Some(Manifeste { version: champs.get("version")?.to_string(), taille: champs.get("taille")?.parse().ok()?, sha256 })
}

/// `N` octets écrits en hexadécimal, ni plus ni moins.
fn hexa<const N: usize>(texte: &str) -> Option<[u8; N]> {
    let texte = texte.trim();
    if texte.len() != 2 * N || !texte.bytes().all(|o| o.is_ascii_hexdigit()) {
        return None;
    }
    let mut octets = [0u8; N];
    for (i, octet) in octets.iter_mut().enumerate() {
        *octet = u8::from_str_radix(&texte[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(octets)
}

/// ECDSA P-256 sur le SHA-256 de `donnees` — BCrypt, livré avec Windows. `Err` si BCrypt
/// lui-même échoue : jamais confondu avec une signature acceptée.
fn signature_valide(cle: &[u8; 64], donnees: &[u8], signature: &[u8; 64]) -> Result<bool, String> {
    use windows::Win32::Security::Cryptography::{
        BCryptDestroyKey, BCryptImportKeyPair, BCryptVerifySignature, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE,
        BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE,
    };
    let mut hash = super::maj::Hash256::ouvrir()?;
    hash.ajouter(donnees)?;
    let somme = hexa::<32>(&hash.terminer()?).ok_or("empreinte illisible")?;

    let mut blob = Vec::with_capacity(8 + cle.len());
    blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(cle);
    let mut poignee = BCRYPT_KEY_HANDLE::default();
    // SAFETY : `blob` suit la forme BCRYPT_ECCKEY_BLOB (en-tête de 8 octets, X, Y) ; la poignée
    // est détruite une fois, et seulement si l'import a réussi.
    unsafe {
        BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut poignee, &blob, 0)
            .ok()
            .map_err(|e| format!("clé de signature refusée : {e}"))?;
        let valide = BCryptVerifySignature(poignee, None, &somme, signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(poignee);
        Ok(valide)
    }
}

#[cfg(test)]
#[path = "maj_signature_tests.rs"]
mod tests;
