//! **RECOLLER LES IMAGES D'UNE CAPTURE DÉFILANTE** — la partie PURE (idée d'OddSnap,
//! 2026-12-22 ; rien n'en est copié). `win32::capture_defilante` photographie la
//! zone toutes les ~100 ms pendant que l'utilisateur fait défiler À LA MAIN ; ici
//! on retrouve de combien le contenu a bougé entre deux photos et on bâtit une
//! seule grande image.
//!
//! # La méthode
//!
//! Une image = des lignes de pixels, chacune résumée par une empreinte (FNV-1a).
//! Pour deux photos consécutives, on cherche le décalage `dy` tel que la ligne `y`
//! de la nouvelle soit la ligne `y + dy` de l'ancienne ; on garde celui qui explique
//! le plus de lignes.
//!
//! ⛔ **LES LIGNES UNIFORMES NE COMPTENT PAS** : une ligne blanche ressemble à toutes
//! les autres, elle « concorde » avec n'importe quel décalage. Seules les lignes
//! qui portent quelque chose votent, et il en faut assez (`MIN_LIGNES_UTILES`) —
//! sinon `Perdu` plutôt qu'un recollage au hasard.
//!
//! ⭐ **EN-TÊTE ET PIED FIXES** (`position: sticky`, barres d'outils) : les lignes
//! du haut (resp. du bas) identiques d'une photo à l'autre ne défilent pas. Elles
//! sont écartées du vote, l'en-tête n'est gardé qu'une fois (en haut), et le pied
//! n'est posé qu'à la FIN (`terminer`) — sinon il se répéterait à chaque raccord.
//!
//! On peut remonter aussi : l'image grandit vers le haut ou vers le bas, selon le
//! sens du défilement, et ne grandit pas si on repasse sur du déjà vu.

/// Au moins ce nombre de lignes non uniformes doit concorder, sinon `Perdu`.
const MIN_LIGNES_UTILES: usize = 6;
/// Part des lignes utiles du recouvrement qui doivent concorder (le reste : un
/// curseur clignotant, une horloge, une animation).
const PART_MIN_CONCORDANTE: f32 = 0.7;
/// Une photo doit recouvrir la précédente d'au moins cette part de sa hauteur
/// pour qu'on sache les raccorder (un défilement plus rapide donne `Perdu`).
const RECOUVREMENT_MIN: f32 = 0.2;
/// Un en-tête ou un pied fixe ne dépasse pas ce tiers de la hauteur.
const BANDE_MAX: f32 = 1.0 / 3.0;

/// Ce qu'une photo a changé à l'image en construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etape {
    /// La toute première photo : elle fonde l'image.
    Premiere,
    /// Rien n'a bougé : photo ignorée.
    Identique,
    /// Le contenu a défilé de `dy` lignes (positif : vers le haut, on descend dans la page).
    Decale(i64),
    /// Aucun raccord sûr (défilement trop rapide, contenu animé, page presque vide) : la photo est
    /// ignorée, et la suivante sera comparée à la dernière photo RACCORDÉE.
    Perdu,
    /// L'image a atteint la taille maximale : elle n'a pas grandi.
    Plein,
}

pub struct Assembleur {
    /// Pixels de 4 octets, `largeur` par ligne.
    largeur: usize,
    hauteur: usize,
    plafond_lignes: usize,
    /// L'image bâtie, ligne après ligne, SANS le pied fixe.
    lignes: Vec<u8>,
    /// Ordonnée (dans la page) de la première ligne de `lignes`.
    haut_abs: i64,
    /// La dernière photo raccordée, ses empreintes, et l'ordonnée de sa ligne 0.
    derniere: Vec<u8>,
    empreintes: Vec<Signature>,
    position: i64,
    /// Le pied fixe de la dernière photo (ses `bas` dernières lignes).
    bas: usize,
    dernier_dy: i64,
    /// Le meilleur candidat du dernier échec : `(dy, lignes concordantes, lignes comparées)`, pour le diagnostic.
    dernier_echec: Option<(i64, usize, usize)>,
    /// Les lignes de l'image où commence le contenu d'une NOUVELLE photo : les endroits où une jonction peut se voir.
    jonctions: Vec<usize>,
}

