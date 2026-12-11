import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import serveur_agenda as s


def i(n):
    return "%032x" % n


def obj(n, modifie, auteur, texte, supprime=False):
    return {"id": i(n), "genre": "memo", "calendrier": "", "donnees": {"texte": texte},
            "modifie": modifie, "supprime": supprime, "auteur": auteur}


class T(unittest.TestCase):
    def test_vecteurs_partages_avec_rust_et_le_client_web(self):
        import json
        with open(os.path.join(os.path.dirname(__file__), "cas_de_fusion.json"), encoding="utf-8") as f:
            cas = json.load(f)
        for c in cas["empreintes"]:
            self.assertEqual(s.canonique(c["donnees"]), c["canonique"])
            self.assertEqual("%016x" % s.fnv1a(c["canonique"].encode("utf-8")), c["empreinte"])

    def base(self):
        return s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))

    def test_fnv_valeurs_de_reference_identiques_a_rust(self):
        self.assertEqual("%016x" % s.fnv1a(b""), "cbf29ce484222325")
        self.assertEqual("%016x" % s.fnv1a(b"a"), "af63dc4c8601ec8c")

    def test_canonique_comme_serde_json(self):
        self.assertEqual(s.canonique({"b": 1, "a": "œufs é"}), '{"a":"œufs é","b":1}')

    def test_empreinte_d_un_contenu_accentue_identique_a_rust(self):
        d = {"texte": "œufs é \"x\"\n\t\u0001 日本", "n": 3, "b": [1, {"z": None, "a": True}]}
        self.assertEqual("%016x" % s.fnv1a(s.canonique(d).encode("utf-8")), "62dfc4c40f2b927d")

    def test_objet_neuf_puis_resume(self):
        b = self.base()
        r = s.traiter(b, {"objets": [obj(1, 10, "anne", "pain")],
                          "resume": {i(1): s.empreinte_de(obj(1, 10, "anne", "pain")), i(2): [5, "x", False, "00"]}})
        self.assertEqual(r["voulus"], [i(2)])
        self.assertEqual(r["objets"], [])

    def test_hote_plus_recent_est_envoye(self):
        b = self.base()
        s.traiter(b, {"objets": [obj(1, 30, "bob", "neuf")]})
        r = s.traiter(b, {"objets": [], "resume": {i(1): s.empreinte_de(obj(1, 10, "anne", "vieux"))}})
        self.assertEqual([o["donnees"]["texte"] for o in r["objets"]], ["neuf"])
        self.assertEqual(r["voulus"], [])

    def test_contenu_seul_different_envoie_et_demande(self):
        b = self.base()
        s.traiter(b, {"objets": [obj(1, 10, "anne", "pain")]})
        r = s.traiter(b, {"objets": [], "resume": {i(1): s.empreinte_de(obj(1, 10, "anne", "beurre"))}})
        self.assertEqual(len(r["objets"]), 1)
        self.assertEqual(r["voulus"], [i(1)])

    def test_le_plus_grand_contenu_gagne_a_modifie_egal(self):
        b = self.base()
        s.traiter(b, {"objets": [obj(1, 10, "anne", "pain")]})
        s.traiter(b, {"objets": [obj(1, 10, "anne", "beurre")]})
        self.assertEqual(b.tous()[i(1)]["donnees"]["texte"], max("pain", "beurre"))

    def test_requete_mauvaise_ne_modifie_rien(self):
        b = self.base()
        for mauvaise in ({"objets": [obj(1, 10, "a", "x"), {"id": "zz"}]}, {"objets": "oui"}, {"resume": {}},
                         {"objets": [], "resume": {"xx": [1, "a", False, "00"]}}, {"objets": [], "resume": 7}, []):
            with self.assertRaises(ValueError):
                s.traiter(b, mauvaise)
        self.assertEqual(b.tous(), {})

    def test_sans_resume_rien_a_renvoyer(self):
        b = self.base()
        s.traiter(b, {"objets": [obj(1, 10, "anne", "pain")]})
        self.assertEqual(s.traiter(b, {"objets": []}), {"objets": [], "voulus": []})


def note(n, modifie, texte, supprime=False):
    return {"id": i(n), "genre": "note", "calendrier": "", "donnees": {"texte": texte},
            "modifie": modifie, "supprime": supprime, "auteur": ""}


