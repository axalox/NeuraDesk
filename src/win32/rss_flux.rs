//! LIRE UN FLUX (RSS 2.0, Atom, RSS 1.0, JSON Feed), UN FICHIER OPML, ET TROUVER LE FLUX D'UN SITE — l'applet « Flux RSS »
//! (voir `win32::cef_rss`). Que du texte en entrée, que des structures en sortie : aucun réseau, aucun disque, tout est testé.
//!
//! Ce que les flux du monde réel imposent :
//! - le XML est souvent MAL FORMÉ pour un analyseur strict (`&nbsp;`, `&eacute;`… hérités du HTML) : quelques entités HTML
//!   courantes sont réécrites en références numériques AVANT l'analyse ;
//! - l'encodage n'est pas toujours UTF-8 : un texte qui ne l'est pas est lu comme du Latin-1 (Windows-1252 pour les caractères
//!   courants) ;
//! - les dates sont en RFC 2822 (RSS) ou RFC 3339 (Atom, JSON Feed) ; une date illisible vaut 0 (« inconnue »).

use std::fmt::Write as _;

/// Un article tel que le flux le donne.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArticleBrut {
    /// L'identité donnée par le flux (`guid`, `id`), à défaut le lien.
    pub guid: String,
    pub titre: String,
    pub lien: String,
    /// Le résumé, en HTML.
    pub resume: String,
    /// Le contenu complet quand le flux le porte (`content:encoded`, `content`), en HTML.
    pub contenu: String,
    /// Secondes depuis 1970 (UTC) ; 0 si inconnue.
    pub date: i64,
    pub auteur: String,
    /// Une image d'illustration (miniature, pièce jointe, première image du texte), ou vide.
    pub image: String,
    /// La pièce jointe audio ou vidéo (épisode de podcast), ou vide.
    pub media: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FluxBrut {
    pub titre: String,
    /// La page d'accueil du site.
    pub site: String,
    pub articles: Vec<ArticleBrut>,
}

/// Un abonnement d'un fichier OPML.
#[derive(Debug, Clone, PartialEq)]
pub struct EntreeOpml {
    pub titre: String,
    pub url: String,
    pub site: String,
    /// Le dossier (l'élément `outline` parent) ; vide à la racine.
    pub dossier: String,
}

// ───────────────────────────── texte et HTML ─────────────────────────────

/// Les octets d'un flux en texte : UTF-8 sinon Latin-1, sans le BOM.
pub fn decoder(octets: &[u8]) -> String {
    let octets = octets.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(octets);
    match std::str::from_utf8(octets) {
        Ok(t) => t.to_string(),
        Err(_) => octets.iter().map(|&o| latin1(o)).collect(),
    }
}

/// Windows-1252 : comme Latin-1, sauf 0x80–0x9F (guillemets typographiques, tirets, €…).
fn latin1(o: u8) -> char {
    const HAUT: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™',
        'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&o) {
        HAUT[usize::from(o - 0x80)]
    } else {
        char::from(o)
    }
}

/// Les entités HTML (hors XML) qu'on trouve couramment dans un flux, avec leur référence numérique.
const ENTITES: [(&str, u32); 26] = [
    ("nbsp", 160),
    ("copy", 169),
    ("reg", 174),
    ("laquo", 171),
    ("raquo", 187),
    ("hellip", 8230),
    ("mdash", 8212),
    ("ndash", 8211),
    ("lsquo", 8216),
    ("rsquo", 8217),
    ("ldquo", 8220),
    ("rdquo", 8221),
    ("bull", 8226),
    ("euro", 8364),
    ("eacute", 233),
    ("egrave", 232),
    ("agrave", 224),
    ("ecirc", 234),
    ("ccedil", 231),
    ("ocirc", 244),
    ("ugrave", 249),
    ("icirc", 238),
    ("acirc", 226),
    ("deg", 176),
    ("times", 215),
    ("trade", 8482),
];

/// `&nbsp;` → `&#160;` : l'analyseur XML refuse les entités qu'il ne connaît pas.
fn entites_html_vers_numeriques(texte: &str) -> String {
    let mut sortie = String::with_capacity(texte.len());
    let mut reste = texte;
    while let Some(i) = reste.find('&') {
        sortie.push_str(&reste[..i]);
        reste = &reste[i..];
        let remplacement = reste[1..].find(';').filter(|&fin| fin <= 8).and_then(|fin| {
            let nom = &reste[1..1 + fin];
            ENTITES.iter().find(|(n, _)| *n == nom).map(|&(_, code)| (fin + 2, code))
        });
        match remplacement {
            Some((longueur, code)) => {
                let _ = write!(sortie, "&#{code};");
                reste = &reste[longueur..];
            }
            None => {
                sortie.push('&');
                reste = &reste[1..];
            }
        }
    }
    sortie.push_str(reste);
    sortie
}

