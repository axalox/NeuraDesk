# Demi-cycles de montee d'un grimpeur : UN pas, de la pose neutre A a la pose neutre A.
#   python variantes_pas.py <n> <G|D> <premiere_variante> <derniere_variante> [A_choix]
# Ecrit images/gr_monG_gNN_vK (ou monD) ; on choisit a l'oeil, puis `sequence.py` met un pas gauche et un pas droit
# bout a bout : les DEUX jambes plient en alternance.
#
# ⚠️ Wan 2.2 IGNORE « right » dans la consigne : il leve toujours la jambe GAUCHE (vue de dos), meme quand on demande la
# droite — un clip « un genou puis l'autre » ou un pas « droit » ne pliait que la meme jambe (mesure 2026-11-28).
# On utilise donc son biais : le pas DROIT est un pas GAUCHE genere a partir de la pose A RETOURNEE, puis chaque image est
# retournee a son tour (l'equipement dissymetrique — corde en bandouliere — retombe ainsi du bon cote).
# Un genou leve DERRIERE la jambe d'appui dessine un pied en trop (« trois jambes ») : la consigne le leve vers l'exterieur.
import os, shutil, subprocess, sys, time

from PIL import Image, ImageOps

ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS

n, cote, premiere, derniere = int(sys.argv[1]), sys.argv[2].upper(), int(sys.argv[3]), int(sys.argv[4])
a_choix = sys.argv[5] if len(sys.argv) > 5 else "3"
tenue = GRIMPEURS[n][1]
CONSIGNE = ("A rock climber, {t}, seen from behind, makes ONE single climbing step on a vertical wall: she lifts her LEFT knee up and OUT to the "
            "left side, high, and places the left foot on a higher hold at the left of the body, in front of the wall, clearly visible beside the "
            "standing leg and never hidden behind it, while the right leg stays straight and pushes the body up; the right hand reaches up to a "
            "higher hold and the left arm stays still. Exactly two legs and two feet are visible at all times. "
            "Then she returns smoothly to the exact starting pose. "
            "The camera tracks the climber so the climber stays in the center of the frame. "
            "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears.")
# Variantes PAIRES : un pas BAS (le pied monte peu, il ne passe pas derriere l'autre jambe — moins de risque de « 3 jambes »).
CONSIGNE_BAS = CONSIGNE.replace("lifts her LEFT knee up and OUT to the left side, high, and places",
                                "lifts her LEFT foot only a little, the knee barely above hip level and out to the left side, and places")
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, camera movement, zoom, "
           "rope hanging to the ground, motion blur, pull-ups, chin-ups, both arms moving together, three legs, extra legs, extra feet, extra limbs, "
           "crossed legs, leg behind the other leg, foot behind the standing leg, both legs bending at once, jumping")
def deplacer(src, dst):
    """os.replace echoue par moments sous OneDrive (WinError 5, dossier verrouille) : on reessaie, puis on copie."""
    for _ in range(10):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            time.sleep(3)
    shutil.copytree(src, dst, dirs_exist_ok=True)
    shutil.rmtree(src, ignore_errors=True)


pose = os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png")
if cote == "D":
    miroir = os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}m.png")
    ImageOps.mirror(Image.open(pose)).save(miroir)
    pose = miroir
env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES="33", VOL_NEGATIF=NEGATIF, VOL_BOUCLE="1")
for k in range(premiere, derniere + 1):
    dossier = os.path.join(VOL, "images", f"gr_mon{cote}_g{n:02d}_v{k}")
    if os.path.isdir(dossier) and len(os.listdir(dossier)) == 33:
        continue
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), pose, f"grimpeurs/pas{cote}{k}_g{n:02d}",
                        str(9900 + 10 * n + k + (5 if cote == "D" else 0)), (CONSIGNE_BAS if k % 2 == 0 else CONSIGNE).format(t=tenue)], env=env, capture_output=True, text=True)
    src = os.path.join(VOL, "images", f"pas{cote}{k}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        if cote == "D":     # on a genere le pas gauche d'une pose retournee : on retourne chaque image
            for f in os.listdir(src):
                chemin = os.path.join(src, f)
                if f.lower().endswith(".png"):
                    ImageOps.mirror(Image.open(chemin)).save(chemin)
        deplacer(src, dossier)
    print(n, cote, "variante", k, "ECHEC " + r.stderr[-300:] if r.returncode else "ok", flush=True)
