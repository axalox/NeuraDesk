# Profil de vitesse de la montee d'un grimpeur (ligne `profil=` de sa fiche).
#   python profil.py <dossier_mascottes> <n>...   : recalcule le profil depuis les planches DEJA livrees (sans regenerer)
#
# Le grimpeur monte SUR PLACE dans le clip : c'est la fenetre qui le deplace. Pour que sa vitesse suive ses mouvements
# (il avance quand il pousse et tire, il marque un temps quand il change de prise), la vitesse de chaque image est
# l'energie de mouvement des membres (difference avec l'image suivante, la boucle se refermant), lissee, ELEVEE A UNE PUISSANCE
# (sans quoi la vitesse variait de 12 % seulement et paraissait constante — retour utilisateur 2026-11-28), avec un plancher.
import os
import sys

import numpy as np
from PIL import Image

COLONNES = 8
PLANCHER_VITESSE = 0.12  # vitesse relative (0..1) quand les membres sont presque immobiles : jamais d'arret net
EXPOSANT = 1.5           # contraste : > 1 accentue les a-coups
LISSAGE = (1, 2, 3, 2, 1)


def profil_de_vitesse(boucle):
    """Fraction de la distance d'UNE boucle deja parcourue au debut de chaque image (0 ... <1).

    `boucle` : liste d'images RGBA flottantes (0..1) de meme taille, la derniere se raccordant a la premiere.
    """
    n = len(boucle)
    energie = np.zeros(n)
    for k in range(n):
        a, b = boucle[k], boucle[(k + 1) % n]
        energie[k] = (np.abs(a[..., :3] * a[..., 3:] - b[..., :3] * b[..., 3:]).sum(-1) + np.abs(a[..., 3] - b[..., 3])).mean()
    noyau = np.array(LISSAGE, float) / sum(LISSAGE)
    demi = len(LISSAGE) // 2
    lisse = sum(w * np.roll(energie, d) for w, d in zip(noyau, range(demi, -demi - 1, -1)))
    # Contraste NORMALISE (min-max) : un clip aux mouvements uniformes (la grimpeuse : vitesse de 0,5 a 1,6 fois la moyenne)
    # paraissait a vitesse constante ; chaque grimpeur a ainsi la meme plage d'a-coups, de PLANCHER a 1.
    etendue = lisse.max() - lisse.min()
    relatif = (lisse - lisse.min()) / etendue if etendue > 0 else np.ones(n)
    vitesse = PLANCHER_VITESSE + (1 - PLANCHER_VITESSE) * relatif ** EXPOSANT
    cumul = np.concatenate([[0.0], np.cumsum(vitesse)])
    return (cumul / cumul[-1])[:-1]


PLANCHER_PHASE = 0.03     # vitesse relative pendant la phase « cherche la prise » : presque a l'arret, jamais un arret net
LISSAGE_PHASE = (1, 2, 3, 4, 3, 2, 1)


def profil_de_poids(poids):
    """Profil de vitesse depuis un POIDS par image (1 = il monte, 0 = il cherche sa prise) : retour utilisateur 2026-11-28 — « elle doit avancer
    dans la phase ou elle plie les bras et tend les jambes ». Le poids est lisse (pas de depart ni d'arret brusque) puis cumule.
    """
    n = len(poids)
    noyau = np.array(LISSAGE_PHASE, float) / sum(LISSAGE_PHASE)
    demi = len(LISSAGE_PHASE) // 2
    lisse = sum(w * np.roll(np.asarray(poids, float), d) for w, d in zip(noyau, range(demi, -demi - 1, -1)))
    vitesse = PLANCHER_PHASE + (1 - PLANCHER_PHASE) * lisse
    cumul = np.concatenate([[0.0], np.cumsum(vitesse)])
    return (cumul / cumul[-1])[:-1]


def lire_fiche(chemin):
    return dict(l.strip().split("=", 1) for l in open(chemin, encoding="utf8") if "=" in l)


def images_de_planche(chemin, largeur, hauteur, combien):
    p = np.asarray(Image.open(chemin).convert("RGBA"), np.float32) / 255
    return [p[(k // COLONNES) * hauteur:(k // COLONNES + 1) * hauteur, (k % COLONNES) * largeur:(k % COLONNES + 1) * largeur]
            for k in range(combien)]


def ecart_a_la_droite(profil):
    n = len(profil)
    return max(abs(v - k / n) for k, v in enumerate(profil))


if __name__ == "__main__":
    dossier = sys.argv[1]
    for n in map(int, sys.argv[2:]):
        chemin = os.path.join(dossier, f"grimpeur-{n:02d}.txt")
        fiche = lire_fiche(chemin)
        images = images_de_planche(os.path.join(dossier, f"grimpeur-{n:02d}-monte.webp"), int(fiche["largeur"]), int(fiche["hauteur"]), int(fiche["monte"]))
        profil = profil_de_vitesse(images)
        fiche["profil"] = ",".join(f"{v:.4f}" for v in profil)
        with open(chemin, "w", encoding="utf8", newline="\n") as f:
            f.writelines(f"{k}={v}\n" for k, v in fiche.items())
        print(f"grimpeur {n} : ecart max a la vitesse reguliere {ecart_a_la_droite(profil):.2f}")