/// Les entités de base d'un texte HTML, décodées (pour les extraits et la recherche).
pub fn decoder_entites(texte: &str) -> String {
    let mut sortie = String::with_capacity(texte.len());
    let mut reste = texte;
    while let Some(i) = reste.find('&') {
        sortie.push_str(&reste[..i]);
        reste = &reste[i..];
        let decode = reste[1..].find(';').filter(|&fin| (1..=10).contains(&fin)).and_then(|fin| {
            let nom = &reste[1..1 + fin];
            let caractere = match nom {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if nom.starts_with("#x") || nom.starts_with("#X") => u32::from_str_radix(&nom[2..], 16).ok().and_then(char::from_u32),
                _ if nom.starts_with('#') => nom[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => ENTITES.iter().find(|(n, _)| *n == nom).and_then(|&(_, c)| char::from_u32(c)),
            };
            caractere.map(|c| (fin + 2, c))
        });
        match decode {
            Some((longueur, c)) => {
                sortie.push(c);
                reste = &reste[longueur..];
            }
            None => {
                sortie.push('&');
                reste = &reste[1..];
            }
        }
    }
    sortie.push_str(reste);
    sortie
}

/// Le texte d'un morceau de HTML : balises retirées (`script` et `style` avec leur contenu), entités décodées, blancs réduits.
pub fn texte_brut(html: &str) -> String {
    let mut sortie = String::with_capacity(html.len() / 2);
    let mut reste = html;
    while let Some(i) = reste.find('<') {
        sortie.push_str(&reste[..i]);
        reste = &reste[i..];
        let minuscule: String = reste.chars().take(8).collect::<String>().to_ascii_lowercase();
        let ignore = ["script", "style"].iter().find(|b| minuscule[1..].starts_with(**b));
        if let Some(balise) = ignore {
            let fin = format!("</{balise}");
            let position = reste.to_ascii_lowercase().find(&fin);
            match position.and_then(|p| reste[p..].find('>').map(|g| p + g + 1)) {
                Some(f) => reste = &reste[f..],
                None => return finir_texte(&sortie),
            }
            continue;
        }
        match reste.find('>') {
            Some(f) => {
                // Un saut de ligne dans le texte d'origine : les blocs se séparent par une espace.
                sortie.push(' ');
                reste = &reste[f + 1..];
            }
            None => break,
        }
    }
    sortie.push_str(reste);
    finir_texte(&sortie)
}

fn finir_texte(brut: &str) -> String {
    decoder_entites(brut).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Les `max` premiers caractères du texte d'un HTML, terminés par `…` s'il a été coupé.
pub fn extrait(html: &str, max: usize) -> String {
    let texte = texte_brut(html);
    if texte.chars().count() <= max {
        return texte;
    }
    let mut coupe: String = texte.chars().take(max).collect();
    if let Some(i) = coupe.rfind(' ').filter(|&i| i > max / 2) {
        coupe.truncate(i);
    }
    coupe.push('…');
    coupe
}

/// La valeur d'un attribut dans le texte d'une balise ouvrante (`src="…"`, `src='…'`, ou sans guillemets).
fn attribut(balise: &str, nom: &str) -> Option<String> {
    let minuscule = balise.to_ascii_lowercase();
    let mut depart = 0;
    while let Some(p) = minuscule[depart..].find(nom) {
        let debut = depart + p;
        depart = debut + nom.len();
        let avant = minuscule[..debut].chars().next_back();
        if !avant.is_some_and(|c| c.is_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let apres = balise[depart..].trim_start();
        let Some(valeur) = apres.strip_prefix('=') else { continue };
        let valeur = valeur.trim_start();
        let texte = match valeur.chars().next()? {
            q @ ('"' | '\'') => {
                let corps = &valeur[1..];
                &corps[..corps.find(q)?]
            }
            _ => valeur.split(|c: char| c.is_whitespace() || c == '>').next()?,
        };
        return Some(decoder_entites(texte));
    }
    None
}

/// Les balises ouvrantes `<nom …>` d'un HTML (le texte entre `<` et `>`).
fn balises<'a>(html: &'a str, nom: &str) -> Vec<&'a str> {
    let mut trouvees = Vec::new();
    let minuscule = html.to_ascii_lowercase();
    let ouvrante = format!("<{nom}");
    let mut depart = 0;
    while let Some(p) = minuscule[depart..].find(&ouvrante) {
        let debut = depart + p;
        let suite = minuscule[debut + ouvrante.len()..].chars().next();
        depart = debut + ouvrante.len();
        if !suite.is_some_and(|c| c.is_whitespace() || c == '/' || c == '>') {
            continue;
        }
        if let Some(fin) = html[debut..].find('>') {
            trouvees.push(&html[debut..debut + fin]);
            depart = debut + fin;
        }
    }
    trouvees
}

/// La première image d'un morceau de HTML.
pub fn premiere_image(html: &str) -> String {
    balises(html, "img").iter().filter_map(|b| attribut(b, "src")).find(|s| s.starts_with("http") || s.starts_with("//")).unwrap_or_default()
}

// ───────────────────────────── dates ─────────────────────────────

/// Jours depuis 1970-01-01 d'une date civile (algorithme de Howard Hinnant).
fn jours_civils(annee: i64, mois: i64, jour: i64) -> i64 {
    let a = if mois <= 2 { annee - 1 } else { annee };
    let ere = if a >= 0 { a } else { a - 399 } / 400;
    let annee_ere = a - ere * 400;
    let m = if mois > 2 { mois - 3 } else { mois + 9 };
    let jour_annee = (153 * m + 2) / 5 + jour - 1;
    let jour_ere = annee_ere * 365 + annee_ere / 4 - annee_ere / 100 + jour_annee;
    ere * 146_097 + jour_ere - 719_468
}

/// `Tue, 10 Jun 2003 04:00:00 GMT`, `10 Jun 2003 04:00 +0200`… → secondes UTC.
pub fn date_rfc2822(texte: &str) -> Option<i64> {
    let texte = texte.trim();
    let texte = texte.split_once(',').map_or(texte, |(_, r)| r).trim();
    let mut mots = texte.split_whitespace();
    let jour: i64 = mots.next()?.parse().ok()?;
    let mois = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
        .iter()
        .position(|m| mots.clone().next().is_some_and(|x| x.to_ascii_lowercase().starts_with(m)))? as i64
        + 1;
    mots.next();
    let mut annee: i64 = mots.next()?.parse().ok()?;
    if annee < 100 {
        annee += if annee < 70 { 2000 } else { 1900 };
    }
    let heure = mots.next().unwrap_or("00:00:00");
    let mut h = heure.split(':').map(|x| x.parse::<i64>().unwrap_or(0));
    let (hh, mm, ss) = (h.next().unwrap_or(0), h.next().unwrap_or(0), h.next().unwrap_or(0));
    let decalage = mots.next().map_or(0, decalage_zone);
    Some(jours_civils(annee, mois, jour) * 86_400 + hh * 3600 + mm * 60 + ss - decalage)
}

/// `+0200`, `-0500`, `GMT`, `EST`… → secondes à ENLEVER pour passer à UTC.
fn decalage_zone(zone: &str) -> i64 {
    let signe = |c: char| if c == '-' { -1 } else { 1 };
    if let Some(premier) = zone.chars().next().filter(|c| *c == '+' || *c == '-') {
        let chiffres: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
        if chiffres.len() == 4 {
            let (h, m) = (chiffres[..2].parse::<i64>().unwrap_or(0), chiffres[2..].parse::<i64>().unwrap_or(0));
            return signe(premier) * (h * 3600 + m * 60);
        }
        return 0;
    }
    match zone.to_ascii_uppercase().as_str() {
        "EST" => -5 * 3600,
        "EDT" => -4 * 3600,
        "CST" => -6 * 3600,
        "CDT" => -5 * 3600,
        "MST" => -7 * 3600,
        "MDT" => -6 * 3600,
        "PST" => -8 * 3600,
        "PDT" => -7 * 3600,
        _ => 0,
    }
}

/// `2003-12-13T18:30:02Z`, `2003-12-13T18:30:02.25+01:00`, `2003-12-13` → secondes UTC.
pub fn date_rfc3339(texte: &str) -> Option<i64> {
    let texte = texte.trim();
    let (date, heure) = texte.split_once(['T', 't', ' ']).unwrap_or((texte, ""));
    let mut d = date.split('-');
    let (annee, mois, jour) = (d.next()?.parse::<i64>().ok()?, d.next()?.parse::<i64>().ok()?, d.next()?.parse::<i64>().ok()?);
    if !(1..=12).contains(&mois) || !(1..=31).contains(&jour) {
        return None;
    }
    let mut secondes = jours_civils(annee, mois, jour) * 86_400;
    if heure.is_empty() {
        return Some(secondes);
    }
    let position_zone = heure.find(['Z', 'z', '+']).or_else(|| heure.rfind('-'));
    let (clair, zone) = position_zone.map_or((heure, ""), |i| heure.split_at(i));
    let mut h = clair.split(':');
    secondes += h.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 3600;
    secondes += h.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 60;
    secondes += h.next().and_then(|x| x.split('.').next()?.parse::<i64>().ok()).unwrap_or(0);
    if let Some(signe) = zone.chars().next().filter(|c| *c == '+' || *c == '-') {
        let chiffres: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
        if chiffres.len() >= 2 {
            let h = chiffres[..2].parse::<i64>().unwrap_or(0);
            let m = chiffres.get(2..4).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            secondes -= if signe == '-' { -1 } else { 1 } * (h * 3600 + m * 60);
        }
    }
    Some(secondes)
}

fn date_quelconque(texte: &str) -> i64 {
    date_rfc3339(texte).or_else(|| date_rfc2822(texte)).unwrap_or(0)
}

// ───────────────────────────── l'analyse d'un flux ─────────────────────────────

/// Analyse un flux, quel que soit son format.
pub fn analyser(octets: &[u8]) -> Result<FluxBrut, String> {
    let texte = decoder(octets);
    let debut = texte.trim_start();
    if debut.starts_with('{') {
        return analyser_json(debut);
    }
    if debut.is_empty() {
        return Err("Le flux est vide.".into());
    }
    let propre = entites_html_vers_numeriques(debut);
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&propre, options).map_err(|e| format!("Ce n'est pas un flux lisible ({e})."))?;
    let racine = doc.root_element();
    match racine.tag_name().name() {
        "rss" => {
            let canal = enfant(racine, "channel").ok_or("Flux RSS sans <channel>.")?;
            Ok(analyser_canal(canal, canal))
        }
        "RDF" => {
            let canal = enfant(racine, "channel").ok_or("Flux RSS 1.0 sans <channel>.")?;
            Ok(analyser_canal(canal, racine))
        }
        "feed" => Ok(analyser_atom(racine)),
        autre => Err(format!("Format de flux inconnu (<{autre}>).")),
    }
}

