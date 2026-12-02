// Tests de notes.js : `node pwa/test_notes.mjs` (aucune dépendance).
// Les valeurs de référence (empreintes, code d'invitation) viennent de `cas_de_notes.json`, partagé avec
// test_serveur_agenda.py et le test Rust de notes_echange.rs : un écart d'octet ferait diverger les copies.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as A from "./agenda.js";
import * as N from "./notes.js";

const cas = JSON.parse(readFileSync(new URL("../cas_de_notes.json", import.meta.url), "utf8"));
const JOUR = 86_400_000;
const id = (n) => n.toString(16).padStart(32, "0");
/** Un code `NDNT1.` fabriqué à la main (base64url sans remplissage, comme celui de NeuraDesk). */
const code = (o) => "NDNT1." + btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(o)))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

// ── Les valeurs partagées avec Rust et Python.
for (const c of cas.donnees) {
  assert.equal(A.canonique(c.donnees), c.canonique);
  const o = { id: id(0), genre: "note", calendrier: "", donnees: c.donnees, modifie: 5, supprime: false, auteur: "" };
  assert.equal(A.empreinte(o)[3], c.fnv);
}

// ── L'invitation `NDNT1.…` (jamais confondue avec `NDAG1.…`, qui porte le jeton de GROUPE).
assert.deepEqual(N.lireInvitation(cas.invitation.code), { jeton: cas.invitation.jeton, cible: cas.invitation.cible });
assert.deepEqual(N.lireInvitation("  " + cas.invitation.code + "\n"), { jeton: cas.invitation.jeton, cible: cas.invitation.cible });
assert.equal(N.lireInvitation(cas.invitation.code.replace("NDNT1", "NDAG1")), null);
assert.equal(A.lireInvitation(cas.invitation.code), null);
assert.equal(N.lireInvitation("NDNT1.%%%"), null);
assert.equal(N.lireInvitation(code({ jeton: "court", cible: "x" })), null);
assert.equal(N.lireInvitation(code({ jeton: "é".repeat(30), cible: "x" })), null);
assert.equal(N.lireInvitation(code({ jeton: "a".repeat(129) })), null);
assert.equal(N.lireInvitation(code({ jeton: "a".repeat(20) })).jeton, "a".repeat(20));
assert.equal(N.lireInvitation(code({ jeton: "a".repeat(20) })).cible, "", "la cible est facultative : l'appli parle à son propre serveur");
assert.equal(N.lireInvitation(undefined), null);
assert.equal(N.jetonValide("a b".padEnd(30, "c")), false);

// ── Création : exactement la forme que Rust relit (secondes pour created_at/updated_at, millisecondes pour modifie).
const t0 = 1_700_000_000_123;
const cree = N.creerNote({}, "  pain, œufs  ", t0);
const [note] = Object.values(cree.objets);
assert.deepEqual(note.donnees, { content: "pain, œufs", pinned: false, archived: false, created_at: 1_700_000_000, updated_at: 1_700_000_000 });
assert.equal(note.genre, "note");
assert.equal(note.calendrier, "");
assert.equal(note.auteur, "");
assert.equal(note.modifie, t0);
assert.equal(note.supprime, false);
assert.match(note.id, /^[0-9a-f]{32}$/);
assert.notEqual(N.objetNoteValide(note), null);
// Octet pour octet l'objet que Rust (`notes_echange.rs`) et le serveur relisent dans leurs propres tests.
assert.deepEqual({ ...note, id: cas.objet_pwa.id }, cas.objet_pwa);

