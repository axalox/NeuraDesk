# Detoure (BiRefNet) les trois clips d'un grimpeur avec UN cadre et UNE echelle communs (les raccords tombent au pixel),
# les range en planches de 8 colonnes et ecrit la fiche lue par l'application + la vignette des Reglages.
#   python sequence.py <dossier_sortie> <n>...
# Entrees : ../super_heros_vol/images/gr_monG_gNN + gr_monD_gNN (un pas a gauche puis un pas a droite : la boucle de montee
# alterne les deux jambes) ou, a defaut, gr_mon_gNN (boucle) ; gr_ass_gNN, gr_rep_gNN (boucle) ; poses/gNN_assise.txt
import glob, os, sys
import numpy as np
from PIL import Image

ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, VOL)
import detourer_ia as ia
sys.path.insert(0, ICI)
from profil import profil_de_poids, profil_de_vitesse   # le profil de vitesse (voir profil.py)

COLONNES = 8
HAUTEUR_FIGURE = 400     # hauteur du grimpeur en train de monter (mains en l'air comprises), en pixels de planche
VIGNETTE = 96


def detourer(dossier):
    images = [Image.open(f).convert("RGB") for f in sorted(glob.glob(os.path.join(dossier, "*.png")))]
    alphas = []
    for k in range(0, len(images), 4):
        alphas += ia.alpha_de(images[k:k + 4])
    sorties = []
    for im, a in zip(images, alphas):
        rgb = np.asarray(im)
        bords = np.concatenate([rgb[:12, :12].reshape(-1, 3), rgb[:12, -12:].reshape(-1, 3),
                                rgb[-12:, :12].reshape(-1, 3), rgb[-12:, -12:].reshape(-1, 3)])
        fond = np.median(bords, 0).astype(np.float32) / 255
        a = ia.nettoyer(a)
        sorties.append(np.dstack([ia.defond(rgb, a, fond), a]))
    return sorties


def profil_du_grimpeur(n, mon):
    """Profil de vitesse : par PHASES si l'assemblage de la boucle les a ecrites (images/gr_mon_gNN/phases.txt, un poids par image), sinon par
    l'energie de mouvement des membres."""
    chemin = os.path.join(VOL, "images", f"gr_mon_g{n:02d}", "phases.txt")
    if os.path.isfile(chemin):
        poids = [float(v) for v in open(chemin).read().split(",")]
        if len(poids) == len(mon):
            return profil_de_poids(poids)
        print(n, "phases.txt :", len(poids), "poids pour", len(mon), "images : ignore")
    return profil_de_vitesse(mon)


def tractions_du_grimpeur(n):
    """{"tractions": N} : le nombre de phases de traction (0 -> 1 dans phases.txt, la boucle se refermant) ; {} sans phases : la distance de
    la boucle suit alors la vitesse moyenne (voir DISTANCE_PAR_TRACTION dans src/win32/grimpeurs.rs)."""
    chemin = os.path.join(VOL, "images", f"gr_mon_g{n:02d}", "phases.txt")
    if not os.path.isfile(chemin):
        return {}
    poids = [float(v) > 0.5 for v in open(chemin).read().split(",")]
    return {"tractions": sum(1 for k in range(len(poids)) if poids[k] and not poids[k - 1])}


def planche(images, chemin, echelle, cadre):
    y0, y1, x0, x1 = cadre
    l, h = round((x1 - x0) * echelle), round((y1 - y0) * echelle)
    lignes = (len(images) + COLONNES - 1) // COLONNES
    p = Image.new("RGBA", (l * COLONNES, h * lignes), (0, 0, 0, 0))
    for k, o in enumerate(images):
        im = Image.fromarray((o[y0:y1, x0:x1] * 255 + 0.5).astype(np.uint8), "RGBA").resize((l, h), Image.LANCZOS)
        p.paste(im, ((k % COLONNES) * l, (k // COLONNES) * h))
    p.save(chemin, "WEBP", quality=88, method=6, alpha_quality=100)
    return (l, h), os.path.getsize(chemin)


def vignette(image, chemin, cadre, echelle):
    y0, y1, x0, x1 = cadre
    im = Image.fromarray((image[y0:y1, x0:x1] * 255 + 0.5).astype(np.uint8), "RGBA")
    bbox = im.getbbox()
    im = im.crop(bbox)
    cote = max(im.size)
    carre = Image.new("RGBA", (cote, cote), (0, 0, 0, 0))
    carre.paste(im, ((cote - im.size[0]) // 2, (cote - im.size[1]) // 2))
    carre.resize((VIGNETTE, VIGNETTE), Image.LANCZOS).save(chemin, "WEBP", quality=90, alpha_quality=100)


def traiter(n, dst):
    images = os.path.join(VOL, "images")
    pas_g, pas_d = (os.path.join(images, f"gr_mon{c}_g{n:02d}") for c in "GD")
    if os.path.isdir(pas_g) and os.path.isdir(pas_d):                   # un pas a gauche puis un pas a droite
        mon = detourer(pas_g)[:-1] + detourer(pas_d)[:-1]
    else:
        mon = detourer(os.path.join(images, f"gr_mon_g{n:02d}"))[:-1]  # boucle : la derniere = la premiere
    ass = detourer(os.path.join(images, f"gr_ass_g{n:02d}"))
    rep = detourer(os.path.join(images, f"gr_rep_g{n:02d}"))[:-1]
    union = np.zeros(ass[0].shape[:2], bool)
    for o in mon + ass + rep:
        union |= o[..., 3] > 0.03
    ys, xs = np.where(union)
    m = 4
    cadre = (max(ys.min() - m, 0), min(ys.max() + m + 1, union.shape[0]), max(xs.min() - m, 0), min(xs.max() + m + 1, union.shape[1]))
    hauteurs = [np.ptp(np.where((o[..., 3] > 0.5).any(1))[0]) for o in mon]
    echelle = HAUTEUR_FIGURE / float(np.median(hauteurs))
    tailles = {}
    for nom, ims in (("monte", mon), ("assis", ass), ("pause", rep)):
        taille, octets = planche(ims, os.path.join(dst, f"grimpeur-{n:02d}-{nom}.webp"), echelle, cadre)
        tailles[nom] = (len(ims), taille, octets)
    y0, y1, x0, x1 = cadre
    # la ligne du rebord (fraction de la hauteur de l'image source) -> pixels de la planche
    rebord = float(open(os.path.join(ICI, "poses", f"g{n:02d}_assise.txt")).read()) * union.shape[0]
    fiche = {
        "monte": len(mon), "assis": len(ass), "pause": len(rep),
        "largeur": tailles["monte"][1][0], "hauteur": tailles["monte"][1][1],
        "assise": round((rebord - y0) * echelle),
        "figure": HAUTEUR_FIGURE,
        **tractions_du_grimpeur(n),
        "profil": ",".join(f"{v:.4f}" for v in profil_du_grimpeur(n, mon)),
    }
    with open(os.path.join(dst, f"grimpeur-{n:02d}.txt"), "w", encoding="utf8", newline="\n") as f:
        f.writelines(f"{k}={v}\n" for k, v in fiche.items())
    vignette(rep[0], os.path.join(dst, f"grimpeur-{n:02d}-vignette.webp"), cadre, echelle)
    print(n, fiche, {k: f"{v[2] / 1e6:.1f} Mo" for k, v in tailles.items()})


if __name__ == "__main__":
    dst = sys.argv[1]
    os.makedirs(dst, exist_ok=True)
    for n in map(int, sys.argv[2:]):
        traiter(n, dst)
