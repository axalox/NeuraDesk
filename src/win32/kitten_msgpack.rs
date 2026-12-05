//! Un lecteur MessagePack minimal, pour les fichiers de modèle de spaCy (`srsly`) : entiers, textes,
//! octets, listes, cartes, et le tableau numpy encodé en carte `{nd, type, shape, data}`.
//! Aucune dépendance : on ne lit que ce que ces fichiers contiennent, et tout le reste est une erreur.

const PROFONDEUR_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum Valeur {
    Nul,
    Booleen(bool),
    Entier(i128),
    Flottant(f64),
    Texte(String),
    Octets(Vec<u8>),
    Liste(Vec<Valeur>),
    Carte(Vec<(Valeur, Valeur)>),
}

impl Valeur {
    /// La valeur d'une clé de carte, que la clé soit un texte, des octets ou un entier.
    pub fn cle(&self, nom: &str) -> Option<&Valeur> {
        let Valeur::Carte(c) = self else { return None };
        c.iter().find(|(k, _)| match k {
            Valeur::Texte(t) => t == nom,
            Valeur::Octets(o) => o == nom.as_bytes(),
            _ => false,
        }).map(|(_, v)| v)
    }

    pub fn entier(&self, n: i128) -> Option<&Valeur> {
        let Valeur::Carte(c) = self else { return None };
        c.iter().find(|(k, _)| *k == Valeur::Entier(n)).map(|(_, v)| v)
    }

    pub fn texte(&self) -> Option<&str> {
        match self {
            Valeur::Texte(t) => Some(t),
            _ => None,
        }
    }

    pub fn liste(&self) -> Option<&[Valeur]> {
        match self {
            Valeur::Liste(l) => Some(l),
            _ => None,
        }
    }

    pub fn carte(&self) -> Option<&[(Valeur, Valeur)]> {
        match self {
            Valeur::Carte(c) => Some(c),
            _ => None,
        }
    }

    /// Un tableau numpy `float32` de srsly : `(forme, valeurs)`.
    pub fn tableau_f32(&self) -> Option<(Vec<usize>, Vec<f32>)> {
        if self.cle("nd")? != &Valeur::Booleen(true) {
            return None;
        }
        let genre = match self.cle("type")? {
            Valeur::Texte(t) => t.clone(),
            Valeur::Octets(o) => String::from_utf8_lossy(o).into_owned(),
            _ => return None,
        };
        if genre != "<f4" {
            return None;
        }
        let forme: Vec<usize> = self.cle("shape")?.liste()?.iter().map(|v| if let Valeur::Entier(n) = v { usize::try_from(*n).ok() } else { None }).collect::<Option<_>>()?;
        let Valeur::Octets(o) = self.cle("data")? else { return None };
        if forme.iter().try_fold(1usize, |a, d| a.checked_mul(*d)).and_then(|n| n.checked_mul(4)) != Some(o.len()) {
            return None;
        }
        Some((forme, o.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()))
    }
}

struct Lecteur<'a> {
    octets: &'a [u8],
    position: usize,
}