// ── Refus : vide, trop long, trop gros une fois échappé, serveur plein.
assert.deepEqual(N.creerNote({}, "   ", t0), { erreur: "vide" });
assert.deepEqual(N.creerNote({}, "x".repeat(N.NOTE_CHARS_MAX + 1), t0), { erreur: "trop_long" });
assert.notEqual(N.creerNote({}, "x".repeat(N.NOTE_CHARS_MAX), t0).objets, undefined);
assert.deepEqual(N.creerNote({}, "\u0001".repeat(7000), t0), { erreur: "trop_gros" }); // 6 octets par caractère de contrôle
const plein = Object.fromEntries(Array.from({ length: N.NOTES_MAX }, (_, i) => [id(i + 1), { id: id(i + 1), genre: "note", calendrier: "", donnees: { content: "x" }, modifie: 1, supprime: true, auteur: "" }]));
assert.deepEqual(N.creerNote(plein, "une de trop", t0), { erreur: "plein" });

// ── Modification : garde alarme et champs inconnus, ne recule jamais, ne mute rien.
const avecAlarme = { ...note, donnees: { ...note.donnees, alarme: { date: [2026, 12, 25], heure: [8, 30], jours: 0 } } };
const base = { [note.id]: avecAlarme };
const fige = JSON.stringify(base);
const modifie = N.modifierNote(base, note.id, "autre texte", t0 + 5000);
assert.equal(JSON.stringify(base), fige, "pas de mutation");
const m = modifie.objets[note.id];
assert.equal(m.donnees.content, "autre texte");
assert.equal(m.donnees.updated_at, 1_700_000_005);
assert.equal(m.donnees.created_at, 1_700_000_000);
assert.deepEqual(m.donnees.alarme, avecAlarme.donnees.alarme);
assert.equal(m.modifie, t0 + 5000);
assert.equal(N.modifierNote(base, note.id, "autre", t0 - 10 * JOUR).objets[note.id].modifie, t0 + 1, "horloge reculée : jamais en deçà");
assert.equal(N.modifierNote(base, note.id, avecAlarme.donnees.content, t0 + 9).objets, base, "texte identique : rien ne change");
assert.deepEqual(N.modifierNote(base, id(99), "x", t0), { erreur: "inconnue" });
assert.deepEqual(N.modifierNote(base, note.id, "", t0), { erreur: "vide" });

// ── Épingler et archiver : `modifie` avance, `updated_at` (date d'édition du texte) non.
const epingle = N.basculerEpingle(base, note.id, t0 + 7000).objets[note.id];
assert.equal(epingle.donnees.pinned, true);
assert.equal(epingle.donnees.updated_at, 1_700_000_000);
assert.equal(epingle.modifie, t0 + 7000);
assert.equal(N.basculerArchive(base, note.id, t0 + 7000).objets[note.id].donnees.archived, true);

// ── Suppression : pierre tombale (jamais effacée d'ici).
const supprimee = N.supprimerNote(base, note.id, t0 + 8000).objets[note.id];
assert.equal(supprimee.supprime, true);
assert.deepEqual(supprimee.donnees, {}, "la pierre tombale ne garde pas le texte (lisible 90 jours sur le serveur sinon)");
assert.deepEqual(N.supprimerNote(N.supprimerNote(base, note.id, t0 + 8000).objets, note.id, t0 + 9000), { erreur: "inconnue" });

// ── Affichage : épinglées d'abord, puis la plus récemment éditée ; archivées à part ; pierres tombales jamais.
const o = (n, extra, modifie = 1, supprime = false) => ({ id: id(n), genre: "note", calendrier: "", donnees: { content: "n" + n, pinned: false, archived: false, created_at: 1, updated_at: 1, ...extra }, modifie, supprime, auteur: "" });
const liste = { ...Object.fromEntries([o(1, { updated_at: 10 }), o(2, { updated_at: 30 }), o(3, { updated_at: 20, pinned: true }), o(4, { archived: true }), o(5, {}, 1, true)].map((x) => [x.id, x])) };
assert.deepEqual(N.notesAffichees(liste, false).map((x) => x.id), [id(3), id(2), id(1)]);
assert.deepEqual(N.notesAffichees(liste, true).map((x) => x.id), [id(4)]);
assert.deepEqual(N.notesAffichees(liste, false, "N2").map((x) => x.id), [id(2)]);

