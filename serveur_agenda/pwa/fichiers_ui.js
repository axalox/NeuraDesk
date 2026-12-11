// L'interface des COMMANDES et des SCRIPTS (téléphone). État À PART (clé de stockage, synchro), jeton emprunté aux notes :
// c'est le même compte personnel. Tout texte entre par `textContent` (dom.js). ⛔ Rien ne s'exécute d'ici : un script modifié
// arrive sur le PC en salle d'attente et n'est lancé qu'après validation là-bas.
import { bouton, h } from "./dom.js";
import * as F from "./fichiers.js";
import * as Notes from "./notes_ui.js";

const CLE = "ndfx1";
const ERREURS = {
  jeton: "Invitation refusée par le serveur.",
  reseau: "Serveur injoignable (Tailscale connecté ?).",
  quota: "Le serveur est plein pour vos fichiers.",
  reponse: "Réponse inattendue du serveur.",
};
const REFUS = {
  plein: "Trop d'éléments : la limite est atteinte.",
  trop_gros: "Le contenu est trop volumineux (256 Ko au plus).",
  inconnu: "Cet élément n'existe plus.",
  pas_vide: "Ce dossier n'est pas vide : supprimez d'abord son contenu.",
};

let liens = { redessiner() {} };
let generation = 0;
let aResynchroniser = false;

/** `jeton` : le compte pour lequel `objets` a été récupéré (un autre compte repart de zéro). */
let fx = charger();

function charger() {
  let lu = {};
  try {
    const v = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    lu = v !== null && typeof v === "object" ? v : {};
  } catch {
    lu = {};
  }
  return {
    objets: F.fusionner({}, Object.values(lu.objets ?? {})),
    jeton: typeof lu.jeton === "string" ? lu.jeton : "",
    derniere: Number.isSafeInteger(lu.derniere) ? lu.derniere : 0,
    vue: lu.vue === "scripts" ? "scripts" : "commandes",
    edition: null, erreur: "", statut: "", enCours: false,
  };
}

function sauver() {
  const { objets, jeton, derniere, vue } = fx;
  try {
    localStorage.setItem(CLE, JSON.stringify({ objets, jeton, derniere, vue }));
  } catch {
    fx = { ...fx, erreur: "Stockage du téléphone plein : les modifications ne sont plus gardées sur cet appareil." };
  }
}

function maj(partiel, persister = false, redessiner = true) {
  fx = { ...fx, ...partiel };
  if (persister) sauver();
  if (redessiner) liens.redessiner();
}

/** Un changement de compte de notes : on repart de zéro plutôt que d'envoyer des fichiers à la mauvaise personne. */
function alignerLeCompte() {
  const jeton = Notes.jetonDesNotes();
  if (fx.jeton === jeton) return;
  generation += 1;
  fx = { ...fx, jeton, objets: {}, derniere: 0, edition: null, erreur: "", statut: "", enCours: false };
  sauver();
}

function appliquer(resultat, apres = {}) {
  if (resultat.erreur) return maj({ erreur: resultat.message ?? REFUS[resultat.erreur] ?? "Action refusée." });
  maj({ objets: resultat.objets, erreur: "", edition: null, ...apres }, true);
  void synchroniserFichiers();
  return undefined;
}

export function lier(nouveaux) {
  liens = nouveaux;
}

export const statutFichiers = () => (fx.enCours ? "Synchronisation…" : fx.statut);
export const vueDesFichiers = () => fx.vue;

const heure = () => new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

export async function synchroniserFichiers() {
  alignerLeCompte();
  if (!fx.jeton) return;
  if (fx.enCours) {
    aResynchroniser = true;
    return;
  }
  if (!navigator.onLine) return;
  const monCompte = generation;
  fx = { ...fx, enCours: true };
  let recu;
  try {
    recu = { objets: await F.echanger(fx.objets, fx.jeton) };
  } catch (e) {
    recu = { erreur: ERREURS[e?.message] ?? ERREURS.reponse, objets: e?.fusion };
  }
  if (monCompte !== generation) return;
  const surPlace = fx.edition === null; // un formulaire ouvert n'est pas redessiné sous les doigts
  if (recu.erreur) {
    const recues = recu.objets ? { objets: F.fusionner(fx.objets, Object.values(recu.objets)) } : {};
    maj({ ...recues, enCours: false, erreur: recu.erreur }, recu.objets !== undefined, surPlace);
  } else {
    const maintenant = Date.now();
    const objets = F.purgerLesTombes(F.fusionner(fx.objets, Object.values(recu.objets)), maintenant, fx.derniere);
    maj({ objets, derniere: maintenant, enCours: false, erreur: "", statut: "À jour à " + heure() }, true, surPlace);
  }
  if (aResynchroniser) {
    aResynchroniser = false;
    void synchroniserFichiers();
  }
}

