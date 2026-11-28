# Pose cle de TRACTION : coudes nettement plies, mains pres du casque, corps tire vers le mur, genou gauche leve. La retouche gardait les bras
# tendus quand on ajoutait « bras plie » a une pose de pas : consigne dediee, tres explicite sur les bras.
#   python poses_traction.py <n> <A_choix> <tirages> [debut]   -> poses/gNN_PT<k>.png
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, "..", "super_heros_vol"))
sys.path.insert(0, ICI)
from comfy import envoyer_image, lancer, attendre, telecharger
from equipe import FOND
from poses import graphe_edit

TRACTION = ("The exact same climber, same face, same hair, same helmet, same clothes, same harness, same climbing gear, same position in the frame, "
            "seen exactly from behind, photorealistic. She is pulling herself up the wall: BOTH ARMS ARE BENT AT THE ELBOWS, the elbows bent to "
            "about 90 degrees and pointing outward and down, both hands gripping holds at the level of her helmet, the upper arms nearly horizontal, "
            "the shoulders raised and the body pulled close to the wall. Her LEFT knee is raised high and her left foot is placed on a higher "
            "hold, her right leg is straight. Exactly two legs and two feet are visible. ")

if __name__ == "__main__":
    n, a_choix, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    debut = int(sys.argv[4]) if len(sys.argv) > 4 else 1
    img = envoyer_image(os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png"))
    ids = [(t, lancer(graphe_edit(img, TRACTION + FOND, 8900 + 100 * n + t))) for t in range(debut, debut + tirages)]
    for t, ident in ids:
        sortie = os.path.join(ICI, "poses", f"g{n:02d}_PT{t}.png")
        telecharger(attendre(ident, "16")["images"][0], sortie)
        print(sortie)
