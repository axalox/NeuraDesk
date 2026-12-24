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
import base64
import hashlib
import hmac
import json
import os
import re
import secrets
import shutil
import sqlite3
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

OBJETS_MAX = 5000
CORPS_MAX = 8 * 1024 * 1024
TEXTE_MAX = 4000
ID_RE = re.compile(r"^[0-9a-f]{32}$")
GENRES = ("calendrier", "evenement", "commentaire", "memo")
# Notes privées : un autre genre, d'autres plafonds, et un propriétaire déduit du JETON (jamais du corps).
GENRES_NOTES = ("note",)
# Les SCRIPTS et les configurations de REMAPPAGE de touches d'un compte (un fichier = un objet « fichier »), dans leur
# propre table : un autre espace, d'autres plafonds, le même propriétaire (déduit du JETON). Valeurs partagées avec
# Rust (`fichiers_sync.rs`).
GENRES_FICHIERS = ("fichier",)
FICHIER_MAX = 320 * 1024  # octets du JSON canonique d'un objet (un script pèse au plus 256 Ko)
FICHIERS_MAX = 2000  # objets (pierres tombales et dossiers compris) par compte
FICHIERS_OCTETS_MAX = 64 * 1024 * 1024
FICHIER_FAMILLES = ("script", "touches", "commandes", "rss", "rssflux", "surveillance", "ssh", "calendrier")  # « surveillance » : les cibles de l'applet ; « commandes » : la liste du Terminal et du SSH ; « rss » : les abonnements du lecteur de flux ; « rssflux » : ses articles récents (un objet par abonnement + un objet « etat » : lus et favoris), pour la page web
FICHIER_REF_MAX = 300
FICHIER_NIVEAUX_MAX = 5  # 4 dossiers + le fichier
FICHIER_SEGMENT_INTERDIT = re.compile(r'[\x00-\x1f\\/:*?"<>|]')
# LES LIVRES du Lecteur (voir `win32/lecteur_sync.rs`) : un espace à part (table `livres`), le même propriétaire (déduit du
# JETON). Deux genres : `livre` (la fiche d'un livre : empreinte, nom, où l'on en est) et `annotation` (surlignage, signet, note).
# ⛔ Les FICHIERS des livres ne passent jamais par /echanger : routes à part, par empreinte (voir `ecrire_livre`).
GENRES_LIVRES = ("livre", "annotation")
# ⛔ PLAFONDS CALÉS SUR LE PROTOCOLE : le résumé d'un client porte TOUS les identifiants et OBJETS_MAX (5000) le borne ; la réponse
# d'un premier échange porte TOUS les objets et le client refuse plus de CORPS_MAX (8 Mo, `agenda_http.rs`). Donc : moins d'objets
# que OBJETS_MAX, et un total d'octets qui laisse la marge de l'enveloppe (~200 octets par objet) sous 8 Mo.
LIVRES_OBJETS_MAX = 4000
LIVRES_OCTETS_MAX = 6 * 1024 * 1024
LIVRE_OBJET_MAX = 8 * 1024  # octets du JSON canonique des données d'un objet : une note de 2000 car. + un CFI de 2048 tiennent
LIVRE_EXTENSIONS = ("epub", "mobi", "azw", "azw3", "fb2", "fbz", "cbz", "pdf")  # = `lecteur::EXTENSIONS`
LIVRE_FICHIER_MAX = 512 * 1024 * 1024  # = `lecteur::TAILLE_MAX`
LIVRE_SHA_RE = re.compile(r"[0-9a-f]{64}")
# LES FICHIERS des livres : sur le DISQUE (jamais en SQLite ni en mémoire), un par empreinte et par compte, dans `<base>.livres/<compte>/`.
LIVRES_FICHIERS_MAX = 500  # fichiers par compte
LIVRES_DISQUE_MAX = 2 * 1024 * 1024 * 1024  # octets par compte (le disque du serveur est inconnu : prudent)
LIVRES_MANQUANTS_MAX = 500
LIVRE_ORPHELIN_JOURS = 7  # un fichier qu'aucune fiche vivante ne nomme est effacé après ce délai
LIVRE_MORCEAU = 256 * 1024
ANNOTATION_ID_RE = re.compile(r"[A-Za-z0-9_-]{1,40}")
ANNOTATION_GENRES = ("surlignage", "signet")
ANNOTATION_COULEURS = ("jaune", "vert", "bleu", "rose")
ESPACES = {"notes": "notes", "fichiers": "fichiers", "livres": "livres"}  # liste blanche : le nom d'une table ne vient jamais d'ailleurs
# OCTETS (UTF-8) du JSON canonique d'une note, pas des caractères : 8000 caractères tout en emoji pèsent 32 000 octets.
# Valeur partagée avec Rust et l'appli web (`cas_de_notes.json`, vérifiée par les trois suites de tests).
NOTE_MAX = 32 * 1024
# Le total des notes d'un compte : le serveur les relit TOUTES sous un verrou global à chaque envoi. Un envoi qui
# ferait CROÎTRE le total au-delà est refusé (« quota ») ; supprimer et remplacer par plus petit reste possible.
NOTES_OCTETS_MAX = 16 * 1024 * 1024
# Profondeur maximale des `donnees` : serde_json (les PC) refuse tout document de plus de 128 niveaux, et la taille seule
# ne l'arrête pas (200 niveaux = 1 Ko). Une note ordinaire en a 3 (`alarme.date`), l'enveloppe de la requête en ajoute 4.
PROFONDEUR_MAX = 32
# IMAGES de notes (fichiers à part, jamais dans /echanger) : un PNG par nom `<16 hex>.png`, par propriétaire.
# Plafonds prudents (le disque du LXC n'est pas connu) : à relever si besoin.
IMAGE_MAX = 12 * 1024 * 1024  # valeur partagée : `cas_de_notes.json` → limites.image_octets_max
IMAGES_OCTETS_MAX = 200 * 1024 * 1024
IMAGES_PAR_COMPTE_MAX = 5000  # fichiers : sans cela, des millions de « PNG » de 9 octets passeraient sous le quota d'octets
# RAMASSE-MIETTES : une image qu'aucune note vivante du compte ne nomme est effacée APRÈS ce délai (jamais avant : une image est
# envoyée AVANT la note qui la nomme, et « annuler » côté NeuraDesk peut ramener une note qui nomme l'ancienne). Au plus une
# fois par heure et par compte.
IMAGE_ORPHELINE_JOURS = 7
RAMASSAGE_PERIODE_S = 3600
IMAGES_PAR_NOTE_MAX = 8  # = MAX_NOTE_IMAGES côté NeuraDesk
IMAGES_DEMANDE_MAX = 400  # noms par demande « lesquelles manquent »
IMAGE_NOM_RE = re.compile(r"[0-9a-f]{16}\.png")
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
NOTES_MAX = 1500  # notes (pierres tombales comprises) par utilisateur
# Plafonds PAR ESPACE (l'agenda partagé n'est pas ici : il n'a pas de propriétaire). ⛔ Un espace absent d'ici ne se traite pas :
# sans cette table, un troisième espace tombait dans la branche « notes » (limites des notes ET ramasse-miettes d'images,
# qui aurait effacé les images de notes que nul objet de livre ne nomme).
def limites_de(espace):
    """Les plafonds d'un espace, LUS À L'APPEL (les tests, et un administrateur, peuvent changer les constantes du module).
    `None` si l'espace est inconnu."""
    if espace == "notes":
        return {"donnees_max": NOTE_MAX, "objets_max": NOTES_MAX, "octets_max": NOTES_OCTETS_MAX, "ramasse_images": True}
    if espace == "fichiers":
        return {"donnees_max": FICHIER_MAX, "objets_max": FICHIERS_MAX, "octets_max": FICHIERS_OCTETS_MAX, "ramasse_images": False}
    if espace == "livres":
        return {"donnees_max": LIVRE_OBJET_MAX, "objets_max": LIVRES_OBJETS_MAX, "octets_max": LIVRES_OCTETS_MAX, "ramasse_images": False}
    return None
