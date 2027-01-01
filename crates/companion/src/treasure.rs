//! Ce qu'il reste à prendre dans les coffres des jeux de rôle : la cartouche dit où ils sont et ce
//! qu'ils cachent, la mémoire dit lesquels sont ouverts.

use crate::rpg::{Read, Rpg};
use crate::{Thing, Zone};

const PLACES: &str = include_str!("../assets/coffres.txt");
/// Ce qui est dans une salle qu'on n'a pas su rattacher à un lieu.
const ELSEWHERE: &str = "Autres lieux";

enum What { Item(usize), Gold(u32), Foe }
const FF4_ROOM: u32 = 0x7E1702;
struct Chest { place: usize, what: What, flag: u32 }

pub(crate) struct Hoard {
    chests: Vec<Chest>,
    places: Vec<&'static str>,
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

impl Hoard {
    pub fn new(system: &str, rom: &[u8]) -> Option<Self> {
        let named = |at: usize, name: &[u8]| rom.get(at..).is_some_and(|r| r.starts_with(name));
        let (book, list, room, opened) = match system {
            "snes" if named(0xFFC0, b"FINAL FANTASY 3") => ("ff6", ff6(rom, 0x2D82F4, 0x2D8634)?, 0x7E1F64, 0x7E1E40),
            "gba" if named(0xA0, b"FF6ADVANCE") => ("ff6", ff6(rom, 0x62B2BC, 0x62B61C)?, 0x2001F64, 0x2001E40),
            "snes" if named(0x7FC0, b"FINAL FANTASY 2 ") || named(0x7FC0, b"FINAL FANTASY II ") => ("ff4", ff4(rom)?, FF4_ROOM, 0x7E12A0),
            "snes" if named(0xFFC0, b"CHRONO TRIGGER") => ("chrono", chrono(rom)?, 0x7E0100, 0x7F0001),
            _ => return None,
        };
        let (mut places, mut rooms) = (vec![], vec![]);
        for l in PLACES.split("= ").find(|b| b.lines().next() == Some(book))?.lines().skip(1) {
            let Some((name, list)) = l.split_once('|') else { continue };
            rooms.extend(list.split(',').filter_map(|r| Some((r.parse().ok()?, places.len()))));
            places.push(name);
        }
        places.push(ELSEWHERE);
        let mut chests: Vec<Chest> = vec![];
        for (room, what, flag) in list {
            // Une salle qui change garde ses coffres : ils ne comptent qu'une fois.
            if chests.iter().any(|c| c.flag == flag) { continue }
            chests.push(Chest { place: rooms.iter().find(|r| r.0 == room).map_or(places.len() - 1, |r| r.1), what, flag });
        }
        (!chests.is_empty()).then_some(Self { chests, places, rooms, room, opened })
    }

    /// Lieu par lieu, celui où l'on est en premier.
    pub fn zones(&self, rpg: &Rpg, read: Read) -> Vec<Zone> {
        let room = if self.room == FF4_ROOM {
            // D'abord où l'on est : 3, dans un lieu ; puis le monde, puis la salle.
            if read(FF4_ROOM - 2) != 3 { u16::MAX } else { read(FF4_ROOM) as u16 | ((read(FF4_ROOM - 1) != 0) as u16) << 8 }
        } else { (read(self.room) as u16 | (read(self.room + 1) as u16) << 8) & 0x1FF };
        let here = self.rooms.iter().find(|r| r.0 == room).map(|r| r.1);
        let mut out: Vec<(usize, Zone)> = self.places.iter().enumerate().map(|(i, n)| (i, Zone { name: n.to_string(), here: here == Some(i), things: vec![] })).collect();
        for c in &self.chests {
            let open = read(self.opened + c.flag / 8) >> (c.flag % 8) & 1 != 0;
            let name = match c.what { What::Item(i) => rpg.name(i, read).to_string(), What::Gold(n) => format!("{n} pièces"), What::Foe => "Monstre".into() };
            if name.is_empty() { continue }
            out[c.place].1.things.push(Thing { note: "coffre".into(), quoted: matches!(c.what, What::Item(_)), ..Thing::found(&name, open) });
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
        for (file, n) in [("snes.ff6", 240), ("gba.ff6a", 240), ("gba.ff6e", 240), ("snes.ct", 230), ("snes.ff4", 390), ("snes.ff4m", 390)] {
            let rom = std::fs::read(format!("{dir}/{file}")).unwrap();
            let system = file.split('.').next().unwrap();
            let h = Hoard::new(system, &rom).unwrap();
            let rpg = Rpg::new(system, &rom, &|_| None).unwrap();
            // Rien d'ouvert, puis tout.
            let zones = h.zones(&rpg, &|_| 0);
            let all: usize = zones.iter().map(|z| z.things.len()).sum();
            println!("{file} : {all} coffres, {} lieux", zones.len());
            for z in &zones { println!("  {} : {}", z.name, z.things.iter().map(|t| &t.name[..]).collect::<Vec<_>>().join(", ")); }
            assert!(all >= n && zones.iter().flat_map(|z| &z.things).all(|t| !t.have));
            assert!(h.zones(&rpg, &|_| 0xFF).iter().flat_map(|z| &z.things).all(|t| t.have));
        }
    }
}
