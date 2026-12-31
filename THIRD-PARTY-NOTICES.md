# NeuraDesk — licences des composants tiers

NeuraDesk est distribué sous **GNU General Public License, version 3 ou ultérieure**
(`GPL-3.0-or-later`) : le texte intégral est dans [`LICENSE`](LICENSE).

Ce fichier rassemble les mentions que les licences des composants tiers **exigent de
joindre à toute copie distribuée**. Il accompagne chaque archive publiée, à côté de
`LICENSE`.

> **Source :** le code source correspondant est publié sur
> <https://github.com/axalox/NeuraDesk>, et chaque archive portable correspond à un
> tag de release (`portable-AAAA-MM-JJ`) de ce dépôt (GPLv3, §6(d)).

---

## 1. Icônes

Cinq jeux différents alimentent `TopbarIcons/` et les data-URI de
`assets/popups/style.css`. Tous sont sous licence MIT, et **les PNG/SVG sont
incorporés dans `neuradesk.exe`** (`include_bytes!`) : c'est pourquoi ces mentions
doivent voyager avec le binaire.

| Jeu | Auteur | Où | Licence | Joint sous |
|---|---|---|---|---|
| Iconsax (style Outline) | Vuesax / Erfan Khadivar | `TopbarIcons/*.png`, `TopbarIcons/svg/` | MIT | `LICENSE-iconsax.txt` |
| Keyline Icons | keylineicons.com | `TopbarIcons/*.png`, `TopbarIcons/svg/keyline-icons/` | MIT | `LICENSE-keyline-icons.txt` |
| Fluent Emoji | Microsoft Corporation | `TopbarIcons/fluent_couleur/`, `fluent_3d/` | MIT | `LICENSE-fluentui-emoji.txt` |
| Energy Icons | Sam Passmore (2026) | `TopbarIcons/energy/` | MIT | `LICENSE-energy-icons.txt` |
| Phosphor Icons | Phosphor Icons (2023) | data-URI dans `assets/popups/style.css` | MIT | voir le texte ci-dessous |

### Texte de la licence MIT — commun aux cinq jeux

