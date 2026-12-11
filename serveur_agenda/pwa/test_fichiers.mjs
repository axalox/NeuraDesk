// Tests de fichiers.js : `node pwa/test_fichiers.mjs` (aucune dépendance).
// Les valeurs de référence viennent de `cas_de_commandes.json`, partagé avec le test Rust de commandes.rs / fichiers_sync.rs :
// un écart d'octet ferait renvoyer chaque modification d'un côté comme une modification de l'autre, indéfiniment.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as F from "./fichiers.js";

const cas = JSON.parse(readFileSync(new URL("../cas_de_commandes.json", import.meta.url), "utf8"));

// ── Les identifiants se déduisent du chemin, comme `id_de` de Rust.
for (const c of cas.ids) assert.equal(F.idDe(c.famille, c.dossier, c.ref), c.id, c.ref);
assert.equal(F.idDe("script", false, "A/B.sh"), F.idDe("script", false, "a/b.SH"), "la casse est ignorée");
assert.notEqual(F.idDe("script", true, "x"), F.idDe("script", false, "x"));
assert.equal(F.idDesCommandes(), cas.ids[0].id);

// ── Le texte des commandes est celui de Rust, octet pour octet.
assert.equal(F.texteDesCommandes(cas.liste), cas.canonique);
assert.equal(F.texteDesCommandes(JSON.parse(cas.canonique)), cas.canonique, "idempotent");

// ── Normalisation (`Liste::normaliser`).
{
  const n = F.normaliserCommandes({ commandes: [{ nom: "  a ", texte: "ls", dossier: "Z" }, { nom: "vide", texte: "   " }], dossiers: ["B", "B", "", "A"] });
  assert.deepEqual(n.dossiers, ["B", "A", "Z"], "dossiers dédupliqués, ceux des commandes à la suite");
  assert.deepEqual(n.commandes, [{ nom: "a", texte: "ls", executer: true, dossier: "Z" }], "une commande sans texte est écartée");
  assert.equal(F.normaliserCommandes({ commandes: [] }).dossiers.length, 0);
  const trop = F.normaliserCommandes({ commandes: Array.from({ length: F.DOSSIERS_MAX + 5 }, (_, i) => ({ texte: "x", dossier: "d" + i })) });
  assert.equal(trop.dossiers.length, F.DOSSIERS_MAX);
  assert.ok(trop.commandes.slice(F.DOSSIERS_MAX).every((c) => c.dossier === ""), "au-delà de la borne, la commande retombe hors dossier");
}

// ── Enregistrer puis relire les commandes ; même liste = rien ne change.
{
  let objets = {};
  const r = F.enregistrerCommandes(objets, cas.liste, 1000);
  assert.ok(r.objets);
  objets = r.objets;
  const o = objets[F.idDesCommandes()];
  assert.deepEqual(o.donnees, { famille: "commandes", ref: "commandes", contenu: cas.canonique });
  assert.equal(o.modifie, 1000);
  assert.deepEqual(F.lireCommandes(objets), { liste: F.normaliserCommandes(cas.liste), ancien: false, presente: true });
  assert.equal(F.enregistrerCommandes(objets, cas.liste, 2000).objets, objets, "même liste : même objet");
  const modifiee = F.enregistrerCommandes(objets, F.avecCommande(F.lireCommandes(objets).liste, -1, { nom: "n", texte: "t", executer: true, dossier: "" }), 500);
  assert.equal(modifiee.objets[F.idDesCommandes()].modifie, 1001, "jamais en deçà de la version remplacée");
  assert.equal(F.lireCommandes(modifiee.objets).liste.commandes.length, 4);
}

// ── L'ancien format (TOML des versions du 2026-12-11) est reconnu, jamais écrasé en silence.
{
  const toml = 'dossiers = []\ncommandes = [{ nom = "ls", texte = "ls", executer = true }]\n';
  const objet = { id: F.idDesCommandes(), genre: "fichier", calendrier: "", donnees: { famille: "commandes", ref: "commandes", contenu: toml }, modifie: 5, supprime: false, auteur: "" };
  const objets = F.fusionner({}, [objet]);
  assert.equal(Object.keys(objets).length, 1);
  const lu = F.lireCommandes(objets);
  assert.equal(lu.ancien, true);
  assert.equal(lu.liste.commandes.length, 0);
}

