# Pose cle de TRACTION par Qwen-Image-Edit-2509 (../comfy_qwen_edit.py) : Klein 4B gardait les bras tendus malgre « coudes plies » (8 essais sur 8),
# Qwen suit mieux les consignes de pose.   python poses_traction_qwen.py <n> <A_choix> <tirages> [debut]  -> poses/gNN_PT<k>.png
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, ".."))
import comfy_qwen_edit as q

CONSIGNE = ("Change only the pose of the climber. She is pulling herself up the wall: both arms are bent at the elbows at 90 degrees, the elbows pointing "
            "outward, both hands are at the level of her helmet, the body is pulled close to the wall. Her left knee is raised high with the left foot on "
            "a higher hold, her right leg is straight. Keep the same woman, helmet, clothes, harness, backpack, shoes, the same flat grey background "
            "and the same framing. Do not draw any climbing holds, no colored objects, no wall and nothing under or near the feet or hands: only the woman on the plain flat grey background. Exactly two legs and two arms.")

n, a_choix, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
debut = int(sys.argv[4]) if len(sys.argv) > 4 else 1
entree = os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png")
for t in range(debut, debut + tirages):
    sortie = os.path.join(ICI, "poses", f"g{n:02d}_PT{t}.png")
    q.modifier(entree, sortie, 8900 + 100 * n + t, CONSIGNE)
    print(sortie, flush=True)
