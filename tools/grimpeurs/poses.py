# Les deux poses de depart d'un grimpeur, sur fond gris uni (FLUX.2 Klein 4B).
#   python poses.py A <n> <tirages>    : texte -> image, de dos, en train de grimper
#   python poses.py S <n> <tirages>    : retouche guidee par la pose A, assis face a nous, jambes dans le vide
import os, sys
ICI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ICI, "..", "super_heros_vol"))
sys.path.insert(0, ICI)
from comfy import envoyer_image, lancer, attendre, telecharger
from equipe import GRIMPEURS, FOND
import depart_gris as dg

L, H = 768, 960
POSE_A = ("Photorealistic full-body photograph of {t}, seen exactly from behind, climbing up a vertical wall: both arms raised above the "
          "head reaching up, the right hand higher than the left, one foot lifted onto a foothold, body close to the wall. The wall itself is "
          "not visible. The whole body from the helmet to the shoes fits inside the frame with a margin, the climber occupies about 80 percent "
          "of the frame height. Sharp realistic details, natural soft light. ")
POSE_S = ("The exact same climber, same face, same hair, same helmet, same clothes, same harness and same climbing gear. "
          "Photorealistic. The climber now sits on the edge of an invisible horizontal ledge, seen from the front and slightly from the side, "
          "thighs horizontal, lower legs hanging down relaxed, hands resting beside the hips, leaning back slightly, looking toward the viewer, "
          "relaxed. The whole body fits inside the frame with a margin, the climber occupies about 75 percent of the frame height. "
          "There is NO ledge, NO seat, NO box and NO wall drawn: the climber sits on nothing visible. ")


def graphe_texte(consigne, graine):
    return {
        "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "flux-2-klein-4b.safetensors", "weight_dtype": "default"}},
        "2": {"class_type": "CLIPLoader", "inputs": {"clip_name": "qwen_3_4b.safetensors", "type": "flux2"}},
        "3": {"class_type": "VAELoader", "inputs": {"vae_name": "flux2-vae.safetensors"}},
        "7": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["2", 0], "text": consigne}},
        "9": {"class_type": "EmptyFlux2LatentImage", "inputs": {"width": L, "height": H, "batch_size": 1}},
        "10": {"class_type": "Flux2Scheduler", "inputs": {"steps": 4, "width": L, "height": H}},
        "11": {"class_type": "KSamplerSelect", "inputs": {"sampler_name": "euler"}},
        "12": {"class_type": "RandomNoise", "inputs": {"noise_seed": graine}},
        "13": {"class_type": "BasicGuider", "inputs": {"model": ["1", 0], "conditioning": ["7", 0]}},
        "14": {"class_type": "SamplerCustomAdvanced", "inputs": {"noise": ["12", 0], "guider": ["13", 0], "sampler": ["11", 0], "sigmas": ["10", 0], "latent_image": ["9", 0]}},
        "15": {"class_type": "VAEDecode", "inputs": {"samples": ["14", 0], "vae": ["3", 0]}},
        "16": {"class_type": "SaveImage", "inputs": {"images": ["15", 0], "filename_prefix": "grimpeurs/pose"}},
    }


def graphe_edit(image, consigne, graine):
    g = dg.graphe(image, graine)
    g["7"]["inputs"]["text"] = consigne
    for k in ("9", "10"):
        g[k]["inputs"].update(width=L, height=H)
    g["16"]["inputs"]["filename_prefix"] = "grimpeurs/pose"
    return g


if __name__ == "__main__":
    pose, n, tirages = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    sexe, tenue = GRIMPEURS[n]
    os.makedirs(os.path.join(ICI, "poses"), exist_ok=True)
    if pose == "A":
        consigne = POSE_A.format(t=tenue) + FOND + os.environ.get("POSE_EXTRA", "")
        ids = [(t, lancer(graphe_texte(consigne, 7000 + 100 * n + t))) for t in range(1, tirages + 1)]
    else:
        choix = os.environ.get("POSE_A_CHOIX", "1")
        img = envoyer_image(os.path.join(ICI, "poses", f"g{n:02d}_A{choix}.png"))
        consigne = POSE_S + FOND + os.environ.get("POSE_EXTRA", "")
        ids = [(t, lancer(graphe_edit(img, consigne, 8000 + 100 * n + t))) for t in range(1, tirages + 1)]
    for t, ident in ids:
        sortie = os.path.join(ICI, "poses", f"g{n:02d}_{pose}{t}.png")
        telecharger(attendre(ident, "16")["images"][0], sortie)
        print(sortie)
