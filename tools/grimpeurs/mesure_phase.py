# Synchronisme bras / jambes d'un clip de traction : bras (surface visible au-dessus du casque) et hauteur du pied gauche (ligne la plus basse du corps a gauche), image par image, en 0..1.
import glob, sys
import numpy as np
from PIL import Image


def courbes(dossier):
    mains, pied = [], []
    for f in sorted(glob.glob(dossier + "/*.png")):
        a = np.asarray(Image.open(f).convert("RGB"), np.int32)
        fond = np.median(np.concatenate([a[:20, :20].reshape(-1, 3), a[:20, -20:].reshape(-1, 3)]), 0)
        avant = (np.abs(a - fond).sum(-1) > 90)
        # surface d'avant-bras visible AU-DESSUS du casque (y < 105) : elle disparait quand les bras plient (pas le bord haut : artefact)
        mains.append(-float(avant[8:105, 150:430].sum()))
        # PIED LEVE (le gauche, vu de dos) : ligne la plus BASSE du corps dans la moitie gauche (genou leve -> remonte ; jambe tendue -> au sol).
        # Independant de la couleur des chaussures (l'ancienne mesure cherchait du vert : introuvable avec des bottes noires).
        colonnes = np.nonzero(avant[150:300].any(0))[0]
        milieu = int(np.median(colonnes)) if len(colonnes) else a.shape[1] // 2
        gauche = avant[380:, :milieu - 15]
        yg = np.nonzero(gauche.any(1))[0]
        pied.append(float(yg.max()) if len(yg) else 0.0)
    norm = lambda v: (np.array(v, float) - v[0]) / ((v[-1] - v[0]) or 1)
    return norm(mains), norm(pied)


def instant(c, part=0.5):
    return int(np.argmax(c >= part))


if __name__ == "__main__":
    np.set_printoptions(precision=2, suppress=True, linewidth=200)
    for d in sys.argv[1:]:
        m, p = courbes(d)
        print(d.split("/")[-1], "mains", m, "\n   pied ", p, f"\n   moitie : mains image {instant(m)}, pied image {instant(p)} -> decalage {instant(m) - instant(p)}")
