# Serveur de l'Agenda partagé (facultatif)

L'agenda de NeuraDesk marche **avec ou sans** serveur :

- **Avec serveur** : ce petit programme tourne sur une machine toujours allumée (un LXC avec Tailscale).
  Tous les PC l'ont pour cible ; un événement créé le soir arrive chez les autres le lendemain, même
  si leurs PC n'étaient pas allumés en même temps.
- **Sans serveur** : les PC s'échangent l'agenda directement (Tailscale), à condition d'être allumés
  en même temps. Voir « Partage » dans l'applet.

Le protocole est le même : le serveur n'est qu'un PC qui ne s'éteint jamais.

## Installation (Python 3.8+, aucune dépendance)

```sh
sudo useradd --system --home /var/lib/agenda --create-home agenda
sudo install -m 0644 serveur_agenda.py /opt/serveur_agenda.py
sudo cp -r pwa /opt/pwa            # l'appli web du téléphone (facultatif, voir plus bas)
sudo install -m 0644 agenda.service /etc/systemd/system/agenda.service
sudo install -m 0600 /dev/null /etc/agenda.env
echo "AGENDA_JETON=$(python3 -c 'import secrets;print(secrets.token_hex(24))')" | sudo tee /etc/agenda.env
echo "AGENDA_ECOUTE=$(tailscale ip -4)" | sudo tee -a /etc/agenda.env
sudo systemctl daemon-reload && sudo systemctl enable --now agenda
```

`AGENDA_JETON` est le secret du groupe (16 caractères au moins). `AGENDA_ECOUTE` est l'adresse
**Tailscale** du serveur : ne l'écoutez jamais sur `0.0.0.0`, le service parle HTTP simple (Tailscale
chiffre le transport).

## Rejoindre depuis NeuraDesk