// ── Fusion : accepte le genre `note`, refuse le reste, ordre total, commutative.
assert.equal(N.objetNoteValide({ ...note, genre: "memo" }), null);
assert.equal(N.objetNoteValide({ ...note, donnees: { pinned: true } }), null, "sans `content`, Rust la rejette");
assert.equal(N.objetNoteValide({ ...note, donnees: { content: 3 } }), null);
assert.equal(N.objetNoteValide({ ...note, calendrier: id(1) }), null, "une note n'a pas de calendrier");
assert.equal(N.objetNoteValide({ ...note, donnees: { content: "é".repeat(N.NOTE_JSON_MAX) } }), null);
assert.notEqual(N.objetNoteValide({ ...note, donnees: { content: "é".repeat(N.NOTE_CHARS_MAX) } }), null);
const x = o(7, {}, 5);
const y = { ...o(7, { content: "plus récent" }, 9) };
assert.deepEqual(N.fusionner(N.fusionner({}, [x]), [y]), N.fusionner(N.fusionner({}, [y]), [x]));
assert.equal(N.fusionner({}, [x, { ...x, id: "pas un id" }, { ...x, id: id(8), genre: "evenement" }])[x.id].id, x.id);
assert.equal(Object.keys(N.fusionner({}, [x, { ...x, id: "pas un id" }, { ...x, id: id(8), genre: "evenement" }])).length, 1);

// ── Purge des pierres tombales : > 100 jours ET déjà vues par le serveur (`derniere` = dernier échange réussi).
const maintenant = 400 * JOUR;
const tombe = (n, age) => o(n, {}, maintenant - age * JOUR, true);
const avecTombes = Object.fromEntries([tombe(1, 150), tombe(2, 50), tombe(3, 110), o(4, {}, 1)].map((v) => [v.id, v]));
const purge = N.purgerLesTombes(avecTombes, maintenant, maintenant - 120 * JOUR);
assert.deepEqual(Object.keys(purge).sort(), [id(2), id(3), id(4)].sort(), "id(1) : vieille et vue ; id(3) : vieille de 110 jours mais postérieure au dernier échange réussi (120 jours), donc peut-être jamais envoyée");
assert.deepEqual(Object.keys(N.purgerLesTombes(avecTombes, maintenant, maintenant)).sort(), [id(2), id(4)].sort());
assert.equal(N.purgerLesTombes(avecTombes, maintenant, 0), avecTombes, "aucun échange réussi : rien n'est purgé (même objet)");

// ── Le protocole : chemin des notes, jeton personnel, erreurs lisibles.
const reponse = (status, corps) => ({ status, ok: status >= 200 && status < 300, json: async () => corps });
const appels = [];
const reseau = (reponses) => async (url, opts) => {
  appels.push({ url, opts, corps: JSON.parse(opts.body) });
  return reponses.shift();
};
const objets = { [note.id]: note };
const recu = o(9, { content: "du téléphone voisin" }, 50);
let fusion = await N.echanger(objets, "j".repeat(30), reseau([reponse(200, { objets: [recu], voulus: [note.id] }), reponse(200, { objets: [], voulus: [] })]));
assert.equal(appels[0].url, "/v1/notes/echanger");
assert.equal(appels[0].opts.headers.Authorization, "Bearer " + "j".repeat(30));
assert.deepEqual(appels[0].corps.objets, []);
assert.deepEqual(Object.keys(appels[0].corps.resume), [note.id]);
assert.deepEqual(appels[1].corps.objets.map((v) => v.id), [note.id], "le second POST envoie ce que le serveur a demandé");
assert.deepEqual(Object.keys(fusion).sort(), [note.id, recu.id].sort());
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(401, {})])), { message: "jeton" });
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(400, { erreur: "quota" })])), { message: "quota" });
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(400, { erreur: "json" })])), { message: "reponse" });
await assert.rejects(N.echanger(objets, "j".repeat(30), async () => { throw new TypeError("offline"); }), { message: "reseau" });
// Un objet agenda glissé dans la réponse n'entre pas dans les notes.
fusion = await N.echanger({}, "j".repeat(30), reseau([reponse(200, { objets: [{ ...recu, genre: "evenement" }], voulus: [] })]));
assert.deepEqual(fusion, {});

