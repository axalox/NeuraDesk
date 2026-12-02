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


if __name__ == "__main__":
    unittest.main()
