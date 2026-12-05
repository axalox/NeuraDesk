"""Synchronise `batterie-hub/` avec le depot amont ferloom/Wireless-Device-Battery-Monitor.

    python tools/batterie_hub_sync.py --check          # compare le SHA epingle a HEAD (rien n'est ecrit)
    python tools/batterie_hub_sync.py --sync [SHA]     # recopie la fermeture des fichiers depuis SHA (defaut : HEAD)

Regles (voir batterie-hub/README.md) :
* Les fichiers amont sont copies TELS QUELS : aucune modification locale. Toute adaptation
  vit dans `batterie-hub/src/lib.rs`, `src/bin/` et `build.rs`, que ce script NE touche PAS.
* Le script calcule la fermeture des `crate::module` a partir des pilotes + `device`, `hid`
  et `util`, donc un nouveau module amont necessaire est copie sans qu'on y pense.
* Le SHA epingle est dans `batterie-hub/UPSTREAM`.
"""
import io
import json
import re
import shutil
import sys
import urllib.request
import zipfile
from pathlib import Path

DEPOT = "ferloom/Wireless-Device-Battery-Monitor"
RACINE = Path(__file__).resolve().parent.parent / "batterie-hub"
UPSTREAM = RACINE / "UPSTREAM"
# Les fichiers a nous : jamais ecrases.
A_NOUS = {"src/lib.rs"}
GRAINES = ["device", "hid", "util", "i18n", "ble", "history", "install", "report", "audio"]
# Fichiers hors `src/` que l'amont lit a la compilation (include_str!, build.rs).
HORS_SRC = ["LICENSE", "VERSION", "release-signing.pub", "res/file_version.rs"]
HORS_SRC_DOSSIERS = ["lang"]


def telecharger(url):
    requete = urllib.request.Request(url, headers={"User-Agent": "neuradesk-batterie-hub-sync"})
    with urllib.request.urlopen(requete, timeout=60) as reponse:
        return reponse.read()


def sha_amont():
    return json.loads(telecharger(f"https://api.github.com/repos/{DEPOT}/commits/HEAD"))["sha"]


def sha_epingle():
    return UPSTREAM.read_text(encoding="utf-8").split()[0] if UPSTREAM.exists() else None


def verifier():
    epingle = sha_epingle()
    tete = sha_amont()
    print(f"epingle : {epingle}\namont   : {tete}")
    if epingle == tete:
        print("A JOUR.")
        return
    comparaison = json.loads(telecharger(f"https://api.github.com/repos/{DEPOT}/compare/{epingle}...{tete}"))
    fichiers = comparaison.get("files", [])
    utiles = [f["filename"] for f in fichiers if f["filename"].startswith(("src/drivers/", "src/hid", "src/device", "src/util", "src/i18n", "src/ble", "lang/"))]
    print(f"{comparaison.get('total_commits')} commit(s), {len(fichiers)} fichier(s) change(s), dont {len(utiles)} concernant les pilotes / le coeur :")
    for nom in utiles[:60]:
        print("  ", nom)
    print("Pour appliquer : python tools/batterie_hub_sync.py --sync")


def fermeture(textes):
    modules = {p[4:-3] for p in textes if re.fullmatch(r"src/[^/]+\.rs", p)}

    def dependances(module):
        texte = textes.get(f"src/{module}.rs", "")
        return {m for m in re.findall(r"crate::([a-z_0-9]+)", texte) if m in modules and m != module}

    vus, pile = set(), list(GRAINES)
    # Les pilotes aussi dependent de modules du coeur.
    for chemin, texte in textes.items():
        if chemin.startswith("src/drivers/"):
            pile += [m for m in re.findall(r"crate::([a-z_0-9]+)", texte) if m in modules]
    while pile:
        module = pile.pop()
        if module in vus:
            continue
        vus.add(module)
        pile += list(dependances(module))
    return sorted(vus)


def synchroniser(sha):
    archive = zipfile.ZipFile(io.BytesIO(telecharger(f"https://codeload.github.com/{DEPOT}/zip/{sha}")))
    prefixe = archive.namelist()[0].split("/")[0] + "/"
    textes, octets = {}, {}
    for nom in archive.namelist():
        relatif = nom[len(prefixe):]
        if not relatif or nom.endswith("/"):
            continue
        octets[relatif] = archive.read(nom)
        if relatif.endswith(".rs") and relatif.startswith("src/"):
            textes[relatif] = octets[relatif].decode("utf-8", "replace")
    modules = fermeture(textes)
    print("fermeture :", ", ".join(modules))
    retenus = [f"src/{m}.rs" for m in modules] + [p for p in textes if p.startswith("src/drivers/")]
    retenus += [p for p in HORS_SRC if p in octets]
    retenus += [p for p in octets if p.split("/")[0] in HORS_SRC_DOSSIERS]
    # Ecrire a cote puis remplacer : OneDrive verrouille parfois la destination. On ne fait JAMAIS
    # `rmtree` (un dossier peut refuser d'etre supprime, WinError 5, et laisser un etat a moitie vide) :
    # on ecrase fichier par fichier, puis on retire un par un ceux que l'amont n'a plus.
    for relatif in retenus:
        if relatif in A_NOUS:
            continue
        cible = RACINE / relatif
        cible.parent.mkdir(parents=True, exist_ok=True)
        neuf = cible.with_name(cible.name + ".neuf")
        neuf.write_bytes(octets[relatif])
        neuf.replace(cible)
    # Ce que l'amont n'a plus (un pilote retire, un module sorti de la fermeture) disparait aussi.
    a_garder = set(retenus) | A_NOUS | {"src/bin/neuradesk-batterie.rs"}
    for dossier in ("src", "lang"):
        for existant in (RACINE / dossier).rglob("*"):
            relatif = existant.relative_to(RACINE).as_posix()
            if existant.is_file() and relatif not in a_garder and not relatif.startswith("src/bin/"):
                existant.unlink()
    UPSTREAM.write_text(f"{sha}\nhttps://github.com/{DEPOT}\n", encoding="utf-8")
    print(f"{len(retenus)} fichiers copies, SHA epingle = {sha}")


def main():
    arguments = sys.argv[1:]
    if not arguments or arguments[0] not in ("--check", "--sync"):
        print(__doc__)
        sys.exit(2)
    if arguments[0] == "--check":
        verifier()
    else:
        synchroniser(arguments[1] if len(arguments) > 1 else sha_amont())


if __name__ == "__main__":
    main()
