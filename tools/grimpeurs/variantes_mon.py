# Variantes du clip de montee (« mon ») d'un grimpeur, pour choisir a l'oeil.   python variantes_mon.py <n> <nb> [A_choix]
# Ecrit images/gr_mon_gNN_vK ; on remplace gr_mon_gNN par la meilleure a la main.
import os, shutil, subprocess, sys, time
ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS
n, nb = int(sys.argv[1]), int(sys.argv[2])
a_choix = sys.argv[3] if len(sys.argv) > 3 else "3"
tenue = GRIMPEURS[n][1]
CONSIGNE = ("A rock climber, {t}, seen from behind, climbs a vertical wall with a strong, clear climbing motion: she steps up by lifting one knee high "
            "and placing the foot higher, then the other knee, her legs alternate and clearly push the body upward; at the same time she reaches up "
            "with the right hand, then with the left hand, alternating, the torso twisting slightly toward the reaching hand. "
            "A natural continuous climbing cycle that returns to the starting pose. The camera tracks the climber so the climber stays in the center of the frame. "
            "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears.")
# Variantes IMPAIRES : la consigne simple qui a donne la montee de l'homme (bras pliés, jambes alternees) ; paires : la forte ci-dessus.
CONSIGNE_SIMPLE = ("A rock climber, {t}, seen from behind, climbs steadily up a vertical wall: reaches up with one hand then the other, bending the "
                   "elbows and pulling the body up, pushes up with the legs, bending the knees alternately, one leg then the other, a natural continuous "
                   "climbing cycle, body close to the wall, the gear swaying slightly. The camera tracks the climber so the climber stays in the center "
                   "of the frame. The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, "
                   "nothing else appears.")
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, camera movement, zoom, "
           "rope hanging to the ground, motion blur, pull-ups, chin-ups, both arms moving together, three legs, extra legs, extra limbs")
env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES="33", VOL_NEGATIF=NEGATIF, VOL_BOUCLE="1")
def deplacer(src, dst):
    """os.replace echoue par moments sous OneDrive (WinError 5) : on reessaie, puis on copie."""
    for _ in range(10):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            time.sleep(3)
    shutil.copytree(src, dst, dirs_exist_ok=True)
    shutil.rmtree(src, ignore_errors=True)


for k in range(1, nb + 1):
    dossier = os.path.join(VOL, "images", f"gr_mon_g{n:02d}_v{k}")
    if os.path.isdir(dossier) and len(os.listdir(dossier)) == 33:
        continue
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png"),
                        f"grimpeurs/monv{k}_g{n:02d}", str(9600 + 10 * n + k), (CONSIGNE_SIMPLE if k % 2 else CONSIGNE).format(t=tenue)], env=env, capture_output=True, text=True)
    src = os.path.join(VOL, "images", f"monv{k}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        deplacer(src, dossier)
    print(n, "variante", k, "ECHEC " + r.stderr[-300:] if r.returncode else "ok", flush=True)
