// L'onglet « Flux » de l'appli web : lire les articles de « Flux RSS » publiés par NeuraDesk (PC), en texte seul. État À PART (clé
// de stockage, synchro), jeton emprunté aux notes : même compte personnel. Tout texte entre par `textContent` (dom.js).
// Le téléphone ne modifie que « lu » et favori ; les abonnements se gèrent dans NeuraDesk.
// ⛔ Pas d'images distantes : la politique de sécurité de l'appli (`img-src 'self'`) les refuse, et c'est voulu.
import { bouton, h } from "./dom.js";
import { jetonDuCompte } from "./livres_stock.js";
import * as R from "./rss.js";

const CLE = "ndrs1";
const ERREURS = {
  jeton: "Invitation refusée par le serveur.",
  reseau: "Serveur injoignable (Tailscale connecté ?).",
  quota: "Le serveur est plein.",
  reponse: "Réponse inattendue du serveur (le serveur est-il à jour ?).",
};

let liens = { redessiner() {} };
let st = charger();
let statut = "";
let erreur = "";
let enCours = false;
let generation = 0;
let aResynchroniser = false;
/** L'écran : `{ page: "accueil" }`, `{ page: "liste", portee, titre }` ou `{ page: "article", id }` (jamais envoyé). */
let vue = { page: "accueil" };
let filtre = { non_lus: false, favoris: false };

function charger() {
  let lu = {};
  try {
    const v = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    lu = v !== null && typeof v === "object" ? v : {};
  } catch {
    lu = {};
  }
  const jeton = jetonDuCompte();
  const memeCompte = lu.jeton === jeton && jeton !== "";
  return { objets: memeCompte ? R.fusionner({}, Object.values(lu.objets ?? {})) : {}, jeton, derniere: memeCompte && Number.isSafeInteger(lu.derniere) ? lu.derniere : 0 };
}

function sauver() {
  try {
    localStorage.setItem(CLE, JSON.stringify({ objets: st.objets, jeton: st.jeton, derniere: st.derniere }));
    return true;
  } catch {
    erreur = "Stockage du téléphone plein : les articles ne sont plus gardés sur cet appareil.";
    return false;
  }
}

export function lier(nouveaux) {
  liens = nouveaux;
}

export const statutFlux = () => (enCours ? "Synchronisation…" : statut);

const heure = () => new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

export async function synchroniserFlux() {
  if (enCours) {
    aResynchroniser = true;
    return;
  }
  actualiserLeCompte();
  if (!st.jeton || !navigator.onLine) {
    liens.redessiner();
    return;
  }
  const moi = generation;
  enCours = true;
  erreur = "";
  liens.redessiner();
  let recu;
  try {
    recu = { objets: await R.echanger(st.objets, st.jeton) };
  } catch (e) {
    recu = { erreur: ERREURS[e?.message] ?? ERREURS.reponse, objets: e?.fusion };
  }
  if (moi !== generation) return;
  enCours = false;
  if (recu.objets) {
    const maintenant = Date.now();
    const objets = recu.erreur ? R.fusionner(st.objets, Object.values(recu.objets)) : R.purgerLesTombes(R.fusionner(st.objets, Object.values(recu.objets)), maintenant, st.derniere);
    st = { ...st, objets, derniere: recu.erreur ? st.derniere : maintenant };
    sauver();
  }
  erreur = recu.erreur ?? erreur;
  if (!recu.erreur) statut = "À jour à " + heure();
  liens.redessiner();
  if (aResynchroniser) {
    aResynchroniser = false;
    void synchroniserFlux();
  }
}

/** Un autre compte de notes : on repart de zéro. */
export function actualiserLeCompte() {
  const neuf = charger();
  if (neuf.jeton !== st.jeton) {
    generation += 1;
    vue = { page: "accueil" };
    enCours = false;
    erreur = "";
    statut = "";
  }
  st = neuf;
}

function marquer(ids, quoi, valeur) {
  const objets = R.marquer(st.objets, ids, quoi, valeur, Date.now());
  if (objets === st.objets) return;
  st = { ...st, objets };
  sauver();
  liens.redessiner();
  void synchroniserFlux();
}

const dateCourte = (s) => (s ? new Date(s * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "short" }) : "");

// ───────────────────────────── écrans ─────────────────────────────

function retour(texte, vers) {
  return bouton("‹ " + texte, () => {
    vue = vers;
    liens.redessiner();
  }, "ariane");
}

function ouvrirListe(portee, titre) {
  vue = { page: "liste", portee, titre };
  liens.redessiner();
}

