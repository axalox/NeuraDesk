# Les deux clips d'UN pas, entre la pose neutre N (g<NN>_A<choix>.png) et la pose cle (g<NN>_PG<k>.png), avec image de DEBUT et de FIN imposees
# (le genou plie forcement) :  « mont » N -> PG, « desc » PG -> N, 25 images chacun.
#   python pas_cles.py <n> <A_choix_neutre> <PG_k>
# `assembler_boucle.py` en fait la boucle de montee : pas gauche, puis pas droit (miroir), la boucle se refermant sur N.
import os, shutil, subprocess, sys, time
ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS

n, neutre, cle = int(sys.argv[1]), sys.argv[2], sys.argv[3]
tenue = GRIMPEURS[n][1]
GRIS = "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears."
CLIPS = [
    ("mont", "N", "PG", "A rock climber, {t}, seen from behind, makes a smooth climbing step: she lifts her left knee up and places the left foot on a "
     "higher hold while pulling herself up with her arms, bending the elbows. Exactly two legs. " + GRIS),
    ("desc", "PG", "N", "A rock climber, {t}, seen from behind, finishes a climbing step: she pushes up with the right leg, the left foot comes down "
     "next to the right foot, the arms stretch up again. Exactly two legs. " + GRIS),
]
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, camera movement, zoom, "
           "rope hanging to the ground, motion blur, three legs, extra legs, extra feet, extra limbs, jumping, both legs bending at once")
poses = {"N": os.path.join(ICI, "poses", f"g{n:02d}_A{neutre}.png"), "PG": os.path.join(ICI, "poses", f"g{n:02d}_PG{cle}.png")}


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
    env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES="25", VOL_NEGATIF=NEGATIF, VOL_FIN=poses[fin])
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), poses[debut], f"grimpeurs/{nom}_g{n:02d}", str(9300 + 10 * n + k),
                        consigne.format(t=tenue)], env=env, capture_output=True, text=True)
    src = os.path.join(VOL, "images", f"{nom}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        deplacer(src, dossier)
    print(nom, "ECHEC " + r.stderr[-300:] if r.returncode else "ok", flush=True)