/// Pixels écartés à droite de chaque ligne pour la COMPARAISON (pas pour l'image) : la barre de défilement d'un
/// navigateur change sur toutes les lignes quand elle bouge, et rendrait chaque ligne « différente ».
fn marge_de_comparaison(largeur: usize) -> usize {
    (largeur / 8).min(24)
}

/// La partie d'une ligne qui sert à la comparer.
fn partie_comparee(ligne: &[u8]) -> &[u8] {
    let pixels = ligne.len() / 4;
    &ligne[..(pixels - marge_de_comparaison(pixels)) * 4]
}

/// Nombre de plages de colonnes résumées par ligne.
const PLAGES: usize = 12;
/// Écart de luminance (sur 255) toléré entre deux plages « identiques » : le rendu fractionnaire d'un navigateur, un
/// survol ou une animation changent un peu les pixels sans changer la ligne.
const TOLERANCE: u8 = 10;
/// Part des lignes qui doivent être « les mêmes » pour dire que la page n'a pas bougé (une bande qui change : survol,
/// curseur, vidéo — MESURÉ : 8 % des lignes, écart de 5 niveaux).
const PART_IMMOBILE: f32 = 0.9;
/// Une ligne dont les plages ne diffèrent pas d'au moins ceci est « unie » : elle ne vote pas.
const RELIEF_MIN: u8 = 8;

/// Résumé d'une ligne : la luminance moyenne de `PLAGES` plages de colonnes. Compare en tolérance, là où un hachage
/// exact ne reconnaît plus une ligne dès qu'un pixel bouge.
type Signature = [u8; PLAGES];

fn signature(ligne: &[u8]) -> Signature {
    let partie = partie_comparee(ligne);
    let pixels = partie.len() / 4;
    let mut somme = [0u32; PLAGES];
    let mut nombre = [0u32; PLAGES];
    for (x, p) in partie.chunks_exact(4).enumerate() {
        // BGRA : luminance entière approchée (0,3 R + 0,6 V + 0,1 B).
        let lum = (u32::from(p[2]) * 3 + u32::from(p[1]) * 6 + u32::from(p[0])) / 10;
        let plage = (x * PLAGES / pixels.max(1)).min(PLAGES - 1);
        somme[plage] += lum;
        nombre[plage] += 1;
    }
    let mut sortie = [0u8; PLAGES];
    for k in 0..PLAGES {
        // Une plage vide (zone très étroite) reprend la précédente : elle ne doit pas casser la comparaison.
        sortie[k] = if nombre[k] > 0 { (somme[k] / nombre[k]) as u8 } else if k > 0 { sortie[k - 1] } else { 0 };
    }
    sortie
}

fn proche(a: &Signature, b: &Signature) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= TOLERANCE)
}

/// Combien de plages sur `PLAGES` doivent concorder pour dire que deux lignes de la MÊME page sont « les mêmes » pendant
/// la recherche du décalage. MESURÉ sur une vraie page (2026-12-22) : seulement 62 à 70 % des lignes concordaient au bon
/// décalage, parce qu'une partie de la page ne défile pas (menu latéral fixe, zone animée) : exiger TOUTES les plages
/// faisait échouer le raccord. Le décalage retenu reste celui qui explique le plus de lignes.
const PLAGES_MIN_CONCORDANTES: usize = 8;

fn proche_souple(a: &Signature, b: &Signature) -> bool {
    a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) <= TOLERANCE).count() >= PLAGES_MIN_CONCORDANTES
}

/// Vrai si la ligne porte assez de relief pour servir de repère (un fond uni, une marge blanche : non).
fn utile(sig: &Signature) -> bool {
    let (min, max) = sig.iter().fold((255u8, 0u8), |(mn, mx), &v| (mn.min(v), mx.max(v)));
    max - min >= RELIEF_MIN
}