// ── Le second POST échoue (serveur plein…) : ce que le premier a rapporté n'est PAS perdu.
{
  const voisine = o(11, { content: "reçue avant l'échec" }, 70);
  const echec = await N.echanger(objets, "j".repeat(30), reseau([reponse(200, { objets: [voisine], voulus: [note.id] }), reponse(400, { erreur: "quota" })])).catch((e) => e);
  assert.equal(echec.message, "quota");
  assert.deepEqual(Object.keys(echec.fusion).sort(), [note.id, voisine.id].sort(), "la fusion du premier échange accompagne l'erreur");
  const reseauMort = await N.echanger(objets, "j".repeat(30), reseau([reponse(200, { objets: [voisine], voulus: [note.id] }), reponse(500, {})])).catch((e) => e);
  assert.equal(reseauMort.message, "reponse");
  assert.ok(reseauMort.fusion[voisine.id]);
  const premierEchec = await N.echanger(objets, "j".repeat(30), reseau([reponse(401, {})])).catch((e) => e);
  assert.equal(premierEchec.fusion, undefined, "rien n'a été reçu : pas de fusion");
}

// ── Réponses mal formées.
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(200, { objets: "non", voulus: [] })])), { message: "reponse" });
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(200, { objets: [] })])), { message: "reponse" });
await assert.rejects(N.echanger(objets, "j".repeat(30), reseau([reponse(200, null)])), { message: "reponse" });

// ── Un envoi borné : ce qui ne tient pas dans le lot est redemandé à l'échange suivant.
{
  const gros = Object.fromEntries([1, 2, 3, 4].map((k) => [id(k), o(k, { content: "x".repeat(1000) })]).map(([k, v]) => [k, v]));
  const lot = A.requeteDesVoulus(gros, Object.keys(gros), 2500).objets;
  assert.ok(lot.length >= 1 && lot.length < 4, "borné");
  assert.deepEqual(lot.map((v) => v.id), Object.keys(gros).slice(0, lot.length), "dans l'ordre");
  assert.equal(A.requeteDesVoulus(gros, Object.keys(gros)).objets.length, 4, "sans borne : tout");
  assert.equal(A.requeteDesVoulus(gros, [id(1), id(99)], 1).objets.length, 1, "un objet plus gros que la borne part quand même, seul ; l'inconnu est ignoré");
}

// ── Des `donnees` mal typées ne passent pas (elles donneraient NaN / null et feraient refuser TOUTE la requête).
for (const mauvais of [{ updated_at: "x" }, { updated_at: 1.5 }, { created_at: null }, { pinned: "oui" }, { archived: 1 }]) {
  assert.equal(N.objetNoteValide({ ...note, donnees: { ...note.donnees, ...mauvais } }), null, JSON.stringify(mauvais));
}
assert.notEqual(N.objetNoteValide({ ...note, donnees: { content: "seul le texte est obligatoire" } }), null);

// ── Une note supprimée n'est plus modifiable ni épinglable.
{
  const morte = N.supprimerNote(base, note.id, t0 + 1).objets;
  assert.deepEqual(N.modifierNote(morte, note.id, "x", t0 + 2), { erreur: "inconnue" });
  assert.deepEqual(N.basculerEpingle(morte, note.id, t0 + 2), { erreur: "inconnue" });
  assert.deepEqual(N.basculerArchive(morte, note.id, t0 + 2), { erreur: "inconnue" });
}