// ───────────────────────────── commandes ─────────────────────────────

const enregistrerListe = (liste) => appliquer(F.enregistrerCommandes(fx.objets, liste, Date.now()));

function formulaireCommande(liste, i) {
  const existante = i >= 0 ? liste.commandes[i] : { nom: "", texte: "", executer: true, dossier: fx.edition.dossier ?? "" };
  const nom = h("input", { type: "text", maxlength: String(F.NOM_COMMANDE_MAX), value: existante.nom, placeholder: "Nom (facultatif)" });
  const texte = h("textarea", { rows: "6", maxlength: String(F.TEXTE_COMMANDE_MAX), spellcheck: "false", autocapitalize: "off", autocomplete: "off" });
  texte.value = existante.texte;
  const executer = h("input", { type: "checkbox", checked: existante.executer });
  executer.checked = existante.executer;
  const dossier = h("select", {});
  for (const d of ["", ...liste.dossiers]) {
    const o = h("option", { value: d }, d === "" ? "(hors dossier)" : d);
    o.selected = d === existante.dossier;
    dossier.append(o);
  }
  const valider = (ev) => {
    ev.preventDefault();
    const commande = { nom: nom.value, texte: texte.value, executer: executer.checked, dossier: dossier.value };
    if (commande.texte.trim() === "") return maj({ erreur: "Le texte de la commande est vide." });
    return enregistrerListe(F.avecCommande(liste, i, commande));
  };
  return h("form", { class: "carte", onsubmit: valider },
    h("h2", {}, i >= 0 ? "Modifier la commande" : "Nouvelle commande"),
    h("label", {}, "Nom", nom), h("label", {}, "Commande", texte),
    h("label", { class: "ligne" }, executer, " Exécuter aussi (Entrée)"),
    h("label", {}, "Dossier", dossier),
    fx.erreur && h("p", { class: "erreur", role: "alert" }, fx.erreur),
    h("div", { class: "actions" },
      h("button", { type: "submit", class: "principal" }, "Enregistrer"),
      bouton("Annuler", () => maj({ edition: null, erreur: "" })),
      i >= 0 && bouton("Supprimer", () => confirm("Supprimer cette commande ?") && enregistrerListe(F.sansCommande(liste, i)), "danger")));
}

function ecranCommandes() {
  const { liste, ancien, presente } = F.lireCommandes(fx.objets);
  if (fx.edition?.type === "commande") return formulaireCommande(liste, fx.edition.i);
  if (ancien) {
    return h("p", { class: "erreur", role: "alert" }, "La liste est dans l'ancien format : ouvrez NeuraDesk (version à jour) sur le PC pour la convertir, puis synchronisez.");
  }
  const ligne = (c, i) => h("button", { type: "button", class: "note-carte", onclick: () => maj({ edition: { type: "commande", i }, erreur: "" }) },
    h("strong", {}, c.nom || c.texte.split("\n")[0]), c.nom && h("span", { class: "apercu" }, c.texte), !c.executer && h("span", { class: "date" }, "sans Entrée"));
  const indexees = liste.commandes.map((c, i) => [c, i]);
  const blocs = [];
  const horsDossier = indexees.filter(([c]) => c.dossier === "");
  if (horsDossier.length) blocs.push(h("div", { class: "cartes" }, horsDossier.map(([c, i]) => ligne(c, i))));
  for (const d of liste.dossiers) {
    blocs.push(h("section", {},
      h("h3", {}, "📁 " + d),
      h("div", { class: "cartes" }, indexees.filter(([c]) => c.dossier === d).map(([c, i]) => ligne(c, i))),
      h("div", { class: "actions" },
        bouton("+ Commande ici", () => maj({ edition: { type: "commande", i: -1, dossier: d }, erreur: "" })),
        bouton("Supprimer le dossier", () => confirm(`Supprimer le dossier « ${d} » ? Ses commandes restent, hors dossier.`) && enregistrerListe(F.sansDossier(liste, d)), "danger"))));
  }
  const nouveauDossier = () => {
    const nom = (prompt("Nom du dossier") ?? "").trim();
    if (nom === "") return;
    if (liste.dossiers.includes(nom)) return maj({ erreur: "Ce dossier existe déjà." });
    enregistrerListe(F.avecDossier(liste, nom));
  };
  return [
    fx.erreur && h("p", { class: "erreur", role: "alert" }, fx.erreur),
    !presente && h("p", { class: "discret" }, "Aucune commande reçue : synchronisez d'abord NeuraDesk (Terminal → ⟳) ou créez-en une ici."),
    blocs,
    h("div", { class: "actions" }, bouton("+ Commande", () => maj({ edition: { type: "commande", i: -1 }, erreur: "" }), "principal"), bouton("+ Dossier", nouveauDossier)),
  ];
}

