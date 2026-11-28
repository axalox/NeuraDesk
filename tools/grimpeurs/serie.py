# Les trois clips Wan d'un grimpeur (Wan 2.2 I2V 14B FP8 + lightx2v 4 pas, via ../super_heros_vol/video.py).
# Reprend ou il s'est arrete : un clip deja fait est saute.   python serie.py <n> [A_choix]
#   mon : monte en boucle (A -> A, 33 images, la derniere = la premiere)
#   ass : de la montee a l'assise (A -> S, 81 images)       ; la sortie de pause rejoue ce clip A L'ENVERS
#   rep : la pause assise en boucle (S -> S, 49 images)
import os, shutil, subprocess, sys, time
ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS

GRIS = "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears."
CLIPS = [
    ("mon", "A", None, 33, "A rock climber, {t}, seen from behind, climbs steadily up a vertical wall: reaches up with one hand then the other, "
     "pushes up with the legs, a natural continuous climbing cycle, body close to the wall, the rope and the gear swaying slightly. "
     "The camera tracks the climber so the climber stays in the center of the frame. " + GRIS),
    ("ass", "A", "S", 81, "A rock climber, {t}, climbs up the last holds seen from behind, then swings up onto a ledge and turns around to face the viewer, "
     "sits down on the edge of the ledge with the legs hanging down, hands resting beside the hips, and relaxes. " + GRIS),
    ("rep", "S", None, 49, "A rock climber, {t}, sits relaxed on a ledge facing the viewer, the lower legs dangling and swinging gently, "
     "takes a deep breath, looks around to the left and to the right, then looks at the viewer again. The upper body stays almost still. " + GRIS),
]
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, "
           "camera movement, zoom, rope hanging to the ground, motion blur")
n = int(sys.argv[1])
a_choix = sys.argv[2] if len(sys.argv) > 2 else "3"
sexe, tenue = GRIMPEURS[n]
pose = {"A": os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png"), "S": os.path.join(ICI, "poses", f"g{n:02d}_Spropre.png")}
for k, (nom, debut, fin, longueur, consigne) in enumerate(CLIPS):
    if nom == "mon" and any(os.path.isdir(os.path.join(VOL, "images", f"gr_{c}_g{n:02d}")) for c in ("monG", "mont", "cyca", "c1")):
        continue   # la montee est faite en pas (variantes_pas.py / pas_cles.py)
    dossier = os.path.join(VOL, "images", f"gr_{nom}_g{n:02d}")
    if os.path.isdir(dossier) and len(os.listdir(dossier)) == longueur:
        print(n, nom, "deja fait", flush=True)
        continue
    env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES=str(longueur), VOL_NEGATIF=NEGATIF)
    if fin:
        env["VOL_FIN"] = pose[fin]
    else:
        env["VOL_BOUCLE"] = "1"
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), pose[debut], f"grimpeurs/{nom}_g{n:02d}",
                        str(9000 + 10 * n + k), consigne.format(t=tenue)], env=env, capture_output=True, text=True)
    # video.py ecrit sous images/<basename du prefixe> : on le renomme gr_<nom>_gNN pour ne pas heurter les heros
    src = os.path.join(VOL, "images", f"{nom}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        for _ in range(10):      # OneDrive verrouille parfois le dossier (WinError 5) : on reessaie, puis on copie
            try:
                os.replace(src, dossier)
                break
            except PermissionError:
                time.sleep(3)
        else:
            shutil.copytree(src, dossier, dirs_exist_ok=True)
            shutil.rmtree(src, ignore_errors=True)
    print(n, nom, "ECHEC " + r.stderr[-400:] if r.returncode else "ok", flush=True)
