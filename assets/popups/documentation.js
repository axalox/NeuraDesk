// DOCUMENTATION DÉTAILLÉE — onglet « Documentation » de l'Aide (aide.html).
// [titre du groupe, [ [id, titre, image|null, html] ]]. Images : doc/<image>.jpg.
// Version anglaise : documentation.en.js (mêmes ids et mêmes images).
window.DOCUMENTATION = [
["Le bureau", [
["bureau", "Les quatre barres", "barres", `
<p>NeuraDesk pose quatre barres autour de l'écran et laisse le milieu à vos fenêtres : le <b>dock</b> à gauche, la <b>barre du haut</b>, les <b>zones d'applets</b> à droite et la <b>barre du bas</b>. Chacune a son épaisseur et peut être masquée (Réglages).</p>
<p><kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Maj</kbd>+<kbd>N</kbd> ouvre les Réglages. « Rétablir l'apparence » remet couleurs, tailles et barres d'origine.</p>`],
["dock", "Le dock (gauche)", "w-dock", `
<p>Applications épinglées et applications ouvertes. Les icônes grossissent au survol, un indicateur marque les fenêtres ouvertes, et le survol montre leurs aperçus en direct.</p>
<ul><li>Glissez une icône pour la déplacer ; <kbd>Ctrl</kbd>+glisser la fait passer sur une autre barre.</li>
<li>On y range des dossiers, des sous-docks et des zones.</li>
<li>Le logo, en tête, ouvre le Dash ; son clic droit ouvre les réglages, le rechargement, « Fonctionnement » et « À propos ».</li></ul><p><b>Clic droit sur un aperçu</b> : déplacer la fenêtre vers un autre bureau ou un nouveau, ou l'afficher sur tous les bureaux (Windows 11 24H2 ou plus récent).</p>`],
["zones", "Zones, espaces et séparateurs", "w-zones", `
<p>La barre de droite range les icônes en <b>zones</b> nommées (Intégrés, Logiciels, Réglages…). Une zone se déplace avec tout son contenu.</p>
<ul><li><kbd>Ctrl</kbd>+clic droit : ajoute un espace (ou demande à le supprimer s'il y en a un).</li>
<li><kbd>Maj</kbd>+clic droit sur une barre latérale : ajoute un séparateur de zone.</li>
<li>Clic droit sur un espace : sa taille. Une barre ou une zone verrouillée ne bouge pas.</li></ul>`],
["barre-bas", "La barre du bas", "w-barre-bas", `
<p>Les fenêtres ouvertes, que l'on peut réordonner par glisser, et les accès aux dossiers et aux disques (clic droit : le menu du dossier). La batterie des périphériques sans fil s'affiche à droite.</p>`],
["sous-dock", "Dossiers : éventail et explorateur", "sous-dock", `<p>Survoler un dossier de la barre du bas ouvre son contenu en éventail. Son dash dossier permet de parcourir les fichiers ; « Afficher » sur une vidéo la lit dans NeuraDesk (avec VLC).</p>`],
["dash", "Le Dash", "dash", `
<p>La grille de toutes les applications, rangées par catégories que vous gérez.</p>
<ul><li>Cherchez par début de nom, initiales (« vsc »), nom mal tapé ou fonction (« navigateur »). <kbd>Entrée</kbd> lance la première tuile ; vos choix passent ensuite devant.</li>
<li>Épinglez en glissant une icône, ou par son menu. On peut ajouter un programme portable (un .exe sans installation).</li>
<li>Clic droit sur un programme : « Désinstaller » ouvre son désinstalleur après confirmation.</li></ul>`],
["recherche", "Recherche unique (Alt+Espace)", "recherche", `
<p><kbd>Alt</kbd>+<kbd>Espace</kbd>, depuis n'importe quel programme : applications, réglages, commandes, calculs (<code>12*(3+4)</code>) et fichiers (avec Everything).</p>
<ul><li>Onglets « Contenu des fichiers » (texte, Word, Excel, PowerPoint, PDF) et « Images » (texte visible dans vos images, désactivé par défaut ; le même endroit efface l'index).</li>
<li><kbd>Entrée</kbd> ouvre, <kbd>Ctrl</kbd>+<kbd>Entrée</kbd> ouvre l'emplacement, clic droit copie le chemin ; un fichier trouvé se glisse vers un courriel ou un dossier.</li>
<li>Filtres : <code>*.pdf facture</code>, <code>ext:mp4;mkv</code>, <code>dm:today</code>.</li></ul>`],
]],
["Barre du haut et widgets", [
["widget-bureaux", "Bureaux virtuels", "w-bureaux", `
<p>Une pastille par bureau, à gauche : un clic change de bureau, le survol montre un aperçu. Glissez l'aperçu d'une fenêtre pour la poser ailleurs, y compris sur un autre écran.</p>`],
["widget-media", "Commandes multimédia", "w-media", `<p>Précédent, lecture/pause et suivant, avec le titre en cours, dès qu'un lecteur ou un onglet joue quelque chose.</p>`],
["widget-horloge", "Horloge, cloche et note", "w-horloge", `
<p>L'horloge ouvre le calendrier ; son <b>clic droit</b> montre l'historique des notifications. La cloche signale les rappels, l'icône de note une note à rappeler, et l'icône du minuteur un décompte en cours.</p>`],
["widget-systeme", "État du PC et réseau", "w-systeme", `
<p>Voyants NUM et MAJ, fréquence d'affichage, processeur, mémoire et débits réseau. <b>Clic droit</b> sur le moniteur système : Gestionnaire des tâches de Windows. Deux voyants signalent le micro et la caméra tant qu'une application les utilise.</p>`],
["widget-zone", "Zone de notification et alimentation", "w-zone", `
<p>Les icônes de notification des programmes, avec le vrai menu de l'application au clic droit ; réseau, son et bouton d'alimentation à l'extrémité droite.</p>`],
["widget-boutons", "Boutons de la barre du haut", "w-horloge", `<ul><li><b>Afficher le bureau</b>, à l'extrémité gauche.</li><li><b>Masquer l'interface</b>, à droite de l'horloge.</li><li><b>Voyant d'enregistrement</b> avec sa durée, tant qu'un enregistrement tourne.</li><li><b>Icône Réglages de secours</b>, pour toujours retrouver les Réglages.</li></ul>`],
["widget-limites", "Limites d'abonnement IA", "r-limites", `
<p>Réglages ▸ Widgets : affiche ce qui est pris de vos limites Claude Code et Codex (5 heures · 7 jours), dans la barre de votre choix.</p>`],
["widget-batterie", "Batterie des périphériques", "w-batterie", `
<p>Pile de l'appareil sans fil le plus bas puis un niveau par appareil ; l'infobulle donne l'état et le temps restant estimé. Alerte unique sous le seuil (20 % par défaut), noms et masquage dans les Réglages. L'applet « Batterie » relève tout de suite.</p>`],
["widgets-scriptes-doc", "Widgets scriptés", "r-widgets", `
<p>Un petit fichier <code>.rhai</code> dans <code>%APPDATA%\\NeuraDesk\\mods</code> affiche un court texte dans la barre choisie. Réglages ▸ Widgets ▸ Widgets scriptés : ajouter un exemple, cocher, choisir la barre (six au plus). Sans accès aux programmes ni aux fichiers ; réseau seulement vers les hôtes déclarés. Voir « Écrire un widget scripté » dans l'onglet Aide.</p>`],
]],
["Outils du quotidien", [
["clipboard", "Presse-papiers", "clipboard", `<p>L'historique de ce que vous avez copié.</p><ul><li>Recherche dans l'historique ; un élément choisi peut être recopié, modifié, enregistré ou supprimé ; une image peut être pivotée.</li><li>Un texte peut être affiché en code QR ou lu à voix haute.</li><li>Générateur de mot de passe.</li><li>Les copies marquées « secrètes » par un gestionnaire de mots de passe n'entrent pas dans l'historique, qui reste dans <code>%APPDATA%\\NeuraDesk</code>.</li></ul>`],
["notes", "Notes", "notes", `<p>Vos notes, avec <code>#étiquettes</code> pour les ranger.</p><ul><li><b>Écrire</b> : gras, italique, barré, surligné, code, case à cocher, couleur ; <kbd>Ctrl</kbd>+<kbd>Entrée</kbd> ajoute la note. On peut aussi coller.</li><li><b>Retrouver</b> : recherche, filtres « Épinglées », « Archives », « Tâches à faire » et calendrier d'activité.</li><li><b>Revenir</b> : annuler et refaire (<kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd>).</li><li><b>Échanger</b> : importer un fichier Markdown ou texte, tout exporter en ZIP, synchronisation facultative entre ordinateurs (code NDNT1).</li><li>Une note peut porter une alarme ou un rappel, signalé dans la barre du haut.</li></ul>`],
["agenda", "Agenda", "agenda", `<p>Un agenda personnel ou partagé.</p><ul><li><b>Vues</b> : mois, semaine, jour, à venir ; mémos ; plusieurs calendriers.</li><li><b>Ajout rapide</b> : « Dentiste demain 15h » puis <kbd>Entrée</kbd> (aujourd'hui, demain, un jour de la semaine, « 12 mars », « 31/12 », « 15h30 »).</li><li><b>Événements</b> : commentaires possibles.</li><li><b>Fichiers</b> : import et export <code>.ics</code>.</li><li><b>Partage</b> : créer un agenda partagé, inviter par un code NDAG1, rejoindre. Voir « Tailscale » dans l'onglet Aide.</li></ul>`],
["calendar", "Calendrier et fêtes", "calendar-applet", `<p>Calendrier avec fêtes et saints du jour, recherche d'une fête, anniversaires et dates à vous avec rappel.</p>`],
["minuteur", "Minuteur", "minuteur", `<p>Cinq onglets.</p><ul><li><b>Comptes à rebours</b> : durées prêtes (1 à 30 min) ou libres, nom facultatif, son au choix ; « Répéter dans 5 min ».</li><li><b>Chronomètre</b> avec tours.</li><li><b>Alarmes</b> programmées.</li><li><b>Pomodoro</b> : durées de travail et de pauses réglables.</li><li><b>Jours</b> : compter les jours jusqu'à une date.</li></ul><p>Un décompte en cours apparaît dans la barre du haut.</p>`],
["meteo", "Météo", "meteo", `<p>Entrez une ville : prévisions des 24 prochaines heures et des jours suivants, cartes de pluie (radar), vent, orage et neige (molette : zoomer, glisser : se déplacer).</p>`],
["rss", "Flux RSS", "rss", `<p>Abonnements, articles et lecture en trois colonnes (RSS, Atom, JSON Feed), dossiers, OPML, texte complet, résumés rapides ou par IA locale, synchronisation et lecture sur téléphone. Touches : <code>j k o m s z t u r a /</code>.</p>`],
["calculatrice", "Calculatrice", "calculatrice", `<p>Calcul et courbes.</p><ul><li><b>Calcul</b> : saisie au clavier, historique réutilisable d'un clic, constantes, fonctions et variables.</li><li>Angles en degrés, radians, grades ou tours ; notation automatique, scientifique ou ingénieur ; 6 à 100 chiffres significatifs.</li><li>Résultats entiers en décimal, hexadécimal, octal ou binaire.</li><li><b>Courbes</b> : tracer des fonctions, recentrer, choisir le fond.</li></ul>`],
["equations", "Équations", "equations", `<p>Éditeur d'équations avec palette et code LaTeX. Copie ou enregistrement en PNG, SVG, LaTeX ou MathML (Word), et courbe quand c'est une fonction de x.</p>`],
["etagere", "Étagère de fichiers", null, `<p>Déposez des fichiers ou des dossiers sur l'icône ou dans la fenêtre, puis glissez-les vers un dossier ou une application, un par un ou tous ensemble. L'étagère ne retient que leur emplacement : ils ne sont jamais déplacés ni supprimés.</p>`],
["couleurs", "Sélecteur de couleurs", "couleurs", `<p>Pipette et nuancier, palettes à enregistrer, exporter et importer (<code>%APPDATA%\\NeuraDesk\\palettes\\</code>).</p>`],
["caracteres", "Caractères spéciaux", "caracteres", `<p>Choisissez un caractère : il est écrit dans le programme où vous travaillez.</p>`],
["kaomoji", "Kaomojis", "kaomoji", `<p>Des kaomojis par catégorie, plus les vôtres (« Éditer mes kaomojis »).</p>`],
["phonetique", "Symboles phonétiques", "phonetique", `<p>L'alphabet phonétique, avec l'écoute des mots et des sons. L'écoute demande une voix installée pour la langue : la fenêtre propose de l'installer.</p>`],
["maths", "Symboles techniques", "maths", `<p>Symboles mathématiques et techniques à insérer d'un clic.</p>`],
["lecteur", "Lecteur de livres", "lecteur", `<p>Livres EPUB, MOBI/AZW3, FB2, CBZ et PDF.</p><ul><li>Reprise à la page quittée, sommaire, dossiers pour ranger les livres.</li><li>Taille du texte, pages ou défilement, thème clair, sépia ou sombre.</li><li>Signets, surlignages en quatre couleurs et notes.</li><li>Lecture à voix haute à partir d'un endroit ou d'une sélection ; synchronisation avec le serveur.</li></ul>`],
["lecture-vocale", "Lecture à voix haute", "r-lecture", `<p>Lit les notifications, le texte copié, les notes ou un texte collé avec une voix installée depuis les Réglages ; export MP3. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>L</kbd> lit la sélection. Rien n'est envoyé sur Internet.</p>`],
]],
["Images, écran et documents", [
["capture", "Capture d'écran", null, `<p>Photographier l'écran.</p><ul><li><b>Clic</b> : l'interface se retire, puis on choisit quoi capturer (ou une webcam).</li><li><b>Clic droit</b> : les barres restent, pour les capturer aussi.</li><li><kbd>Ctrl</kbd>+<b>clic droit</b> : sélection directe d'une zone sur une image figée, puis l'éditeur.</li><li>L'aperçu se glisse vers un courriel ou une conversation : il y arrive en PNG.</li></ul>`],
["enregistrer", "Enregistrer (écran, webcam, micro)", "enregistrer", `<p>Enregistrer l'écran, une webcam ou un micro, selon les périphériques détectés (bouton d'actualisation).</p><ul><li><b>Clic</b> : l'interface se retire ; <b>clic droit</b> : elle reste.</li><li>Un voyant dans la barre du haut montre la durée tant que l'enregistrement tourne.</li><li>L'enregistrement passe par GStreamer : s'il manque, la fenêtre le dit et donne la commande d'installation.</li></ul>`],
["editeur-image", "Éditeur d'image", "editeur-image", `<p>Retoucher et annoter une image.</p><ul><li><b>Ouvrir</b> un fichier (<kbd>Ctrl</kbd>+<kbd>O</kbd>) ou coller (<kbd>Ctrl</kbd>+<kbd>V</kbd>) ; une capture s'y ouvre aussi.</li><li><b>Dessiner</b> : annotations, formes, texte, calques, annuler et rétablir.</li><li><b>Masquer</b> les informations privées repérées dans le texte (adresses e-mail, téléphones, IBAN, cartes bancaires, numéros de sécurité sociale, clés d'API, et vos propres mots) ; le repérage aide sans rien garantir : vérifiez avant d'envoyer, au bouton ou automatiquement à l'ouverture d'une capture (Réglages).</li><li><b>Texte</b> : reconnaissance par NAPS2 ou par le moteur de Windows.</li><li><b>Autocollant</b> : détoure le sujet avec un modèle local.</li><li><b>Sortir</b> : PNG (<kbd>Ctrl</kbd>+<kbd>S</kbd>), JPG, formats GIMP et Photoshop, épingler à l'écran, ouvrir ailleurs ou publier chez l'hébergeur choisi.</li></ul>`],
["scanner", "Scanner", "scanner", `<p>Numériser avec NAPS2, qui doit être installé.</p><ul><li>« Scanner une page » autant de fois que voulu, puis « Terminer » ou « Enregistrer sous ».</li><li>Voir, zoomer, pivoter, détacher une page.</li><li>OCR avec deux moteurs, que l'on peut comparer ; couche de texte dans le PDF.</li><li>Réglages : profil, source, résolution, couleur, format de page, redressement, dossier de destination.</li></ul>`],
["ascii", "ASCII art", "ascii", `<p>Transforme une image ou une vidéo en caractères ; copie, texte, page web, PNG ou vidéo.</p>`],
["image-epinglee", "Images épinglées", null, `<p>Une image posée à l'écran : molette pour la taille, <kbd>Ctrl</kbd>+molette pour l'opacité.</p>`],
["visionneuse", "Visionneuse de fichiers", "visionneuse", `<p>Affiche un fichier texte ou une image dans une fenêtre redimensionnable et épinglable, jusqu'à quatre à la fois.</p>`],
]],
["Système et réseau", [
["alimentation", "Alimentation", null, `<p>Verrouiller, veille, redémarrer, arrêter, déconnexion, mode d'alimentation, « Garder éveillé » (1 h, 2 h ou sans limite), luminosité des écrans compatibles, réglages et quitter NeuraDesk.</p>`],
["son", "Son", "son", `<p>Volume et coupure de la sortie et du micro, choix du périphérique, volume de chaque application qui joue. Clic droit : réglages son de Windows.</p>`],
["voicemeeter", "Voicemeeter", "voicemeeter", `<p>Panneau propre à Voicemeeter, quand il est installé.</p>`],
["reseau", "Réseau et Wi-Fi", "reseau", `<p>Filaire, Wi-Fi et Bluetooth, réseaux à portée et connexion ; « Réseaux enregistrés » copie un mot de passe (hors de l'historique) ou oublie un réseau.</p>`],
["dns", "Modifier réglages réseau", "dns", `<p>Les réglages réseau de Windows, par carte (filaire, Wi-Fi, Bluetooth).</p><ul><li><b>DNS</b> : préréglages chiffrés (DNS over HTTPS) ou adresses personnalisées.</li><li><b>Adresse IP</b> : IPv4 et IPv6, automatique (DHCP) ou manuelle.</li><li><b>Proxy</b>, <b>adresse MAC</b> et réglages avancés.</li><li>Pour un serveur DNS local et du filtrage, voir Unbound et Zen dans l'onglet Aide.</li></ul>`],
["terminal", "Terminal", "terminal", `<p>Des consoles dans un panneau.</p><ul><li>PowerShell 7, Windows PowerShell ou invite de commandes, chacun aussi en administrateur (icône bouclier).</li><li>Onglets et panneaux divisés ; masquer le panneau laisse les shells tourner.</li><li>Clic droit : menu ; <kbd>Ctrl</kbd>+clic droit : couleur de ce terminal.</li><li>Police et texture réglables.</li></ul>`],
["ssh", "Serveurs SSH", "ssh", `<p>Vos serveurs à un clic.</p><ul><li>Ajouter un serveur : nom, adresse, port, identifiant, mot de passe ou clé privée.</li><li>Un clic ouvre la connexion dans un nouvel onglet ; un volet SFTP transfère les fichiers.</li><li>Synchronisation des serveurs facultative : les mots de passe et les clés restent sur ce PC.</li></ul>`],
["ftp", "Client FTP", "ftp", `<p>Deux volets : le serveur d'un côté, « ce PC » de l'autre.</p><ul><li>Serveurs mémorisés ; FTP en clair ou FTPS explicite, avec option pour un certificat auto-signé.</li><li>Parcourir, télécharger, téléverser avec la progression, créer un dossier, renommer, supprimer.</li></ul>`],
["surveillance", "Surveillance", "surveillance", `<p>Savoir si vos machines et sites répondent.</p><ul><li>Ajouter une cible (IP, nom ou <code>https://</code>) : ping toutes les minutes, et vérification web avec « HTTP ». On peut reprendre les serveurs SSH.</li><li>Historique sur 1 h, 24 h, 7 j, 30 j ou 1 an ; alertes ; « Vérifier maintenant ».</li><li>Outils : traceroute, DNS, ports, certificat HTTPS, IPv4 / IPv6.</li><li>Synchronisation des cibles facultative.</li></ul>`],
["moniteur", "Moniteur système", "moniteur", `<p>Processeur, mémoire, carte graphique et disques, sur 5 min à 7 jours. Température du processeur avec PawnIO.</p>`],
["taches", "Gestionnaire de tâches", "taches", `<p>Processus avec processeur, mémoire et fils ; tri, filtre, « Terminer » avec confirmation (processus critiques refusés).</p>`],
["automatisations", "Automatisations", "automatisations", `<p>« <b>Quand</b> ceci arrive, <b>si</b> cela est vrai, <b>alors</b> fais ceci ».</p><ul><li><b>Quand</b> : une heure et des jours, le démarrage de NeuraDesk, un programme qui s'ouvre ou se ferme.</li><li><b>Si</b> (facultatif) : plage horaire, jours, programme en cours.</li><li><b>Alors</b> : lancer un programme, un fichier, une adresse, une commande ou un script ; thème, éclairage nocturne, notification, masquer l'interface.</li><li><b>Scripts</b> (.sh, .ps1, .bat, .cmd, .py, .vbs) : créer, classer, lancer, avec l'interpréteur choisi et un journal. Un script reçu du serveur doit être validé avant de pouvoir se lancer.</li></ul>`],
["remappage", "Remappage de touches", "r-remappage", `<p>Une touche ou un bouton de souris produit autre chose : séquences, double rôle, couches, par programme. Éteint par défaut ; <kbd>Ctrl</kbd>+<kbd>Maj</kbd>+<kbd>Alt</kbd>+<kbd>Échap</kbd> coupe tout. Détails dans l'onglet Aide.</p>`],
]],
["Personnaliser", [
["reglages", "Réglages", "settings", `<p>Presque tout se règle ici, avec une recherche et un onglet par écran secondaire : couleurs, tailles, styles, polices, widgets, notifications, performances, sauvegarde de la configuration.</p>`],
["textures", "Textures", "textures", `<p>Textures de l'interface et des terminaux : réglages du motif, bibliothèque, import et export <code>.ndtexture</code>.</p>`],
["shaders", "Éditeur de shaders", "shaders", `<p>Écrivez le motif animé du fond des barres, compilé et dessiné en direct.</p>`],
["lueurs", "Lueurs", "lueurs", `<p>Lueurs colorées autour de l'écran : position, opacité, rotation, effets enregistrables.</p>`],
["theme", "Thème, éclairage nocturne, verrouillage", null, `<p>Des applets qui agissent d'un clic : thème clair/sombre, éclairage nocturne, verrouillage, imprimantes, mises à jour et propriétés de Windows, loupe, narrateur, clavier visuel.</p>`],
["raccourcis-windows", "Raccourcis vers Windows", null, `<p>Des icônes qui ouvrent directement les outils de Windows : Gestionnaire de périphériques, réglages d'affichage, fonctionnalités facultatives, Observateur d'événements, ainsi que propriétés système, mises à jour et imprimantes.</p>`],
["mascotte", "Mascottes et animations", "r-mascotte", `<p>Des compagnons à l'écran, réglés dans Réglages ▸ Mascotte (l'applet les allume ou les éteint).</p><ul><li>La mascotte affichée sur l'écran choisi, à la taille voulue.</li><li>Des insectes (mouches, moustiques, papillons), activés un par un.</li><li>Quand l'ordinateur est inactif, sur option : un super-héros qui passe, un grimpeur qui monte.</li></ul>`],
["notifications-doc", "Notifications", "r-notifications", `<p>Les notifications de Windows reprises dans un bandeau et un historique ; codes de connexion à copier (désactivé par défaut) ; demandes de droits administrateur affichées tout de suite.</p>`],
["ecrans", "Écrans et fenêtres", null, `<p>Chaque écran a ses barres et ses tailles. Plein écran dans la zone centrale en option, temps d'écran par programme (désactivé par défaut), mise à jour par le menu du logo.</p>`],
]],
["Jeux", [
["jeu2048", "2048", "jeu2048", `<p>Flèches, Z Q S D ou glisser ; « Annuler » revient d'un coup.</p>`],
["cinq_ou_plus", "Cinq ou plus", "cinq_ou_plus", `<p>Déplacez une bille vers une case libre atteignable et alignez-en cinq.</p>`],
["quadrapassel", "Quadrapassel", "quadrapassel", `<p>Pièces qui tombent : <kbd>←</kbd><kbd>→</kbd> déplacer, <kbd>↑</kbd> tourner, <kbd>↓</kbd> descendre, <kbd>Espace</kbd> chute.</p>`],
["lightsoff", "Lights Off", "lightsoff", `<p>Un clic bascule la lumière et ses quatre voisines : éteignez tout.</p>`],
["reversi", "Reversi", "reversi", `<p>Encadrez les pions adverses pour les retourner ; trois niveaux.</p>`],
["bovo", "Bovo", "bovo", `<p>Alignez cinq pierres (vous avez les noirs) ; trois niveaux.</p>`],
["patience", "Patience", "patience", `<p>Klondike et d'autres réussites, avec annulation ; double-clic : aux fondations.</p>`],
]],
];