JETON_MIN = 20
MAX_CONNEXIONS = 64  # fils simultanés : au-delà, la connexion est refusée tout de suite
# Une pierre tombale (note supprimée) de plus de TOMBE_JOURS jours est effacée : sans cela elle occuperait le quota
# pour toujours. Le client attend PLUS longtemps (100 jours, `notes_echange::TOMBE_JOURS_CLIENT`) : il ne purge que
# ce que le serveur a déjà purgé à son dernier échange, sinon le serveur la lui renverrait à chaque fois.
# ⚠️ Un appareil resté éteint plus longtemps que ça qui possède encore la note VIVANTE la renverra : elle réapparaît.
TOMBE_JOURS = 90
JOUR_MS = 24 * 3600 * 1000
ENTIER_MAX = 2 ** 63 - 1  # `modifie` doit tenir dans un i64/u64 côté Rust
NOM_RE = re.compile(r"^[a-z0-9_-]{1,32}$")
HOTE_RE = re.compile(r"[a-z0-9][a-z0-9.-]{0,99}")
PORT_PAR_DEFAUT = 8765
# L'appli web : SEULS ces chemins sont servis (liste blanche, pas de chemin libre → pas de traversée).
PAGES_PWA = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/index.html": ("index.html", "text/html; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
    "/agenda.js": ("agenda.js", "text/javascript; charset=utf-8"),
    "/notes.js": ("notes.js", "text/javascript; charset=utf-8"),
    "/notes_ui.js": ("notes_ui.js", "text/javascript; charset=utf-8"),
    "/fichiers.js": ("fichiers.js", "text/javascript; charset=utf-8"),
    "/fichiers_ui.js": ("fichiers_ui.js", "text/javascript; charset=utf-8"),
    "/dom.js": ("dom.js", "text/javascript; charset=utf-8"),
    "/style.css": ("style.css", "text/css; charset=utf-8"),
    "/sw.js": ("sw.js", "text/javascript; charset=utf-8"),
    "/manifest.webmanifest": ("manifest.webmanifest", "application/manifest+json; charset=utf-8"),
    "/icone-192.png": ("icone-192.png", "image/png"),
    "/icone-512.png": ("icone-512.png", "image/png"),
    "/livres.js": ("livres.js", "text/javascript; charset=utf-8"),
    "/livres_stock.js": ("livres_stock.js", "text/javascript; charset=utf-8"),
    "/livres_ui.js": ("livres_ui.js", "text/javascript; charset=utf-8"),
    "/rss.js": ("rss.js", "text/javascript; charset=utf-8"),
    "/rss_ui.js": ("rss_ui.js", "text/javascript; charset=utf-8"),
    # LA PAGE DE LECTURE : un document à part, avec SA politique (voir CSP_LECTEUR) ; le moteur est servi sous /lecteur/.
    "/lecteur.html": ("lecteur.html", "text/html; charset=utf-8", "lecteur"),
    "/lecteur_web.js": ("lecteur_web.js", "text/javascript; charset=utf-8"),
    "/lecteur_web.css": ("lecteur_web.css", "text/css; charset=utf-8"),
}
# Le moteur de lecture (foliate-js, MIT) et la table de recherche, recopiés de `assets/popups/lecteur/` (un test vérifie qu'ils sont
# IDENTIQUES). ⛔ Pas de pdf.js : la page d'un PDF garde `allow-scripts` à côté de `allow-same-origin`, ce qui, sur l'origine qui
# garde le jeton des notes, laisserait un PDF piégé le lire. Le PDF reste à lire sur le PC.
FICHIERS_DU_LECTEUR = ("recherche.js", "foliate/LICENSE", "foliate/vendor/zip.js", "foliate/vendor/fflate.js") + tuple(
    "foliate/%s.js" % n for n in ("comic-book", "epub", "epubcfi", "fb2", "fixed-layout", "footnotes", "mobi", "overlayer", "paginator",
                                  "progress", "search", "text-walker", "tts", "uri-template", "view"))
for _f in FICHIERS_DU_LECTEUR:
    PAGES_PWA["/lecteur/" + _f] = ("lecteur/" + _f, "text/plain; charset=utf-8" if _f.endswith("LICENSE") else "text/javascript; charset=utf-8")
