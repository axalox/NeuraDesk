"""Génère `references.json` : la vérité de terrain de Kitten TTS 2 pour les tests Rust.

Pour chaque langue et chaque texte d'essai, on enregistre ce que fait le code
d'ORIGINE (paquet `kittenml`) :

* `appels_espeak` : chaque appel à `espeak_TextToPhonemes` que `phonemizer` a fait
  (texte envoyé, voix, sortie brute) — le test Rust pur REJOUE ces réponses ;
* `phonemes` : les morceaux de phonèmes finaux (après e2m, FOLD, filtre du vocabulaire) ;
* `jetons` : les identifiants du modèle pour chaque morceau ;
* `style` : l'indice de la ligne de style choisie (selon le nombre de jetons) ;
* `sortie` (seulement avec --modele) : ce que rend le modèle ONNX int8 pour le
  premier morceau — nombre d'échantillons, durées, pour comparer au Rust/ORT.

Lancer : `python generer_references.py <dossier_de_travail>` avec le paquet
`kittenml` (sans torch) installé dans l'interpréteur — voir la mémoire du projet.
⛔ Python réécrit `\\n` et `\\r` écrits dans des sources Rust : ce fichier est du Python.
"""
import json
import os
import sys

import numpy as np

TEXTES = {
    "fr": [
        "Bonjour, vous avez reçu un nouveau message de Marie. Le rendez-vous est confirmé pour demain à neuf heures.",
        "épi, il, lyre, midi",
        "Il fait beau aujourd'hui ; nous sortons. Tu viens avec nous ?",
        "« Bonjour » dit-il (vraiment) !",
        "Le prix est de 3,5 euros, soit 1.000 fois moins.",
        "Attention : la batterie est faible (15 %).",
        "Salut",
        "Ça va ?! Oui... très bien !",
        "Le 5 décembre 2026 à 14 h 30, rendez-vous au 12 rue de la Paix.",
    ],
    "de": [
        "Guten Morgen, Sie haben eine neue Nachricht von Maria erhalten.",
        "Das Wetter ist heute schön; wir gehen spazieren. Kommst du mit?",
        "Der Termin ist für morgen um neun Uhr bestätigt.",
        "Achtung: Der Akku ist schwach (15 %).",
        "Straße, Käse, schön, Übung",
    ],
    "es": [
        "Buenos días, ha recibido un nuevo mensaje de María.",
        "Hace buen tiempo hoy; salimos a pasear. ¿Vienes con nosotros?",
        "La cita está confirmada para mañana a las nueve.",
        "¡Atención! La batería está baja (15 %).",
        "niño, calle, jugar, queso",
    ],
    "it": [
        "Buongiorno, hai ricevuto un nuovo messaggio da Maria.",
        "Oggi fa bel tempo; usciamo a passeggiare. Vieni con noi?",
        "L'appuntamento è confermato per domani alle nove.",
        "Attenzione: la batteria è scarica (15 %).",
        "gnocchi, ciao, famiglia, pizza",
    ],
    "pt": [
        "Bom dia, você recebeu uma nova mensagem de Maria.",
        "Hoje o tempo está bom; vamos passear. Você vem conosco?",
        "A reunião está confirmada para amanhã às nove horas.",
        "Atenção: a bateria está fraca (15 %).",
        "coração, ninho, lhe, chuva",
    ],
    "ru": [
        "Доброе утро, вы получили новое сообщение от Марии.",
        "Сегодня хорошая погода; мы идём гулять. Ты идёшь с нами?",
        "Встреча подтверждена на завтра в девять часов.",
        "Внимание: батарея разряжена (15 %).",
        "щи, ёлка, жизнь, юла",
    ],
    "hi": [
        "नमस्ते, आपको मारिया से एक नया संदेश मिला है।",
        "आज मौसम अच्छा है; हम टहलने जा रहे हैं। क्या आप हमारे साथ आएँगे?",
        "बैठक कल सुबह नौ बजे के लिए पक्की है।",
        "ध्यान दें: बैटरी कम है (15 %)।",
    ],
}

VOIX = {"fr": "juliette", "de": "anna", "es": "sofia", "it": None, "pt": None, "ru": None, "hi": None, "en": "eleanor"}


def main(sortie):
    from kittenml import KittenTTS
    from phonemizer.backend.espeak.wrapper import EspeakWrapper

    m = KittenTTS("KittenML/kitten-tts-2-nano")
    appels = []
    original = EspeakWrapper.text_to_phonemes

    def espion(self, text, tie=False):
        res = original(self, text, tie)
        appels.append({"voix": getattr(self.voice, "identifier", None) or getattr(self.voice, "language", None),
                       "langue": getattr(self.voice, "language", None), "texte": text, "tie": bool(tie), "sortie": res})
        return res

    EspeakWrapper.text_to_phonemes = espion
    m.phonemize("Bonjour.", "fr")  # charge espeak (le paquet déclare alors la bibliothèque)
    ref = {"espeak": ".".join(map(str, EspeakWrapper().version)), "vocab": m.vocab, "langues": {}}
    for lang, textes in TEXTES.items():
        voix = VOIX.get(lang) or m.voices(lang)[0]["key"]
        cas = []
        for t in textes:
            appels.clear()
            chunks = m.phonemize(t, lang)
            brut = list(appels)
            jetons = [m._tokens(c) for c in chunks]
            style = [min(len(j) - 1, 509) for j in jetons]
            entree = {"texte": t, "appels_espeak": brut, "phonemes": chunks, "jetons": jetons, "style": style}
            if chunks:
                _, key = m.resolve_voice(voix, lang)
                pack = m._pack(lang, key)
                wav, dur = m._run(lang, jetons[0], pack[style[0]][None], 1.0)
                entree["sortie"] = {"voix": key, "echantillons": int(np.asarray(wav).size),
                                    "durees": [int(x) for x in np.asarray(dur).ravel()],
                                    "crete": float(np.abs(wav).max())}
            cas.append(entree)
        ref["langues"][lang] = {"voix": voix, "cas": cas}
        print(lang, len(cas), "cas")
    with open(os.path.join(sortie, "references.json"), "w", encoding="utf-8") as f:
        json.dump(ref, f, ensure_ascii=False, indent=1)
    print("écrit", os.path.join(sortie, "references.json"))


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else ".")
