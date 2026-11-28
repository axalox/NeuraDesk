# Cycle de montee en DEUX poses cles qui se repondent : « cherche » (bras TENDUS, un genou plie) et « tire » (bras PLIES, jambes TENDUES) —
# quand les bras sont tendus les jambes se plient, quand les bras tirent les jambes poussent (retour utilisateur 2026-11-28).
#   python cycle_cles.py <n> <PG_k> <PB_k>
#   clip a : cherche(G) -> tire        clip b : tire -> cherche(D) = MIROIR de cherche(G) (image de fin retournee)
# `assembler_cycle.py` : a + b + miroir(a) + miroir(b) = une boucle ; le grimpeur doit etre quasi symetrique.
import os, shutil, subprocess, sys, time
from PIL import Image, ImageOps
ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS

n, pg, pb = int(sys.argv[1]), sys.argv[2], sys.argv[3]
tenue = GRIMPEURS[n][1]
GRIS = "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears."
cherche_g = os.path.join(ICI, "poses", f"g{n:02d}_PG{pg}.png")
cherche_d = os.path.join(ICI, "poses", f"g{n:02d}_PG{pg}m.png")
tire = os.path.join(ICI, "poses", f"g{n:02d}_PB{pb}.png")
ImageOps.mirror(Image.open(cherche_g)).save(cherche_d)
CLIPS = [
    ("cyca", cherche_g, tire, "A rock climber, {t}, seen from behind, climbing: her raised left foot is placed on the hold and her legs push, the left knee "
     "straightens and both legs become straight and extended, while she pulls herself up by bending both elbows, the hands coming down to the level of "
     "her helmet. Exactly two legs. " + GRIS),
    ("cycb", tire, cherche_d, "A rock climber, {t}, seen from behind, climbing: both arms stretch straight up reaching for a higher hold, while at the same "
     "time she lifts her RIGHT knee high and places the right foot on a higher hold at the right side, the left leg straight. Exactly two legs. " + GRIS),
]
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, camera movement, zoom, "
           "rope hanging to the ground, motion blur, three legs, extra legs, extra feet, extra limbs, jumping")


def deplacer(src, dst):
    for _ in range(10):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            time.sleep(3)
    shutil.copytree(src, dst, dirs_exist_ok=True)
    shutil.rmtree(src, ignore_errors=True)


for k, (nom, debut, fin, consigne) in enumerate(CLIPS):
    dossier = os.path.join(VOL, "images", f"gr_{nom}_g{n:02d}")
    if os.path.isdir(dossier) and len(os.listdir(dossier)) == 25:
        print(nom, "deja fait", flush=True)
        continue
    env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES="25", VOL_NEGATIF=NEGATIF, VOL_FIN=fin)
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), debut, f"grimpeurs/{nom}_g{n:02d}", str(9400 + 10 * n + k),
                        consigne.format(t=tenue)], env=env, capture_output=True, text=True)
    src = os.path.join(VOL, "images", f"{nom}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        deplacer(src, dossier)
    print(nom, "ECHEC " + r.stderr[-300:] if r.returncode else "ok", flush=True)
