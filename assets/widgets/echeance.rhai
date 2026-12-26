// nom: Échéance
// intervalle: 600
// barre: bas
//
// Un calcul, sans aucune permission : les jours qui restent avant une date.
// Changez le titre et la date ci-dessous.
fn jours_depuis_zero(a, m, j) {
    if m < 3 { a -= 1; m += 12; }
    365 * a + a / 4 - a / 100 + a / 400 + (153 * (m - 3) + 2) / 5 + j
}

fn widget() {
    let titre = "Noël";
    let cible = jours_depuis_zero(2027, 12, 25);
    let d = date();
    let ici = jours_depuis_zero(
        d.sub_string(0, 4).parse_int(),
        d.sub_string(5, 2).parse_int(),
        d.sub_string(8, 2).parse_int());
    let reste = cible - ici;
    if reste > 0 { `${titre} · J-${reste}` } else if reste == 0 { `${titre} · aujourd'hui` } else { "" }
}
