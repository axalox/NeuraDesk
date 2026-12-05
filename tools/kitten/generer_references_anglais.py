"""Références de l'anglais de Kitten (misaki 0.9.4 + spaCy en_core_web_sm) -> references_anglais.json.

- `phrases` : jetons spaCy (texte, étiquette, espace) ET sortie de misaki. Le repli (mots inconnus des
  lexiques) est remplacé par un marqueur fixe, pour tester le port sans BART : "?" + le mot.
- `nombres` : num2words (cardinal, ordinal, année, décimal).
- `subtokens` : misaki.en.subtokenize.
Usage : python generer_references_anglais.py <corpus.txt> <sortie.json>   (venv 3.12, misaki 0.9.4)
"""
import json, sys
from num2words import num2words
from misaki import en
from kittenml.kittentts2_tiny.frontend import tts_norm

STRESS = [
    "(e.g.) it's 5pm: don't U.S.A. a.m. :) <3 x-ray", "Hello,world!How are you?I'm fine.", "can't've won't y'all'd've ain't 'tis 'twas",
    "Mr. Smith's dog (aged 3) isn't here; Dr. Who's \"friend\" said: 'no'.", "e-mail co-operate state-of-the-art 1990s 10:30am",
    "Visit http://example.com/a?b=1&c=2, or www.test.org/x_y. Email me@x.io!", "  leading   spaces\tand\ttabs\nnewline\n\nblank  ", "...wait--what?!? Really...",
    "$5.00 €3 £4.50 ¥10 50% #hashtag @user 3/4 a+b=c", "Café naïve résumé Über Æsop Łódź İstanbul", "“Smart quotes” and ‘single’, it’s — dash – en.",
    "I've you'll she'd we're they've it's ' s 's '", "Ph.D. M.D. B.Sc. i.e. vs. etc. approx. St. Louis, Mt. Fuji", "(hello) [world] {again} <tag> \"quoted\" 'single'",
    "A B C D. E.F.G. H.I.J.K", "1,000,000.50 3.14159 1e10 0x1F 1_000 12:30:45 2026-12-05", "lol :D ;) :-( XD <3 :/ :p", "A B non-breaking space and em space",
    "Don’t won’t shan’t O’Neil D’Artagnan rock ’n’ roll", "He said \"hi\".She left.(Quietly)", "word" + "-word" * 5, "x" * 120, "Caps LOCK DON'T SHOUT", "the the the", "",
    "Mrs. Dalloway's \"party\"... isn't (really) over; it's 5 p.m.!", "Wi-Fi iPhone eBay McDonald's O'Brien's", "e.g.,i.e.;etc.:", "Tel: +1 (555) 123-4567 ext.42",
    "¿Qué?¡Sí! 你好世界 مرحبا \U0001F600 ☃", "Nov. Dec. Jan. Sept. Tues. Wed.", "'Cause 'cos 'bout 'em 'nuff", "ma'am y'know gonna wanna gotta lemme dunno",
]

def marqueur(tk):
    return "?" + tk.text, 2

def main(corpus, sortie):
    phrases = [l.rstrip("\n") for l in open(corpus, encoding="utf-8") if l.strip()]
    g = en.G2P(trf=False, british=False, fallback=marqueur, unk="")
    out = []
    for s in phrases:
        norme = tts_norm.normalize(s)
        texte, _, feats = en.G2P.preprocess(norme)
        doc = g.nlp(texte)
        jetons = [[t.text, t.tag_, t.whitespace_] for t in doc]
        ps, _ = g(norme)
        out.append({"texte": s, "norme": norme, "jetons": jetons, "phonemes": ps})
    cas = ["It cost $5.99 at the store.", "Dr. Smith lives on St. Paul St.", "The meeting is at 3:45pm on 2026-10-13.",
           "NASA's budget rose 12% to $24.5B.", "Chapter IV, section 3b.", "Call 555-0123 ext. 42.", "He ran 5km in 22min.",
           "The temperature is -3°C today.", "e.g. apples, i.e. fruit, etc.", "She owns 1,234 books & 7 cats.",
           "Flight AA1234 departs from JFK at 07:05.", "Version 2.0.1 fixes 3/4 of the bugs.", "Revenue grew 150% to $1.2B in Q3 2025.",
           "Mix 250ml water with 1.5kg flour at 180°C.", "Visit https://example.com or email a@b.com.",
           "The 3rd of May, 1999 — see pages 10-15.", "Meet at 9am or 11 p.m. Tue., Jan. 5th; it's 14:30 yesterday.",
           "On 12/25/99 and 2026-13-45 and May 5, 2026; 1/2 and 7/0 and 5 1/2.", "Mr. Brown paid $1,234.50, $5K, $3.5M and €20 for 2nd 1,000 items.",
           "Hello, in the morning -5 degrees, 10–20 kg, +1 (555) 123-4567 or 555.123.4567.", "Ave. Rd. Blvd. No. 5 Nos. 6-7 Fri. Mon., Dec. vs. 3 vs 4",
           "World War II and chapter xii, Type III; the 21st century & 3,500 words… “quoted” ‘single’ café"]
    norm = [{"texte": c, "norme": tts_norm.normalize(c)} for c in cas]
    nombres = {"cardinal": {}, "ordinal": {}, "annee": {}, "decimal": {}}
    for n in list(range(0, 130)) + [199, 200, 201, 999, 1000, 1001, 1100, 1234, 1900, 1999, 2000, 2005, 2010, 2026, 9999,
                                    10000, 12345, 100000, 123456, 1000000, 1234567, 999999999, 1000000000, 12345678901]:
        nombres["cardinal"][str(n)] = num2words(n)
        nombres["ordinal"][str(n)] = num2words(n, to="ordinal")
        if n < 100000:
            nombres["annee"][str(n)] = num2words(n, to="year")
    for d in ["0.5", "3.14", "0.05", "10.25", "123.456", "1.0", "2.50", "0.001", "99.99"]:
        nombres["decimal"][d] = num2words(float(d))
    subs = {}
    import regex
    for s in phrases:
        for w in s.split():
            subs[w] = en.subtokenize(w)
    bruts = [{"texte": c, "jetons": [[t.text, t.tag_, t.whitespace_] for t in g.nlp(c)]} for c in STRESS]
    json.dump({"phrases": out, "bruts": bruts, "normalisations": norm, "nombres": nombres, "subtokens": subs}, open(sortie, "w", encoding="utf-8"), ensure_ascii=False)
    print(len(out), "phrases;", len(subs), "mots")

main(sys.argv[1], sys.argv[2])
