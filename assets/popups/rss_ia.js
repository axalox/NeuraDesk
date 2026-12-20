// Les RÉSUMÉS de l'applet « Flux RSS » (voir rss.html, src/win32/cef_rss.rs, rss_ia.rs, rss_resume.rs).
// Chargé AVANT le script de la page : il s'appuie sur ses globales (go, h, $, etat, courant) APPELÉES plus tard.
//
// ⛔ Le texte d'un résumé est montré par `textContent` : jamais interprété comme du HTML (un modèle peut recopier du code
// d'un article piégé). ⚠️ Un petit modèle (1,5 milliard de paramètres) se trompe parfois : l'interface le dit.

let attenteIa = false;

function octetsLisibles(n) {
  if (!n) return "0 Mo";
  return n >= 1073741824 ? (n / 1073741824).toFixed(2).replace(".", ",") + " Go" : Math.round(n / 1048576) + " Mo";
}

function iaInstallee() { return etat.ia && etat.ia.etat === "installe"; }

// Un résumé d'article : mode "rapide" (instantané, extraits) ou "ia" (modèle local).
function resumerArticle(mode) {
  if (!courant) return;
  if (mode === "ia" && !iaInstallee()) { window.rss.message("L'IA locale n'est pas installée : Réglages ▸ Résumés par IA."); return; }
  go("resumer", courant.id, mode);
}
function resumerListe(mode) {
  if (mode === "ia" && !iaInstallee()) { window.rss.message("L'IA locale n'est pas installée : Réglages ▸ Résumés par IA."); return; }
  go("resumer-liste", mode);
}

function boiteDeResume(zone, titre, texte, avertissement, fermer) {
  zone.textContent = "";
  zone.classList.remove("cache");
  zone.append(
    h("div", { style: "display:flex;align-items:center;gap:6px;margin-bottom:4px" },
      h("b", { texte: titre }), h("span", { style: "flex:1" }),
      h("button", { classe: "nu", texte: "Copier", onclick: () => copierTexte(texte) }),
      h("button", { classe: "nu", texte: "×", title: "Masquer", onclick: fermer })),
    h("div", { style: "white-space:pre-wrap;line-height:1.5", texte }),
    avertissement ? h("div", { style: "font-size:11px;opacity:.65;margin-top:4px", texte: avertissement }) : "");
}

const MISE_EN_GARDE_IA = "Résumé écrit par un petit modèle local : il peut se tromper, vérifiez dans l'article.";

// Ce que Rust renvoie : { id, liste, mode, texte | erreur | attente }.
function recevoirSynthese(p) {
  const zone = p.liste ? $("digest") : $("synthese");
  if (!p.liste && (!courant || p.id !== courant.id)) return;     // l'utilisateur est passé à un autre article
  if (p.attente) {
    zone.classList.remove("cache");
    zone.textContent = "Résumé par l'IA en cours… (quelques secondes à une minute sur processeur)";
    return;
  }
  if (p.erreur) {
    zone.classList.remove("cache");
    zone.textContent = "";
    zone.append(h("div", { texte: p.erreur }), h("button", { classe: "nu", texte: "Masquer", onclick: () => zone.classList.add("cache") }));
    return;
  }
  const titre = (p.liste ? "Résumé de la liste" : "Résumé") + (p.mode === "ia" ? " (IA locale)" : " (rapide : phrases clés)");
  boiteDeResume(zone, titre, p.texte, p.mode === "ia" ? MISE_EN_GARDE_IA : "", () => zone.classList.add("cache"));
  if (!p.liste && p.mode === "ia") courant.synthese = p.texte;
}

// L'article vient de s'ouvrir : on montre le dernier résumé IA gardé, s'il y en a un.
function montrerLaSyntheseGardee(a) {
  const zone = $("synthese");
  if (a.synthese) boiteDeResume(zone, "Résumé (IA locale)", a.synthese, MISE_EN_GARDE_IA, () => zone.classList.add("cache"));
  else { zone.classList.add("cache"); zone.textContent = ""; }
}

// ───────────── réglages : « Résumés par IA » ─────────────
function sectionIa(r) {
  const ia = etat.ia || { etat: "absent" };
  const l = (...e) => h("div", { classe: "l" }, ...e);
  const corps = [h("h3", { texte: "Résumés par IA", style: "margin:14px 0 6px" })];
  corps.push(h("div", { style: "font-size:12px;opacity:.8;margin-bottom:8px",
    texte: "Un petit modèle de langage tourne sur votre processeur (rien ne sort de l'ordinateur). Il se télécharge à votre demande : " +
      "llama.cpp (28 Mo, licence MIT) puis le modèle " + (etat.ia ? etat.ia.modele : "") + " (" + octetsLisibles(etat.ia ? etat.ia.octets : 0) + ", licence Apache-2.0). " +
      "« Résumé rapide » (phrases clés) marche sans rien installer." }));
  if (ia.etat === "installe") {
    corps.push(l(h("label", { texte: "État" }), h("span", { texte: "Installée et prête." }),
      h("button", { texte: "Désinstaller", title: "Supprime le serveur et le modèle du disque", onclick: () => go("ia-desinstaller") })));
    corps.push(l(h("label", { texte: "Langue des résumés" }), h("span", { classe: "groupe" },
      [["fr", "Français"], ["en", "English"], ["auto", "Celle de l'article"]].map(([v, t]) =>
        h("button", { classe: r.langueResume === v ? "actif" : "", texte: t, onclick: () => enregistrerLesReglages({ ...r, langueResume: v }) })))));
  } else if (ia.etat === "installation") {
    const d = ia.detail || {};
    const pc = d.total ? Math.min(100, Math.round(100 * d.recu / d.total)) : null;
    const nom = d.etape === "modèle" ? "Téléchargement du modèle" : d.etape === "extraction" ? "Extraction" : "Téléchargement du serveur";
    corps.push(l(h("label", { texte: "Installation" }), h("span", { texte: nom + (pc != null ? " : " + pc + " % (" + octetsLisibles(d.recu) + ")" : "…") }),
      h("button", { texte: "Annuler", onclick: () => go("ia-annuler") })));
    if (pc != null) corps.push(h("progress", { max: "100", value: String(pc), style: "width:100%" }));
  } else {
    if (ia.etat === "echec") corps.push(h("div", { style: "color:#f0a030;margin-bottom:6px", texte: "L'installation a échoué : " + ((ia.detail && ia.detail.erreur) || "erreur inconnue") }));
    corps.push(l(h("label", { texte: "État" }), h("span", { texte: "Non installée." }),
      h("button", { texte: "Installer (≈ " + octetsLisibles((etat.ia ? etat.ia.octets : 0) + 28000000) + ")", onclick: () => go("ia-installer") })));
  }
  return corps;
}