class Notes(unittest.TestCase):
    """Notes privées : chaque propriétaire n'a accès qu'à ses notes (cloisonnement côté serveur)."""

    def base(self):
        return s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))

    def test_une_note_de_anne_est_invisible_pour_bob(self):
        b = self.base()
        s.traiter(b, {"objets": [note(1, 10, "secret d'anne")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        r = s.traiter(b, {"objets": [], "resume": {}}, proprietaire="bob", genres=s.GENRES_NOTES)
        self.assertEqual(r, {"objets": [], "voulus": []})
        self.assertEqual(b.tous(proprietaire="bob"), {})

    def test_bob_qui_connait_l_id_ne_lit_rien_et_n_ecrase_rien(self):
        b = self.base()
        s.traiter(b, {"objets": [note(1, 10, "secret d'anne")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        r = s.traiter(b, {"objets": [note(1, 99, "faux")], "resume": {i(1): [0, "", False, "00"]}},
                      proprietaire="bob", genres=s.GENRES_NOTES)
        self.assertNotIn("secret", json_texte(r))
        self.assertEqual(b.tous(proprietaire="anne")[i(1)]["donnees"]["texte"], "secret d'anne")
        self.assertEqual(b.tous(proprietaire="bob")[i(1)]["donnees"]["texte"], "faux")

    def test_les_notes_ne_polluent_pas_l_agenda_partage(self):
        b = self.base()
        s.traiter(b, {"objets": [note(1, 10, "privée")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        self.assertEqual(b.tous(), {})
        r = s.traiter(b, {"objets": [], "resume": {}})
        self.assertEqual(r["objets"], [])

    def test_l_agenda_refuse_le_genre_note_et_les_notes_refusent_les_autres_genres(self):
        b = self.base()
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [note(1, 10, "x")]})
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [obj(1, 10, "a", "x")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        self.assertEqual(b.tous(), {})
        self.assertEqual(b.tous(proprietaire="anne"), {})

    def test_chaque_portee_a_sa_propre_limite_de_taille(self):
        b = self.base()
        with self.assertRaises(ValueError):  # agenda : 4 * TEXTE_MAX
            s.traiter(b, {"objets": [obj(1, 10, "a", "x" * (4 * s.TEXTE_MAX + 1))]})
        s.traiter(b, {"objets": [note(1, 10, "x" * (s.NOTE_MAX - 100))]}, proprietaire="anne", genres=s.GENRES_NOTES)
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [note(2, 10, "x" * (s.NOTE_MAX + 1))]}, proprietaire="anne", genres=s.GENRES_NOTES)

    def test_la_suppression_est_une_pierre_tombale_qui_se_propage(self):
        b = self.base()
        s.traiter(b, {"objets": [note(1, 10, "a")]}, proprietaire="anne", genres=s.GENRES_NOTES, maintenant_ms=100)
        s.traiter(b, {"objets": [note(1, 20, "a", supprime=True)]}, proprietaire="anne", genres=s.GENRES_NOTES, maintenant_ms=100)
        r = s.traiter(b, {"objets": [], "resume": {i(1): s.empreinte_de(note(1, 10, "a"))}},
                      proprietaire="anne", genres=s.GENRES_NOTES, maintenant_ms=100)
        self.assertTrue(r["objets"][0]["supprime"])

    def test_le_quota_par_utilisateur_est_borne_et_ne_modifie_rien(self):
        b = self.base()
        avant = s.NOTES_MAX
        s.NOTES_MAX = 2
        self.addCleanup(setattr, s, "NOTES_MAX", avant)
        s.traiter(b, {"objets": [note(1, 10, "a"), note(2, 10, "b")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [note(3, 10, "c")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        self.assertEqual(len(b.tous(proprietaire="anne")), 2)
        s.traiter(b, {"objets": [note(1, 11, "a2")]}, proprietaire="anne", genres=s.GENRES_NOTES)  # mise à jour : permis
        s.traiter(b, {"objets": [note(3, 10, "c")]}, proprietaire="bob", genres=s.GENRES_NOTES)  # un autre compte

    def test_ajouter_un_utilisateur_ne_garde_que_l_empreinte_du_jeton(self):
        b = self.base()
        jeton = b.ajouter_utilisateur("anne")
        self.assertGreaterEqual(len(jeton), 40)
        self.assertEqual(b.proprietaire_du_jeton(jeton), "anne")
        brut = repr(list(b.cx.iterdump()))
        self.assertNotIn(jeton, brut)

    def test_jetons_inconnus_vides_ou_tronques_ne_donnent_personne(self):
        b = self.base()
        jeton = b.ajouter_utilisateur("anne")
        for faux in ("", "x", jeton[:-1], jeton + "a", jeton.upper(), None):
            self.assertIsNone(b.proprietaire_du_jeton(faux))

    def test_nom_d_utilisateur_valide_et_unique(self):
        b = self.base()
        b.ajouter_utilisateur("anne")
        for mauvais in ("anne", "", " ", "a/b", "../x", "x" * 40, "a b", "é"):
            with self.assertRaises(ValueError):
                b.ajouter_utilisateur(mauvais)

    def test_revoquer_coupe_l_acces_mais_garde_les_notes_puis_purger_les_efface(self):
        b = self.base()
        jeton = b.ajouter_utilisateur("anne")
        s.traiter(b, {"objets": [note(1, 10, "a")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        self.assertTrue(b.revoquer_utilisateur("anne"))
        self.assertIsNone(b.proprietaire_du_jeton(jeton))
        self.assertEqual(len(b.tous(proprietaire="anne")), 1)
        self.assertFalse(b.revoquer_utilisateur("anne"))
        self.assertEqual(b.purger_notes("anne"), 1)
        self.assertEqual(b.tous(proprietaire="anne"), {})

    def test_renouveler_invalide_l_ancien_jeton_et_garde_les_notes(self):
        b = self.base()
        ancien = b.ajouter_utilisateur("anne")
        s.traiter(b, {"objets": [note(1, 10, "a")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        neuf = b.renouveler_utilisateur("anne")
        self.assertNotEqual(ancien, neuf)
        self.assertIsNone(b.proprietaire_du_jeton(ancien))
        self.assertEqual(b.proprietaire_du_jeton(neuf), "anne")
        self.assertEqual(len(b.tous(proprietaire="anne")), 1)
        with self.assertRaises(ValueError):
            b.renouveler_utilisateur("inconnu")


class PurgeDesTombes(unittest.TestCase):
    """Les pierres tombales de plus de `TOMBE_JOURS` jours disparaissent (sinon elles remplissent le quota pour toujours)."""

    JOUR_MS = 24 * 3600 * 1000
    MAINTENANT = 1_800_000_000_000

    def base(self):
        return s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))

    def echanger(self, b, objets, proprietaire="anne", resume=None):
        requete = {"objets": objets}
        if resume is not None:
            requete["resume"] = resume
        return s.traiter(b, requete, proprietaire=proprietaire, genres=s.GENRES_NOTES, maintenant_ms=self.MAINTENANT)

    def age(self, jours):
        return self.MAINTENANT - jours * self.JOUR_MS

    def test_une_vieille_tombe_est_purgee_une_recente_et_une_note_vivante_restent(self):
        b = self.base()
        b.ecrire([note(1, self.age(s.TOMBE_JOURS + 1), "x", supprime=True), note(2, self.age(s.TOMBE_JOURS - 1), "x", supprime=True),
                  note(3, self.age(400), "vieille mais vivante")], "anne")
        self.echanger(b, [])
        self.assertEqual(sorted(b.tous("anne")), [i(2), i(3)])

    def test_une_tombe_purgee_n_est_pas_renvoyee_au_client_qui_l_a_deja_purgee(self):
        b = self.base()
        b.ecrire([note(1, self.age(s.TOMBE_JOURS + 5), "x", supprime=True)], "anne")
        r = self.echanger(b, [], resume={})
        self.assertEqual(r, {"objets": [], "voulus": []})

    def test_une_tombe_poussee_deja_trop_vieille_n_est_pas_gardee(self):
        b = self.base()
        self.echanger(b, [note(1, self.age(s.TOMBE_JOURS + 5), "x", supprime=True)])
        self.assertEqual(b.tous("anne"), {})

    def test_la_purge_libere_la_place_du_quota(self):
        b = self.base()
        avant = s.NOTES_MAX
        s.NOTES_MAX = 3
        self.addCleanup(setattr, s, "NOTES_MAX", avant)
        b.ecrire([note(n, self.age(s.TOMBE_JOURS + n), "x", supprime=True) for n in (1, 2, 3)], "anne")
        self.echanger(b, [note(9, self.age(1), "neuve")])  # sans purge : quota dépassé
        self.assertEqual(list(b.tous("anne")), [i(9)])

    def test_une_requete_refusee_pour_quota_ne_purge_rien(self):
        b = self.base()
        avant = s.NOTES_MAX
        s.NOTES_MAX = 2
        self.addCleanup(setattr, s, "NOTES_MAX", avant)
        b.ecrire([note(1, self.age(s.TOMBE_JOURS + 1), "x", supprime=True), note(2, self.age(1), "a"), note(3, self.age(1), "b")], "anne")
        with self.assertRaises(ValueError):
            self.echanger(b, [note(4, self.age(1), "c"), note(5, self.age(1), "d")])
        self.assertEqual(len(b.tous("anne")), 3)

    def test_un_compte_ne_purge_que_ses_propres_tombes_et_l_agenda_jamais(self):
        b = self.base()
        b.ecrire([note(1, self.age(400), "x", supprime=True)], "bob")
        agenda = obj(7, self.age(400), "a", "x", supprime=True)
        b.ecrire([agenda])
        self.echanger(b, [], proprietaire="anne")
        s.traiter(b, {"objets": []}, maintenant_ms=self.MAINTENANT)
        self.assertEqual(list(b.tous("bob")), [i(1)])
        self.assertEqual(list(b.tous()), [i(7)])

    def test_le_client_garde_ses_tombes_plus_longtemps_que_le_serveur(self):
        # Valeur recopiée de `notes_echange::TOMBE_JOURS_CLIENT` : si le client purgeait AVANT le serveur, il se ferait
        # renvoyer la tombe à chaque échange. Le test Rust garde la même relation.
        self.assertEqual((s.TOMBE_JOURS, 100), (90, 100))


class OctetsEtTombes(unittest.TestCase):
    """La taille d'une note se mesure en OCTETS (UTF-8) : 24 576 caractères de 4 octets pesaient 96 Ko, et le serveur relit
    toutes les notes du compte sous un verrou global à chaque requête."""

    def base(self):
        return s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))

    def pousser(self, b, objets, proprietaire="anne"):
        return s.traiter(b, {"objets": objets}, proprietaire=proprietaire, genres=s.GENRES_NOTES, maintenant_ms=1000)

    def test_la_limite_est_celle_du_fichier_partage(self):
        import json
        cas = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "cas_de_notes.json"), encoding="utf-8"))
        self.assertEqual((s.NOTE_MAX, s.NOTES_MAX), (cas["limites"]["note_octets_max"], cas["limites"]["notes_max"]))
        self.assertEqual(s.IMAGE_MAX, cas["limites"]["image_octets_max"])

    def test_la_taille_se_mesure_en_octets_pas_en_caracteres(self):
        b = self.base()
        self.pousser(b, [note(1, 10, "€" * 10000)])  # 30 000 octets : passe
        with self.assertRaises(ValueError):  # 11 000 caractères seulement, mais 33 000 octets
            self.pousser(b, [note(2, 10, "€" * 11000)])

    def test_une_note_de_8000_caracteres_tous_en_emoji_passe(self):
        self.pousser(self.base(), [note(1, 10, "🥖" * 8000)])  # 32 000 octets : le pire cas d'une note légitime

    def test_la_pierre_tombale_sans_texte_est_acceptee(self):
        b = self.base()
        self.pousser(b, [note(1, 10, "secret")])
        vide = {"id": i(1), "genre": "note", "calendrier": "", "donnees": {}, "modifie": 20, "supprime": True, "auteur": ""}
        self.pousser(b, [vide])
        self.assertEqual(b.tous("anne")[i(1)]["donnees"], {})

    def test_le_total_par_compte_est_borne_mais_un_remplacement_plus_petit_passe(self):
        b = self.base()
        avant = s.NOTES_OCTETS_MAX
        s.NOTES_OCTETS_MAX = 5000
        self.addCleanup(setattr, s, "NOTES_OCTETS_MAX", avant)
        self.pousser(b, [note(1, 10, "x" * 2000), note(2, 10, "y" * 2000)])
        with self.assertRaises(ValueError) as e:  # 3 × 2000 > 5000
            self.pousser(b, [note(3, 10, "z" * 2000)])
        self.assertEqual(str(e.exception), "quota")
        self.assertEqual(sorted(b.tous("anne")), [i(1), i(2)])
        # Au plafond, SUPPRIMER (une tombe vide, plus petite) reste possible : sinon le compte serait coincé.
        self.pousser(b, [{"id": i(1), "genre": "note", "calendrier": "", "donnees": {}, "modifie": 20, "supprime": True, "auteur": ""}])
        self.pousser(b, [note(3, 10, "z" * 2000)])
        self.assertEqual(sorted(b.tous("anne")), [i(1), i(2), i(3)])
        # Déjà AU-DESSUS du plafond (il a été abaissé) : un envoi qui ne fait pas croître le total passe, sinon le compte
        # serait coincé pour toujours ; un envoi qui le fait croître reste refusé.
        s.NOTES_OCTETS_MAX = 1000
        self.pousser(b, [{"id": i(2), "genre": "note", "calendrier": "", "donnees": {}, "modifie": 30, "supprime": True, "auteur": ""}])
        with self.assertRaises(ValueError):
            self.pousser(b, [note(4, 10, "w" * 50)])

    def test_une_imbrication_profonde_est_refusee_meme_si_elle_est_petite(self):
        # serde_json (les PC) refuse tout JSON de plus de 128 niveaux : un tel objet, accepté ici, bloquerait la synchro
        # de TOUS les PC du compte (même défaut que `Infinity`). La seule TAILLE ne le voit pas : 200 niveaux = 1 Ko.
        profond = {"content": "x"}
        for _ in range(200):
            profond = {"a": profond}
        self.assertLess(s.taille_octets(profond), s.NOTE_MAX)
        self.assertIsNone(s.objet_valide(dict(note(1, 10, "x"), donnees=profond), s.GENRES_NOTES, s.NOTE_MAX))
        self.assertIsNone(s.objet_valide(dict(obj(1, 10, "a", "x"), donnees=profond), s.GENRES, 16000))
        ordinaire = {"content": "x", "alarme": {"date": [2026, 12, 25], "heure": [8, 30], "jours": 0}}
        self.assertIsNotNone(s.objet_valide(dict(note(1, 10, "x"), donnees=ordinaire), s.GENRES_NOTES, s.NOTE_MAX))

    def test_la_limite_agenda_se_mesure_aussi_en_octets_comme_rust_et_le_client_web(self):
        b = self.base()
        # 3 000 « é » = 6 000 octets : sous 16 000 ; 9 000 « é » = 18 000 octets mais 9 000 caractères seulement.
        s.traiter(b, {"objets": [obj(1, 10, "a", "é" * 3000)]})
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [obj(2, 10, "a", "é" * 9000)]})


class Invitation(unittest.TestCase):
    """Le code `NDNT1.…` : le même format que `notes_sync.rs` (base64 URL sans remplissage d'un JSON)."""

    def decoder(self, code):
        import base64
        import json
        self.assertTrue(code.startswith("NDNT1."))
        brut = code[len("NDNT1."):]
        return json.loads(base64.urlsafe_b64decode(brut + "=" * (-len(brut) % 4)).decode("utf-8"))

    def test_le_code_contient_le_jeton_et_la_cible_sans_remplissage(self):
        code = s.code_d_invitation("j" * 43, "serveur-agenda.ts.net:8765")
        self.assertNotIn("=", code)
        self.assertEqual(self.decoder(code), {"jeton": "j" * 43, "cible": "serveur-agenda.ts.net:8765"})

    def test_le_code_de_reference_est_celui_que_lit_neuradesk(self):
        # Le MÊME texte figure dans `notes_sync.rs` (test `le_code_du_serveur_python_est_lu_par_neuradesk`).
        code = s.code_d_invitation("j" * 43, "serveur-agenda.ts.net:8765")
        self.assertEqual(code, "NDNT1.eyJqZXRvbiI6ImpqampqampqampqampqampqampqampqampqampqampqampqampqampqamoiLCJjaWJsZSI6InNlcnZldXItYWdlbmRhLnRzLm5ldDo4NzY1In0")

    def test_une_cible_mal_formee_est_refusee_avant_de_fabriquer_un_code(self):
        for mauvaise in ("", "http://x:8765", "x", "x y:8765", "x:80", "x/y:8765", "x:99999"):
            with self.assertRaises(ValueError, msg=mauvaise):
                s.code_d_invitation("j" * 43, mauvaise)

    def test_le_lien_pour_le_telephone_garde_le_code_apres_le_diese(self):
        lien = s.lien_d_invitation("j" * 43, "serveur-agenda.ts.net")
        debut, _, code = lien.partition("#")
        self.assertEqual(debut, "https://serveur-agenda.ts.net/")
        self.assertEqual(self.decoder(code)["jeton"], "j" * 43)
        for mauvais in ("", "x y", "http://x", "x/y", "x:8765"):
            with self.assertRaises(ValueError, msg=mauvais):
                s.lien_d_invitation("j" * 43, mauvais)


class Administration(unittest.TestCase):
    def lancer(self, chemin, *args):
        import contextlib
        import io
        sortie, erreur = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(sortie), contextlib.redirect_stderr(erreur):
            try:
                s.administrer(["--base", chemin, *args])
            except SystemExit as e:
                return e.code, sortie.getvalue()
        return 0, sortie.getvalue()

    def test_un_hote_invalide_ne_cree_pas_de_compte_dont_le_jeton_serait_perdu(self):
        chemin = os.path.join(tempfile.mkdtemp(), "a.sqlite3")
        for mauvais in ("http://x", "x y", "x:80"):
            code, _ = self.lancer(chemin, "--hote", mauvais, "ajouter", "anne")
            self.assertNotEqual(code, 0, mauvais)
        self.assertEqual(s.Base(chemin).lister_utilisateurs(), [])

    def test_ajouter_avec_un_hote_affiche_le_code_et_le_lien(self):
        chemin = os.path.join(tempfile.mkdtemp(), "a.sqlite3")
        code, sortie = self.lancer(chemin, "--hote", "serveur-agenda.ts.net", "ajouter", "anne")
        self.assertEqual(code, 0)
        self.assertIn("NDNT1.", sortie)
        self.assertIn("https://serveur-agenda.ts.net/#NDNT1.", sortie)
        self.assertEqual([n for n, _, _ in s.Base(chemin).lister_utilisateurs()], ["anne"])


class NotesDurcies(unittest.TestCase):
    """Corrections de la revue de sécurité."""

    def test_un_nombre_trop_grand_n_entre_pas_comme_infini(self):
        # `1e400` est lu comme un flottant infini, que Python réécrit « Infinity » : du JSON invalide pour tout le monde.
        for texte in (b'{"x": 1e400}', b'{"x": -1e999}', b'[1e309]'):
            with self.assertRaises(ValueError):
                s.lire_json(texte)
        self.assertEqual(s.lire_json(b'{"x": 1.5e3, "y": 12}'), {"x": 1500.0, "y": 12})

    def test_un_objet_infini_est_refuse_et_la_reponse_reste_du_json_valide(self):
        import json
        b = self.base()
        o = {"id": "1" * 32, "genre": "note", "calendrier": "", "donnees": {"content": "x", "n": float("inf")},
             "modifie": 5, "supprime": False, "auteur": ""}
        self.assertIsNone(s.objet_valide(o, s.GENRES_NOTES, s.NOTE_MAX))
        with self.assertRaises(ValueError):
            s.canonique({"n": float("inf")})
        with self.assertRaises(ValueError):  # un objet invalide fait refuser TOUTE la requête (400), rien n'est écrit
            s.traiter(b, {"objets": [o], "resume": {}}, proprietaire="anne", genres=s.GENRES_NOTES, maintenant_ms=5)
        self.assertEqual(b.tous("anne"), {})
        json.loads(json.dumps(s.traiter(b, {"objets": [], "resume": {}}, proprietaire="anne", genres=s.GENRES_NOTES), allow_nan=False))

    def test_la_base_d_une_ancienne_installation_est_aussi_protegee(self):
        if os.name == "nt":
            self.skipTest("droits POSIX")
        chemin = os.path.join(tempfile.mkdtemp(), "ancienne.sqlite3")
        os.close(os.open(chemin, os.O_CREAT | os.O_WRONLY, 0o644))
        s.Base(chemin)
        self.assertEqual(os.stat(chemin).st_mode & 0o777, 0o600)

    def base(self):
        return s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))

    def test_un_nom_recycle_n_herite_pas_des_notes_de_l_ancien_compte(self):
        b = self.base()
        b.ajouter_utilisateur("anne")
        s.traiter(b, {"objets": [note(1, 10, "secret")]}, proprietaire="anne", genres=s.GENRES_NOTES)
        b.revoquer_utilisateur("anne")
        with self.assertRaises(ValueError):
            b.ajouter_utilisateur("anne")  # il reste des notes : purger d'abord
        b.purger_notes("anne")
        neuf = b.ajouter_utilisateur("anne")
        r = s.traiter(b, {"objets": [], "resume": {}}, proprietaire=b.proprietaire_du_jeton(neuf), genres=s.GENRES_NOTES)
        self.assertEqual(r["objets"], [])

    def test_un_saut_de_ligne_final_n_est_pas_un_identifiant_ni_un_nom(self):
        b = self.base()
        with self.assertRaises(ValueError):
            b.ajouter_utilisateur("anne\n")
        faux = dict(note(1, 10, "x"), id=i(1) + "\n")
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [faux]}, proprietaire="anne", genres=s.GENRES_NOTES)
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [], "resume": {i(1) + "\n": [1, "a", False, "00"]}})

    def test_json_trop_imbrique_ou_hors_norme_est_refuse_sans_planter(self):
        b = self.base()
        profond = {"texte": "x"}
        for _ in range(5000):
            profond = {"a": profond}
        with self.assertRaises(ValueError):
            s.traiter(b, {"objets": [dict(note(1, 10, "x"), donnees=profond)]}, proprietaire="a", genres=s.GENRES_NOTES)
        for modifie in (2 ** 63, 2 ** 80):
            with self.assertRaises(ValueError):
                s.traiter(b, {"objets": [note(1, modifie, "x")]}, proprietaire="a", genres=s.GENRES_NOTES)
        with self.assertRaises(ValueError):
            s.lire_json(b'{"objets": [], "x": NaN}')
        with self.assertRaises(ValueError):
            s.lire_json(("[" * 5000).encode())

    def test_le_fichier_de_la_base_n_est_lisible_que_par_son_proprietaire(self):
        if os.name == "nt":
            self.skipTest("modes POSIX")
        chemin = os.path.join(tempfile.mkdtemp(), "a.sqlite3")
        s.Base(chemin)
        self.assertEqual(os.stat(chemin).st_mode & 0o077, 0)

    def test_les_plafonds_gardent_la_pire_reponse_raisonnable(self):
        # Le pire cas d'un compte (relu sous le verrou global à chaque requête) est borné par le TOTAL en octets.
        self.assertLessEqual(s.NOTES_OCTETS_MAX, 32 * 1024 * 1024)


def json_texte(valeur):
    import json
    return json.dumps(valeur, ensure_ascii=False)


class NotesHttp(unittest.TestCase):
    """Bout en bout : qui a le droit d'appeler quoi."""

    def setUp(self):
        import http.client
        import threading
        self.http = http.client
        self.base = s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))
        self.groupe = "g" * 20
        self.anne = self.base.ajouter_utilisateur("anne")
        self.bob = self.base.ajouter_utilisateur("bob")
        self.serveur = s.ThreadingHTTPServer(("127.0.0.1", 0), s.fabriquer_le_gestionnaire(self.base, self.groupe, None))
        threading.Thread(target=self.serveur.serve_forever, daemon=True).start()
        self.addCleanup(self.serveur.server_close)
        self.addCleanup(self.serveur.shutdown)

    def post(self, chemin, jeton, corps):
        import json
        octets = json.dumps(corps).encode("utf-8")
        entetes = {"Content-Length": str(len(octets))}
        if jeton is not None:
            entetes["Authorization"] = "Bearer " + jeton
        cx = self.http.HTTPConnection("127.0.0.1", self.serveur.server_address[1], timeout=5)
        cx.request("POST", chemin, body=octets, headers=entetes)
        r = cx.getresponse()
        return r.status, json.loads(r.read().decode("utf-8"))

    def test_le_jeton_de_groupe_n_ouvre_pas_les_notes(self):
        self.assertEqual(self.post("/v1/notes/echanger", self.groupe, {"objets": []})[0], 401)

    def test_un_jeton_personnel_n_ouvre_pas_l_agenda_partage(self):
        self.assertEqual(self.post("/v1/echanger", self.anne, {"objets": []})[0], 401)

    def test_sans_jeton_ou_avec_un_faux_jeton_c_est_401(self):
        for jeton in (None, "", "faux", self.anne[:-1]):
            self.assertEqual(self.post("/v1/notes/echanger", jeton, {"objets": []})[0], 401, jeton)

    def test_chacun_ne_voit_que_ses_notes(self):
        self.assertEqual(self.post("/v1/notes/echanger", self.anne, {"objets": [note(1, 10, "secret d'anne")]})[0], 200)
        code, rep = self.post("/v1/notes/echanger", self.bob, {"objets": [], "resume": {}})
        self.assertEqual((code, rep), (200, {"objets": [], "voulus": []}))
        code, rep = self.post("/v1/notes/echanger", self.anne, {"objets": [], "resume": {}})
        self.assertEqual([o["donnees"]["texte"] for o in rep["objets"]], ["secret d'anne"])

    def test_un_champ_proprietaire_envoye_par_le_client_est_ignore(self):
        self.post("/v1/notes/echanger", self.anne, {"objets": [note(1, 10, "a")]})
        corps = {"objets": [], "resume": {}, "proprietaire": "anne", "utilisateur": "anne"}
        self.assertEqual(self.post("/v1/notes/echanger", self.bob, corps)[1], {"objets": [], "voulus": []})
        objet = dict(note(2, 10, "b"), proprietaire="anne")
        self.post("/v1/notes/echanger", self.bob, {"objets": [objet]})
        self.assertEqual(list(self.base.tous(proprietaire="anne")), [i(1)])

    def test_un_jeton_revoque_est_refuse_aussitot(self):
        self.base.revoquer_utilisateur("anne")
        self.assertEqual(self.post("/v1/notes/echanger", self.anne, {"objets": []})[0], 401)

    def test_une_requete_mauvaise_est_400_et_ne_modifie_rien(self):
        self.assertEqual(self.post("/v1/notes/echanger", self.anne, {"objets": "oui"})[0], 400)
        self.assertEqual(self.base.tous(proprietaire="anne"), {})


