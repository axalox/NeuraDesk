// L'interface des notes privées (téléphone). Son état est À PART de celui de l'agenda (app.js) : clé de stockage,
// jeton, synchro et indicateur « en cours » séparés — un gros stock de notes ne peut pas faire échouer l'enregistrement
// de l'agenda, et les deux échanges ne se bloquent pas.
// Tout le texte entre par `textContent` (voir dom.js) : une note n'est jamais du HTML.
import { bouton, h } from "./dom.js";
import * as N from "./notes.js";

const CLE = "ndnt1";
const SYNCHRO_MS = 60_000;
const ERREURS = {
  jeton: "Invitation refusée par le serveur.",
  reseau: "Serveur injoignable (Tailscale connecté ?).",
  quota: "Le serveur est plein pour vos notes (suppressions récentes comprises) : elles se libèrent après 90 jours.",
  reponse: "Réponse inattendue du serveur.",
};
const REFUS = {
  vide: "La note est vide.",
  trop_long: `La note dépasse ${N.NOTE_CHARS_MAX} caractères.`,
  trop_gros: "La note est trop volumineuse (caractères spéciaux).",
  plein: "Trop de notes (suppressions récentes comprises) : le serveur n'en accepterait pas davantage.",
  inconnue: "Cette note n'existe plus.",
  image: "Image refusée.",
  trop_d_images: `Une note porte au plus ${N.IMAGES_PAR_NOTE_MAX} images.`,
};
/** `selection` : rien d'ouvert (`null`), une nouvelle note, ou l'identifiant d'une note ouverte. */
const NOUVELLE = "nouvelle";

/** Les liens avec app.js (qui possède le redessin et les saisies en cours), posés par `lier`. */
let liens = { redessiner() {}, oublierLesSaisies() {} };
let minuteur = null;
let aResynchroniser = false;
/** Change à chaque changement de compte : un échange parti avec l'ancien compte ne doit RIEN appliquer au nouveau. */
let generation = 0;

/** L'état change par REMPLACEMENT (`maj`), jamais par mutation. */
let nt = charger();

function charger() {
  let enregistre = {};
  try {
    const lu = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    enregistre = lu !== null && typeof lu === "object" ? lu : {}; // « null » enregistré : page blanche sinon
  } catch {
    enregistre = {};
  }
  return {
    objets: N.fusionner({}, Object.values(enregistre.objets ?? {})),
    jeton: N.jetonValide(enregistre.jeton) ? enregistre.jeton : "",
    derniere: Number.isSafeInteger(enregistre.derniere) ? enregistre.derniere : 0,
    selection: null, archivees: false, recherche: "", epinglees: false, etiquette: "",
    statut: "", erreur: "", enCours: false,
  };
}

function sauver() {
  const { objets, jeton, derniere } = nt;
  try {
    localStorage.setItem(CLE, JSON.stringify({ objets, jeton, derniere }));
  } catch {
    // Le stockage d'un téléphone (~5 Mo) est plus petit que le pire cas (1500 notes de 24 Ko) : on le DIT.
    nt = { ...nt, erreur: "Stockage du téléphone plein : les notes ne sont plus enregistrées sur cet appareil." };
  }
}

/** `redessiner: false` : pour une mise à jour de fond (synchro) pendant qu'une feuille est ouverte — ne pas remplacer le DOM sous les doigts. */
function maj(partiel, persister = false, redessiner = true) {
  if ("selection" in partiel) liens.oublierLesSaisies();
  nt = { ...nt, ...partiel };
  if (persister) sauver();
  if (redessiner) liens.redessiner();
}

/** Applique une modification du modèle (`{objets}` ou `{erreur}`), sauve, puis synchronise. */
function appliquer(resultat, apres = {}) {
  if (resultat.erreur) return maj({ erreur: REFUS[resultat.erreur] ?? "Action refusée." });
  maj({ objets: resultat.objets, erreur: "", ...apres }, true);
  void synchroniserNotes();
  return undefined;
}

