// L'interface de l'agenda partagé (téléphone). Tout le texte entre par `textContent` : jamais de
// `innerHTML` (un titre d'événement est une donnée d'un autre membre, pas du code).
import * as A from "./agenda.js";
import { bouton, h } from "./dom.js";
import * as N from "./notes.js";
import * as Notes from "./notes_ui.js";
import * as Fichiers from "./fichiers_ui.js";
import * as Livres from "./livres_ui.js";
import * as Flux from "./rss_ui.js";

const CLE = "ndag1";
const SYNCHRO_MS = 60_000;
const MOIS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const JOURS = ["lun", "mar", "mer", "jeu", "ven", "sam", "dim"];
const MOIS_COURTS = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const VUES = [["mois", "Mois"], ["semaine", "Semaine"], ["jour", "Jour"]];
const RAPPELS = [[null, "Aucun"], [0, "À l'heure"], [10, "10 min avant"], [30, "30 min avant"], [60, "1 h avant"], [1440, "1 jour avant"]];
const REPETITIONS = [["", "Jamais"], ["jour", "Chaque jour"], ["semaine", "Chaque semaine"], ["mois", "Chaque mois"], ["an", "Chaque année"]];
const ERREURS = { jeton: "Invitation refusée par le serveur.", reseau: "Serveur injoignable (Tailscale connecté ?).", reponse: "Réponse inattendue du serveur." };

const racine = document.getElementById("racine");
const aujourdhui = () => Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000);

/** L'état change par REMPLACEMENT (`maj`), jamais par mutation ; chaque changement redessine. */
let etat = charger();
let minuteurSynchro = null;
/** Ce que l'utilisateur a tapé (clé `data-k` → valeur) : un redessin (synchro, erreur) ne l'efface pas. */
let saisies = {};
let aResynchroniser = false;
const NAVIGATION = ["formulaire", "detail", "onglet", "invitation"];

function charger() {
  let enregistre = {};
  try {
    const lu = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    enregistre = lu !== null && typeof lu === "object" ? lu : {};
  } catch {
    enregistre = {};
  }
  const jour = aujourdhui();
  return {
    objets: A.fusionner({}, Object.values(enregistre.objets ?? {})),
    jeton: typeof enregistre.jeton === "string" ? enregistre.jeton : "",
    nom: typeof enregistre.nom === "string" ? enregistre.nom : "",
    masques: new Set(Array.isArray(enregistre.masques) ? enregistre.masques : []),
    vue: VUES.some(([id]) => id === enregistre.vue) ? enregistre.vue : "mois",
    onglet: "agenda", jour, mois: A.texteDe(jour).slice(0, 7), formulaire: null, detail: null,
    statut: "", erreur: "", enCours: false,
    invitation: "", // le jeton d'un lien d'invitation, en attente du prénom (jamais enregistré)
  };
}

function sauver() {
  const { objets, jeton, nom, masques, vue } = etat;
  try {
    localStorage.setItem(CLE, JSON.stringify({ objets, jeton, nom, masques: [...masques], vue }));
  } catch {
    etat = { ...etat, erreur: "Stockage du téléphone plein : l'agenda n'est plus enregistré sur cet appareil." };
  }
}

function maj(partiel, persister = false) {
  if (NAVIGATION.some((k) => k in partiel)) saisies = {};
  etat = { ...etat, ...partiel };
  if (persister) sauver();
  dessiner();
}

/** Applique une modification du modèle (`{objets}` ou `{erreur}`), sauve, puis synchronise. */
function appliquer(resultat) {
  if (resultat.erreur) return maj({ erreur: "Action refusée (" + resultat.erreur + ")." });
  maj({ objets: resultat.objets, erreur: "", formulaire: null }, true);
  void synchroniser();
  return undefined;
}

