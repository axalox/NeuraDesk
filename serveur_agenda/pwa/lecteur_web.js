// LA PAGE DE LECTURE de l'appli web : ouvre un livre envoyé au serveur par l'applet Lecteur de NeuraDesk, reprend où l'on en était,
// et synchronise position et annotations par le MÊME protocole que les PC (livres.js). Moteur : foliate-js (MIT), copie de celui
// de l'applet. ⛔ Le contenu d'un livre n'est JAMAIS mis dans innerHTML ; ses sections vivent dans des iframes `blob:` sans scripts.
// ⛔ Pas de PDF ici (voir `EXTENSIONS_WEB`). ⛔ La recherche web ne part que d'un clic de l'utilisateur sur le texte choisi.
import { h } from "./dom.js";
import * as L from "./livres.js";
import * as S from "./livres_stock.js";

const SHA = decodeURIComponent(location.hash.slice(1));
const $ = (id) => document.getElementById(id);
const TEINTES = { jaune: "#ffd54f", vert: "#81c784", bleu: "#64b5f6", rose: "#f48fb1" };
const CLE_REGLAGES = "ndlv-lecteur";
const SAUVER_APRES_MS = 1500;
const SYNCHRO_APRES_MS = 5000;

let stock = S.charger();
let vue = null;
let ici = { cfi: "", libelle: "", fraction: 0 };
let selection = null; // { doc, index, range }
let reglages = lireReglages();
let minuteurSauver = 0;
let minuteurSynchro = 0;
let sale = false;

function lireReglages() {
  try {
    const v = JSON.parse(localStorage.getItem(CLE_REGLAGES) ?? "{}");
    const taille = Number.isFinite(v.taille) ? Math.min(300, Math.max(50, Math.round(v.taille))) : 100;
    return { taille, moteur: window.NDRecherche.moteur(v.moteur).id };
  } catch {
    return { taille: 100, moteur: window.NDRecherche.DEFAUT };
  }
}
const ecrireReglages = () => { try { localStorage.setItem(CLE_REGLAGES, JSON.stringify(reglages)); } catch { /* stockage plein : tant pis */ } };

function message(texte, erreur = false) {
  const m = $("message");
  m.className = texte ? (erreur ? "erreur" : "") : "cache";
  m.textContent = texte || "";
}

// ── Synchro : l'écriture locale est immédiate, l'envoi est différé ; tout ce qui change passe par `changer`.
function changer(objets) {
  stock = { ...stock, objets };
  if (!S.sauver(stock)) message("Stockage de l'appareil plein : les modifications ne sont plus gardées ici.", true);
  sale = true;
  clearTimeout(minuteurSynchro);
  minuteurSynchro = setTimeout(synchroniser, SYNCHRO_APRES_MS);
}

async function synchroniser() {
  clearTimeout(minuteurSynchro);
  if (!navigator.onLine) return;
  const r = await S.synchroniser(stock);
  // Ce qui a changé PENDANT l'échange n'est pas perdu : `S.synchroniser` rend le stock fusionné, mais l'état local d'ici a pu avancer.
  stock = { ...r.stock, objets: L.fusionner(stock.objets, Object.values(r.stock.objets)) };
  sale = false;
  return r.erreur;
}

// ── Position
function noterLaPosition(forcer) {
  clearTimeout(minuteurSauver);
  const faire = () => {
    if (!ici.cfi) return;
    changer(L.noterLaPosition(stock.objets, SHA, { position: ici.cfi, fraction: ici.fraction }, Date.now()));
  };
  if (forcer) faire();
  else minuteurSauver = setTimeout(faire, SAUVER_APRES_MS);
}

// ── Annotations
const annotations = () => L.annotationsDuLivre(stock.objets, SHA);
const annotationDeCfi = (cfi) => annotations().find((a) => a.cfi === cfi && a.genre === "surlignage");

function dessiner(a) {
  if (!vue || a.genre !== "surlignage") return;
  Promise.resolve(vue.addAnnotation({ value: a.cfi, color: TEINTES[a.couleur] ?? TEINTES.jaune })).catch(() => {});
}

function ajouter(genre, couleur, cfi, extrait) {
  const aid = L.nouvelAid();
  const avant = stock.objets;
  const objets = L.ajouterAnnotation(avant, SHA, { genre, couleur, cfi, extrait }, aid, Date.now());
  if (objets === avant) return;
  changer(objets);
  const a = annotations().find((x) => x.aid === aid);
  if (a) dessiner(a);
  dessinerLePanneau();
}

function retirer(a) {
  if (vue && a.genre === "surlignage") Promise.resolve(vue.deleteAnnotation({ value: a.cfi })).catch(() => {});
  changer(L.supprimerAnnotation(stock.objets, SHA, a.aid, Date.now()));
  dessinerLePanneau();
}

