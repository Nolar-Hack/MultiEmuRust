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
pub(crate) fn seven(b: &[u8], at: usize) -> String {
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
    raw.iter().filter_map(|c| match c { 0..=0x5F => Some((c + 32) as char), 0xC1 => Some('-'), 0x60.. => ACCENTS.chars().nth(*c as usize - 0x60) }).collect::<String>().trim().into()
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
pub(crate) const KERNEL: u32 = 0x78E00;

fn word(look: Look, a: u32) -> u32 {
    look(a) as u32 | (look(a + 1) as u32) << 8
}

pub(crate) fn eight(look: Look, mut at: u32) -> String {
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
            0x2F => t.push('?'),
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
pub(crate) fn nine(c: u8) -> Option<char> {
    Some(match c {
        0..=9 => (c + b'0') as char,
        0x0B => '-',
        0x0F => ' ',
        0x10..=0x29 => (c - 0x10 + b'A') as char,
        0x30..=0x49 => (c - 0x30 + b'a') as char,
        0x7E => '\'',
        _ => return None,
    })
}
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
            if c == 0xFF { break }
            t.extend(nine(c));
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

/// Vagrant Story : ses propres lettres ; 0xFA élargit l'espace de l'octet d'après, 0xE7 finit.
fn riskbreaker(b: impl Iterator<Item = u8>) -> String {
    let (mut t, mut b) = (String::new(), b);
    while let Some(c) = b.next().filter(|c| *c != 0xE7) {
        match c {
            0..=9 => t.push((b'0' + c) as char),
            0xA..=0x23 => t.push((b'A' + c - 0xA) as char),
            0x24..=0x3D => t.push((b'a' + c - 0x24) as char),
            0x8F => t.push(' '),
            0x96 => t.push('\''),
            0xFA => { b.next(); t.push(' ') }
            _ => {}
        }
    }
    t.trim().into()
}

/// Vagrant Story : lames, gardes, protections, pierres, objets et clés dans la même liste.
pub fn vagrant(file: File) -> [Vec<String>; 2] {
    let data = file("MENU/ITEMNAME.BIN").unwrap_or_default();
    [data.chunks(24).map(|n| Some(riskbreaker(n.iter().copied())).filter(|n| n != "untitled").unwrap_or_default()).collect(), vec![]]
}

/// Ce qu'Ashley porte : chaque pièce du sac dit où elle est mise.
pub fn vagrant_kit(look: Look, _: u32) -> Vec<(&'static str, usize, String)> {
    let mut on = vec![];
    // Une arme montée porte le nom que le joueur lui donne.
    for at in (0..8).map(|i| 0x60168 + i * 0x20).filter(|at| look(*at) != 0 && look(at + 1) != 0 && look(at + 3) != 0) {
        let blade = 0x603E8 + (look(at + 1) as u32 - 1) * 0x2C;
        on.push(("Arme", look(blade) as usize, riskbreaker((at + 8..at + 32).map(look))));
    }
    on.extend((0..8).map(|i| 0x6026C + i * 0x30).filter(|at| look(*at) != 0 && look(at - 3) != 0).map(|at| ("Bouclier", look(at) as usize, String::new())));
    let mut worn: Vec<_> = (0..16).map(|i| 0x607A8 + i * 0x28).filter(|at| look(*at) != 0).filter_map(|at| {
        let place = look(at + 0x26) as usize;
        Some((place, ["Bras droit", "Bras gauche", "Tête", "Corps", "Jambes", "Accessoire", "Accessoire"].get(place.checked_sub(1)?)?, look(at) as usize))
    }).collect();
    worn.sort_by_key(|w| w.0);
    on.extend(worn.into_iter().map(|(_, what, i)| (*what, i, String::new())));
    on
}

pub fn vagrant_bag(look: Look) -> Vec<(usize, u32)> {
    let rows = |at: u32, n: u32, step: u32| (0..n).map(move |i| at + i * step);
    rows(0x6026C, 8, 0x30).chain(rows(0x603E8, 16, 0x2C)).chain(rows(0x607A8, 16, 0x28)).map(|a| (look(a) as usize, 1))
        .chain(rows(0x606A8, 16, 0x10).chain(rows(0x60A28, 48, 0x1C)).map(|a| (word(look, a) as usize, 1)))
        .chain(rows(0x60F68, 64, 4).map(|a| (word(look, a) as usize, look(a + 2) as u32)))
        .filter(|(i, _)| *i != 0).collect()
}

/// Grandia : les noms entiers, puis ce que le jeu en dit. Les objets que personne ne doit voir s'appellent « Prohibited ».
pub fn grandia(file: File) -> [Vec<String>; 2] {
    let data = file("FIELD/WINDT.BIN").unwrap_or_default();
    let far = |a: usize| two(&data, a).zip(two(&data, a + 2)).map_or(0, |(l, h)| l | h << 16);
    let list = |part: usize| data.get(far(part * 4)..far(part * 4 + 4)).unwrap_or(&[]).split(|c| *c == 0)
        .map(|n| String::from_utf8_lossy(n.strip_prefix(&[3]).unwrap_or(n)).split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    let mut names = list(1);
    names.iter_mut().filter(|n| *n == "Prohibited").for_each(String::clear);
    [names, list(2)]
}

/// Chacun porte son propre sac : douze objets.
pub fn grandia_bag(look: Look) -> Vec<(usize, u32)> {
    (0..4).filter_map(|i| (look(0x1016A + i) as u32).checked_sub(1)).filter(|i| *i < 8)
        .flat_map(|i| (0..12).map(move |k| 0x102C4 + i * 0x80 + k * 2)).map(|a| (word(look, a) as usize, 1)).filter(|(i, _)| *i != 0).collect()
}

/// Tales of Destiny : les fiches des objets sont dans le programme, avec l'adresse du nom et celle du texte.
pub fn destiny(file: File) -> [Vec<String>; 2] { tales(file, "SLUS_006.26", 0x8019_4974, 374) }
pub fn destiny2(file: File) -> [Vec<String>; 2] {
    // Le même programme porte un autre numéro sur chaque disque.
    let own = String::from_utf8(serial(file)).unwrap_or_default();
    tales(file, &own, 0x800A_DB0C, 364)
}
fn tales(file: File, name: &str, table: usize, n: usize) -> [Vec<String>; 2] {
    let data = file(name).unwrap_or_default();
    let far = |a: usize| two(&data, a).zip(two(&data, a + 2)).map_or(0, |(l, h)| l | h << 16);
    // Le programme commence après deux kilo-octets d'en-tête, qui disent où il se pose en mémoire.
    let place = |a: usize| a.wrapping_sub(far(0x18)).wrapping_add(0x800);
    let list = |part: usize| (0..n).map(|i| data.get(place(far(place(table + i * 0x30 + part * 4)))..).filter(|_| i > 0).map_or(String::new(), |t| {
        String::from_utf8_lossy(&t[..t.iter().take(200).position(|c| *c == 0).unwrap_or(0)]).split_whitespace().collect::<Vec<_>>().join(" ")
    })).collect::<Vec<_>>();
    [list(0), list(1)]
}

/// Parasite Eve : les noms à la suite, chacun fini par 0xFF.
pub fn parasite(look: Look) -> Option<Vec<String>> {
    let (mut at, mut all) = (0xA8826 + 3, vec![String::new()]);
    // Entre le premier nom et le deuxième, le jeu garde la table de leurs places.
    let first = [0x10, 0x3C, 0x3C, 0x3E, 0x0F, 0x0A, 0x06, 0xFF];
    at += (0..1024).find(|o| (0..8).all(|k| look(at + o + k) == first[k as usize]))?;
    while all.len() < 256 {
        let raw: Vec<_> = (at..at + 40).map(look).take_while(|c| *c != 0xFF).collect();
        at += raw.len() as u32 + 1;
        all.push(raw.iter().filter_map(|c| match c {
            0..=9 => Some((b'0' + c) as char),
            0x0A => Some('+'),
            0x0B => Some('-'),
            0x0F => Some(' '),
            0x10..=0x29 => Some((b'A' + c - 0x10) as char),
            0x2E => Some('\''),
            0x30..=0x49 => Some((b'a' + c - 0x30) as char),
            _ => None,
        }).collect::<String>().trim().into());
    }
    (all[6] == "Medicine 1").then_some(all)
}

/// Une adresse écrite dans la mémoire du jeu.
fn far(look: Look, a: u32) -> u32 { word(look, a) | (word(look, a + 2) & 0x1F) << 16 }

/// Symphony of the Night : ce qui se tient en main, puis ce qui se porte à partir de 169, puis les reliques à partir de 300.
pub fn symphony(look: Look) -> Option<Vec<String>> {
    // Les lettres sont décalées de 32 ; le nom des reliques, lui, est écrit normalement.
    let text = |at: u32, shift: u8, end: u8| (at..at + 24).map(look).take_while(|c| *c != end).map(|c| (c.wrapping_add(shift) & 0x7F) as char).collect::<String>().trim().trim_matches('-').to_string();
    let mut all: Vec<String> = (0..169).map(|i| text(far(look, 0xA4B04 + i * 0x34), 32, 0xFF)).chain((0..90).map(|i| text(far(look, 0xA7718 + i * 0x20), 32, 0xFF))).collect();
    if all[19] != "Short sword" { return None }
    all[0].clear();
    all.resize(300, String::new());
    all.extend((0..28).map(|i| text(far(look, 0xA8720 + i * 0x10), 0, 0)));
    Some(all)
}
pub fn symphony_relics(look: Look) -> Vec<(usize, u32)> { (0..28).filter(|i| look(0x97964 + i) & 1 != 0).map(|i| (300 + i as usize, 1)).collect() }

/// Chocobo's Dungeon 2 : les noms se suivent, un zéro entre deux.
pub fn dungeon2(look: Look) -> Option<Vec<String>> {
    let all: Vec<String> = (0x109E40..0x10A942).map(look).collect::<Vec<_>>().split(|c| *c == 0).map(|n| String::from_utf8_lossy(n).into_owned()).collect();
    (all.get(10)? == "Potion" && all.get(220)? == "Memory Tag").then_some(all)
}
pub fn dungeon2_bag(look: Look) -> Vec<(usize, u32)> {
    (0..u32::from(look(0x103FB1)).min(64)).map(|i| (look(0x1045A7 + i * 8) as usize, 1)).filter(|i| i.0 != 0).collect()
}

/// Le premier des deux jeux de Final Fantasy Origins : le nom de chaque objet, puis son texte.
pub fn origins(look: Look) -> Option<Vec<String>> {
    let text = |at: u32| (at..at + 24).map(look).take_while(|c| *c != 0xFF).filter_map(|c| match c {
        0x91..=0x9A => Some(c - 0x91 + b'0'), 0xA1..=0xBA => Some(c - 0xA1 + b'A'), 0xBB..=0xD4 => Some(c - 0xBB + b'a'), 0xFB => Some(b' '), 0xE5 => Some(b'\''), _ => None,
    }).map(char::from).collect::<String>().trim().to_string();
    // Un dessin de deux octets précède souvent le nom.
    let all: Vec<String> = (0..160).map(|i| far(look, 0x79824 + i * 8)).map(|at| text(if look(at) == 0xFC { at + 2 } else { at })).collect();
    (all[1] == "Lute" && all[35] == "Potion").then_some(all)
}
pub fn origins_grown(look: Look, at: u32) -> (u8, u16, u16) {
    // L'autre jeu du disque range autre chose à cet endroit.
    if far(look, 0x7982C) != 0x78400 { return (0, 0, 0) }
    (look(at + 0xA), word(look, at + 0x10) as u16, word(look, at + 0x12) as u16)
}
pub fn origins_bag(look: Look) -> Vec<(usize, u32)> {
    (0..100).map(|i| 0xBDFA2 + i * 2).map(|a| (look(a) as usize, u32::from(look(a + 1)))).filter(|(i, n)| *i != 0 && (1..=99).contains(n)).collect()
}

/// Le second jeu a « Canoe » à un endroit précis.
pub fn origins2_runs(look: Look) -> bool { [0x0C, 0x24, 0x31, 0x32, 0x28].iter().zip(0xCF66B..).all(|(c, a)| look(a) == *c) }
/// Ses noms se suivent, sans case vide.
pub fn origins2(look: Look) -> Option<Vec<String>> {
    if !origins2_runs(look) { return None }
    let mut all = vec![String::new(); 3];
    for c in (0xCF66B..0xCFF00).map(look) {
        let c = match c {
            0xFF => { all.push(String::new()); continue }
            0x00..=0x09 => c + b'0', 0x0A..=0x23 => c - 0x0A + b'A', 0x24..=0x3D => c - 0x24 + b'a', 0xF9 => b' ', 0x4C => b'\'', 0x46 => b'-', _ => continue,
        };
        all.last_mut()?.push(c as char);
    }
    all[1] = "Ring".into();
    // À partir de là, ce ne sont plus des objets ; « Unarmed » veut dire les mains vides.
    all.truncate(183);
    all[48].clear();
    Some(all)
}
pub fn origins2_grown(look: Look, at: u32) -> (u8, u16, u16) {
    // 15 : la place est libre.
    if look(at) & 0xF == 0xF { return (0, 0, 0) }
    (0, word(look, at + 0xA) as u16, word(look, at + 0xC) as u16)
}

/// Legend of Mana : une arme, puis jusqu'à sept pièces de tenue, chacune avec son nom.
pub fn mana_kit(look: Look, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..8).map(|k| (if k == 0 { "Arme" } else { "Tenue" }, 0, (0..20).map(|i| look(at + 0x50 + k * 0x40 + i)).take_while(|c| *c != 0).map(char::from).filter(|c| c.is_ascii() && !c.is_ascii_control()).collect::<String>())).filter(|k| !k.2.is_empty()).collect()
}

/// Sur Nintendo 64, le plus grand vient d'abord.
fn big(look: Look, a: u32) -> u32 { u32::from(look(a)) << 8 | u32::from(look(a + 1)) }

/// Ogre Battle 64 : les objets, puis les métiers à partir de 300.
pub fn ogre64(look: Look) -> Option<Vec<String>> {
    let name = |table: u32| {
        let at = (big(look, table) & 0x7F) << 16 | big(look, table + 2);
        let mut out = String::new();
        let mut from = (at..at + 40).map(look).take_while(|c| *c != 0);
        // Le code 16 et la lettre qui le suit passent à la ligne.
        while let Some(c) = from.next() { match c { 0x10 => { from.next(); out.push(' ') } 32..=126 => out.push(c as char), _ => {} } }
        out
    };
    let mut all: Vec<String> = (0..278).map(|i| if i == 0 { String::new() } else { name(0x18C40C + i * 0x20) }).collect();
    if all[1] != "Short Sword" || all[2] != "Baldr Sword" { return None }
    all.resize(300, String::new());
    all.extend((0..160).map(|i| if i == 0 { String::new() } else { name(0x187C14 + i * 0x48) }));
    Some(all)
}
pub fn ogre64_grown(look: Look, at: u32) -> (u8, u16, u16) { (look(at + 0x13), big(look, at + 0x18) as u16, big(look, at + 0x16) as u16) }
pub fn ogre64_kit(look: Look, at: u32) -> Vec<(&'static str, usize, String)> { vec![("Métier", 300 + look(at + 0x12) as usize, String::new())] }
pub fn ogre64_bag(look: Look) -> Vec<(usize, u32)> {
    (0..278).map(|i| 0x196B00 + i * 4).map(|a| (big(look, a) as usize, u32::from(look(a + 3)))).filter(|(i, n)| (1..278).contains(i) && *n > 0).collect()
}

/// Tactics Ogre : l'endroit de chaque mot, compté depuis le début de la liste. Le jeu nomme ses objets d'un seul mot.
pub fn ogre(look: Look) -> Option<Vec<String>> {
    let letter = |c: u8| match c { 0x14 => b'+', 0x20 => b' ', 0x21..=0x3A => c + 0x20, 0x3B..=0x54 => c + 0x26, _ => b'?' } as char;
    let all: Vec<String> = std::iter::once(String::new()).chain((0..216).map(|i| 0x165800 + word(look, 0x165800 + i * 2))
        .map(|at| (at..at + 14).map(look).take_while(|c| *c != 0).filter(|c| *c != 1).map(letter).collect())).collect();
    (all[2] == "Short" && all[113] == "Leather").then_some(all)
}
const OGRE: u32 = 0x13F9F0;
/// En plein combat, la vie et la magie du moment sont ailleurs que dans la troupe : là où les vies maximales sont les mêmes.
fn ogre_fights(look: Look) -> bool {
    let (camp, field) = ((0..20).map(|i| word(look, 0x13FA40 + i * 2)), (0..20).map(|i| word(look, 0x145E60 + i * 2)));
    let used: Vec<_> = camp.zip(field).filter(|p| p.0 != 0).collect();
    !used.is_empty() && used.iter().filter(|p| p.0 == p.1).count() * 2 > used.len()
}
pub fn ogre_grown(look: Look, at: u32) -> (u8, u16, u16) {
    let i = at - OGRE;
    // Le camp : 0 la troupe, 1 un allié, 3 un adversaire.
    if look(0x13FC20 + i) > 1 { return (0, 0, 0) }
    let (now, most) = if ogre_fights(look) { (0x11F6C0, 0x145E60) } else { (0x13FA18, 0x13FA40) };
    (look(at), word(look, now + i * 2) as u16, word(look, most + i * 2) as u16)
}
pub fn ogre_mana(look: Look, at: u32) -> (u16, u16) {
    let i = (at - OGRE) * 2;
    (word(look, if ogre_fights(look) { 0x1467D8 } else { 0x13FA68 } + i) as u16, word(look, 0x13FA90 + i) as u16)
}
pub fn ogre_kit(look: Look, at: u32) -> Vec<(&'static str, usize, String)> {
    let mut on: Vec<_> = [0x13FC70, 0x13FC84, 0x13FC98, 0x13FCAC].map(|a| look(a + at - OGRE) as usize).into_iter().filter(|i| (1..216).contains(i)).collect();
    on.sort_unstable();
    on.into_iter().map(|i| (match i { 1..=98 => "Arme", 99..=111 => "Bouclier", 112..=134 => "Tenue", 135..=174 => "Accessoire", _ => "Objet" }, i, String::new())).collect()
}

/// Parasite Eve II : l'adresse de chaque nom ; le texte continue après la première ligne.
pub fn parasite2(look: Look) -> Option<Vec<String>> {
    let all: Vec<_> = (0..256).map(|i| far(look, 0x10D83C + i * 8))
        .map(|at| (at..at + 30).map(look).take_while(|c| (32..127).contains(c)).map(char::from).collect::<String>().trim().to_string()).collect();
    (all[1] == "Recovery1" && all[129] == "M93R").then_some(all)
}

/// Le numéro d'un objet du sac, la poche de la tenue où il est mis (0 : au fond du sac) et son nombre.
/// Le jeu dit lui-même quelle partie de sa grande réserve sert de sac : au stand de tir, ce n'est pas la même.
fn pocket(look: Look) -> impl Iterator<Item = (usize, u8, u32)> {
    let first = u32::from(look(0x72724));
    (first..first + u32::from(look(0x72725)).min(20)).map(|i| 0x72314 + i * 4).map(move |a| (look(a) as usize, look(a + 1), word(look, a + 2)))
        .filter(|(i, _, n)| *i != 0 && *n != 0)
}
pub fn parasite2_kit(look: Look, _: u32) -> Vec<(&'static str, usize, String)> {
    let (arm, wear) = (look(0x73BA9) as usize, look(0x73BAB) as usize);
    let mut on = Vec::new();
    if (1..=32).contains(&arm) {
        // Huit octets par arme : la sorte de munition, puis combien il en reste dans l'arme.
        let shots = look(0x72730 + (arm as u32 - 1) * 8 + 1);
        on.push(("Arme", arm + 0x7F, if shots > 0 { format!(" ({shots} coups)") } else { String::new() }));
    }
    if (1..=32).contains(&wear) { on.push(("Tenue", wear + 0x5F, String::new())); }
    let mut held: Vec<_> = pocket(look).filter(|p| (1..=10).contains(&p.1)).collect();
    held.sort_by_key(|p| p.1);
    on.extend(held.into_iter().map(|(i, ..)| ("Poche", i, String::new())));
    on
}
pub fn parasite2_bag(look: Look) -> Vec<(usize, u32)> {
    pocket(look).map(|(i, _, n)| (i, n)).chain((1..48).filter(|i| look(0x72714 + i / 8) >> (i % 8) & 1 != 0).map(|i| (0xC0 + i as usize, 1))).collect()
}

/// Une arme ou une tenue du sac : le nom est dans sa fiche.
fn gear(look: Look, i: u32) -> usize { word(look, 0xC0EAE + i * 0x20) as usize }

pub fn parasite_kit(look: Look, _: u32) -> Vec<(&'static str, usize, String)> {
    [("Arme", 0xC0E20), ("Tenue", 0xC0E22)].into_iter().map(|(what, a)| (what, word(look, a))).filter(|(_, i)| *i < 50).map(|(what, i)| (what, gear(look, i), String::new())).collect()
}

pub fn parasite_bag(look: Look) -> Vec<(usize, u32)> {
    (0..50).map(|i| word(look, 0xC0E48 + i * 2)).filter(|v| *v != 0).filter_map(|v| Some(match v >> 8 {
        0 => (v as usize, 1),
        1 => (gear(look, v & 0xFF), 1),
        // Une caisse de munitions dit ce qui reste dedans.
        2 => (word(look, 0xA1E66 + (v & 0xFF) * 0x20) as usize, word(look, 0xA1E6E + (v & 0xFF) * 0x20)),
        _ => return None,
    })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_wait_until_the_game_has_loaded_them() {
        let empty = |_: u32| 0u8;
        assert!(ff8(&empty).is_none() && ff9(&empty).is_none() && breath4(&empty).is_none() && legaia(&empty).is_none() && breath3(&empty).is_none() && cross(&empty).is_none() && suikoden2(&empty).is_none() && parasite(&empty).is_none() && parasite2(&empty).is_none() && ogre(&empty).is_none() && symphony(&empty).is_none() && dungeon2(&empty).is_none() && origins(&empty).is_none() && origins2(&empty).is_none() && ogre64(&empty).is_none());
    }

    #[test]
    fn vagrant_story_says_what_is_worn() {
        // Une arme montée nommée « Fan », un bouclier au bras, un autre dans le sac, un bandage au bras gauche, dix racines.
        let m = std::collections::HashMap::from([
            (0x60168, 1u8), (0x60169, 1), (0x6016B, 1), (0x60170, 0x0F), (0x60171, 0x24), (0x60172, 0x31), (0x60173, 0xE7), (0x603E8, 14),
            (0x60269, 1), (0x6026C, 0x7F), (0x6029C, 0x80), (0x607A8, 0xBF), (0x607CE, 2), (0x60F68, 0x43), (0x60F69, 1), (0x60F6A, 10),
        ]);
        let look = |a: u32| m.get(&a).copied().unwrap_or(0);
        assert_eq!(vagrant_kit(&look, 0), [("Arme", 14, "Fan".to_string()), ("Bouclier", 0x7F, String::new()), ("Bras gauche", 0xBF, String::new())]);
        assert_eq!(vagrant_bag(&look), [(0x7F, 1), (0x80, 1), (14, 1), (0xBF, 1), (0x143, 10)]);
    }

    #[test]
    fn parasite_eve_finds_gear_behind_its_numbers() {
        // Première case : l'arme numéro 0 ; puis une caisse de six balles, et un soin.
        let m = std::collections::HashMap::from([(0xC0E49, 1u8), (0xC0E4B, 2), (0xC0E4C, 6), (0xC0E22, 200), (0xC0EAE, 0x44), (0xA1E66, 26), (0xA1E6E, 6)]);
        let look = |a: u32| m.get(&a).copied().unwrap_or(0);
        assert_eq!(parasite_bag(&look), [(0x44, 1), (26, 6), (6, 1)]);
        assert_eq!(parasite_kit(&look, 0), [("Arme", 0x44, String::new())]);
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
