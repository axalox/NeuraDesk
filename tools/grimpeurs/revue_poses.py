# Planche contact des poses d'un grimpeur : python revue_poses.py <sortie.png> g01_A g02_A ...
import glob, os, sys
from PIL import Image, ImageDraw
ICI = os.path.dirname(os.path.abspath(__file__))
fichiers = []
for prefixe in sys.argv[2:]:
    fichiers += sorted(glob.glob(os.path.join(ICI, "poses", prefixe + "*.png")))
w, h = 240, 300
planche = Image.new("RGB", (w * 4, (h + 16) * ((len(fichiers) + 3) // 4)), (255, 255, 255))
d = ImageDraw.Draw(planche)
for k, f in enumerate(fichiers):
    x, y = (k % 4) * w, (k // 4) * (h + 16)
    planche.paste(Image.open(f).convert("RGB").resize((w, h), Image.LANCZOS), (x, y + 16))
    d.text((x + 4, y + 2), os.path.basename(f), fill=(0, 0, 0))
planche.save(sys.argv[1])
print(len(fichiers), "images ->", sys.argv[1])
