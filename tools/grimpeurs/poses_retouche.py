# Deuxieme passe des poses cles (poses_cycle.py) : les « bras plies » posaient les mains SUR le casque (lu comme « mains sur la tete », pas comme
# une traction), et la pose neutre ajoutait parfois un sac a dos absent. Nouvelles consignes : avant-bras verticaux, mains ecartees A COTE de la tete.
#   python poses_retouche.py PB <n> <A_choix> <depuis> <tirages>      -> poses/gNN_PB<depuis...>.png
#   python poses_retouche.py N  <n> <A_choix> <depuis> <tirages>      -> poses/gNN_N<depuis...>.png   (sans sac a dos)
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, ".."))
sys.path.insert(0, ICI)
import comfy_qwen_edit as q
from equipe import GRIMPEURS
from poses_cycle import GARDE, POSES

PB = ("Change only the pose of the climber, seen from behind. The climber is in the middle of a pull-up on a wall: both arms are strongly BENT, "
      "the elbows point down and outward, the upper arms are horizontal at shoulder level, the forearms are vertical, and both hands are held up at "
      "head height with a clear gap of a hand width on each side of the helmet: the hands do NOT touch the helmet and are NOT above the head, the "
      "arms are clearly NOT straight. BOTH LEGS ARE STRAIGHT and both feet are flat on the same level, shoulder width apart: no knee is bent and no "
      "foot is raised. ")
SANS_SAC = "The climber wears NO backpack: the back is bare, exactly as in the original picture. "
if __name__ == "__main__":
    nom, n, a_choix, depuis, tirages = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
    piolets = "ice axe" in GRIMPEURS[n][1]
    entree = os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png")
    consigne = PB if nom == "PB" else POSES["N"] + SANS_SAC
    for t in range(depuis, depuis + tirages):
        sortie = os.path.join(ICI, "poses", f"g{n:02d}_{nom}{t}.png")
        extra = "The climber keeps holding one ice axe in each hand, held up beside the head. " if piolets else ""
        q.modifier(entree, sortie, 9700 + 100 * n + 10 * len(nom) + t, consigne + extra + GARDE)
        print(sortie, flush=True)