```
MIT License

Copyright (c) ERFAN KHADIVAR                    (Iconsax)
Copyright (c) Keyline Icons                     (Keyline Icons)
Copyright (c) Microsoft Corporation             (Fluent Emoji)
Copyright (c) 2026 Sam Passmore                 (Energy Icons)
Copyright (c) 2023 Phosphor Icons               (Phosphor Icons)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

⚠️ Les textes intégraux d'origine, non reformatés, sont joints à l'archive sous les
quatre noms du tableau. Phosphor n'a pas de fichier d'origine dans le dépôt : le bloc
ci-dessus **est** sa mention, et il accompagne `assets/popups/style.css` où les SVG
sont inlinés en data-URI.

### Glyphes dessinés

Les icônes listées comme « dessinées » dans `TopbarIcons/SOURCE.md` (`theme.png`,
`night_light.png`, `calendar.png`, `printer.png`, `image_editor.png`, `couleurs.png`,
`kaomoji.png`) sont produites par le code de ce dépôt : elles sont couvertes par la
GPLv3, comme le reste du programme. Les dessins d'appoint des thèmes en couleur vivent
dans `TopbarIcons/dessins/` (`scanner.png`, `alimentation.png`).

### Thème « Symboles » — retiré le 2026-10-28

Ce thème et ses 41 PNG étaient des **rendus de `seguiemj.ttf`**, la police emoji livrée
avec Windows. Des images de glyphes d'une police Microsoft ne se redistribuent pas comme
jeu d'actifs : ils ont été **retirés du programme et du dépôt**, et le thème n'est plus
proposé. Les thèmes en couleur sont désormais les deux « Fluent Emoji » (MIT), ci-dessus.

### Thème « Fluent » — aucune police n'est livrée

Le thème « Fluent » dessine ses icônes avec **Segoe Fluent Icons**, lue **sur le système
de l'utilisateur** au moment du rendu. Aucun fichier de police n'est copié, ni dans le
dépôt, ni dans l'exe, ni dans l'archive : si la police est absente, le thème retombe sur
« NeuraDesk ».

### Personnages de la mascotte — page-mascot

Les 64 personnages de `assets/popups/mascottes/` (52 du site, 5 styles du renard et 7 autres du dossier `characters/`),
leurs vignettes et l'icône `mascotte.png` (dans les quatre jeux d'icônes) sont tirées
de **page-mascot**, © 2026 Kamran Ahmed (`github.com/nilbuild/page-mascot`), sous
licence **MIT** — texte intégral joint sous `assets/popups/mascottes/LICENSE-page-mascot.txt`.
Les planches ont été réduites de 1080 à 768 px ; le comportement (regard en huit
secteurs, réactions au clic) est porté depuis son `src/mascot.tsx`.


Les six personnages `nd-*` du même dossier (mouche, grenouille, girafe, dragon,
femme rousse, jeune femme aux cheveux roses) ne viennent pas de page-mascot :
ils sont dessinés en vecteurs par `tools/mascottes_dessinees.py`, et couverts par la
GPLv3 comme le reste du programme.

Le chat à lunettes `nd-matou`, la pieuvre à lunettes `nd-pieuvre`, le hibou mécanicien
`nd-hibou` et le robot `nd-neura` (chacun avec ses cinq styles `-ink`, `-sketch`, `-riso`,
`-paper`, `-pixel`) ont un corps dessiné par IA : **FLUX.1-schnell** de Black Forest Labs,
sous licence **Apache-2.0** (le chat sur le Space Hugging Face, les trois autres sur un
serveur ComfyUI local), généré une fois et gardé sous `tools/mascottes_ia/`.
Les têtes tournées des planches de regard viennent de **Qwen-Image-Edit-2509** (Alibaba Qwen,
**Apache-2.0**), accéléré par le LoRA **Qwen-Image-Lightning** (lightx2v, **Apache-2.0**), sur le
même serveur local ; elles sont gardées sous `tools/mascottes_ia/` et assemblées par
`tools/mascottes_tetes.py`.

Les 21 extraterrestres `alien-*` (et leurs cinq styles) ont un corps dessiné par
**FLUX.1-schnell** (Apache-2.0) ; leurs huit regards et leurs réactions sont des retouches de
**FLUX.2 [klein] 4B** de Black Forest Labs (**Apache-2.0**) ; ceux qui n'ont pas encore été
refaits gardent des retouches de **Qwen-Image-Edit-2509** avec le LoRA **Qwen-Image-Lightning**
(Apache-2.0). Toutes sont faites sur un serveur ComfyUI local. Les images de base et les retouches sont gardées sous
`tools/mascottes_ia/aliens/` ; `tools/mascottes_aliens.py` assemble les planches. Les yeux, bouches, décors et styles sont
ajoutés par `tools/mascottes_ia.py`. Une image produite par une IA n'a pas d'auteur
humain identifié ; elle est distribuée avec le programme sous la même GPLv3.

Les 14 personnes `personne-*` (pompière, policier, pilote, jardinier, peintre, cowboy,
détective, chevalier, princesse, rockeuse, footballeur, plongeuse, facteur, boulangère) sont des
retouches par **FLUX.2 [klein] 4B** (Black Forest Labs, **Apache-2.0**, serveur ComfyUI local) du
buste du cuisinier ou de l'infirmière de **page-mascot** (© 2026 Kamran Ahmed, **MIT**, voir
plus haut), dont elles reprennent le style ; leurs regards et leurs réactions sont aussi faits par
Klein. Les images sont gardées sous `tools/mascottes_ia/personnes/` et assemblées par
`tools/mascottes_personnes.py`.

Les 30 super-héros de l'inactivité `heros-*` ont leurs portraits et leurs images de départ
dessinés par **FLUX.2 [klein] 4B** (Black Forest Labs, **Apache-2.0**). Leurs animations (vol,
approche, atterrissage, marche) sont des vidéos de **Wan 2.2 I2V A14B** (Wan-AI / Alibaba,
**Apache-2.0**, encodeur de texte **UMT5-XXL**, Apache-2.0), accéléré par le LoRA
**Wan2.2-Lightning** (lightx2v, **Apache-2.0**). Le détourage des images est fait par
**BiRefNet** (ZhengPeng7, **MIT**). Tout est fait sur un serveur ComfyUI local, par les scripts
de `tools/super_heros_vol/` ; les planches qui en sortent sont distribuées avec le programme
sous la même GPLv3.

---

## Code adapté : classement de la recherche (Seek)

Le barème de `assets/popups/dash_recherche.js` (initiales, fautes de frappe, mots de sens,
apprentissage par saisie) et la demi-vie des habitudes de `src/win32/usage_apps.rs` sont adaptés de
[Seek](https://github.com/Aayush-shrma/seek), sous licence MIT :

```
MIT License

Copyright (c) 2026 Aayush Sharma

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

## 2. Police

