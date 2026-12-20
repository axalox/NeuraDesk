// Fumée de rss_ui.js sans navigateur : un faux DOM minimal, un stockage factice, et on parcourt les écrans.
// `node pwa/test_rss_ui.mjs` (aucune dépendance).
import assert from "node:assert/strict";

class Noeud {
  constructor(tag) { this.tag = tag; this.enfants = []; this.attrs = {}; this.dataset = {}; this.style = { setProperty() {} }; this.className = ""; this.ecouteurs = {}; }
  addEventListener(n, f) { this.ecouteurs[n] = f; }
  setAttribute(k, v) { this.attrs[k] = v; }
  append(...e) { this.enfants.push(...e.map((x) => (typeof x === "string" ? { texte: x } : x))); }
  get texte() { return this.enfants.map((e) => e.texte ?? e.texte_complet ?? "").join(""); }
}
Object.defineProperty(Noeud.prototype, "texte_complet", { get() { return this.enfants.map((e) => (e instanceof Noeud ? e.texte_complet : e.texte)).join(" "); } });
globalThis.document = { createElement: (t) => new Noeud(t) };
const memoire = {};
globalThis.localStorage = { getItem: (k) => memoire[k] ?? null, setItem: (k, v) => { memoire[k] = v; } };
Object.defineProperty(globalThis, "navigator", { value: { onLine: false }, configurable: true });

const { idDe } = await import("./fichiers.js");
const R = await import("./rss.js");
const UI = await import("./rss_ui.js");

memoire.ndnt1 = JSON.stringify({ jeton: "j".repeat(24) });
const F = "00000000000000aa", A = "0000000000000001";
const obj = (ref, contenu) => ({ id: idDe("rssflux", false, ref), genre: "fichier", calendrier: "", donnees: { famille: "rssflux", ref, contenu }, modifie: 1, supprime: false, auteur: "" });
const flux = obj("f-" + F, JSON.stringify({ version: 1, id: F, titre: "Mon <b>flux</b>", dossier: "Tech", site: "", articles: [{ id: A, titre: "Un <script>article</script>", date: 1700000000, auteur: "Au", lien: "https://a.example/x", image: "", texte: "Texte <i>brut</i>" }] }));
memoire.ndrs1 = JSON.stringify({ objets: { [flux.id]: flux }, jeton: "j".repeat(24), derniere: 0 });
UI.actualiserLeCompte();
let redessins = 0;
UI.lier({ redessiner: () => { redessins += 1; } });

const accueil = UI.ecranFlux();
const t = accueil.texte_complet;
assert.match(t, /Mon <b>flux<\/b>/, "le titre reste du TEXTE (jamais interprété)");
assert.match(t, /Tech/);
assert.ok(!t.includes("Aucun article"));

// Cliquer sur le flux ouvre sa liste.
const trouver = (n, f, acc = []) => { if (f(n)) acc.push(n); for (const e of n.enfants ?? []) if (e instanceof Noeud) trouver(e, f, acc); return acc; };
trouver(accueil, (n) => n.tag === "button" && n.className === "dossier")[0].ecouteurs.click();
assert.equal(redessins, 1);
const liste = UI.ecranFlux();
assert.match(liste.texte_complet, /Un <script>article<\/script>/);

// Ouvrir l'article le marque lu et affiche le lien.
trouver(liste, (n) => n.className.startsWith("article"))[0].ecouteurs.click();
const lecture = UI.ecranFlux();
assert.match(lecture.texte_complet, /Texte <i>brut<\/i>/);
const lien = trouver(lecture, (n) => n.tag === "a")[0];
assert.equal(lien.attrs.href, "https://a.example/x");
assert.match(lien.attrs.rel, /noopener/);
const enregistre = JSON.parse(memoire.ndrs1);
assert.deepEqual([...R.etat(enregistre.objets).lus], [A], "« lu » est gardé sur l'appareil");
console.log("test_rss_ui.mjs : tout passe");