// ───────────────────────────── l'API pour app.js ─────────────────────────────

export function lier(nouveaux) {
  liens = nouveaux;
}

export const notesConfigurees = () => nt.jeton !== "";

/**
 * Demande confirmation avant de retirer les notes de CE téléphone (autre compte, ou « oublier »). ⛔ Dire la vérité :
 * ce qui n'a pas encore atteint le serveur sera PERDU, pas « conservé sur le serveur ».
 */
export function confirmerLeDepart(raison) {
  const perdues = N.nonEnvoyees(nt.objets, nt.derniere);
  const sort = perdues > 0
    ? `⚠️ ${perdues} modification(s) ou note(s) n'ont pas encore été envoyées au serveur et seront PERDUES. Ouvrez d'abord l'onglet Notes en ligne pour les synchroniser.`
    : "Vos notes restent sur le serveur.";
  return confirm(`${raison}\n\n${sort}\n\nContinuer ?`);
}
export const jetonDesNotes = () => nt.jeton;
export const statutNotes = () => (nt.enCours ? "Synchronisation…" : nt.statut);

/**
 * Se relie à un compte. ⛔ Un AUTRE compte repart de zéro : les notes de la personne précédente ne doivent jamais être
 * envoyées sur le compte de la suivante. (Le même compte garde ses notes.) Ne démarre pas la synchro : `demarrerNotes`.
 */
export function rejoindreNotes(jeton) {
  generation += 1;
  const memeCompte = nt.jeton === jeton;
  liens.oublierLesSaisies();
  nt = { ...nt, jeton, objets: memeCompte ? nt.objets : {}, derniere: memeCompte ? nt.derniere : 0, selection: null, erreur: "", statut: "", enCours: false };
  sauver();
}

function oublierLeCompte() {
  generation += 1;
  clearInterval(minuteur);
  minuteur = null;
  nt = { ...nt, jeton: "", objets: {}, derniere: 0, selection: null, erreur: "", statut: "", enCours: false };
  sauver();
  liens.redessiner();
}

export function demarrerNotes() {
  void synchroniserNotes();
  clearInterval(minuteur);
  minuteur = setInterval(() => document.visibilityState === "visible" && void synchroniserNotes(), SYNCHRO_MS);
}

const heure = () => new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

export async function synchroniserNotes() {
  if (!nt.jeton) return;
  if (nt.enCours) {
    aResynchroniser = true;
    return;
  }
  if (!navigator.onLine) return;
  const monCompte = generation;
  nt = { ...nt, enCours: true };
  let recu;
  try {
    recu = { objets: await N.echanger(nt.objets, nt.jeton) };
  } catch (e) {
    // Un échec du second envoi (serveur plein…) rapporte quand même ce que le premier échange a reçu.
    recu = { erreur: ERREURS[e?.message] ?? ERREURS.reponse, objets: e?.fusion };
  }
  if (monCompte !== generation) return; // le compte a changé pendant l'échange : rien de ceci ne le concerne
  const surPlace = nt.selection === null; // une feuille ouverte n'est pas redessinée sous les doigts
  // On fusionne dans l'état COURANT : ce qui a été saisi pendant l'échange ne doit pas disparaître.
  if (recu.erreur) {
    const recues = recu.objets ? { objets: N.fusionner(nt.objets, Object.values(recu.objets)) } : {};
    maj({ ...recues, enCours: false, erreur: recu.erreur }, recu.objets !== undefined, surPlace);
  } else {
    // ⛔ Purge avec la date de l'échange PRÉCÉDENT : une tombe plus récente n'a pas forcément atteint le serveur.
    const maintenant = Date.now();
    const objets = N.purgerLesTombes(N.fusionner(nt.objets, Object.values(recu.objets)), maintenant, nt.derniere);
    maj({ objets, derniere: maintenant, enCours: false, erreur: "", statut: "À jour à " + heure() }, true, surPlace);
  }
  if (aResynchroniser) {
    aResynchroniser = false;
    void synchroniserNotes();
  }
}