def fichier(n, modifie, famille, ref, contenu="x", supprime=False, dossier=False):
    donnees = {"famille": famille, "ref": ref}
    if dossier:
        donnees["dossier"] = True
    else:
        donnees["contenu"] = contenu
    return {"id": i(n), "genre": "fichier", "calendrier": "", "donnees": donnees, "modifie": modifie, "supprime": supprime, "auteur": ""}


class FichiersSynchronises(NotesHttp):
    """Scripts et remappages : un espace à part, cloisonné par jeton, aux noms vérifiés."""

    def test_chacun_ne_voit_que_ses_fichiers(self):
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, 10, "script", "a/b.sh")]})[0], 200)
        self.assertEqual(self.post("/v1/fichiers/echanger", self.bob, {"objets": [], "resume": {}})[1], {"objets": [], "voulus": []})
        rep = self.post("/v1/fichiers/echanger", self.anne, {"objets": [], "resume": {}})[1]
        self.assertEqual([o["donnees"]["ref"] for o in rep["objets"]], ["a/b.sh"])

    def test_les_fichiers_et_les_notes_ne_se_melangent_pas(self):
        self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, 10, "touches", "Jeux/Mine")]})
        self.post("/v1/notes/echanger", self.anne, {"objets": [note(2, 10, "n")]})
        self.assertEqual(list(self.base.tous("anne", "fichiers")), [i(1)])
        self.assertEqual(list(self.base.tous("anne", "notes")), [i(2)])
        # Un objet « fichier » envoyé à la route des notes, ou l'inverse, est refusé.
        self.assertEqual(self.post("/v1/notes/echanger", self.anne, {"objets": [fichier(3, 10, "script", "x.sh")]})[0], 400)
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": [note(4, 10, "n")]})[0], 400)

    def test_la_liste_de_commandes_est_personnelle(self):
        liste = 'dossiers = []' + chr(10) + 'commandes = [{ nom = "ls", texte = "ls -la", executer = true }]' + chr(10)
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, 10, "commandes", "commandes", liste)]})[0], 200)
        rep = self.post("/v1/fichiers/echanger", self.anne, {"objets": [], "resume": {}})[1]
        self.assertEqual([(o["donnees"]["famille"], o["donnees"]["contenu"]) for o in rep["objets"]], [("commandes", liste)])
        self.assertEqual(self.post("/v1/fichiers/echanger", self.bob, {"objets": [], "resume": {}})[1], {"objets": [], "voulus": []})

    def test_ni_le_groupe_ni_un_faux_jeton(self):
        self.assertEqual(self.post("/v1/fichiers/echanger", self.groupe, {"objets": []})[0], 401)
        self.assertEqual(self.post("/v1/fichiers/echanger", None, {"objets": []})[0], 401)

    def test_un_nom_dangereux_est_refuse(self):
        for ref in ["", "..", "a/../b", "/abs", "a//b", "a\b", "C:/x", "x/", ".", "a/./b", "a/b/c/d/e/f.sh", "nom?.sh", "x.", " x", "a" * 301]:
            code, _ = self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, 10, "script", ref)]})
            self.assertEqual(code, 400, ref)
        self.assertEqual(self.base.tous("anne", "fichiers"), {})

    def test_la_forme_des_donnees_est_verifiee(self):
        mauvais = [
            dict(fichier(1, 10, "script", "a.sh"), donnees={"famille": "script", "ref": "a.sh"}),
            dict(fichier(1, 10, "script", "a.sh"), donnees={"famille": "autre", "ref": "a.sh", "contenu": ""}),
            dict(fichier(1, 10, "script", "a.sh"), donnees={"famille": "script", "ref": "a.sh", "contenu": 3}),
            dict(fichier(1, 10, "script", "a.sh"), donnees={"famille": "script", "ref": "a.sh", "contenu": "", "x": 1}),
            dict(fichier(1, 10, "script", "d", dossier=True), donnees={"famille": "script", "ref": "d", "dossier": True, "contenu": ""}),
        ]
        for o in mauvais:
            self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": [o]})[0], 400, o["donnees"])

    def test_un_dossier_et_un_fichier_arrivent(self):
        objets = [fichier(1, 10, "script", "Reseau", dossier=True), fichier(2, 10, "script", "Reseau/ping.sh", "echo ok")]
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": objets})[0], 200)
        rep = self.post("/v1/fichiers/echanger", self.anne, {"objets": [], "resume": {}})[1]
        self.assertEqual(sorted(o["donnees"]["ref"] for o in rep["objets"]), ["Reseau", "Reseau/ping.sh"])

    def test_un_fichier_trop_gros_est_refuse(self):
        gros = fichier(1, 10, "script", "g.sh", "x" * s.FICHIER_MAX)
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": [gros]})[0], 400)

    def test_le_plus_recent_gagne_et_la_suppression_voyage(self):
        import time
        t = int(time.time() * 1000)
        self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, t, "touches", "A", "v1")]})
        self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, t - 5, "touches", "A", "vieux")]})
        self.assertEqual(self.base.tous("anne", "fichiers")[i(1)]["donnees"]["contenu"], "v1")
        self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, t + 20, "touches", "A", "", supprime=True)]})
        o = self.base.tous("anne", "fichiers")[i(1)]
        self.assertEqual((o["modifie"], o["supprime"]), (t + 20, True))

    def test_le_quota_d_objets_est_applique(self):
        ancien = s.FICHIERS_MAX
        s.FICHIERS_MAX = 3
        self.addCleanup(setattr, s, "FICHIERS_MAX", ancien)
        objets = [fichier(n, 10, "script", "s%d.sh" % n) for n in range(1, 5)]
        self.assertEqual(self.post("/v1/fichiers/echanger", self.anne, {"objets": objets})[1], {"erreur": "quota"})
        self.assertEqual(self.base.tous("anne", "fichiers"), {})

    def test_purger_efface_aussi_les_fichiers(self):
        self.post("/v1/fichiers/echanger", self.anne, {"objets": [fichier(1, 10, "script", "a.sh")]})
        self.base.purger_notes("anne")
        self.assertEqual(self.base.tous("anne", "fichiers"), {})


