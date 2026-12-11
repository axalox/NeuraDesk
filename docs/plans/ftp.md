# Applet « FTP » — client FTP/FTPS

## Demande

> « j'aimerais maintenant avoir une applet client ftp »

Décisions tranchées avec la personne (2026-12-10) :

1. **Nouvelle applet autonome « FTP »** — pas d'intégration dans l'applet SSH.
2. **FTP clair + FTPS explicite** (AUTH TLS), choisi par serveur.
3. **Parité avec l'applet SSH** : navigation, téléchargement avec progression,
   téléversement, création/renommage/suppression, profils de serveurs
   mémorisés (mots de passe chiffrés DPAPI), volet « ce PC », multi-onglets.
4. **Panneau dash multi-onglets** comme SSH : masque les voisins, deux volets
   (serveur FTP | ce PC).

## Ce qu'on reprend

L'applet SSH est le modèle mot pour mot : même squelette (statics
d'événements, runtime `tokio` à part, file `prendre_evenements` drainée par
`relayer_evenements` à chaque frame), mêmes canaux page↔Rust, mêmes garde-fous
(`nom_local`, refus d'écrasement, secrets jamais à la page). Voir
[`ssh-sftp.md`](ssh-sftp.md).

## Hors périmètre

- SFTP (déjà couvert par l'applet SSH), FTPS implicite (port 990), WebDAV.
- Édition de fichiers côté serveur, reprise de transferts interrompus (REST),
  transfert entre deux serveurs FTP, intégration mobile.
- Canal frappe clavier : un FTP n'a pas de terminal, la page n'envoie donc
  aucune frappe — contrairement à SSH, il n'y a pas de route POST dédiée.

## Décisions techniques

### Crate : `suppaftp` 13.1 (pur Rust, ~5,9 M de téléchargements, dernière
version 2026-11-28)

```toml
suppaftp = { version = "13.1", default-features = false, features = ["tokio-rustls-ring"] }
```

- `tokio-rustls-ring` : TLS par rustls + ring — PAS de NASM ni d'aws-lc-rs, la
  leçon de `russh` (même commentaire dans Cargo.toml).
- `default-features = false` : la feature par défaut tire `native-tls`
  (Schannel) ; on choisit explicitement.
- Mode passif par défaut (pare-feu). Timeouts : connexion 15 s comme SSH.

### Modules

- `src/win32/ftp.rs` — cœur client, modèle `ssh.rs` : `RUNTIME: OnceLock`
  **propre à ftp** (pas de dépendance au runtime SSH), `EVENEMENTS`,
  `SESSIONS`. API publique : `connecter(onglet, Cible)`, `ftp(onglet, Requete)`,
  `fermer`, `prendre_evenements()`. Types : `Cible { hote, port (21 par
  défaut), utilisateur, tls }`, `Authentification` (mot de passe masqué au
  Debug), `Reponse`, `Evenement`, `Etat`. MLSD d'abord, repli LIST ; `SIZE`
  pour le total d'un transfert ; copie par morceaux (256 Ki) avec progression à
  250 ms (`CADENCE_PROGRES`).
- `src/win32/ftp/fichiers.rs` — portage de `ssh/fichiers.rs` : `lister`,
  `telecharger`, `televerser` (REFUSÉ si le fichier distant existe — EXCLUDE,
  atomique), `creer_dossier`, `renommer`, `supprimer` (récursif, ne suit jamais
  les liens), `nom_local` (assainit `\`, `:`, `..`, CON…), `libre`
  (numérotation), `copier` (progression). Tests de traversal repris tels quels.
- `src/win32/ftp_serveurs.rs` — store `ftp.toml`, `Serveur`/`Fiche` via
  `depuis_json`, round-trip toml testé. Mots de passe chiffrés DPAPI : helpers
  `chiffrer`/`dechiffrer` de `ssh_serveurs.rs` rendus `pub(crate)` (DRY).
  Option par serveur `ignorer_certificat` (défaut false) pour les certificats
  auto-signés ; pas de TOFU implicite.
- `src/win32/cef_ftp.rs` — panneau dash, modèle `cef_ssh.rs` : `SPEC`,
  `preload`, `masquer_les_voisins`, `toggle`, `push_state`/`etat_json`,
  `relayer_evenements`, `dispatch_actions` (préfixe `ftp/`),
  `hide_if_focus_elsewhere`, `render_if_visible`, `wndproc`, sphère. Tests par
  `include_str!` de `assets/popups/ftp.html` : parité des verbes, pas de
  segment vide, chaque fonction Rust appelée définie dans la page.
- `assets/popups/ftp.html` — modèle `ssh.html` : onglets = connexions, deux
  volets (serveur | ce PC), barres de progression, gestion des serveurs.
  Contraintes CEF déjà connues : pas de `<select>`, pas de `fetch(blob:)`,
  `title` pour les infobulles.

### Canaux page↔Rust

- Page→Rust : `neuradesk://ftp/<verbe>/…` (arguments encodés, décodés bras par
  bras — comme SSH). Aucun POST nécessaire (pas de frappe, pas de gros payload).
- Rust→Page : `dispatch_actions` + `execute_js` ; progression via la file
  `EVENEMENTS` drainée à chaque frame.
- Secrets : mot de passe jamais envoyé à la page (seulement
  `motDePasseDefini: bool`), jamais dans une URL, rien dans les journaux.

### Câblage (append EN FIN, jamais en milieu de chaîne)

- `src/app.rs` : champ `ftp` à la FIN de `Features` ; `load_feature_enabled` ;
  bras `set/get_feature_by_name` ; `SECONDARY_DEFAULT_DISABLED_FEATURES` ;
  chaînes d'indices jumelles (`apply_topbar_features` + `run()`) ;
  `set_icon_feature_enabled` ; `poser_noms` ; `accent_du_dash("ftp")` ;
  harnais `NEURADESK_DEBUG_OPEN` (preload + bras dash + `debug_dump_backbuffer`) ;
  bras de clic (modèle meteo) ; boucle de frame (render/dispatch/refresh) ;
  bloc `push_dock_icon` AVANT `SETTINGS_ICON_INDEX` ; clone IconPack ;
  `PAGES_DES_APPLETS` (`("ftp", Some("ftp.html"))`) ; `tooltip_label_for_icon` ;
  `zone_row_for_icon`.
- `src/dock_instance.rs` : champ texture, batch, `APPLETS` [55→56], littéraux
  Features de test.
- `src/ui/dock.rs` : `Icon` à la FIN de `Dock::new` (lettre unique) ; fixture
  `the_pin_block_shifts_and_nothing_above_it` (trois vecteurs).
- `src/ui/zones.rs` : indices d'espaceurs de `adding_a_dock_pin_shifts_no_spacer`.
- `src/ui/icones.rs` + `src/gfx/texture.rs` : const PNG, instance `Icone`
  (glyphe Fluent PUA distinct), `TOUTES` [59→60], champ `JeuIcones`,
  chargement. PNG dans les 3 dossiers de thèmes `TopbarIcons/` ; SVG Keyline
  tracé et consigné dans `TopbarIcons/SOURCE.md`. Candidats : Keyline
  `arrow-up-down` ou `hard-drive-download` (⛔ `server` = surveillance,
  `square-terminal` = terminal).
- `src/win32/mod.rs` : `pub mod ftp; pub mod ftp_serveurs; pub mod cef_ftp;`.
- `src/win32/cef_settings.rs` : clé `"ftp": refs.features.ftp` dans
  `push_state` (test `chaque_bascule_a_sa_case_et_chaque_case_son_etat`).
- `assets/popups/settings.html` : `TOPBAR_FEATURES` +
  `SECONDARY_TOPBAR_FEATURES` (mêmes noms exacts).
- Voisins dash : `cef_ftp::hide_if_visible()` dans les 15 modules qui définissent
  `masquer_les_voisins()` et dans `cef_aide.rs` (20→21, test renommé).
- `zones.toml` : entrée de placement (Intégrés, barre droite) — ⛔ absente =
  Orpheline.
- i18n : `assets/i18n/en.tsv` ; sections `aide.html` + `aide.en.html`.
- `config.rs` : drapeau de migration `FTP_INTEGRES` si placement par défaut.

### Tests sans serveur réel

Banc `ServeurFtpDisque` dans `src/win32/ftp/tests.rs` : serveur FTP minimal
**in-process** sur 127.0.0.1:0 (USER/PASS/SYST/TYPE/PWD/CWD/LIST(MSD)/SIZE/
RETR/STOR/MKD/RMD/DELE), comme `ServeurDisque` de `ssh/tests.rs`. ⛔ Jamais
contre un vrai serveur. Verdict : `cargo test --bins` **depuis la racine du
dépôt** (un échec mentionnant `NeuraDesk\target` est une erreur d'invocation).

## Lots

Chaque lot est essayé par la personne avant le suivant : la capture prouve
qu'une page s'affiche, jamais qu'elle réagit.

- **Lot 0 — squelette et câblage.** Crate, modules vides compilant, icône,
  tous les sites de câblage, page minimale. Preuve : icône visible, bascule
  dans Réglages, `NEURADESK_DEBUG_OPEN=ftp` ouvre le panneau, tests verts.
- **Lot 1 — connexion et navigation.** `connecter` (FTP + FTPS),
  authentification, MLSD/LIST, navigation, volet serveur seul. Banc + tests
  (refus, mauvais mot de passe, liste vide, noms avec espaces/accents).
- **Lot 2 — fichiers et volet local.** Téléchargement progressé, téléversement
  (refus d'écrasement), mkdir/renommer/supprimer, volet « ce PC ».
- **Lot 3 — profils.** `ftp.toml`, gestion des serveurs dans la page, DPAPI,
  réutilisation des onglets, `ignorer_certificat`. Round-trip toml + DPAPI.