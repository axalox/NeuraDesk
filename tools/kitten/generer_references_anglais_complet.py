"""Les morceaux de phonèmes de kittenml (CMUdict + BART compris) pour le test de bout en bout de kitten_anglais.rs.

Usage : python generer_references_anglais_complet.py <depot HF kitten-tts-2-nano> <corpus.txt> <sortie.json>
"""
import json
import sys

from kittenml.kittentts2_tiny.frontend import Frontend

EXTRA = [
    "Kevin, Paul and Diego met Søren in Zürich; Xochitl said hello.", "Call 555-0199 or 42 now!", "A well-known gobbledygook-ish flibbertigibbet.",
    "Zxqv blorptastic wugglefrazz, quonkle-snerp.", "It's Kevin's car, and Diego's too.", "Привет мир \U0001F600 and 你好 mixed in.",
    "The café's naïve résumé: Ångström, Łódź, Æsop.", "Dr. Smith's 3rd place at 5:30pm on 12/25/2024 cost $1,234.56.",
    " ".join(["This is a fairly long sentence that keeps going to cross the phoneme limit."] * 12),
    "Short.", "", "   ", "!!!", "\u2603 \u2603", "Hello [world](/wˈɜːld/) and [again](+2).",
]


def main(depot, corpus, sortie):
    vocab = json.load(open(f"{depot}/vocab.json", encoding="utf-8"))
    fe = Frontend("v1", vocab, f"{depot}/g2p")
    textes = [l.rstrip("\n") for l in open(corpus, encoding="utf-8") if l.strip()][:120] + EXTRA
    cas = []
    for t in textes:
        chunks, rep = fe(t, "en")
        cas.append({"texte": t, "morceaux": chunks, "repli": [[w, p] for w, p, _ in rep.fallback], "ignores": rep.skipped})
    json.dump({"cas": cas}, open(sortie, "w", encoding="utf-8"), ensure_ascii=False, indent=0)
    print(len(cas), "cas;", sum(1 for c in cas if c["repli"]), "avec repli")


if __name__ == "__main__":
    main(*sys.argv[1:4])