**Nordwand Mono** — <https://github.com/tywr/Nordwand-Mono>, Copyright (c) 2026
Tanguy VIVIER, **SIL Open Font License 1.1** (aucun Reserved Font Name).

Le texte intégral accompagne les quatre fichiers `.woff2` :
`assets/popups/fonts/LICENSE-Nordwand-Mono.txt`. La police reste sous OFL 1.1 et
n'est pas couverte par la GPLv3 du programme ; elle est distribuée avec lui au titre
de l'agrégation permise par l'OFL.

---

## 3. Bibliothèques JavaScript

| Composant | Version | Licence | Mentions |
|---|---|---|---|
| `xterm.js` | 6.0.0 | MIT | en-tête complet dans `assets/popups/xterm.js` |
| `@xterm/addon-fit` | 0.11.0 | MIT | en-tête complet dans `assets/popups/xterm-addon-fit.js` |
| `xterm.css` | 6.0.0 | MIT | en-tête complet dans `assets/popups/xterm.css` |

Copyright (c) 2017-2019 The xterm.js authors · (c) 2014-2016 SourceLair Private
Company · (c) 2012-2013 Christopher Jeffrey. Les trois fichiers portent le texte
intégral de la licence, non modifié.

---

## 4. Composants binaires

### Chromium / CEF

Les fichiers `libcef.dll`, `chrome_elf.dll`, `libEGL.dll`, `libGLESv2.dll`,
`d3dcompiler_47.dll`, `dxcompiler.dll`, `dxil.dll`, `vk_swiftshader*`,
`vulkan-1.dll`, `*.pak`, `icudtl.dat`, `v8_context_snapshot.bin` et `locales/`
proviennent de la distribution **CEF** (BSD-3-Clause, © The Chromium Authors) et
embarquent des composants tiers (ANGLE, ICU, Skia, ffmpeg, SwiftShader…).

Les mentions de ces composants sont dans **`CREDITS.html`**, joint à l'archive
(fichier généré par Chromium ; il contient les textes de licence, dont les 549
mentions BSD).

### libVLC

`vlc/libvlc.dll`, `vlc/libvlccore.dll` et `vlc/plugins/` proviennent de **VLC media
player** (VideoLAN) : `libvlc` et `libvlccore` sont sous **LGPL-2.1 ou
ultérieure**, et une partie des modules de `plugins/` sous **GPL-2.0 ou
ultérieure** — d'où la licence `GPL-3.0-or-later` de NeuraDesk, compatible avec les
deux. Le texte est joint : `vlc/COPYING.txt`. Les binaires ne sont **pas modifiés**.

**Offre de source :** le code source correspondant de VideoLAN est disponible sur
<https://www.videolan.org/vlc/download-sources.html>, pour la version livrée
(voir la version de `libvlc.dll`).

### FFmpeg

