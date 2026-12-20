// Tests de rss.js : `node pwa/test_rss.mjs` (aucune dépendance).
import assert from "node:assert/strict";
import * as R from "./rss.js";
import { idDe } from "./fichiers.js";

const T0 = 1_800_000_000_000;
const A1 = "0000000000000001", A2 = "0000000000000002", A3 = "0000000000000003";
const FLUX1 = "00000000000000aa", FLUX2 = "00000000000000bb";

function objet(ref, contenu, modifie = T0, plus = {}) {
  return { id: idDe(R.FAMILLE, false, ref), genre: "fichier", calendrier: "", donnees: { famille: R.FAMILLE, ref, contenu }, modifie, supprime: false, auteur: "", ...plus };
}
const unFlux = (id, titre, dossier, articles) => objet("f-" + id, JSON.stringify({ version: 1, id, titre, dossier, site: "https://a.example", articles }));
const art = (id, date, plus = {}) => ({ id, titre: "T" + id, date, auteur: "Au", lien: "https://a.example/x", image: "", texte: "Texte " + id, ...plus });
const stock = (...os) => Object.fromEntries(os.map((o) => [o.id, o]));

// ── objets : seuls ceux de la famille, de la bonne référence, au bon identifiant passent.
assert.ok(R.objetValide(objet("etat", "{}")));
assert.ok(R.objetValide(unFlux(FLUX1, "A", "", [])));
assert.equal(R.objetValide({ ...objet("etat", "{}"), id: "0".repeat(32) }), null, "identifiant qui ne correspond pas au chemin");
assert.equal(R.objetValide(objet("script.sh", "x")), null, "référence inconnue");
assert.equal(R.objetValide({ ...objet("etat", "{}"), donnees: { famille: "script", ref: "etat", contenu: "{}" } }), null, "autre famille");
assert.equal(R.objetValide({ ...objet("etat", "{}"), donnees: { famille: R.FAMILLE, ref: "etat", dossier: true } }), null);
assert.equal(R.objetValide(objet("etat", "x".repeat(300_000))), null, "trop gros");
const fus = R.fusionner({}, [objet("etat", "{}"), objet("zzz", "{}"), null, "x"]);
assert.equal(Object.keys(fus).length, 1);

// ── flux : lecture, liens non http(s) écartés, objets illisibles sautés.
const objets = stock(
  unFlux(FLUX1, "Beta", "Tech", [art(A1, 100), art(A2, 300, { lien: "javascript:alert(1)", image: "file:///c:/x.png" })]),
  unFlux(FLUX2, "Alpha", "", [art(A3, 200)]),
  objet("f-00000000000000cc", "pas du json"),
);
const liste = R.flux(objets);
assert.deepEqual(liste.map((f) => f.titre), ["Alpha", "Beta"]);
const a2 = liste[1].articles.find((a) => a.id === A2);
assert.equal(a2.lien, "");
assert.equal(a2.image, "");
assert.equal(R.flux(stock({ ...unFlux(FLUX1, "X", "", []), supprime: true })).length, 0, "un abonnement supprimé disparaît");

// ── dossiers : « sans dossier » en dernier.
assert.deepEqual(R.dossiers(liste).map((d) => d.nom), ["Tech", ""]);

// ── état : lu et favori viennent de l'objet d'état.
const avecEtat = { ...objets, ...stock(objet("etat", JSON.stringify({ favoris: [A3], lus: [A1, "zz"], version: 1 }))) };
const st = R.etat(avecEtat);
assert.deepEqual([...st.lus], [A1], "un identifiant invalide est ignoré");
assert.deepEqual([...st.favoris], [A3]);
assert.deepEqual(R.articles(liste, st).map((a) => a.id), [A2, A3, A1], "du plus récent au plus ancien");
assert.deepEqual(R.articles(liste, st, { non_lus: true }).map((a) => a.id), [A2, A3]);
assert.deepEqual(R.articles(liste, st, { favoris: true }).map((a) => a.id), [A3]);
assert.deepEqual(R.articles(liste, st, { flux: FLUX1 }).map((a) => a.id), [A2, A1]);
assert.deepEqual(R.articles(liste, st, { dossier: "Tech" }).map((a) => a.id), [A2, A1]);
assert.equal(R.nombreDeNonLus(liste, st), 2);
assert.equal(R.etat({}).lus.size, 0, "sans objet d'état : tout est non lu");

// ── écriture : un NOUVEL état, plus récent, au même format que Rust (clés triées).
const apres = R.marquer(avecEtat, [A2], "lu", true, T0 + 10);
assert.notEqual(apres, avecEtat);
assert.deepEqual([...R.etat(apres).lus].sort(), [A1, A2]);
assert.equal(R.etat(avecEtat).lus.has(A2), false, "l'ancien stock n'est pas muté");
const o = apres[R.idDeLEtat()];
assert.equal(o.donnees.contenu, `{"favoris":["${A3}"],"lus":["${A1}","${A2}"],"version":1}`);
assert.ok(o.modifie > avecEtat[R.idDeLEtat()].modifie, "toujours plus récent");
assert.equal(R.marquer(apres, [A2], "lu", true, T0 + 20), apres, "rien à changer : même objet");
assert.deepEqual([...R.etat(R.marquer(apres, [A2], "lu", false, T0 + 30)).lus], [A1], "décocher");
assert.deepEqual([...R.etat(R.marquer({}, [A1], "favori", true, T0)).favoris], [A1], "sans état préalable");
assert.equal(R.marquer(objets, ["pas-un-id"], "lu", true, T0), objets, "identifiant invalide refusé");
assert.equal(R.marquer(objets, [A1], "autre", true, T0), objets);
const t0 = R.marquer({}, [A1], "lu", true, 5);
assert.equal(R.marquer(t0, [A2], "lu", true, 1)[R.idDeLEtat()].modifie, 6, "même si l'horloge recule");

// ── tombes : seulement celles plus vieilles que le dernier échange réussi.
const tombe = { ...objet("etat", "{}", T0 - 200 * 86_400_000), supprime: true };
assert.equal(Object.keys(R.purgerLesTombes(stock(tombe), T0, T0 - 1)).length, 0);
assert.equal(Object.keys(R.purgerLesTombes(stock(tombe), T0, 0)).length, 1, "jamais synchronisé : on garde");

// ── échange : la première requête ne demande que la famille.
let corps = null;
const faux = async (chemin, init) => {
  corps ??= JSON.parse(init.body);
  return { ok: true, status: 200, json: async () => ({ objets: [objet("etat", "{}")], voulus: [] }) };
};
const recu = await R.echanger({}, "jeton", faux);
assert.deepEqual(corps.familles, ["rssflux"]);
assert.equal(Object.keys(recu).length, 1);

console.log("test_rss.mjs : tout passe");
