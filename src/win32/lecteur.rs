//! Le MODÈLE de l'applet « Lecteur » (livres électroniques et documents ; voir `win32::cef_lecteur`, la page
//! `assets/popups/lecteur.html` et `docs/plans/lecteur-livres.md`) : les réglages de lecture et, par livre, l'endroit où
//! l'on s'est arrêté. Écrit dans `lecteur.json`.
//!
//! ⭐ **UN LIVRE SE RECONNAÎT À SON CONTENU**, pas à son chemin : l'empreinte SHA-256 du fichier. C'est ce qui permettra à
//! la synchro (lot 6) de retrouver le même livre sur un autre PC, où il n'est pas au même endroit.
//!
//! ⛔ Ce que la page envoie n'est jamais cru : l'identifiant doit être une empreinte (hexadécimal, 64 signes), l'emplacement
//! (une CFI, ou `page:N` pour un PDF) reste court et sans caractère de contrôle, la fraction se borne à 0..1.

use std::io::Read;
use std::path::Path;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Les livres dont on garde la trace (les plus récents d'abord) — au-delà, les plus anciens sont oubliés.
pub const LIVRES_MAX: usize = 200;
const CFI_MAX: usize = 2048;
const NOM_MAX: usize = 300;
/// Les dossiers de rangement (LOCAUX : ils ne voyagent pas avec la synchro, qui ne connaît que les livres et leurs annotations).
pub const DOSSIERS_MAX: usize = 200;
/// Profondeur maximale (un dossier à la racine = 1).
pub const PROFONDEUR_MAX: usize = 8;
const NOM_DOSSIER_MAX: usize = 80;

pub const THEMES: [&str; 4] = ["auto", "clair", "sepia", "sombre"];

/// Les formats que la page sait lire (foliate-js, pdf.js) : EPUB, MOBI/AZW/AZW3, FB2 (et son archive FBZ), CBZ, PDF.
/// Liste FERMÉE — ce que `ouvrir` accepte, et ce que le sélecteur de fichiers propose.
pub const EXTENSIONS: [&str; 8] = ["epub", "mobi", "azw", "azw3", "fb2", "fbz", "cbz", "pdf"];

/// Au-delà, le livre n'est pas ouvert : la page le lit EN ENTIER en mémoire (un `Blob`) avant de le décoder.
pub const TAILLE_MAX: u64 = 512 * 1024 * 1024;

/// Le filtre du sélecteur de fichiers : `epub;mobi;…`.
pub fn filtre_du_selecteur() -> String {
    EXTENSIONS.join(";")
}

/// Pourquoi ce fichier ne s'ouvre pas, ou `None` s'il s'ouvre. Le message est celui que la page affiche.
pub fn refus_d_ouverture(chemin: &Path, taille: Option<u64>) -> Option<String> {
    let extension = chemin.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !EXTENSIONS.contains(&extension.as_str()) {
        return Some(format!("Ce format n'est pas lu (formats : {}).", EXTENSIONS.join(", ")));
    }
    match taille {
        None => Some("Le fichier n'est plus là.".to_string()),
        Some(0) => Some("Le fichier est vide.".to_string()),
        Some(t) if t > TAILLE_MAX => Some(format!("Le fichier est trop gros ({} Mo au plus).", TAILLE_MAX / 1024 / 1024)),
        Some(_) => None,
    }
}

/// Les réglages de lecture, communs à tous les livres.
#[derive(Clone, Debug, PartialEq)]
pub struct Reglages {
    /// Taille du texte, en pourcents (100 = celle du livre).
    pub taille: u32,
    /// Défilement continu plutôt que des pages.
    pub defilement: bool,
    pub theme: String,
    /// Le moteur de la recherche sur le web (voir `lecteur_recherche`).
    pub moteur: String,
}

impl Default for Reglages {
    fn default() -> Self {
        Self { taille: 100, defilement: false, theme: "auto".to_string(), moteur: crate::win32::lecteur_recherche::DEFAUT.to_string() }
    }
}

impl Reglages {
    pub const TAILLE_MIN: u32 = 50;
    pub const TAILLE_MAX: u32 = 300;

    /// Des réglages venus de la page : une taille hors bornes est ramenée dedans, un thème inconnu devient `auto`.
    pub fn nettoyes(taille: i64, defilement: bool, theme: &str, moteur: &str) -> Self {
        let theme = if THEMES.contains(&theme) { theme } else { "auto" };
        let moteur = crate::win32::lecteur_recherche::moteur_valide(moteur).to_string();
        Self { taille: taille.clamp(Self::TAILLE_MIN as i64, Self::TAILLE_MAX as i64) as u32, defilement, theme: theme.to_string(), moteur }
    }
}

/// Où l'on en est dans un livre.
#[derive(Clone, Debug, PartialEq)]
pub struct Livre {
    /// L'empreinte du contenu (64 signes hexadécimaux, minuscules).
    pub id: String,
    pub nom: String,
    /// Où le fichier se trouve SUR CE PC (absent : le livre vient de la synchro et n'est pas encore là).
    pub chemin: Option<String>,
    /// L'endroit où reprendre : une CFI (EPUB, MOBI, FB2, CBZ) — vide : au début.
    pub position: String,
    /// 0..1.
    pub fraction: f64,
    /// Dernière lecture, en millisecondes depuis 1970.
    pub lu_ms: u64,
    /// Le dossier de rangement (`Dossier::id`) — `None` : à la racine. LOCAL : ne voyage pas avec la synchro.
    pub dossier: Option<String>,
}

/// Un dossier pour trier les livres. ⭐ **UN PARENT PRÉCÈDE TOUJOURS SES ENFANTS dans la liste** : aucun cycle n'est possible, et
/// c'est ce que `depuis_json` rétablit sur un fichier abîmé.
#[derive(Clone, Debug, PartialEq)]
pub struct Dossier {
    pub id: String,
    pub nom: String,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Etat {
    pub reglages: Reglages,
    /// Du plus récemment lu au plus ancien.
    pub livres: Vec<Livre>,
    /// Les dossiers, un parent avant ses enfants.
    pub dossiers: Vec<Dossier>,
}

/// Une empreinte valide : 64 signes hexadécimaux minuscules.
pub fn est_une_empreinte(texte: &str) -> bool {
    texte.len() == 64 && texte.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// L'empreinte SHA-256 d'un flux, lue par morceaux (un livre de 300 Mo ne tient pas en mémoire d'un coup).
pub fn empreinte_de(mut flux: impl Read) -> std::io::Result<String> {
    let mut sha = Sha256::new();
    let mut tampon = vec![0u8; 1 << 16];
    loop {
        let n = flux.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        sha.update(&tampon[..n]);
    }
    Ok(sha.finalize().iter().map(|o| format!("{o:02x}")).collect())
}

pub fn empreinte_du_fichier(chemin: &Path) -> std::io::Result<String> {
    empreinte_de(std::fs::File::open(chemin)?)
}

fn sans_controle(texte: &str, max: usize) -> String {
    texte.chars().filter(|c| !c.is_control()).take(max).collect()
}

impl Etat {
    /// Note où l'on en est dans un livre : il passe en TÊTE de la liste. Une empreinte invalide est ignorée (`false`).
    pub fn noter(&mut self, id: &str, nom: &str, chemin: Option<&str>, position: &str, fraction: f64, lu_ms: u64) -> bool {
        if !est_une_empreinte(id) {
            return false;
        }
        let ancien = self.livres.iter().position(|l| l.id == id).map(|i| self.livres.remove(i));
        // Le nom et le chemin déjà connus survivent à une note qui n'en donne pas (la page ne renvoie que la position).
        let nom = sans_controle(nom, NOM_MAX);
        let livre = Livre {
            id: id.to_string(),
            nom: if nom.is_empty() { ancien.as_ref().map(|a| a.nom.clone()).unwrap_or_default() } else { nom },
            chemin: chemin.map(str::to_string).or_else(|| ancien.as_ref().and_then(|a| a.chemin.clone())),
            position: sans_controle(position, CFI_MAX),
            fraction: if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 },
            lu_ms,
            // Relire un livre ne le sort pas de son dossier.
            dossier: ancien.as_ref().and_then(|a| a.dossier.clone()),
        };
        self.livres.insert(0, livre);
        self.livres.truncate(LIVRES_MAX);
        true
    }

    pub fn trouver(&self, id: &str) -> Option<&Livre> {
        self.livres.iter().find(|l| l.id == id)
    }

    /// Note où se trouve le fichier d'un livre déjà connu (un téléchargement vient d'aboutir), SANS toucher à l'ordre ni à la date de
    /// lecture : le chemin ne voyage jamais, rien à resynchroniser. `false` si le livre est inconnu.
    pub fn poser_chemin(&mut self, id: &str, chemin: &str) -> bool {
        match self.livres.iter_mut().find(|l| l.id == id) {
            Some(l) => {
                l.chemin = Some(chemin.to_string());
                true
            }
            None => false,
        }
    }

    /// Oublie un livre (sa trace de lecture, pas le fichier).
    pub fn oublier(&mut self, id: &str) {
        self.livres.retain(|l| l.id != id);
    }

    /// Combien de dossiers d'ancêtres un dossier a (lui compris) : 1 pour un dossier de la racine. `None` si l'identifiant est inconnu.
    pub fn profondeur(&self, id: &str) -> Option<usize> {
        let mut profondeur = 0;
        let mut courant = Some(id);
        while let Some(c) = courant {
            let d = self.dossiers.iter().find(|d| d.id == c)?;
            profondeur += 1;
            if profondeur > DOSSIERS_MAX {
                return None;
            }
            courant = d.parent.as_deref();
        }
        Some(profondeur)
    }

    /// Crée un dossier (sous `parent`, ou à la racine) ; rend son identifiant. `None` : nom vide, parent inconnu, trop profond, trop
    /// de dossiers, ou un dossier du même nom existe déjà au même endroit.
    pub fn creer_dossier(&mut self, parent: Option<&str>, nom: &str) -> Option<String> {
        let nom = sans_controle(nom, NOM_DOSSIER_MAX).trim().to_string();
        if nom.is_empty() || self.dossiers.len() >= DOSSIERS_MAX {
            return None;
        }
        if let Some(p) = parent {
            if self.profondeur(p)? >= PROFONDEUR_MAX {
                return None;
            }
        }
        if self.dossiers.iter().any(|d| d.parent.as_deref() == parent && d.nom.to_lowercase() == nom.to_lowercase()) {
            return None;
        }
        let numero = self.dossiers.iter().filter_map(|d| d.id.strip_prefix('d')?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        let id = format!("d{numero}");
        self.dossiers.push(Dossier { id: id.clone(), nom, parent: parent.map(str::to_string) });
        Some(id)
    }

    /// Renomme un dossier ; `false` si inconnu, nom vide, ou déjà pris au même endroit.
    pub fn renommer_dossier(&mut self, id: &str, nom: &str) -> bool {
        let nom = sans_controle(nom, NOM_DOSSIER_MAX).trim().to_string();
        let Some(parent) = self.dossiers.iter().find(|d| d.id == id).map(|d| d.parent.clone()) else { return false };
        if nom.is_empty() || self.dossiers.iter().any(|d| d.id != id && d.parent == parent && d.nom.to_lowercase() == nom.to_lowercase()) {
            return false;
        }
        match self.dossiers.iter_mut().find(|d| d.id == id) {
            Some(d) => {
                d.nom = nom;
                true
            }
            None => false,
        }
    }

    /// Supprime un dossier SANS rien perdre : ses sous-dossiers et ses livres montent d'un cran (chez son parent). `false` si inconnu.
    pub fn supprimer_dossier(&mut self, id: &str) -> bool {
        let Some(parent) = self.dossiers.iter().find(|d| d.id == id).map(|d| d.parent.clone()) else { return false };
        self.dossiers.retain(|d| d.id != id);
        for d in self.dossiers.iter_mut().filter(|d| d.parent.as_deref() == Some(id)) {
            d.parent = parent.clone();
        }
        for l in self.livres.iter_mut().filter(|l| l.dossier.as_deref() == Some(id)) {
            l.dossier = parent.clone();
        }
        true
    }

    /// Range un livre dans un dossier (`None` : la racine). `false` si le livre ou le dossier est inconnu.
    pub fn ranger(&mut self, id: &str, dossier: Option<&str>) -> bool {
        if dossier.is_some_and(|d| !self.dossiers.iter().any(|x| x.id == d)) {
            return false;
        }
        match self.livres.iter_mut().find(|l| l.id == id) {
            Some(l) => {
                l.dossier = dossier.map(str::to_string);
                true
            }
            None => false,
        }
    }

    pub fn en_json(&self) -> Value {
        json!({
            "reglages": { "taille": self.reglages.taille, "defilement": self.reglages.defilement, "theme": self.reglages.theme, "moteur": self.reglages.moteur },
            "livres": self.livres.iter().map(|l| json!({
                "id": l.id, "nom": l.nom, "chemin": l.chemin, "position": l.position, "fraction": l.fraction, "luMs": l.lu_ms, "dossier": l.dossier,
            })).collect::<Vec<_>>(),
            "dossiers": self.dossiers.iter().map(|d| json!({ "id": d.id, "nom": d.nom, "parent": d.parent })).collect::<Vec<_>>(),
        })
    }

    /// Relit `lecteur.json` : tolérant — une entrée mal formée est écartée, jamais une raison de tout perdre.
    pub fn depuis_json(texte: &str) -> Self {
        let Ok(valeur) = serde_json::from_str::<Value>(texte) else { return Self::default() };
        let r = &valeur["reglages"];
        let reglages = Reglages::nettoyes(
            r["taille"].as_i64().unwrap_or(100),
            r["defilement"].as_bool().unwrap_or(false),
            r["theme"].as_str().unwrap_or("auto"),
            r["moteur"].as_str().unwrap_or(""),
        );
        let mut etat = Self { reglages, livres: Vec::new(), dossiers: Vec::new() };
        // Les dossiers d'abord : un parent doit PRÉCÉDER ses enfants (sinon : sans parent), et la profondeur reste bornée.
        for d in valeur["dossiers"].as_array().into_iter().flatten() {
            let Some(id) = d["id"].as_str().filter(|i| !i.is_empty() && i.len() <= 20 && i.bytes().all(|b| b.is_ascii_alphanumeric())) else { continue };
            let nom = sans_controle(d["nom"].as_str().unwrap_or(""), NOM_DOSSIER_MAX).trim().to_string();
            if nom.is_empty() || etat.dossiers.iter().any(|x| x.id == id) || etat.dossiers.len() >= DOSSIERS_MAX {
                continue;
            }
            let parent = d["parent"].as_str().filter(|p| etat.profondeur(p).is_some_and(|n| n < PROFONDEUR_MAX)).map(str::to_string);
            etat.dossiers.push(Dossier { id: id.to_string(), nom, parent });
        }
        for l in valeur["livres"].as_array().into_iter().flatten() {
            let Some(id) = l["id"].as_str().filter(|i| est_une_empreinte(i)) else { continue };
            if etat.livres.iter().any(|x| x.id == id) || etat.livres.len() >= LIVRES_MAX {
                continue;
            }
            etat.livres.push(Livre {
                id: id.to_string(),
                nom: sans_controle(l["nom"].as_str().unwrap_or(""), NOM_MAX),
                chemin: l["chemin"].as_str().filter(|c| !c.is_empty()).map(str::to_string),
                position: sans_controle(l["position"].as_str().unwrap_or(""), CFI_MAX),
                fraction: l["fraction"].as_f64().filter(|f| f.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0),
                lu_ms: l["luMs"].as_u64().unwrap_or(0),
                dossier: l["dossier"].as_str().filter(|d| etat.dossiers.iter().any(|x| x.id == *d)).map(str::to_string),
            });
        }
        etat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ID_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn l_empreinte_suit_le_vecteur_de_reference() {
        // SHA-256("abc"), FIPS 180-2.
        assert_eq!(empreinte_de(&b"abc"[..]).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(est_une_empreinte(&empreinte_de(&b""[..]).unwrap()));
    }

    #[test]
    fn l_empreinte_se_lit_par_morceaux_sans_changer_de_valeur() {
        let gros = vec![7u8; (1 << 16) * 3 + 5];
        let direct = format!("{:x}", Sha256::digest(&gros));
        assert_eq!(empreinte_de(&gros[..]).unwrap(), direct);
    }

    #[test]
    fn seule_une_vraie_empreinte_est_acceptee() {
        assert!(est_une_empreinte(ID_A));
        assert!(!est_une_empreinte(&ID_A[1..]));
        assert!(!est_une_empreinte(&ID_A.to_uppercase()));
        assert!(!est_une_empreinte(&format!("{}z", &ID_A[1..])));
        assert!(!est_une_empreinte("../../etc/passwd"));
        let mut etat = Etat::default();
        assert!(!etat.noter("pas-une-empreinte", "x", None, "", 0.5, 1));
        assert!(etat.livres.is_empty());
    }

    #[test]
    fn le_livre_lu_en_dernier_passe_en_tete() {
        let mut etat = Etat::default();
        etat.noter(ID_A, "A", Some("C:\\a.epub"), "epubcfi(/6/2)", 0.1, 10);
        etat.noter(ID_B, "B", None, "", 0.0, 20);
        etat.noter(ID_A, "", None, "epubcfi(/6/8)", 0.4, 30);
        assert_eq!(etat.livres.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), [ID_A, ID_B]);
        let a = etat.trouver(ID_A).unwrap();
        assert_eq!((a.position.as_str(), a.fraction, a.lu_ms), ("epubcfi(/6/8)", 0.4, 30));
        // La note de la page ne dit ni le nom ni le chemin : ils survivent.
        assert_eq!((a.nom.as_str(), a.chemin.as_deref()), ("A", Some("C:\\a.epub")));
    }

    #[test]
    fn la_fraction_et_les_textes_sont_bornes() {
        let mut etat = Etat::default();
        etat.noter(ID_A, "A\u{7}\nB", None, &format!("x\u{0}{}", "y".repeat(5000)), 7.0, 1);
        let l = etat.trouver(ID_A).unwrap();
        assert_eq!(l.fraction, 1.0);
        assert_eq!(l.nom, "AB");
        assert_eq!(l.position.chars().count(), CFI_MAX);
        assert!(!l.position.contains('\0'));
        etat.noter(ID_A, "", None, "", f64::NAN, 2);
        assert_eq!(etat.trouver(ID_A).unwrap().fraction, 0.0);
    }

    #[test]
    fn la_liste_est_plafonnee_et_garde_les_plus_recents() {
        let mut etat = Etat::default();
        for i in 0..(LIVRES_MAX + 10) {
            etat.noter(&format!("{i:064x}"), "n", None, "", 0.0, i as u64);
        }
        assert_eq!(etat.livres.len(), LIVRES_MAX);
        assert_eq!(etat.livres[0].lu_ms, (LIVRES_MAX + 9) as u64);
    }

    #[test]
    fn les_reglages_hors_bornes_sont_ramenes_dedans() {
        assert_eq!(Reglages::nettoyes(10, true, "sombre", "qwant"), Reglages { taille: 50, defilement: true, theme: "sombre".into(), moteur: "qwant".into() });
        assert_eq!(Reglages::nettoyes(9999, false, "sepia", "").taille, 300);
        assert_eq!(Reglages::nettoyes(100, false, "rose bonbon", "https://x/").theme, "auto");
        assert_eq!(Reglages::nettoyes(100, false, "auto", "https://x/").moteur, "duckduckgo", "un moteur inconnu vaut le défaut");
        assert_eq!(Reglages::default().taille, 100);
    }

    #[test]
    fn le_json_fait_l_aller_retour() {
        let mut etat = Etat { reglages: Reglages::nettoyes(130, true, "sepia", "wikipedia"), ..Etat::default() };
        etat.noter(ID_A, "Mon livre", Some("C:\\livres\\m.epub"), "epubcfi(/6/4!/4)", 0.25, 99);
        etat.noter(ID_B, "Autre", None, "", 0.0, 100);
        assert_eq!(Etat::depuis_json(&etat.en_json().to_string()), etat);
    }

    #[test]
    fn un_fichier_abime_ne_fait_rien_perdre_d_autre() {
        assert_eq!(Etat::depuis_json("pas du json"), Etat::default());
        assert_eq!(Etat::depuis_json("{}"), Etat::default());
        let texte = json!({
            "reglages": { "taille": "gros", "theme": 7 },
            "livres": [ { "id": "faux" }, { "nom": "sans id" }, 3, { "id": ID_A, "nom": "bon", "fraction": 9 }, { "id": ID_A, "nom": "doublon" } ],
        })
        .to_string();
        let etat = Etat::depuis_json(&texte);
        assert_eq!(etat.reglages, Reglages::default());
        assert_eq!(etat.livres.len(), 1);
        assert_eq!((etat.livres[0].nom.as_str(), etat.livres[0].fraction), ("bon", 1.0));
    }

    #[test]
    fn seuls_les_formats_lus_s_ouvrent() {
        for ok in ["C:\\l\\a.epub", "a.MOBI", "a.azw3", "a.fb2", "a.fbz", "a.cbz", "a.PDF", "a.azw"] {
            assert_eq!(refus_d_ouverture(Path::new(ok), Some(10)), None, "{ok}");
        }
        for non in ["a.exe", "a.txt", "a.docx", "a", "a.epub.exe", "a.djvu", ".epub"] {
            assert!(refus_d_ouverture(Path::new(non), Some(10)).is_some(), "{non}");
        }
    }

    #[test]
    fn un_fichier_absent_vide_ou_trop_gros_est_refuse_avec_son_message() {
        let p = Path::new("a.epub");
        assert_eq!(refus_d_ouverture(p, None).as_deref(), Some("Le fichier n'est plus là."));
        assert_eq!(refus_d_ouverture(p, Some(0)).as_deref(), Some("Le fichier est vide."));
        assert!(refus_d_ouverture(p, Some(TAILLE_MAX + 1)).unwrap().contains("trop gros"));
        assert_eq!(refus_d_ouverture(p, Some(TAILLE_MAX)), None);
    }

    #[test]
    fn le_filtre_du_selecteur_liste_les_extensions() {
        assert_eq!(filtre_du_selecteur(), "epub;mobi;azw;azw3;fb2;fbz;cbz;pdf");
    }

    #[test]
    fn oublier_retire_le_livre() {
        let mut etat = Etat::default();
        etat.noter(ID_A, "A", None, "", 0.0, 1);
        etat.oublier(ID_A);
        assert!(etat.livres.is_empty());
    }

    #[test]
    fn les_dossiers_s_emboitent_et_la_profondeur_est_bornee() {
        let mut etat = Etat::default();
        let mut parent: Option<String> = None;
        for n in 0..PROFONDEUR_MAX {
            parent = Some(etat.creer_dossier(parent.as_deref(), &format!("niveau {n}")).expect("dans la limite"));
        }
        assert_eq!(etat.profondeur(parent.as_deref().unwrap()), Some(PROFONDEUR_MAX));
        assert_eq!(etat.creer_dossier(parent.as_deref(), "trop profond"), None);
        assert_eq!(etat.creer_dossier(Some("inconnu"), "x"), None, "parent inconnu");
    }

    #[test]
    fn un_nom_vide_ou_deja_pris_au_meme_endroit_est_refuse() {
        let mut etat = Etat::default();
        let a = etat.creer_dossier(None, "Romans").unwrap();
        assert_eq!(etat.creer_dossier(None, "  "), None);
        assert_eq!(etat.creer_dossier(None, "romans"), None, "casse ignorée");
        assert!(etat.creer_dossier(Some(&a), "Romans").is_some(), "même nom ailleurs : permis");
        let b = etat.creer_dossier(None, "Essais").unwrap();
        assert!(!etat.renommer_dossier(&b, "ROMANS"));
        assert!(etat.renommer_dossier(&b, "Essais 2"));
        assert!(!etat.renommer_dossier("inconnu", "x"));
    }

    #[test]
    fn ranger_un_livre_le_met_dans_son_dossier_et_relire_ne_l_en_sort_pas() {
        let mut etat = Etat::default();
        etat.noter(ID_A, "A", Some("C:/a.epub"), "", 0.1, 1);
        let d = etat.creer_dossier(None, "Romans").unwrap();
        assert!(etat.ranger(ID_A, Some(&d)));
        assert!(!etat.ranger(ID_A, Some("inconnu")), "dossier inconnu");
        assert!(!etat.ranger(ID_B, Some(&d)), "livre inconnu");
        etat.noter(ID_A, "", None, "epubcfi(/6/2)", 0.5, 2);
        assert_eq!(etat.trouver(ID_A).unwrap().dossier.as_deref(), Some(d.as_str()));
        assert!(etat.ranger(ID_A, None));
        assert_eq!(etat.trouver(ID_A).unwrap().dossier, None);
    }

    #[test]
    fn supprimer_un_dossier_fait_monter_son_contenu_sans_rien_perdre() {
        let mut etat = Etat::default();
        let haut = etat.creer_dossier(None, "Haut").unwrap();
        let milieu = etat.creer_dossier(Some(&haut), "Milieu").unwrap();
        let bas = etat.creer_dossier(Some(&milieu), "Bas").unwrap();
        etat.noter(ID_A, "A", None, "", 0.0, 1);
        etat.ranger(ID_A, Some(&milieu));
        assert!(etat.supprimer_dossier(&milieu));
        assert_eq!(etat.dossiers.iter().find(|d| d.id == bas).unwrap().parent.as_deref(), Some(haut.as_str()));
        assert_eq!(etat.trouver(ID_A).unwrap().dossier.as_deref(), Some(haut.as_str()));
        assert!(etat.supprimer_dossier(&haut));
        assert_eq!(etat.dossiers.iter().find(|d| d.id == bas).unwrap().parent, None, "monte à la racine");
        assert_eq!(etat.trouver(ID_A).unwrap().dossier, None);
        assert!(!etat.supprimer_dossier("inconnu"));
    }

    #[test]
    fn les_dossiers_font_l_aller_retour_et_un_fichier_abime_ne_cree_ni_cycle_ni_orphelin() {
        let mut etat = Etat::default();
        let a = etat.creer_dossier(None, "A").unwrap();
        let b = etat.creer_dossier(Some(&a), "B").unwrap();
        etat.noter(ID_A, "A", None, "", 0.0, 1);
        etat.ranger(ID_A, Some(&b));
        assert_eq!(Etat::depuis_json(&etat.en_json().to_string()), etat);
        // un parent qui vient APRÈS son enfant, un cycle, un livre dans un dossier inconnu : rien ne boucle, rien n'est cru
        let abime = format!(
            r#"{{"dossiers":[{{"id":"x","nom":"X","parent":"y"}},{{"id":"y","nom":"Y","parent":"x"}},{{"id":"x","nom":"doublon"}},{{"id":"z","nom":"","parent":null}}],
               "livres":[{{"id":"{ID_A}","nom":"a","dossier":"inconnu"}},{{"id":"{ID_B}","nom":"b","dossier":"y"}}]}}"#
        );
        let lu = Etat::depuis_json(&abime);
        assert_eq!(lu.dossiers.len(), 2);
        // « x » citait « y », qui ne vient qu'APRÈS : écarté (c'est ce qui coupe le cycle) ; « y » cite « x », déjà là : gardé.
        assert_eq!(lu.dossiers[0].parent, None);
        assert_eq!(lu.dossiers[1].parent.as_deref(), Some("x"));
        assert_eq!((lu.profondeur("x"), lu.profondeur("y")), (Some(1), Some(2)));
        assert_eq!(lu.trouver(ID_A).unwrap().dossier, None);
        assert_eq!(lu.trouver(ID_B).unwrap().dossier.as_deref(), Some("y"));
    }
}
