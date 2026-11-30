//! **CE QUE LA PAGE DE L'AGENDA DEMANDE**, validé — PUR et testé (voir `cef_agenda`, qui ne
//! fait que le câblage). La page n'est qu'une commodité : tout ce qu'elle envoie (JSON de
//! formulaire, identifiants) est relu ici, contre le magasin, avant de devenir un objet.
//!
//! Chaque fonction rend `Err(code)` : un code COURT que la page traduit (`invalide`,
//! `inconnu`, `dernier`, `refuse`). Rien n'est modifié quand elle échoue.

use serde_json::{json, Value};

use super::agenda_partage::{id_valide, nouvel_id, Evenement, Genre, Magasin, Objet};

/// La couleur d'un calendrier quand la page n'en donne pas de valide.
pub const COULEUR_DEFAUT: &str = "#4aa3ff";
const NOM_MAX: usize = 40;
const COMMENTAIRE_MAX: usize = 2000;
const MEMO_MAX: usize = 1000;

pub type Resultat = Result<(), &'static str>;

/// `#rrggbb`, en minuscules — rien d'autre n'entre dans un style de la page.
pub fn couleur_valide(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn texte(v: &Value, champ: &str, max: usize) -> String {
    v.get(champ).and_then(Value::as_str).unwrap_or("").trim().chars().take(max).collect()
}

/// L'horodatage d'une modification : jamais en deçà de celui de la version qu'on remplace,
/// même si l'horloge a reculé (sinon la modification perdrait contre l'ancienne).
fn horodatage(existant: Option<&Objet>, maintenant: i64) -> i64 {
    existant.map_or(maintenant, |o| maintenant.max(o.modifie + 1))
}

fn calendrier_vivant(m: &Magasin, id: &str) -> bool {
    m.objets.get(id).is_some_and(|o| o.genre == Genre::Calendrier && !o.supprime)
}

/// L'objet vivant de ce genre, ou le code d'erreur.
fn vivant<'a>(m: &'a Magasin, id: &str, genre: Genre) -> Result<&'a Objet, &'static str> {
    if !id_valide(id) {
        return Err("invalide");
    }
    match m.objets.get(id) {
        Some(o) if o.genre == genre && !o.supprime => Ok(o),
        _ => Err("inconnu"),
    }
}

/// Le `id` du JSON s'il y en a un (une MODIFICATION : il doit désigner un objet vivant de
/// ce genre), sinon un identifiant neuf.
fn id_de(m: &Magasin, v: &Value, genre: Genre) -> Result<(String, Option<Objet>), &'static str> {
    match v.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(id) => Ok((id.to_string(), Some(vivant(m, id, genre)?.clone()))),
        None => Ok((nouvel_id(), None)),
    }
}

/// Crée ou renomme un calendrier : `{ id?, nom, couleur }`.
pub fn enregistrer_calendrier(m: &mut Magasin, v: &Value, auteur: &str, maintenant: i64) -> Resultat {
    let nom = texte(v, "nom", NOM_MAX);
    if nom.is_empty() {
        return Err("invalide");
    }
    let couleur = v.get("couleur").and_then(Value::as_str).filter(|c| couleur_valide(c)).unwrap_or(COULEUR_DEFAUT);
    let (id, ancien) = id_de(m, v, Genre::Calendrier)?;
    m.poser(Objet {
        id,
        genre: Genre::Calendrier,
        calendrier: String::new(),
        donnees: json!({ "nom": nom, "couleur": couleur }),
        modifie: horodatage(ancien.as_ref(), maintenant),
        supprime: false,
        auteur: auteur.to_string(),
    });
    Ok(())
}

/// Supprime un calendrier — jamais le dernier : l'agenda en a toujours un où poser.
pub fn supprimer_calendrier(m: &mut Magasin, id: &str, auteur: &str, maintenant: i64) -> Resultat {
    vivant(m, id, Genre::Calendrier)?;
    if m.vivants(Genre::Calendrier).count() <= 1 {
        return Err("dernier");
    }
    // Ses événements, mémos et commentaires partent avec lui : sinon ils resteraient
    // à jamais dans les copies, invisibles.
    let enfants: Vec<String> = m.objets.values().filter(|o| !o.supprime && o.calendrier == id).map(|o| o.id.clone()).collect();
    for enfant in enfants {
        m.supprimer(&enfant, auteur, maintenant);
    }
    m.supprimer(id, auteur, maintenant);
    Ok(())
}