// ── Dossiers : en supprimer un range ses commandes hors dossier.
{
  const liste = F.normaliserCommandes(cas.liste);
  const sans = F.sansDossier(liste, "Réseau");
  assert.deepEqual(sans.dossiers, ["Vide"]);
  assert.ok(sans.commandes.every((c) => c.dossier === ""));
  assert.equal(F.sansCommande(liste, 0).commandes.length, 2);
  assert.deepEqual(F.avecDossier(liste, "N").dossiers, ["Réseau", "Vide", "N"]);
}

// ── Les objets du serveur qui mentent sont ignorés.
{
  const vrai = { id: F.idDe("script", false, "ok.sh"), genre: "fichier", calendrier: "", donnees: { famille: "script", ref: "ok.sh", contenu: "x" }, modifie: 5, supprime: false, auteur: "" };
  assert.ok(F.objetFichierValide(vrai));
  const mauvais = [
    { ...vrai, donnees: { ...vrai.donnees, ref: "autre.sh" } },
    { ...vrai, genre: "note" },
    { ...vrai, donnees: { famille: "inconnue", ref: "ok.sh", contenu: "x" } },
    { ...vrai, donnees: { famille: "script", ref: "ok.sh" } },
    { ...vrai, donnees: { famille: "script", ref: "ok.sh", contenu: "x", dossier: true } },
    { ...vrai, modifie: -1 },
    { ...vrai, id: "zz" },
    { ...vrai, donnees: { ...vrai.donnees, contenu: "a".repeat(F.SCRIPT_OCTETS_MAX + 1) } },
  ];
  for (const m of mauvais) assert.equal(F.objetFichierValide(m), null, JSON.stringify(m).slice(0, 80));
}

// ── Les noms de scripts : les mêmes refus que `scripts::nom_valide`.
for (const r of ["../x.sh", "a/../b.sh", "C:/x.sh", "..\\x.sh", "/etc/x.sh", "a&b.sh", "con.sh", "x.exe", "", "x", ".sh", "a b.sh ", "a/b/c/d/e/f.sh", "n$.sh"]) {
  assert.notEqual(F.erreurDeScript(r), null, r);
}
for (const r of ["ping.sh", "Reseau/ping.ps1", "a/b/c/d.py", "é.bat", "x y.cmd"]) assert.equal(F.erreurDeScript(r), null, r);
for (const r of ["..", "a/..", "C:", "a b/", "a/b/c/d/e", "", "con", ".x", "x."]) assert.notEqual(F.erreurDeDossier(r), null, r);
for (const r of ["Reseau", "a/b/c/d"]) assert.equal(F.erreurDeDossier(r), null, r);