function surligner(couleur) {
  if (!vue || !selection) return;
  const { doc, index, range } = selection;
  ajouter("surlignage", couleur, vue.getCFI(index, range), range.toString().replace(/\s+/g, " ").trim());
  try { doc.getSelection().removeAllRanges(); } catch { /* sélection déjà partie */ }
  cacherLaSelection();
}

function basculerLeSignet() {
  const existant = annotations().find((a) => a.genre === "signet" && a.cfi === ici.cfi);
  if (existant) retirer(existant);
  else if (ici.cfi) ajouter("signet", "", ici.cfi, ici.libelle);
  $("b-signet").classList.toggle("actif", !existant);
}

function cacherLaSelection() {
  selection = null;
  $("selection").classList.add("cache");
}

function surChangementDeSelection(doc, index) {
  const sel = doc.getSelection();
  if (!sel || sel.isCollapsed || !sel.toString().trim()) return cacherLaSelection();
  selection = { doc, index, range: sel.getRangeAt(0).cloneRange() };
  $("selection").classList.remove("cache");
}

// ── Recherche sur le web : l'adresse vient de la table commune (`recherche.js`), l'appel d'un clic seulement.
function chercher() {
  if (!selection) return;
  const adresse = window.NDRecherche.adresse(reglages.moteur, selection.range.toString());
  cacherLaSelection();
  if (adresse) window.open(adresse, "_blank", "noopener,noreferrer");
}

function moteurSuivant() {
  const ids = window.NDRecherche.MOTEURS.map((m) => m.id);
  reglages = { ...reglages, moteur: ids[(ids.indexOf(reglages.moteur) + 1) % ids.length] };
  ecrireReglages();
  $("b-moteur").textContent = window.NDRecherche.moteur(reglages.moteur).libelle;
}

// ── Panneau (sommaire / annotations)
let contenuDuPanneau = "";

function dessinerLePanneau() {
  if (contenuDuPanneau === "sommaire") {
    const entrees = (items, niveau) => (items ?? []).flatMap((it) => [
      h("button", { type: "button", class: niveau ? "entree sous" : "entree", onclick: () => { void vue.goTo(it.href); fermerLePanneau(); } }, it.label || "—"),
      ...entrees(it.subitems, niveau + 1),
    ]);
    $("panneau").replaceChildren(...entrees(vue?.book?.toc, 0));
  } else if (contenuDuPanneau === "annotations") {
    const ligne = (a) => h("div", { class: "annot" },
      h("button", { type: "button", class: "entree", onclick: () => { void vue.goTo(a.cfi); fermerLePanneau(); } },
        a.genre === "signet" ? "⚑ " + (a.extrait || "Signet") : (a.extrait || "—"),
        a.note && h("div", { class: "note" }, a.note)),
      h("button", { type: "button", "aria-label": "Supprimer", onclick: () => retirer(a) }, "✕"));
    const liste = annotations();
    const signets = liste.filter((a) => a.genre === "signet");
    const surlignages = liste.filter((a) => a.genre === "surlignage");
    $("panneau").replaceChildren(
      h("h2", {}, "Signets"), ...(signets.length ? signets.map(ligne) : [h("p", { class: "discret" }, "Aucun signet.")]),
      h("h2", {}, "Surlignages"), ...(surlignages.length ? surlignages.map(ligne) : [h("p", { class: "discret" }, "Sélectionnez du texte pour le surligner.")]));
  }
}

function fermerLePanneau() {
  contenuDuPanneau = "";
  $("panneau").classList.add("cache");
}

function montrerLePanneau(quoi) {
  if (contenuDuPanneau === quoi) return fermerLePanneau();
  contenuDuPanneau = quoi;
  dessinerLePanneau();
  $("panneau").classList.remove("cache");
}

// ── Réglages d'affichage
function css() {
  const sombre = matchMedia("(prefers-color-scheme: dark)").matches;
  const [fond, texte, lien] = sombre ? ["#1c2230", "#e6e9f2", "#8ab4ff"] : ["#ffffff", "#1c2230", "#1a56c4"];
  return `html { font-size: ${reglages.taille}% !important; color: ${texte} !important; background: ${fond} !important; }
          body, p, li, dd, blockquote, span, div, h1, h2, h3, h4, h5, h6 { color: ${texte} !important; }
          a:link, a:visited { color: ${lien} !important; }`;
}

function appliquerLAffichage() {
  $("b-moteur").textContent = window.NDRecherche.moteur(reglages.moteur).libelle;
  if (vue?.renderer?.setStyles) vue.renderer.setStyles(css());
}

function changerLaTaille(delta) {
  reglages = { ...reglages, taille: Math.min(300, Math.max(50, reglages.taille + delta)) };
  ecrireReglages();
  appliquerLAffichage();
}

