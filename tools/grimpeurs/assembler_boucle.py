# Assemble la boucle de montee d'un grimpeur a partir de ses deux clips de pas (pas_cles.py) : pas GAUCHE (neutre -> pose cle -> neutre),
# puis pas DROIT = les memes images retournees (miroir) : les deux jambes plient en alternance, avec un genou franchement plie.
#   python assembler_boucle.py <n>     -> images/gr_mon_gNN  (la derniere image = la premiere : `sequence.py` la retire)
# ⚠️ Le miroir n'est valable que si le grimpeur est a peu pres symetrique (materiel centre) : sinon, deux pas generes separement.
import glob, os, shutil, sys
from PIL import Image, ImageOps

ICI = os.path.dirname(os.path.abspath(__file__))
IMAGES = os.path.join(ICI, "..", "super_heros_vol", "images")

n = int(sys.argv[1])
mont = sorted(glob.glob(os.path.join(IMAGES, f"gr_mont_g{n:02d}", "*.png")))
desc = sorted(glob.glob(os.path.join(IMAGES, f"gr_desc_g{n:02d}", "*.png")))
assert len(mont) == 25 and len(desc) == 25, (len(mont), len(desc))
gauche = mont[:-1] + desc[:-1]                # la derniere de « mont » = la premiere de « desc »
droit = gauche + [desc[-1]]                   # idem a l'arrivee : la boucle se referme sur la pose neutre
sortie = os.path.join(IMAGES, f"gr_mon_g{n:02d}")
shutil.rmtree(sortie, ignore_errors=True)
os.makedirs(sortie)
k = 0
for f in gauche:
    Image.open(f).convert("RGB").save(os.path.join(sortie, f"{k:04d}.png"))
    k += 1
for f in droit:
    ImageOps.mirror(Image.open(f).convert("RGB")).save(os.path.join(sortie, f"{k:04d}.png"))
    k += 1
print(n, k, "images :", len(gauche), "(pas gauche) +", len(droit), "(pas droit, miroir)")