// ── Scripts : créer, modifier, supprimer, dossiers.
{
  let objets = {};
  const faux = F.enregistrerScript(objets, "mauvais.exe", "x", 10);
  assert.equal(faux.erreur, "nom");
  assert.ok(faux.message);
  assert.equal(F.enregistrerScript(objets, "gros.sh", "a".repeat(F.SCRIPT_OCTETS_MAX + 1), 10).erreur, "trop_gros");
  objets = F.enregistrerScript(objets, "Reseau/ping.sh", "\uFEFFping\r\n-c 1\r", 100).objets;
  const o = objets[F.idDe("script", false, "Reseau/ping.sh")];
  assert.equal(o.donnees.contenu, "ping\n-c 1\n", "LF, sans BOM");
  assert.equal(o.auteur, "");
  assert.equal(F.enregistrerScript(objets, "Reseau/ping.sh", "ping\n-c 1\n", 200).objets, objets, "même texte : rien");
  objets = F.enregistrerScript(objets, "Reseau/ping.sh", "autre", 50).objets;
  assert.equal(objets[F.idDe("script", false, "Reseau/ping.sh")].modifie, 101);
  objets = F.creerDossierDeScripts(objets, "Reseau", 300).objets;
  objets = F.creerDossierDeScripts(objets, "Vide", 300).objets;
  assert.deepEqual(F.lireScripts(objets), { scripts: [{ ref: "Reseau/ping.sh", contenu: "autre" }], dossiers: ["Reseau", "Vide"] });
  assert.equal(F.supprimerDossierDeScripts(objets, "Reseau", 400).erreur, "pas_vide");
  const sans = F.supprimerDossierDeScripts(objets, "Vide", 400).objets;
  assert.deepEqual(F.lireScripts(sans).dossiers, ["Reseau"]);
  const tombe = F.supprimerScript(sans, "Reseau/ping.sh", 500).objets[F.idDe("script", false, "Reseau/ping.sh")];
  assert.equal(tombe.supprime, true);
  assert.deepEqual(tombe.donnees, { famille: "script", ref: "Reseau/ping.sh", contenu: "" }, "la pierre tombale ne garde pas le texte");
  assert.equal(F.supprimerScript(F.supprimerScript(sans, "Reseau/ping.sh", 500).objets, "Reseau/ping.sh", 600).erreur, "inconnu");
  // Un script supprimé puis recréé revit, plus récent que sa tombe.
  const revit = F.enregistrerScript(F.supprimerScript(sans, "Reseau/ping.sh", 500).objets, "Reseau/ping.sh", "neuf", 10).objets;
  assert.equal(revit[F.idDe("script", false, "Reseau/ping.sh")].supprime, false);
  assert.equal(revit[F.idDe("script", false, "Reseau/ping.sh")].modifie, 501);
}

// ── La fusion : le plus récent gagne ; les tombes anciennes sont purgées seulement après un échange réussi.
{
  const base = { id: F.idDe("script", false, "a.sh"), genre: "fichier", calendrier: "", donnees: { famille: "script", ref: "a.sh", contenu: "1" }, modifie: 10, supprime: false, auteur: "" };
  const plus = { ...base, donnees: { ...base.donnees, contenu: "2" }, modifie: 20 };
  assert.equal(F.fusionner(F.fusionner({}, [plus]), [base])[base.id].donnees.contenu, "2");
  const tombe = { ...base, supprime: true, modifie: 1000 };
  const jour = 86_400_000;
  const objets = { [tombe.id]: tombe };
  assert.equal(F.purgerLesTombes(objets, 1000 + 101 * jour, 0), objets, "sans échange réussi, rien n'est purgé");
  assert.deepEqual(F.purgerLesTombes(objets, 1000 + 101 * jour, 1000 + 100 * jour), {});
  assert.equal(F.purgerLesTombes(objets, 1000 + 101 * jour, 500), objets, "une tombe plus récente que le dernier échange reste");
  assert.equal(F.nonEnvoyes({ a: tombe }, 999), 1);
}

// ── Un échange complet avec un faux serveur : la requête porte l'empreinte, la réponse est fusionnée.
{
  const vu = [];
  const serveur = async (url, options) => {
    vu.push({ url, corps: JSON.parse(options.body), jeton: options.headers.Authorization });
    const objet = { id: F.idDe("script", false, "recu.sh"), genre: "fichier", calendrier: "", donnees: { famille: "script", ref: "recu.sh", contenu: "du serveur" }, modifie: 7, supprime: false, auteur: "" };
    return { ok: true, status: 200, json: async () => ({ objets: vu.length === 1 ? [objet] : [], voulus: [] }) };
  };
  const local = F.enregistrerScript({}, "local.sh", "x", 5).objets;
  const fusion = await F.echanger(local, "a".repeat(24), serveur);
  assert.equal(vu[0].url, "/v1/fichiers/echanger");
  assert.equal(vu[0].jeton, "Bearer " + "a".repeat(24));
  assert.equal(Object.keys(vu[0].corps.resume).length, 1);
  assert.equal(Object.keys(fusion).length, 2);
  assert.equal(fusion[F.idDe("script", false, "recu.sh")].donnees.contenu, "du serveur");
}

console.log("test_fichiers.mjs : ok");