// ── Ouverture
function surRelocalisation(e) {
  const d = e.detail;
  const pct = Math.round((d.fraction || 0) * 100);
  $("progres").textContent = pct + " %" + (d.tocItem?.label ? " · " + d.tocItem.label : "");
  ici = { cfi: d.cfi || "", fraction: d.fraction || 0, libelle: (d.tocItem ? d.tocItem.label + " · " : "") + pct + " %" };
  $("b-signet").classList.toggle("actif", annotations().some((a) => a.genre === "signet" && a.cfi === ici.cfi));
  cacherLaSelection();
  noterLaPosition(false);
}

async function ouvrir(fiche, fichier) {
  await import("/lecteur/foliate/view.js");
  const { Overlayer } = await import("/lecteur/foliate/overlayer.js");
  const v = document.createElement("foliate-view");
  $("zone").appendChild(v);
  vue = v;
  v.addEventListener("relocate", surRelocalisation);
  v.addEventListener("load", (e) => {
    const { doc, index } = e.detail;
    doc.addEventListener("selectionchange", () => surChangementDeSelection(doc, index));
    doc.addEventListener("keydown", (k) => { if (k.key === "ArrowRight" || k.key === "PageDown") v.next(); else if (k.key === "ArrowLeft" || k.key === "PageUp") v.prev(); });
  });
  v.addEventListener("create-overlay", () => annotations().forEach(dessiner));
  v.addEventListener("draw-annotation", (e) => {
    const a = annotationDeCfi(e.detail.annotation.value);
    e.detail.draw(Overlayer.highlight, { color: e.detail.annotation.color || TEINTES[a?.couleur] || TEINTES.jaune });
  });
  v.addEventListener("show-annotation", () => { contenuDuPanneau = ""; montrerLePanneau("annotations"); });
  v.addEventListener("external-link", (e) => e.preventDefault()); // aucune navigation hors du lecteur
  await v.open(fichier);
  appliquerLAffichage();
  const titre = v.book?.metadata?.title;
  $("titre").textContent = (typeof titre === "string" ? titre : titre && Object.values(titre)[0]) || fiche.nom || "Lecteur";
  await v.init({ lastLocation: fiche.position || null });
}

async function demarrer() {
  if (!/^[0-9a-f]{64}$/.test(SHA)) return message("Livre inconnu.", true);
  if (!stock.jeton) return message("Rejoignez d'abord votre compte depuis l'onglet Notes.", true);
  message("Synchronisation…");
  await synchroniser(); // la position la plus récente (lue sur le PC) ; hors ligne, on garde ce qu'on a
  const fiche = stock.objets[L.idDeLivre(SHA)]?.donnees;
  if (!fiche) return message("Ce livre n'est pas (ou plus) dans votre liste.", true);
  if (fiche.ext !== undefined && !L.EXTENSIONS_WEB.includes(fiche.ext)) return message("Ce format se lit sur le PC (pas dans le navigateur).", true);
  message("Téléchargement du livre…");
  let blob;
  try {
    blob = await S.telechargerLeLivre(SHA, stock.jeton);
  } catch (e) {
    return message(e.message, true);
  }
  message("Ouverture…");
  try {
    // Foliate lit le format dans l'extension du nom : jamais celle d'un nom inconnu.
    await ouvrir(fiche, new File([blob], `${SHA}.${fiche.ext ?? "epub"}`));
    message("");
  } catch (e) {
    message("Ce livre n'a pas pu être ouvert : " + String(e?.message ?? e), true);
  }
}

$("b-prec").addEventListener("click", () => vue?.prev());
$("b-suiv").addEventListener("click", () => vue?.next());
$("b-moins").addEventListener("click", () => changerLaTaille(-10));
$("b-plus").addEventListener("click", () => changerLaTaille(10));
$("b-signet").addEventListener("click", basculerLeSignet);
$("b-sommaire").addEventListener("click", () => montrerLePanneau("sommaire"));
$("b-annot").addEventListener("click", () => montrerLePanneau("annotations"));
$("b-chercher").addEventListener("click", chercher);
$("b-moteur").addEventListener("click", moteurSuivant);
$("b-moteur").textContent = window.NDRecherche.moteur(reglages.moteur).libelle;
for (const b of $("selection").querySelectorAll("[data-couleur]")) b.addEventListener("click", () => surligner(b.dataset.couleur));
// Cliquer la barre ne doit pas déplacer le focus (la sélection resterait, mais autant ne rien risquer).
$("selection").addEventListener("mousedown", (e) => e.preventDefault());
document.addEventListener("keydown", (k) => { if (k.key === "ArrowRight" || k.key === "PageDown") vue?.next(); else if (k.key === "ArrowLeft" || k.key === "PageUp") vue?.prev(); });
// En partant, on garde la position et on tente un dernier envoi.
const partir = () => { if (vue && ici.cfi) { noterLaPosition(true); } if (sale) void synchroniser(); };
addEventListener("pagehide", partir);
document.addEventListener("visibilitychange", () => { if (document.visibilityState === "hidden") partir(); });
void demarrer();