class PwaFichiers(unittest.TestCase):
    """La liste blanche du serveur, le cache hors ligne et les imports de l'appli doivent dire la même chose :
    un module oublié quelque part = 404 (ou introuvable hors ligne) et TOUTE l'appli reste blanche."""

    DOSSIER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "pwa")

    def modules(self):
        import re
        trouves = {}
        for nom in os.listdir(self.DOSSIER):
            if nom.endswith(".js") and nom != "sw.js":
                texte = open(os.path.join(self.DOSSIER, nom), encoding="utf-8").read()
                trouves[nom] = set(re.findall(r'from "\./([a-z_]+\.js)"', texte))
        return trouves

    def test_chaque_fichier_servi_existe(self):
        for chemin, (nom, _) in s.PAGES_PWA.items():
            self.assertTrue(os.path.isfile(os.path.join(self.DOSSIER, nom)), chemin)

    def test_chaque_module_importe_est_servi(self):
        servis = {chemin.lstrip("/") for chemin in s.PAGES_PWA}
        for nom, imports in self.modules().items():
            self.assertIn(nom, servis, nom + " n'est pas dans PAGES_PWA")
            for importe in imports:
                self.assertIn(importe, servis, nom + " importe " + importe + " qui n'est pas servi")

    def test_le_cache_hors_ligne_garde_tous_les_modules(self):
        import re
        sw = open(os.path.join(self.DOSSIER, "sw.js"), encoding="utf-8").read()
        gardes = set(re.findall(r'"/([a-z_]+\.js)"', sw.split("FICHIERS", 1)[1].split("]", 1)[0]))
        for nom in self.modules():
            self.assertIn(nom, gardes, nom + " manque dans sw.js : l'appli ne démarrerait pas hors ligne")


