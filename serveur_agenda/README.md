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

## Vérifier

```sh
python3 -I test_serveur_agenda.py        # tests du serveur (et de la distribution de l'appli web)
node pwa/test_agenda.mjs                 # tests du client web (Node 18+, sans dépendance)
curl http://<adresse>:8765/v1/sante      # {"ok": true}
```

## Notes

- Une seule route : `POST /v1/echanger` (voir `src/win32/agenda_echange.rs`). Rien n'est jamais effacé
  physiquement : une suppression est un objet marqué `supprime`, pour qu'elle se propage.
- La base est un fichier SQLite (`/var/lib/agenda/agenda.sqlite3`) : sauvegardez-le comme le reste.
- Le serveur reproduit exactement l'ordre de fusion de NeuraDesk (« la dernière modification gagne ») ;
  l'empreinte d'un objet est testée à l'identique des deux côtés (FNV-1a 64 bits du JSON canonique).
