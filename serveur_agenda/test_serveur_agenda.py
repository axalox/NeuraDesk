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


if __name__ == "__main__":
    unittest.main()
