//! Le G2P BART anglais de Kitten (mots absents des lexiques → phonèmes), CALCULÉ À LA MAIN.
//!
//! C'est `PeterReid/graphemes_to_phonemes_en_us` (Apache-2.0) : un BART de 0,75 M de
//! paramètres, caractère par caractère — UNE couche d'encodeur, UNE de décodeur, une tête,
//! 128 dimensions. Si petit qu'un `matmul` en boucles suffit : pas de PyTorch, pas
//! d'ONNX à héberger, les poids sont ceux du dépôt Hugging Face (`model.safetensors`, 3 Mo).
//!
//! Décodage glouton, comme `generate(num_beams=1, do_sample=False)` : on part du jeton de
//! départ (1), on prend à chaque pas le plus probable, et au pas `longueur_max − 1` le
//! jeton de fin est FORCÉ (`forced_eos_token_id`). Les mots de plus de `longueur_max − 2`
//! lettres sont coupés en tranches. Les tests rejouent `references_bart.json`, produit par
//! le vrai code (`generer_references_bart.py`) : mêmes phonèmes, mot pour mot.

use std::collections::HashMap;

const DEBUT: usize = 1;
const FIN: usize = 2;
/// Les positions apprises de BART sont décalées de deux rangs.
const DECALAGE_POSITIONS: usize = 2;
/// Les identifiants 0 à 3 sont réservés (remplissage, début, fin, inconnu).
const IDS_RESERVES: usize = 4;
const EPSILON_NORME: f32 = 1e-5;

/// Une matrice `lignes × colonnes`, rangée par lignes (comme PyTorch).
#[derive(Debug, Clone)]
struct Matrice {
    lignes: usize,
    colonnes: usize,
    v: Vec<f32>,
}

impl Matrice {
    /// `x · Wᵀ + b` pour `x` de forme `n × colonnes` (une couche `Linear` de PyTorch).
    fn lineaire(&self, biais: &[f32], x: &[f32], n: usize) -> Vec<f32> {
        let mut sortie = vec![0.0; n * self.lignes];
        for i in 0..n {
            let entree = &x[i * self.colonnes..(i + 1) * self.colonnes];
            for (j, ligne) in self.v.chunks_exact(self.colonnes).enumerate() {
                let somme: f32 = ligne.iter().zip(entree).map(|(a, b)| a * b).sum();
                sortie[i * self.lignes + j] = somme + biais.get(j).copied().unwrap_or(0.0);
            }
        }
        sortie
    }
}

#[derive(Debug, Clone)]
struct Lineaire {
    poids: Matrice,
    biais: Vec<f32>,
}

impl Lineaire {
    fn appliquer(&self, x: &[f32], n: usize) -> Vec<f32> {
        self.poids.lineaire(&self.biais, x, n)
    }
}

#[derive(Debug, Clone)]
struct Norme {
    poids: Vec<f32>,
    biais: Vec<f32>,
}

#[derive(Debug, Clone)]
struct Attention {
    q: Lineaire,
    k: Lineaire,
    v: Lineaire,
    sortie: Lineaire,
}

#[derive(Debug, Clone)]
struct Reseau {
    fc1: Lineaire,
    fc2: Lineaire,
}

#[derive(Debug, Clone)]
struct CoucheEncodeur {
    attention: Attention,
    norme_attention: Norme,
    reseau: Reseau,
    norme_finale: Norme,
}

#[derive(Debug, Clone)]
struct CoucheDecodeur {
    attention: Attention,
    norme_attention: Norme,
    croisee: Attention,
    norme_croisee: Norme,
    reseau: Reseau,
    norme_finale: Norme,
}

/// Le modèle : plongements, une couche d'encodeur, une de décodeur.
#[derive(Debug, Clone)]
pub struct Bart {
    dim: usize,
    plongements: Matrice,
    positions_encodeur: Matrice,
    positions_decodeur: Matrice,
    norme_plongement_encodeur: Norme,
    norme_plongement_decodeur: Norme,
    encodeur: CoucheEncodeur,
    decodeur: CoucheDecodeur,
    biais_sortie: Vec<f32>,
    longueur_max: usize,
}