class VecteursPartages(unittest.TestCase):
    """`cas_de_notes.json` : les mêmes octets pour Python, Rust (notes_echange.rs) et l'appli web (test_notes.mjs)."""

    def setUp(self):
        import json
        chemin = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cas_de_notes.json")
        self.cas = json.load(open(chemin, encoding="utf-8"))

    def test_canonique_et_empreinte(self):
        for c in self.cas["donnees"]:
            o = {"id": "0" * 32, "genre": "note", "calendrier": "", "donnees": c["donnees"], "modifie": 5, "supprime": False, "auteur": ""}
            self.assertEqual(s.canonique(c["donnees"]), c["canonique"])
            self.assertEqual(s.empreinte_de(o)[3], c["fnv"])

    def test_le_serveur_accepte_la_note_fabriquee_par_l_appli_web(self):
        o = self.cas["objet_pwa"]
        self.assertEqual(s.objet_valide(o, s.GENRES_NOTES, s.NOTE_MAX), o)

    def test_l_invitation_de_reference(self):
        inv = self.cas["invitation"]
        self.assertEqual(s.code_d_invitation(inv["jeton"], inv["cible"]), inv["code"])


class Pwa(unittest.TestCase):
    """L'appli web : fichiers publics en liste blanche, l'échange reste protégé par le jeton."""

    def setUp(self):
        import http.client
        import threading
        self.http = http.client
        self.dossier = tempfile.mkdtemp()
        with open(os.path.join(self.dossier, "index.html"), "w", encoding="utf-8") as f:
            f.write("<!doctype html>")
        with open(os.path.join(self.dossier, "secret.txt"), "w", encoding="utf-8") as f:
            f.write("non")
        base = s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))
        self.serveur = s.ThreadingHTTPServer(("127.0.0.1", 0), s.fabriquer_le_gestionnaire(base, "j" * 20, self.dossier))
        threading.Thread(target=self.serveur.serve_forever, daemon=True).start()
        self.addCleanup(self.serveur.server_close)
        self.addCleanup(self.serveur.shutdown)

    def get(self, chemin):
        cx = self.http.HTTPConnection("127.0.0.1", self.serveur.server_address[1], timeout=5)
        cx.request("GET", chemin)
        r = cx.getresponse()
        return r.status, r.getheader("Content-Security-Policy"), r.read()

    def test_la_page_est_servie_sans_jeton_avec_une_csp(self):
        for chemin in ("/", "/index.html?x=1"):
            code, csp, corps = self.get(chemin)
            self.assertEqual((code, corps), (200, b"<!doctype html>"))
            self.assertIn("script-src 'self'", csp)

    def test_hors_liste_blanche_rien_n_est_servi(self):
        for chemin in ("/secret.txt", "/../serveur_agenda.py", "/%2e%2e/serveur_agenda.py", "/app.js/../secret.txt"):
            self.assertEqual(self.get(chemin)[0], 404, chemin)

    def test_un_fichier_absent_est_un_404_pas_une_panne(self):
        self.assertEqual(self.get("/app.js")[0], 404)

    def test_l_echange_demande_toujours_le_jeton(self):
        cx = self.http.HTTPConnection("127.0.0.1", self.serveur.server_address[1], timeout=5)
        cx.request("POST", "/v1/echanger", body=b"{}", headers={"Content-Length": "2"})
        self.assertEqual(cx.getresponse().status, 401)


