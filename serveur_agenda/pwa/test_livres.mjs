// Tests de livres.js : `node pwa/test_livres.mjs` (aucune dépendance).
// Les valeurs de référence viennent de `cas_de_livres.json`, partagé avec Rust (lecteur_sync.rs) et Python (serveur_agenda.py) :
// une règle qui diverge ferait refuser la requête ENTIÈRE par le serveur, ou entrer chez nous ce qu'il refuse.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import * as L from "./livres.js";

const cas = JSON.parse(readFileSync(new URL("../cas_de_livres.json", import.meta.url), "utf8"));
const SHA = "a".repeat(64);
const T0 = 1_800_000_000_000;

// ── SHA-256 : les valeurs de référence de la norme, puis des entrées de toutes tailles (blocs de 64 octets) contre node:crypto.
assert.equal(L.sha256(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
assert.equal(L.sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
for (const n of [1, 55, 56, 57, 63, 64, 65, 119, 120, 1000]) {
  const t = "é".repeat(n);
  assert.equal(L.sha256(t), createHash("sha256").update(t).digest("hex"), String(n));
}

// ── Les identifiants sont ceux de Rust et de Python.
for (const c of cas.ids_livres) assert.equal(L.idDeLivre(c.sha), c.id);
for (const c of cas.ids_annotations) assert.equal(L.idDAnnotation(c.sha, c.aid), c.id);

// ── Les mêmes cas de validité que Rust et Python.
for (const c of cas.donnees_valides) {
  const d = c.donnees;
  const id = c.genre === "livre"
    ? (typeof d.sha === "string" ? L.idDeLivre(d.sha) : "0".repeat(32))
    : (typeof d.livre === "string" && typeof d.aid === "string" ? L.idDAnnotation(d.livre, d.aid) : "0".repeat(32));
  assert.equal((c.genre === "livre" ? L.livreValide : L.annotationValide)(id, d), c.valide, c.pourquoi);
}
assert.equal(cas.limites.objet_octets_max, L.OBJET_OCTETS_MAX);

// ── Un livre lu ici : la fiche, sans chemin, reconnue par la validation.
let o = L.noterLaPosition({}, SHA, { nom: "Le livre.epub", ext: "epub", taille: 1234, position: "epubcfi(/6/4)", fraction: 0.123456 }, T0);
const fiche = o[L.idDeLivre(SHA)];
assert.deepEqual(fiche.donnees, { sha: SHA, nom: "Le livre.epub", position: "epubcfi(/6/4)", luMs: T0, fraction: 0.1235, ext: "epub", taille: 1234 });
assert.ok(L.objetLivreValide(fiche));
assert.equal(L.livres(o)[0].nom, "Le livre.epub");
// la position suivante garde le nom et l'extension déjà connus, et la date de modification avance toujours
o = L.noterLaPosition(o, SHA, { position: "epubcfi(/6/8)", fraction: 0.5 }, T0);
assert.equal(o[L.idDeLivre(SHA)].donnees.nom, "Le livre.epub");
assert.equal(o[L.idDeLivre(SHA)].donnees.ext, "epub");
assert.equal(o[L.idDeLivre(SHA)].modifie, T0 + 1, "horodatage strictement croissant");
assert.deepEqual(L.noterLaPosition({}, "pas-une-empreinte", { position: "" }, T0), {});

// ── Annotations : ajouter, modifier, supprimer (pierre tombale), ordre.
let a = L.ajouterAnnotation({}, SHA, { genre: "surlignage", cfi: "epubcfi(/6/4!/4)", couleur: "vert", extrait: "un texte" }, "x1", T0);
a = L.ajouterAnnotation(a, SHA, { genre: "signet", cfi: "epubcfi(/6/6)", couleur: "rose" }, "x2", T0 + 5);
assert.deepEqual(L.annotationsDuLivre(a, SHA).map((x) => [x.aid, x.genre, x.couleur]), [["x1", "surlignage", "vert"], ["x2", "signet", ""]], "un signet n'a pas de couleur");
assert.equal(L.annotationsDuLivre(a, "b".repeat(64)).length, 0);
a = L.modifierAnnotation(a, SHA, "x1", { couleur: "bleu", note: "ma note" }, T0 + 10);
assert.deepEqual([L.annotationsDuLivre(a, SHA)[0].couleur, L.annotationsDuLivre(a, SHA)[0].note], ["bleu", "ma note"]);
assert.equal(L.modifierAnnotation(a, SHA, "x1", { couleur: "fuchsia" }, T0 + 11)[L.idDAnnotation(SHA, "x1")].donnees.couleur, "bleu", "couleur inconnue ignorée");
a = L.supprimerAnnotation(a, SHA, "x1", T0 + 20);
const morte = a[L.idDAnnotation(SHA, "x1")];
assert.deepEqual([morte.supprime, morte.donnees.extrait, morte.donnees.note], [true, "", ""]);
assert.deepEqual(L.annotationsDuLivre(a, SHA).map((x) => x.aid), ["x2"]);
assert.ok(L.objetLivreValide(morte), "une pierre tombale est un objet valide");
assert.equal(Object.keys(L.ajouterAnnotation({}, SHA, { genre: "surlignage", cfi: "c", couleur: "fuchsia" }, "z", T0)).length, 0, "couleur inconnue refusée");
assert.equal(Object.keys(L.ajouterAnnotation({}, SHA, { genre: "surlignage", cfi: "", couleur: "jaune" }, "z", T0)).length, 0, "CFI vide refusé");
assert.equal(L.nouvelAid().length, 22);
assert.match(L.nouvelAid(), /^[A-Za-z0-9_-]{22}$/);

// ── Fusion : un objet d'un autre genre ou mal formé est ignoré ; le plus récent gagne.
const memo = { id: "0".repeat(32), genre: "memo", calendrier: "", donnees: { texte: "x" }, modifie: 1, supprime: false, auteur: "" };
const faux = { ...fiche, donnees: { ...fiche.donnees, ext: "exe" } };
const chemin = { ...fiche, donnees: { ...fiche.donnees, chemin: "C:/a.epub" } };
assert.deepEqual(Object.keys(L.fusionner({}, [memo, faux, chemin])), [], "ni memo, ni extension hors liste, ni chemin");
const neuf = { ...fiche, modifie: fiche.modifie + 1, donnees: { ...fiche.donnees, position: "epubcfi(/6/99)" } };
assert.equal(L.fusionner({ [fiche.id]: fiche }, [neuf])[fiche.id].donnees.position, "epubcfi(/6/99)");
assert.equal(L.fusionner({ [neuf.id]: neuf }, [fiche])[fiche.id].donnees.position, "epubcfi(/6/99)", "l'ancien ne remplace pas le récent");
const avant = { [fiche.id]: fiche };
L.fusionner(avant, [neuf]);
assert.equal(avant[fiche.id], fiche, "aucune mutation");

// ── Les pierres tombales trop vieilles partent, mais seulement celles déjà envoyées.
const vieille = { ...morte, modifie: T0 - 101 * 86_400_000 };
assert.deepEqual(Object.keys(L.purgerLesTombes({ [vieille.id]: vieille }, T0, T0)), []);
assert.deepEqual(Object.keys(L.purgerLesTombes({ [vieille.id]: vieille }, T0, 0)), [vieille.id], "sans échange réussi, rien n'est purgé");

// ── Un échange complet contre un faux serveur : le chemin est celui des livres.
{
  const appels = [];
  const reponses = [{ objets: [fiche], voulus: [] }];
  const fausseFetch = async (url, opts) => {
    appels.push([url, JSON.parse(opts.body)]);
    return { status: 200, ok: true, json: async () => reponses.shift() };
  };
  const r = await L.echanger({}, "j".repeat(20), fausseFetch);
  assert.equal(appels[0][0], "/v1/livres/echanger");
  assert.equal(r[fiche.id].donnees.sha, SHA);
}
console.log("test_livres.mjs : tout passe");

// Lire un livre sur le téléphone ne doit pas effacer le rangement posé par le PC.
{
  const sha = "a".repeat(64);
  const id = L.idDeLivre(sha);
  const ranges = { [id]: { id, genre: "livre", calendrier: "", donnees: { sha, nom: "x.epub", ext: "epub", position: "", fraction: 0.1, luMs: 5, dossier: ["Fiction", "SF"], rangeMs: 9 }, modifie: 10, supprime: false, auteur: "lecteur" } };
  const apres = L.noterLaPosition(ranges, sha, { position: "epubcfi(/6/4)", fraction: 0.5 }, 100);
  assert.deepEqual(apres[id].donnees.dossier, ["Fiction", "SF"]);
  assert.equal(apres[id].donnees.rangeMs, 9);
  assert.equal(apres[id].donnees.luMs, 100);
  assert.ok(apres[id].modifie >= 100);
  console.log("ok : lire un livre garde son rangement");
}

// Les dossiers de la page : regroupement par chemin de noms.
{
  const fiche = (c, nom, dossier, luMs) => ({ sha: c.repeat(64), nom, dossier, luMs, fraction: 0 });
  const liste = [
    fiche("a", "Dune", ["Fiction", "SF"], 30),
    fiche("b", "Ubik", ["fiction", "sf"], 20),
    fiche("c", "Emma", ["Fiction"], 10),
    fiche("d", "Sans rangement", undefined, 40),
    fiche("e", "A la racine", [], 5),
    fiche("f", "Cuisine 1", ["Cuisine"], 1),
  ];
  const racine = L.contenuDuDossier(liste, []);
  assert.deepEqual(racine.dossiers.map((d) => [d.nom, d.total]), [["Cuisine", 1], ["Fiction", 3]], "les sous-dossiers comptent tous niveaux, casse ignorée");
  assert.deepEqual(racine.livres.map((l) => l.nom), ["Sans rangement", "A la racine"], "sans dossier ou dossier vide : la racine, du plus récemment lu au plus ancien");
  const fiction = L.contenuDuDossier(liste, ["Fiction"]);
  assert.deepEqual(fiction.dossiers.map((d) => [d.nom, d.total]), [["SF", 2]]);
  assert.deepEqual(fiction.livres.map((l) => l.nom), ["Emma"]);
  assert.deepEqual(L.contenuDuDossier(liste, ["FICTION", "sf"]).livres.map((l) => l.nom), ["Dune", "Ubik"], "navigation insensible à la casse");
  assert.deepEqual(L.contenuDuDossier(liste, ["Inconnu"]), { dossiers: [], livres: [] });
  assert.deepEqual(L.cheminExistant(liste, ["Fiction", "SF", "Space opera"]), ["Fiction", "SF"], "un dossier disparu : on remonte");
  assert.deepEqual(L.cheminExistant(liste, ["Disparu", "SF"]), []);
  assert.equal(L.cheminDeDossierValide(["Fiction", "SF"]), true);
  assert.equal(L.cheminDeDossierValide("Fiction"), false);
  console.log("ok : dossiers de la page");
}
