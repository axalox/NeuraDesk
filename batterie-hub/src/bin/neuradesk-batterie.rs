//! `neuradesk-batterie` : UN relevé de tous les appareils sans fil que les pilotes de BatteryHub
//! savent lire, écrit en JSON (un tableau) sur la sortie standard, puis sortie. Pas de fenêtre,
//! rien n'est écrit sur disque (pas d'historique, pas de réglages ; le journal `bh2.log` n'existe
//! que si la variable BH_DEBUG est posée). ⚠️ Côté appareils, ce sont les pilotes de l'amont qui
//! décident : la plupart ne font que LIRE, mais quelques-uns envoient une commande de mode pour
//! obtenir le niveau (le README amont cite le dongle BlackShark V2 Pro pour PlayStation, remis
//! en mode local après la lecture).
//!
//! Pourquoi un EXÉCUTABLE à part et pas un module de NeuraDesk : plus de 250 pilotes écrits pour
//! du matériel qu'on ne possède pas. Si l'un d'eux panique (le profil `release` est en
//! `panic = "abort"`), seul ce processus meurt ; NeuraDesk lit une sortie vide et réessaie à la
//! minute suivante. L'édition 2024 de l'amont, les états statiques (écoute BLE) et
//! l'initialisation COM/WinRT restent aussi enfermés ici.
//!
//! Sortie : `[{"key":…,"name":…,"via":…,"kind":…,"percent":47,"charging":false,"full":false,
//! "asleep":false,"connected":true,"level":""}]` — `percent` vaut -1 quand le niveau est inconnu
//! à cet instant.
#![cfg(windows)]

use std::io::Write;

use batteryhub::{DeviceStatus, poll_all_devices};

fn echapper(texte: &str, sortie: &mut String) {
    for c in texte.chars() {
        match c {
            '"' => sortie.push_str("\\\""),
            '\\' => sortie.push_str("\\\\"),
            '\n' => sortie.push_str("\\n"),
            '\r' => sortie.push_str("\\r"),
            '\t' => sortie.push_str("\\t"),
            c if (c as u32) < 0x20 => sortie.push_str(&format_u(c as u32)),
            c => sortie.push(c),
        }
    }
}

fn format_u(code: u32) -> String {
    let mut s = String::from("\\u");
    for decalage in [12u32, 8, 4, 0] {
        s.push(char::from_digit((code >> decalage) & 0xF, 16).unwrap_or('0'));
    }
    s
}

fn champ_texte(sortie: &mut String, nom: &str, valeur: &str) {
    sortie.push('"');
    sortie.push_str(nom);
    sortie.push_str("\":\"");
    echapper(valeur, sortie);
    sortie.push_str("\",");
}

fn champ_brut(sortie: &mut String, nom: &str, valeur: &str) {
    sortie.push('"');
    sortie.push_str(nom);
    sortie.push_str("\":");
    sortie.push_str(valeur);
    sortie.push(',');
}

fn vers_json(appareils: &[DeviceStatus]) -> String {
    let mut sortie = String::from("[");
    for (i, a) in appareils.iter().enumerate() {
        if i > 0 {
            sortie.push(',');
        }
        sortie.push('{');
        champ_texte(&mut sortie, "key", &a.key);
        champ_texte(&mut sortie, "name", &a.name);
        champ_texte(&mut sortie, "via", &a.via);
        champ_texte(&mut sortie, "kind", a.kind.label_en());
        champ_brut(&mut sortie, "percent", &a.percent.to_string());
        champ_brut(&mut sortie, "charging", &a.charging.to_string());
        champ_brut(&mut sortie, "full", &a.full.to_string());
        champ_brut(&mut sortie, "asleep", &a.asleep.to_string());
        champ_brut(&mut sortie, "connected", &a.connected.to_string());
        champ_texte(&mut sortie, "level", &a.level_text);
        sortie.pop(); // la dernière virgule
        sortie.push('}');
    }
    sortie.push_str("]\n");
    sortie
}

fn main() {
    // Les textes restent en anglais quelle que soit la langue de Windows : c'est NeuraDesk qui traduit.
    batteryhub::i18n::set_language("en");
    let texte = vers_json(&poll_all_devices());
    let mut sortie = std::io::stdout().lock();
    let _ = sortie.write_all(texte.as_bytes());
    let _ = sortie.flush();
}