impl Assembleur {
    /// `largeur × hauteur` : la taille de chaque photo. `plafond_lignes` : la hauteur maximale de l'image.
    pub fn nouveau(largeur: usize, hauteur: usize, plafond_lignes: usize) -> Self {
        Assembleur {
            largeur,
            hauteur,
            plafond_lignes,
            lignes: Vec::new(),
            haut_abs: 0,
            derniere: Vec::new(),
            empreintes: Vec::new(),
            position: 0,
            bas: 0,
            dernier_dy: 0,
            dernier_echec: None,
            jonctions: Vec::new(),
        }
    }

    fn octets_par_ligne(&self) -> usize {
        self.largeur * 4
    }

    fn ligne<'a>(&self, image: &'a [u8], y: usize) -> &'a [u8] {
        &image[y * self.octets_par_ligne()..(y + 1) * self.octets_par_ligne()]
    }

    /// Pourquoi la dernière photo perdue l'a été : meilleur décalage essayé, lignes concordantes sur lignes comparées, bandes fixes.
    pub fn raison_du_dernier_echec(&self) -> String {
        match self.dernier_echec {
            Some((dy, c, t)) => format!("meilleur dy={dy}, {c} concordantes sur {t} comparees, haut fixe {}, bas fixe {}", 0, self.bas),
            None => "aucun candidat".to_string(),
        }
    }

    /// Les lignes où une nouvelle photo prend le relais (diagnostic des jonctions visibles).
    pub fn jonctions(&self) -> &[usize] {
        &self.jonctions
    }

    /// La dernière photo raccordée (pour le diagnostic des photos perdues).
    pub fn derniere_raccordee(&self) -> &[u8] {
        &self.derniere
    }

    /// Le nombre de lignes de l'image bâtie jusqu'ici (pied fixe non compris).
    pub fn lignes_actuelles(&self) -> usize {
        self.lignes.len() / self.octets_par_ligne().max(1)
    }

    /// Ajoute une photo (`largeur × hauteur × 4` octets).
    pub fn ajouter(&mut self, image: &[u8]) -> Etape {
        if image.len() != self.octets_par_ligne() * self.hauteur {
            return Etape::Perdu;
        }
        let empreintes: Vec<Signature> = (0..self.hauteur).map(|y| signature(self.ligne(image, y))).collect();
        if self.derniere.is_empty() {
            self.lignes.extend_from_slice(image);
            self.derniere = image.to_vec();
            self.empreintes = empreintes;
            return Etape::Premiere;
        }
        // « Identique » à la TOLÉRANCE près : une page immobile n'est jamais pixel pour pixel la même (vidéo, curseur,
        // survol). MESURÉ sur une vraie page (2026-12-22) : des photos sans aucun décalage, écart moyen < 1, classées « perdues ».
        let semblables = empreintes.iter().zip(&self.empreintes).filter(|(a, b)| proche(a, b)).count();
        if semblables as f32 >= PART_IMMOBILE * self.hauteur as f32 {
            return Etape::Identique;
        }
        let (haut, bas) = self.bandes_fixes(&empreintes);
        let Some(dy) = self.chercher_decalage(&empreintes, haut, bas) else {
            return Etape::Perdu;
        };
        // Le pied fixe n'appartient pas au contenu : à la première occasion où on le
        // connaît, on retire celui que la première photo a posé dans l'image.
        if bas > 0 && self.lignes_actuelles() == self.hauteur && self.bas == 0 {
            let garde = (self.hauteur - bas) * self.octets_par_ligne();
            self.lignes.truncate(garde);
        }
        let position = self.position + dy;
        let (debut, fin) = (position, position + (self.hauteur - bas) as i64);
        let bas_image = self.haut_abs + self.lignes_actuelles() as i64;
        if dy > 0 {
            let a_ajouter = (fin - bas_image.max(debut)).max(0) as usize;
            if self.lignes_actuelles() + a_ajouter > self.plafond_lignes {
                return Etape::Plein;
            }
            if a_ajouter > 0 {
                self.jonctions.push(self.lignes_actuelles());
            }
            for r in bas_image.max(debut)..fin {
                let y = (r - position) as usize;
                self.lignes.extend_from_slice(self.ligne(image, y));
            }
        } else {
            let haut_page = self.haut_abs;
            let debut_nouveau = debut + haut as i64;
            if debut_nouveau < haut_page {
                let a_ajouter = (haut_page - debut_nouveau) as usize;
                if self.lignes_actuelles() + a_ajouter > self.plafond_lignes {
                    return Etape::Plein;
                }
                let mut devant = Vec::with_capacity(a_ajouter * self.octets_par_ligne());
                for r in debut_nouveau..haut_page {
                    devant.extend_from_slice(self.ligne(image, (r - position) as usize));
                }
                self.lignes.splice(0..0, devant);
                for j in self.jonctions.iter_mut() {
                    *j += a_ajouter;
                }
                self.jonctions.push(a_ajouter);
                self.haut_abs = debut_nouveau;
            }
        }
        self.derniere = image.to_vec();
        self.empreintes = empreintes;
        self.position = position;
        self.bas = bas;
        self.dernier_dy = dy;
        Etape::Decale(dy)
    }

    /// Les lignes fixes du haut et du bas : identiques à la même place dans les deux photos, hors fonds unis.
    fn bandes_fixes(&self, nouvelles: &[Signature]) -> (usize, usize) {
        let maximum = (self.hauteur as f32 * BANDE_MAX) as usize;
        let mut haut = 0;
        while haut < maximum && proche(&nouvelles[haut], &self.empreintes[haut]) {
            haut += 1;
        }
        // Les lignes unies en queue de bande ne prouvent rien (une marge blanche) : on les rend au vote.
        while haut > 0 && !utile(&self.empreintes[haut - 1]) {
            haut -= 1;
        }
        let mut bas = 0;
        while bas < maximum && proche(&nouvelles[self.hauteur - 1 - bas], &self.empreintes[self.hauteur - 1 - bas]) {
            bas += 1;
        }
        while bas > 0 && !utile(&self.empreintes[self.hauteur - bas]) {
            bas -= 1;
        }
        (haut, bas)
    }

    /// Le décalage `dy` (≠ 0) tel que `nouvelle[y] == ancienne[y + dy]`, s'il y en a un de sûr.
    fn chercher_decalage(&mut self, nouvelles: &[Signature], haut: usize, bas: usize) -> Option<i64> {
        let h = self.hauteur;
        let utiles: Vec<bool> = nouvelles.iter().map(utile).collect();
        let recouvrement_min = ((h as f32) * RECOUVREMENT_MIN) as i64;
        let limite = h as i64 - recouvrement_min;
        let mut meilleur: Option<(usize, i64)> = None;
        let mut meilleur_echec: Option<(f32, i64, usize, usize)> = None;
        for dy in -limite..=limite {
            if dy == 0 {
                continue;
            }
            let (mut concordent, mut total) = (0usize, 0usize);
            // Les lignes y de la nouvelle photo, hors bandes fixes, dont l'homologue existe dans l'ancienne.
            for y in haut..h - bas {
                let a = y as i64 + dy;
                if a < haut as i64 || a >= (h - bas) as i64 || !utiles[y] {
                    continue;
                }
                total += 1;
                if proche_souple(&nouvelles[y], &self.empreintes[a as usize]) {
                    concordent += 1;
                }
            }
            if total >= MIN_LIGNES_UTILES {
                let part = concordent as f32 / total as f32;
                if meilleur_echec.is_none_or(|(p, ..)| part > p) {
                    meilleur_echec = Some((part, dy, concordent, total));
                }
            }
            if total < MIN_LIGNES_UTILES || (concordent as f32) < PART_MIN_CONCORDANTE * total as f32 {
                continue;
            }
            // Le plus de lignes expliquées ; à égalité, le plus proche du décalage précédent (un motif répété
            // se raccorde alors dans le sens et à la vitesse du geste).
            let mieux = match meilleur {
                None => true,
                Some((m, d)) => concordent > m || (concordent == m && (dy - self.dernier_dy).abs() < (d - self.dernier_dy).abs()),
            };
            if mieux {
                meilleur = Some((concordent, dy));
            }
        }
        self.dernier_echec = if meilleur.is_none() { meilleur_echec.map(|(_, dy, c, t)| (dy, c, t)) } else { None };
        meilleur.map(|(_, dy)| dy)
    }

    /// L'image finie : `(pixels, hauteur)`, le pied fixe posé à la fin. `None` si aucune photo n'a été donnée.
    pub fn terminer(mut self) -> Option<(Vec<u8>, usize)> {
        if self.derniere.is_empty() {
            return None;
        }
        if self.bas > 0 {
            let depart = (self.hauteur - self.bas) * self.octets_par_ligne();
            let pied = self.derniere[depart..].to_vec();
            self.lignes.extend_from_slice(&pied);
        }
        let hauteur = self.lignes.len() / self.octets_par_ligne();
        Some((self.lignes, hauteur))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: usize = 8;

    /// Une page de `hauteur` lignes, chacune d'un contenu propre (pseudo-aléatoire).
    fn page(hauteur: usize) -> Vec<u8> {
        let mut etat: u64 = 0x1234_5678_9abc_def0;
        let mut v = Vec::with_capacity(hauteur * L * 4);
        for _ in 0..hauteur * L * 4 {
            etat ^= etat << 13;
            etat ^= etat >> 7;
            etat ^= etat << 17;
            v.push((etat >> 24) as u8);
        }
        v
    }

    fn fenetre(page: &[u8], debut: usize, h: usize) -> Vec<u8> {
        page[debut * L * 4..(debut + h) * L * 4].to_vec()
    }

    fn lignes(page: &[u8], a: usize, b: usize) -> Vec<u8> {
        page[a * L * 4..b * L * 4].to_vec()
    }

    #[test]
    fn un_defilement_vers_le_bas_reconstitue_la_page_au_pixel_pres() {
        let p = page(600);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        assert_eq!(a.ajouter(&fenetre(&p, 0, 100)), Etape::Premiere);
        for (debut, dy) in [(30, 30), (70, 40), (120, 50), (200, 80), (260, 60)] {
            assert_eq!(a.ajouter(&fenetre(&p, debut, 100)), Etape::Decale(dy), "début {debut}");
        }
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!(h, 360);
        assert_eq!(pixels, lignes(&p, 0, 360));
    }

    #[test]
    fn une_photo_identique_est_ignoree() {
        let p = page(300);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 0, 100));
        assert_eq!(a.ajouter(&fenetre(&p, 0, 100)), Etape::Identique);
        a.ajouter(&fenetre(&p, 40, 100));
        assert_eq!(a.ajouter(&fenetre(&p, 40, 100)), Etape::Identique);
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!((h, pixels), (140, lignes(&p, 0, 140)));
    }

    #[test]
    fn remonter_puis_redescendre_ne_perd_ni_ne_double_rien() {
        let p = page(600);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 200, 100));
        // vers le bas, puis on remonte au-dessus du départ, puis on repasse sur du déjà vu.
        for debut in [260, 320, 250, 180, 120, 160, 240] {
            assert!(matches!(a.ajouter(&fenetre(&p, debut, 100)), Etape::Decale(_)), "début {debut}");
        }
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!(h, 320 - 120 + 100);
        assert_eq!(pixels, lignes(&p, 120, 420));
    }

    #[test]
    fn un_en_tete_et_un_pied_fixes_ne_sont_gardes_qu_une_fois() {
        let p = page(600);
        let entete = page(12)[..12 * L * 4].to_vec();
        let pied: Vec<u8> = page(9).iter().map(|o| o ^ 0x5a).collect();
        let photo = |debut: usize| {
            let mut v = fenetre(&p, debut, 100);
            v[..12 * L * 4].copy_from_slice(&entete);
            let n = v.len();
            v[n - 9 * L * 4..].copy_from_slice(&pied);
            v
        };
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&photo(0));
        for debut in [30, 70, 120, 150] {
            assert!(matches!(a.ajouter(&photo(debut)), Etape::Decale(_)), "début {debut}");
        }
        let (pixels, h) = a.terminer().unwrap();
        // En-tête (12) + contenu défilant du raccord [12 ; 150 + 91) + pied (9).
        let mut attendu = entete.clone();
        attendu.extend(lignes(&p, 12, 150 + 91));
        attendu.extend(&pied);
        assert_eq!(h, 12 + (150 + 91 - 12) + 9);
        assert_eq!(pixels, attendu);
    }

    #[test]
    fn des_lignes_unies_ne_trompent_pas_le_raccord() {
        // Une page dont un bandeau de 60 lignes est un fond blanc uni.
        let mut p = page(500);
        for y in 100..160 {
            p[y * L * 4..(y + 1) * L * 4].fill(255);
        }
        let mut a = Assembleur::nouveau(L, 120, 10_000);
        a.ajouter(&fenetre(&p, 0, 120));
        assert_eq!(a.ajouter(&fenetre(&p, 50, 120)), Etape::Decale(50));
        assert_eq!(a.ajouter(&fenetre(&p, 100, 120)), Etape::Decale(50), "moitié de la fenêtre blanche");
        assert_eq!(a.ajouter(&fenetre(&p, 170, 120)), Etape::Decale(70));
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!((h, pixels), (290, lignes(&p, 0, 290)));
    }

    #[test]
    fn un_recouvrement_entierement_blanc_ne_se_raccorde_pas() {
        // Si tout ce que deux photos ont en commun est blanc, personne ne peut dire de combien on a défilé.
        let mut p = page(500);
        for y in 100..260 {
            p[y * L * 4..(y + 1) * L * 4].fill(255);
        }
        let mut a = Assembleur::nouveau(L, 120, 10_000);
        a.ajouter(&fenetre(&p, 0, 120));
        a.ajouter(&fenetre(&p, 50, 120));
        assert_eq!(a.ajouter(&fenetre(&p, 130, 120)), Etape::Perdu, "fenêtre toute blanche");
        assert_eq!(a.lignes_actuelles(), 170, "rien n'a été ajouté au hasard");
    }

    #[test]
    fn un_defilement_trop_rapide_est_perdu_puis_on_se_raccroche() {
        let p = page(600);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 0, 100));
        assert_eq!(a.ajouter(&fenetre(&p, 400, 100)), Etape::Perdu, "plus aucun recouvrement");
        // La photo suivante est comparée à la dernière RACCORDÉE (début 0), pas à la perdue.
        assert_eq!(a.ajouter(&fenetre(&p, 50, 100)), Etape::Decale(50));
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!((h, pixels), (150, lignes(&p, 0, 150)));
    }

    #[test]
    fn une_photo_sans_rapport_est_perdue_et_ne_change_rien() {
        let p = page(300);
        let autre: Vec<u8> = page(100).iter().map(|o| o.wrapping_add(7)).collect();
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 0, 100));
        assert_eq!(a.ajouter(&autre), Etape::Perdu);
        assert_eq!(a.lignes_actuelles(), 100);
    }

    #[test]
    fn le_plafond_de_hauteur_arrete_la_croissance() {
        let p = page(600);
        let mut a = Assembleur::nouveau(L, 100, 150);
        a.ajouter(&fenetre(&p, 0, 100));
        assert_eq!(a.ajouter(&fenetre(&p, 40, 100)), Etape::Decale(40));
        assert_eq!(a.ajouter(&fenetre(&p, 80, 100)), Etape::Plein);
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!((h, pixels), (140, lignes(&p, 0, 140)));
    }

    #[test]
    fn une_photo_de_mauvaise_taille_est_refusee_et_rien_n_a_ete_donne_rend_none() {
        let mut a = Assembleur::nouveau(L, 100, 1000);
        assert_eq!(a.ajouter(&[0u8; 10]), Etape::Perdu);
        assert!(a.terminer().is_none());
    }

    #[test]
    fn une_barre_de_defilement_qui_bouge_dans_la_zone_ne_casse_pas_le_raccord() {
        // Zone de 64 px : les 8 derniers sont une barre dont le curseur (30 lignes) suit la position.
        const W: usize = 64;
        let mut etat: u64 = 0x0bad_cafe_1234_5678;
        let p: Vec<u8> = (0..600 * W * 4)
            .map(|_| {
                etat ^= etat << 13;
                etat ^= etat >> 7;
                etat ^= etat << 17;
                (etat >> 24) as u8
            })
            .collect();
        let photo = |debut: usize| {
            let mut v = p[debut * W * 4..(debut + 100) * W * 4].to_vec();
            let curseur = debut / 6;
            for y in 0..100 {
                let couleur = if (curseur..curseur + 30).contains(&y) { 90 } else { 230 };
                for x in W - 8..W {
                    v[(y * W + x) * 4..(y * W + x) * 4 + 4].fill(couleur);
                }
            }
            v
        };
        let mut a = Assembleur::nouveau(W, 100, 10_000);
        a.ajouter(&photo(0));
        for debut in [40, 85, 130, 180] {
            assert!(matches!(a.ajouter(&photo(debut)), Etape::Decale(_)), "début {debut}");
        }
        let (pixels, h) = a.terminer().unwrap();
        assert_eq!(h, 280);
        // Hors de la barre, l'image est celle de la page au pixel près.
        for y in 0..h {
            assert_eq!(pixels[(y * W) * 4..(y * W + W - 8) * 4], p[(y * W) * 4..(y * W + W - 8) * 4], "ligne {y}");
        }
    }

    #[test]
    fn une_page_immobile_au_bruit_pres_est_identique_et_non_perdue() {
        let p = page(300);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 0, 100));
        let mut bruitee = fenetre(&p, 0, 100);
        for (i, o) in bruitee.iter_mut().enumerate() {
            *o = o.saturating_add((i % 3) as u8).saturating_sub(1);
        }
        assert_eq!(a.ajouter(&bruitee), Etape::Identique);
    }

    #[test]
    fn un_menu_lateral_fixe_et_change_ne_casse_pas_le_raccord() {
        // Zone de 48 px : les 14 premières colonnes (un menu qui ne défile pas) changent à chaque photo.
        const W: usize = 48;
        let mut etat: u64 = 0x1357_9bdf_2468_ace0;
        let mut hasard = move || {
            etat ^= etat << 13;
            etat ^= etat >> 7;
            etat ^= etat << 17;
            (etat >> 24) as u8
        };
        let p: Vec<u8> = (0..600 * W * 4).map(|_| hasard()).collect();
        let mut photo = |debut: usize| {
            let mut v = p[debut * W * 4..(debut + 100) * W * 4].to_vec();
            for y in 0..100 {
                for o in v[y * W * 4..(y * W + 14) * 4].iter_mut() {
                    *o = hasard();
                }
            }
            v
        };
        let mut a = Assembleur::nouveau(W, 100, 10_000);
        a.ajouter(&photo(0));
        assert_eq!(a.ajouter(&photo(30)), Etape::Decale(30));
        assert_eq!(a.ajouter(&photo(80)), Etape::Decale(50));
        assert_eq!(a.ajouter(&photo(130)), Etape::Decale(50));
    }

    #[test]
    fn un_leger_bruit_de_rendu_sur_tous_les_pixels_ne_casse_pas_le_raccord() {
        // Rendu fractionnaire d'un navigateur : chaque pixel varie de ±2 d'une photo à l'autre.
        let p = page(400);
        let bruite = |debut: usize, graine: u8| {
            let mut v = fenetre(&p, debut, 100);
            for (i, o) in v.iter_mut().enumerate() {
                *o = o.saturating_add(((i as u8).wrapping_mul(31).wrapping_add(graine)) % 3).saturating_sub(1);
            }
            v
        };
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&bruite(0, 1));
        assert_eq!(a.ajouter(&bruite(35, 7)), Etape::Decale(35));
        assert_eq!(a.ajouter(&bruite(80, 13)), Etape::Decale(45));
    }

    #[test]
    fn un_curseur_qui_clignote_ne_casse_pas_le_raccord() {
        let p = page(400);
        let mut a = Assembleur::nouveau(L, 100, 10_000);
        a.ajouter(&fenetre(&p, 0, 100));
        // 2 lignes sur 70 de recouvrement changent : sous le seuil de 15 %.
        let mut photo = fenetre(&p, 30, 100);
        photo[40 * L * 4..42 * L * 4].fill(1);
        assert_eq!(a.ajouter(&photo), Etape::Decale(30));
    }
}