L'invitation est un code `NDAG1.…` qui contient le jeton et l'adresse des cibles. Pour un groupe avec
serveur, fabriquez le code une fois (sur n'importe quel PC avec Python) :

```sh
python3 - <<'EOF'
import base64, json
jeton = "<le contenu de AGENDA_JETON>"
cible = "<adresse Tailscale ou nom MagicDNS du serveur>:8765"
code = base64.urlsafe_b64encode(json.dumps({"jeton": jeton, "cibles": [cible]}).encode()).rstrip(b"=")
print("NDAG1." + code.decode())
EOF
```

Chaque membre colle ce code dans **Calendriers → Partage → Rejoindre**.

## Sur téléphone : l'appli web (PWA)

Rien à installer depuis un magasin d'applications : le serveur sert une page que le téléphone
« ajoute à l'écran d'accueil » (agenda, événements, répétitions, rappels à l'ouverture, mémos,
commentaires, hors ligne). Elle parle au serveur par le MÊME protocole que les PC.

1. **HTTPS** (obligatoire pour installer l'appli) : dans la console d'administration Tailscale,
   activez *MagicDNS* et *HTTPS Certificates*, puis sur le LXC :
   ```sh
   sudo tailscale serve --bg --https=443 http://$(tailscale ip -4):8765
   tailscale serve status        # affiche l'adresse https://<machine>.<réseau>.ts.net
   ```
2. **Chaque téléphone** a Tailscale installé et connecté (même réseau que le serveur).
3. **Le lien d'invitation** est `https://<machine>.<réseau>.ts.net/#` suivi du code `NDAG1.…`
   (voir plus haut) : l'ouvrir dans Chrome, saisir son prénom, puis menu ⋮ → *Ajouter à l'écran
   d'accueil*. Le code reste après le `#` : il n'est jamais envoyé au serveur.
4. Mise à jour de l'appli : recopier `pwa/` dans `/opt/pwa` ; les téléphones la prennent à la
   prochaine ouverture en ligne.

⚠️ Limite d'une appli web : les **rappels ne sonnent que quand l'appli est ouverte** (Android ne
la réveille pas en arrière-plan). Les rappels fiables par téléphone demanderaient une appli native.

## Livres (applet Lecteur) et onglet « Livres » de l'appli web

Un espace À PART (jamais mêlé aux notes ni à l'agenda) : `POST /v1/livres/echanger` (fiches de livres et annotations, même
protocole que les notes), `POST /v1/livres/manquants`, `PUT`/`GET /v1/livres/fichier/<sha256>` (les fichiers, rangés dans
`<base>.livres/`, plafonds : 512 Mo par fichier, 500 fichiers, 2 Go par compte). Les envois et téléchargements ne se font
qu'au clic, dans l'applet Lecteur.

L'appli web a un onglet **Livres** (liste, progression) et une page de lecture `/lecteur.html` (EPUB, MOBI/AZW, FB2, CBZ).
- **Pas de PDF dans le navigateur** : pdf.js exige `allow-scripts` + `allow-same-origin`, sur l'origine qui garde le jeton
  des notes. Les PDF se lisent sur le PC.
- La page de lecture a sa propre politique (`CSP_LECTEUR` : styles en ligne permis pour les livres, jamais de script hors de
  `'self'`) ; les sections d'un livre vivent dans des iframes `blob:` sans scripts.
- `pwa/lecteur/` est une COPIE de `assets/popups/lecteur/` (un test vérifie qu'elle est identique) : après une mise à jour du
  moteur dans l'appli, recopier les fichiers listés dans `FICHIERS_DU_LECTEUR`.
- `node pwa/test_livres.mjs` : tests du client web des livres.

## Vérifier

```sh
python3 -I test_serveur_agenda.py        # tests du serveur (et de la distribution de l'appli web)
node pwa/test_agenda.mjs                 # tests du client web : l'agenda (Node 18+, sans dépendance)
node pwa/test_notes.mjs                  # tests du client web : les notes
curl http://<adresse>:8765/v1/sante      # {"ok": true}
```

## Notes privées (un compte par personne)

L'agenda est partagé par tout le groupe (jeton de groupe). Les **notes** sont personnelles : chacune
n'est accessible, par le serveur, qu'à son propriétaire (un **jeton personnel** différent du jeton de groupe) ; seul
l'administrateur du serveur, qui a la base sous la main, peut les lire (voir plus bas).
Le serveur déduit le propriétaire du jeton ; il ignore tout « propriétaire » envoyé dans une requête.
Le jeton de groupe n'ouvre pas les notes, et un jeton personnel n'ouvre pas l'agenda partagé.

Sur le LXC (même dossier de base que le service, `--base /var/lib/agenda/agenda.sqlite3`) :

```sh
sudo -u agenda python3 -I /opt/serveur_agenda.py utilisateur --base /var/lib/agenda/agenda.sqlite3 \
     --hote <machine>.<réseau>.ts.net ajouter anne
sudo -u agenda python3 -I /opt/serveur_agenda.py utilisateur --base /var/lib/agenda/agenda.sqlite3 lister
```

Avec `--hote` (le nom MagicDNS du serveur, sans `http://`), `ajouter` et `renouveler` affichent aussi :

- le **code `NDNT1.…`** : à coller dans NeuraDesk (Notes → *Synchronisation* → *Rejoindre*). NeuraDesk parle alors au
  serveur en HTTP sur `<hôte>:<port>` (8765 par défaut ; `--port` pour un autre) ;
- le **lien du téléphone** `https://<hôte>/#NDNT1.…` : à ouvrir dans Chrome ; l'onglet **Notes** de l'appli web
  rejoint tout seul, sans prénom (le code reste après le `#`, il n'est jamais envoyé au serveur).

⛔ Le code `NDNT1` contient le jeton PERSONNEL : ne le partagez avec personne, ne le collez nulle part (le code `NDAG1`
du groupe, lui, se partage en famille). Un téléphone ne garde qu'UN compte de notes : coller le code d'une autre
personne retire d'abord les notes de la précédente de ce téléphone (pas du serveur).

- `ajouter <nom>` crée le compte (nom : a-z, 0-9, `_`, `-`, 32 caractères au plus) et affiche son jeton **une
  seule fois** : le serveur n'en garde que l'empreinte SHA-256. Ne le collez dans aucune conversation.
- `renouveler <nom>` remplace un jeton perdu ou volé (l'ancien cesse de marcher, les notes restent).
- `revoquer <nom>` coupe l'accès, notes conservées ; `purger <nom>` efface ensuite les notes du compte.
- Limites par compte : 1500 notes (suppressions comprises), 32 Ko au plus par note (en octets UTF-8 : environ 8000 caractères tout en emoji,
  bien davantage en texte ordinaire) et 16 Mo au total par compte (au-delà, le serveur refuse tout envoi qui ferait croître ce total).
- Une note supprimée reste 90 jours sous forme de « pierre tombale » VIDE (le texte est effacé tout de suite ; la tombe sert
  seulement à ce que la suppression atteigne tous les appareils),
  puis le serveur l'efface ; NeuraDesk garde la sienne 100 jours. ⚠️ Un appareil resté éteint plus de 90 jours qui a encore
  la note la renverra : elle réapparaît. Quand un compte atteint la limite, NeuraDesk l'affiche dans le bloc « Synchro ».
- Les notes sont **lisibles par l'administrateur du serveur** (pas de chiffrement de bout en bout) ; le fichier de base est en 0600.
- NeuraDesk échange en **HTTP clair** à travers le tailnet (Tailscale chiffre déjà le trajet de bout en bout entre
  machines) ; le téléphone, lui, passe par le HTTPS de `tailscale serve`.
- Sur le téléphone, les notes sont gardées dans le stockage de l'appli web (environ 5 Mo : largement assez pour des notes
  ordinaires, trop petit pour 1500 notes de 24 Ko — l'appli le dit si le stockage est plein).
- Les **images** des notes voyagent à part (`PUT`/`GET /v1/notes/images/<nom>.png`, jeton personnel) : 12 Mo par image, 200 Mo et 5000 fichiers par compte.
  Une image qu'aucune note vivante ne nomme est effacée **7 jours** après son dépôt (vérifié au plus une fois par heure et par compte) ; `purger` efface aussi les images du compte.

## Scripts et remappages de touches (même compte personnel)

- Une troisième route, `POST /v1/fichiers/echanger` (jeton **personnel**, le même que celui des notes : aucune seconde
  invitation), synchronise les **scripts** de l'applet Automatisations et les **configurations de remappage de touches**,
  dossiers compris (même vides). Même protocole que les notes ; une table `fichiers` à part, cloisonnée par jeton.
- Un fichier = un objet `{famille: "script"|"touches", ref: "Dossier/nom.ext", contenu}` ; un dossier = `{…, dossier: true}`.
  Le serveur ne lit **jamais** le contenu comme du code : il vérifie seulement la forme et que `ref` est un chemin sûr
  (au plus 5 niveaux, ni `..`, ni `\`, ni `:`, ni caractère interdit sous Windows).
- Plafonds : 320 Ko par objet, 2000 objets (pierres tombales comprises) et 64 Mo par compte ; les pierres tombales
  disparaissent après 90 jours, comme celles des notes. `utilisateur purger` efface aussi les fichiers du compte.
- **Côté NeuraDesk** : un fichier reçu (script **ou** configuration de remappage) n'entre JAMAIS dans `scripts\` ni `touches\` :
  il attend dans `.recus\` jusqu'à ce que vous l'ayez **lu** (Automatisations ▸ « Lire et valider » ; Réglages ▸ Remappage ▸ « Lire »)
  puis **validé** — la validation porte sur le texte affiché, un autre texte arrivé entre-temps est refusé. Les versions
  écrasées ou supprimées par la synchro sont gardées dans `.conflits\` (50 au plus). Un fichier illisible fait sauter la passe
  (jamais pris pour supprimé). La configuration principale et les « aussi actives » restent propres à chaque PC.
- Mise à jour d'un serveur déjà en place : copier le nouveau `serveur_agenda.py` sur le LXC puis `systemctl restart agenda` ;
  la table `fichiers` se crée toute seule au démarrage, rien n'est à migrer.

## Notes

- Trois routes : `POST /v1/echanger` (agenda, jeton de groupe), `POST /v1/notes/echanger` (notes, jeton
  personnel) et `POST /v1/fichiers/echanger` (scripts et remappages, jeton personnel), même protocole (voir `src/win32/agenda_echange.rs`). Une suppression est un objet marqué
  `supprime`, pour qu'elle se propage ; l'agenda ne les efface jamais, les notes les perdent après 90 jours (ou par `purger`).
- La base est un fichier SQLite (`/var/lib/agenda/agenda.sqlite3`) : sauvegardez-le comme le reste.
- Le serveur reproduit exactement l'ordre de fusion de NeuraDesk (« la dernière modification gagne ») ;
  l'empreinte d'un objet est testée à l'identique des deux côtés (FNV-1a 64 bits du JSON canonique).
