#!/usr/bin/env python3
"""Serveur de l'Agenda partagé de NeuraDesk (Python 3.8+, bibliothèque standard seule).

C'est un « pair toujours allumé » : il parle le MÊME protocole que les PC
(`POST /v1/echanger`, voir src/win32/agenda_echange.rs) et garde la copie de référence
dans un fichier SQLite. Il n'a ni compte ni mot de passe par personne : un jeton de groupe
(en-tête `Authorization: Bearer <jeton>`), le même pour toute la famille.

    AGENDA_JETON=... python3 serveur_agenda.py --ecoute 100.x.y.z [--port 8765] [--base agenda.sqlite3]
                                               [--pwa dossier_de_l_appli_web]

Il sert aussi l'APPLI WEB installable (dossier `pwa/`, voir le README) : ses fichiers sont publics
(aucune donnée), seul `POST /v1/echanger` demande le jeton.

⚠️ Écoutez sur l'adresse Tailscale du LXC (--ecoute), PAS sur 0.0.0.0 : Tailscale chiffre le
transport, ce service parle HTTP simple.
"""
import argparse
import hmac
import json
import os
import re
import sqlite3
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

OBJETS_MAX = 5000
CORPS_MAX = 8 * 1024 * 1024
TEXTE_MAX = 4000
ID_RE = re.compile(r"^[0-9a-f]{32}$")
GENRES = ("calendrier", "evenement", "commentaire", "memo")
# L'appli web : SEULS ces chemins sont servis (liste blanche, pas de chemin libre → pas de traversée).
PAGES_PWA = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/index.html": ("index.html", "text/html; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
    "/agenda.js": ("agenda.js", "text/javascript; charset=utf-8"),
    "/style.css": ("style.css", "text/css; charset=utf-8"),
    "/sw.js": ("sw.js", "text/javascript; charset=utf-8"),
    "/manifest.webmanifest": ("manifest.webmanifest", "application/manifest+json; charset=utf-8"),
    "/icone-192.png": ("icone-192.png", "image/png"),
    "/icone-512.png": ("icone-512.png", "image/png"),
}
CSP = ("default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; "
       "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
VERROU = threading.Lock()


def canonique(donnees):
    # Même texte que `serde_json::Value::to_string` : clés triées, sans espace, Unicode brut.
    return json.dumps(donnees, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def fnv1a(octets):
    h = 0xCBF29CE484222325
    for o in octets:
        h ^= o
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def empreinte_de(objet):
    return [objet["modifie"], objet["auteur"], objet["supprime"],
            "%016x" % fnv1a(canonique(objet["donnees"]).encode("utf-8"))]


def cle_d_ordre(objet):
    """L'ordre TOTAL de `Objet::l_emporte_sur` : (modifie, auteur, supprime, contenu)."""
    return (objet["modifie"], objet["auteur"], objet["supprime"], canonique(objet["donnees"]))


def objet_valide(v):
    """`Objet::depuis_json` : renvoie l'objet nettoyé, ou None."""
    if not isinstance(v, dict):
        return None
    ident, cal = v.get("id"), v.get("calendrier", "")
    if not isinstance(ident, str) or not ID_RE.match(ident):
        return None
    if not isinstance(cal, str) or not (cal == "" or ID_RE.match(cal)):
        return None
    genre, modifie = v.get("genre"), v.get("modifie")
    if genre not in GENRES or isinstance(modifie, bool) or not isinstance(modifie, int) or modifie < 0:
        return None
    donnees = v.get("donnees")
    if len(canonique(donnees)) > 4 * TEXTE_MAX:
        return None
    supprime = v.get("supprime", False)
    if not isinstance(supprime, bool):
        supprime = False
    auteur = v.get("auteur", "")
    auteur = auteur[:60] if isinstance(auteur, str) else ""
    return {"id": ident, "genre": genre, "calendrier": cal, "donnees": donnees,
            "modifie": modifie, "supprime": supprime, "auteur": auteur}


def empreinte_valide(e):
    if (not isinstance(e, list) or len(e) != 4 or isinstance(e[0], bool) or not isinstance(e[0], int)
            or e[0] < 0 or not isinstance(e[1], str) or not isinstance(e[2], bool) or not isinstance(e[3], str)):
        return None
    return [e[0], e[1][:60], e[2], e[3][:16]]


class Base:
    def __init__(self, chemin):
        self.cx = sqlite3.connect(chemin, check_same_thread=False)
        self.cx.execute("CREATE TABLE IF NOT EXISTS objets (id TEXT PRIMARY KEY, json TEXT NOT NULL)")
        self.cx.commit()

    def tous(self):
        return {i: json.loads(j) for i, j in self.cx.execute("SELECT id, json FROM objets")}

    def ecrire(self, objets):
        self.cx.executemany("INSERT OR REPLACE INTO objets (id, json) VALUES (?, ?)",
                            [(o["id"], json.dumps(o, ensure_ascii=False)) for o in objets])
        self.cx.commit()


def traiter(base, requete):
    """`agenda_echange::traiter` : renvoie la réponse, ou lève ValueError (rien n'est modifié)."""
    if not isinstance(requete, dict):
        raise ValueError("requete")
    poussés = requete.get("objets")
    if not isinstance(poussés, list) or len(poussés) > OBJETS_MAX:
        raise ValueError("objets")
    nets = []
    for brut in poussés:
        o = objet_valide(brut)
        if o is None:
            raise ValueError("objets")
        nets.append(o)
    resume = requete.get("resume")
    lues = None
    if resume is not None:
        if not isinstance(resume, dict) or len(resume) > OBJETS_MAX:
            raise ValueError("resume")
        lues = {}
        for ident, e in resume.items():
            e = empreinte_valide(e)
            if not ID_RE.match(ident) or e is None:
                raise ValueError("resume")
            lues[ident] = e

    with VERROU:
        existants = base.tous()
        a_ecrire = []
        for o in nets:
            local = existants.get(o["id"])
            if local is None or cle_d_ordre(o) > cle_d_ordre(local):
                existants[o["id"]] = o
                a_ecrire.append(o)
        if a_ecrire:
            base.ecrire(a_ecrire)
        if lues is None:
            return {"objets": [], "voulus": []}
        a_envoyer, voulus = [], []
        for ident, du_client in lues.items():
            local = existants.get(ident)
            if local is None:
                voulus.append(ident)
                continue
            mien = empreinte_de(local)
            if mien == du_client:
                continue
            ordre_mien, ordre_client = (mien[0], mien[1], mien[2]), (du_client[0], du_client[1], du_client[2])
            if ordre_mien > ordre_client:
                a_envoyer.append(local)
            elif ordre_mien < ordre_client:
                voulus.append(ident)
            else:  # contenu seul différent : on envoie ET on demande
                a_envoyer.append(local)
                voulus.append(ident)
        for ident, local in existants.items():
            if ident not in lues:
                a_envoyer.append(local)
        return {"objets": a_envoyer[:OBJETS_MAX], "voulus": voulus[:OBJETS_MAX]}


def fabriquer_le_gestionnaire(base, jeton, dossier_pwa=None):
    class Gestionnaire(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"  # Connection: close
        timeout = 15

        def log_message(self, fmt, *args):
            sys.stderr.write("%s %s\n" % (self.address_string(), fmt % args))

        def repondre(self, code, corps):
            octets = json.dumps(corps, ensure_ascii=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(octets)))
            self.end_headers()
            self.wfile.write(octets)

        def do_POST(self):
            fourni = self.headers.get("Authorization", "")
            attendu = "Bearer " + jeton
            if not hmac.compare_digest(fourni.encode("utf-8"), attendu.encode("utf-8")):
                return self.repondre(401, {"erreur": "jeton"})
            if self.path != "/v1/echanger":
                return self.repondre(404, {"erreur": "chemin"})
            if self.headers.get("Transfer-Encoding"):
                return self.repondre(400, {"erreur": "chunked"})
            try:
                longueur = int(self.headers.get("Content-Length", ""))
            except ValueError:
                return self.repondre(411, {"erreur": "longueur"})
            if longueur < 0 or longueur > CORPS_MAX:
                return self.repondre(413, {"erreur": "taille"})
            try:
                requete = json.loads(self.rfile.read(longueur).decode("utf-8"))
                reponse = traiter(base, requete)
            except (ValueError, UnicodeDecodeError) as e:
                return self.repondre(400, {"erreur": str(e) or "json"})
            self.repondre(200, reponse)

        def servir_la_pwa(self, chemin):
            nom, genre = PAGES_PWA[chemin]
            try:
                with open(os.path.join(dossier_pwa, nom), "rb") as f:
                    octets = f.read()
            except OSError:
                return self.repondre(404, {"erreur": "absent"})
            self.send_response(200)
            self.send_header("Content-Type", genre)
            self.send_header("Content-Length", str(len(octets)))
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            self.end_headers()
            self.wfile.write(octets)

        def do_GET(self):
            chemin = self.path.split("?", 1)[0].split("#", 1)[0]
            if dossier_pwa and chemin in PAGES_PWA:
                return self.servir_la_pwa(chemin)
            self.repondre(200 if chemin == "/v1/sante" else 404, {"ok": True})

    return Gestionnaire


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--port", type=int, default=8765)
    p.add_argument("--ecoute", default="127.0.0.1", help="adresse d'écoute (celle de Tailscale)")
    p.add_argument("--base", default="agenda.sqlite3")
    p.add_argument("--pwa", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "pwa"),
                   help="dossier de l'appli web (absent : elle n'est pas servie)")
    a = p.parse_args()
    jeton = os.environ.get("AGENDA_JETON", "")
    if len(jeton) < 16:
        sys.exit("AGENDA_JETON absent ou trop court (16 caractères au moins)")
    base = Base(a.base)
    dossier_pwa = a.pwa if os.path.isdir(a.pwa) else None
    ThreadingHTTPServer((a.ecoute, a.port), fabriquer_le_gestionnaire(base, jeton, dossier_pwa)).serve_forever()


if __name__ == "__main__":
    main()
