// L'onglet « Livres » de l'appli web : la liste des livres de NeuraDesk (Lecteur), où l'on en est, et le lien pour les lire.
// Tout texte entre par `textContent` (dom.js) : un nom de livre est une donnée, pas du code.
// ⛔ Les PDF ne se lisent PAS ici (voir `FICHIERS_DU_LECTEUR` dans serveur_agenda.py) : ils restent à lire sur le PC.
import { bouton, h } from "./dom.js";
import * as L from "./livres.js";
import * as S from "./livres_stock.js";

let liens = { redessiner() {} };
let stock = S.charger();
let statut = "";
let erreur = "";
let enCours = false;
let generation = 0;

export function lier(nouveaux) {
  liens = nouveaux;
}

export const statutLivres = () => (enCours ? "Synchronisation…" : statut);

const heure = () => new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

export async function synchroniserLivres() {
  if (enCours) return;
  stock = S.charger();
  if (!stock.jeton || !navigator.onLine) {
    liens.redessiner();
    return;
  }
  const moi = generation;
  enCours = true;
  erreur = "";
  liens.redessiner();
  const r = await S.synchroniser(stock);
  if (moi !== generation) return;
  enCours = false;
  stock = r.stock;
  erreur = r.erreur ?? "";
  if (!r.erreur) statut = "À jour à " + heure();
  liens.redessiner();
}

const pourcent = (l) => Math.round((l.fraction ?? 0) * 100);

/** La barre de progression : la largeur passe par CSSOM (un attribut `style` est interdit par la CSP de l'appli). */
function jauge(pourcentage) {
  const i = h("i");
  i.style.width = pourcentage + "%";
  return i;
}

function ligneDeLivre(l) {
  const lisible = l.ext === undefined || L.EXTENSIONS_WEB.includes(l.ext);
  const nbAnnotations = L.annotationsDuLivre(stock.objets, l.sha).length;
  return h("div", { class: "livre" },
    h("div", { class: "texte" },
      h("strong", {}, l.nom || "(sans titre)"),
      h("div", { class: "discret" }, `${pourcent(l)} % lu` + (nbAnnotations ? ` · ${nbAnnotations} annotation(s)` : "")),
      h("div", { class: "barre" }, jauge(pourcent(l)))),
    lisible
      ? h("a", { class: "lire", href: "/lecteur.html#" + l.sha }, "Lire")
      : h("span", { class: "discret" }, "À lire sur le PC"));
}

export function ecranLivres() {
  const liste = L.livres(stock.objets);
  return h("div", { class: "livres" },
    !stock.jeton && h("p", { class: "erreur" }, "Rejoignez d'abord votre compte depuis l'onglet Notes : les livres utilisent le même."),
    erreur && h("p", { class: "erreur", role: "alert" }, erreur),
    stock.jeton && !liste.length && h("p", { class: "discret" }, "Aucun livre. Dans l'applet Lecteur de NeuraDesk, activez la synchronisation (⟳), puis « Envoyer » le fichier d'un livre pour le lire ici."),
    liste.map(ligneDeLivre),
    liste.length > 0 && h("p", { class: "discret" }, "Les PDF se lisent sur le PC."),
    bouton("Synchroniser", () => void synchroniserLivres()));
}

/** Un autre compte de notes : on repart de zéro. */
export function actualiserLeCompte() {
  const neuf = S.charger();
  if (neuf.jeton !== stock.jeton) {
    generation += 1;
    enCours = false;
    erreur = "";
    statut = "";
  }
  stock = neuf;
}
