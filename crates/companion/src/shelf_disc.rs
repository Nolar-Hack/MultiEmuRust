//! Les noms que les jeux de rôle de la PlayStation gardent dans des fichiers du disque,
//! donc dans la langue du disque.

use crate::rpg::{OWN, Read as Look};
use std::io::Read;

pub type File<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Le numéro imprimé sur le disque, comme `SCUS_941.63` : il dit le jeu et son édition.
pub fn serial(file: File) -> Vec<u8> {
    let Some(t) = file("SYSTEM.CNF") else { return vec![] };
    let t = String::from_utf8_lossy(&t).to_uppercase();
    let line = t.lines().find(|l| l.trim_start().starts_with("BOOT")).unwrap_or("");
    line.rsplit(['\\', ':', '/', '=']).next().unwrap_or("").split(';').next().unwrap_or("").trim().into()
}

fn two(b: &[u8], a: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(a..a + 2)?.try_into().ok()?) as usize)
}

/// Lettres de Final Fantasy VII : celles de l'ASCII décalées de 32, puis les accents des vieux Mac.
fn seven(b: &[u8], at: usize) -> String {
    const ACCENTS: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü♥°¢£ß";
    let (mut raw, mut i) = (vec![], at);
    while let Some(&c) = b.get(i).filter(|c| **c != 0xFF && raw.len() < 200) {
        if c == 0xF9 {
            // Un morceau déjà écrit plus haut : longueur et recul dans le même octet.
            let v = b.get(i + 1).copied().unwrap_or(0) as usize;
            let from = i.saturating_sub(1 + (v & 0x3F));
            raw.extend(b.iter().skip(from).take((v >> 6) * 2 + 4).take_while(|c| **c != 0xFF));
            i += 2;
        } else {
            // Les codes de couleur portent un second octet.
            if c < 0xE0 { raw.push(c) }
            i += if c >= 0xF8 { 2 } else { 1 };
        }
    }
    raw.iter().filter_map(|c| match c { 0..=0x5F => Some((c + 32) as char), 0x60.. => ACCENTS.chars().nth(*c as usize - 0x60) }).collect::<String>().trim().into()
}

/// Final Fantasy VII : objets, armes, protections et accessoires à la suite, puis les matérias.
pub fn ff7(file: File) -> [Vec<String>; 2] {
    let data = file("INIT/KERNEL.BIN").unwrap_or_default();
    let (mut parts, mut at) = (vec![], 0);
    while let (Some(n), Some(size)) = (two(&data, at), two(&data, at + 2)) {
        let mut out = vec![];
        let Some(part) = data.get(at + 6..at + 6 + n) else { break };
        if n == 0 || flate2::read::GzDecoder::new(part).take(size as u64 + 4096).read_to_end(&mut out).is_err() { break }
        parts.push(out);
        at += 6 + n;
    }
    let list = |first: usize| {
        let mut all = vec![String::new(); OWN];
        for (k, (base, n)) in [(0, 128), (128, 128), (256, 32), (288, 32), (320, 96)].into_iter().enumerate() {
            let Some(p) = parts.get(first + k) else { continue };
            for i in 0..n { if let Some(at) = two(p, i * 2).filter(|a| *a < p.len()) { all[base + i] = seven(p, at) } }
        }
        all
    };
    [list(19), list(11)]
}

/// Final Fantasy VIII garde tous ses textes au même endroit de la mémoire.
const KERNEL: u32 = 0x78E00;

fn word(look: Look, a: u32) -> u32 {
    look(a) as u32 | (look(a + 1) as u32) << 8
}

fn eight(look: Look, mut at: u32) -> String {
    const PAIRS: [&str; 24] = ["in", "e ", "ne", "to", "re", "HP", "l ", "ll", "GF", "nt", "il", "o ", "ef", "on", " w", " r", "wi", "fi", "EC", "s ", "ar", "FE", " S", "ag"];
    let mut t = String::new();
    while t.len() < 60 {
        let c = look(at);
        at += 1;
        match c {
            0 => break,
            0x20 => t.push(' '),
            0x21..=0x2A => t.push((c - 0x21 + b'0') as char),
            0x31 => t.push('+'),
            0x32 => t.push('-'),
            0x3B => t.push('.'),
            0x43 => t.push('\''),
            0x45..=0x5E => t.push((c - 0x45 + b'A') as char),
            0x5F..=0x78 => t.push((c - 0x5F + b'a') as char),
            0xE8.. => t += PAIRS[c as usize - 0xE8],
            _ => {}
        }
    }
    t.trim().into()
}

