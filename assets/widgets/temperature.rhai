// nom: Température
// intervalle: 900
// permissions: net:api.open-meteo.com
// barre: gauche
//
// Le réseau : l'hôte doit être déclaré ci-dessus, en https, sans redirection.
// Open-Meteo ne demande pas de clé. Changez la ville et ses coordonnées.
fn widget() {
    let ville = "Paris";
    let adresse = "https://api.open-meteo.com/v1/forecast?latitude=48.85&longitude=2.35&current=temperature_2m";
    let reponse = parse_json(fetch(adresse));
    let degres = reponse.current.temperature_2m;
    `${ville} · ${degres} °C`
}