`ffmpeg/ffmpeg.exe` (décodage rapide des vidéos de l'applet **ASCII art** lors de
l'enregistrement) est **FFmpeg 9.1**, version « essentials » de gyan.dev
(<https://www.gyan.dev/ffmpeg/builds/>), compilée avec `--enable-gpl --enable-version3` :
licence **GPL-3.0 ou ultérieure**, texte joint : `ffmpeg/LICENSE.txt`. Le binaire n'est
**pas modifié** et NeuraDesk le lance comme un **programme séparé** (aucune liaison) ;
sans lui, l'enregistrement utilise libVLC, plus lent.

**Offre de source :** le code source correspondant est disponible sur
<https://ffmpeg.org/download.html> (archive `ffmpeg-9.1`) ; la configuration de
compilation s'affiche par `ffmpeg -version`.

### GStreamer

`gstreamer/bin/` et `gstreamer/lib/gstreamer-1.0/` (applet **Enregistrer**)
proviennent de **GStreamer 1.28** (<https://gstreamer.freedesktop.org>), distribution
officielle MSVC x86_64 : GStreamer, GLib et leurs bibliothèques sont sous **LGPL-2.1
ou ultérieure** ; quelques dépendances (zlib, pcre2, libffi, orc, LAME…) ont leurs
propres licences libres. Tous les textes sont joints : `gstreamer/licenses/`. Les
binaires ne sont **pas modifiés** et sont chargés dynamiquement : on peut les
remplacer par une autre version compatible.

**Offre de source :** le code source correspondant est disponible sur
<https://gstreamer.freedesktop.org/src/> et
<https://gitlab.freedesktop.org/gstreamer/cerbero> (recette de la distribution),
pour la version livrée (`gst-launch-1.0 --version`).

### Modules PawnIO

`neuradesk-capteurs.exe` (température et puissance du processeur, moniteur
système) embarque deux modules **non modifiés** de **PawnIO.Modules 0.2.11**
(<https://github.com/namazso/PawnIO.Modules>) : `AMDFamily17.bin` et
`IntelMSR.bin`, sous **LGPL-2.1** ; texte joint : `vendor/pawnio/COPYING`.
Le pilote **PawnIO** lui-même (GPL-2, <https://pawnio.eu>) n'est pas livré :
il s'installe à part, et sans lui la température du processeur n'est
simplement pas affichée.

**Offre de source :** le code source des modules est celui de la version
0.2.11 du dépôt ci-dessus (`AMDFamily17.p`, `IntelMSR.p`).

### Pilotes de batteries (BatteryHub)

`neuradesk-batterie.exe` (batterie des souris, claviers, casques et manettes sans fil,
applet « Batterie ») est construit à partir du code **non modifié** de **BatteryHub**
(<https://github.com/ferloom/Wireless-Device-Battery-Monitor>), sous **GPL-3.0-or-later**,
recodage en Rust de l'original C++ de krisgfx9
(<https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>, GPL-3.0). Les pilotes
s'appuient eux-mêmes sur des travaux tiers que chaque fichier cite en tête (OpenRazer,
HeadsetControl, HaloBattery, BrimDeck, batterywatch…, sous MIT, Apache-2.0 ou GPL-3.0).
Texte de la licence joint : `batterie-hub/LICENSE`. Le commit exact est dans
`batterie-hub/UPSTREAM` ; **offre de source :** le code est dans le dossier `batterie-hub/`
du dépôt de NeuraDesk.

### Runtime Visual C++

`vcruntime140.dll` est le runtime Microsoft Visual C++, redistribué avec
l'application conformément aux termes de Visual Studio.

---

## 5. Sons

Les vingt sons de `son/` sont **synthétisés** par script pour ce projet (WAV, libres
de droits, aucun échantillon tiers). Les sons sous licence tierce utilisés lors des
premières versions (Pixabay, La Sonothèque) **ont été retirés du paquet** — voir le
commit `5fcf4c6`.

---

## 6. Dépendances Rust

NeuraDesk est écrit en Rust et lie statiquement ses dépendances. Chacune déclare une
licence permissive, compatible avec la GPLv3 : MIT, Apache-2.0, BSD-2/3-Clause, ISC,
Zlib, Unicode-3.0, CDLA-Permissive-2.0 ou bzip2-1.0.6. **Aucune dépendance n'est sous
GPL, AGPL, SSPL ou une licence non libre.**

**Une exception, la seule : l'encodeur MP3** (crates `mp3lame-encoder` et `mp3lame-sys`, qui
embarquent LAME), sous **LGPL-3.0**. Elle est compatible avec la GPLv3 de NeuraDesk. Elle sert à
l'enregistrement de la lecture à voix haute en MP3. La LGPL demande que l'utilisateur puisse
remplacer la bibliothèque : le code source complet de NeuraDesk, avec ces dépendances, est
public (https://github.com/axalox/NeuraDesk) et se recompile avec `cargo build --release`.

La liste complète (nom, version, licence) et les textes de licence collectés dans les
crates eux-mêmes sont dans **[`THIRD-PARTY-CRATES.txt`](THIRD-PARTY-CRATES.txt)**,
également joint à chaque archive. Ce fichier est **régénéré** par
`python tools/generer_notices.py` ; il ne s'édite pas à la main.

### Readability.js

`assets/popups/Readability.js` (extraction du texte d'un article, applet **Flux RSS**) est
**Readability.js** de Mozilla (<https://github.com/mozilla/readability>), sous licence
**Apache-2.0**, livré sans modification.

### llama.cpp et Qwen2.5 (résumés par IA locale, applet Flux RSS)

À la demande de l'utilisateur, l'applet **Flux RSS** télécharge — sans qu'ils soient livrés avec NeuraDesk — :

- **llama.cpp** (`llama-server.exe`, version b13526), <https://github.com/ggml-org/llama.cpp>, licence **MIT** ;
- le modèle **Qwen2.5-1.5B-Instruct** (quantifié Q4_K_M, GGUF), © Alibaba Cloud / Qwen Team,
  <https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF>, licence **Apache-2.0**.

Les deux sont enregistrés dans `%LOCALAPPDATA%\NeuraDesk\rss_ia\`, vérifiés par SHA-256, et lancés comme un programme séparé
écoutant uniquement `127.0.0.1`.

### WinRust (recherche dans le contenu des fichiers)

La lecture du texte des PDF et des anciens fichiers Office par les filtres de Windows (`src/win32/recherche_filtre.rs`,
identifiants COM du filtre PDF et déroulement de l'interface `IFilter`) est **adaptée** de `common/src/extract.rs` de
**WinRust**, <https://github.com/HuhDept/WinRust>, licence **Apache-2.0**. Le code a été réécrit pour NeuraDesk ; aucun fichier
n'est repris tel quel.

### Rhai (widgets scriptés de la barre du haut)
Les scripts du dossier `mods\` (`src/win32/widgets_scripts.rs`) sont exécutés par **Rhai**, <https://rhai.rs>, licence **MIT OU Apache-2.0**
(fonctionnalité `no_module` : aucun `import`). L'idée vient des mods de **WinRust**, <https://github.com/HuhDept/WinRust>, **Apache-2.0** ;
aucun code n'en est repris, le format est du Rhai ordinaire (en-tête de commentaires + fonction `widget()`).

### Autocollants (détourage de l'éditeur d'image) — téléchargés à la demande, NON livrés
Le bouton « Autocollant » (`src/win32/autocollants.rs`, `decoupage.rs`) détoure un sujet avec **IS-Net** (`isnet-general-use.onnx`, le défaut,
<https://github.com/xuebinqin/DIS>) ou **U²-Net-p** (`u2netp.onnx`, <https://github.com/xuebinqin/U-2-Net>), Xuebin Qin et al., licence **Apache-2.0**
pour les deux, tels que publiés par **rembg**, <https://github.com/danielgatis/rembg> (**MIT**), et
l'exécute avec **ONNX Runtime 1.22.0**, Microsoft, <https://github.com/microsoft/onnxruntime>, licence **MIT**. Ni le modèle ni les DLL ne sont dans
le zip : ils se téléchargent après confirmation de l'utilisateur, SHA-256 vérifié. L'idée vient d'**OddSnap**, <https://github.com/jasperdevs/odd-snap>
(GPL-3.0) ; aucun code n'en est repris. ⛔ **BRIA RMBG est écarté** (licence non commerciale).

### MathLive et MathJax (applet Équations)

Livrés dans `assets/popups/equations/`, avec leurs licences.

- **MathLive** 0.111.4, saisie des équations — MIT, © Arno Gourdol. <https://github.com/arnog/mathlive>.
  Ses polices `KaTeX_*.woff2` viennent de KaTeX (MIT).
- **MathJax** 3.2.2 (`tex-svg-full.js`), image des équations — Apache-2.0. <https://github.com/mathjax/MathJax>.

### Smooth (codes de connexion, ajout rapide, alimentation, aperçus, désinstallation, limites IA)

`src/win32/codes_connexion.rs`, `saisie_rapide.rs`, `alim_ecran.rs`,
`glisser_apercu.rs`, `limites_ia.rs` et `desinstaller.rs` sont **adaptés** de **Smooth**,
<https://github.com/fursonek/smooth>, licence **GPL-3.0** ; réécrits pour
NeuraDesk. L'idée du temps d'écran (`temps_ecran.rs`), le relais de la zone de
notification (`tray_flux.rs`) et l'inscription des barres depuis un autre
processus (`appbar.rs`) s'en inspirent aussi.

### Sortie audio par application, conversion de fichiers, aperçu avec Espace

`src/win32/routage_audio.rs` est porté d'**Amplura-Windows**, <https://github.com/Saurabh1616/Amplura-Windows>
(lui-même issu de `amarsakore/Amplura`), licence **MIT**.

La partie son et vidéo de `src/win32/conversion_fichiers.rs` et `src/win32/apercu_espace.rs` sont portées de
**PixelPerch**, <https://github.com/Rover1218/PixelPerch>, licence **MIT**.

**Licence de Amplura-Windows :**

```text
MIT License

Copyright (c) 2026 amarsakore

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

**Licence de PixelPerch :**

```text
MIT License

Copyright (c) 2026 Rover1218

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Verbiste (données de conjugaison, applet Conjugaison)

`assets/conjugaison/verbs-fr.xml` et `conjugation-fr.xml`, Copyright (C) 2003-2016 Pierre Sarrazin
(<http://sarrazip.com/dev/verbiste.html>), GPL-2.0 ou ultérieure, embarqués sans modification. Texte de la
licence : `assets/conjugaison/COPYING`. Copiés depuis <https://github.com/RemiCardona/verbiste>.