// ───────────────────────────── écrans ─────────────────────────────

function ecranRejoindre() {
  const champ = h("input", { cle: "notes-code", type: "text", placeholder: "NDNT1.…", autocomplete: "off", autocapitalize: "off", spellcheck: "false" });
  const valider = () => {
    const invitation = N.lireInvitation(champ.value);
    if (!invitation) return maj({ erreur: "Ce code d'invitation n'est pas valide." });
    rejoindreNotes(invitation.jeton);
    demarrerNotes();
    liens.redessiner();
    return undefined;
  };
  return h("section", { class: "carte" },
    h("h1", {}, "Notes privées"),
    h("p", {}, "Collez le code « NDNT1… » de NeuraDesk (Notes → Synchronisation). Vos notes sont stockées sur le serveur, séparées de celles des autres personnes ; la personne qui administre ce serveur peut néanmoins les lire."),
    h("label", {}, "Code d'invitation", champ),
    bouton("Rejoindre", valider, "principal"),
    nt.erreur && h("p", { class: "erreur", role: "alert" }, nt.erreur));
}

const premiereLigne = (texte) => texte.split("\n").find((l) => l.trim() !== "")?.trim() ?? "";
const dateCourte = (secondes) => new Date(secondes * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "short" });

function carteDeNote(o) {
  const contenu = String(o.donnees.content);
  const titre = premiereLigne(contenu);
  const suite = contenu.slice(contenu.indexOf(titre) + titre.length).trim();
  return h("button", { type: "button", class: "note-carte", onclick: () => maj({ selection: o.id, erreur: "" }) },
    h("strong", {}, (o.donnees.pinned === true ? "📌 " : "") + titre),
    suite && h("span", { class: "apercu" }, suite),
    h("span", { class: "date" }, dateCourte(o.donnees.updated_at ?? 0)));
}

function listeDeNotes() {
  // Les cartes se remplacent SEULES à chaque frappe de la recherche : redessiner tout l'écran couperait la saisie du clavier.
  const cartes = () => {
    const notes = N.notesAffichees(nt.objets, nt.archivees, nt.recherche, { epinglees: nt.epinglees, etiquette: nt.etiquette });
    return [notes.length === 0 && h("p", { class: "discret" }, nt.recherche || nt.epinglees || nt.etiquette ? "Aucune note ne correspond." : nt.archivees ? "Aucune note archivée." : "Aucune note."), notes.map(carteDeNote)];
  };
  const zone = h("div", { class: "cartes" }, cartes());
  const filtrer = (ev) => {
    nt = { ...nt, recherche: ev.target.value };
    zone.replaceChildren(...h("div", {}, cartes()).childNodes);
  };
  const recherche = h("input", { cle: "notes-recherche", type: "search", placeholder: "Rechercher", value: nt.recherche, oninput: filtrer });
  const onglet = (archivees, texte) => bouton(texte, () => maj({ archivees, epinglees: false, etiquette: "" }), nt.archivees === archivees ? "actif" : "");
  // Les puces de tri (comme le panneau de l'app) : Toutes, Épinglées, puis une par étiquette `#mot`. Un second tap la désactive.
  const puce = (texte, actif, filtre) => bouton(texte, () => maj(filtre), actif ? "actif" : "");
  const puces = N.etiquettesDesNotes(nt.objets, nt.archivees);
  const aucune = !nt.epinglees && !nt.etiquette;
  return h("section", { class: "liste" },
    nt.erreur && nt.selection === null && h("p", { class: "erreur", role: "alert" }, nt.erreur),
    recherche,
    h("div", { class: "vues" }, onglet(false, "Notes"), onglet(true, "Archivées")),
    h("div", { class: "puces", role: "group", "aria-label": "Trier les notes" },
      puce("Toutes", aucune, { epinglees: false, etiquette: "" }),
      puce("📌 Épinglées", nt.epinglees, { epinglees: !nt.epinglees, etiquette: "" }),
      puces.map((t) => puce(`#${t.nom} ${t.nombre}`, nt.etiquette.toLowerCase() === t.nom.toLowerCase(), { epinglees: false, etiquette: nt.etiquette.toLowerCase() === t.nom.toLowerCase() ? "" : t.nom }))),
    zone,
    bouton("Oublier ce compte sur ce téléphone", () => {
      if (confirmerLeDepart("Retirer vos notes de ce téléphone ?")) oublierLeCompte();
    }, "danger"));
}

