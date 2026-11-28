# Pose INTERMEDIAIRE de la traction : a mi-course entre « cherche » (bras tendus, genou plie) et « tire » (bras plies, jambes tendues). Wan animait
# les bras et la jambe chacun a son rythme (bras plies avant que la jambe se tende) : une pose a mi-course (bras a moitie plies ET genou a moitie
# tendu) force le synchronisme.   python poses_mi_qwen.py <n> <PG_k> <tirages> [debut]   -> poses/gNN_PM<k>.png
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, ".."))
import comfy_qwen_edit as q

CONSIGNE = ("Change only the pose of the climber, halfway between two poses. Both arms are HALF bent: the elbows are bent at about 135 degrees, the hands "
            "are above the helmet at about forehead height plus a hand. At the same time the left leg is HALF extended: the left knee is only slightly "
            "bent, the left thigh is just a little raised and the left foot is only a few centimeters above the floor, next to the right foot. The right "
            "leg is straight. Keep the same woman, helmet, clothes, harness, backpack, shoes, the same flat grey background and the same framing. Do not "
            "draw any climbing holds, no colored objects, no wall: only the woman on the plain flat grey background. Exactly two legs and two arms.")

n, pg, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
debut = int(sys.argv[4]) if len(sys.argv) > 4 else 1
entree = os.path.join(ICI, "poses", f"g{n:02d}_PG{pg}.png")
for t in range(debut, debut + tirages):
    sortie = os.path.join(ICI, "poses", f"g{n:02d}_PM{t}.png")
    q.modifier(entree, sortie, 9300 + 100 * n + t, CONSIGNE)
    print(sortie, flush=True)
