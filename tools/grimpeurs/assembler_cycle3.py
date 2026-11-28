# Boucle de montee en trois temps (cycle3.py) :  1) il deplie les bras  2) il plie une jambe  3) il plie les bras ET deplie les jambes -> il PROGRESSE.
#   python assembler_cycle3.py <n> <variante_du_clip_3> [decalage_bras]    -> images/gr_mon_gNN (+ phases.txt : seul le temps 3 progresse)
#
# ⚠️ Wan ne synchronise pas bras et jambes : dans le clip 3 la jambe se tend d'abord (images 1-10), les bras ne plient qu'ensuite (8-14). On les
# resynchronise ICI : le BAS du corps (sous la ceinture) garde le temps du clip, le HAUT (bras, tete, torse) est pris `decalage` images plus tot ;
# jonction douce a la taille (le torse ne bouge presque pas). On coupe ensuite l'immobilite d'avant le mouvement (clip 2) et d'apres (clip 3).
import glob, os, sys
import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mesure_phase import courbes

IMAGES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "super_heros_vol", "images")
TAILLE_Y = 336          # ligne de la ceinture, en pixels des clips (576 x 720)
MINI = 9                # un temps dure au moins ce nombre d'images (sinon le geste serait trop vif)
FLOU = 12               # demi-hauteur de la jonction

n, variante = int(sys.argv[1]), sys.argv[2]
charger = lambda nom: [np.asarray(Image.open(f).convert("RGB"), np.float32) for f in sorted(glob.glob(os.path.join(IMAGES, f"gr_{nom}_g{n:02d}", "*.png")))]
c1, c2, c3 = charger("c1"), charger("c2"), charger(f"c3_v{variante}")
assert len(c1) == len(c2) == len(c3) == 17, (len(c1), len(c2), len(c3))


def premier(condition, defaut=16):
    """Premier indice vrai ; `defaut` s'il n'y en a aucun (np.argmax rendrait 0 : un clip coupe a 1 image — bug vu sur les grimpeurs a piolets, dont
    les bras se mesurent mal)."""
    return int(np.argmax(condition)) if np.any(condition) else defaut


def instant(courbe, part):
    return int(np.argmax(courbe >= part))


# Courbes mesurees (mesure_phase.py) : bras (0 = tendus, 1 = plies) et pied leve (0 = leve, 1 = au sol), image par image
mains3, pied3 = courbes(os.path.join(IMAGES, f"gr_c3_v{variante}_g{n:02d}"))
mesure = instant(mains3, 0.5) - instant(pied3, 0.5)
# Un decalage enorme (> DECALAGE_MAX) vient d'une mesure des bras qui a echoue (piolets, bras caches) : on ne decale pas plus que ca.
DECALAGE_MAX = 6
decalage = int(sys.argv[3]) if len(sys.argv) > 3 else min(max(mesure + 1, 0), DECALAGE_MAX)
print(f"clip 3 : les jambes sont a mi-course a l'image {instant(pied3, 0.5)}, les bras a l'image {instant(mains3, 0.5)} -> bras pris {decalage} images plus tot")

# Temps 3 : bas = image k, haut (bras, torse, tete) = image k + decalage
masque = np.clip((np.arange(720) - (TAILLE_Y - FLOU)) / (2 * FLOU), 0, 1)[:, None, None]   # 0 en haut (image du haut), 1 en bas
synchro = [(1 - masque) * c3[min(k + decalage, 16)] + masque * c3[k] for k in range(17)]
bras = np.array([mains3[min(k + decalage, 16)] for k in range(17)])
fin3 = min(max(premier((bras >= 0.97) & (pied3 >= 0.97), premier(pied3 >= 0.97)) + 1, MINI), 16)       # on garde une image d'arret apres la fin du mouvement
synchro = synchro[:min(fin3 + 1, 17)]
# Temps 2 : on retire l'immobilite du debut (le pied n'a pas encore decolle)
_, pied2 = courbes(os.path.join(IMAGES, f"gr_c2_g{n:02d}"))
debut2 = max(0, premier(pied2 > 0.1, 0) - 2)
fin2 = min(max(premier(pied2 >= 0.97) + 1, debut2 + MINI), 16)
c2 = c2[debut2:fin2 + 1]
# Temps 1 : les bras sont tendus avant la fin du clip, ensuite plus rien ne bouge
mains1, _ = courbes(os.path.join(IMAGES, f"gr_c1_g{n:02d}"))
fin1 = min(max(premier(mains1 >= 0.97) + 1, MINI), 16)
c1 = c1[:fin1 + 1]
print(f"clip 1 : {len(c1)} images (fin coupee a {fin1}) ; clip 2 : {len(c2)} (de {debut2} a {fin2}) ; clip 3 : {len(synchro)} (fin coupee a {fin3})")

moitie = c1[:-1] + c2[:-1] + synchro[:-1]
# Il PROGRESSE quand la jambe se TEND (retour utilisateur 2026-11-28 : « plier les bras et deplier les jambes et progresser a ce moment la ») :
# poids 0 tant que le genou est leve, 1 quand la jambe est tendue, rampe entre les deux. (Avec des piolets le clip 3 garde parfois le genou leve
# au debut : marquer tout le clip « progresse » ferait monter genou plie.)
rampe = [float(np.clip((pied3[k] - 0.25) / 0.5, 0.0, 1.0)) for k in range(len(synchro) - 1)]
rampe = [float(v) for v in np.maximum.accumulate(rampe)]     # monotone : une mesure qui retombe (bruit) ferait compter UNE traction de plus
if sum(rampe) < 0.25 * len(rampe):      # mesure du pied inutilisable (fond parasite, piolets) : on retombe sur les 60 % de fin du clip 3
    depart = int(0.4 * len(rampe))
    rampe = [0.0] * depart + [1.0] * (len(rampe) - depart)
    print("mesure du pied inutilisable : progression sur la fin du clip 3")
poids_moitie = [0.0] * (len(c1) - 1 + len(c2) - 1) + rampe
dernier = synchro[-1]
suite = [(a, False) for a in moitie] + [(a, True) for a in moitie]
poids = poids_moitie + poids_moitie
sortie = os.path.join(IMAGES, f"gr_mon_g{n:02d}")
os.makedirs(sortie, exist_ok=True)
for ancien in glob.glob(os.path.join(sortie, "*")):     # OneDrive verrouille parfois le dossier : on le garde et on le vide
    os.remove(ancien)
for k, (a, miroir) in enumerate(suite + [suite[0]]):    # la derniere (= la premiere) : sequence.py la retire
    im = a[:, ::-1] if miroir else a
    Image.fromarray(np.clip(im, 0, 255).astype(np.uint8)).save(os.path.join(sortie, f"{k:04d}.png"))
with open(os.path.join(sortie, "phases.txt"), "w") as f:
    f.write(",".join(str(p) for p in poids))
print(n, len(suite), "images de boucle ; progresse pendant", round(sum(poids)), "d'entre elles")
