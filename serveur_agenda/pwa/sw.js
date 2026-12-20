// Hors ligne : l'appli (ses fichiers) est gardée en cache ; l'échange avec le serveur ne l'est JAMAIS
// (les données de l'agenda vivent dans le stockage de la page, pas ici).
const CACHE = "agenda-v7";
const FICHIERS = ["/", "/app.js", "/agenda.js", "/notes.js", "/notes_ui.js", "/fichiers.js", "/fichiers_ui.js", "/livres.js", "/livres_stock.js", "/livres_ui.js", "/rss.js", "/rss_ui.js", "/lecteur_web.js", "/dom.js", "/style.css", "/manifest.webmanifest", "/icone-192.png", "/icone-512.png"];

self.addEventListener("install", (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => Promise.allSettled(FICHIERS.map((f) => c.add(f)))).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches.keys()
      .then((noms) => Promise.all(noms.filter((n) => n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

// Réseau d'abord (une nouvelle version arrive dès qu'on est en ligne), cache en secours.
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== self.location.origin || url.pathname.startsWith("/v1/")) return;
  e.respondWith(
    fetch(e.request)
      .then((r) => {
        if (r.ok) {
          const copie = r.clone();
          caches.open(CACHE).then((c) => c.put(e.request, copie));
        }
        return r;
      })
      .catch(() => caches.match(e.request, { ignoreSearch: true })),
  );
});