// ───────────────────────────── les images (lecture seule) ─────────────────────────────
// Elles se VOIENT ici, elles s'ajoutent depuis NeuraDesk. Le fichier vient du serveur avec le jeton personnel (jamais dans
// une URL), puis devient une URL `blob:` gardée EN MÉMOIRE seulement : rien d'une image n'est écrit sur le téléphone.
const imagesChargees = new Map();

async function urlDeImage(nom) {
  const cle = `${nt.jeton.slice(0, 12)}/${nom}`;
  if (!imagesChargees.has(cle)) {
    imagesChargees.set(cle, fetch(`/v1/notes/images/${nom}`, { headers: { Authorization: `Bearer ${nt.jeton}` } }).then(async (r) => {
      if (!r.ok) throw new Error(String(r.status));
      return URL.createObjectURL(await r.blob());
    }));
    imagesChargees.get(cle).catch(() => imagesChargees.delete(cle)); // une erreur n'est pas gardée : on réessaiera
  }
  return imagesChargees.get(cle);
}

/** Les images d'une note (`donnees.images`) et de quoi en retirer ; rien si la note n'en a pas. */
function imagesDeLaNote(ancien) {
  const liste = Array.isArray(ancien?.donnees.images) ? ancien.donnees.images : [];
  const valides = liste.filter((i) => i && N.nomDImageValide(i.file)).slice(0, N.IMAGES_PAR_NOTE_MAX);
  if (valides.length === 0) return null;
  return h("div", { class: "note-images" }, valides.map((i) => {
    const image = h("img", { class: "note-image", alt: "Image de la note", loading: "lazy" });
    const absente = h("p", { class: "discret" }, "Image en cours de chargement…");
    urlDeImage(i.file).then((url) => { image.src = url; absente.remove(); }).catch(() => { absente.textContent = "Image pas encore disponible sur le serveur."; });
    const tourner = (horaire, libelle, signe) => h("button", {
      type: "button", "aria-label": libelle, title: libelle, disabled: nt.imageEnCours === true,
      onclick: () => void tournerUneImage(ancien.id, i.file, horaire),
    }, signe);
    const retirer = bouton("Retirer l'image", () => {
      if (confirm("Retirer cette image de la note ?")) appliquer(N.retirerImage(nt.objets, ancien.id, i.file, Date.now()));
    }, "danger");
    return h("div", {}, image, absente, h("div", { class: "actions" }, tourner(false, "Tourner à gauche", "↺"), tourner(true, "Tourner à droite", "↻"), retirer));
  }));
}

// ───────────────────────────── ajouter une image depuis le téléphone ─────────────────────────────
// Le fichier choisi (photo, capture…) est RÉDUIT puis ré-encodé en PNG par le navigateur (le serveur et NeuraDesk ne lisent que
// du PNG, et une photo de 12 Mpx ne tient pas dans le plafond). Son nom = 16 premiers hex du SHA-256 du PNG. ⛔ L'ordre compte :
// le fichier est posé sur le serveur AVANT que la note ne le nomme, sinon les autres appareils croiraient l'image perdue.
const COTE_IMAGE_MAX = 2048;

export /** Une toile → `{ png, file, width, height }` (nom = 16 premiers hex du SHA-256 du PNG), ou `null` si le PNG dépasse le plafond. */
async function encoderLaToile(toile) {
  const png = await new Promise((fini) => toile.toBlob(fini, "image/png"));
  if (!png || png.size > N.IMAGE_OCTETS_MAX) return null;
  const empreinte = new Uint8Array(await crypto.subtle.digest("SHA-256", await png.arrayBuffer()));
  const nom = Array.from(empreinte.slice(0, 8), (o) => o.toString(16).padStart(2, "0")).join("") + ".png";
  return { png, file: nom, width: toile.width, height: toile.height };
}

