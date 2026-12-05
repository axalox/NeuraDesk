"""Références du G2P BART anglais de Kitten : `references_bart.json` = {mot: phonèmes}.

Reproduit EXACTEMENT `Fallback._bart` de kittenml (glouton, `max_length=max_position_embeddings`,
coupe des mots de plus de 62 lettres, substitutions finales ɾ→T et ʔ→t). Demande torch et transformers :
`python generer_references_bart.py <dossier_g2p_bart_en_us> <sortie.json>`.
"""
import json, os, random, re, sys

import torch
from transformers import BartForConditionalGeneration

MOTS = """photosynthesis kitten neuradesk xylophone quokka bioluminescence zygote Reykjavik Schwarzenegger
cwm rhythm syzygy onomatopoeia microservice kubernetes webview chromium sherpa onnx espeak ferloom
tsunami wasabi karaoke pneumonia gnocchi quinoa cappuccino lieutenant colonel worcestershire
a b q zz abc ab ox aardvark eleventyone floccinaucinihilipilification""".split()


def main(dossier, sortie):
    modele = BartForConditionalGeneration.from_pretrained(dossier, local_files_only=True).eval()
    cfg = modele.config
    g2i = {c: i for i, c in enumerate(cfg.grapheme_chars) if i > 3}
    i2p = {i: c for i, c in enumerate(cfg.phoneme_chars) if i > 3}
    longueur = cfg.max_position_embeddings

    def bart(mot):
        out, pas = [], longueur - 2
        for i in range(0, len(mot), pas):
            ids = torch.tensor([[1] + [g2i[c] for c in mot[i:i + pas]] + [2]])
            with torch.no_grad():
                gen = modele.generate(input_ids=ids, max_length=longueur, num_beams=1, do_sample=False)
            out.append("".join(i2p.get(int(t), "") for t in gen[0]))
        return "".join(out).replace("ɾ", "T").replace("ʔ", "t")

    random.seed(7)
    lettres = list(g2i)
    mots = list(MOTS)
    mots += ["".join(random.choice("abcdefghijklmnopqrstuvwxyz") for _ in range(random.randint(2, 14))) for _ in range(150)]
    mots += ["".join(random.choice("abcdefghijklmnopqrstuvwxyz'-.") for _ in range(random.randint(60, 140))) for _ in range(6)]
    mots += ["".join(random.choice(lettres) for _ in range(random.randint(3, 12))) for _ in range(60)]
    mots += ["a" * 61, "a" * 62, "a" * 63, "ab" * 62]
    ref = {}
    for m in mots:
        if all(c in g2i for c in m):
            ref[m] = bart(m)
    json.dump({"grapheme_chars": cfg.grapheme_chars, "phoneme_chars": cfg.phoneme_chars, "mots": ref},
              open(sortie, "w", encoding="utf-8"), ensure_ascii=False, indent=0)
    print(len(ref), "mots ;", sum(1 for v in ref.values() if v), "non vides")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