/// Final Fantasy VIII : objets de combat, autres objets, puis les armes à partir de 256.
pub fn ff8(look: Look) -> Option<Vec<String>> {
    let part = |n: u32| KERNEL + word(look, KERNEL + 4 + n * 4);
    // Le jeu annonce d'abord combien il a de chapitres.
    if word(look, KERNEL) != 56 { return None }
    let mut all = vec![String::new(); OWN];
    for (first, n, list, step, texts) in [(0, 33, 7, 24, 38), (33, 166, 8, 4, 39), (256, 33, 4, 12, 35)] {
        for i in 0..n { all[first + i as usize] = eight(look, part(texts) + word(look, part(list) + i * step)) }
    }
    (all[1].len() > 2).then_some(all)
}

/// Niveau et vie maximale d'un héros de Final Fantasy VIII, que le jeu recalcule sans les garder.
pub fn ff8_grown(look: Look, at: u32) -> (u8, u16, u16) {
    let exp = word(look, at + 4) | word(look, at + 6) << 16;
    let level = (exp / 1000 + 1).min(100);
    let who = KERNEL + word(look, KERNEL + 4 + 6 * 4) + (look(at + 8) as u32).min(10) * 36;
    let [a, b, c, d] = [8, 9, 10, 11].map(|i| look(who + i) as u32);
    let mut hp = level * a + c + word(look, at + 2) + if d > 0 { 10 * level * level / d } else { 0 };
    hp -= if b > 0 { (10 * level * level / b).min(hp) } else { 0 };
    // Une magie attachée à la vie l'augmente selon sa réserve.
    let magic = look(at + 0x5C) as u32;
    if magic != 0 && let Some(slot) = (0..32).map(|i| at + 0x10 + i * 2).find(|s| look(*s) as u32 == magic) {
        hp += look(KERNEL + word(look, KERNEL + 8) + magic * 60 + 0x17) as u32 * look(slot + 1) as u32;
    }
    let more: u32 = (0..4).map(|i| match look(at + 0x54 + i) { 39 => 20, 40 => 40, 41 => 80, _ => 0 }).sum();
    (level.min(99) as u8, word(look, at) as u16, (hp * (100 + more) / 100).min(9999) as u16)
}

/// Final Fantasy IX : les noms des objets se suivent en mémoire, chacun fini par 255.
pub fn ff9(look: Look) -> Option<Vec<String>> {
    // « Hammer », le tout premier : tant qu'il n'est pas là, le jeu n'a rien chargé.
    const FIRST: u32 = 0x6A218;
    if [0x17, 0x30, 0x3C, 0x3C, 0x34, 0x41, 0xFF].iter().enumerate().any(|(i, c)| look(FIRST + i as u32) != *c) { return None }
    let (mut all, mut at) = (Vec::with_capacity(256), FIRST);
    while all.len() < 255 {
        let mut t = String::new();
        loop {
            let c = look(at);
            at += 1;
            match c {
                0xFF => break,
                0..=9 => t.push((c + b'0') as char),
                0x0B => t.push('-'),
                0x0F => t.push(' '),
                0x10..=0x29 => t.push((c - 0x10 + b'A') as char),
                0x30..=0x49 => t.push((c - 0x30 + b'a') as char),
                0x7E => t.push('\''),
                _ => {}
            }
            if t.len() > 40 { return None }
        }
        all.push(t);
    }
    Some(all)
}

/// Un texte ordinaire, fini par zéro.
fn plain(look: Look, at: u32) -> (String, u32) {
    let t: Vec<u8> = (at..at + 40).map(look).take_while(|c| *c != 0).collect();
    let next = at + t.len() as u32 + 1;
    (t.into_iter().filter(|c| (0x20..0x7F).contains(c)).map(char::from).collect::<String>().trim().into(), next)
}

/// Breath of Fire IV : objets, armes, protections et accessoires, 256 noms pour chaque sorte.
pub fn breath4(look: Look) -> Option<Vec<String>> {
    let mut all = vec![String::new(); 1024];
    for (first, mut at, n) in [(0, 0x2190C, 119), (256, 0x21E54, 88), (512, 0x2229C, 69), (768, 0x22666, 86)] {
        for name in &mut all[first..first + n] { (*name, at) = plain(look, at) }
    }
    for i in [256, 512, 768] { all[i].clear() }
    (all[1] == "Healing Herb").then_some(all)
}