async function synchroniser() {
  if (!etat.jeton) return;
  if (etat.enCours) {
    aResynchroniser = true;
    return;
  }
  if (!navigator.onLine) return;
  etat = { ...etat, enCours: true };
  try {
    const recu = await A.echanger(etat.objets, etat.jeton);
    // On fusionne dans l'état COURANT : ce qui a été saisi pendant l'échange ne doit pas disparaître.
    const objets = A.fusionner(etat.objets, Object.values(recu));
    maj({ objets, enCours: false, erreur: "", statut: "À jour à " + new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" }) }, true);
  } catch (e) {
    maj({ enCours: false, erreur: ERREURS[e.message] ?? ERREURS.reponse });
  }
  if (aResynchroniser) {
    aResynchroniser = false;
    void synchroniser();
  }
}

// ───────────────────────────── petits outils de DOM ─────────────────────────────

const dateLongue = (jour) => {
  const [a, m, j] = A.texteDe(jour).split("-").map(Number);
  return `${JOURS[A.jourDeSemaine(jour)]} ${j} ${MOIS[m - 1]} ${a}`;
};
const capitale = (t) => t.charAt(0).toUpperCase() + t.slice(1);
const jourCourt = (jour) => {
  const [, m, j] = A.texteDe(jour).split("-").map(Number);
  return `${j} ${MOIS_COURTS[m - 1]}`;
};
const lundiDe = (jour) => jour - A.jourDeSemaine(jour);
const heureTexte = (min) => `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;
const calendriers = () => A.vivants(etat.objets, "calendrier").sort((a, b) => A.comparerTexte(a.donnees.nom ?? "", b.donnees.nom ?? ""));
const couleurDe = (idCal) => {
  const c = etat.objets[idCal]?.donnees?.couleur;
  return A.couleurValide(c) ? c : "#4aa3ff";
};
const visible = (objet) => !etat.masques.has(objet.calendrier);

// ───────────────────────────── écrans ─────────────────────────────

function ecranInvitation() {
  const code = etat.invitation ? null : h("input", { cle: "code", type: "text", placeholder: "NDAG1.… ou NDNT1.…", autocomplete: "off", autocapitalize: "off", spellcheck: "false" });
  const nom = h("input", { cle: "nom", type: "text", placeholder: "Votre prénom", maxlength: "60", value: etat.nom });
  const valider = () => {
    // Le code des NOTES (jeton personnel) : pas de prénom, et jamais mélangé avec le jeton du groupe.
    const notes = code ? N.lireInvitation(code.value) : null;
    if (notes) {
      if (Notes.notesConfigurees() && Notes.jetonDesNotes() !== notes.jeton && !Notes.confirmerLeDepart("Ce code remplace le compte de notes déjà enregistré sur ce téléphone.")) return undefined;
      Notes.rejoindreNotes(notes.jeton);
      maj({ onglet: "notes", invitation: "", erreur: "" });
      Notes.demarrerNotes();
      return undefined;
    }
    const jeton = etat.invitation || A.lireInvitation(code.value)?.jeton;
    const prenom = nom.value.trim();
    if (!jeton) return maj({ erreur: "Ce code d'invitation n'est pas valide." });
    if (!prenom) return maj({ erreur: "Indiquez votre prénom." });
    maj({ jeton, nom: prenom, invitation: "", erreur: "", onglet: "agenda" }, true);
    demarrer();
    return undefined;
  };
  return h("section", { class: "carte" },
    h("h1", {}, "Agenda et notes"),
    h("p", {}, etat.invitation ? "Invitation reçue. Indiquez votre prénom : il signe vos modifications." : "Collez le code d'invitation reçu de NeuraDesk : « NDAG1… » pour l'agenda partagé (avec votre prénom, qui signe vos modifications), « NDNT1… » pour vos notes privées (sans prénom)."),
    code && h("label", {}, "Code d'invitation", code),
    h("label", {}, "Prénom (agenda)", nom),
    bouton("Rejoindre", valider, "principal"),
    Notes.notesConfigurees() && bouton("Annuler", () => maj({ invitation: "", erreur: "", onglet: "notes" })),
    etat.erreur && h("p", { class: "erreur", role: "alert" }, etat.erreur));
}

function grilleDuMois() {
  const [an, mois] = etat.mois.split("-").map(Number);
  const premier = A.jourDe(`${etat.mois}-01`);
  const decalage = A.jourDeSemaine(premier);
  const nb = A.jours_dans_le_mois(an, mois);
  const auj = aujourdhui();
  const cases = [];
  for (let i = 0; i < decalage; i++) cases.push(h("span", { class: "vide" }));
  for (let j = 1; j <= nb; j++) {
    const jour = premier + j - 1;
    const pastilles = A.evenementsDuJour(etat.objets, jour).filter(({ objet }) => visible(objet)).slice(0, 3);
    cases.push(h("button", {
      type: "button", class: "jour" + (jour === etat.jour ? " choisi" : "") + (jour === auj ? " auj" : ""),
      "aria-label": dateLongue(jour), onclick: () => maj({ jour }),
    }, h("span", {}, String(j)), h("span", { class: "pastilles" }, pastilles.map(({ objet }) => h("i", { couleur: couleurDe(objet.calendrier) })))));
  }
  const decale = (n) => maj({ mois: A.plusMois(`${etat.mois}-01`, n).slice(0, 7) });
  return h("section", { class: "mois" },
    barreDeNavigation(capitale(`${MOIS[mois - 1]} ${an}`), decale),
    h("div", { class: "semaine" }, JOURS.map((j) => h("span", {}, j))),
    h("div", { class: "grille" }, cases));
}

const evenementsVisibles = (jour) => A.evenementsDuJour(etat.objets, jour).filter(({ objet }) => visible(objet));

function carteEvenement({ objet, e }) {
  return h("button", { type: "button", class: "evenement", couleur: couleurDe(objet.calendrier), onclick: () => maj({ detail: objet.id }) },
    h("span", { class: "heure" }, e.heure === null ? "Journée" : heureTexte(e.heure)),
    h("span", { class: "titre" }, e.titre),
    e.lieu && h("span", { class: "lieu" }, e.lieu));
}

function listeDuJour() {
  const evenements = evenementsVisibles(etat.jour);
  return h("section", { class: "liste" },
    h("h2", {}, dateLongue(etat.jour)),
    evenements.length === 0 && h("p", { class: "discret" }, "Rien de prévu."),
    evenements.map(carteEvenement));
}

/** ‹ titre › : `decaler(n)` avance de n pas (mois, semaine ou jour selon la vue). */
function barreDeNavigation(titre, decaler) {
  return h("div", { class: "navigation" },
    bouton("‹", () => decaler(-1), "icone"), h("strong", {}, titre), bouton("›", () => decaler(1), "icone"));
}

function vueSemaine() {
  const lundi = lundiDe(etat.jour);
  const auj = aujourdhui();
  const annee = A.texteDe(lundi + 6).slice(0, 4);
  const jours = Array.from({ length: 7 }, (_, i) => {
    const jour = lundi + i;
    const evenements = evenementsVisibles(jour);
    return h("div", { class: "jour-ligne" + (jour === auj ? " auj" : "") + (jour === etat.jour ? " choisi" : "") },
      h("button", { type: "button", class: "jour-titre", onclick: () => maj({ jour, vue: "jour" }, true) }, capitale(dateLongue(jour))),
      evenements.length === 0 ? h("p", { class: "discret vide-jour" }, "Rien de prévu.") : evenements.map(carteEvenement));
  });
  return h("section", { class: "liste" },
    barreDeNavigation(`${jourCourt(lundi)} – ${jourCourt(lundi + 6)} ${annee}`, (n) => maj({ jour: etat.jour + 7 * n })),
    jours);
}

function vueJour() {
  return h("section", { class: "liste" },
    barreDeNavigation(capitale(dateLongue(etat.jour)), (n) => maj({ jour: etat.jour + n })),
    evenementsVisibles(etat.jour).length === 0 && h("p", { class: "discret" }, "Rien de prévu ce jour-là."),
    evenementsVisibles(etat.jour).map(carteEvenement));
}

function vueAgenda() {
  if (etat.vue === "semaine") return vueSemaine();
  if (etat.vue === "jour") return vueJour();
  return [grilleDuMois(), listeDuJour()];
}

function selecteurDeVue() {
  const choisir = (vue) => maj({ vue, mois: A.texteDe(etat.jour).slice(0, 7) }, true);
  const aujourdhuiBouton = bouton("Aujourd'hui", () => {
    const jour = aujourdhui();
    maj({ jour, mois: A.texteDe(jour).slice(0, 7) });
  }, "auj-bouton");
  return h("div", { class: "vues", role: "group", "aria-label": "Affichage" },
    VUES.map(([id, texte]) => h("button", { type: "button", class: etat.vue === id ? "actif" : "", "aria-pressed": String(etat.vue === id), onclick: () => choisir(id) }, texte)),
    aujourdhuiBouton);
}

function filtres() {
  return h("div", { class: "filtres" }, calendriers().map((c) => h("button", {
    type: "button", class: "filtre" + (etat.masques.has(c.id) ? " masque" : ""), couleur: couleurDe(c.id),
    "aria-pressed": String(!etat.masques.has(c.id)),
    onclick: () => {
      const masques = new Set(etat.masques);
      if (!masques.delete(c.id)) masques.add(c.id);
      maj({ masques }, true);
    },
  }, c.donnees.nom ?? "?")));
}

function ecranMemos() {
  const champ = h("input", { cle: "memo", type: "text", placeholder: "Nouveau mémo (courses, idées…)", maxlength: "1000" });
  const calendrier = calendriers().find(visible) ?? calendriers()[0];
  const ajouter = (ev) => {
    ev.preventDefault();
    if (calendrier) appliquer(A.enregistrerMemo(etat.objets, { calendrier: calendrier.id, texte: champ.value }, etat.nom, Date.now()));
  };
  const memos = A.vivants(etat.objets, "memo").filter(visible).sort((a, b) => Number(a.donnees.fait === true) - Number(b.donnees.fait === true) || b.modifie - a.modifie || A.comparerTexte(a.id, b.id));
  return h("section", { class: "liste" },
    h("form", { class: "ajout", onsubmit: ajouter }, champ, bouton("Ajouter", ajouter, "principal")),
    memos.length === 0 && h("p", { class: "discret" }, "Aucun mémo."),
    memos.map((m) => h("div", { class: "memo" + (m.donnees.fait ? " fait" : ""), couleur: couleurDe(m.calendrier) },
      h("button", { type: "button", class: "case", "aria-label": m.donnees.fait ? "Décocher" : "Cocher", onclick: () => appliquer(A.basculerMemo(etat.objets, m.id, etat.nom, Date.now())) }, m.donnees.fait ? "✓" : ""),
      h("span", {}, String(m.donnees.texte ?? "")),
      bouton("✕", () => appliquer(A.supprimer(etat.objets, m.id, etat.nom, Date.now())), "icone"))));
}

function ficheEvenement() {
  const objet = etat.objets[etat.detail];
  const e = objet && !objet.supprime ? A.lireEvenement(objet.donnees) : null;
  if (!e) return null;
  const commentaires = A.vivants(etat.objets, "commentaire").filter((c) => c.donnees.evenement === objet.id).sort((a, b) => a.modifie - b.modifie);
  const champ = h("input", { cle: "commentaire", type: "text", placeholder: "Un commentaire…", maxlength: "2000" });
  const envoyer = (ev) => {
    ev.preventDefault();
    appliquer(A.ajouterCommentaire(etat.objets, objet.id, champ.value, etat.nom, Date.now()));
  };
  const quand = e.debut === e.fin ? dateLongue(e.debut) : `${dateLongue(e.debut)} → ${dateLongue(e.fin)}`;
  return h("div", { class: "voile", role: "dialog", "aria-modal": "true" }, h("div", { class: "feuille", couleur: couleurDe(objet.calendrier) },
    h("h2", {}, e.titre),
    h("p", {}, quand + (e.heure !== null ? ` · ${heureTexte(e.heure)}${e.heureFin !== null ? "–" + heureTexte(e.heureFin) : ""}` : "")),
    e.lieu && h("p", {}, "📍 " + e.lieu),
    e.note && h("p", { class: "note" }, e.note),
    h("p", { class: "discret" }, `${etat.objets[objet.calendrier]?.donnees?.nom ?? ""} · ${objet.auteur}`),
    commentaires.map((c) => h("p", { class: "commentaire" }, h("b", {}, c.auteur + " : "), String(c.donnees.texte ?? ""))),
    h("form", { class: "ajout", onsubmit: envoyer }, champ, bouton("Envoyer", envoyer)),
    h("div", { class: "actions" },
      bouton("Modifier", () => maj({ detail: null, formulaire: { id: objet.id, calendrier: objet.calendrier, ...objet.donnees } })),
      bouton("Supprimer", () => {
        if (confirm("Supprimer cet événement pour toute la famille ?")) {
          maj({ detail: null });
          appliquer(A.supprimer(etat.objets, objet.id, etat.nom, Date.now()));
        }
      }, "danger"),
      bouton("Fermer", () => maj({ detail: null })))));
}

function formulaireEvenement() {
  const f = etat.formulaire;
  if (!f) return null;
  const cals = calendriers();
  const champ = (cle, type, valeur, extra = {}) => h("input", { cle, type, value: valeur ?? "", ...extra });
  const titre = champ("titre", "text", f.titre, { maxlength: "200", placeholder: "Titre", required: true });
  const calendrier = h("select", { cle: "calendrier" }, cals.map((c) => h("option", { value: c.id, selected: c.id === (f.calendrier || cals[0]?.id) }, c.donnees.nom ?? "?")));
  const journee = h("input", { cle: "journee", type: "checkbox", checked: !f.heure });
  const debut = champ("debut", "date", f.debut ?? A.texteDe(etat.jour));
  const heure = champ("heure", "time", f.heure ?? "09:00");
  const fin = champ("fin", "date", f.fin ?? "");
  const heureFin = champ("heure_fin", "time", f.heure_fin ?? "");
  const lieu = champ("lieu", "text", f.lieu, { maxlength: "200", placeholder: "Lieu" });
  const note = h("textarea", { cle: "note", rows: "3", maxlength: "2000", placeholder: "Note" }, f.note ?? "");
  const repete = h("select", { cle: "repete" }, REPETITIONS.map(([v, t]) => h("option", { value: v, selected: v === (f.repete?.freq ?? "") }, t)));
  const rappels = RAPPELS.some(([v]) => v === (f.rappel ?? null)) ? RAPPELS : [...RAPPELS, [f.rappel, `${f.rappel} min avant`]];
  const rappel = h("select", { cle: "rappel" }, rappels.map(([v, t]) => h("option", { value: v ?? "", selected: v === (f.rappel ?? null) }, t)));
  const heures = h("div", { class: "deux" }, h("label", {}, "De", heure), h("label", {}, "À", heureFin));
  const basculerHeures = () => heures.classList.toggle("cache", journee.checked);
  journee.addEventListener("change", basculerHeures);
  basculerHeures();
  const enregistrer = (ev) => {
    ev.preventDefault();
    appliquer(A.enregistrerEvenement(etat.objets, {
      id: f.id, calendrier: calendrier.value, titre: titre.value, debut: debut.value, fin: fin.value || debut.value,
      heure: journee.checked ? null : heure.value, heure_fin: journee.checked ? null : heureFin.value,
      lieu: lieu.value, note: note.value,
      repete: repete.value ? { freq: repete.value, pas: f.repete?.pas ?? 1, jusqu: f.repete?.jusqu ?? null } : null,
      rappel: rappel.value === "" ? null : Number(rappel.value),
    }, etat.nom, Date.now()));
  };
  return h("div", { class: "voile", role: "dialog", "aria-modal": "true" },
    h("form", { class: "feuille", onsubmit: enregistrer },
      h("h2", {}, f.id ? "Modifier" : "Nouvel événement"),
      h("label", {}, "Titre", titre), h("label", {}, "Calendrier", calendrier),
      h("label", {}, "Début", debut), h("label", { class: "ligne" }, journee, "Toute la journée"), heures,
      h("label", {}, "Fin (si plusieurs jours)", fin),
      h("label", {}, "Lieu", lieu), h("label", {}, "Note", note),
      h("label", {}, "Répétition", repete), h("label", {}, "Rappel", rappel),
      etat.erreur && h("p", { class: "erreur", role: "alert" }, etat.erreur),
      h("div", { class: "actions" }, h("button", { type: "submit", class: "principal" }, "Enregistrer"), bouton("Annuler", () => maj({ formulaire: null, erreur: "" })))));
}

function ecranPrincipal() {
  const onglet = (id, texte) => bouton(texte, () => { maj({ onglet: id }); if (id === "fichiers") void Fichiers.synchroniserFichiers(); if (id === "livres") { Livres.actualiserLeCompte(); void Livres.synchroniserLivres(); } if (id === "flux") { Flux.actualiserLeCompte(); void Flux.synchroniserFlux(); } }, etat.onglet === id ? "actif" : "");
  const enNotes = etat.onglet === "notes";
  const enFichiers = etat.onglet === "fichiers";
  const enLivres = etat.onglet === "livres";
  const enFlux = etat.onglet === "flux";
  const agendaPret = Boolean(etat.jeton && etat.nom);
  // Un onglet d'agenda sans invitation d'agenda montre la même carte d'invitation (le téléphone peut n'avoir que les notes).
  const corps = enNotes ? Notes.ecranNotes()
    : enFichiers ? Fichiers.ecranFichiers()
    : enLivres ? Livres.ecranLivres()
    : enFlux ? Flux.ecranFlux()
    : !agendaPret ? ecranInvitation()
      : [etat.erreur && !etat.formulaire && h("p", { class: "erreur", role: "alert" }, etat.erreur), filtres(),
        etat.onglet === "agenda" ? [selecteurDeVue(), vueAgenda()] : ecranMemos()];
  return h("div", { class: "appli" },
    h("header", {},
      h("h1", {}, enNotes ? "Notes" : enFichiers ? "Outils" : enLivres ? "Livres" : enFlux ? "Flux" : "Agenda"),
      h("span", { class: "statut" }, enNotes ? Notes.statutNotes() : enFichiers ? Fichiers.statutFichiers() : enLivres ? Livres.statutLivres() : enFlux ? Flux.statutFlux() : etat.enCours ? "Synchronisation…" : etat.statut),
      bouton("⟳", () => void (enNotes ? Notes.synchroniserNotes() : enFichiers ? Fichiers.synchroniserFichiers() : enLivres ? Livres.synchroniserLivres() : enFlux ? Flux.synchroniserFlux() : synchroniser()), "icone")),
    corps,
    h("nav", {}, onglet("agenda", "Agenda"), onglet("memos", "Mémos"), onglet("notes", "Notes"), onglet("livres", "Livres"), onglet("flux", "Flux"), onglet("fichiers", "Outils")),
    agendaPret && etat.onglet === "agenda" && h("button", { type: "button", class: "plus", "aria-label": "Nouvel événement", onclick: () => maj({ formulaire: { debut: A.texteDe(etat.jour), calendrier: calendriers().find(visible)?.id } }) }, "+"),
    agendaPret && ficheEvenement(), agendaPret && formulaireEvenement());
}

function restaurerLesSaisies() {
  for (const el of racine.querySelectorAll("[data-k]")) {
    const k = el.dataset.k;
    if (!(k in saisies)) continue;
    if (el.type === "checkbox") {
      el.checked = saisies[k];
      el.dispatchEvent(new Event("change"));
    } else if (el.value !== saisies[k]) {
      el.value = saisies[k];
    }
  }
}

function dessiner() {
  const defilement = racine.querySelector(".appli")?.scrollTop ?? 0;
  const actif = document.activeElement?.dataset?.k;
  const curseur = document.activeElement?.selectionStart ?? null;
  const accueil = etat.invitation || !(etat.jeton && etat.nom || Notes.notesConfigurees());
  racine.replaceChildren(accueil ? ecranInvitation() : ecranPrincipal());
  restaurerLesSaisies();
  const appli = racine.querySelector(".appli");
  if (appli) appli.scrollTop = defilement;
  const retrouve = actif ? racine.querySelector(`[data-k="${actif}"]`) : null;
  if (retrouve) {
    retrouve.focus({ preventScroll: true });
    if (curseur !== null && retrouve.setSelectionRange) {
      try {
        retrouve.setSelectionRange(curseur, curseur);
      } catch {
        // type sans sélection (date, heure)
      }
    }
  }
}

function noterUneSaisie(ev) {
  const k = ev.target.dataset?.k;
  if (k) saisies = { ...saisies, [k]: ev.target.type === "checkbox" ? ev.target.checked : ev.target.value };
}
racine.addEventListener("input", noterUneSaisie);
racine.addEventListener("change", noterUneSaisie);

// ───────────────────────────── démarrage ─────────────────────────────

function demarrer() {
  void synchroniser();
  clearInterval(minuteurSynchro);
  minuteurSynchro = setInterval(() => document.visibilityState === "visible" && void synchroniser(), SYNCHRO_MS);
}

/** Un lien `https://…/#NDAG1.…` ou `#NDNT1.…` suffit à rejoindre (le fragment ne part JAMAIS vers le serveur). */
function inviterDepuisLeLien() {
  let texte = "";
  try {
    texte = decodeURIComponent(location.hash.slice(1));
  } catch {
    return; // un `#%E0` mal formé ne doit pas laisser la page blanche
  }
  const notes = N.lireInvitation(texte);
  const inv = notes ? null : A.lireInvitation(texte);
  if (!notes && !inv) return;
  history.replaceState(null, "", location.pathname);
  if (notes) {
    // Un lien reçu d'un tiers peut rattacher ce téléphone à SON compte : toujours demander, même sans compte existant.
    const ok = Notes.notesConfigurees() && Notes.jetonDesNotes() !== notes.jeton
      ? Notes.confirmerLeDepart("Ce lien remplace le compte de notes déjà enregistré sur ce téléphone.")
      : Notes.notesConfigurees() || confirm("Relier ce téléphone à un compte de notes privées ? Faites-le seulement si ce lien vient de votre propre serveur : tout ce que vous écrirez ensuite y sera envoyé.");
    if (!ok) return;
    Notes.rejoindreNotes(notes.jeton);
    etat = { ...etat, onglet: "notes" };
    return;
  }
  if (etat.jeton && etat.jeton !== inv.jeton && !confirm("Ce lien remplace l'invitation déjà enregistrée sur ce téléphone. Continuer ?")) return;
  etat = etat.nom ? { ...etat, jeton: inv.jeton } : { ...etat, invitation: inv.jeton };
  sauver();
}

Notes.lier({ redessiner: dessiner, oublierLesSaisies: () => { saisies = {}; } });
Fichiers.lier({ redessiner: dessiner });
Livres.lier({ redessiner: dessiner });
Flux.lier({ redessiner: dessiner });
// Un téléphone qui n'a que les notes s'ouvre sur les notes.
if (!(etat.jeton && etat.nom) && Notes.notesConfigurees()) etat = { ...etat, onglet: "notes" };
inviterDepuisLeLien();
dessiner();
if (etat.jeton && etat.nom) demarrer();
if (Notes.notesConfigurees()) Notes.demarrerNotes();
const toutSynchroniser = () => {
  void synchroniser();
  void Notes.synchroniserNotes();
};
document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && toutSynchroniser());
window.addEventListener("online", toutSynchroniser);
if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch(() => {});