fn enfant<'a, 'b>(n: roxmltree::Node<'a, 'b>, nom: &str) -> Option<roxmltree::Node<'a, 'b>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == nom)
}

/// Le texte d'un élément (CDATA compris), nettoyé aux deux bouts.
fn texte_de(n: roxmltree::Node) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>().trim().to_string()
}

fn texte_enfant(n: roxmltree::Node, nom: &str) -> String {
    enfant(n, nom).map(texte_de).unwrap_or_default()
}

/// RSS 2.0 (`conteneur` = le canal) ou RSS 1.0 (`conteneur` = la racine, les `item` sont ses frères du canal).
fn analyser_canal(canal: roxmltree::Node, conteneur: roxmltree::Node) -> FluxBrut {
    let articles = conteneur.children().filter(|c| c.is_element() && c.tag_name().name() == "item").map(article_rss).collect();
    FluxBrut { titre: decoder_entites(&texte_enfant(canal, "title")), site: texte_enfant(canal, "link"), articles }
}

fn article_rss(item: roxmltree::Node) -> ArticleBrut {
    let lien = texte_enfant(item, "link");
    let guid = texte_enfant(item, "guid");
    let mut a = ArticleBrut {
        guid: if guid.is_empty() { lien.clone() } else { guid },
        titre: decoder_entites(&texte_enfant(item, "title")),
        lien,
        resume: texte_enfant(item, "description"),
        contenu: texte_enfant(item, "encoded"),
        ..Default::default()
    };
    let date = ["pubDate", "date", "published", "updated"].iter().map(|n| texte_enfant(item, n)).find(|d| !d.is_empty()).unwrap_or_default();
    a.date = date_quelconque(&date);
    a.auteur = ["creator", "author"].iter().map(|n| texte_enfant(item, n)).find(|d| !d.is_empty()).unwrap_or_default();
    a.image = image_de_l_element(item);
    a.media = media_de_l_element(item);
    if a.image.is_empty() {
        a.image = premiere_image(if a.contenu.is_empty() { &a.resume } else { &a.contenu });
    }
    a
}

