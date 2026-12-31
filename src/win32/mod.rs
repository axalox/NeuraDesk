pub mod apercu_espace;
pub mod app_categories;
pub mod app_identity;
pub mod appbar;
pub mod appicon;
pub mod apps;
pub mod apps_cache;
pub mod file_dialog;
pub mod cef_sous_dock;
pub mod sous_dock;
pub mod audio;
pub mod autrui;
pub mod automatisations;
pub mod bandeau;
pub mod bulle;
pub mod chien_de_garde;
pub mod bornes_echelle;
pub mod cef_app;
pub mod cef_apropos;
pub mod cef_bar_size;
pub mod cef_calendar;
pub mod calendrier_synchro;
pub mod cef_calendar_applet;
pub mod cef_clipboard;
pub mod cef_data;
pub mod cef_image_editor;
pub mod cef_minuteur;
pub mod cef_calculatrice;
pub mod cef_couleurs;
pub mod cef_surveillance;
pub mod cef_confirm;
pub mod cef_fenetre_bureau;
pub mod cef_dash;
pub mod cef_context;
pub mod cef_dossier_menu;
pub mod cef_network;
pub mod cef_notes;
pub mod cef_popup;
pub mod cef_settings;
pub mod cef_sound;
pub mod cef_spacer_size;
pub mod cef_test_window;
pub mod cef_voicemeeter;
pub mod capture_defilante;
pub mod capture_ecran;
pub mod poignees;
pub mod codes_connexion;
pub mod routage_audio;
pub mod saisie_rapide;
pub mod alim_ecran;
pub mod glisser_apercu;
pub mod glisser_fichier;
pub mod limites_ia;
pub mod temps_ecran;
pub mod desinstaller;
pub mod demande_droits;
pub mod clipboard;
pub mod clipboard_fichiers;
pub mod actions_fichiers;
pub mod partage;
/// Détecteur de doublons : le moteur, puis sa fenêtre.
pub mod doublons;
pub mod cef_doublons;
pub mod corbeille;
/// La sélection d'une capture s'accroche aux contrôles (UI Automation).
pub mod accroche;
pub mod cef_visionneuse;
pub mod texte_fichier;
pub mod toast_garde;
pub mod toast_duree;
pub mod toast_natif;
pub mod toast_veille;
pub mod clock;
pub mod debug_capture;
pub mod decodeur_document;
pub mod enregistrement;
pub mod gst;
/// La LECTURE À VOIX HAUTE (facultative, installée à la demande) : l'hôte et le
/// sous-processus `--tts-worker`.
pub mod lecture_voix;
pub mod lecture_voix_reglages;
pub mod lecture_voix_langue;
pub mod lecture_voix_pauses;
pub mod tts_mp3;
pub mod raccourci_lecture;
pub mod tts;
/// Le moteur de synthèse (sherpa-onnx chargé à la demande) — sous-processus seulement.
pub mod tts_moteur;
/// Le catalogue des voix et du moteur (URL, tailles, empreintes épinglées).
pub mod kitten_anglais;
pub mod kitten_bart;
pub mod kitten_donnees;
pub mod kitten_espeak;
pub mod kitten_frontend;
pub mod kitten_lexique;
pub mod kitten_misaki;
pub mod kitten_moteur;
pub mod kitten_msgpack;
pub mod kitten_norm;
pub mod kitten_nombres;
pub mod kitten_spacy;
pub mod tts_catalogue;
/// L'INSTALLATION à la demande de la lecture à voix haute (téléchargement vérifié).
pub mod tts_installation;
/// Joue le résultat sur une ou plusieurs sorties audio choisies.
pub mod tts_lecteur;
/// Le pilote de l'enregistreur (applet « Enregistrer »).
pub mod enregistreur;
/// La FENÊTRE de l'applet « Enregistrer ».
pub mod cef_enregistrer;
/// La FENÊTRE du jeu 2048 (fork de GNOME 2048).
pub mod cef_jeu2048;
/// La FENÊTRE du jeu « Cinq ou plus » (fork de GNOME Five or More).
pub mod cef_cinq_ou_plus;
/// La FENÊTRE du jeu « Quadrapassel » (fork du Tetris de GNOME).
pub mod cef_quadrapassel;
/// La FENÊTRE du jeu « Lights Off » (fork de GNOME Lights Off).
pub mod cef_lightsoff;
/// La FENÊTRE du jeu Reversi (Othello, « lagno » / iagno).
pub mod cef_reversi;
/// La FENÊTRE du jeu Bovo (Gomoku, cinq pierres alignées).
pub mod cef_bovo;
/// La FENÊTRE de la Patience (le Klondike de KDE, KPatience).
pub mod cef_patience;
/// La MASCOTTE : un personnage de page-mascot posé à l'écran (fenêtre en couches).
pub mod mascotte;
pub mod super_heros;
pub mod grimpeurs;
// Mouche, moustique et papillon qui volent et se posent à l'écran.
pub mod insectes;
/// Le DNS de Windows : lire les serveurs des cartes actives, les changer (UAC).
pub mod dns;
/// L'adresse IPv4 d'une carte (automatique ou manuelle) : onglet de l'applet
/// « Modifier réglages réseau » (voir `cef_dns`).
pub mod reseau_ip;
/// Les cartes Ethernet matérielles et leur état, lecture seule (voir `cef_network`).
pub mod agenda_ics;
pub mod agenda_actions;
pub mod agenda_echange;
pub mod agenda_http;
pub mod agenda_reglages;
pub mod agenda_sync;
pub mod carte_tailscale;
pub mod envoi_telephone;
pub mod secousse;
pub mod ouvrir_agenda;
pub mod polices_recommandees;
/// Le REMAPPAGE DE TOUCHES : le moteur pur, les configurations, le crochet clavier/souris bas niveau et
/// le chef d'orchestre que pilotent l'applet et les Réglages.
pub mod remappage_touches;
pub mod remappage_enregistrement;
pub mod remappage_raccourcis;
pub mod remappage_sequence;
pub mod remappage_configs;
pub mod remappage_crochet;
pub mod remappage_programme;
pub mod remappage;
pub mod agenda_partage;
pub mod reseau_filaire;
/// Les propriétés avancées du pilote d'une carte (voir `cef_dns`).
pub mod reseau_avance;
/// Les appareils Bluetooth associés, lecture seule (voir `cef_dns`).
pub mod bluetooth_appareils;
/// La batterie des périphériques sans fil (HID++ Logitech) — applet « Batterie ».
pub mod batterie_peripheriques;
/// Le lecteur de batteries multi-marques (pilotes BatteryHub, dans un exécutable à part).
pub mod batterie_alerte;
pub mod batterie_historique;
pub mod batterie_lecteur;
pub mod batterie_reglages;
/// Alt + Espace ouvre la recherche (raccourci global).
pub mod raccourci_reglages;
pub mod reinit_apparence;
pub mod raccourci_recherche;
/// La recherche unique : calcul, applis, réglages et commandes au-dessus des fichiers.
pub mod recherche_contenu;
pub mod recherche_filtre;
pub mod recherche_unique;
/// Le DNS chiffré (DNS over HTTPS) d'une carte : onglet DNS (voir `dns`).
pub mod dns_doh;
/// Catégorie, coût et renouvellement DHCP d'une carte : onglet Connexion.
pub mod reseau_connexion;
/// L'adresse MAC d'une carte : onglet Adresse MAC.
pub mod reseau_mac;
/// Le proxy de l'utilisateur (WinINet, sans UAC) : onglet Proxy.
pub mod reseau_proxy;
/// Les réseaux Wi-Fi à portée et les profils enregistrés (`wlanapi`) : la
/// liste du popup Réseau (voir `cef_network`).
pub mod reseaux_wifi;
/// La FENÊTRE de l'applet DNS (voir `dns`).
pub mod cef_dns;
/// La FENÊTRE de l'applet « Agenda partagé » (voir `agenda_partage`).
pub mod cef_agenda;
/// La FENÊTRE de l'applet « Capture d'écran » — même présentation que
/// l'enregistreur, avec la webcam en plus (voir `cef_capture`).
pub mod cef_capture;
pub mod desktop_previews;
pub mod desktops;
pub mod display;
pub mod document_image;
pub mod dpi;
pub mod epic_apps;
pub mod envoi_image;
pub mod coins_ecran;
pub mod coins_secondaires;
pub mod centre_haut;
pub mod harmonie_barres;
pub mod ombre_barre;
pub mod texture_terminaux;
pub mod ecran_accueil;
pub mod epingle;
pub mod eveil;
pub mod exe_metadata;
pub mod fade;
pub mod fetes;
pub mod format_psd;
pub mod format_xcf;
pub mod loupe;
pub mod palette_gpl;
/// La bibliothèque des effets de lueurs (voir `gfx::lueur`).
pub mod lueurs_effets;
pub mod textures_bibliotheque;
pub mod fuseau;
pub mod fullscreen_clock;
pub mod plein_ecran_zone;
/// Le fondu des fenêtres de NeuraDesk (les effets des autres applications ont été retirés).
pub mod fondu_fenetres;
pub mod temporisations;
pub mod jeux_fenetres;
pub mod jeux_guet;
pub mod gestionnaire_peripheriques;
pub mod observateur_evenements;
pub mod gog_apps;
pub mod media;
pub mod media_details;
#[cfg(test)] // une sonde : son seul point d'entrée est le test ignoré `ou_va_la_memoire`
pub mod memoire;
pub mod menu;
pub mod minuteur;
pub mod minuteur_jours;
pub mod calcul_analyse;
pub mod calcul_complexe;
pub mod calcul_eval;
pub mod calcul_fonctions;
pub mod calcul_nombre;
pub mod calcul_symbolique;
pub mod calculatrice;
/// **OÙ L'ON ÉCRIT** — la dernière fenêtre étrangère retenue et la frappe qui s'y
/// adresse. Partagé par les DEUX fenêtres qui écrivent (caractères, kaomojis) : la
/// cible est une propriété du bureau, elle n'a qu'un traqueur.
pub mod cible_de_frappe;
/// Les caractères accentués : la TABLE et la frappe (applet « Caractères »).
pub mod caracteres;
/// Les kaomojis : la TABLE (applet « Kaomojis »). La fenêtre est `cef_kaomoji`.
pub mod kaomoji;
/// Les kaomojis PERSONNELS, persistés — la seule partie que l'éditeur écrit.
pub mod kaomoji_perso;
/// La FENÊTRE des kaomojis — une page CEF, sœur de celle des caractères.
pub mod cef_kaomoji;
/// La FENÊTRE des caractères — une page CEF, comme la visionneuse.
pub mod cef_caracteres;
/// **L'AMÉLIORATION DE LUMINOSITÉ ET DE CONTRASTE D'UNE PAGE SCANNÉE** — le calcul
/// pur (histogramme, niveaux automatiques, pixels, écriture d'une COPIE), partagé
/// par les deux hôtes de la vue agrandie. L'état du réglage vit dans `cef_page_scan`.
pub mod amelioration;
/// L'APPLET SCANNER et son panneau — NAPS2 piloté depuis le dock.
pub mod scanner;
pub mod garde_taille;
pub mod fichiers_sync;
pub mod recus;
pub mod scripts;
pub mod cef_page_scan;
pub mod cef_scanner;
/// La FENÊTRE de l'éditeur de shaders — les motifs du dégradé animé (voir
/// `gfx::shader_utilisateur`).
pub mod cef_shaders;
/// Les symboles phonétiques : la TABLE (applet « Symboles phonétiques »).
pub mod phonetique;
pub mod phonetique_sons;
pub mod polices;
pub mod maths;
/// La FENÊTRE des symboles phonétiques — deux onglets, sœur des kaomojis.
pub mod cef_phonetique;
pub mod cef_maths;
/// Le DASH qui édite les lueurs (voir `gfx::lueur`).
pub mod cef_lueurs;
/// Le DASH qui édite la texture personnalisée (voir `gfx::texture_perso`).
pub mod cef_textures;
/// Démarrer et arrêter le Narrateur de Windows.
pub mod narrateur;
/// Ouvrir la Loupe de Windows (`Magnify.exe`) — à ne pas confondre avec `loupe`,
/// le grossissement de la pipette du sélecteur de couleurs.
pub mod loupe_windows;
/// Le clavier visuel de Windows (applet « Clavier visuel »).
pub mod clavier_visuel;
pub mod autocollants;
pub mod decoupage;
pub mod defilement_assemblage;
pub mod donnees_privees;
pub mod ocr;
pub mod ocr_mots;
pub mod texte_capture;
pub mod outils_applets;
pub mod portables;
pub mod outils_reseau;
pub mod surveillance;
/// Le moniteur système : mesures et historique (voir `cef_moniteur`).
pub mod moniteur_gourmands;
pub mod moniteur_systeme;
/// Les tâches qui consomment le plus de processeur (voir `cef_moniteur`).
pub mod moniteur_taches;
pub mod moniteur_gpu;
// Le décodage des registres y sert au SEUL `neuradesk-capteurs.exe`, qui
// inclut le même fichier : inutilisé ici, testé ici.
pub mod capteurs_medias;
#[allow(dead_code)]
pub mod capteurs_cpu;
/// Un graphique par disque et par carte graphique (voir `cef_moniteur`).
pub mod moniteur_peripheriques;
/// Le DASH du moniteur système.
pub mod cef_moniteur;
pub mod cef_sphere;
pub mod cef_ssh;
pub mod cef_fenetres;
pub mod clic_molette_bureau;
pub mod cef_terminal;
pub mod ssh;
pub mod ssh_serveurs;
/// Le DASH du client FTP (lot 0 : squelette — voir `docs/plans/ftp.md`).
pub mod cef_ftp;
pub mod cef_lecteur;
pub mod ascii_enreg;
pub mod ascii_ffmpeg;
pub mod ascii_mf;
pub mod ascii_rendu;
pub mod ascii_video;
pub mod cef_ascii;
pub mod cef_rss;
pub mod cef_taches;
pub mod cef_equations;
pub mod cef_conjugaison;
pub mod conjugaison;
pub mod depot_fichiers;
pub mod etagere;
pub mod cef_etagere;
pub mod widgets_scripts;
pub mod actions_processus;
pub mod connexions;
pub mod demarrage;
pub mod cef_taches_demarrage;
pub mod gestionnaire_taches;
pub mod rss_base;
pub mod rss_flux;
pub mod rss_ia;
pub mod rss_reseau;
pub mod rss_reglages;
pub mod rss_resume;
pub mod rss_synthese;
pub mod rss_publication;
pub mod rss_synchro;
pub mod lecteur;
pub mod lecteur_annotations;
pub mod lecteur_recherche;
pub mod lecteur_sync;
pub mod lecteur_fichiers;
/// Le cœur client FTP/FTPS (lot 1 : connexion et navigation).
pub mod ftp;
/// Les serveurs FTP mémorisés (`ftp.toml`) — lot 3 : profils.
pub mod ftp_serveurs;
pub mod commandes;
pub mod monitors;
pub mod network;
pub mod notification;
pub mod notes;
pub mod notes_echange;
pub mod notes_sync;
pub mod serveur_cles;
pub mod power;
/// La VERSION de Windows, lue une fois — la lignée (10 ou 11) se décide au
/// BUILD, jamais au majeur : Windows 11 annonce un majeur de 10. L'application
/// tourne sur les DEUX avec un seul exécutable (plancher : Windows 10 22H2).
pub mod os_version;
pub mod registry_util;
/// L'éclairage nocturne de Windows — et il n'a aucune API publique (voir sa doc de
/// module : un blob CloudStore relu et réécrit octet par octet).
pub mod night_light;

