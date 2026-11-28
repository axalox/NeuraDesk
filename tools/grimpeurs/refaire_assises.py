# Les poses assises de femmes derivaient vers un visage d'homme (Klein retouche depuis la pose de dos, ou le sexe ne se voit pas) :
# on redonne la description COMPLETE du personnage, sexe en tete.   python refaire_assises.py <n>...  (4 tirages : S1..S4)
import os, subprocess, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, ICI)
from equipe import GRIMPEURS
for n in map(int, sys.argv[1:]):
    sexe, tenue = GRIMPEURS[n]
    extra = (f" IMPORTANT: the person is {tenue}. The person is clearly a {sexe}, with a {sexe}'s face, hair and body shape, exactly as described. "
             "Keep every detail of the described clothes and gear.")
    subprocess.run([sys.executable, "-I", os.path.join(ICI, "poses.py"), "S", str(n), "4"],
                   env=dict(os.environ, POSE_A_CHOIX="10", POSE_EXTRA=extra), check=False)
    print(n, "refait", flush=True)
print("FINI")