/// Une miniature (`media:thumbnail`), un média image (`media:content`) ou une pièce jointe image (`enclosure`).
fn image_de_l_element(n: roxmltree::Node) -> String {
    for c in n.children().filter(|c| c.is_element()) {
        let nom = c.tag_name().name();
        let url = c.attribute("url").or_else(|| c.attribute("href")).unwrap_or("");
        let type_mime = c.attribute("type").unwrap_or("");
        let est_image = type_mime.starts_with("image/") || c.attribute("medium") == Some("image");
        if url.starts_with("http") && (nom == "thumbnail" || ((nom == "content" || nom == "enclosure") && est_image)) {
            return url.to_string();
        }
    }
    String::new()
}

/// Une pièce jointe audio ou vidéo : `enclosure` (RSS), `link rel="enclosure"` (Atom). Seules les adresses http(s) passent.
fn media_de_l_element(n: roxmltree::Node) -> String {
    for c in n.children().filter(|c| c.is_element()) {
        let nom = c.tag_name().name();
        let url = c.attribute("url").or_else(|| c.attribute("href")).unwrap_or("");
        let type_mime = c.attribute("type").unwrap_or("");
        let est_media = type_mime.starts_with("audio/") || type_mime.starts_with("video/");
        let jointe = nom == "enclosure" || (nom == "link" && c.attribute("rel") == Some("enclosure"));
        if jointe && est_media && (url.starts_with("http://") || url.starts_with("https://")) {
            return url.to_string();
        }
    }
    String::new()
}

fn analyser_atom(feed: roxmltree::Node) -> FluxBrut {
    let titre = decoder_entites(&texte_enfant(feed, "title"));
    let site = lien_atom(feed);
    let articles = feed
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "entry")
        .map(|e| {
            let lien = lien_atom(e);
            let id = texte_enfant(e, "id");
            let date = ["published", "updated"].iter().map(|n| texte_enfant(e, n)).find(|d| !d.is_empty()).unwrap_or_default();
            let mut a = ArticleBrut {
                guid: if id.is_empty() { lien.clone() } else { id },
                titre: decoder_entites(&texte_enfant(e, "title")),
                lien,
                resume: texte_enfant(e, "summary"),
                contenu: texte_enfant(e, "content"),
                date: date_quelconque(&date),
                auteur: enfant(e, "author").map(|a| texte_enfant(a, "name")).unwrap_or_default(),
                image: image_de_l_element(e),
                media: media_de_l_element(e),
            };
            if a.image.is_empty() {
                a.image = premiere_image(if a.contenu.is_empty() { &a.resume } else { &a.contenu });
            }
            a
        })
        .collect();
    FluxBrut { titre, site, articles }
}

/// Le lien d'un flux ou d'une entrée Atom : `rel="alternate"` (ou sans `rel`), sinon le premier.
fn lien_atom(n: roxmltree::Node) -> String {
    let liens: Vec<_> = n.children().filter(|c| c.is_element() && c.tag_name().name() == "link").collect();
    let choisi = liens.iter().find(|l| matches!(l.attribute("rel"), None | Some("alternate"))).or_else(|| liens.first());
    choisi.and_then(|l| l.attribute("href")).unwrap_or("").to_string()
}