// ── Les notes qu'un départ ferait PERDRE : celles modifiées depuis le dernier échange réussi (jamais vues du serveur).
{
  const v = (n, modifie, supprime = false) => ({ id: id(n), genre: "note", calendrier: "", donnees: { content: "x" }, modifie, supprime, auteur: "" });
  const stock = Object.fromEntries([v(1, 100), v(2, 900), v(3, 950, true), v(4, 1000)].map((x) => [x.id, x]));
  assert.equal(N.nonEnvoyees(stock, 500), 3, "tout ce qui est postérieur à l'échange, tombes comprises");
  assert.equal(N.nonEnvoyees(stock, 1000), 0, "rien d'après le dernier échange");
  assert.equal(N.nonEnvoyees(stock, 0), 4, "jamais synchronisé : tout est à risque");
  assert.equal(N.nonEnvoyees({}, 0), 0);
}

// ── Les limites du fichier partagé, et la taille mesurée en OCTETS (comme le serveur et Rust).
assert.equal(N.NOTE_JSON_MAX, cas.limites.note_octets_max);
assert.equal(N.NOTES_MAX, cas.limites.notes_max);
assert.notEqual(N.objetNoteValide({ ...note, donnees: { content: "€".repeat(10000) } }), null, "30 000 octets");
assert.equal(N.objetNoteValide({ ...note, donnees: { content: "€".repeat(11000) } }), null, "33 000 octets, 11 000 caractères seulement");
assert.notEqual(N.creerNote({}, "🥖".repeat(8000), t0).objets, undefined, "8000 emoji = 32 000 octets : le pire cas légitime passe");
assert.deepEqual(N.creerNote({}, "€".repeat(8000) + "\u0001".repeat(1500), t0), { erreur: "trop_long" });
assert.deepEqual(N.creerNote({}, "€".repeat(3000) + "\u0001".repeat(5000), t0), { erreur: "trop_gros" }, "9 000 + 30 000 octets > 32 768, pour 8000 caractères");

// ── La pierre tombale vide : même empreinte que Python et Rust.
assert.equal(A.canonique({}), cas.tombe.canonique);
assert.equal(A.empreinte({ id: id(0), genre: "note", calendrier: "", donnees: {}, modifie: 5, supprime: true, auteur: "" })[3], cas.tombe.fnv);
assert.notEqual(N.objetNoteValide({ id: id(1), genre: "note", calendrier: "", donnees: {}, modifie: 5, supprime: true, auteur: "" }), null);

// ── Invitation : remplissage `=` accepté, longueur base64 impossible refusée.
assert.notEqual(N.lireInvitation(code({ jeton: "a".repeat(20) }) + "=="), null);
assert.equal(N.lireInvitation("NDNT1.abcde"), null);

console.log("notes.js : tout est bon");

// ── Puces de tri : mêmes règles d'étiquettes que l'application (`notes::extract_tags`) ──
assert.deepEqual(N.extraireEtiquettes("#idée à voir #Projets/neuradesk, a#b # Titre ## T #a//b/ #Idée"), ["idée", "Projets/neuradesk", "a/b"]);
assert.deepEqual(N.extraireEtiquettes("```\n#code\n```\n`#inline` #vrai"), ["vrai"]);
assert.deepEqual(N.extraireEtiquettes("#"), []);
{
  const o = (n, content, extra = {}) => ({ id: id(n), genre: "note", modifie: n, donnees: { content, pinned: false, archived: false, created_at: n, updated_at: n, ...extra } });
  const objets = Object.fromEntries([o(1, "a #Maison"), o(2, "b #maison/travaux", { pinned: true }), o(3, "c #boulot"), o(4, "d #maison", { archived: true })].map((x) => [x.id, x]));
  assert.deepEqual(N.notesAffichees(objets, false, "", { etiquette: "maison" }).map((x) => x.id), [id(2), id(1)]);
  assert.deepEqual(N.notesAffichees(objets, false, "", { epinglees: true }).map((x) => x.id), [id(2)]);
  assert.deepEqual(N.etiquettesDesNotes(objets, false).map((t) => [t.nom, t.nombre]), [["boulot", 1], ["Maison", 1], ["maison/travaux", 1]]);
  assert.deepEqual(N.etiquettesDesNotes(objets, true).map((t) => t.nom), ["maison"]);
}
console.log("puces de tri : ok");

