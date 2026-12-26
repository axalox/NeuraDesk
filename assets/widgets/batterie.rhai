// nom: Batterie
// intervalle: 30
// permissions: systeme
// barre: droite
//
// Une condition : rien n'est affiché sur un PC sans batterie (texte vide),
// et une alerte passe devant sous 20 %.
fn widget() {
    let niveau = batterie();
    if niveau < 0 {
        ""
    } else if niveau < 20 {
        `⚠ Batterie ${niveau} %`
    } else {
        `Batterie ${niveau} %`
    }
}