CSP = ("default-src 'self'; img-src 'self' data: blob:; style-src 'self'; script-src 'self'; "
       "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
# La page de lecture ouvre des livres (contenu NON fiable) : leurs sections vivent dans des iframes `blob:` SANS scripts (patch de
# foliate, voir PATCHES.md) ; ici, en plus, `script-src 'self'` (jamais `blob:`) — un script qui s'y glisserait ne s'exécuterait pas.
# `style-src 'unsafe-inline'` est le prix du rendu : un livre porte ses styles. Rien ne sort : `connect-src 'self' blob:`.
CSP_LECTEUR = ("default-src 'self'; img-src 'self' data: blob:; font-src 'self' data: blob:; media-src 'self' blob:; "
               "style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' blob:; frame-src blob:; "
               "object-src 'none'; worker-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
VERROU = threading.Lock()


def _refuser_constante(nom):
    raise ValueError("constante JSON interdite : " + nom)


def _flottant_fini(texte):
    """`1e400` serait lu comme un flottant INFINI, que Python réécrit « Infinity » (du JSON invalide) à chaque échange."""
    valeur = float(texte)
    if valeur in (float("inf"), float("-inf")):
        raise ValueError("nombre trop grand : " + texte[:20])
    return valeur


def lire_json(octets):
    """Le JSON d'une requête ; ValueError pour tout ce que Rust/serde ne relirait pas (NaN, imbrication folle)."""
    try:
        return json.loads(octets.decode("utf-8"), parse_constant=_refuser_constante, parse_float=_flottant_fini)
    except (UnicodeDecodeError, RecursionError) as e:
        raise ValueError("json") from e


def canonique(donnees):
    # Même texte que `serde_json::Value::to_string` : clés triées, sans espace, Unicode brut.
    return json.dumps(donnees, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)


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


def objet_valide(v, genres=GENRES, donnees_max=4 * TEXTE_MAX):
    """`Objet::depuis_json` : renvoie l'objet nettoyé, ou None."""
    if not isinstance(v, dict):
        return None
    ident, cal = v.get("id"), v.get("calendrier", "")
    if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
        return None
    if not isinstance(cal, str) or not (cal == "" or ID_RE.fullmatch(cal)):
        return None
    genre, modifie = v.get("genre"), v.get("modifie")
    if genre not in genres or isinstance(modifie, bool) or not isinstance(modifie, int) or not 0 <= modifie <= ENTIER_MAX:
        return None
    donnees = v.get("donnees")
    try:
        if trop_profond(donnees) or taille_octets(donnees) > donnees_max:
            return None
    except (RecursionError, ValueError):
        return None
    if genre == "note" and not images_valides(donnees):
        return None
    if genre == "fichier" and not fichier_valide(donnees):
        return None
    if genre == "livre" and not livre_valide(ident, donnees):
        return None
    if genre == "annotation" and not annotation_valide(ident, donnees):
        return None
    supprime = v.get("supprime", False)
    if not isinstance(supprime, bool):
        supprime = False
    auteur = v.get("auteur", "")
    auteur = auteur[:60] if isinstance(auteur, str) else ""
    return {"id": ident, "genre": genre, "calendrier": cal, "donnees": donnees,
            "modifie": modifie, "supprime": supprime, "auteur": auteur}


def fichier_valide(donnees):
    """Un script, une configuration ou un dossier : `{famille, ref}` (+ `contenu` pour un fichier, `dossier: true` pour un dossier).
    Le serveur ne lit JAMAIS ce contenu comme du code ; il refuse seulement ce qui ne pourrait pas être un nom sûr."""
    if not isinstance(donnees, dict) or not set(donnees) <= {"famille", "ref", "contenu", "dossier"}:
        return False
    if donnees.get("famille") not in FICHIER_FAMILLES:
        return False
    ref = donnees.get("ref")
    if not isinstance(ref, str) or not 0 < len(ref) <= FICHIER_REF_MAX:
        return False
    segments = ref.split("/")
    if len(segments) > FICHIER_NIVEAUX_MAX or any(
            not seg or seg in (".", "..") or seg != seg.strip() or seg.endswith(".") or FICHIER_SEGMENT_INTERDIT.search(seg)
            for seg in segments):
        return False
    if donnees.get("dossier") is True:
        return "contenu" not in donnees
    return "dossier" not in donnees and isinstance(donnees.get("contenu"), str)


def id_de_livre(sha):
    """L'identifiant d'un objet `livre` : les 32 premiers signes de l'empreinte du fichier (celle que `lecteur.rs` calcule)."""
    return sha[:32]


def id_d_annotation(sha, aid):
    """L'identifiant d'un objet `annotation` : SHA-256 de « <empreinte du livre>:<identifiant de l'annotation> », 32 premiers signes."""
    return hashlib.sha256(("%s:%s" % (sha, aid)).encode("utf-8")).hexdigest()[:32]


def _texte_borne(donnees, cle, maximum):
    v = donnees.get(cle, "")
    return isinstance(v, str) and len(v) <= maximum


DOSSIER_NIVEAUX_MAX = 8   # comme `lecteur::PROFONDEUR_MAX`
DOSSIER_NOM_MAX = 80      # comme `lecteur::NOM_DOSSIER_MAX`


def dossier_de_livre_valide(chemin):
    """Le rangement d'un livre : la liste des NOMS de dossiers de la racine au dossier (liste vide : la racine). Les identifiants de
    dossier sont locaux à chaque PC, seuls les noms voyagent. Chaque nom doit être DÉJÀ épuré (ni espace aux bords, ni caractère de
    contrôle, ni « / ») : le client le recrée tel quel, et un nom que l'un réécrirait ferait rebondir la fiche entre deux PC."""
    if not isinstance(chemin, list) or len(chemin) > DOSSIER_NIVEAUX_MAX:
        return False
    for nom in chemin:
        if not isinstance(nom, str) or not 0 < len(nom) <= DOSSIER_NOM_MAX or nom != nom.strip() or "/" in nom:
            return False
        if any(ord(c) < 32 or 127 <= ord(c) < 160 for c in nom):
            return False
    return True


def livre_valide(ident, donnees):
    """La fiche d'un livre : jamais de CHEMIN (il ne quitte pas le PC), une extension de la liste, un identifiant dérivé de l'empreinte."""
    if not isinstance(donnees, dict) or not set(donnees) <= {"sha", "nom", "taille", "ext", "position", "fraction", "luMs", "dossier", "rangeMs"}:
        return False
    sha = donnees.get("sha")
    if not isinstance(sha, str) or not LIVRE_SHA_RE.fullmatch(sha) or ident != id_de_livre(sha):
        return False
    if not _texte_borne(donnees, "nom", 300) or not _texte_borne(donnees, "position", 2048):
        return False
    if "ext" in donnees and donnees["ext"] not in LIVRE_EXTENSIONS:
        return False
    if "dossier" in donnees and not dossier_de_livre_valide(donnees["dossier"]):
        return False
    for cle, haut in (("taille", LIVRE_FICHIER_MAX), ("luMs", ENTIER_MAX), ("rangeMs", ENTIER_MAX)):
        v = donnees.get(cle, 0)
        if isinstance(v, bool) or not isinstance(v, int) or not 0 <= v <= haut:
            return False
    f = donnees.get("fraction", 0)
    return not isinstance(f, bool) and isinstance(f, (int, float)) and 0 <= f <= 1


def annotation_valide(ident, donnees):
    """Un surlignage ou un signet d'un livre. Une suppression garde `livre`, `aid`, `genre`, `cfi` et vide le reste."""
    if not isinstance(donnees, dict) or not set(donnees) <= {"livre", "aid", "genre", "cfi", "couleur", "extrait", "note", "creeMs"}:
        return False
    sha, aid = donnees.get("livre"), donnees.get("aid")
    if not isinstance(sha, str) or not LIVRE_SHA_RE.fullmatch(sha) or not isinstance(aid, str) or not ANNOTATION_ID_RE.fullmatch(aid):
        return False
    if ident != id_d_annotation(sha, aid) or donnees.get("genre") not in ANNOTATION_GENRES:
        return False
    cfi = donnees.get("cfi")
    if not isinstance(cfi, str) or not 0 < len(cfi) <= 2048:
        return False
    if donnees.get("couleur", "") not in ANNOTATION_COULEURS + ("",):
        return False
    if not _texte_borne(donnees, "extrait", 600) or not _texte_borne(donnees, "note", 2000):
        return False
    cree = donnees.get("creeMs", 0)
    return not isinstance(cree, bool) and isinstance(cree, int) and 0 <= cree <= ENTIER_MAX


def images_valides(donnees):
    """Une note vivante porte au plus IMAGES_PAR_NOTE_MAX images `{file, width, height}` (clé absente = aucune).
    Une forme inattendue ferait échouer le chargement sur les PC : refusée ici, comme `Infinity`."""
    if not isinstance(donnees, dict) or "images" not in donnees:
        return True
    liste = donnees["images"]
    if not isinstance(liste, list) or len(liste) > IMAGES_PAR_NOTE_MAX:
        return False
    for e in liste:
        if not isinstance(e, dict) or set(e) != {"file", "width", "height"}:
            return False
        if not isinstance(e["file"], str) or not IMAGE_NOM_RE.fullmatch(e["file"]):
            return False
        for k in ("width", "height"):
            if isinstance(e[k], bool) or not isinstance(e[k], int) or not 1 <= e[k] <= 65535:
                return False
    return True


def trop_profond(valeur):
    """Plus de PROFONDEUR_MAX niveaux ? Itératif : un document hostile ne doit pas faire déborder la pile ici non plus."""
    pile = [(valeur, 1)]
    while pile:
        v, niveau = pile.pop()
        if isinstance(v, (dict, list)):
            if niveau > PROFONDEUR_MAX:
                return True
            pile.extend((x, niveau + 1) for x in (v.values() if isinstance(v, dict) else v))
    return False


def taille_octets(donnees):
    """La taille d'un objet en OCTETS UTF-8 (celle que Rust et l'appli web mesurent aussi) ; ValueError si impossible."""
    return len(canonique(donnees).encode("utf-8"))


def empreinte_valide(e):
    if (not isinstance(e, list) or len(e) != 4 or isinstance(e[0], bool) or not isinstance(e[0], int)
            or e[0] < 0 or not isinstance(e[1], str) or not isinstance(e[2], bool) or not isinstance(e[3], str)):
        return None
    return [e[0], e[1][:60], e[2], e[3][:16]]


class Base:
    def __init__(self, chemin):
        if not os.path.exists(chemin):  # créée en 0600 d'emblée (les notes y sont en clair)
            os.close(os.open(chemin, os.O_CREAT | os.O_WRONLY, 0o600))
        elif os.name != "nt":
            os.chmod(chemin, 0o600)  # une base d'avant les notes a pu être créée en 0644
        self.racine_des_livres = os.path.abspath(chemin) + ".livres"
        self.cx = sqlite3.connect(chemin, check_same_thread=False)
        self.cx.execute("CREATE TABLE IF NOT EXISTS objets (id TEXT PRIMARY KEY, json TEXT NOT NULL)")
        self.cx.execute("CREATE TABLE IF NOT EXISTS notes (proprietaire TEXT NOT NULL, id TEXT NOT NULL, "
                        "json TEXT NOT NULL, PRIMARY KEY (proprietaire, id))")
        self.cx.execute("CREATE TABLE IF NOT EXISTS fichiers (proprietaire TEXT NOT NULL, id TEXT NOT NULL, "
                        "json TEXT NOT NULL, PRIMARY KEY (proprietaire, id))")
        self.cx.execute("CREATE TABLE IF NOT EXISTS livres (proprietaire TEXT NOT NULL, id TEXT NOT NULL, "
                        "json TEXT NOT NULL, PRIMARY KEY (proprietaire, id))")
        self.cx.execute("CREATE TABLE IF NOT EXISTS utilisateurs (nom TEXT PRIMARY KEY, "
                        "empreinte TEXT NOT NULL UNIQUE, cree INTEGER NOT NULL)")
        self.cx.execute("CREATE TABLE IF NOT EXISTS images (proprietaire TEXT NOT NULL, nom TEXT NOT NULL, "
                        "octets BLOB NOT NULL, PRIMARY KEY (proprietaire, nom))")
        if "cree" not in {c[1] for c in self.cx.execute("PRAGMA table_info(images)")}:  # base d'avant le ramasse-miettes
            self.cx.execute("ALTER TABLE images ADD COLUMN cree INTEGER NOT NULL DEFAULT 0")
            self.cx.execute("UPDATE images SET cree = ?", (int(time.time()),))  # le délai de grâce part d'ici
        self.cx.commit()

    # --- images de notes : propres à UN compte, jamais dédupliquées entre comptes ---

    def images_manquantes(self, proprietaire, noms):
        if not noms:
            return []
        with VERROU:
            marques = ",".join("?" * len(noms))
            presentes = {n for (n,) in self.cx.execute(
                "SELECT nom FROM images WHERE proprietaire = ? AND nom IN (%s)" % marques, (proprietaire, *noms))}
        return [n for n in noms if n not in presentes]

    def ecrire_image(self, proprietaire, nom, octets):
        """True si posée (ou déjà là), False si le quota du compte serait dépassé. Un nom déjà posé ne change jamais."""
        with VERROU:
            if self.cx.execute("SELECT 1 FROM images WHERE proprietaire = ? AND nom = ?", (proprietaire, nom)).fetchone():
                return True
            total, nombre = self.cx.execute("SELECT COALESCE(SUM(LENGTH(octets)), 0), COUNT(*) FROM images WHERE proprietaire = ?",
                                            (proprietaire,)).fetchone()
            if total + len(octets) > IMAGES_OCTETS_MAX or nombre >= IMAGES_PAR_COMPTE_MAX:
                return False
            self.cx.execute("INSERT INTO images (proprietaire, nom, octets, cree) VALUES (?, ?, ?, ?)",
                            (proprietaire, nom, octets, int(time.time())))
            self.cx.commit()
            return True

    def ramasser_les_images(self, proprietaire, referencees, maintenant_s=None):
        """Efface les images de ce compte que `referencees` ne nomme pas ET plus vieilles que IMAGE_ORPHELINE_JOURS.
        ⛔ Appelé SOUS `VERROU` (depuis `traiter`) : ne le prend donc pas. Rend le nombre d'images effacées."""
        horizon = (int(time.time()) if maintenant_s is None else maintenant_s) - IMAGE_ORPHELINE_JOURS * 24 * 3600
        vieilles = [n for (n,) in self.cx.execute("SELECT nom FROM images WHERE proprietaire = ? AND cree < ?", (proprietaire, horizon))]
        orphelines = [(proprietaire, n) for n in vieilles if n not in referencees]
        if orphelines:
            self.cx.executemany("DELETE FROM images WHERE proprietaire = ? AND nom = ?", orphelines)
            self.cx.commit()
        return len(orphelines)

    def lire_image(self, proprietaire, nom):
        with VERROU:
            ligne = self.cx.execute("SELECT octets FROM images WHERE proprietaire = ? AND nom = ?", (proprietaire, nom)).fetchone()
        return bytes(ligne[0]) if ligne else None

    # --- fichiers des livres : sur le disque, nommés par leur empreinte SHA-256, propres à UN compte ---

    def dossier_des_livres(self, proprietaire):
        if not NOM_RE.fullmatch(proprietaire):
            raise ValueError("compte")
        return os.path.join(self.racine_des_livres, proprietaire)

    def chemin_du_livre(self, proprietaire, sha):
        if not LIVRE_SHA_RE.fullmatch(sha):
            raise ValueError("empreinte")
        return os.path.join(self.dossier_des_livres(proprietaire), sha)

    def livres_manquants(self, proprietaire, empreintes):
        return [e for e in empreintes if not os.path.isfile(self.chemin_du_livre(proprietaire, e))]

    def usage_des_livres(self, proprietaire):
        """(nombre de fichiers, octets) — les fichiers temporaires comptent : un envoi en cours occupe déjà la place."""
        dossier = self.dossier_des_livres(proprietaire)
        nombre = total = 0
        try:
            for nom in os.listdir(dossier):
                try:
                    total += os.path.getsize(os.path.join(dossier, nom))
                    nombre += 1
                except OSError:
                    pass
        except OSError:
            pass
        return nombre, total

    def ecrire_livre(self, proprietaire, sha, flux, longueur):
        """Reçoit `longueur` octets de `flux` PAR MORCEAUX, en vérifiant que leur SHA-256 est `sha`. Rend "ok", "quota",
        "empreinte" (le contenu n'est pas celui annoncé) ou "incomplet". ⛔ Jamais plus de LIVRE_MORCEAU en mémoire."""
        final = self.chemin_du_livre(proprietaire, sha)
        if os.path.isfile(final):
            return "ok"  # déjà là : le contenu est fixé par son nom
        dossier = os.path.dirname(final)
        os.makedirs(dossier, mode=0o700, exist_ok=True)
        nombre, total = self.usage_des_livres(proprietaire)
        if nombre >= LIVRES_FICHIERS_MAX or total + longueur > LIVRES_DISQUE_MAX:
            return "quota"
        temporaire = os.path.join(dossier, ".tmp-" + secrets.token_hex(8))
        resultat = "incomplet"
        try:
            empreinte = hashlib.sha256()
            restant = longueur
            with open(temporaire, "wb") as f:
                while restant > 0:
                    morceau = flux.read(min(LIVRE_MORCEAU, restant))
                    if not morceau:
                        break
                    empreinte.update(morceau)
                    f.write(morceau)
                    restant -= len(morceau)
            if restant == 0:
                resultat = "ok" if empreinte.hexdigest() == sha else "empreinte"
            if resultat == "ok":
                os.replace(temporaire, final)
        finally:
            if os.path.exists(temporaire):
                os.remove(temporaire)
        return resultat

    def ramasser_les_livres(self, proprietaire, referencees, maintenant_s=None):
        """Efface les fichiers de ce compte que `referencees` (les empreintes des fiches VIVANTES) ne nomme pas ET plus vieux que
        LIVRE_ORPHELIN_JOURS ; les restes d'envois interrompus (`.tmp-…`) partent après un jour."""
        maintenant = time.time() if maintenant_s is None else maintenant_s
        dossier = self.dossier_des_livres(proprietaire)
        efface = 0
        try:
            noms = os.listdir(dossier)
        except OSError:
            return 0
        for nom in noms:
            chemin = os.path.join(dossier, nom)
            try:
                age = maintenant - os.path.getmtime(chemin)
                if nom.startswith(".tmp-"):
                    vieux = age > 24 * 3600
                else:
                    vieux = nom not in referencees and age > LIVRE_ORPHELIN_JOURS * 24 * 3600
                if vieux:
                    os.remove(chemin)
                    efface += 1
            except OSError:
                pass
        return efface

    def tous(self, proprietaire=None, espace="notes"):
        """L'agenda partagé (proprietaire None) ou les SEULS objets de ce propriétaire dans cet espace (notes, fichiers)."""
        if proprietaire is None:
            lignes = self.cx.execute("SELECT id, json FROM objets")
        else:
            lignes = self.cx.execute("SELECT id, json FROM %s WHERE proprietaire = ?" % ESPACES[espace], (proprietaire,))
        return {i: json.loads(j) for i, j in lignes}

    def ecrire(self, objets, proprietaire=None, espace="notes"):
        if proprietaire is None:
            self.cx.executemany("INSERT OR REPLACE INTO objets (id, json) VALUES (?, ?)",
                                [(o["id"], json.dumps(o, ensure_ascii=False)) for o in objets])
        else:
            self.cx.executemany("INSERT OR REPLACE INTO %s (proprietaire, id, json) VALUES (?, ?, ?)" % ESPACES[espace],
                                [(proprietaire, o["id"], json.dumps(o, ensure_ascii=False)) for o in objets])
        self.cx.commit()

    def effacer(self, ids, proprietaire, espace="notes"):
        """Efface physiquement ces objets de ce propriétaire (les pierres tombales trop vieilles)."""
        self.cx.executemany("DELETE FROM %s WHERE proprietaire = ? AND id = ?" % ESPACES[espace], [(proprietaire, i) for i in ids])
        self.cx.commit()

    # --- comptes : on ne garde QUE l'empreinte SHA-256 du jeton (aléatoire, donc sans sel) ---

    @staticmethod
    def _empreinte_du_jeton(jeton):
        return hashlib.sha256(jeton.encode("utf-8")).hexdigest()

    def ajouter_utilisateur(self, nom):
        """Crée le compte et renvoie son jeton (affiché UNE fois, jamais relisible)."""
        if not isinstance(nom, str) or not NOM_RE.fullmatch(nom):
            raise ValueError("nom")
        jeton = secrets.token_urlsafe(32)
        with VERROU:
            if (self.cx.execute("SELECT 1 FROM notes WHERE proprietaire = ? LIMIT 1", (nom,)).fetchone()
                    or self.cx.execute("SELECT 1 FROM fichiers WHERE proprietaire = ? LIMIT 1", (nom,)).fetchone()
                    or self.cx.execute("SELECT 1 FROM livres WHERE proprietaire = ? LIMIT 1", (nom,)).fetchone()
                    or os.path.isdir(self.dossier_des_livres(nom))):
                raise ValueError("des notes de ce nom existent encore : purgez-les d'abord")
            try:
                self.cx.execute("INSERT INTO utilisateurs (nom, empreinte, cree) VALUES (?, ?, ?)",
                                (nom, self._empreinte_du_jeton(jeton), int(time.time())))
            except sqlite3.IntegrityError:
                raise ValueError("existe déjà") from None
            self.cx.commit()
        return jeton

    def renouveler_utilisateur(self, nom):
        jeton = secrets.token_urlsafe(32)
        with VERROU:
            cur = self.cx.execute("UPDATE utilisateurs SET empreinte = ? WHERE nom = ?",
                                  (self._empreinte_du_jeton(jeton), nom))
            self.cx.commit()
            if cur.rowcount != 1:
                raise ValueError("inconnu")
        return jeton

    def revoquer_utilisateur(self, nom):
        """Coupe l'accès ; les notes restent (voir purger_notes)."""
        with VERROU:
            cur = self.cx.execute("DELETE FROM utilisateurs WHERE nom = ?", (nom,))
            self.cx.commit()
            return cur.rowcount == 1

    def purger_notes(self, nom):
        with VERROU:
            cur = self.cx.execute("DELETE FROM notes WHERE proprietaire = ?", (nom,))
            self.cx.execute("DELETE FROM images WHERE proprietaire = ?", (nom,))
            self.cx.execute("DELETE FROM fichiers WHERE proprietaire = ?", (nom,))
            self.cx.execute("DELETE FROM livres WHERE proprietaire = ?", (nom,))
            self.cx.commit()
            if NOM_RE.fullmatch(nom):
                shutil.rmtree(self.dossier_des_livres(nom), ignore_errors=True)
            return cur.rowcount

    def lister_utilisateurs(self):
        with VERROU:
            return [(nom, cree, n) for nom, cree, n in self.cx.execute(
                "SELECT u.nom, u.cree, (SELECT COUNT(*) FROM notes WHERE proprietaire = u.nom) "
                "FROM utilisateurs u ORDER BY u.nom")]

    def proprietaire_du_jeton(self, jeton):
        """Le nom du compte, ou None. C'est la SEULE source d'identité des routes de notes."""
        if not isinstance(jeton, str) or len(jeton) < JETON_MIN:
            return None
        with VERROU:
            ligne = self.cx.execute("SELECT nom FROM utilisateurs WHERE empreinte = ?",
                                    (self._empreinte_du_jeton(jeton),)).fetchone()
        return ligne[0] if ligne else None


DERNIER_RAMASSAGE = {}


def ramasser_si_l_heure(base, proprietaire, existants, maintenant_ms=None):
    """Au plus une fois par RAMASSAGE_PERIODE_S et par compte : efface les images que plus aucune note vivante ne nomme."""
    maintenant = time.time() if maintenant_ms is None else maintenant_ms / 1000
    if maintenant - DERNIER_RAMASSAGE.get(proprietaire, 0) < RAMASSAGE_PERIODE_S:
        return
    DERNIER_RAMASSAGE[proprietaire] = maintenant
    referencees = {i["file"] for o in existants.values() if not o["supprime"] for i in o["donnees"].get("images", [])
                   if isinstance(i, dict) and isinstance(i.get("file"), str)}
    base.ramasser_les_images(proprietaire, referencees, int(maintenant))


DERNIER_RAMASSAGE_LIVRES = {}


def ramasser_les_livres_si_l_heure(base, proprietaire, existants, maintenant_ms=None):
    """Au plus une fois par heure et par compte : efface les fichiers que plus aucune fiche de livre vivante ne nomme."""
    maintenant = time.time() if maintenant_ms is None else maintenant_ms / 1000
    if maintenant - DERNIER_RAMASSAGE_LIVRES.get(proprietaire, 0) < RAMASSAGE_PERIODE_S:
        return
    DERNIER_RAMASSAGE_LIVRES[proprietaire] = maintenant
    referencees = {o["donnees"].get("sha") for o in existants.values() if o["genre"] == "livre" and not o["supprime"]}
    base.ramasser_les_livres(proprietaire, referencees, maintenant)


def traiter(base, requete, proprietaire=None, genres=GENRES, maintenant_ms=None, espace="notes"):
    """`agenda_echange::traiter` : renvoie la réponse, ou lève ValueError (rien n'est modifié).

    `proprietaire` None = l'agenda partagé ; sinon les notes de CE compte, et rien d'autre.
    Les pierres tombales de ce compte plus vieilles que TOMBE_JOURS sont purgées (jamais celles de l'agenda partagé)."""
    limites = limites_de(espace)
    if limites is None:
        raise ValueError("espace")
    donnees_max = 4 * TEXTE_MAX if proprietaire is None else limites["donnees_max"]
    objets_max = limites["objets_max"]
    octets_plafond = limites["octets_max"]
    if not isinstance(requete, dict):
        raise ValueError("requete")
    poussés = requete.get("objets")
    if not isinstance(poussés, list) or len(poussés) > OBJETS_MAX:
        raise ValueError("objets")
    nets = []
    for brut in poussés:
        o = objet_valide(brut, genres, donnees_max)
        if o is None:
            raise ValueError("objets")
        nets.append(o)
    familles = requete.get("familles")
    if familles is not None:
        # Un client qui ne veut qu'une partie des fichiers (la page web des flux : pas les scripts) le dit ; sans effet ailleurs.
        if (espace != "fichiers" or not isinstance(familles, list) or not 0 < len(familles) <= len(FICHIER_FAMILLES)
                or not all(f in FICHIER_FAMILLES for f in familles)):
            raise ValueError("familles")
    def visible(o):
        return familles is None or o["donnees"].get("famille") in familles
    resume = requete.get("resume")
    lues = None
    if resume is not None:
        if not isinstance(resume, dict) or len(resume) > OBJETS_MAX:
            raise ValueError("resume")
        lues = {}
        for ident, e in resume.items():
            e = empreinte_valide(e)
            if not ID_RE.fullmatch(ident) or e is None:
                raise ValueError("resume")
            lues[ident] = e

    with VERROU:
        existants = base.tous(proprietaire, espace)
        avant = len(existants)
        octets_avant = sum(taille_octets(o["donnees"]) for o in existants.values()) if proprietaire is not None and nets else 0
        a_ecrire = []
        for o in nets:
            local = existants.get(o["id"])
            if local is None or cle_d_ordre(o) > cle_d_ordre(local):
                existants[o["id"]] = o
                a_ecrire.append(o)
        a_purger = []
        if proprietaire is not None:
            horizon = (int(time.time() * 1000) if maintenant_ms is None else maintenant_ms) - TOMBE_JOURS * JOUR_MS
            a_purger = [i for i, o in existants.items() if o["supprime"] and o["modifie"] < horizon]
            for ident in a_purger:
                del existants[ident]
            if len(existants) > max(avant, objets_max):
                raise ValueError("quota")
            if nets:
                octets = sum(taille_octets(o["donnees"]) for o in existants.values())
                if octets > octets_plafond and octets > octets_avant:
                    raise ValueError("quota")
        # Rien n'est écrit avant d'avoir tout vérifié : une requête refusée ne purge rien non plus.
        a_ecrire = [o for o in a_ecrire if o["id"] in existants]
        if a_ecrire:
            base.ecrire(a_ecrire, proprietaire, espace)
        if a_purger:
            base.effacer(a_purger, proprietaire, espace)
        # ⛔ SEULS les objets de NOTES nomment des images : sur un autre espace, `referencees` serait vide et le ramasse-miettes
        # effacerait toutes les images de notes de plus de 7 jours.
        if proprietaire is not None and limites["ramasse_images"]:
            ramasser_si_l_heure(base, proprietaire, existants, maintenant_ms)
        if proprietaire is not None and espace == "livres":
            ramasser_les_livres_si_l_heure(base, proprietaire, existants, maintenant_ms)
        if lues is None:
            return {"objets": [], "voulus": []}
        a_envoyer, voulus = [], []
        for ident, du_client in lues.items():
            local = existants.get(ident)
            if local is None:
                voulus.append(ident)
                continue
            if not visible(local):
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
            if ident not in lues and visible(local):
                a_envoyer.append(local)
        return {"objets": a_envoyer[:OBJETS_MAX], "voulus": voulus[:OBJETS_MAX]}


class ServeurBorne(ThreadingHTTPServer):
    """Un fil par connexion, mais au plus MAX_CONNEXIONS à la fois (sinon : refus immédiat)."""

    daemon_threads = True

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self._places = threading.BoundedSemaphore(MAX_CONNEXIONS)
        self.transferts_de_livres = threading.BoundedSemaphore(2)  # des fichiers de centaines de Mo : jamais plus de 2 à la fois
        self.envois_d_images = threading.BoundedSemaphore(2)  # IMAGE_MAX en mémoire : jamais plus de 2 à la fois

    def process_request(self, request, client_address):
        if not self._places.acquire(blocking=False):
            self.close_request(request)
            return
        super().process_request(request, client_address)

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self._places.release()


def fabriquer_le_gestionnaire(base, jeton, dossier_pwa=None):
    class Gestionnaire(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"  # Connection: close
        timeout = 15

        def log_message(self, fmt, *args):
            sys.stderr.write("%s %s\n" % (self.address_string(), fmt % args))

        def repondre(self, code, corps):
            octets = json.dumps(corps, ensure_ascii=False, allow_nan=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(octets)))
            self.end_headers()
            self.wfile.write(octets)

        def jeton_presente(self):
            fourni = self.headers.get("Authorization", "")
            return fourni[len("Bearer "):] if fourni.startswith("Bearer ") else ""

        def refuser_le_jeton(self):
            self.vider_un_petit_corps()
            self.repondre(401, {"erreur": "jeton"})

        def vider_un_petit_corps(self):
            """Lit (sans le garder) un corps modeste avant de refuser : répondre en laissant des octets
            non lus fait recevoir au client une réinitialisation de connexion à la place du 401."""
            try:
                longueur = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                return
            if 0 < longueur <= 64 * 1024:
                self.rfile.read(longueur)

        def lire_le_corps(self):
            """Le JSON de la requête, ou None après avoir répondu l'erreur."""
            if self.headers.get("Transfer-Encoding"):
                self.repondre(400, {"erreur": "chunked"})
                return None
            try:
                longueur = int(self.headers.get("Content-Length", ""))
            except ValueError:
                self.repondre(411, {"erreur": "longueur"})
                return None
            if longueur < 0 or longueur > CORPS_MAX:
                self.repondre(413, {"erreur": "taille"})
                return None
            try:
                return lire_json(self.rfile.read(longueur))
            except ValueError:
                self.repondre(400, {"erreur": "json"})
                return None

        def do_POST(self):
            if self.path == "/v1/echanger":  # l'agenda partagé : jeton de GROUPE
                attendu = "Bearer " + jeton
                fourni = self.headers.get("Authorization", "")
                if not hmac.compare_digest(fourni.encode("utf-8"), attendu.encode("utf-8")):
                    return self.refuser_le_jeton()
                proprietaire, genres = None, GENRES
                espace = "notes"
            elif self.path == "/v1/notes/echanger":  # notes privées : jeton PERSONNEL, jamais celui du groupe
                proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
                if proprietaire is None:
                    return self.refuser_le_jeton()
                genres = GENRES_NOTES
                espace = "notes"
            elif self.path == "/v1/fichiers/echanger":  # scripts + remappages : jeton PERSONNEL, espace à part
                proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
                if proprietaire is None:
                    return self.refuser_le_jeton()
                genres = GENRES_FICHIERS
                espace = "fichiers"
            elif self.path == "/v1/livres/echanger":  # fiches et annotations des livres : jeton PERSONNEL, espace à part
                proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
                if proprietaire is None:
                    return self.refuser_le_jeton()
                genres = GENRES_LIVRES
                espace = "livres"
            elif self.path == "/v1/livres/manquants":  # lesquels de ces fichiers le serveur n'a-t-il pas ?
                proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
                if proprietaire is None:
                    return self.refuser_le_jeton()
                requete = self.lire_le_corps()
                if requete is None:
                    return
                liste = requete.get("empreintes") if isinstance(requete, dict) else None
                if (not isinstance(liste, list) or len(liste) > LIVRES_MANQUANTS_MAX
                        or not all(isinstance(e, str) and LIVRE_SHA_RE.fullmatch(e) for e in liste)):
                    return self.repondre(400, {"erreur": "empreintes"})
                return self.repondre(200, {"manquants": base.livres_manquants(proprietaire, liste)})
            elif self.path == "/v1/notes/images/manquantes":  # lesquelles de ces images le serveur n'a-t-il pas ?
                proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
                if proprietaire is None:
                    return self.refuser_le_jeton()
                requete = self.lire_le_corps()
                noms = requete.get("fichiers") if isinstance(requete, dict) else None
                if requete is None:
                    return
                if (not isinstance(noms, list) or len(noms) > IMAGES_DEMANDE_MAX
                        or not all(isinstance(n, str) and IMAGE_NOM_RE.fullmatch(n) for n in noms)):
                    return self.repondre(400, {"erreur": "fichiers"})
                return self.repondre(200, {"manquantes": base.images_manquantes(proprietaire, noms)})
            else:
                return self.repondre(404, {"erreur": "chemin"})
            requete = self.lire_le_corps()
            if requete is None:
                return
            try:
                reponse = traiter(base, requete, proprietaire, genres, espace=espace)
            except ValueError as e:
                return self.repondre(400, {"erreur": str(e) or "json"})
            self.repondre(200, reponse)

        def nom_d_image(self, chemin):
            prefixe = "/v1/notes/images/"
            nom = chemin[len(prefixe):] if chemin.startswith(prefixe) else ""
            return nom if IMAGE_NOM_RE.fullmatch(nom) else None

        def sha_de_livre(self, chemin):
            prefixe = "/v1/livres/fichier/"
            sha = chemin[len(prefixe):] if chemin.startswith(prefixe) else ""
            return sha if LIVRE_SHA_RE.fullmatch(sha) else None

        def recevoir_un_livre(self, sha):
            proprietaire = base.proprietaire_du_jeton(self.jeton_presente())  # ⛔ AVANT de lire le moindre octet du corps
            if proprietaire is None:
                return self.refuser_le_jeton()
            try:
                longueur = int(self.headers.get("Content-Length", ""))
            except ValueError:
                return self.repondre(411, {"erreur": "longueur"})
            if self.headers.get("Transfer-Encoding") or not 0 < longueur <= LIVRE_FICHIER_MAX:
                return self.repondre(413, {"erreur": "taille"})
            if not self.server.transferts_de_livres.acquire(blocking=False):
                return self.repondre(503, {"erreur": "occupe"})
            try:
                resultat = base.ecrire_livre(proprietaire, sha, self.rfile, longueur)
            finally:
                self.server.transferts_de_livres.release()
            if resultat == "ok":
                return self.repondre(200, {"ok": True})
            if resultat == "quota":
                return self.repondre(507, {"erreur": "quota"})
            self.close_connection = True  # le corps n'a pas été lu en entier : la connexion ne se réutilise pas
            self.repondre(400, {"erreur": resultat})

        def servir_un_livre(self, sha):
            proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
            if proprietaire is None:
                return self.repondre(401, {"erreur": "jeton"})
            if not self.server.transferts_de_livres.acquire(blocking=False):
                return self.repondre(503, {"erreur": "occupe"})
            try:
                try:
                    f = open(base.chemin_du_livre(proprietaire, sha), "rb")
                except OSError:
                    return self.repondre(404, {"erreur": "absent"})
                with f:
                    self.send_response(200)
                    self.send_header("Content-Type", "application/octet-stream")
                    self.send_header("Content-Length", str(os.fstat(f.fileno()).st_size))
                    self.send_header("Cache-Control", "private, no-store")
                    self.send_header("X-Content-Type-Options", "nosniff")
                    self.end_headers()
                    while True:
                        morceau = f.read(LIVRE_MORCEAU)
                        if not morceau:
                            break
                        self.wfile.write(morceau)
            finally:
                self.server.transferts_de_livres.release()

        def do_PUT(self):
            sha = self.sha_de_livre(self.path)
            if sha is not None:
                return self.recevoir_un_livre(sha)
            nom = self.nom_d_image(self.path)
            if nom is None:
                return self.repondre(404, {"erreur": "chemin"})
            proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
            if proprietaire is None:
                return self.refuser_le_jeton()
            try:
                longueur = int(self.headers.get("Content-Length", ""))
            except ValueError:
                return self.repondre(411, {"erreur": "longueur"})
            if self.headers.get("Transfer-Encoding") or not len(PNG_SIGNATURE) < longueur <= IMAGE_MAX:
                return self.repondre(413, {"erreur": "taille"})
            if not self.server.envois_d_images.acquire(blocking=False):
                return self.repondre(503, {"erreur": "occupe"})
            try:
                octets = self.rfile.read(longueur)
            finally:
                self.server.envois_d_images.release()
            if len(octets) != longueur or not octets.startswith(PNG_SIGNATURE):
                return self.repondre(400, {"erreur": "png"})
            if not base.ecrire_image(proprietaire, nom, octets):
                return self.repondre(507, {"erreur": "quota"})
            self.repondre(200, {"ok": True})

        def servir_une_image(self, nom):
            proprietaire = base.proprietaire_du_jeton(self.jeton_presente())
            if proprietaire is None:
                return self.repondre(401, {"erreur": "jeton"})
            if not self.server.envois_d_images.acquire(blocking=False):  # même plafond que PUT : 12 Mo en mémoire par lecture
                return self.repondre(503, {"erreur": "occupe"})
            try:
                octets = base.lire_image(proprietaire, nom)
            finally:
                self.server.envois_d_images.release()
            if octets is None:
                return self.repondre(404, {"erreur": "absente"})
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.send_header("Content-Length", str(len(octets)))
            self.send_header("Cache-Control", "private, no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            self.wfile.write(octets)

        def servir_la_pwa(self, chemin):
            nom, genre, *autres = PAGES_PWA[chemin]
            try:
                with open(os.path.join(dossier_pwa, nom), "rb") as f:
                    octets = f.read()
            except OSError:
                return self.repondre(404, {"erreur": "absent"})
            self.send_response(200)
            self.send_header("Content-Type", genre)
            self.send_header("Content-Length", str(len(octets)))
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Content-Security-Policy", CSP_LECTEUR if autres and autres[0] == "lecteur" else CSP)
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            self.end_headers()
            self.wfile.write(octets)

        def do_GET(self):
            chemin = self.path.split("?", 1)[0].split("#", 1)[0]
            sha = self.sha_de_livre(chemin)
            if sha is not None:
                return self.servir_un_livre(sha)
            nom_image = self.nom_d_image(chemin)
            if nom_image is not None:
                return self.servir_une_image(nom_image)
            if dossier_pwa and chemin in PAGES_PWA:
                return self.servir_la_pwa(chemin)
            self.repondre(200 if chemin == "/v1/sante" else 404, {"ok": True})

    return Gestionnaire


def _hote_valide(hote):
    hote = (hote or "").strip().lower()
    if not HOTE_RE.fullmatch(hote):
        raise ValueError("hote")
    return hote


def code_d_invitation(jeton, cible):
    """Le code `NDNT1.…` que NeuraDesk lit (`notes_sync.rs`) : base64 URL sans remplissage de {jeton, cible}.

    Le code contient le jeton PERSONNEL : à donner à UNE personne, jamais au groupe."""
    cible = (cible or "").strip().lower()
    hote, _, port = cible.rpartition(":")
    if not port.isdigit() or not 1024 <= int(port) <= 65535:
        raise ValueError("cible")
    cible = "%s:%s" % (_hote_valide(hote), int(port))
    corps = json.dumps({"jeton": jeton, "cible": cible}, separators=(",", ":"))
    return "NDNT1." + base64.urlsafe_b64encode(corps.encode("utf-8")).rstrip(b"=").decode("ascii")


def lien_d_invitation(jeton, hote, port=PORT_PAR_DEFAUT):
    """Le lien du téléphone : le code reste après le `#`, donc n'est jamais envoyé au serveur."""
    hote = _hote_valide(hote)
    return "https://%s/#%s" % (hote, code_d_invitation(jeton, "%s:%d" % (hote, port)))


def administrer(argv):
    """`serveur_agenda.py utilisateur [--base B] ajouter|lister|revoquer|renouveler|purger [nom]`."""
    p = argparse.ArgumentParser(prog="serveur_agenda.py utilisateur")
    p.add_argument("--base", default="agenda.sqlite3")
    p.add_argument("--hote", help="nom MagicDNS du serveur : fabrique le code NeuraDesk et le lien du téléphone")
    p.add_argument("--port", type=int, default=PORT_PAR_DEFAUT)
    p.add_argument("action", choices=("ajouter", "lister", "revoquer", "renouveler", "purger"))
    p.add_argument("nom", nargs="?")
    a = p.parse_args(argv)
    if a.action != "lister" and not a.nom:
        p.error("le nom est obligatoire")
    if a.hote:  # AVANT de créer le compte : un échec après coup ferait perdre le jeton, affiché une seule fois
        try:
            code_d_invitation("x" * JETON_MIN, "%s:%d" % (a.hote, a.port))
        except ValueError:
            p.error("--hote ou --port invalide (un nom comme serveur.exemple.ts.net, sans http://, port 1024 ou plus)")
    base = Base(a.base)
    try:
        if a.action == "lister":
            for nom, cree, notes in base.lister_utilisateurs():
                print("%s\tcréé %s\t%d note(s)" % (nom, time.strftime("%Y-%m-%d", time.localtime(cree)), notes))
        elif a.action in ("ajouter", "renouveler"):
            jeton = base.ajouter_utilisateur(a.nom) if a.action == "ajouter" else base.renouveler_utilisateur(a.nom)
            print("Jeton de %s (affiché UNE seule fois, ne le collez nulle part) :\n%s" % (a.nom, jeton))
            if a.hote:
                print("\nCode pour NeuraDesk (panneau Notes, bouton Rejoindre) :\n%s" % code_d_invitation(jeton, "%s:%d" % (a.hote, a.port)))
                print("\nLien pour le téléphone :\n%s" % lien_d_invitation(jeton, a.hote, a.port))
        elif a.action == "revoquer":
            print("accès coupé (notes conservées)" if base.revoquer_utilisateur(a.nom) else "inconnu")
        else:
            print("%d note(s) effacée(s)" % base.purger_notes(a.nom))
    except ValueError as e:
        sys.exit("refusé : %s" % e)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "utilisateur":
        return administrer(sys.argv[2:])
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
    ServeurBorne((a.ecoute, a.port), fabriquer_le_gestionnaire(base, jeton, dossier_pwa)).serve_forever()


if __name__ == "__main__":
    main()
