# Boucle de montee = b + miroir(a) + miroir(b) + a, a partir des clips de cycle_cles.py : elle COMMENCE ET FINIT sur la pose « tire » (bras plies,
# jambes tendues, symetrique), celle d'ou part le clip « assis » (`serie.py <n> <A_choix>` avec poses/gNN_A<choix>.png = la pose tire).
#   python assembler_cycle.py <n>  -> images/gr_mon_gNN  (96 images + 1 : la derniere = la premiere, `sequence.py` la retire)
import glob, os, shutil, sys
from PIL import Image, ImageOps
IMAGES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "super_heros_vol", "images")
n = int(sys.argv[1])
a = sorted(glob.glob(os.path.join(IMAGES, f"gr_cyca_g{n:02d}", "*.png")))
b = sorted(glob.glob(os.path.join(IMAGES, f"gr_cycb_g{n:02d}", "*.png")))
assert len(a) == 25 and len(b) == 25, (len(a), len(b))
suite = [(f, False) for f in b[:-1]] + [(f, True) for f in a[:-1]] + [(f, True) for f in b[:-1]] + [(f, False) for f in a[:-1]] + [(b[0], False)]
sortie = os.path.join(IMAGES, f"gr_mon_g{n:02d}")
# OneDrive verrouille parfois le dossier (WinError 183/5) : on le garde et on vide seulement son contenu.
os.makedirs(sortie, exist_ok=True)
for ancien in glob.glob(os.path.join(sortie, "*")):
    os.remove(ancien)
for k, (f, miroir) in enumerate(suite):
    im = Image.open(f).convert("RGB")
    (ImageOps.mirror(im) if miroir else im).save(os.path.join(sortie, f"{k:04d}.png"))
# Phases : il MONTE pendant « a » (traction : bras pliés, jambes qui se tendent) et son miroir, il CHERCHE sa prise pendant « b » (bras tendus, genou
# plié) : un poids par image de la boucle (sans la dernière, doublon de la première), lu par sequence.py.
poids = [0.0] * 24 + [1.0] * 24 + [0.0] * 24 + [1.0] * 24
with open(os.path.join(sortie, "phases.txt"), "w") as f:
    f.write(",".join(str(p) for p in poids))
print(n, len(os.listdir(sortie)) - 1, "images + phases.txt")
