# Ajoute les grimpeurs 3 a 12 a equipe.py (ecrit une seule fois).
import os
ICI = os.path.dirname(os.path.abspath(__file__))
chemin = os.path.join(ICI, "equipe.py")
s = open(chemin, encoding="utf8").read()
if "    3: (" in s:
    raise SystemExit("deja fait")
NOUVEAUX = '''    # 2026-11-28 « finir les escaladeurs : de la diversite, des piolets, differentes morphologies ». Regles tirees des echecs de la grimpeuse 1 :
    # materiel SYMETRIQUE et centre (le pas droit est le miroir du pas gauche), RIEN qui pende entre les jambes (lu comme une 3e jambe),
    # pantalon clair ou net contre le harnais. Les piolets : un dans chaque main, pic vers le haut, donc symetriques eux aussi.
    3: ("man", "a tall lean man mountaineer in his thirties, long limbs, narrow shoulders, red climbing helmet, bright orange insulated jacket, "
        "black mountaineering pants, a slim black harness with NO hanging gear, a compact grey backpack centered on his back, black mountaineering boots "
        "with crampons, holding one ice axe in each hand with the picks pointing up"),
    4: ("woman", "a stocky woman rock climber in her fifties, short grey hair under a teal climbing helmet, sturdy build with broad hips, "
        "dark purple long-sleeve technical shirt, light grey climbing pants, a slim black harness with NO hanging gear, a small chalk bag centered at the "
        "back of her belt, orange climbing shoes"),
    5: ("man", "a big heavyset man mountaineer in his forties, thick body and wide shoulders, shaved head under a dark green climbing helmet, "
        "yellow shell jacket, charcoal mountaineering pants, a slim black harness with NO hanging gear, a compact black backpack centered on his back, "
        "brown mountaineering boots with crampons, holding one ice axe in each hand with the picks pointing up"),
    6: ("woman", "a tall athletic Black woman mountaineer in her thirties, long braids tied in a bun under a white climbing helmet, "
        "purple fitted jacket, black mountaineering pants, a slim black harness with NO hanging gear, a compact teal backpack centered on her back, "
        "grey mountaineering boots with crampons, holding one ice axe in each hand with the picks pointing up"),
    7: ("man", "a thin lanky young man rock climber in his early twenties, messy brown hair under a blue climbing helmet, bright yellow short-sleeve "
        "t-shirt, olive green climbing pants, a slim black harness with NO hanging gear, a small white chalk bag centered at the back of his belt, "
        "white climbing shoes"),
    8: ("woman", "a petite short woman rock climber in her twenties, long black ponytail under a pink climbing helmet, light blue sleeveless top, "
        "black leggings clearly darker than a white harness, a slim white climbing harness with NO hanging gear, a small chalk bag centered at the back "
        "of her belt, yellow climbing shoes"),
    9: ("man", "an older stocky man mountaineer in his sixties, thick white beard, broad round body, orange helmet, bright red parka, "
        "dark grey mountaineering pants, a slim black harness with NO hanging gear, a compact blue backpack centered on his back, black mountaineering "
        "boots with crampons, holding one ice axe in each hand with the picks pointing up"),
    10: ("woman", "a muscular woman mountaineer in her thirties, red hair in a braid under a black climbing helmet, bright blue shell jacket, "
         "light grey mountaineering pants, a slim black harness with NO hanging gear, a compact orange backpack centered on her back, dark red "
         "mountaineering boots with crampons, holding one ice axe in each hand with the picks pointing up"),
    11: ("man", "a muscular dark-skinned man rock climber in his thirties, short hair under an orange climbing helmet, plain light grey t-shirt, "
         "dark blue climbing pants, a slim black harness with NO hanging gear, a small black chalk bag centered at the back of his belt, "
         "red climbing shoes"),
    12: ("woman", "a curvy plus-size woman rock climber in her forties, curly brown hair under a lime green climbing helmet, coral pink "
         "long-sleeve technical top, dark navy climbing pants, a slim black harness with NO hanging gear, a small chalk bag centered at the back of her "
         "belt, white climbing shoes"),
'''
fin = s.index("}\nFOND")
s = s[:fin] + NOUVEAUX + s[fin:]
open(chemin, "w", encoding="utf8", newline="\n").write(s)
print("ok")
