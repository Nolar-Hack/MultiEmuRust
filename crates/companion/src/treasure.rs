//! Ce qu'il reste à prendre dans les coffres des jeux de rôle : la cartouche dit où ils sont et ce
//! qu'ils cachent, la mémoire dit lesquels sont ouverts.

use crate::rpg::{Read, Rpg};
use crate::{Thing, Zone};

const PLACES: &str = include_str!("../assets/coffres.txt");
/// Ce qui est dans une salle qu'on n'a pas su rattacher à un lieu.
const ELSEWHERE: &str = "Autres lieux";

enum What { Item(usize), Gold(u32), Foe, Spell, Named(&'static str) }
const FF4_ROOM: u32 = 0x7E1702;
const ZELDA_SAVE: u32 = 0x7EF000;
/// Ajouté au drapeau de ce qui est caché dans un pot, un tonneau ou un tiroir.
const HIDDEN: u32 = 1 << 31;
struct Chest { place: usize, what: What, flag: u32 }

pub(crate) struct Hoard {
    chests: Vec<Chest>,
    places: Vec<String>,
    /// Lieu de chaque salle.
    rooms: Vec<(u16, usize)>,
    /// Où le jeu note la salle, et un bit par coffre ouvert.
    room: u32,
    opened: u32,
}

fn two(rom: &[u8], at: usize) -> Option<usize> { Some(u16::from_le_bytes([*rom.get(at)?, *rom.get(at + 1)?]) as usize) }

/// Tous les coffres d'un Final Fantasy VI : salle, contenu, drapeau.
fn ff6(rom: &[u8], index: usize, data: usize) -> Option<Vec<(u16, What, u32)>> {
    let mut out = vec![];
    for room in 0..415 {
        let (from, to) = (two(rom, index + room * 2)?, two(rom, index + room * 2 + 2)?);
        if to < from || to > 0x800 { return None }
        for at in (from..to).step_by(5).map(|a| data + a) {
            let (flag, kind, value) = (two(rom, at + 2)? & 0x1FF, rom[at + 3], *rom.get(at + 4)?);
            let what = match kind { k if k & 0x80 != 0 => What::Gold(value as u32 * 100), k if k & 0x40 != 0 => What::Item(value as usize), k if k & 0x20 != 0 => What::Foe, _ => continue };
            out.push((room as u16, what, flag as u32));
        }
    }
    Some(out)
}

fn chrono(rom: &[u8]) -> Option<Vec<(u16, What, u32)>> {
    const BANK: usize = 0x350000;
    let first = two(rom, BANK + 0xF002)?;
    let mut out = vec![];
    for room in 1..0x1EF {
        let (from, to) = (two(rom, BANK + 0xF000 + room * 2)?, two(rom, BANK + 0xF002 + room * 2)?);
        if to < from || from < 0xF402 || to > 0xF800 || first < 0xF402 { return None }
        for at in (from..to).step_by(4) {
            let v = two(rom, BANK + at + 2)?;
            // Une case laissée vide par le jeu.
            if v & 0x3FFF == 0x2FFF || v >= 0xEFFF { continue }
            let what = if v & 0x8000 != 0 { What::Gold((v as u32 & 0x7FFF) * 2) } else { What::Item(v & 0xFF) };
            out.push((room as u16, what, ((at - 0xF402) / 4) as u32));
        }
    }
    Some(out)
}

/// Final Fantasy IV range ses coffres avec les portes, et le numéro du premier dans la fiche de la salle.
fn ff4(rom: &[u8]) -> Option<Vec<(u16, What, u32)>> {
    const DOORS: usize = 0xA8000;
    let mut out = vec![];
    for room in 0..383 {
        let (from, to) = (two(rom, DOORS + room * 2)?, two(rom, DOORS + room * 2 + 2)?);
        if to < from || to > 0x2000 { return None }
        let first = *rom.get(0xA9C90 + room * 13)? as u32;
        let list = (from..to).step_by(5).map(|a| DOORS + 0x300 + a).filter(|a| rom.get(a + 2) == Some(&0xFE));
        for (i, at) in list.enumerate() {
            let (kind, value) = (rom[at + 3], *rom.get(at + 4)?);
            let what = if kind & 0x80 != 0 { What::Item(value as usize) } else { What::Gold((value & 0x7F) as u32 * if value & 0x80 != 0 { 1000 } else { 10 }) };
            // Le souterrain et la lune ont leurs propres numéros.
            out.push((room as u16, what, (first + i as u32 & 0xFF) + (room as u32 & 0x100)));
        }
    }
    Some(out)
}

/// Final Fantasy V sur Game Boy Advance. La liste des salles est juste avant celle des coffres, et le premier coffre la fait reconnaître.
fn ff5(rom: &[u8]) -> Option<Vec<(u16, What, u32)>> {
    const ROOMS: usize = 548;
    const FIRST: [u8; 16] = [31, 39, 64, 0, 13, 0, 0, 0, 42, 12, 64, 0, 226, 0, 0, 0];
    let chests = (0..rom.len().min(0x200000)).step_by(4).find(|a| rom[*a..].starts_with(&FIRST))?;
    let index = chests - ROOMS * 2;
    let mut out = vec![];
    for room in 0..ROOMS - 1 {
        for i in two(rom, index + room * 2)?..two(rom, index + room * 2 + 2)?.min(512) {
            let (kind, value) = (*rom.get(chests + i * 8 + 2)?, two(rom, chests + i * 8 + 4)?);
            let what = match kind { 0..=7 => What::Gold(value as u32 * 10u32.pow(kind as u32)), 0x20 => What::Spell, _ => What::Item(value) };
            out.push((room as u16, what, i as u32));
        }
    }
    Some(out)
}

/// Ce que peut cacher un coffre de A Link to the Past.
const ZELDA: [&str; 0x4C] = [
    "Épée", "Excalibur", "Épée trempée", "Épée d'or", "Bouclier", "Bouclier de feu", "Bouclier miroir", "Baguette de feu", "Baguette de glace", "Marteau", "Grappin", "Arc", "Boomerang", "Poudre magique", "Abeille", "Médaillon Bombos",
    "Médaillon Éther", "Médaillon Quake", "Lanterne", "Pelle", "Flûte", "Canne de Somaria", "Flacon", "Quart de cœur", "Canne de Byrna", "Cape magique", "Miroir magique", "Gants de puissance", "Gants du titan", "Livre de Mudora", "Palmes", "Perle de lune",
    "Cristal", "Filet", "Tunique bleue", "Tunique rouge", "Petite clé", "Boussole", "Réceptacle de cœur", "1 bombe", "3 bombes", "Champignon", "Boomerang magique", "Potion rouge", "Potion verte", "Potion bleue", "Potion rouge", "Potion verte",
    "Potion bleue", "10 bombes", "Clé du boss", "Carte", "1 rubis", "5 rubis", "20 rubis", "Pendentif", "Pendentif", "Pendentif", "Arc et flèches", "Arc et flèches d'argent", "Abeille", "Fée", "Réceptacle de cœur", "Réceptacle de cœur",
    "100 rubis", "50 rubis", "Cœur", "1 flèche", "10 flèches", "Magie", "300 rubis", "20 rubis", "Abeille", "Épée", "Flûte", "Bottes de Pégase",
];
/// La salle, et un bit par coffre de la salle, dans leur ordre. Les jeux refaits par des amateurs ont une autre liste : ils ne sont pas concernés.
fn zelda(rom: &[u8]) -> Option<Vec<(u16, What, u32)>> {
    const SUM: u32 = 0x7A860836;
    let at = (0xE000..0xF800).find(|a| rom.get(*a..).is_some_and(|r| r.starts_with(&[0x32, 0, 0x24, 0x55, 0, 0x12])))?;
    let list = rom.get(at..at + 168 * 3)?;
    if list.iter().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(*b as u32)) != SUM { return None }
    let mut seen = std::collections::HashMap::new();
    list.chunks(3).map(|c| {
        let room = u16::from_le_bytes([c[0], c[1]]) & 0x7FFF;
        let n: &mut u32 = seen.entry(room).or_default();
        *n += 1;
        Some((room, What::Named(ZELDA.get(c[2] as usize)?), room as u32 * 16 + 3 + *n))
    }).collect()
}

/// Un fichier de Golden Sun, tassé de l'une de ses deux façons.
fn unpack(rom: &[u8], at: usize) -> Option<Vec<u8>> {
    const MOST: usize = 0x20000;
    let mut out: Vec<u8> = vec![];
    let copy = |out: &mut Vec<u8>, back: usize, n: usize| {
        for _ in 0..n { out.push(*out.get(out.len().checked_sub(back)?)?) }
        (back > 0 && out.len() < MOST).then_some(())
    };
    let mut at = at + 1;
    match rom.get(at - 1)? {
        0 => {
            let mut i = at * 8;
            let mut bits = |n: usize| (0..n).try_fold(0, |v, k| { let b = rom.get(i / 8)? >> (i % 8) & 1; i += 1; Some(v | (b as usize) << k) });
            loop {
                if bits(1)? == 1 { out.push(bits(8)? as u8); continue }
                let mut n = 2;
                while n < 6 && bits(1)? == 1 { n += 1 }
                if n == 6 {
                    n = if bits(1)? == 0 { 6 + bits(1)? } else {
                        match bits(2)? { 0 => match bits(7)? { 0 => return Some(out), n => n + 10 }, n => n + 7 }
                    };
                }
                let back = if bits(1)? == 1 { bits(5)? + 1 } else {
                    let far = out.len().wrapping_sub(33);
                    33 + bits(if far >= 2048 { 12 } else { (usize::BITS - far.leading_zeros()) as usize })?
                };
                copy(&mut out, back, n)?;
            }
        }
        1 => loop {
            let flags = *rom.get(at)?;
            at += 1;
            for k in (0..8).rev() {
                let b = *rom.get(at)? as usize;
                at += 1;
                if flags >> k & 1 == 0 { out.push(b as u8); continue }
                let (back, mut n) = ((b & 0xF0) << 4 | *rom.get(at)? as usize, b & 15);
                at += 1;
                if n == 0 {
                    if back == 0 { return Some(out) }
                    n = *rom.get(at)? as usize + 16;
                    at += 1;
                }
                copy(&mut out, back, n + 1)?;
            }
        },
        _ => None,
    }
}

/// Golden Sun : chaque lieu est un petit programme, et ses trésors y sont en fiches de trois mots.
/// `files` est la liste des fichiers, `maps` le fichier de chaque salle, `names` le nom de chaque salle, `title` le premier de ces noms dans les textes.
fn golden(rom: &[u8], files: usize, maps: usize, names: usize, title: usize) -> Option<(Vec<String>, Found, Vec<(u16, usize)>)> {
    const MAPS: usize = 190;
    let word = |b: &[u8], a: usize| Some(u32::from_le_bytes(b.get(a..a + 4)?.try_into().ok()?));
    let texts = crate::rpg::branches(rom, title, 128)?;
    let mut places: Vec<String> = vec![];
    let mut rooms = vec![];
    for m in 0..MAPS {
        let area = *rom.get(maps + m * 8 + 2)? as u32;
        // Un nom vaut pour toute la région, ou pour une seule salle ; le dernier qui convient est celui de tout le lieu.
        let fits = |a: &usize| word(rom, *a).is_some_and(|w| w >> 16 & 0x7FFF == 0x7FFF && w & 0xFFFF == if w >> 31 != 0 { m as u32 } else { area });
        let list = || (names..names + 1024).step_by(8).take_while(|a| two(rom, *a).is_some_and(|k| k != 0xFFFF));
        let name = list().filter(fits).last().and_then(|a| texts.get(word(rom, a + 4)? as usize)).filter(|n| !n.is_empty())?;
        let place = places.iter().position(|p| p == name).unwrap_or_else(|| { places.push(name.clone()); places.len() - 1 });
        rooms.push((m as u16, place));
    }
    let mut out = vec![];
    let mut m = 0;
    while m < MAPS {
        let file = two(rom, maps + m * 8)?;
        let twins: Vec<usize> = (0..MAPS).filter(|n| two(rom, maps + n * 8) == Some(file)).collect();
        m += 1;
        if twins[0] != m - 1 { continue }
        let code = unpack(rom, (word(rom, files + file * 4)? as usize).checked_sub(0x0800_0000)?)?;
        // Plusieurs salles pour un seul programme : les pots sont dans la première, le village ; les coffres là où il y a le plus de salles.
        let busy = *twins.iter().rev().max_by_key(|n| twins.iter().filter(|o| rooms[**o].1 == rooms[**n].1).count())?;
        for a in (0..code.len().saturating_sub(11)).step_by(4) {
            let (kind, flag, what) = (word(&code, a)?, word(&code, a + 4)? >> 16, word(&code, a + 8)?);
            if kind & 15 != 3 || kind < 0x10 || kind > 0xFF || flag >> 8 != 0xF || what & 0xF000 != 0 { continue }
            let what = match what >> 16 { 0x10 => What::Item((what & 0x1FF) as usize), 0x20 => What::Gold(what & 0xFFF), _ => continue };
            let (room, hidden) = if kind >> 4 == 1 { (busy, 0) } else { (twins[0], HIDDEN) };
            out.push((room as u16, what, flag | hidden));
        }
    }
    Some((places, out, rooms))
}
type Found = Vec<(u16, What, u32)>;

impl Hoard {
    pub fn new(system: &str, rom: &[u8]) -> Option<Self> {
        let named = |at: usize, name: &[u8]| rom.get(at..).is_some_and(|r| r.starts_with(name));
        let sun = match system {
            "gba" if named(0xA0, b"GOLDEN_SUN_AAGSF") => golden(rom, 0x321800, 0xA4300, 0xA2F30, 3039),
            "gba" if named(0xA0, b"Golden_Sun_AAGSE") => golden(rom, 0x320000, 0x9F1A8, 0x9DDD8, 2459),
            _ => None,
        };
        if let Some((places, list, rooms)) = sun { return Self::build(places, rooms, list, 0x2000400, 0x2000040) }
        let (book, list, room, opened) = match system {
            "snes" if named(0xFFC0, b"FINAL FANTASY 3") => ("ff6", ff6(rom, 0x2D82F4, 0x2D8634)?, 0x7E1F64, 0x7E1E40),
            "gba" if named(0xA0, b"FF6ADVANCE") => ("ff6", ff6(rom, 0x62B2BC, 0x62B61C)?, 0x2001F64, 0x2001E40),
            "snes" if named(0x7FC0, b"FINAL FANTASY 2 ") || named(0x7FC0, b"FINAL FANTASY II ") => ("ff4", ff4(rom)?, FF4_ROOM, 0x7E12A0),
            "gba" if named(0xA0, b"FF5ADVANCE\0\0BZ5P") => ("ff5", ff5(rom)?, 0x200E062, 0x200DF1C),
            "gba" if named(0xA0, b"FF5ADVANCE\0\0BZ5E") => ("ff5", ff5(rom)?, 0x200E2AE, 0x200E168),
            "snes" if named(0xFFC0, b"CHRONO TRIGGER") => ("chrono", chrono(rom)?, 0x7E0100, 0x7F0001),
            "snes" if [&b"THE LEGEND OF ZELDA"[..], b"LA LEGENDE DE ZELDA", b"ZELDANODENSETSU"].iter().any(|n| named(0x7FC0, n)) => ("zelda3", zelda(rom)?, 0x7E00A0, ZELDA_SAVE),
            _ => return None,
        };
        let (mut places, mut rooms) = (vec![], vec![]);
        for l in PLACES.split("= ").find(|b| b.lines().next() == Some(book))?.lines().skip(1) {
            let Some((name, list)) = l.split_once('|') else { continue };
            rooms.extend(list.split(',').filter_map(|r| Some((r.parse().ok()?, places.len()))));
            places.push(name.to_string());
        }
        Self::build(places, rooms, list, room, opened)
    }