/// Legend of Legaia : une table dit où est le nom de chaque objet.
pub fn legaia(look: Look) -> Option<Vec<String>> {
    let all: Vec<_> = (0..256).map(|i| {
        let at = 0x7436C + i * 12;
        let to = word(look, at) | (word(look, at + 2) & 0x1F) << 16;
        if i == 0 || look(at + 3) != 0x80 { String::new() } else { plain(look, to).0 }
    }).collect();
    (all[119] == "Healing Leaf").then_some(all)
}

/// Breath of Fire III : objets, armes, protections et accessoires, 256 noms pour chaque sorte.
pub fn breath3(look: Look) -> Option<Vec<String>> {
    let mut all = vec![String::new(); 1024];
    for (first, at, step, n) in [(0, 0x1C8964, 18, 92), (256, 0x1C90DC, 24, 83), (512, 0x1C98A4, 22, 68), (768, 0x1C9E7C, 20, 64)] {
        // Entre deux mots, le jeu met 255 ; et 0x8E pour l'apostrophe.
        let one = |a: u32| (a..a + 12).map(look).take_while(|c| *c != 0).map(|c| match c { 0xFF => ' ', 0x8E => '\'', 0x20..0x7F => c as char, _ => ' ' }).collect::<String>().trim().to_string();
        for i in 1..n { all[first + i as usize] = one(at + i * step) }
    }
    (all[3] == "Healing Herb" && all[257] == "Dagger").then_some(all)
}

/// Niveau et vie dans Breath of Fire III, où l'on commence dragon, sans niveau.
pub fn breath3_grown(look: Look, at: u32) -> (u8, u16, u16) {
    (look(at + 6), word(look, at + 0x14) as u16, word(look, at + 0x1C) as u16)
}

/// Chrono Cross : matériaux, armes, tenues et accessoires, puis les éléments à partir de 257.
pub fn cross(look: Look) -> Option<Vec<String>> {
    let row = |mut at: u32, n: usize| {
        let mut all = Vec::with_capacity(n);
        while all.len() < n {
            let t: Vec<u8> = (at..at + 40).map(look).take_while(|c| *c != 0).collect();
            at += t.len() as u32 + 1;
            all.push(t.into_iter().filter_map(|c| match c {
                0x20 => Some(' '),
                0x23 => Some('-'),
                0x28..=0x31 => Some((c - 0x28 + b'0') as char),
                0x32..=0x4B => Some((c - 0x32 + b'A') as char),
                0x4C..=0x65 => Some((c - 0x4C + b'a') as char),
                0x73 => Some('\''),
                _ => None,
            }).collect::<String>().trim().to_string());
        }
        all
    };
    let mut all = row(0x57B22, 257);
    all[256].clear();
    all.extend(row(0x5E818, 119));
    (all[1] == "Bone" && all[32] == "Sea Swallow" && all[257] == "AquaBeam").then_some(all)
}

/// Final Fantasy Tactics : les noms des objets se suivent dans le programme des combats.
pub fn tactics(file: File) -> [Vec<String>; 2] {
    const FIRST: usize = 0xFB2C3;
    let Some(b) = file("BATTLE.BIN").filter(|b| b.get(FIRST..FIRST + 8) == Some(&[0xFE, 0x0D, 0x24, 0x2A, 0x2A, 0x28, 0x35, 0xFE])) else { return [vec![], vec![]] };
    let one = |t: &[u8]| {
        let (mut o, mut i) = (String::new(), 0);
        while i < t.len() {
            match t[i] {
                c @ 0..=9 => o.push((c + b'0') as char),
                c @ 0x0A..=0x23 => o.push((c - 0x0A + b'A') as char),
                c @ 0x24..=0x3D => o.push((c - 0x24 + b'a') as char),
                0xFA => o.push(' '),
                // Un signe sur deux octets : l'apostrophe ou le trait d'union.
                0xDA => { o.push('\''); i += 1 }
                0xD0..=0xDF => { o.push('-'); i += 1 }
                _ => {}
            }
            i += 1;
        }
        o
    };
    [b[FIRST..].split(|c| *c == 0xFE).take(254).map(one).collect(), vec![]]
}