// ─── LES PRIMITIVES ──────────────────────────────────────────────────────────

/// `erf`, en double précision : série de Taylor jusqu'à 4 (où 1 − erf < 2·10⁻⁸), 1 au-delà.
fn erf(x: f64) -> f64 {
    let a = x.abs();
    if a >= 4.0 {
        return x.signum();
    }
    let (mut terme, mut somme, mut n) = (a, a, 0.0_f64);
    while terme.abs() > 1e-17 && n < 200.0 {
        n += 1.0;
        terme *= -a * a / n;
        somme += terme / (2.0 * n + 1.0);
    }
    x.signum() * 2.0 / std::f64::consts::PI.sqrt() * somme
}

/// `gelu` exact (PyTorch `gelu`, pas l'approximation par `tanh`).
fn gelu(x: f32) -> f32 {
    let x = f64::from(x);
    (0.5 * x * (1.0 + erf(x / std::f64::consts::SQRT_2))) as f32
}

fn norme_de_couche(n: &Norme, x: &[f32], dim: usize) -> Vec<f32> {
    let mut sortie = Vec::with_capacity(x.len());
    for ligne in x.chunks_exact(dim) {
        let moyenne = ligne.iter().sum::<f32>() / dim as f32;
        let variance = ligne.iter().map(|v| (v - moyenne).powi(2)).sum::<f32>() / dim as f32;
        let echelle = 1.0 / (variance + EPSILON_NORME).sqrt();
        sortie.extend(ligne.iter().enumerate().map(|(i, v)| (v - moyenne) * echelle * n.poids[i] + n.biais[i]));
    }
    sortie
}

fn somme(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

fn softmax(ligne: &mut [f32]) {
    let max = ligne.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut total = 0.0;
    for v in ligne.iter_mut() {
        *v = (*v - max).exp();
        total += *v;
    }
    ligne.iter_mut().for_each(|v| *v /= total);
}

/// Attention à UNE tête : `requetes` (`nq` lignes) regardent `cles`/`valeurs` (`nk` lignes).
/// `causale` : la position `i` ne voit que `0..=i` (décodeur).
fn attention(a: &Attention, requetes: &[f32], nq: usize, contexte: &[f32], nk: usize, dim: usize, causale: bool) -> Vec<f32> {
    let q: Vec<f32> = a.q.appliquer(requetes, nq).iter().map(|v| v * (dim as f32).powf(-0.5)).collect();
    let (k, v) = (a.k.appliquer(contexte, nk), a.v.appliquer(contexte, nk));
    let mut moyenne = vec![0.0; nq * dim];
    for i in 0..nq {
        let visibles = if causale { i + 1 } else { nk };
        let mut scores: Vec<f32> = (0..visibles)
            .map(|j| q[i * dim..(i + 1) * dim].iter().zip(&k[j * dim..(j + 1) * dim]).map(|(x, y)| x * y).sum())
            .collect();
        softmax(&mut scores);
        for (j, s) in scores.iter().enumerate() {
            for d in 0..dim {
                moyenne[i * dim + d] += s * v[j * dim + d];
            }
        }
    }
    a.sortie.appliquer(&moyenne, nq)
}

fn reseau(r: &Reseau, x: &[f32], n: usize) -> Vec<f32> {
    let cache: Vec<f32> = r.fc1.appliquer(x, n).into_iter().map(gelu).collect();
    r.fc2.appliquer(&cache, n)
}

// ─── LA LECTURE DES POIDS (safetensors) ──────────────────────────────────────

struct Tenseurs<'a> {
    corps: &'a [u8],
    index: HashMap<String, (Vec<usize>, usize, usize)>,
}