export async function preparerLImage(fichier) {
  const source = await createImageBitmap(fichier);
  let cote = COTE_IMAGE_MAX;
  for (let essai = 0; essai < 4; essai += 1) {
    const echelle = Math.min(1, cote / Math.max(source.width, source.height));
    const largeur = Math.max(1, Math.round(source.width * echelle));
    const hauteur = Math.max(1, Math.round(source.height * echelle));
    const toile = document.createElement("canvas");
    toile.width = largeur;
    toile.height = hauteur;
    toile.getContext("2d").drawImage(source, 0, 0, largeur, hauteur);
    const prete = await encoderLaToile(toile);
    if (prete) return prete;
    cote = Math.round(cote * 0.7);
  }
  throw new Error("image trop lourde");
}

/** Un quart de tour d'une image (PNG ou autre), SANS la redimensionner : même taille de pixels, côtés échangés. */
export async function tournerEnPng(blob, horaire) {
  const source = await createImageBitmap(blob);
  const toile = document.createElement("canvas");
  toile.width = source.height;
  toile.height = source.width;
  const contexte = toile.getContext("2d");
  if (horaire) {
    contexte.translate(source.height, 0);
    contexte.rotate(Math.PI / 2);
  } else {
    contexte.translate(0, source.width);
    contexte.rotate(-Math.PI / 2);
  }
  contexte.drawImage(source, 0, 0);
  const prete = await encoderLaToile(toile);
  if (!prete) throw new Error("image trop lourde");
  return prete;
}

/**
 * Prépare une image (`preparer`), la POSE sur le serveur, puis écrit la note avec `ecrire(prete)` — dans CET ordre. ⛔ Le compte qui
 * change pendant l'envoi abandonne tout : ce fichier n'est plus à nous. `refus` : le début du message d'erreur.
 */
async function poserUneImage(preparer, ecrire, refus) {
  const compte = generation;
  maj({ imageEnCours: true, erreur: "" });
  try {
    const prete = await preparer();
    const reponse = await fetch(`/v1/notes/images/${prete.file}`, {
      method: "PUT",
      headers: { Authorization: `Bearer ${nt.jeton}`, "Content-Type": "image/png" },
      body: prete.png,
    });
    if (compte !== generation) return;
    if (reponse.status === 507) throw new Error("L'espace d'images du serveur est plein.");
    if (!reponse.ok) throw new Error(`Le serveur a refusé l'image (${reponse.status}).`);
    imagesChargees.set(`${nt.jeton.slice(0, 12)}/${prete.file}`, Promise.resolve(URL.createObjectURL(prete.png)));
    maj({ imageEnCours: false });
    appliquer(ecrire(prete));
  } catch (e) {
    if (compte === generation) maj({ imageEnCours: false, erreur: `${refus} : ${e.message || "erreur"}` });
  }
}

const ajouterUneImage = (id, fichier) => poserUneImage(() => preparerLImage(fichier), (prete) => N.ajouterImage(nt.objets, id, prete, Date.now()), "Image non ajoutée");

/** Un quart de tour : le fichier actuel (relu sur le serveur) est tourné en un fichier NOUVEAU qui prend sa place dans la note. */
const tournerUneImage = (id, fichier, horaire) => poserUneImage(
  async () => {
    // ⛔ Pas `fetch(urlBlob)` : la CSP (`connect-src 'self'`) refuse les adresses blob: ; on relit le fichier sur le serveur.
    const r = await fetch(`/v1/notes/images/${fichier}`, { headers: { Authorization: `Bearer ${nt.jeton}` } });
    if (!r.ok) throw new Error(`image introuvable sur le serveur (${r.status})`);
    return tournerEnPng(await r.blob(), horaire);
  },
  (prete) => N.remplacerImage(nt.objets, id, fichier, prete, Date.now()),
  "Image non tournée");

