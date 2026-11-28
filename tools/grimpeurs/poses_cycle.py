# Les trois poses cles du cycle de montee (voir cycle3.py) d'UN grimpeur, par Qwen-Image-Edit, depuis sa pose de depart A :
#   N  : neutre  — bras tendus, jambes tendues, pieds au meme niveau
#   PG : cherche — bras tendus, UN genou leve (pied pose plus haut, vers l'exterieur)
#   PB : tire    — bras plies a 90 degres, jambes tendues
#   python poses_cycle.py <n> <A_choix> <tirages>     -> poses/gNN_N<k>.png, _PG<k>.png, _PB<k>.png
# Les consignes disent « the climber » (hommes et femmes) et gardent les piolets s'il y en a.
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, ".."))
sys.path.insert(0, ICI)
import comfy_qwen_edit as q
from equipe import GRIMPEURS

GARDE = ("Keep the same person, helmet, clothes, harness, backpack, shoes, the same flat grey background and the same framing. "
         "Do not draw any climbing holds, no colored objects, no wall and nothing under or near the feet or hands: only the climber on the plain "
         "flat grey background. Exactly two legs, two feet and two arms. ")
POSES = {
    "N": "Change only the pose of the climber, seen from behind. Both arms are stretched straight up above the head, the elbows straight, both hands at "
         "the same height. BOTH LEGS ARE STRAIGHT and both feet are flat on the same level, shoulder width apart: no knee is bent and no foot is raised. ",
    "PG": "Change only the pose of the climber, seen from behind. Both arms are stretched straight up, the elbows straight. The LEFT knee is raised high and "
          "bent, the left thigh almost horizontal, the left foot placed to the left side of the standing leg, clearly visible and never hidden behind it; "
          "the right leg is straight and supports the body. ",
    "PB": "Change only the pose of the climber, seen from behind. The climber is pulling up: both arms are bent at the elbows at 90 degrees, the elbows "
          "pointing outward, both hands at the level of the helmet. BOTH LEGS ARE STRAIGHT and both feet are flat on the same level, shoulder width "
          "apart: no knee is bent and no foot is raised. ",
}
if __name__ == "__main__":
    n, a_choix, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    piolets = "ice axe" in GRIMPEURS[n][1]
    entree = os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png")
    for nom, consigne in POSES.items():
        for t in range(1, tirages + 1):
            sortie = os.path.join(ICI, "poses", f"g{n:02d}_{nom}{t}.png")
            if os.path.isfile(sortie):
                continue
            extra = "The climber keeps holding one ice axe in each hand. " if piolets else ""
            q.modifier(entree, sortie, 9300 + 100 * n + 10 * len(nom) + t, consigne + extra + GARDE)
            print(sortie, flush=True)