    fn build(mut places: Vec<String>, rooms: Vec<(u16, usize)>, list: Found, room: u32, opened: u32) -> Option<Self> {
        places.push(ELSEWHERE.into());
        let mut chests: Vec<Chest> = vec![];
        for (room, what, flag) in list {
            // Une salle qui change garde ses coffres : ils ne comptent qu'une fois.
            if chests.iter().any(|c| c.flag == flag) { continue }
            chests.push(Chest { place: rooms.iter().find(|r| r.0 == room).map_or(places.len() - 1, |r| r.1), what, flag });
        }
        (!chests.is_empty()).then_some(Self { chests, places, rooms, room, opened })
    }

    /// Lieu par lieu, celui où l'on est en premier.
    pub fn zones(&self, rpg: Option<&Rpg>, read: Read) -> Vec<Zone> {
        let room = if self.room == FF4_ROOM {
            // D'abord où l'on est : 3, dans un lieu ; puis le monde, puis la salle.
            if read(FF4_ROOM - 2) != 3 { u16::MAX } else { read(FF4_ROOM) as u16 | ((read(FF4_ROOM - 1) != 0) as u16) << 8 }
        } else if self.opened == ZELDA_SAVE && read(0x7E001B) == 0 {
            // Dehors, le jeu garde le numéro de la dernière salle.
            u16::MAX
        } else { (read(self.room) as u16 | (read(self.room + 1) as u16) << 8) & if self.rooms.iter().any(|r| r.0 > 0x1FF) { 0x3FF } else { 0x1FF } };
        let here = self.rooms.iter().find(|r| r.0 == room).map(|r| r.1);
        let mut out: Vec<(usize, Zone)> = self.places.iter().enumerate().map(|(i, n)| (i, Zone { name: n.to_string(), here: here == Some(i), things: vec![] })).collect();
        for c in &self.chests {
            let (flag, hidden) = (c.flag & !HIDDEN, c.flag & HIDDEN != 0);
            let open = read(self.opened + flag / 8) >> (flag % 8) & 1 != 0;
            let name = match c.what { What::Item(i) => rpg.map_or(String::new(), |r| r.name(i, read).to_string()), What::Gold(1) => "1 pièce".into(), What::Gold(n) => format!("{n} pièces"), What::Foe => "Monstre".into(), What::Spell => "Magie".into(), What::Named(n) => n.into() };
            if name.is_empty() { continue }
            out[c.place].1.things.push(Thing { note: if hidden { "objet caché" } else { "coffre" }.into(), quoted: matches!(c.what, What::Item(_)), ..Thing::found(&name, open) });
        }
        out.retain(|z| !z.1.things.is_empty());
        out.sort_by_key(|(i, z)| (!z.here, z.things.iter().all(|t| t.have), *i));
        out.into_iter().map(|z| z.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vraies cartouches : `BEASTS` dit où elles sont.
    #[test]
    #[ignore]
    fn finds_every_chest() {
        let dir = std::env::var("BEASTS").unwrap();
        for (file, n) in [("snes.ff6", 240), ("gba.ff6a", 240), ("gba.ff6e", 240), ("gba.ff5", 330), ("gba.gs", 139), ("gba.gsf", 139), ("snes.z3", 168), ("snes.ct", 230), ("snes.ff4", 390), ("snes.ff4m", 390)] {
            let rom = std::fs::read(format!("{dir}/{file}")).unwrap();
            let system = file.split('.').next().unwrap();
            let h = Hoard::new(system, &rom).unwrap();
            let rpg = Rpg::new(system, &rom, &|_| None);
            // Rien d'ouvert, puis tout.
            let zones = h.zones(rpg.as_ref(), &|_| 0);
            let all: usize = zones.iter().map(|z| z.things.len()).sum();
            println!("{file} : {all} coffres, {} lieux", zones.len());
            for z in &zones { println!("  {} : {}", z.name, z.things.iter().map(|t| &t.name[..]).collect::<Vec<_>>().join(", ")); }
            assert!(all >= n && zones.iter().flat_map(|z| &z.things).all(|t| !t.have));
            assert!(h.zones(rpg.as_ref(), &|_| 0xFF).iter().flat_map(|z| &z.things).all(|t| t.have));
        }
    }
}