fn analyser_json(texte: &str) -> Result<FluxBrut, String> {
    let v: serde_json::Value = serde_json::from_str(texte).map_err(|e| format!("Ce n'est pas un flux lisible ({e})."))?;
    let chaine = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    if !chaine(&v, "version").contains("jsonfeed") {
        return Err("Format de flux inconnu (JSON sans version « jsonfeed »).".into());
    }
    let articles = v
        .get("items")
        .and_then(|i| i.as_array())
        .map(|items| {
            items
                .iter()
                .map(|i| {
                    let lien = chaine(i, "url");
                    let id = chaine(i, "id");
                    let contenu = chaine(i, "content_html");
                    let resume = if chaine(i, "summary").is_empty() { chaine(i, "content_text") } else { chaine(i, "summary") };
                    let auteur = i
                        .get("authors")
                        .and_then(|a| a.get(0))
                        .map(|a| chaine(a, "name"))
                        .or_else(|| i.get("author").map(|a| chaine(a, "name")))
                        .unwrap_or_default();
                    let mut a = ArticleBrut {
                        guid: if id.is_empty() { lien.clone() } else { id },
                        titre: chaine(i, "title"),
                        lien,
                        resume,
                        contenu,
                        date: date_quelconque(&chaine(i, "date_published")),
                        auteur,
                        image: chaine(i, "image"),
                        media: i
                            .get("attachments")
                            .and_then(|a| a.as_array())
                            .and_then(|a| {
                                a.iter().find(|p| {
                                    let t = chaine(p, "mime_type");
                                    (t.starts_with("audio/") || t.starts_with("video/")) && chaine(p, "url").starts_with("http")
                                })
                            })
                            .map(|p| chaine(p, "url"))
                            .unwrap_or_default(),
                    };
                    if a.image.is_empty() {
                        a.image = premiere_image(&a.contenu);
                    }
                    a
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(FluxBrut { titre: chaine(&v, "title"), site: chaine(&v, "home_page_url"), articles })
}

// ───────────────────────────── l'OPML ─────────────────────────────

/// Les abonnements d'un fichier OPML, avec leur dossier.
pub fn lire_opml(octets: &[u8]) -> Result<Vec<EntreeOpml>, String> {
    let texte = decoder(octets);
    let propre = entites_html_vers_numeriques(texte.trim_start());
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&propre, options).map_err(|e| format!("Fichier OPML illisible ({e})."))?;
    if doc.root_element().tag_name().name() != "opml" {
        return Err("Ce fichier n'est pas un OPML.".into());
    }
    let mut entrees = Vec::new();
    for o in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "outline") {
        let url = o.attribute("xmlUrl").or_else(|| o.attribute("xmlurl")).unwrap_or("").trim();
        if url.is_empty() {
            continue;
        }
        let nom = |n: roxmltree::Node| n.attribute("title").or_else(|| n.attribute("text")).unwrap_or("").trim().to_string();
        let dossier = o
            .ancestors()
            .skip(1)
            .filter(|a| a.is_element() && a.tag_name().name() == "outline")
            .map(nom)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" / ");
        entrees.push(EntreeOpml { titre: nom(o), url: url.to_string(), site: o.attribute("htmlUrl").unwrap_or("").to_string(), dossier });
    }
    Ok(entrees)
}

fn echapper_xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Un fichier OPML 2.0 : un `outline` par dossier, puis un par abonnement.
pub fn ecrire_opml(entrees: &[EntreeOpml]) -> String {
    let mut sortie = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head><title>NeuraDesk — abonnements</title></head>\n  <body>\n");
    let ligne = |e: &EntreeOpml, marge: &str| {
        format!(
            "{marge}<outline type=\"rss\" text=\"{t}\" title=\"{t}\" xmlUrl=\"{u}\" htmlUrl=\"{s}\"/>\n",
            t = echapper_xml(&e.titre),
            u = echapper_xml(&e.url),
            s = echapper_xml(&e.site)
        )
    };
    for e in entrees.iter().filter(|e| e.dossier.is_empty()) {
        sortie.push_str(&ligne(e, "    "));
    }
    let mut dossiers: Vec<&str> = entrees.iter().map(|e| e.dossier.as_str()).filter(|d| !d.is_empty()).collect();
    dossiers.sort_unstable();
    dossiers.dedup();
    for d in dossiers {
        let _ = writeln!(sortie, "    <outline text=\"{t}\" title=\"{t}\">", t = echapper_xml(d));
        for e in entrees.iter().filter(|e| e.dossier == d) {
            sortie.push_str(&ligne(e, "      "));
        }
        sortie.push_str("    </outline>\n");
    }
    sortie.push_str("  </body>\n</opml>\n");
    sortie
}

// ───────────────────────────── trouver le flux d'un site ─────────────────────────────

/// Les RACCOURCIS DE SOURCE : ce que l'utilisateur saisit pour suivre un subreddit, un dépôt GitHub, un compte Mastodon, une chaîne ou une
/// liste YouTube → l'adresse de leur flux. Rend `None` si la saisie n'en est pas un (elle suit alors le chemin ordinaire : flux direct
/// ou découverte sur la page). Une chaîne YouTube donnée par son `@nom` n'est pas ici : sa page annonce son flux, la découverte le trouve.
pub fn adresse_de_source(saisie: &str) -> Option<String> {
    let t = saisie.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let sans_schema = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).unwrap_or(t);
    let sans_www = sans_schema.strip_prefix("www.").or_else(|| sans_schema.strip_prefix("old.")).unwrap_or(sans_schema);
    let (hote, chemin) = sans_www.split_once('/').map_or((sans_www, ""), |(h, c)| (h, c));
    let chemin = chemin.split(['?', '#']).next().unwrap_or("").trim_matches('/');
    let propre = |n: &str| !n.is_empty() && n.len() <= 100 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    // Mastodon : @compte@instance
    if let Some(reste) = t.strip_prefix('@') {
        let (compte, instance) = reste.split_once('@')?;
        return (propre(compte) && instance.contains('.') && propre(instance)).then(|| format!("https://{instance}/@{compte}.rss"));
    }
    // Reddit : r/nom ou reddit.com/r/nom[/…]
    let sous_reddit = if hote == "reddit.com" { chemin.strip_prefix("r/") } else { None };
    let sous_reddit = sous_reddit.or_else(|| t.strip_prefix("r/").filter(|_| !t.contains('.')));
    if let Some(reste) = sous_reddit {
        let nom = reste.split('/').next().unwrap_or("");
        return propre(nom).then(|| format!("https://www.reddit.com/r/{nom}/.rss"));
    }
    // GitHub : github.com/propriétaire/dépôt → les versions
    if hote == "github.com" {
        let morceaux: Vec<&str> = chemin.split('/').collect();
        if morceaux.len() == 2 && propre(morceaux[0]) && propre(morceaux[1]) {
            return Some(format!("https://github.com/{}/{}/releases.atom", morceaux[0], morceaux[1]));
        }
        return None;
    }
    // YouTube : /channel/UC… ou /playlist?list=…
    if hote == "youtube.com" || hote == "m.youtube.com" {
        if let Some(id) = chemin.strip_prefix("channel/") {
            let id = id.split('/').next().unwrap_or("");
            return propre(id).then(|| format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"));
        }
        if chemin == "playlist" {
            let liste = t.split(['?', '&']).find_map(|p| p.strip_prefix("list="))?;
            return propre(liste).then(|| format!("https://www.youtube.com/feeds/videos.xml?playlist_id={liste}"));
        }
    }
    None
}

/// Ce qu'on peut faire d'une adresse saisie : l'adresse complète (`https://` ajouté si elle n'a pas de schéma), ou `None`.
pub fn adresse_valide(saisie: &str) -> Option<String> {
    let t = saisie.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let complete = if t.starts_with("http://") || t.starts_with("https://") { t.to_string() } else if t.contains("://") { return None } else { format!("https://{t}") };
    let hote = complete.split("://").nth(1)?.split(['/', '?', '#']).next()?;
    (hote.contains('.') || hote == "localhost").then_some(complete)
}

/// Rend `lien` absolu par rapport à la page `base`.
pub fn resoudre(base: &str, lien: &str) -> String {
    let lien = lien.trim();
    if lien.starts_with("http://") || lien.starts_with("https://") {
        return lien.to_string();
    }
    let Some((schema, reste)) = base.split_once("://") else { return lien.to_string() };
    if let Some(sans) = lien.strip_prefix("//") {
        return format!("{schema}://{sans}");
    }
    let hote_fin = reste.find(['/', '?', '#']).unwrap_or(reste.len());
    let (hote, chemin) = reste.split_at(hote_fin);
    let chemin = chemin.split(['?', '#']).next().unwrap_or("");
    if lien.starts_with('/') {
        return format!("{schema}://{hote}{lien}");
    }
    let dossier = chemin.rfind('/').map_or("/", |i| &chemin[..=i]);
    format!("{schema}://{hote}{dossier}{lien}")
}

/// Les flux qu'une page HTML annonce (`<link rel="alternate" type="application/rss+xml" href="…">`), `(adresse, titre)`.
pub fn decouvrir(html: &str, base: &str) -> Vec<(String, String)> {
    let mut trouves: Vec<(String, String)> = Vec::new();
    for b in balises(html, "link") {
        let rel = attribut(b, "rel").unwrap_or_default().to_ascii_lowercase();
        let genre = attribut(b, "type").unwrap_or_default().to_ascii_lowercase();
        if !rel.split_whitespace().any(|r| r == "alternate") || !(genre.contains("rss") || genre.contains("atom") || genre.contains("feed+json") || genre == "application/xml" || genre == "text/xml") {
            continue;
        }
        let Some(href) = attribut(b, "href") else { continue };
        let url = resoudre(base, &href);
        if !trouves.iter().any(|(u, _)| *u == url) {
            trouves.push((url, attribut(b, "title").unwrap_or_default()));
        }
    }
    trouves
}

/// Un contenu ressemble-t-il à un flux (et non à une page web) ?
pub fn ressemble_a_un_flux(octets: &[u8]) -> bool {
    let debut: String = decoder(&octets[..octets.len().min(2048)]).to_ascii_lowercase();
    let t = debut.trim_start();
    t.contains("<rss") || t.contains("<feed") || t.contains("<rdf:rdf") || (t.starts_with('{') && t.contains("jsonfeed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:media="http://search.yahoo.com/mrss/">
<channel><title>Le Monde &amp; moi</title><link>https://exemple.fr/</link>
<item><title>Premier</title><link>https://exemple.fr/1</link><guid isPermaLink="false">id-1</guid>
<description><![CDATA[<p>Résumé <b>gras</b>&nbsp;ici</p>]]></description>
<content:encoded><![CDATA[<p>Texte complet</p><img src="https://exemple.fr/a.jpg">]]></content:encoded>
<pubDate>Tue, 10 Jun 2003 04:00:00 +0200</pubDate><dc:creator>Alice</dc:creator>
<media:thumbnail url="https://exemple.fr/mini.png"/></item>
<item><title>Deuxième</title><link>https://exemple.fr/2</link></item>
</channel></rss>"#;

    #[test]
    fn un_flux_rss_donne_titre_site_et_articles() {
        let f = analyser(RSS.as_bytes()).expect("rss");
        assert_eq!(f.titre, "Le Monde & moi");
        assert_eq!(f.site, "https://exemple.fr/");
        assert_eq!(f.articles.len(), 2);
        let a = &f.articles[0];
        assert_eq!((a.guid.as_str(), a.titre.as_str(), a.auteur.as_str()), ("id-1", "Premier", "Alice"));
        assert!(a.resume.contains("<b>gras</b>") && a.contenu.contains("Texte complet"));
        assert_eq!(a.image, "https://exemple.fr/mini.png");
        assert_eq!(a.date, 1_055_210_400);
    }

    #[test]
    fn sans_guid_le_lien_fait_l_identite() {
        let f = analyser(RSS.as_bytes()).unwrap();
        assert_eq!(f.articles[1].guid, "https://exemple.fr/2");
        assert_eq!(f.articles[1].date, 0);
    }

    #[test]
    fn un_flux_atom_donne_ses_entrees() {
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Blog</title><link href="https://b.fr/" rel="alternate"/><link href="https://b.fr/atom" rel="self"/>
<entry><title>Billet</title><id>tag:b.fr,1</id><link rel="alternate" href="https://b.fr/1"/><updated>2003-12-13T18:30:02+01:00</updated>
<summary>court</summary><content type="html">&lt;p&gt;long &lt;img src="https://b.fr/i.png"&gt;&lt;/p&gt;</content><author><name>Bob</name></author></entry></feed>"#;
        let f = analyser(atom.as_bytes()).unwrap();
        assert_eq!((f.titre.as_str(), f.site.as_str()), ("Blog", "https://b.fr/"));
        let e = &f.articles[0];
        assert_eq!((e.guid.as_str(), e.lien.as_str(), e.auteur.as_str()), ("tag:b.fr,1", "https://b.fr/1", "Bob"));
        assert_eq!(e.date, 1_071_336_602);
        assert_eq!(e.image, "https://b.fr/i.png");
    }

    #[test]
    fn un_flux_rss1_a_ses_items_hors_du_canal() {
        let rdf = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel><title>Vieux</title><link>https://v.fr/</link></channel>
<item><title>Un</title><link>https://v.fr/u</link><dc:date>2004-01-02T00:00:00Z</dc:date></item></rdf:RDF>"#;
        let f = analyser(rdf.as_bytes()).unwrap();
        assert_eq!(f.articles.len(), 1);
        assert_eq!(f.articles[0].date, 1_073_001_600);
    }

    #[test]
    fn un_json_feed_est_lu() {
        let j = r#"{"version":"https://jsonfeed.org/version/1.1","title":"J","home_page_url":"https://j.fr","items":[{"id":"1","url":"https://j.fr/1","title":"T","content_html":"<p>x</p>","date_published":"2020-02-03T04:05:06Z","authors":[{"name":"Zoé"}]}]}"#;
        let f = analyser(j.as_bytes()).unwrap();
        assert_eq!((f.titre.as_str(), f.articles[0].auteur.as_str()), ("J", "Zoé"));
        assert_eq!(f.articles[0].date, 1_580_702_706);
    }

    #[test]
    fn les_entites_html_ne_cassent_pas_l_analyse_et_le_latin1_est_lu() {
        let xml = "<rss><channel><title>Caf&eacute;&nbsp;noir</title><item><title>a</title></item></channel></rss>";
        assert_eq!(analyser(xml.as_bytes()).unwrap().titre, "Café\u{a0}noir");
        let latin1 = b"<rss><channel><title>Caf\xe9 \x92</title></channel></rss>";
        assert_eq!(analyser(latin1).unwrap().titre, "Café ’");
    }

    #[test]
    fn une_page_web_n_est_pas_un_flux() {
        assert!(analyser(b"<html><body>bonjour</body></html>").is_err());
        assert!(analyser(b"").is_err());
        assert!(!ressemble_a_un_flux(b"<!doctype html><html></html>"));
        assert!(ressemble_a_un_flux(RSS.as_bytes()));
    }

    #[test]
    fn les_dates_des_deux_formes() {
        assert_eq!(date_rfc2822("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(date_rfc2822("1 Jan 1970 01:00 +0100"), Some(0));
        assert_eq!(date_rfc2822("Mon, 02 Jan 2006 15:04:05 EST"), Some(1_136_232_245));
        assert_eq!(date_rfc3339("1970-01-02"), Some(86_400));
        assert_eq!(date_rfc3339("2020-02-03T04:05:06.789Z"), Some(1_580_702_706));
        assert_eq!(date_rfc3339("n'importe quoi"), None);
    }

    #[test]
    fn le_texte_brut_et_l_extrait() {
        assert_eq!(texte_brut("<p>Un <b>deux</b>&nbsp;trois</p><script>x()</script><p>quatre &amp; cinq</p>"), "Un deux trois quatre & cinq");
        assert_eq!(extrait("<p>un deux trois quatre cinq</p>", 12), "un deux…");
        assert_eq!(extrait("court", 50), "court");
    }

    #[test]
    fn la_premiere_image_ignore_les_chemins_relatifs() {
        assert_eq!(premiere_image(r#"<img src="/a.png"><IMG alt="x" src='https://s.fr/b.jpg'>"#), "https://s.fr/b.jpg");
        assert_eq!(premiere_image("<p>rien</p>"), "");
    }

    #[test]
    fn l_opml_garde_les_dossiers_et_revient_identique() {
        let opml = r#"<?xml version="1.0"?><opml version="2.0"><head/><body>
<outline text="Seul" xmlUrl="https://s.fr/rss" htmlUrl="https://s.fr"/>
<outline text="Tech"><outline text="Un &amp; deux" type="rss" xmlUrl="https://t.fr/rss"/><outline text="Sans adresse"/></outline></body></opml>"#;
        let e = lire_opml(opml.as_bytes()).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].titre.as_str(), e[0].dossier.as_str(), e[0].site.as_str()), ("Seul", "", "https://s.fr"));
        assert_eq!((e[1].titre.as_str(), e[1].dossier.as_str()), ("Un & deux", "Tech"));
        let relu = lire_opml(ecrire_opml(&e).as_bytes()).unwrap();
        assert_eq!(relu.len(), 2);
        assert!(relu.contains(&e[1]) && relu.contains(&e[0]));
        assert!(lire_opml(b"<html/>").is_err());
    }

    #[test]
    fn les_adresses_saisies() {
        assert_eq!(adresse_valide("exemple.fr/rss"), Some("https://exemple.fr/rss".into()));
        assert_eq!(adresse_valide(" http://a.fr "), Some("http://a.fr".into()));
        assert_eq!(adresse_valide("javascript:alert(1)"), None);
        assert_eq!(adresse_valide("file://c/x"), None);
        assert_eq!(adresse_valide("deux mots"), None);
        assert_eq!(adresse_valide("motseul"), None);
    }

    #[test]
    fn les_liens_relatifs_se_resolvent() {
        let base = "https://s.fr/blog/page.html?x=1";
        assert_eq!(resoudre(base, "/feed.xml"), "https://s.fr/feed.xml");
        assert_eq!(resoudre(base, "feed.xml"), "https://s.fr/blog/feed.xml");
        assert_eq!(resoudre(base, "//cdn.fr/f"), "https://cdn.fr/f");
        assert_eq!(resoudre(base, "https://a.fr/f"), "https://a.fr/f");
        assert_eq!(resoudre("https://s.fr", "f.xml"), "https://s.fr/f.xml");
    }

    #[test]
    fn la_decouverte_trouve_les_flux_annonces_par_la_page() {
        let html = r#"<head><link rel="stylesheet" href="s.css"><link rel="alternate" type="application/rss+xml" title="Tout" href="/rss.xml">
<LINK REL="alternate" TYPE="application/atom+xml" HREF="atom.xml"><link rel="alternate" hreflang="en" href="/en"><link rel="alternate" type="application/rss+xml" href="/rss.xml"></head>"#;
        let d = decouvrir(html, "https://s.fr/blog/");
        assert_eq!(d, vec![("https://s.fr/rss.xml".to_string(), "Tout".to_string()), ("https://s.fr/blog/atom.xml".to_string(), String::new())]);
    }

    #[test]
    fn les_raccourcis_de_source_donnent_l_adresse_du_flux() {
        assert_eq!(adresse_de_source("r/rust").as_deref(), Some("https://www.reddit.com/r/rust/.rss"));
        assert_eq!(adresse_de_source("https://www.reddit.com/r/linux/top/?t=week").as_deref(), Some("https://www.reddit.com/r/linux/.rss"));
        assert_eq!(adresse_de_source("github.com/rust-lang/rust").as_deref(), Some("https://github.com/rust-lang/rust/releases.atom"));
        assert_eq!(adresse_de_source("https://github.com/rust-lang/rust/").as_deref(), Some("https://github.com/rust-lang/rust/releases.atom"));
        assert_eq!(adresse_de_source("@Gargron@mastodon.social").as_deref(), Some("https://mastodon.social/@Gargron.rss"));
        assert_eq!(adresse_de_source("https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9Ttw").as_deref(), Some("https://www.youtube.com/feeds/videos.xml?channel_id=UC_x5XG1OV2P6uZZ5FSM9Ttw"));
        assert_eq!(adresse_de_source("https://www.youtube.com/playlist?list=PLabc123").as_deref(), Some("https://www.youtube.com/feeds/videos.xml?playlist_id=PLabc123"));
    }

    #[test]
    fn ce_qui_n_est_pas_un_raccourci_passe_son_chemin() {
        for non in ["blog.rust-lang.org", "https://github.com/rust-lang", "https://github.com/rust-lang/rust/issues", "https://exemple.fr/r/rust", "@seul", "@a@b", "r/", "r/a b", "", "https://youtube.com/@Fireship", "rust.fr"] {
            assert_eq!(adresse_de_source(non), None, "{non:?}");
        }
    }

    #[test]
    fn la_piece_jointe_audio_d_un_podcast_est_lue() {
        let rss = br#"<rss version="2.0"><channel><title>P</title><item><title>Ep 1</title><guid>1</guid>
            <enclosure url="https://cdn.exemple.fr/ep1.mp3" length="1" type="audio/mpeg"/></item>
            <item><title>Ep 2</title><guid>2</guid><enclosure url="javascript:alert(1)" type="audio/mpeg"/></item>
            <item><title>Img</title><guid>3</guid><enclosure url="https://x.fr/i.png" type="image/png"/></item></channel></rss>"#;
        let f = analyser(rss).unwrap();
        assert_eq!(f.articles[0].media, "https://cdn.exemple.fr/ep1.mp3");
        assert_eq!(f.articles[1].media, "");
        assert_eq!(f.articles[2].media, "");
        assert_eq!(f.articles[2].image, "https://x.fr/i.png");
    }
}
