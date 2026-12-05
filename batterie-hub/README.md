# batterie-hub — les pilotes de batteries sans fil

Lit la batterie des souris, claviers, casques, écouteurs et manettes sans fil (plus de 250 appareils :
Logitech, Razer, SteelSeries, Corsair, HyperX, Xbox, Bluetooth, AirPods…). Les pilotes sont ceux de
**BatteryHub** — <https://github.com/ferloom/Wireless-Device-Battery-Monitor> (GPL-3.0-or-later),
copiés **tels quels** dans `src/` (sauf `src/lib.rs`, `src/bin/`, `build.rs` et `Cargo.toml`, qui sont à nous).

NeuraDesk lance `neuradesk-batterie.exe` (à côté de `neuradesk.exe`) à chaque relevé et lit son JSON :
voir `src/win32/batterie_lecteur.rs`. Un pilote qui plante ne tue donc que ce petit processus.

## Construire

```
cargo build --release --manifest-path batterie-hub/Cargo.toml
```

⛔ `cargo build` à la racine ne le construit PAS (crate indépendant, comme `shell-hook`). Le `target-dir`
local (`.cargo/config.toml`) le dépose à côté de `neuradesk.exe`. Pour l'archive portable, il est dans
`RACINE` de `assembler_portable.py`.

## Mettre à jour depuis l'amont (une fois par semaine)

```
python tools/batterie_hub_sync.py --check    # le SHA épinglé (UPSTREAM) contre le dernier commit amont
python tools/batterie_hub_sync.py --sync     # recopie la fermeture des fichiers depuis le dernier commit
```

Règles : **aucune modification** dans les fichiers copiés — toute adaptation vit dans `src/lib.rs`,
`src/bin/neuradesk-batterie.rs` et `build.rs`, que `--sync` n'écrase jamais. Après une synchro, comparer la
liste `features` de `[dependencies.windows]` avec celle du `Cargo.toml` amont, reconstruire, lancer
`neuradesk-batterie.exe` et vérifier le niveau de la souris avant de valider.
