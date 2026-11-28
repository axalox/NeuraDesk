# Choisit pour un grimpeur la variante du clip 3 (cycle3.py) dont les bras et la jambe sont le MIEUX synchronises (plus petit decalage mesure),
# puis assemble sa boucle (assembler_cycle3.py).   python assembler_auto.py <n>
import glob, os, re, subprocess, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, ICI)
from mesure_phase import courbes, instant
n = int(sys.argv[1])
IM = os.path.join(ICI, "..", "super_heros_vol", "images")
meilleur = None
for d in sorted(glob.glob(os.path.join(IM, f"gr_c3_v*_g{n:02d}"))):
    v = int(re.search(r"c3_v(\d+)_", d).group(1))
    m, p = courbes(d)
    ecart = abs(instant(m, 0.5) - instant(p, 0.5))
    print(f"variante {v} : decalage {ecart}")
    if meilleur is None or ecart < meilleur[0]:
        meilleur = (ecart, v)
print("variante retenue :", meilleur[1])
subprocess.run([sys.executable, "-I", os.path.join(ICI, "assembler_cycle3.py"), str(n), str(meilleur[1])], check=True)
