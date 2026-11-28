# Cycle de montee en TROIS temps (retour utilisateur 2026-11-28) : « elle devrait DEPLIER LES BRAS SANS PROGRESSER, puis PLIER UNE JAMBE toujours sans
# progresser, puis PLIER LES BRAS ET DEPLIER LES JAMBES ET PROGRESSER a ce moment la ».
#   clip 1 : tire (bras plies, jambes tendues) -> neutre (bras tendus)        : il deplie les bras, ne progresse pas
#   clip 2 : neutre -> cherche (bras tendus, genou gauche plie)               : il plie une jambe, ne progresse pas
#   clip 3 : cherche -> tire (bras plies, jambes tendues)                       : il plie les bras ET tend la jambe, PROGRESSE
# Le pas droit est le miroir du pas gauche. `assembler_cycle3.py` assemble la boucle (et ecrit les phases : seul le clip 3 progresse).
#   python cycle3.py <n> <A_neutre> <PG_k> <PB_k> <variantes_du_clip_3>
import os, shutil, subprocess, sys, time
ICI = os.path.dirname(os.path.abspath(__file__))
VOL = os.path.join(ICI, "..", "super_heros_vol")
sys.path.insert(0, ICI)
from equipe import GRIMPEURS

n, neutre, pg, pb, nb = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5])
tenue = GRIMPEURS[n][1]
GRIS = "The background stays a perfectly flat uniform neutral grey color during the whole video. Static camera, no zoom, nothing else appears."
P = lambda nom: os.path.join(ICI, "poses", f"g{n:02d}_{nom}.png")
neutre_p, cherche, tire = P(f"A{neutre}"), P(f"PG{pg}"), P(f"PB{pb}")
CLIPS = [
    ("c1", tire, neutre_p, 17, "A rock climber, {t}, seen from behind, stretches both arms straight up above her head, the elbows straightening, while both legs stay "
     "straight and both feet stay flat on the same level. Only the arms move. Exactly two legs. " + GRIS),
    ("c2", neutre_p, cherche, 17, "A rock climber, {t}, seen from behind, keeps both arms stretched straight up and lifts her left knee up, placing the left foot on "
     "a higher hold at the left side, while the right leg stays straight. Only the left leg moves. Exactly two legs. " + GRIS),
]
CLIP3 = ("A rock climber, {t}, seen from behind, in one single smooth movement and AT THE SAME TIME: her left leg pushes down and straightens until both legs "
         "are straight and the feet are on the same level, while both elbows bend and her hands come down to the level of her helmet, pulling her body up. "
         "Exactly two legs. " + GRIS)
NEGATIF = ("scenery, wall, rock texture, ground, shadow, background change, gradient background, text, watermark, extra people, camera movement, zoom, "
           "rope hanging to the ground, motion blur, three legs, extra legs, extra feet, extra limbs, jumping, hands over the head")


def deplacer(src, dst):
    for _ in range(10):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            time.sleep(3)
    shutil.copytree(src, dst, dirs_exist_ok=True)
    shutil.rmtree(src, ignore_errors=True)


travaux = list(CLIPS) + [(f"c3_v{k}", cherche, tire, 17, CLIP3) for k in range(1, nb + 1)]
for k, (nom, debut, fin, longueur, consigne) in enumerate(travaux):
    dossier = os.path.join(VOL, "images", f"gr_{nom}_g{n:02d}")
    if os.path.isdir(dossier) and len(os.listdir(dossier)) == longueur:
        print(nom, "deja fait", flush=True)
        continue
    env = dict(os.environ, VOL_L="576", VOL_H="720", VOL_IMAGES=str(longueur), VOL_NEGATIF=NEGATIF, VOL_FIN=fin)
    r = subprocess.run([sys.executable, "-I", os.path.join(VOL, "video.py"), debut, f"grimpeurs/{nom}_g{n:02d}", str(9200 + 10 * n + k), consigne.format(t=tenue)],
                       env=env, capture_output=True, text=True)
    src = os.path.join(VOL, "images", f"{nom}_g{n:02d}")
    if r.returncode == 0 and os.path.isdir(src):
        deplacer(src, dossier)
    print(nom, "ECHEC " + r.stderr[-300:] if r.returncode else "ok", flush=True)
