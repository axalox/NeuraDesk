# Planche de revue d'un clip : une image sur <pas>.   python revue.py <sortie.png> <dossier_images> [pas] [colonnes]
import glob, os, sys
from PIL import Image, ImageDraw
fichiers = sorted(glob.glob(os.path.join(sys.argv[2], "*.png")))
pas = int(sys.argv[3]) if len(sys.argv) > 3 else 4
cols = int(sys.argv[4]) if len(sys.argv) > 4 else 8
choix = fichiers[::pas]
w, h = 150, 188
lignes = (len(choix) + cols - 1) // cols
p = Image.new("RGB", (w * cols, (h + 12) * lignes), (255, 255, 255))
d = ImageDraw.Draw(p)
for k, f in enumerate(choix):
    x, y = (k % cols) * w, (k // cols) * (h + 12)
    p.paste(Image.open(f).convert("RGB").resize((w, h), Image.LANCZOS), (x, y + 12))
    d.text((x + 2, y), str(k * pas), fill=(0, 0, 0))
p.save(sys.argv[1])
print(len(fichiers), "images,", len(choix), "sur la planche")