/// Crée ou modifie un événement : le formulaire de la page (`titre`, `debut`, `heure`, `fin`,
/// `heure_fin`, `lieu`, `note`, `repete`, `rappel`) plus `calendrier` et `id?`.
pub fn enregistrer_evenement(m: &mut Magasin, v: &Value, auteur: &str, maintenant: i64) -> Resultat {
    let calendrier = v.get("calendrier").and_then(Value::as_str).unwrap_or("");
    if !calendrier_vivant(m, calendrier) {
        return Err("invalide");
    }
    let evenement = Evenement::depuis_donnees(v).ok_or("invalide")?;
    let (id, ancien) = id_de(m, v, Genre::Evenement)?;
    m.poser(Objet {
        id,
        genre: Genre::Evenement,
        calendrier: calendrier.to_string(),
        donnees: evenement.en_donnees(),
        modifie: horodatage(ancien.as_ref(), maintenant),
        supprime: false,
        auteur: auteur.to_string(),
    });
    Ok(())
}

pub fn supprimer_evenement(m: &mut Magasin, id: &str, auteur: &str, maintenant: i64) -> Resultat {
    vivant(m, id, Genre::Evenement)?;
    m.supprimer(id, auteur, maintenant);
    Ok(())
}

/// Ajoute un commentaire à un événement : `{ evenement, texte }`.
pub fn ajouter_commentaire(m: &mut Magasin, v: &Value, auteur: &str, maintenant: i64) -> Resultat {
    let evenement = v.get("evenement").and_then(Value::as_str).unwrap_or("");
    let calendrier = vivant(m, evenement, Genre::Evenement)?.calendrier.clone();
    let texte = texte(v, "texte", COMMENTAIRE_MAX);
    if texte.is_empty() {
        return Err("invalide");
    }
    m.poser(Objet {
        id: nouvel_id(),
        genre: Genre::Commentaire,
        calendrier,
        donnees: json!({ "evenement": evenement, "texte": texte }),
        modifie: maintenant,
        supprime: false,
        auteur: auteur.to_string(),
    });
    Ok(())
}

/// Seul l'AUTEUR d'un commentaire le retire.
pub fn supprimer_commentaire(m: &mut Magasin, id: &str, auteur: &str, maintenant: i64) -> Resultat {
    if vivant(m, id, Genre::Commentaire)?.auteur != auteur {
        return Err("refuse");
    }
    m.supprimer(id, auteur, maintenant);
    Ok(())
}

/// Crée ou modifie un mémo : `{ id?, calendrier, texte }`. La case « fait » est conservée.
pub fn enregistrer_memo(m: &mut Magasin, v: &Value, auteur: &str, maintenant: i64) -> Resultat {
    let calendrier = v.get("calendrier").and_then(Value::as_str).unwrap_or("");
    if !calendrier_vivant(m, calendrier) {
        return Err("invalide");
    }
    let texte = texte(v, "texte", MEMO_MAX);
    if texte.is_empty() {
        return Err("invalide");
    }
    let (id, ancien) = id_de(m, v, Genre::Memo)?;
    let fait = ancien.as_ref().and_then(|o| o.donnees.get("fait")).and_then(Value::as_bool).unwrap_or(false);
    m.poser(Objet {
        id,
        genre: Genre::Memo,
        calendrier: calendrier.to_string(),
        donnees: json!({ "texte": texte, "fait": fait }),
        modifie: horodatage(ancien.as_ref(), maintenant),
        supprime: false,
        auteur: auteur.to_string(),
    });
    Ok(())
}

/// Coche ou décoche un mémo.
pub fn basculer_memo(m: &mut Magasin, id: &str, auteur: &str, maintenant: i64) -> Resultat {
    let ancien = vivant(m, id, Genre::Memo)?.clone();
    let fait = ancien.donnees.get("fait").and_then(Value::as_bool).unwrap_or(false);
    let mut donnees = ancien.donnees.clone();
    donnees["fait"] = json!(!fait);
    m.poser(Objet { donnees, modifie: horodatage(Some(&ancien), maintenant), auteur: auteur.to_string(), ..ancien });
    Ok(())
}

pub fn supprimer_memo(m: &mut Magasin, id: &str, auteur: &str, maintenant: i64) -> Resultat {
    vivant(m, id, Genre::Memo)?;
    m.supprimer(id, auteur, maintenant);
    Ok(())
}

