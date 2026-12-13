# Applet « Lecteur » (livres électroniques et documents) — plan

Demande du 2026-12-13 : lire des livres électroniques et documents dans les formats courants ; annoter, surligner ;
lecture à voix haute (TTS) ; synchronisation des documents avec le serveur. Inspirations : Librera Reader, Readest.

## Références (inspiration des FONCTIONS seulement — aucun code copié)
- readest/readest — AGPL-3.0 (⛔ ne pas copier de code). Fonctions : EPUB/PDF/MOBI/AZW3/FB2/CBZ/TXT, recherche plein texte,
  surlignages + signets + notes, dictionnaire/Wikipédia, traduction, TTS multilingue, bibliothèque (étagères),
  OPDS/Calibre, synchro progression + notes + fichiers, KOReader sync.
- foobnix/LibreraReader — licence non déclarée (⛔ idem) ; Android. Fonctions : PDF/EPUB/MOBI/DjVu/FB2/TXT/RTF/AZW/HTML/CBZ/CBR/DOC(X),
  OPDS, signets, surlignage/soulignage, dictionnaire, mode jour/nuit, défilement auto.

## Moteurs (bibliothèques, licences compatibles)
- **foliate-js** (MIT) : EPUB, MOBI/AZW3 (KF8), FB2, CBZ, pagination, CFI, surcouche d'annotations ; ES modules sans build.
- **pdf.js** (Apache-2.0) : PDF (couche de texte → sélection, surlignage, TTS).
- Hors lot 1 : DjVu, RTF, DOC/DOCX, CBR (RAR), TXT/MD/HTML (TXT/MD/HTML sont triviaux → lot 2).
- Les deux tournent dans une page CEF, comme les autres applets (aucune dépendance Rust nouvelle pour le rendu).

## Lots
0. Page `assets/popups/lecteur.html` + câblage d'applet (modèle : dernière applet ajoutée) ; ouvrir un fichier ; EPUB/FB2/MOBI/CBZ ; progression mémorisée.
1. PDF (pdf.js) ; table des matières ; recherche plein texte ; thèmes/police/marges.
2. Bibliothèque (étagères, couvertures, dernier lu) ; TXT/MD/HTML.
3. Annotations : surlignage (4 couleurs), note, signet ; liste/export ; stockées à part du fichier (CFI / page+plage).
4. TTS : phrase par phrase via `tts_lecteur`/`lecture_voix` (existants), surlignage de la phrase lue, suivi de la page.
5. Synchro : famille « livres » de `fichiers_sync` (fichiers) + objets {progression, annotations} (petits, « dernier gagne ») ;
   ⛔ grosses données : voir `canal grosses données` ; nouveau compte/famille, jamais mélangé aux notes ni à l'agenda.
6. Plus tard : dictionnaire/Wikipédia, traduction, OPDS/Calibre, DjVu, DOCX.

## Décisions à confirmer par l'utilisateur
- Moteurs vendorés dans `assets/` (foliate-js ~ 300 Ko, pdf.js ~ 3 Mo) : OK ?
- Synchro : fichiers du livre aussi (lourd) ou seulement progression + annotations ? (recommandé : les deux, livres à la demande)
- Cible : application principale (page CEF, recommandé) — pas le prototype GPUI.
