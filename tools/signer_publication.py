"""Signe une publication de NeuraDesk (voir docs/plans/mises-a-jour.md).

L'application refuse toute archive dont le manifeste n'est pas signe par la cle dont la moitie
PUBLIQUE est dans src/win32/maj_signature.rs. La moitie PRIVEE vit hors du depot et hors de
OneDrive, et n'est jamais affichee.

    py tools/signer_publication.py creer-cle --cle C:/ndwork/cles/neuradesk-publication.pem
    py tools/signer_publication.py signer --cle ... --version portable-AAAA-MM-JJ --zip ... --sortie DOSSIER
    py tools/signer_publication.py verifier --version portable-AAAA-MM-JJ --zip ... --sortie DOSSIER

Signature : ECDSA P-256 sur le SHA-256 du manifeste, `r || s` (64 octets) en hexadecimal.
"""

import argparse
import getpass
import hashlib
import os
import re
import subprocess
import sys
from pathlib import Path

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature, encode_dss_signature

DEPOT = Path(__file__).resolve().parent.parent
SOURCE_RUST = DEPOT / "src" / "win32" / "maj_signature.rs"
ARCHIVE = "NeuraDesk-portable.zip"
MANIFESTE = "NeuraDesk-portable.manifeste"
SIGNATURE = MANIFESTE + ".sig"
VERSION = re.compile(r"portable-\d{4}-\d{2}-\d{2}[0-9a-zA-Z]*")


def publique_en_hexa(cle):
    """X || Y, sans l'octet 0x04 des points non compresses : ce qu'attend BCrypt."""
    point = cle.public_bytes(serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)
    return point[1:].hex()


def publique_embarquee():
    trouve = re.search(r'CLE_PUBLIQUE_HEX: &str =\s*"([0-9a-f]{128})"', SOURCE_RUST.read_text(encoding="utf-8"))
    if not trouve:
        raise SystemExit(f"!!! cle publique introuvable dans {SOURCE_RUST}")
    return trouve.group(1)


def creer_cle(chemin):
    chemin = Path(chemin).resolve()
    if chemin.exists():
        raise SystemExit(f"!!! {chemin} existe deja : une cle ne s'ecrase pas")
    if DEPOT in chemin.parents or any("onedrive" in p.lower() for p in chemin.parts):
        raise SystemExit("!!! la cle privee doit rester hors du depot et hors de OneDrive")
    chemin.parent.mkdir(parents=True, exist_ok=True)
    cle = ec.generate_private_key(ec.SECP256R1())
    # Le fichier est restreint AVANT de recevoir la cle : C:\\ est lisible par tous les comptes.
    with open(chemin, "xb") as f:
        droits = subprocess.run(
            ["icacls", str(chemin), "/inheritance:r", "/grant:r", f"{getpass.getuser()}:F"],
            capture_output=True, check=False,
        )
        if droits.returncode == 0:
            f.write(cle.private_bytes(
                serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption(),
            ))
    if droits.returncode != 0:
        chemin.unlink()
        raise SystemExit("!!! impossible de restreindre les droits du fichier : aucune cle creee")
    return publique_en_hexa(cle.public_key())


def texte_du_manifeste(version, archive):
    if not VERSION.fullmatch(version):
        raise SystemExit(f"!!! version inattendue : {version!r}")
    with open(archive, "rb") as f:
        somme = hashlib.file_digest(f, "sha256").hexdigest()
    return (
        "NeuraDesk-manifeste 1\n"
        f"version = {version}\n"
        f"fichier = {ARCHIVE}\n"
        f"taille = {os.path.getsize(archive)}\n"
        f"sha256 = {somme}\n"
    ).encode("ascii")


def signer(cle, version, archive, sortie, publique=None):
    """Ecrit le manifeste et sa signature dans `sortie`, et rend leurs deux chemins.

    `publique` : la cle attendue (par defaut, celle embarquee dans l'application). Signer avec une
    autre cle bloquerait la mise a jour de tout le monde : on s'arrete avant.
    """
    privee = serialization.load_pem_private_key(Path(cle).read_bytes(), password=None)
    if publique_en_hexa(privee.public_key()) != (publique or publique_embarquee()):
        raise SystemExit("!!! cette cle privee ne correspond pas a la cle publique embarquee dans l'application")
    manifeste = texte_du_manifeste(version, archive)
    r, s = decode_dss_signature(privee.sign(manifeste, ec.ECDSA(hashes.SHA256())))
    sortie = Path(sortie)
    sortie.mkdir(parents=True, exist_ok=True)
    chemins = sortie / MANIFESTE, sortie / SIGNATURE
    chemins[0].write_bytes(manifeste)
    chemins[1].write_bytes((r.to_bytes(32, "big") + s.to_bytes(32, "big")).hex().encode() + b"\n")
    verifier(version, archive, sortie, publique)
    return chemins


def verifier(version, archive, sortie, publique=None):
    """Relit les deux fichiers comme le fera l'application ; s'arrete au premier ecart."""
    manifeste = (Path(sortie) / MANIFESTE).read_bytes()
    brute = bytes.fromhex((Path(sortie) / SIGNATURE).read_text("ascii").strip())
    if manifeste != texte_du_manifeste(version, archive):
        raise SystemExit("!!! le manifeste ne decrit pas cette archive ou cette version")
    point = ec.EllipticCurvePublicKey.from_encoded_point(
        ec.SECP256R1(), b"\x04" + bytes.fromhex(publique or publique_embarquee()))
    signature = encode_dss_signature(int.from_bytes(brute[:32], "big"), int.from_bytes(brute[32:], "big"))
    try:
        point.verify(signature, manifeste, ec.ECDSA(hashes.SHA256()))
    except InvalidSignature:
        raise SystemExit("!!! signature refusee") from None


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("action", choices=["creer-cle", "signer", "verifier"])
    p.add_argument("--cle")
    p.add_argument("--version")
    p.add_argument("--zip")
    p.add_argument("--sortie")
    p.add_argument("--publique", help="cle publique attendue, pour un essai avec une cle jetable")
    a = p.parse_args()
    requis = {"creer-cle": ["cle"], "signer": ["cle", "version", "zip", "sortie"], "verifier": ["version", "zip", "sortie"]}
    manquants = [n for n in requis[a.action] if not getattr(a, n)]
    if manquants:
        p.error("il manque : " + ", ".join("--" + n for n in manquants))
    if a.action == "creer-cle":
        print(creer_cle(a.cle))
    elif a.action == "signer":
        for chemin in signer(a.cle, a.version, a.zip, a.sortie, a.publique):
            print(chemin)
    else:
        verifier(a.version, a.zip, a.sortie, a.publique)
        print("signature valide")


if __name__ == "__main__":
    sys.exit(main())