function ligneDeFlux(f, etat, liste) {
  const n = R.nombreDeNonLus(liste, etat, { flux: f.id });
  return h("button", { type: "button", class: "dossier", onclick: () => ouvrirListe({ flux: f.id }, f.titre) },
    h("span", { class: "texte" }, h("strong", {}, f.titre), h("span", { class: "discret" }, ` ${f.articles.length} article${f.articles.length > 1 ? "s" : ""}`)),
    n > 0 && h("span", { class: "pastille" }, String(n)),
    h("span", { class: "discret" }, "›"));
}

function accueil(liste, etat) {
  const total = R.nombreDeNonLus(liste, etat);
  const favoris = R.articles(liste, etat, { favoris: true }).length;
  return [
    h("div", { class: "filtres" },
      bouton(`Tout (${total} non lu${total > 1 ? "s" : ""})`, () => ouvrirListe({}, "Tout"), "filtre"),
      bouton(`Non lus`, () => ouvrirListe({ non_lus: true }, "Non lus"), "filtre"),
      bouton(`Favoris (${favoris})`, () => ouvrirListe({ favoris: true }, "Favoris"), "filtre")),
    R.dossiers(liste).map((d) => [
      d.nom !== "" && h("div", { class: "discret entete" }, "📁 " + d.nom),
      d.flux.map((f) => ligneDeFlux(f, etat, liste)),
    ]),
  ];
}

function ligneDArticle(a) {
  return h("button", { type: "button", class: "article" + (a.lu ? "" : " non-lu"), onclick: () => ouvrirArticle(a.id) },
    h("span", { class: "texte" },
      h("strong", {}, (a.favori ? "★ " : "") + a.titre),
      h("span", { class: "discret" }, `${a.flux_titre}${a.date ? " · " + dateCourte(a.date) : ""}`)));
}

function liste(articles, etat) {
  const portee = vue.portee ?? {};
  const choisis = R.articles(articles, etat, portee);
  const nonLus = choisis.filter((a) => !a.lu).map((a) => a.id);
  return [
    h("div", { class: "fil" }, retour("Flux", { page: "accueil" }), h("strong", {}, vue.titre ?? "")),
    nonLus.length > 0 && bouton(`Tout marquer comme lu (${nonLus.length})`, () => marquer(nonLus, "lu", true)),
    choisis.length === 0 && h("p", { class: "discret" }, "Aucun article."),
    choisis.map(ligneDArticle),
  ];
}

function ouvrirArticle(id) {
  vue = { page: "article", id, retour: vue };
  marquer([id], "lu", true);
  liens.redessiner();
}

function article(articles, etat) {
  const a = R.articles(articles, etat).find((x) => x.id === vue.id);
  const retourVers = vue.retour ?? { page: "accueil" };
  if (!a) return [h("div", { class: "fil" }, retour("Retour", retourVers)), h("p", { class: "discret" }, "Cet article n'est plus publié.")];
  return [
    h("div", { class: "fil" }, retour("Retour", retourVers)),
    h("article", { class: "lecture" },
      h("h2", {}, a.titre),
      h("div", { class: "discret" }, [a.flux_titre, a.auteur, dateCourte(a.date)].filter(Boolean).join(" · ")),
      h("p", { class: "corps" }, a.texte || "(aucun texte : ouvrez l'article original)"),
      h("div", { class: "actions" },
        a.lien && h("a", { class: "lire", href: a.lien, target: "_blank", rel: "noopener noreferrer" }, "Ouvrir l'original"),
        bouton(a.favori ? "★ Favori" : "☆ Favori", () => marquer([a.id], "favori", !a.favori)),
        bouton(a.lu ? "Marquer non lu" : "Marquer lu", () => marquer([a.id], "lu", !a.lu)))),
  ];
}

export function ecranFlux() {
  const articles = R.flux(st.objets);
  const etat = R.etat(st.objets);
  const ecran = vue.page === "article" ? article(articles, etat) : vue.page === "liste" ? liste(articles, etat) : accueil(articles, etat);
  return h("div", { class: "livres flux" },
    !st.jeton && h("p", { class: "erreur" }, "Rejoignez d'abord votre compte depuis l'onglet Notes : les flux utilisent le même."),
    erreur && h("p", { class: "erreur", role: "alert" }, erreur),
    st.jeton && !articles.length && h("p", { class: "discret" }, "Aucun article. Dans NeuraDesk, applet Flux RSS ▸ ⚙ Réglages ▸ « Lecture sur le téléphone », activez l'envoi des articles ; ils arrivent à chaque actualisation des flux sur le PC."),
    ecran,
    vue.page === "accueil" && bouton("Synchroniser", () => void synchroniserFlux()));
}