impl<'a> Tenseurs<'a> {
    fn lire(octets: &'a [u8]) -> Result<Tenseurs<'a>, String> {
        let taille = octets.get(..8).ok_or("safetensors tronqué")?;
        let n = u64::from_le_bytes(taille.try_into().map_err(|_| "safetensors tronqué")?) as usize;
        let entete = octets.get(8..8usize.checked_add(n).ok_or("en-tête trop grand")?).ok_or("en-tête safetensors tronqué")?;
        let json: serde_json::Value = serde_json::from_slice(entete).map_err(|e| format!("en-tête safetensors illisible : {e}"))?;
        let corps = &octets[8 + n..];
        let mut index = HashMap::new();
        for (nom, d) in json.as_object().ok_or("en-tête safetensors inattendu")? {
            if nom == "__metadata__" {
                continue;
            }
            if d["dtype"] != "F32" {
                return Err(format!("{nom} : seul float32 est pris en charge"));
            }
            let forme: Vec<usize> = d["shape"].as_array().ok_or("forme absente")?.iter().map(|x| x.as_u64().and_then(|x| usize::try_from(x).ok())).collect::<Option<_>>().ok_or("forme illisible")?;
            let (debut, fin) = (
                d["data_offsets"][0].as_u64().ok_or("décalage absent")? as usize,
                d["data_offsets"][1].as_u64().ok_or("décalage absent")? as usize,
            );
            if fin > corps.len() || debut > fin || forme.iter().try_fold(1usize, |a, d| a.checked_mul(*d)).and_then(|n| n.checked_mul(4)) != Some(fin - debut) {
                return Err(format!("{nom} : décalages incohérents"));
            }
            index.insert(nom.clone(), (forme, debut, fin));
        }
        Ok(Tenseurs { corps, index })
    }

    fn vecteur(&self, nom: &str, attendu: &[usize]) -> Result<Vec<f32>, String> {
        let (forme, debut, fin) = self.index.get(nom).ok_or_else(|| format!("poids absent : {nom}"))?;
        if forme != attendu {
            return Err(format!("{nom} : forme {forme:?} au lieu de {attendu:?}"));
        }
        Ok(self.corps[*debut..*fin].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }

    fn matrice(&self, nom: &str, lignes: usize, colonnes: usize) -> Result<Matrice, String> {
        Ok(Matrice { lignes, colonnes, v: self.vecteur(nom, &[lignes, colonnes])? })
    }

    fn lineaire(&self, base: &str, sortie: usize, entree: usize) -> Result<Lineaire, String> {
        Ok(Lineaire { poids: self.matrice(&format!("{base}.weight"), sortie, entree)?, biais: self.vecteur(&format!("{base}.bias"), &[sortie])? })
    }

    fn norme(&self, base: &str, dim: usize) -> Result<Norme, String> {
        Ok(Norme { poids: self.vecteur(&format!("{base}.weight"), &[dim])?, biais: self.vecteur(&format!("{base}.bias"), &[dim])? })
    }

    fn attention(&self, base: &str, dim: usize) -> Result<Attention, String> {
        Ok(Attention {
            q: self.lineaire(&format!("{base}.q_proj"), dim, dim)?,
            k: self.lineaire(&format!("{base}.k_proj"), dim, dim)?,
            v: self.lineaire(&format!("{base}.v_proj"), dim, dim)?,
            sortie: self.lineaire(&format!("{base}.out_proj"), dim, dim)?,
        })
    }

    fn reseau(&self, base: &str, dim: usize, cache: usize) -> Result<Reseau, String> {
        Ok(Reseau { fc1: self.lineaire(&format!("{base}.fc1"), cache, dim)?, fc2: self.lineaire(&format!("{base}.fc2"), dim, cache)? })
    }
}

/// Ce que `config.json` du modèle impose : les dimensions que ce code a écrites en dur.
const DIM: usize = 128;
const CACHE: usize = 1024;
const SYMBOLES: usize = 63;
const POSITIONS: usize = 64;

impl Bart {
    /// Charge les poids de `model.safetensors`. Toute forme inattendue est refusée : ce code
    /// n'est valable que pour CE modèle (1 couche, 1 tête, 128 dimensions).
    pub fn depuis_safetensors(octets: &[u8]) -> Result<Bart, String> {
        let t = Tenseurs::lire(octets)?;
        let (e, d) = ("model.encoder", "model.decoder");
        Ok(Bart {
            dim: DIM,
            plongements: t.matrice("model.shared.weight", SYMBOLES, DIM)?,
            positions_encodeur: t.matrice(&format!("{e}.embed_positions.weight"), POSITIONS + DECALAGE_POSITIONS, DIM)?,
            positions_decodeur: t.matrice(&format!("{d}.embed_positions.weight"), POSITIONS + DECALAGE_POSITIONS, DIM)?,
            norme_plongement_encodeur: t.norme(&format!("{e}.layernorm_embedding"), DIM)?,
            norme_plongement_decodeur: t.norme(&format!("{d}.layernorm_embedding"), DIM)?,
            encodeur: CoucheEncodeur {
                attention: t.attention(&format!("{e}.layers.0.self_attn"), DIM)?,
                norme_attention: t.norme(&format!("{e}.layers.0.self_attn_layer_norm"), DIM)?,
                reseau: t.reseau(&format!("{e}.layers.0"), DIM, CACHE)?,
                norme_finale: t.norme(&format!("{e}.layers.0.final_layer_norm"), DIM)?,
            },
            decodeur: CoucheDecodeur {
                attention: t.attention(&format!("{d}.layers.0.self_attn"), DIM)?,
                norme_attention: t.norme(&format!("{d}.layers.0.self_attn_layer_norm"), DIM)?,
                croisee: t.attention(&format!("{d}.layers.0.encoder_attn"), DIM)?,
                norme_croisee: t.norme(&format!("{d}.layers.0.encoder_attn_layer_norm"), DIM)?,
                reseau: t.reseau(&format!("{d}.layers.0"), DIM, CACHE)?,
                norme_finale: t.norme(&format!("{d}.layers.0.final_layer_norm"), DIM)?,
            },
            biais_sortie: t.vecteur("final_logits_bias", &[1, SYMBOLES])?,
            longueur_max: POSITIONS,
        })
    }

    /// Les plongements des jetons `ids`, plus les positions, puis la norme d'entrée.
    fn plonger(&self, ids: &[usize], positions: &Matrice, norme: &Norme) -> Vec<f32> {
        let mut x = Vec::with_capacity(ids.len() * self.dim);
        for (p, &id) in ids.iter().enumerate() {
            let jeton = &self.plongements.v[id * self.dim..(id + 1) * self.dim];
            let pos = &positions.v[(p + DECALAGE_POSITIONS) * self.dim..(p + DECALAGE_POSITIONS + 1) * self.dim];
            x.extend(jeton.iter().zip(pos).map(|(a, b)| a + b));
        }
        norme_de_couche(norme, &x, self.dim)
    }

    fn encoder(&self, ids: &[usize]) -> Vec<f32> {
        let (n, c) = (ids.len(), &self.encodeur);
        let x = self.plonger(ids, &self.positions_encodeur, &self.norme_plongement_encodeur);
        let a = attention(&c.attention, &x, n, &x, n, self.dim, false);
        let h = norme_de_couche(&c.norme_attention, &somme(&x, &a), self.dim);
        norme_de_couche(&c.norme_finale, &somme(&h, &reseau(&c.reseau, &h, n)), self.dim)
    }

    /// Les logits du DERNIER jeton du préfixe décodé.
    fn logits_suivants(&self, sortie: &[usize], memoire: &[f32], n_memoire: usize) -> Vec<f32> {
        let (n, c) = (sortie.len(), &self.decodeur);
        let x = self.plonger(sortie, &self.positions_decodeur, &self.norme_plongement_decodeur);
        let a = attention(&c.attention, &x, n, &x, n, self.dim, true);
        let h = norme_de_couche(&c.norme_attention, &somme(&x, &a), self.dim);
        let croisee = attention(&c.croisee, &h, n, memoire, n_memoire, self.dim, false);
        let h = norme_de_couche(&c.norme_croisee, &somme(&h, &croisee), self.dim);
        let h = norme_de_couche(&c.norme_finale, &somme(&h, &reseau(&c.reseau, &h, n)), self.dim);
        let dernier = &h[(n - 1) * self.dim..];
        (0..SYMBOLES)
            .map(|j| {
                let ligne = &self.plongements.v[j * self.dim..(j + 1) * self.dim];
                ligne.iter().zip(dernier).map(|(a, b)| a * b).sum::<f32>() + self.biais_sortie[j]
            })
            .collect()
    }

    /// Le décodage glouton de `generate()` : les jetons rendus, jeton de départ ET de fin compris.
    pub fn generer(&self, ids: &[usize]) -> Vec<usize> {
        let memoire = self.encoder(ids);
        let mut sortie = vec![DEBUT];
        while sortie.len() < self.longueur_max {
            let suivant = if sortie.len() == self.longueur_max - 1 {
                FIN // `forced_eos_token_id` : la dernière place est réservée à la fin
            } else {
                let logits = self.logits_suivants(&sortie, &memoire, ids.len());
                logits.iter().enumerate().fold((0, f32::NEG_INFINITY), |m, (i, &v)| if v > m.1 { (i, v) } else { m }).0
            };
            sortie.push(suivant);
            if suivant == FIN {
                break;
            }
        }
        sortie
    }
}

// ─── DES LETTRES AUX PHONÈMES ────────────────────────────────────────────────

/// Le modèle et ses alphabets (`grapheme_chars` / `phoneme_chars` de `config.json`).
#[derive(Debug, Clone)]
pub struct G2pBart {
    modele: Bart,
    graphemes: HashMap<char, usize>,
    phonemes: HashMap<usize, char>,
    memo: HashMap<String, String>,
}

impl G2pBart {
    pub fn charger(config_json: &str, safetensors: &[u8]) -> Result<G2pBart, String> {
        let config: serde_json::Value = serde_json::from_str(config_json).map_err(|e| format!("config BART illisible : {e}"))?;
        let alphabet = |cle: &str| -> Result<Vec<char>, String> {
            Ok(config[cle].as_str().ok_or_else(|| format!("config BART sans {cle}"))?.chars().collect())
        };
        let (g, p) = (alphabet("grapheme_chars")?, alphabet("phoneme_chars")?);
        if g.len() > SYMBOLES || p.len() > SYMBOLES || g.len() <= IDS_RESERVES || config["max_position_embeddings"] != POSITIONS {
            return Err("config BART inattendue".into());
        }
        Ok(G2pBart {
            modele: Bart::depuis_safetensors(safetensors)?,
            graphemes: g.iter().enumerate().filter(|(i, _)| *i >= IDS_RESERVES).map(|(i, c)| (*c, i)).collect(),
            phonemes: p.iter().enumerate().filter(|(i, _)| *i >= IDS_RESERVES).map(|(i, c)| (i, *c)).collect(),
            memo: HashMap::new(),
        })
    }

    /// Cette lettre fait-elle partie de l'alphabet du modèle ?
    pub fn connait(&self, c: char) -> bool {
        self.graphemes.contains_key(&c)
    }

    /// Les phonèmes d'un mot (dont toutes les lettres sont de l'alphabet : voir [`Self::connait`]).
    pub fn mot(&mut self, mot: &str) -> Result<String, String> {
        if let Some(deja) = self.memo.get(mot) {
            return Ok(deja.clone());
        }
        let lettres: Vec<char> = mot.chars().collect();
        let mut sortie = String::new();
        for tranche in lettres.chunks(self.modele.longueur_max - 2) {
            let mut ids = vec![DEBUT];
            for c in tranche {
                ids.push(*self.graphemes.get(c).ok_or_else(|| format!("lettre inconnue du modèle : {c:?}"))?);
            }
            ids.push(FIN);
            sortie.extend(self.modele.generer(&ids).iter().filter_map(|t| self.phonemes.get(t)));
        }
        // La même substitution finale que pour le lexique de misaki.
        let sortie = sortie.replace('ɾ', "T").replace('ʔ', "t");
        self.memo.insert(mot.to_string(), sortie.clone());
        Ok(sortie)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erf_et_gelu_sont_ceux_de_pytorch() {
        assert!(erf(0.0).abs() < 1e-15);
        assert!((erf(0.5) - 0.520_499_877_813_046_5).abs() < 1e-12);
        assert!((erf(1.0) - 0.842_700_792_949_714_9).abs() < 1e-12);
        assert!((erf(-2.0) + 0.995_322_265_018_952_7).abs() < 1e-12);
        assert_eq!(erf(5.0), 1.0);
        assert!((gelu(1.0) - 0.841_344_75).abs() < 1e-6);
        assert!(gelu(-10.0).abs() < 1e-6 && (gelu(10.0) - 10.0).abs() < 1e-5);
    }

    #[test]
    fn la_norme_de_couche_centre_et_reduit() {
        let n = Norme { poids: vec![1.0; 4], biais: vec![0.0; 4] };
        let s = norme_de_couche(&n, &[1.0, 2.0, 3.0, 4.0], 4);
        assert!(s.iter().sum::<f32>().abs() < 1e-5);
        assert!((s.iter().map(|v| v * v).sum::<f32>() / 4.0 - 1.0).abs() < 1e-3);
    }

    #[test]
    fn le_softmax_somme_a_un_et_l_attention_causale_ne_voit_pas_l_avenir() {
        let mut l = [1.0, 2.0, 3.0];
        softmax(&mut l);
        assert!((l.iter().sum::<f32>() - 1.0).abs() < 1e-6 && l[2] > l[1] && l[1] > l[0]);
        let id = |n: usize| Lineaire { poids: Matrice { lignes: n, colonnes: n, v: (0..n * n).map(|i| f32::from(i % (n + 1) == 0)).collect() }, biais: vec![0.0; n] };
        let a = Attention { q: id(2), k: id(2), v: id(2), sortie: id(2) };
        let x = [1.0, 0.0, 0.0, 5.0];
        let causal = attention(&a, &x, 2, &x, 2, 2, true);
        assert_eq!(&causal[..2], &[1.0, 0.0], "la première position ne voit qu'elle-même");
        assert!(attention(&a, &x, 2, &x, 2, 2, false)[0] < 1.0, "sans masque elle voit aussi la suivante");
    }

    #[test]
    fn des_poids_tronques_ou_d_une_autre_forme_sont_refuses() {
        assert!(Bart::depuis_safetensors(b"").is_err());
        assert!(Bart::depuis_safetensors(&[255; 20]).is_err());
        let entete = br#"{"model.shared.weight":{"dtype":"F32","shape":[2,2],"data_offsets":[0,16]}}"#;
        let mut octets = (entete.len() as u64).to_le_bytes().to_vec();
        octets.extend(entete);
        octets.extend([0u8; 16]);
        let erreur = Bart::depuis_safetensors(&octets).unwrap_err();
        assert!(erreur.contains("forme"), "{erreur}");
    }

    fn dossier_du_modele() -> Option<std::path::PathBuf> {
        let racine = std::path::PathBuf::from(std::env::var_os("USERPROFILE")?).join(".cache/huggingface/hub/models--KittenML--kitten-tts-2-nano/snapshots");
        let snap = std::fs::read_dir(racine).ok()?.next()?.ok()?.path();
        Some(snap.join("g2p/g2p_bart_en_us"))
    }

    /// ⭐ Contre le VRAI modèle et les phonèmes du vrai code Python : mot pour mot.
    #[test]
    #[ignore = "lit le cache Hugging Face de cette machine"]
    fn le_bart_rend_les_phonemes_du_code_python_mot_pour_mot() {
        let dossier = dossier_du_modele().expect("modèle BART dans le cache Hugging Face");
        let mut g2p = G2pBart::charger(
            &std::fs::read_to_string(dossier.join("config.json")).unwrap(),
            &std::fs::read(dossier.join("model.safetensors")).unwrap(),
        )
        .expect("chargement");
        let refs: serde_json::Value = serde_json::from_str(include_str!("../../tools/kitten/references_bart.json")).unwrap();
        let mots = refs["mots"].as_object().unwrap();
        assert!(mots.len() > 200);
        let mut faux = Vec::new();
        for (mot, attendu) in mots {
            let obtenu = g2p.mot(mot).unwrap();
            if obtenu != attendu.as_str().unwrap() {
                faux.push(format!("{mot}: {obtenu:?} ≠ {attendu}"));
            }
        }
        assert!(faux.is_empty(), "{} mot(s) différent(s) sur {} : {:#?}", faux.len(), mots.len(), &faux[..faux.len().min(10)]);
    }
}
