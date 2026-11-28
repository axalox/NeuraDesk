# Pose NEUTRE symetrique d'un grimpeur : les deux pieds au meme niveau, les deux bras tendus en l'air. Sert de debut/fin aux pas
# (poses_pas.py) : le pas droit est l'image miroir du pas gauche, il faut donc que la pose de repos soit (presque) symetrique.
#   python pose_neutre.py <n> <A_choix> <tirages>   -> poses/gNN_N<k>.png
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, "..", "super_heros_vol"))
sys.path.insert(0, ICI)
from comfy import envoyer_image, lancer, attendre, telecharger
from equipe import FOND
from poses import graphe_edit

NEUTRE = ("The exact same climber, same face, same hair, same helmet, same clothes, same harness, same climbing gear, same position in the frame, "
          "seen exactly from behind, photorealistic. She is standing on the wall in a perfectly symmetrical rest pose: both feet flat on the same "
          "level, shoulder width apart, both legs straight, both arms stretched straight up with both hands at the same height. "
          "Exactly two legs and two feet are visible. ")

if __name__ == "__main__":
    n, a_choix, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    img = envoyer_image(os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png"))
    ids = [(t, lancer(graphe_edit(img, NEUTRE + FOND, 8700 + 100 * n + t))) for t in range(1, tirages + 1)]
    for t, ident in ids:
        sortie = os.path.join(ICI, "poses", f"g{n:02d}_N{t}.png")
        telecharger(attendre(ident, "16")["images"][0], sortie)
        print(sortie)
