# Pose CLE d'un pas d'escalade : la meme grimpeuse que la pose de depart A, mais UN genou nettement plie, le pied pose plus haut, et le
# bras du cote oppose plie (traction). Wan 2.2 ne pliait pas la jambe quand on le lui demandait par le texte : on lui donne l'image de
# FIN (pose cle) et il n'a plus qu'a animer le passage A -> cle (VOL_FIN de ../super_heros_vol/video.py).
#   python poses_pas.py <n> <A_choix> <tirages> [debut]   -> poses/gNN_PG<k>.png   (« pas gauche », genou gauche leve vu de dos)
# Le pas DROIT est l'image MIROIR de la pose cle gauche : a n'utiliser que si le grimpeur est quasi symetrique (pas de materiel d'un seul cote).
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, "..", "super_heros_vol"))
sys.path.insert(0, ICI)
from comfy import envoyer_image, lancer, attendre, telecharger
from equipe import FOND
from poses import graphe_edit

PAS = ("The exact same climber, same face, same hair, same helmet, same clothes, same harness, same climbing gear, same position in the frame, "
       "seen exactly from behind, photorealistic. She is now in the middle of a climbing step: her LEFT knee is raised HIGH, bent at a sharp "
       "angle, the left thigh almost horizontal, the left lower leg bent back and the left foot placed on a higher hold beside the standing leg; "
       "her RIGHT leg is straight and supports her; her RIGHT arm is bent with the elbow pointing down, the right hand near the helmet pulling "
       "her up, and her LEFT arm reaches straight up. Exactly two legs and two feet are visible. ")

if __name__ == "__main__":
    n, a_choix, tirages = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    debut = int(sys.argv[4]) if len(sys.argv) > 4 else 1
    img = envoyer_image(os.path.join(ICI, "poses", f"g{n:02d}_A{a_choix}.png"))
    consigne = PAS + FOND + os.environ.get("POSE_EXTRA", "")
    ids = [(t, lancer(graphe_edit(img, consigne, 8500 + 100 * n + t))) for t in range(debut, debut + tirages)]
    for t, ident in ids:
        sortie = os.path.join(ICI, "poses", f"g{n:02d}_PG{t}.png")
        telecharger(attendre(ident, "16")["images"][0], sortie)
        print(sortie)
