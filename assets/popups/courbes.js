// Le dessin des courbes, commun à la calculatrice et aux équations. Rust échantillonne ; ici on DESSINE, on déplace, on
// zoome, et on redemande un tracé quand la fenêtre de x change.
// Fond : « Auto » (celui du thème) ou l'une de NUANCES, du blanc (0) au noir (11) ; l'encre et les couleurs suivent.
// options : options.choix (où poser les pastilles), options.surFond(n) (n : -1 = Auto), visible(), rang(k) → couleur de la courbe k, largeurDefaut(), surGeste(), redemander(delaiMs).
(function (racine) {
  const NUANCES = [255, 232, 209, 185, 162, 139, 116, 93, 70, 46, 23, 0];
  // Courbes lisibles sur un fond clair, puis sur un fond foncé (la pastille des champs reprend les mêmes).
  const SUR_CLAIR = ["#1f4fd8", "#b35900", "#0f7a3d", "#c2185b", "#6a1fb0", "#7a6a00"];
  const SUR_FONCE = ["#8ab4ff", "#ffb347", "#6ee7a0", "#ff8ab0", "#c9a6ff", "#e8e06a"];

  const SUR_GRIS = ["#06205e", "#4a2000", "#00351a", "#5c0029", "#2e0056", "#2f2a00"];

  function creer(toile, options) {
  let fond = -1;
  let fixe = false;   // repère saisi à la main : les valeurs ne recadrent plus jusqu'à « Recentrer »
  const champsRepere = {};
  let brouillon = false;   // saisie encore incomplète (x min > x max en attendant x max) : on n'y touche pas
  const BORNES = { xmin: "x min", xmax: "x max", ymin: "y min", ymax: "y max" };
  // Les champs suivent la vue, sauf celui qu'on est en train de remplir.
  function afficherRepere() {
    if (brouillon) return;
    for (const [cle, champ] of Object.entries(champsRepere)) {
      if (champ !== document.activeElement) champ.value = String(Number(vue[cle].toPrecision(6))).replace(".", ",");
    }
  }
  const vue = { xmin: -10, xmax: 10, ymin: -6, ymax: 6 };
  let trace = null;

  function couleurs() {
    if (fond >= 0) {
      const clair = NUANCES[fond] >= 110;
      return { fg: clair ? "0, 0, 0" : "255, 255, 255", courbes: !clair ? SUR_FONCE : NUANCES[fond] < 200 ? SUR_GRIS : SUR_CLAIR };
    }
    const style = getComputedStyle(document.documentElement);
    const lire = (nom, defaut) => (style.getPropertyValue(nom).trim() || defaut);
    const accent = lire("--popup-accent-solid-rgb", "120, 160, 255");
    return { fg: lire("--popup-fg-rgb", "255, 255, 255"), courbes: [`rgb(${accent})`, "#ffb347", "#6ee7a0", "#f0709a", "#b48cf5", "#e8e06a"] };
  }

  // Un pas « rond » (1, 2, 5 × 10ⁿ) pour une graduation.
  function pasRond(etendue, cibles) {
    const brut = etendue / cibles;
    const puissance = Math.pow(10, Math.floor(Math.log10(brut)));
    const m = brut / puissance;
    return (m < 1.5 ? 1 : m < 3.5 ? 2 : m < 7.5 ? 5 : 10) * puissance;
  }

  function nombreCourt(v) {
    if (Math.abs(v) < 1e-12) return "0";
    const t = Math.abs(v) >= 1e6 || Math.abs(v) < 1e-4 ? v.toExponential(1) : String(Number(v.toPrecision(6)));
    return t.replace(".", ",");
  }

  function dessiner() {
    afficherRepere();
    if (!options.visible()) return;
    const W = toile.clientWidth;
    const H = toile.clientHeight;
    if (!W || !H) return;
    // ⚠️ `zoom` du corps : la taille VISUELLE (rect) n'est pas la taille de mise en page.
    const rect = toile.getBoundingClientRect();
    const f = (rect.width * (window.devicePixelRatio || 1)) / W;
    toile.width = Math.max(1, Math.round(W * f));
    toile.height = Math.max(1, Math.round(H * f));
    const c = toile.getContext("2d");
    c.setTransform(f, 0, 0, f, 0, 0);
    c.clearRect(0, 0, W, H);
    if (fond >= 0) {
      c.fillStyle = `rgb(${NUANCES[fond]}, ${NUANCES[fond]}, ${NUANCES[fond]})`;
      c.fillRect(0, 0, W, H);
    }
    const { fg, courbes } = couleurs();
    const sx = (x) => ((x - vue.xmin) / (vue.xmax - vue.xmin)) * W;
    const sy = (y) => H - ((y - vue.ymin) / (vue.ymax - vue.ymin)) * H;

    c.font = "11px sans-serif";
    c.lineWidth = 1;
    const pasX = pasRond(vue.xmax - vue.xmin, 8);
    const pasY = pasRond(vue.ymax - vue.ymin, 6);
    const axeX = Math.min(Math.max(sy(0), 0), H);
    const axeY = Math.min(Math.max(sx(0), 0), W);
    for (let x = Math.ceil(vue.xmin / pasX) * pasX; x <= vue.xmax; x += pasX) {
      const px = Math.round(sx(x)) + 0.5;
      c.strokeStyle = `rgba(${fg}, 0.10)`;
      c.beginPath(); c.moveTo(px, 0); c.lineTo(px, H); c.stroke();
      if (Math.abs(x) > pasX / 2 && px > 18 && px < W - 18) {
        c.fillStyle = `rgba(${fg}, 0.6)`;
        c.textAlign = "center";
        c.fillText(nombreCourt(x), px, axeX + 13 > H - 3 ? axeX - 5 : axeX + 13);
      }
    }
    for (let y = Math.ceil(vue.ymin / pasY) * pasY; y <= vue.ymax; y += pasY) {
      const py = Math.round(sy(y)) + 0.5;
      c.strokeStyle = `rgba(${fg}, 0.10)`;
      c.beginPath(); c.moveTo(0, py); c.lineTo(W, py); c.stroke();
      if (Math.abs(y) > pasY / 2 && py > 12 && py < H - 4) {
        c.fillStyle = `rgba(${fg}, 0.6)`;
        c.textAlign = axeY > W - 40 ? "right" : "left";
        c.fillText(nombreCourt(y), axeY > W - 40 ? axeY - 4 : axeY + 4, py - 3);
      }
    }
    c.strokeStyle = `rgba(${fg}, 0.45)`;
    c.beginPath(); c.moveTo(0, Math.round(axeX) + 0.5); c.lineTo(W, Math.round(axeX) + 0.5); c.stroke();
    c.beginPath(); c.moveTo(Math.round(axeY) + 0.5, 0); c.lineTo(Math.round(axeY) + 0.5, H); c.stroke();

    if (!trace) return;
    c.lineWidth = 2;
    c.lineJoin = "round";
    trace.courbes.forEach((courbe, k) => {
      const n = courbe.y.length;
      if (n < 2) return;
      c.strokeStyle = courbes[options.rang(k) % courbes.length];
      c.beginPath();
      // Les ASYMPTOTES (tan, 1/x) viennent de Rust (`poles`, repérés par bisection : un vrai pôle,
      // pas une pente raide ni un zéro) : la branche file jusqu'au bord, la suivante en repart.
      const poles = new Set(courbe.poles || []);
      const BORD = 6;
      let stylo = false;
      let yAvant = 0;
      let pxAvant = 0;
      let pendantPole = false;
      for (let i = 0; i < n; i++) {
        const y = courbe.y[i];
        if (y === null) { if (!poles.has(i - 1)) { stylo = false; } else { pendantPole = true; } continue; }
        const px = sx(courbe.x[i]);
        const py = Math.max(-BORD * 4, Math.min(H + BORD * 4, sy(y)));
        if (stylo && (poles.has(i - 1) || (pendantPole && poles.has(i - 2)))) {
          // Le signe de y avant le pôle donne le bord vers lequel la branche s'enfuit.
          const monte = yAvant > 0;
          const milieu = (pxAvant + px) / 2;
          c.lineTo(milieu, monte ? -BORD : H + BORD);
          c.moveTo(milieu, monte ? H + BORD : -BORD);
          c.lineTo(px, py);
        } else if (stylo) {
          c.lineTo(px, py);
        } else {
          c.moveTo(px, py);
        }
        pendantPole = false;
        stylo = true;
        pxAvant = px;
        yAvant = y;
      }
      c.stroke();
    });
  }

  // L'échelle verticale s'ajuste sur les valeurs reçues (les 3 % extrêmes écartés :
  // `1/x` ne doit pas écraser le reste).
  function ajusterEchelleY() {
    // Un intervalle par courbe (3 % extrêmes écartés), puis l'union de ceux qui ne sont pas
    // 20 fois plus étendus que l'étendue MÉDIANE : `x^2/50` ne doit pas écraser `sin(x)`.
    const intervalles = [];
    for (const courbe of trace.courbes) {
      // Chaque point pèse la LARGEUR qu'il couvre : l'échantillonnage resserre les points près d'une asymptote, et les
      // compter un par un faisait monter l'échelle de `1/x` à ±200.
      const n = courbe.y.length;
      const pesees = courbe.y
        .map((y, i) => ({ y, poids: (courbe.x[Math.min(i + 1, n - 1)] - courbe.x[Math.max(i - 1, 0)]) / 2 }))
        .filter((p) => p.y !== null)
        .sort((a, b) => a.y - b.y);
      if (!pesees.length) continue;
      const total = pesees.reduce((somme, p) => somme + p.poids, 0);
      const quantile = (part) => {
        let cumul = 0;
        for (const p of pesees) { cumul += p.poids; if (cumul >= total * part) return p.y; }
        return pesees[pesees.length - 1].y;
      };
      const bas = quantile(0.03);
      const haut = quantile(0.97);
      intervalles.push([bas, haut > bas ? haut : bas + 1]);
    }
    if (!intervalles.length) return;
    const etendues = intervalles.map(([b, h]) => h - b).sort((a, b) => a - b);
    const mediane = etendues[Math.floor((etendues.length - 1) / 2)];
    const retenus = intervalles.filter(([b, h]) => h - b <= mediane * 20);
    let bas = Math.min(...retenus.map(([b]) => b));
    let haut = Math.max(...retenus.map(([, h]) => h));
    const marge = (haut - bas) * 0.15;
    vue.ymin = bas - marge;
    vue.ymax = haut + marge;
  }

  function positionDansLaToile(e) {
    const rect = toile.getBoundingClientRect();
    return [((e.clientX - rect.left) * toile.clientWidth) / rect.width, ((e.clientY - rect.top) * toile.clientHeight) / rect.height];
  }

  let saisie = null;
  toile.addEventListener("pointerdown", (e) => {
    toile.setPointerCapture(e.pointerId);
    toile.classList.add("saisie");
    const [px, py] = positionDansLaToile(e);
    saisie = { px, py };
  });
  toile.addEventListener("pointermove", (e) => {
    if (!saisie) return;
    const [px, py] = positionDansLaToile(e);
    const W = toile.clientWidth;
    const H = toile.clientHeight;
    const dx = ((px - saisie.px) / W) * (vue.xmax - vue.xmin);
    const dy = ((py - saisie.py) / H) * (vue.ymax - vue.ymin);
    vue.xmin -= dx; vue.xmax -= dx;
    vue.ymin += dy; vue.ymax += dy;
    saisie = { px, py };
    options.surGeste();
    dessiner();
  });
  const finDeSaisie = () => {
    if (!saisie) return;
    saisie = null;
    toile.classList.remove("saisie");
    options.redemander(0);
  };
  toile.addEventListener("pointerup", finDeSaisie);
  toile.addEventListener("pointercancel", finDeSaisie);
  toile.addEventListener("wheel", (e) => {
    e.preventDefault();
    const [px, py] = positionDansLaToile(e);
    const facteur = Math.exp(Math.max(-200, Math.min(200, e.deltaY)) * 0.0015);
    const x = vue.xmin + (px / toile.clientWidth) * (vue.xmax - vue.xmin);
    const y = vue.ymax - (py / toile.clientHeight) * (vue.ymax - vue.ymin);
    // Bornes du zoom : au-delà de ~10 fois la fenêtre par défaut, 601 points échantillonnent
    // une courbe périodique en bouillie (tan(x) sur ±100000°) ; en deçà, les flottants s'écrasent.
    const largeurDefaut = options.largeurDefaut();
    const largeur = (vue.xmax - vue.xmin) * facteur;
    if ((facteur > 1 && largeur > largeurDefaut * 10) || (facteur < 1 && largeur < largeurDefaut * 1e-9)) return;
    const hauteur = (vue.ymax - vue.ymin) * facteur;
    if ((facteur > 1 && hauteur > 1e9) || (facteur < 1 && hauteur < 1e-12)) return;
    vue.xmin = x - (x - vue.xmin) * facteur; vue.xmax = x + (vue.xmax - x) * facteur;
    vue.ymin = y - (y - vue.ymin) * facteur; vue.ymax = y + (vue.ymax - y) * facteur;
    options.surGeste();
    dessiner();
    options.redemander(150);
  }, { passive: false });

  // Montre `t` ({ courbes }) ; `null` ne laisse que le quadrillage.
  function montrer(t, ajuster) {
    trace = t;
    if (trace && ajuster && !fixe) ajusterEchelleY();
    dessiner();
  }
  function choisirFond(n) {
    fond = Number.isInteger(n) && n >= 0 && n < NUANCES.length ? n : -1;
    for (const b of options.choix.querySelectorAll("button")) b.classList.toggle("actif", Number(b.dataset.fond) === fond);
    if (options.surCouleurs) options.surCouleurs();
    dessiner();
  }
  // Les pastilles : « Auto » puis les douze nuances.
  options.choix.classList.add("fonds-graphe");
  for (const n of [-1, ...NUANCES.keys()]) {
    const b = document.createElement("button");
    b.type = "button";
    b.dataset.fond = n;
    if (n < 0) b.textContent = "Auto";
    else {
      b.className = "nuance";
      b.style.background = `rgb(${NUANCES[n]}, ${NUANCES[n]}, ${NUANCES[n]})`;
      b.title = n === 0 ? "Fond blanc" : n === NUANCES.length - 1 ? "Fond noir" : `Gris ${n} sur ${NUANCES.length - 1}`;
    }
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => { choisirFond(n); options.surFond(n); });
    options.choix.appendChild(b);
  }
  choisirFond(-1);

  // Applique les quatre champs d'un coup ; une valeur illisible ou un intervalle vide ne change rien.
  function appliquerRepere() {
    const v = {};
    for (const [cle, champ] of Object.entries(champsRepere)) {
      const texte = champ.value.trim().replace(",", ".").replace("−", "-");
      v[cle] = texte === "" ? NaN : Number(texte);
    }
    const valide = Object.values(v).every((n) => Number.isFinite(n) && Math.abs(n) <= 1e12) && v.xmax - v.xmin >= 1e-9 && v.ymax - v.ymin >= 1e-9;
    for (const champ of Object.values(champsRepere)) champ.classList.toggle("invalide", !valide);
    brouillon = !valide;
    if (!valide) return false;
    if (Object.entries(v).every(([cle, n]) => Number(vue[cle].toPrecision(6)) === n)) return true;
    Object.assign(vue, v);
    fixe = true;
    options.surGeste();
    dessiner();
    options.redemander(0);
    return true;
  }
  function oublierLeBrouillon() {
    brouillon = false;
    for (const champ of Object.values(champsRepere)) champ.classList.remove("invalide");
    afficherRepere();
  }
  // Passer d'un champ à l'autre garde la saisie ; sortir du groupe l'abandonne.
  options.repere.addEventListener("focusout", (e) => { if (!options.repere.contains(e.relatedTarget)) oublierLeBrouillon(); });
  options.repere.classList.add("repere-graphe");
  for (const [cle, nom] of Object.entries(BORNES)) {
    const etiquette = document.createElement("label");
    etiquette.textContent = nom;
    const champ = document.createElement("input");
    champ.type = "text";
    champ.dataset.borne = cle;
    champ.spellcheck = false;
    champ.addEventListener("change", appliquerRepere);
    champ.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter") { e.preventDefault(); if (appliquerRepere()) champ.blur(); }
    });
    champsRepere[cle] = champ;
    etiquette.appendChild(champ);
    options.repere.appendChild(etiquette);
  }
  // Zone de dessin CARRÉE : la feuille de style la taille sur le plus petit côté de son cadre.
  const carre = document.createElement("button");
  carre.type = "button";
  carre.textContent = "Carré";
  carre.className = "bouton-carre";
  function choisirCarre(oui) {
    toile.parentElement.classList.toggle("carre", oui === true);
    carre.classList.toggle("actif", oui === true);
    dessiner();
  }
  carre.addEventListener("mousedown", (e) => e.preventDefault());
  carre.addEventListener("click", () => { const oui = !carre.classList.contains("actif"); choisirCarre(oui); options.surCarre(oui); });
  options.repere.appendChild(carre);
  const capturer = document.createElement("button");
  capturer.type = "button";
  capturer.textContent = "Capture de zone";
  capturer.addEventListener("click", () => options.surCapture());
  options.repere.appendChild(capturer);
  afficherRepere();
  new ResizeObserver(() => dessiner()).observe(toile);
  return { vue, couleurs, dessiner, montrer, choisirFond, choisirCarre, fixe: () => fixe, liberer: () => { fixe = false; oublierLeBrouillon(); } };
  }
  racine.NDCourbes = { creer };
})(window);