// ── Images : ajouter / retirer depuis le téléphone (la clé `images` disparaît avec la dernière image)
{
  const o = (donnees) => ({ id: id(1), genre: "note", calendrier: "", donnees: { content: "x", pinned: false, archived: false, created_at: 1, updated_at: 1, ...donnees }, modifie: 10, supprime: false, auteur: "" });
  const img = (file) => ({ file, width: 30, height: 20 });
  const A = "0123456789abcdef.png", B = "fedcba9876543210.png";
  let objets = { [id(1)]: o({}) };
  assert.equal(N.ajouterImage(objets, id(1), img("../x.png"), 99).erreur, "image");
  assert.equal(N.ajouterImage(objets, id(1), { ...img(A), width: 0 }, 99).erreur, "image");
  assert.equal(N.ajouterImage(objets, id(9), img(A), 99).erreur, "inconnue");
  objets = N.ajouterImage(objets, id(1), img(A), 99).objets;
  assert.deepEqual(objets[id(1)].donnees.images, [img(A)]);
  assert.equal(objets[id(1)].donnees.updated_at, 1, "ajouter une image n'est pas éditer le texte");
  assert.ok(objets[id(1)].modifie > 10);
  assert.equal(N.ajouterImage(objets, id(1), img(A), 200).objets, objets, "même nom : rien ne change");
  objets = N.ajouterImage(objets, id(1), img(B), 200).objets;
  assert.deepEqual(objets[id(1)].donnees.images.map((i) => i.file), [A, B]);
  objets = N.retirerImage(objets, id(1), A, 300).objets;
  assert.deepEqual(objets[id(1)].donnees.images.map((i) => i.file), [B]);
  objets = N.retirerImage(objets, id(1), B, 400).objets;
  assert.ok(!("images" in objets[id(1)].donnees), "plus d'image : la clé disparaît (même empreinte qu'une note sans image)");
  assert.equal(N.retirerImage(objets, id(1), B, 500).objets, objets);
  const pleine = Object.fromEntries([[id(1), o({ images: Array.from({ length: N.IMAGES_PAR_NOTE_MAX }, (_, k) => img(`${String(k).padStart(16, "0")}.png`)) })]]);
  assert.equal(N.ajouterImage(pleine, id(1), img(A), 99).erreur, "trop_d_images");
  assert.equal(N.IMAGE_OCTETS_MAX, cas.limites.image_octets_max);
}
console.log("images depuis le téléphone : ok");

// ── Images : une rotation REMPLACE l'image à la même place
{
  const A = "0123456789abcdef.png", B = "fedcba9876543210.png", C = "1111111111111111.png";
  const img = (file) => ({ file, width: 30, height: 20 });
  const objets = { [id(1)]: { id: id(1), genre: "note", calendrier: "", donnees: { content: "x", pinned: false, archived: false, created_at: 1, updated_at: 1, images: [img(A), img(B)] }, modifie: 10, supprime: false, auteur: "" } };
  const tournee = { file: C, width: 20, height: 30 };
  const r = N.remplacerImage(objets, id(1), A, tournee, 99).objets;
  assert.deepEqual(r[id(1)].donnees.images, [tournee, img(B)], "même place, nouvelles dimensions");
  assert.equal(r[id(1)].donnees.updated_at, 1);
  assert.ok(r[id(1)].modifie > 10);
  assert.equal(N.remplacerImage(objets, id(1), A, img(A), 99).objets, objets, "même fichier : rien ne change");
  assert.equal(N.remplacerImage(objets, id(1), C, tournee, 99).objets, objets, "image absente : rien ne change");
  assert.deepEqual(N.remplacerImage(objets, id(1), A, img(B), 99).objets[id(1)].donnees.images, [img(B)], "pas de doublon");
  assert.equal(N.remplacerImage(objets, id(1), A, { file: "x", width: 1, height: 1 }, 99).erreur, "image");
  assert.equal(N.remplacerImage(objets, id(9), A, tournee, 99).erreur, "inconnue");
}
console.log("rotation : ok");