/// L'historique du presse-papiers sur le disque, chiffré.
pub mod presse_papiers_disque;
pub mod presse_papiers_ocr;
/// Le gestionnaire de FILE D'IMPRESSION de Windows — une seule commande, mais vérifiée
/// dans la documentation plutôt que devinée (voir sa doc de module).
pub mod printer;
pub mod reglages_ecran;
pub mod proprietes_systeme;
pub mod qui_utilise;
pub mod molette_volume;
pub mod vumetre;
pub mod epingle_raccourci;
pub mod fonctionnalites_facultatives;
pub mod centre_notifications;
pub mod everything;
pub mod cef_recherche;
pub mod cef_automatisations;
/// **LA MÉTÉO** (voir sa doc de module : Open-Meteo, fil dédié, et la ville
/// réglable depuis le panneau).
pub mod meteo;
pub mod meteo_carte;
/// La météo actuelle sous le calendrier du menu de l'horloge.
pub mod meteo_horloge;
pub mod horloges_monde;
pub mod conversion;
pub mod conversion_fichiers;
pub mod conversion_ffmpeg;
pub mod pdf_pages;
pub mod qr;
/// Lire les QR codes d’une capture.
pub mod lecture_qr;
/// Ce qu’on tire d’une capture en tâche de fond (QR, PDF).
pub mod capture_suites;
/// Les exports : PDF d’images, GIF d’un enregistrement.
pub mod fichier_provisoire;
pub mod pdf_images;
pub(crate) mod wic_image;
pub mod export_gif;
pub mod export_gif_tache;
pub mod lecture_video_mf;
pub mod debit_reseau;
pub mod cef_meteo;
pub mod cef_aide;
pub mod screen_dock;
pub mod show_desktop;
/// **JOUER UN SON** — le premier du dépôt (voir sa doc de module : l'application
/// n'avait jamais émis un seul son avant le 2026-09-24).
pub mod son;
pub mod steam_apps;
pub mod svg_raster;
pub mod firefox_profiles;
pub mod sysinfo;
pub mod taskbar_autohide;
pub mod taille_panneaux;
pub mod taskbar_pins;
pub mod taskbar_windows;
pub mod conpty;
pub mod lecteur_video;
pub mod pty;
pub mod theme;
// SONDE, et **uniquement une sonde** : ce module ne contient AUCUN code de
// production (voir sa doc), donc il n'existe que dans les binaires de test — il
// n'alourdit pas l'application, et rien de ce qu'il fabrique ne peut se
// déclencher en usage normal.
#[cfg(test)]
pub mod thumb_probe;
// SONDE, elle aussi — la seule qui touche à la fenêtre d'un AUTRE processus
// (région, place, alpha, visibilité), toujours restaurée par un `Drop`. Elle
// mesure si `PrintWindow` lit une fenêtre que PERSONNE NE VOIT, c'est-à-dire si
// un effet peut s'afficher sans que la fenêtre clignote d'abord (voir sa doc).
#[cfg(test)]
pub mod capture_probe;
// SONDE, elle aussi — même statut que `thumb_probe` ci-dessus : elle mesure ce
// que Windows expose de sa ZONE DE NOTIFICATION (dont l'énumération n'a AUCUNE
// API publique) avant qu'on décide par quelle voie l'afficher. Voir sa doc.
#[cfg(test)]
pub mod tray_probe;
// SONDE, elle aussi — et **la seule du dépôt qui ne soit PAS en lecture seule** :
// pour recevoir le flux `WM_COPYDATA` des icônes, sa fenêtre doit gagner le
// `FindWindow` du shell. Elle est isolée dans son propre module à dessein, et sa
// doc dit exactement ce qu'elle intercepte, ce qu'elle relaie et ce qu'elle
// s'interdit. Voir sa doc avant toute réutilisation.
#[cfg(test)]
pub mod tray_spy_probe;
pub mod tray_icons;
// L'ONGLET de l'interface masquée : la place de l'applet de masquage, gardée à
// l'écran pendant que tout le reste est caché. Voir sa doc.
pub mod onglet_masque;
// Le FLUX des icônes : une fenêtre imposteur `Shell_TrayWnd` qui RELAIE tout à la
// vraie barre et garde l'icône exacte de chaque application. Voir sa doc.
pub mod tray_flux;
// **LE FIL DE TRAVAIL DE LA ZONE DE NOTIFICATION** — l'énumération UI Automation
// coûte ~64 ms de médiane (mesuré ; la doc annonçait 42 ms) et tournait à chaque
// seconde sur le fil qui peint : c'est la cause des saccades, mesurée. Voir sa
// doc, qui porte aussi l'appartement COM et la
// raison pour laquelle ce déplacement est possible sans état partagé.
pub mod tray_worker;
pub mod tooltip;
pub mod uwp_apps;
pub mod usage_apps;
pub mod index_images;
pub mod cef_fonctionnement;
pub mod voicemeeter;
pub mod wallpaper_color;
pub mod material_you;
pub mod wgc;
pub mod window;
mod apercu_reduit;
#[cfg(test)]
mod apercu_reduit_sonde;
pub mod window_previews;
pub mod windows_update;
// **LA MISE À JOUR DEPUIS LA DERNIÈRE RELEASE GITHUB** — vérification, archive,
// préparation et assistant de remplacement. Voir sa doc de module pour l'ordre
// complet et pour la raison du processus séparé.
pub mod maj;
/// La signature des mises à jour (voir `maj`).
pub mod maj_signature;