impl<'a> Lecteur<'a> {
    fn prendre(&mut self, n: usize) -> Result<&'a [u8], String> {
        let fin = self.position.checked_add(n).filter(|f| *f <= self.octets.len()).ok_or("MessagePack tronqué")?;
        let r = &self.octets[self.position..fin];
        self.position = fin;
        Ok(r)
    }

    fn entier_non_signe(&mut self, n: usize) -> Result<u64, String> {
        Ok(self.prendre(n)?.iter().fold(0u64, |a, b| (a << 8) | u64::from(*b)))
    }

    fn texte(&mut self, n: usize) -> Result<Valeur, String> {
        let o = self.prendre(n)?;
        Ok(Valeur::Texte(String::from_utf8(o.to_vec()).map_err(|_| "texte MessagePack non UTF-8")?))
    }

    fn octets(&mut self, n: usize) -> Result<Valeur, String> {
        Ok(Valeur::Octets(self.prendre(n)?.to_vec()))
    }

    fn liste(&mut self, n: usize, profondeur: usize) -> Result<Valeur, String> {
        // Chaque élément occupe au moins un octet : une taille annoncée plus grande est un mensonge.
        if n > self.octets.len() - self.position {
            return Err("liste MessagePack plus grande que le fichier".into());
        }
        (0..n).map(|_| self.valeur(profondeur + 1)).collect::<Result<Vec<_>, _>>().map(Valeur::Liste)
    }

    fn carte(&mut self, n: usize, profondeur: usize) -> Result<Valeur, String> {
        if n > (self.octets.len() - self.position) / 2 {
            return Err("carte MessagePack plus grande que le fichier".into());
        }
        (0..n).map(|_| Ok((self.valeur(profondeur + 1)?, self.valeur(profondeur + 1)?))).collect::<Result<Vec<_>, String>>().map(Valeur::Carte)
    }

    fn valeur(&mut self, profondeur: usize) -> Result<Valeur, String> {
        if profondeur > PROFONDEUR_MAX {
            return Err("MessagePack trop imbriqué".into());
        }
        let b = self.prendre(1)?[0];
        match b {
            0x00..=0x7f => Ok(Valeur::Entier(i128::from(b))),
            0x80..=0x8f => self.carte(usize::from(b & 0x0f), profondeur),
            0x90..=0x9f => self.liste(usize::from(b & 0x0f), profondeur),
            0xa0..=0xbf => self.texte(usize::from(b & 0x1f)),
            0xc0 => Ok(Valeur::Nul),
            0xc2 => Ok(Valeur::Booleen(false)),
            0xc3 => Ok(Valeur::Booleen(true)),
            0xc4 => { let n = self.entier_non_signe(1)? as usize; self.octets(n) }
            0xc5 => { let n = self.entier_non_signe(2)? as usize; self.octets(n) }
            0xc6 => { let n = self.entier_non_signe(4)? as usize; self.octets(n) }
            0xca => Ok(Valeur::Flottant(f64::from(f32::from_bits(self.entier_non_signe(4)? as u32)))),
            0xcb => Ok(Valeur::Flottant(f64::from_bits(self.entier_non_signe(8)?))),
            0xcc => Ok(Valeur::Entier(i128::from(self.entier_non_signe(1)?))),
            0xcd => Ok(Valeur::Entier(i128::from(self.entier_non_signe(2)?))),
            0xce => Ok(Valeur::Entier(i128::from(self.entier_non_signe(4)?))),
            0xcf => Ok(Valeur::Entier(i128::from(self.entier_non_signe(8)?))),
            0xd0 => Ok(Valeur::Entier(i128::from(self.entier_non_signe(1)? as u8 as i8))),
            0xd1 => Ok(Valeur::Entier(i128::from(self.entier_non_signe(2)? as u16 as i16))),
            0xd2 => Ok(Valeur::Entier(i128::from(self.entier_non_signe(4)? as u32 as i32))),
            0xd3 => Ok(Valeur::Entier(i128::from(self.entier_non_signe(8)? as i64))),
            0xd9 => { let n = self.entier_non_signe(1)? as usize; self.texte(n) }
            0xda => { let n = self.entier_non_signe(2)? as usize; self.texte(n) }
            0xdb => { let n = self.entier_non_signe(4)? as usize; self.texte(n) }
            0xdc => { let n = self.entier_non_signe(2)? as usize; self.liste(n, profondeur) }
            0xdd => { let n = self.entier_non_signe(4)? as usize; self.liste(n, profondeur) }
            0xde => { let n = self.entier_non_signe(2)? as usize; self.carte(n, profondeur) }
            0xdf => { let n = self.entier_non_signe(4)? as usize; self.carte(n, profondeur) }
            0xe0..=0xff => Ok(Valeur::Entier(i128::from(b as i8))),
            autre => Err(format!("type MessagePack non pris en charge : 0x{autre:02x}")),
        }
    }
}

/// Lit UNE valeur et refuse les octets en trop.
pub fn lire(octets: &[u8]) -> Result<Valeur, String> {
    let mut l = Lecteur { octets, position: 0 };
    let v = l.valeur(0)?;
    if l.position != octets.len() {
        return Err("octets en trop après la valeur MessagePack".into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_types_de_base_se_lisent() {
        assert_eq!(lire(&[0x05]).unwrap(), Valeur::Entier(5));
        assert_eq!(lire(&[0xff]).unwrap(), Valeur::Entier(-1));
        assert_eq!(lire(&[0xcf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).unwrap(), Valeur::Entier(u64::MAX.into()));
        assert_eq!(lire(&[0xa2, b'h', b'i']).unwrap(), Valeur::Texte("hi".into()));
        assert_eq!(lire(&[0x92, 0x01, 0xc3]).unwrap(), Valeur::Liste(vec![Valeur::Entier(1), Valeur::Booleen(true)]));
        let c = lire(&[0x81, 0xa1, b'k', 0xc4, 0x01, 0x07]).unwrap();
        assert_eq!(c.cle("k"), Some(&Valeur::Octets(vec![7])));
    }

    #[test]
    fn un_fichier_tronque_ou_menteur_est_refuse_sans_paniquer() {
        assert!(lire(&[]).is_err());
        assert!(lire(&[0xa5, b'a']).is_err());
        assert!(lire(&[0xdd, 0xff, 0xff, 0xff, 0xff]).is_err(), "une liste de 4 milliards d'éléments");
        assert!(lire(&[0xdf, 0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(lire(&[0x01, 0x02]).is_err(), "octets en trop");
        assert!(lire(&[0xc1]).is_err());
        let profond = vec![0x91; 100];
        assert!(lire(&profond).is_err(), "imbrication sans fin");
    }

    #[test]
    fn un_tableau_numpy_f32_se_decode() {
        let mut o = vec![0x85];
        o.extend([0xc4, 2, b'n', b'd', 0xc3]);
        o.extend([0xc4, 4, b't', b'y', b'p', b'e', 0xa3, b'<', b'f', b'4']);
        o.extend([0xc4, 4, b'k', b'i', b'n', b'd', 0xc4, 0]);
        o.extend([0xc4, 5, b's', b'h', b'a', b'p', b'e', 0x92, 1, 2]);
        o.extend([0xc4, 4, b'd', b'a', b't', b'a', 0xc4, 8]);
        o.extend(1.5f32.to_le_bytes());
        o.extend((-2.0f32).to_le_bytes());
        let (forme, v) = lire(&o).unwrap().tableau_f32().unwrap();
        assert_eq!((forme, v), (vec![1, 2], vec![1.5, -2.0]));
    }
}