/**
 * Nouvelle note (`ancien` absent) : le texte est d'abord ENREGISTRÉ comme note (une image n'existe que dans une note), puis la feuille
 * reste ouverte sur cette note et l'image s'y ajoute. Texte vide : refusé avant tout, comme « Enregistrer ».
 */
function creerPourAjouterUneImage(champ) {
  const resultat = N.creerNote(nt.objets, champ.value, Date.now());
  if (resultat.erreur) {
    maj({ erreur: REFUS[resultat.erreur] ?? "Action refusée." });
    return null;
  }
  const id = Object.keys(resultat.objets).find((k) => !(k in nt.objets));
  maj({ objets: resultat.objets, selection: id, erreur: "" }, true);
  return id;
}

function boutonAjouterImage(ancien, champ) {
  const choix = h("input", { type: "file", accept: "image/*", class: "cache", "aria-label": "Choisir une image" });
  choix.addEventListener("change", () => {
    const fichier = choix.files && choix.files[0];
    choix.value = "";
    if (!fichier) return;
    const id = ancien ? ancien.id : creerPourAjouterUneImage(champ);
    if (id) void ajouterUneImage(id, fichier);
  });
  return h("div", {}, choix, bouton(nt.imageEnCours ? "Envoi de l'image…" : "Ajouter une image", () => choix.click(), ""));
}

function feuilleDeNote() {
  if (nt.selection === null) return null;
  const nouvelle = nt.selection === NOUVELLE;
  const ancien = nouvelle ? null : nt.objets[nt.selection];
  if (!nouvelle && !(ancien && !ancien.supprime)) return null; // supprimée ailleurs entre-temps
  const champ = h("textarea", { cle: "note-texte", class: "note-texte", rows: "12", maxlength: String(N.NOTE_CHARS_MAX), placeholder: "Votre note…" }, ancien?.donnees.content ?? "");
  const enregistrer = (ev) => {
    ev.preventDefault();
    const resultat = nouvelle ? N.creerNote(nt.objets, champ.value, Date.now()) : N.modifierNote(nt.objets, ancien.id, champ.value, Date.now());
    appliquer(resultat, { selection: null });
  };
  const sur = (action, apres = {}) => () => appliquer(action(nt.objets, ancien.id, Date.now()), apres);
  return h("div", { class: "voile", role: "dialog", "aria-modal": "true" },
    h("form", { class: "feuille", onsubmit: enregistrer },
      h("h2", {}, nouvelle ? "Nouvelle note" : "Modifier la note"),
      champ,
      imagesDeLaNote(ancien),
      boutonAjouterImage(ancien, champ),
      nt.erreur && h("p", { class: "erreur", role: "alert" }, nt.erreur),
      h("div", { class: "actions" }, h("button", { type: "submit", class: "principal" }, "Enregistrer"), bouton("Fermer", () => maj({ selection: null, erreur: "" }))),
      ancien && h("div", { class: "actions" },
        bouton(ancien.donnees.pinned === true ? "Désépingler" : "Épingler", sur(N.basculerEpingle)),
        bouton(ancien.donnees.archived === true ? "Désarchiver" : "Archiver", sur(N.basculerArchive, { selection: null })),
        bouton("Supprimer", () => {
          if (confirm("Supprimer cette note ?")) sur(N.supprimerNote, { selection: null })();
        }, "danger"))));
}

/** L'onglet Notes : rend une liste d'éléments (la liste, le bouton « + », la feuille d'édition éventuelle). */
export function ecranNotes() {
  if (!nt.jeton) return [ecranRejoindre()];
  return [
    listeDeNotes(),
    h("button", { type: "button", class: "plus", "aria-label": "Nouvelle note", onclick: () => maj({ selection: NOUVELLE, erreur: "" }) }, "+"),
    feuilleDeNote(),
  ];
}
