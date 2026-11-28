# Pose assise « propre » : mesure la ligne du rebord que Klein a dessine (c'est la ligne d'assise), puis
# detoure la personne (BiRefNet) et la recolle sur le fond gris de la pose de dos (pas de rebord pour Wan).
#   python propre.py <n> <choix_A> <choix_S>   ->  poses/gNN_Spropre.png  et  poses/gNN_assise.txt
import os, sys
import numpy as np
from PIL import Image
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, "..", "super_heros_vol"))
import detourer_ia as ia

n, a, s = int(sys.argv[1]), sys.argv[2], sys.argv[3]
img = Image.open(os.path.join(ICI, "poses", f"g{n:02d}_S{s}.png")).convert("RGB")
rgb = np.asarray(img)
h, l = rgb.shape[:2]
# la ligne du rebord : plus fort saut de gris dans la marge gauche (fond seul), entre 40 % et 75 % de la hauteur
marge = rgb[:, : int(0.06 * l)].mean(axis=(1, 2))
saut = np.abs(np.diff(np.convolve(marge, np.ones(5) / 5, mode="same")))
y0, y1 = int(0.40 * h), int(0.75 * h)
rebord = y0 + int(np.argmax(saut[y0:y1]))
a_img = np.asarray(Image.open(os.path.join(ICI, "poses", f"g{n:02d}_A{a}.png")).convert("RGB"))
coins = np.concatenate([a_img[:12, :12].reshape(-1, 3), a_img[:12, -12:].reshape(-1, 3)])
fond = np.median(coins, 0)
alpha = ia.nettoyer(ia.alpha_de([img])[0])[..., None]
sortie = (rgb * alpha + fond * (1 - alpha)).clip(0, 255).astype(np.uint8)
Image.fromarray(sortie).save(os.path.join(ICI, "poses", f"g{n:02d}_Spropre.png"))
open(os.path.join(ICI, "poses", f"g{n:02d}_assise.txt"), "w").write(f"{rebord / h:.4f}\n")
print("grimpeur", n, "rebord a", rebord, "/", h, f"= {rebord / h:.3f} ; fond", fond)
