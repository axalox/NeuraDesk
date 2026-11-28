# Pour chaque grimpeur : A9 = pose neutre retenue, A10 = pose « bras plies » retenue (depart de la boucle ET du clip d'assise), puis 3 poses assises (Klein).
import os, shutil, subprocess, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, ICI)
from choisies import CHOIX
P = os.path.join(ICI, "poses")
for n, (nn, pg, pb) in CHOIX.items():
    shutil.copyfile(os.path.join(P, f"g{n:02d}_N{nn}.png"), os.path.join(P, f"g{n:02d}_A9.png"))
    shutil.copyfile(os.path.join(P, f"g{n:02d}_PB{pb}.png"), os.path.join(P, f"g{n:02d}_A10.png"))
    if not os.path.isfile(os.path.join(P, f"g{n:02d}_S3.png")):
        subprocess.run([sys.executable, "-I", os.path.join(ICI, "poses.py"), "S", str(n), "3"], env=dict(os.environ, POSE_A_CHOIX="10"), check=False)
    print(n, "poses pretes", flush=True)
print("FINI")