// ───────────────────────────── scripts ─────────────────────────────

function formulaireScript() {
  const e = fx.edition;
  const nouveau = e.ref === null;
  const courant = nouveau ? "" : (F.lireScripts(fx.objets).scripts.find((s) => s.ref === e.ref)?.contenu ?? "");
  const ref = h("input", { type: "text", value: e.dossier ? e.dossier + "/" : "", placeholder: "nom.sh ou dossier/nom.ps1", autocapitalize: "off", autocomplete: "off", spellcheck: "false", readonly: !nouveau });
  if (!nouveau) ref.value = e.ref;
  const texte = h("textarea", { rows: "14", spellcheck: "false", autocapitalize: "off", autocomplete: "off", class: "code" });
  texte.value = courant;
  const valider = (ev) => {
    ev.preventDefault();
    appliquer(F.enregistrerScript(fx.objets, ref.value.trim(), texte.value, Date.now()));
  };
  return h("form", { class: "carte", onsubmit: valider },
    h("h2", {}, nouveau ? "Nouveau script" : "Modifier le script"),
    h("p", { class: "discret" }, "Une modification arrive sur le PC en attente : elle ne s'exécute qu'après votre validation là-bas. Rien ne se lance depuis le téléphone."),
    h("label", {}, "Nom", ref), h("label", {}, "Contenu", texte),
    fx.erreur && h("p", { class: "erreur", role: "alert" }, fx.erreur),
    h("div", { class: "actions" },
      h("button", { type: "submit", class: "principal" }, "Enregistrer"),
      bouton("Annuler", () => maj({ edition: null, erreur: "" })),
      !nouveau && bouton("Supprimer", () => confirm("Supprimer ce script ?") && appliquer(F.supprimerScript(fx.objets, e.ref, Date.now())), "danger")));
}

function ecranScripts() {
  if (fx.edition?.type === "script") return formulaireScript();
  const { scripts, dossiers } = F.lireScripts(fx.objets);
  const ligne = (s) => h("button", { type: "button", class: "note-carte", onclick: () => maj({ edition: { type: "script", ref: s.ref }, erreur: "" }) },
    h("strong", {}, s.ref), h("span", { class: "apercu" }, s.contenu.split("\n").find((l) => l.trim() !== "") ?? ""));
  const nouveauDossier = () => {
    const chemin = (prompt("Nom du dossier (a ou a/b)") ?? "").trim();
    if (chemin !== "") appliquer(F.creerDossierDeScripts(fx.objets, chemin, Date.now()), { edition: null });
  };
  return [
    fx.erreur && h("p", { class: "erreur", role: "alert" }, fx.erreur),
    scripts.length === 0 && dossiers.length === 0 && h("p", { class: "discret" }, "Aucun script reçu : synchronisez NeuraDesk (Automatisations) ou créez-en un ici."),
    h("div", { class: "cartes" }, scripts.map(ligne)),
    dossiers.length > 0 && h("section", {}, h("h3", {}, "Dossiers"),
      dossiers.map((d) => h("div", { class: "ligne" }, "📁 " + d + " ",
        bouton("+ Script", () => maj({ edition: { type: "script", ref: null, dossier: d }, erreur: "" })),
        bouton("Supprimer", () => confirm(`Supprimer le dossier « ${d} » (vide) ?`) && appliquer(F.supprimerDossierDeScripts(fx.objets, d, Date.now())), "danger")))),
    h("div", { class: "actions" }, bouton("+ Script", () => maj({ edition: { type: "script", ref: null }, erreur: "" }), "principal"), bouton("+ Dossier", nouveauDossier)),
  ];
}

/** L'écran de l'onglet : un sélecteur Commandes / Scripts, puis la vue choisie. */
export function ecranFichiers() {
  alignerLeCompte();
  if (!fx.jeton) return h("section", { class: "carte" }, h("p", {}, "Reliez d'abord ce téléphone à vos notes privées (onglet Notes) : les commandes et les scripts utilisent le même compte."));
  const choix = (id, texte) => bouton(texte, () => maj({ vue: id, edition: null, erreur: "" }, true), fx.vue === id ? "actif" : "");
  return [
    fx.edition === null && h("div", { class: "actions" }, choix("commandes", "Commandes"), choix("scripts", "Scripts")),
    fx.vue === "commandes" ? ecranCommandes() : ecranScripts(),
  ];
}