PNG = s.PNG_SIGNATURE + b"\x00" * 64
NOM_A, NOM_B = "0123456789abcdef.png", "fedcba9876543210.png"


def note_a_images(n, images):
    o = note(n, 10, "x")
    o["donnees"] = {"content": "avec images", "images": images}
    return o


class ImagesDeNotes(unittest.TestCase):
    """Les images voyagent HORS de /echanger, par propriétaire ; la note ne porte que `images: [{file,width,height}]`."""

    def setUp(self):
        import http.client
        import threading
        self.http = http.client
        self.base = s.Base(os.path.join(tempfile.mkdtemp(), "a.sqlite3"))
        self.anne = self.base.ajouter_utilisateur("anne")
        self.bob = self.base.ajouter_utilisateur("bob")
        self.serveur = s.ServeurBorne(("127.0.0.1", 0), s.fabriquer_le_gestionnaire(self.base, "g" * 20, None))
        threading.Thread(target=self.serveur.serve_forever, daemon=True).start()
        self.addCleanup(self.serveur.server_close)
        self.addCleanup(self.serveur.shutdown)

    def appel(self, methode, chemin, jeton, corps=None, json_=False):
        import json
        octets = json.dumps(corps).encode("utf-8") if json_ else (corps or b"")
        entetes = {"Content-Length": str(len(octets))}
        if jeton is not None:
            entetes["Authorization"] = "Bearer " + jeton
        cx = self.http.HTTPConnection("127.0.0.1", self.serveur.server_address[1], timeout=5)
        cx.request(methode, chemin, body=octets, headers=entetes)
        r = cx.getresponse()
        return r.status, r.read(), r.getheader("Content-Type")

    def test_une_image_posee_se_relit_identique_avec_les_bons_en_tetes(self):
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)[0], 200)
        code, corps, genre = self.appel("GET", "/v1/notes/images/" + NOM_A, self.anne)
        self.assertEqual((code, corps, genre), (200, PNG, "image/png"))

    def test_une_image_n_est_visible_que_de_son_proprietaire_meme_avec_le_meme_nom(self):
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        self.assertEqual(self.appel("GET", "/v1/notes/images/" + NOM_A, self.bob)[0], 404)
        code, corps, _ = self.appel("POST", "/v1/notes/images/manquantes", self.bob, {"fichiers": [NOM_A]}, json_=True)
        self.assertEqual(corps, b'{"manquantes": ["' + NOM_A.encode() + b'"]}')

    def test_les_manquantes_ne_listent_que_ce_que_le_serveur_n_a_pas(self):
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        _, corps, _ = self.appel("POST", "/v1/notes/images/manquantes", self.anne, {"fichiers": [NOM_A, NOM_B]}, json_=True)
        self.assertIn(NOM_B.encode(), corps)
        self.assertNotIn(NOM_A.encode(), corps)

    def test_sans_jeton_ou_avec_celui_du_groupe_c_est_401(self):
        for jeton in (None, "faux", "g" * 20):
            self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, jeton, PNG)[0], 401)
            self.assertEqual(self.appel("GET", "/v1/notes/images/" + NOM_A, jeton)[0], 401)

    def test_un_nom_qui_n_est_pas_16_hex_png_n_atteint_jamais_le_stockage(self):
        for nom in ("..%2f..%2fx.png", "A123456789abcdef.png", "0123456789abcde.png", "0123456789abcdef.PNG", "x"):
            self.assertEqual(self.appel("PUT", "/v1/notes/images/" + nom, self.anne, PNG)[0], 404, nom)
        code, _, _ = self.appel("POST", "/v1/notes/images/manquantes", self.anne, {"fichiers": ["../x"]}, json_=True)
        self.assertEqual(code, 400)

    def test_ce_qui_n_est_pas_un_png_ou_est_trop_gros_est_refuse(self):
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, b"GIF89a" + b"0" * 50)[0], 400)
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, b"")[0], 413)
        try:  # trop gros : le serveur refuse SANS lire le corps, Windows peut alors rendre une réinitialisation
            self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG + b"0" * s.IMAGE_MAX)[0], 413)
        except ConnectionError:
            pass
        self.assertEqual(self.base.lire_image("anne", NOM_A), None)

    def test_le_quota_du_compte_refuse_sans_toucher_aux_images_posees(self):
        ancien = s.IMAGES_OCTETS_MAX
        self.addCleanup(setattr, s, "IMAGES_OCTETS_MAX", ancien)
        s.IMAGES_OCTETS_MAX = len(PNG) + 10
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)[0], 200)
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_B, self.anne, PNG)[0], 507)
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)[0], 200)  # déjà là : toujours bon
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_B, self.bob, PNG)[0], 200)  # le quota est PAR compte

    def test_une_image_orpheline_n_est_effacee_qu_apres_le_delai_et_jamais_si_une_note_la_nomme(self):
        s.DERNIER_RAMASSAGE.clear()
        self.addCleanup(s.DERNIER_RAMASSAGE.clear)
        for nom in (NOM_A, NOM_B):
            self.appel("PUT", "/v1/notes/images/" + nom, self.anne, PNG)
        referencee = [{"file": NOM_A, "width": 1, "height": 1}]
        base_ms = 10_000_000_000_000
        requete = {"objets": [note_a_images(1, referencee)], "resume": {}}
        # Trop tôt (images posées à l'instant) : rien ne part, même orphelines.
        s.traiter(self.base, requete, "anne", s.GENRES_NOTES, maintenant_ms=int(__import__("time").time() * 1000))
        self.assertIsNotNone(self.base.lire_image("anne", NOM_B))
        # Au-delà du délai : l'orpheline part, la référencée reste.
        s.DERNIER_RAMASSAGE.clear()
        s.traiter(self.base, {"objets": [], "resume": {}}, "anne", s.GENRES_NOTES, maintenant_ms=base_ms)
        self.assertIsNone(self.base.lire_image("anne", NOM_B))
        self.assertIsNotNone(self.base.lire_image("anne", NOM_A))

    def test_une_note_supprimee_ne_garde_plus_son_image_apres_le_delai(self):
        s.DERNIER_RAMASSAGE.clear()
        self.addCleanup(s.DERNIER_RAMASSAGE.clear)
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        vivante = note_a_images(1, [{"file": NOM_A, "width": 1, "height": 1}])
        s.traiter(self.base, {"objets": [vivante]}, "anne", s.GENRES_NOTES, maintenant_ms=10)
        tombe = dict(vivante, donnees={}, supprime=True, modifie=20)
        s.DERNIER_RAMASSAGE.clear()
        s.traiter(self.base, {"objets": [tombe]}, "anne", s.GENRES_NOTES, maintenant_ms=10_000_000_000_000)
        self.assertIsNone(self.base.lire_image("anne", NOM_A))

    def test_le_ramassage_ne_touche_que_le_compte_demande_et_au_plus_une_fois_par_heure(self):
        s.DERNIER_RAMASSAGE.clear()
        self.addCleanup(s.DERNIER_RAMASSAGE.clear)
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.bob, PNG)
        loin = 10_000_000_000_000
        s.traiter(self.base, {"objets": []}, "anne", s.GENRES_NOTES, maintenant_ms=loin)
        self.assertIsNone(self.base.lire_image("anne", NOM_A))
        self.assertIsNotNone(self.base.lire_image("bob", NOM_A), "les images de bob ne sont pas celles d'anne")
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        s.traiter(self.base, {"objets": []}, "anne", s.GENRES_NOTES, maintenant_ms=loin + 60_000)  # 1 min plus tard
        self.assertIsNotNone(self.base.lire_image("anne", NOM_A), "une fois par heure seulement")

    def test_une_base_d_avant_le_ramasse_miettes_est_migree_sans_perdre_d_image(self):
        import sqlite3
        chemin = os.path.join(tempfile.mkdtemp(), "vieille.sqlite3")
        cx = sqlite3.connect(chemin)
        cx.execute("CREATE TABLE images (proprietaire TEXT NOT NULL, nom TEXT NOT NULL, octets BLOB NOT NULL, PRIMARY KEY (proprietaire, nom))")
        cx.execute("INSERT INTO images VALUES ('anne', ?, ?)", (NOM_A, PNG))
        cx.commit()
        cx.close()
        base = s.Base(chemin)
        self.assertEqual(base.lire_image("anne", NOM_A), PNG)
        self.assertEqual(base.ramasser_les_images("anne", set()), 0, "le délai de grâce part de la migration")

    def test_le_nombre_d_images_par_compte_est_borne_meme_si_elles_sont_minuscules(self):
        ancien = s.IMAGES_PAR_COMPTE_MAX
        self.addCleanup(setattr, s, "IMAGES_PAR_COMPTE_MAX", ancien)
        s.IMAGES_PAR_COMPTE_MAX = 2
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)[0], 200)
        self.assertEqual(self.appel("PUT", "/v1/notes/images/0000000000000001.png", self.anne, PNG)[0], 200)
        self.assertEqual(self.appel("PUT", "/v1/notes/images/" + NOM_B, self.anne, PNG)[0], 507)

    def test_un_nom_deja_pose_ne_change_jamais(self):
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG + b"autre")
        self.assertEqual(self.base.lire_image("anne", NOM_A), PNG)

    def test_purger_efface_aussi_les_images(self):
        self.appel("PUT", "/v1/notes/images/" + NOM_A, self.anne, PNG)
        self.base.revoquer_utilisateur("anne")
        self.base.purger_notes("anne")
        self.assertEqual(self.base.lire_image("anne", NOM_A), None)

    def test_la_cle_images_d_une_note_est_validee(self):
        bonne = [{"file": NOM_A, "width": 10, "height": 20}]
        self.assertEqual(s.objet_valide(note_a_images(1, bonne), s.GENRES_NOTES)["donnees"]["images"], bonne)
        for mauvaise in ("x", [1], [{"file": "../a.png", "width": 1, "height": 1}], [{"file": NOM_A, "width": 0, "height": 1}],
                         [{"file": NOM_A, "width": True, "height": 1}], [{"file": NOM_A, "width": 1, "height": 1, "chemin": "/"}],
                         [dict(bonne[0])] * (s.IMAGES_PAR_NOTE_MAX + 1)):
            self.assertIsNone(s.objet_valide(note_a_images(1, mauvaise), s.GENRES_NOTES), mauvaise)

    def test_une_note_sans_images_garde_la_meme_empreinte(self):
        o = s.objet_valide(note(1, 10, "a"), s.GENRES_NOTES)
        self.assertNotIn("images", o["donnees"])


if __name__ == "__main__":
    unittest.main()