/// Les événements importés d'un `.ics`, posés dans ce calendrier. Rend leur nombre.
pub fn importer_evenements(m: &mut Magasin, calendrier: &str, evenements: &[Evenement], auteur: &str, maintenant: i64) -> Result<usize, &'static str> {
    if !calendrier_vivant(m, calendrier) {
        return Err("invalide");
    }
    for e in evenements {
        m.poser(Objet {
            id: nouvel_id(),
            genre: Genre::Evenement,
            calendrier: calendrier.to_string(),
            donnees: e.en_donnees(),
            modifie: maintenant,
            supprime: false,
            auteur: auteur.to_string(),
        });
    }
    Ok(evenements.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agenda() -> (Magasin, String) {
        let mut m = Magasin::default();
        enregistrer_calendrier(&mut m, &json!({ "nom": "Famille", "couleur": "#ff8800" }), "anna", 100).unwrap();
        let id = m.vivants(Genre::Calendrier).next().unwrap().id.clone();
        (m, id)
    }

    fn formulaire(cal: &str) -> Value {
        json!({ "calendrier": cal, "titre": "Dîner", "debut": "2026-12-05", "heure": "19:00", "lieu": "", "note": "" })
    }

    #[test]
    fn une_couleur_hors_format_est_remplacee_par_celle_par_defaut() {
        let mut m = Magasin::default();
        enregistrer_calendrier(&mut m, &json!({ "nom": "x", "couleur": "red; background:url(x)" }), "a", 1).unwrap();
        assert_eq!(m.vivants(Genre::Calendrier).next().unwrap().donnees["couleur"], COULEUR_DEFAUT);
        assert!(couleur_valide("#0a1b2c") && !couleur_valide("#0A1B2C") && !couleur_valide("#abc"));
    }

    #[test]
    fn un_calendrier_sans_nom_est_refuse() {
        let mut m = Magasin::default();
        assert_eq!(enregistrer_calendrier(&mut m, &json!({ "nom": "   " }), "a", 1), Err("invalide"));
        assert!(m.objets.is_empty());
    }

    #[test]
    fn modifier_un_calendrier_garde_son_identifiant_et_avance_l_horodatage() {
        let (mut m, id) = agenda();
        // L'horloge a reculé : la modification doit tout de même l'emporter.
        enregistrer_calendrier(&mut m, &json!({ "id": id, "nom": "Maison", "couleur": "#112233" }), "ben", 50).unwrap();
        assert_eq!(m.vivants(Genre::Calendrier).count(), 1);
        assert_eq!(m.objets[&id].donnees["nom"], "Maison");
        assert!(m.objets[&id].modifie > 100);
    }

    #[test]
    fn un_id_inconnu_ou_d_un_autre_genre_n_est_pas_une_modification() {
        let (mut m, cal) = agenda();
        assert_eq!(enregistrer_calendrier(&mut m, &json!({ "id": "0".repeat(32), "nom": "x" }), "a", 1), Err("inconnu"));
        assert_eq!(enregistrer_calendrier(&mut m, &json!({ "id": "pas un id", "nom": "x" }), "a", 1), Err("invalide"));
        // Un événement n'est pas un calendrier.
        enregistrer_evenement(&mut m, &formulaire(&cal), "a", 200).unwrap();
        let evenement = m.vivants(Genre::Evenement).next().unwrap().id.clone();
        assert_eq!(enregistrer_calendrier(&mut m, &json!({ "id": evenement, "nom": "x" }), "a", 1), Err("inconnu"));
    }

    #[test]
    fn le_dernier_calendrier_ne_se_supprime_pas() {
        let (mut m, id) = agenda();
        assert_eq!(supprimer_calendrier(&mut m, &id, "a", 500), Err("dernier"));
        assert!(!m.objets[&id].supprime);
    }

    #[test]
    fn supprimer_un_calendrier_emporte_son_contenu() {
        let (mut m, premier) = agenda();
        enregistrer_calendrier(&mut m, &json!({ "nom": "Travail" }), "a", 120).unwrap();
        let second = m.vivants(Genre::Calendrier).find(|c| c.id != premier).unwrap().id.clone();
        enregistrer_evenement(&mut m, &formulaire(&second), "a", 200).unwrap();
        let evenement = m.vivants(Genre::Evenement).next().unwrap().id.clone();
        ajouter_commentaire(&mut m, &json!({ "evenement": evenement, "texte": "ok" }), "a", 210).unwrap();
        enregistrer_memo(&mut m, &json!({ "calendrier": second, "texte": "pain" }), "a", 220).unwrap();

        supprimer_calendrier(&mut m, &second, "a", 300).unwrap();

        assert_eq!(m.vivants(Genre::Evenement).count() + m.vivants(Genre::Commentaire).count() + m.vivants(Genre::Memo).count(), 0);
        assert_eq!(m.vivants(Genre::Calendrier).count(), 1);
    }

    #[test]
    fn un_evenement_exige_un_calendrier_vivant_et_un_formulaire_valide() {
        let (mut m, cal) = agenda();
        assert_eq!(enregistrer_evenement(&mut m, &formulaire(&"1".repeat(32)), "a", 1), Err("invalide"));
        let mut mauvais = formulaire(&cal);
        mauvais["debut"] = json!("2026-02-30");
        assert_eq!(enregistrer_evenement(&mut m, &mauvais, "a", 1), Err("invalide"));
        assert_eq!(m.vivants(Genre::Evenement).count(), 0);
        enregistrer_evenement(&mut m, &formulaire(&cal), "a", 200).unwrap();
        assert_eq!(m.vivants(Genre::Evenement).count(), 1);
    }

    #[test]
    fn modifier_un_evenement_le_remplace_sans_le_dupliquer() {
        let (mut m, cal) = agenda();
        enregistrer_evenement(&mut m, &formulaire(&cal), "anna", 200).unwrap();
        let id = m.vivants(Genre::Evenement).next().unwrap().id.clone();
        let mut v = formulaire(&cal);
        v["id"] = json!(id);
        v["titre"] = json!("Déjeuner");
        enregistrer_evenement(&mut m, &v, "ben", 300).unwrap();
        assert_eq!(m.vivants(Genre::Evenement).count(), 1);
        assert_eq!(m.objets[&id].donnees["titre"], "Déjeuner");
        assert_eq!(m.objets[&id].auteur, "ben");
    }

    #[test]
    fn un_commentaire_vise_un_evenement_vivant_et_n_est_pas_vide() {
        let (mut m, cal) = agenda();
        assert_eq!(ajouter_commentaire(&mut m, &json!({ "evenement": "2".repeat(32), "texte": "x" }), "a", 1), Err("inconnu"));
        enregistrer_evenement(&mut m, &formulaire(&cal), "a", 200).unwrap();
        let evenement = m.vivants(Genre::Evenement).next().unwrap().id.clone();
        assert_eq!(ajouter_commentaire(&mut m, &json!({ "evenement": evenement, "texte": "  " }), "a", 1), Err("invalide"));
        ajouter_commentaire(&mut m, &json!({ "evenement": evenement, "texte": " J'apporte le vin " }), "anna", 210).unwrap();
        assert_eq!(m.vivants(Genre::Commentaire).next().unwrap().donnees["texte"], "J'apporte le vin");
    }

    #[test]
    fn seul_l_auteur_retire_son_commentaire() {
        let (mut m, cal) = agenda();
        enregistrer_evenement(&mut m, &formulaire(&cal), "a", 200).unwrap();
        let evenement = m.vivants(Genre::Evenement).next().unwrap().id.clone();
        ajouter_commentaire(&mut m, &json!({ "evenement": evenement, "texte": "x" }), "anna", 210).unwrap();
        let id = m.vivants(Genre::Commentaire).next().unwrap().id.clone();
        assert_eq!(supprimer_commentaire(&mut m, &id, "ben", 300), Err("refuse"));
        assert_eq!(m.vivants(Genre::Commentaire).count(), 1);
        supprimer_commentaire(&mut m, &id, "anna", 300).unwrap();
        assert_eq!(m.vivants(Genre::Commentaire).count(), 0);
    }

    #[test]
    fn un_memo_se_coche_et_garde_sa_case_quand_on_le_modifie() {
        let (mut m, cal) = agenda();
        enregistrer_memo(&mut m, &json!({ "calendrier": cal, "texte": "Acheter du pain" }), "anna", 200).unwrap();
        let id = m.vivants(Genre::Memo).next().unwrap().id.clone();
        basculer_memo(&mut m, &id, "ben", 300).unwrap();
        assert_eq!(m.objets[&id].donnees["fait"], true);
        enregistrer_memo(&mut m, &json!({ "id": id, "calendrier": cal, "texte": "Acheter du pain complet" }), "anna", 400).unwrap();
        assert_eq!(m.objets[&id].donnees["fait"], true, "modifier le texte ne décoche pas");
        basculer_memo(&mut m, &id, "ben", 500).unwrap();
        assert_eq!(m.objets[&id].donnees["fait"], false);
        supprimer_memo(&mut m, &id, "ben", 600).unwrap();
        assert_eq!(m.vivants(Genre::Memo).count(), 0);
    }

    #[test]
    fn un_import_pose_les_evenements_dans_le_calendrier_choisi() {
        let (mut m, cal) = agenda();
        let e = Evenement::depuis_donnees(&formulaire(&cal)).unwrap();
        assert_eq!(importer_evenements(&mut m, &cal, &[e.clone(), e.clone()], "anna", 200), Ok(2));
        assert_eq!(m.vivants(Genre::Evenement).count(), 2);
        assert_eq!(importer_evenements(&mut m, &"3".repeat(32), &[e], "anna", 200), Err("invalide"));
    }

    #[test]
    fn un_texte_trop_long_est_borne() {
        let (mut m, cal) = agenda();
        enregistrer_memo(&mut m, &json!({ "calendrier": cal, "texte": "é".repeat(5000) }), "a", 200).unwrap();
        let t = m.vivants(Genre::Memo).next().unwrap().donnees["texte"].as_str().unwrap().chars().count();
        assert_eq!(t, MEMO_MAX);
    }
}
