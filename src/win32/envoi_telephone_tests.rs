use super::*;

const ICI: Ipv4Addr = Ipv4Addr::LOCALHOST;

fn fichier(nom: &str, octets: &[u8]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nd-envoi-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(nom);
    std::fs::write(&p, octets).unwrap();
    p
}

fn demander(partage: &Partage, methode: &str, chemin: &str) -> (String, Vec<u8>) {
    let adresse = partage.url.trim_start_matches("http://").split('/').next().unwrap();
    let mut flux = TcpStream::connect(adresse).unwrap();
    write!(flux, "{methode} {chemin} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut recu = Vec::new();
    flux.read_to_end(&mut recu).unwrap();
    let coupe = recu.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    (String::from_utf8_lossy(&recu[..coupe]).into_owned(), recu.split_off(coupe))
}

fn attendre(mut vrai: impl FnMut() -> bool) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        vrai()
    })
}

#[test]
fn le_bon_jeton_donne_le_fichier_entier_sous_son_vrai_nom() {
    let octets: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    let partage = lancer(ICI, &fichier("été 2026.bin", &octets), DUREE).unwrap();
    let chemin = format!("/{}", partage.jeton);
    assert!(partage.url.ends_with(&chemin) && partage.jeton.len() == 32 && partage.svg.contains("<svg"));
    let (entetes, corps) = demander(&partage, "GET", &chemin);
    assert!(entetes.starts_with("HTTP/1.1 200"), "{entetes}");
    assert!(entetes.contains("filename*=UTF-8''%C3%A9t%C3%A9%202026.bin"), "{entetes}");
    assert!(corps == octets);
    assert!(attendre(|| partage.envois() == 1));
    let (entetes, corps) = demander(&partage, "HEAD", &chemin);
    assert!(entetes.contains("Content-Length: 5000000") && corps.is_empty());
    assert_eq!(partage.envois(), 1);
    partage.arret.store(true, Ordering::Relaxed);
}

#[test]
fn tout_le_reste_est_refuse() {
    let partage = lancer(ICI, &fichier("secret.txt", b"secret"), DUREE).unwrap();
    let faux = format!("/{}", "0".repeat(32));
    let remonte = format!("/{}/../secret.txt", partage.jeton);
    for chemin in ["/", "/secret.txt", "/../secret.txt", &faux, &remonte] {
        let (entetes, corps) = demander(&partage, "GET", chemin);
        assert!(entetes.starts_with("HTTP/1.1 404") && corps.is_empty(), "{chemin} : {entetes}");
    }
    assert!(demander(&partage, "POST", &format!("/{}", partage.jeton)).0.starts_with("HTTP/1.1 405"));
    assert!(lancer(ICI, &std::env::temp_dir(), DUREE).is_err(), "un dossier ne se partage pas");
    partage.arret.store(true, Ordering::Relaxed);
}

#[test]
fn le_partage_expire_et_s_arrete() {
    let source = fichier("a.txt", b"a");
    let expire = lancer(ICI, &source, Duration::ZERO).unwrap();
    let arrete = lancer(ICI, &source, DUREE).unwrap();
    assert_eq!((expire.minutes(), arrete.minutes()), (0, 10));
    arrete.arret.store(true, Ordering::Relaxed);
    for partage in [expire, arrete] {
        let adresse = partage.url.trim_start_matches("http://").split('/').next().unwrap().to_string();
        assert!(attendre(|| TcpStream::connect(&adresse).is_err()), "l'écoute reste ouverte");
    }
}

#[test]
fn un_nom_ne_peut_pas_ajouter_d_en_tete() {
    let d = disposition("a\r\nSet-Cookie: x\".txt");
    assert!(!d.contains('\r') && !d.contains('\n'), "{d}");
    assert!(d.contains("filename=\"a__Set-Cookie: x_.txt\""), "{d}");
}

#[test]
fn un_envoi_en_cours_reste_visible_et_arretable_apres_expiration() {
    let partage = lancer(ICI, &fichier("long.bin", b"x"), Duration::ZERO).unwrap();
    assert!(!partage.visible());
    partage.envoyes.store(1, Ordering::SeqCst);
    assert!(partage.visible(), "le bouton Arrêter doit rester");
    partage.arret.store(true, Ordering::Relaxed);
    assert!(!partage.visible());
}

#[test]
fn le_fichier_choisi_est_servi_meme_si_le_nom_designe_ensuite_autre_chose() {
    let source = fichier("choisi.txt", b"le bon");
    let partage = lancer(ICI, &source, DUREE).unwrap();
    std::fs::rename(&source, source.with_extension("ancien")).unwrap();
    std::fs::write(&source, b"un autre").unwrap();
    let (_, corps) = demander(&partage, "GET", &format!("/{}", partage.jeton));
    assert_eq!(corps, b"le bon");
    partage.arret.store(true, Ordering::Relaxed);
}

#[test]
fn un_seul_appareil_ne_prend_pas_toutes_les_places() {
    let mut places = Places::default();
    let (a, b): (IpAddr, IpAddr) = ("100.64.0.1".parse().unwrap(), "100.64.0.2".parse().unwrap());
    assert!((0..PAR_APPAREIL).all(|_| places.prendre(a)));
    assert!(!places.prendre(a) && places.prendre(b));
    places.rendre(a);
    assert!(places.prendre(a));
}

#[test]
fn un_jeton_de_zeros_est_refuse() {
    assert!(!jeton_tire(&"0".repeat(32)) && jeton_tire(&agenda_partage::nouvel_id()));
}
