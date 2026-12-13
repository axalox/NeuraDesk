// Le STOCK local des livres (fiches + annotations) et sa synchro : partagé par l'onglet « Livres » (livres_ui.js) et la page de
// lecture (lecteur_web.js). Sans DOM. Même compte que les notes (jeton PERSONNEL) ; ⛔ un AUTRE compte repart de zéro.
import * as L from "./livres.js";

export const CLE = "ndlv1";
/** La clé des notes (`notes_ui.js`) : on n'en LIT que le jeton, jamais plus. */
const CLE_NOTES = "ndnt1";
const ERREURS = {
  jeton: "Invitation refusée par le serveur.",
  reseau: "Serveur injoignable (Tailscale connecté ?).",
  quota: "Le serveur est plein pour vos livres.",
  reponse: "Réponse inattendue du serveur (le serveur est-il à jour ?).",
};

export function jetonDuCompte() {
  try {
    const v = JSON.parse(localStorage.getItem(CLE_NOTES) ?? "{}");
    return typeof v?.jeton === "string" ? v.jeton : "";
  } catch {
    return "";
  }
}

export function charger() {
  let lu = {};
  try {
    const v = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    lu = v !== null && typeof v === "object" ? v : {};
  } catch {
    lu = {};
  }
  const jeton = jetonDuCompte();
  // Un autre compte que celui de ce stock : on repart de zéro (les livres de l'un ne partent jamais chez l'autre).
  const memeCompte = lu.jeton === jeton && jeton !== "";
  return {
    objets: memeCompte ? L.fusionner({}, Object.values(lu.objets ?? {})) : {},
    jeton,
    derniere: memeCompte && Number.isSafeInteger(lu.derniere) ? lu.derniere : 0,
  };
}

/** Écrit le stock ; `false` si le stockage de l'appareil est plein. */
export function sauver(stock) {
  try {
    localStorage.setItem(CLE, JSON.stringify({ objets: stock.objets, jeton: stock.jeton, derniere: stock.derniere }));
    return true;
  } catch {
    return false;
  }
}

/** Un échange complet. Rend `{ stock }` ou `{ stock, erreur }` (le stock gardé ET écrit : ce que le serveur a rapporté n'est pas perdu). */
export async function synchroniser(stock, fetchFn = fetch, maintenant = Date.now()) {
  if (!stock.jeton) return { stock, erreur: "Aucun compte : rejoignez-le d'abord depuis l'onglet Notes." };
  try {
    const recus = await L.echanger(stock.objets, stock.jeton, fetchFn);
    const objets = L.purgerLesTombes(L.fusionner(stock.objets, Object.values(recus)), maintenant, stock.derniere);
    const neuf = { ...stock, objets, derniere: maintenant };
    sauver(neuf);
    return { stock: neuf };
  } catch (e) {
    const objets = e?.fusion ? L.fusionner(stock.objets, Object.values(e.fusion)) : stock.objets;
    const neuf = { ...stock, objets };
    if (e?.fusion) sauver(neuf);
    return { stock: neuf, erreur: ERREURS[e?.message] ?? ERREURS.reponse };
  }
}

/**
 * Télécharge le fichier d'un livre : un Blob, vérifié (taille annoncée, puis SHA-256 de ce qui est reçu quand le navigateur sait
 * le calculer). Lève `Error` avec un message à montrer.
 */
export async function telechargerLeLivre(sha, jeton, fetchFn = fetch) {
  let r;
  try {
    r = await fetchFn("/v1/livres/fichier/" + sha, { headers: { Authorization: "Bearer " + jeton } });
  } catch {
    throw new Error(ERREURS.reseau);
  }
  if (r.status === 404) throw new Error("Ce livre n'a pas été envoyé au serveur : envoyez-le depuis l'applet Lecteur du PC.");
  if (r.status === 401) throw new Error(ERREURS.jeton);
  if (!r.ok) throw new Error(ERREURS.reponse);
  const annonce = Number(r.headers.get("Content-Length") ?? 0);
  if (annonce > L.TAILLE_MAX) throw new Error("Fichier trop gros.");
  const blob = await r.blob();
  if (blob.size > L.TAILLE_MAX) throw new Error("Fichier trop gros.");
  const sub = globalThis.crypto?.subtle;
  if (sub) {
    const hash = Array.from(new Uint8Array(await sub.digest("SHA-256", await blob.arrayBuffer())), (b) => b.toString(16).padStart(2, "0")).join("");
    if (hash !== sha) throw new Error("Le fichier reçu n'est pas celui attendu.");
  }
  return blob;
}