/// Niveau et vie d'une unité de Final Fantasy Tactics. Pendant un combat, le jeu tient à part
/// la fiche de chacun ; ailleurs, la vie vient du métier et de la tenue.
pub fn tactics_grown(look: Look, at: u32) -> (u8, u16, u16) {
    let same = |u: u32| (0..15).map(|i| (look(at + 0xBE + i), look(u + 0x12C + i))).take_while(|(a, _)| *a != 0xFE).all(|(a, b)| a == b);
    // Un adversaire porte un autre drapeau.
    for u in (0..21).map(|i| 0x1908CC + i * 0x1C0).filter(|u| look(u + 5) & 0x10 == 0 && look(at + 0xBE) != 0xFE && same(*u)) {
        let (hp, most, level) = (word(look, u + 0x28) as u16, word(look, u + 0x2A) as u16, look(u + 0x22));
        if (1..=999).contains(&most) && hp <= most && (1..=99).contains(&level) { return (level, hp, most) }
    }
    let raw = word(look, at + 0x19) as u64 | (look(at + 0x1B) as u64) << 16;
    let trade = look(0x610B8 + look(at + 2) as u32 * 0x30 + 0xE) as u64;
    let worn: u64 = [0xE, 0xF].iter().map(|o| look(at + o) as u32).filter(|i| (0x90..0xD0).contains(i)).map(|i| look(0x63EF8 + (i - 0x90) * 2) as u64).sum();
    let most = (raw * trade / 1_638_400 + worn).min(999) as u16;
    (look(at + 0x16), most, most)
}

/// Suikoden II : objets, puis tenues à partir de 256.
pub fn suikoden2(look: Look) -> Option<Vec<String>> {
    let one = |at: u32| (at..at + 21).map(look).take_while(|c| *c != 0).filter_map(|c| match c {
        0x10 => Some(' '),
        0x11..=0x2A => Some((c - 0x11 + b'a') as char),
        0x3B..=0x54 => Some((c - 0x3B + b'A') as char),
        0x66 => Some('.'),
        0x98..=0xA1 => Some((c - 0x98 + b'0') as char),
        0xA6 => Some('\''),
        _ => None,
    }).collect::<String>().trim().to_string();
    let mut all = vec![String::new(); 512];
    for i in 0..85 { all[1 + i as usize] = one(0x163230 + i * 0x40) }
    for i in 0..87 { all[257 + i as usize] = one(0x16493C + i * 0x4C) }
    (all[1] == "Medicine" && all[257] == "Bandana").then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_wait_until_the_game_has_loaded_them() {
        let empty = |_: u32| 0u8;
        assert!(ff8(&empty).is_none() && ff9(&empty).is_none() && breath4(&empty).is_none() && legaia(&empty).is_none() && breath3(&empty).is_none() && cross(&empty).is_none() && suikoden2(&empty).is_none());
    }

    #[test]
    fn final_fantasy_nine_names_follow_each_other() {
        let mut m = vec![0xFFu8; 0x1000];
        let text = [0x17, 0x30, 0x3C, 0x3C, 0x34, 0x41, 0xFF, 0x13, 0x30, 0x36, 0x36, 0x34, 0x41, 0xFF, 0x17, 0x38, 0x0B, 0x1F, 0xFF];
        m[..text.len()].copy_from_slice(&text);
        let l = ff9(&|a| m.get(a.wrapping_sub(0x6A218) as usize).copied().unwrap_or(0xFF)).unwrap();
        assert_eq!((l[0].as_str(), l[1].as_str(), l[2].as_str(), l.len()), ("Hammer", "Dagger", "Hi-P", 255));
    }

    #[test]
    fn final_fantasy_eight_works_out_life() {
        // Squall au départ : 6500 points d'expérience, formule 44, 255, 179, 0.
        let mut m = vec![0u8; 0x8_0000];
        let hero = 0x77808;
        m[hero + 4..hero + 8].copy_from_slice(&6500u32.to_le_bytes());
        m[KERNEL as usize + 4 + 24] = 0x40;
        m[KERNEL as usize + 0x48..][..4].copy_from_slice(&[44, 255, 179, 0]);
        let look = |a: u32| m.get(a as usize).copied().unwrap_or(0);
        assert_eq!(ff8_grown(&look, hero as u32), (7, 0, 486));
        m[hero + 0x54] = 39;
        assert_eq!(ff8_grown(&|a| m.get(a as usize).copied().unwrap_or(0), hero as u32), (7, 0, 583));
    }
}
