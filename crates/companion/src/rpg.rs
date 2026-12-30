//! Jeux de rôle : l'équipe et le sac, avec les vrais noms écrits dans la cartouche,
//! donc dans la langue du jeu.

use crate::{Hero, Icon, Monster, Shelf, Thing};
use Icon::{Ammo, Flask, Key, Leaf, Ring, Shield, Star};

/// Comment le jeu écrit ses lettres : premier code, première lettre, nombre ; puis les cas à part.
pub struct Letters { runs: &'static [(u8, char, u8)], odd: &'static [(u8, &'static str)] }

impl Letters {
    fn read(&self, b: &[u8]) -> String {
        let mut t = String::new();
        for b in b {
            if let Some((_, s)) = self.odd.iter().find(|o| o.0 == *b) {
                t += s;
            } else if let Some((first, c, _)) = self.runs.iter().find(|r| (r.0..=r.0 + (r.2 - 1)).contains(b)) {
                t.extend(char::from_u32(*c as u32 + (b - first) as u32));
            }
        }
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Où sont les noms des objets dans la cartouche.
pub enum Names {
    /// Cases de même taille : début, écart, longueur du nom.
    Even(usize, usize, usize),
    /// Noms à la suite, chacun fini par cet octet : début, fin.
    Row(usize, u8),
    /// Adresses des noms sur deux octets : début de la table, début de la banque, fin d'un nom.
    Table(usize, usize, u8),
}

/// Un rayon du sac.
pub enum Bag {
    /// Objet et quantité côte à côte : adresse, cases.
    Pairs(u32, u32),
    /// Objets d'un côté, quantités de l'autre : adresse des uns, des autres, cases.
    Split(u32, u32, u32),
    /// Un objet par case : adresse, cases, code d'une case vide.
    Each(u32, u32, u8),
    /// Une quantité pour chaque objet connu : adresse, nombre, premier nom.
    Counts(u32, u32, usize),
    /// Quantité et objet dans le même octet : adresse, cases, bits de l'objet, code d'une case vide.
    Packed(u32, u32, u8, u8),
    /// Les deux dans un mot, l'objet en bas : adresse, cases, bits de l'objet.
    Words(u32, u32, u32),
    /// Le sac propre à chacun, dans sa fiche : écart, cases, code d'une case vide.
    Carried(u32, u32, u8),
    /// Un bit par objet, le plus fort d'abord : adresse, octets, premier nom.
    Bits(u32, u32, usize),
}

/// Qui est dans l'équipe.
pub enum Who {
    /// Chacun a sa place, et sa jauge dit s'il est là.
    Filled,
    /// Liste des présents : adresse, nombre, numéro du premier.
    Listed(u32, u32, u8),
    /// Groupe de chacun : adresse, bits du groupe, adresse du groupe joué.
    Grouped(u32, u8, u32),
    /// Adresses des fiches des présents : adresse de la liste, nombre.
    Pointed(u32, u32),
}

/// D'où vient le nom de chacun.
pub enum Called {
    /// Dans la fiche : écart, longueur.
    Inside(u32, u32),
    /// Ailleurs : adresse, écart d'un nom à l'autre, longueur.
    Beside(u32, u32, u32),
    /// Toujours le même ; l'octet de la fiche dit lequel, sinon le rang.
    Fixed(Option<(u32, u8)>, &'static [&'static str]),
}

pub struct Team {
    at: u32,
    step: u32,
    seats: u32,
    who: Who,
    called: Called,
    /// Écarts dans la fiche : niveau, vie, vie maximale, magie, magie maximale.
    level: u32,
    /// Ajouté au niveau lu.
    raise: u8,
    hp: (u32, u32),
    /// La vie du moment, quand elle est ailleurs : adresse, écart.
    now: Option<(u32, u32)>,
    /// La magie tient sur un octet.
    low: bool,
    mp: Option<(u32, u32)>,
    /// Ce qu'il porte : intitulé, écart.
    worn: &'static [(&'static str, u32)],
    /// Code d'un emplacement vide.
    bare: u8,
    /// L'objet porté tient sur deux octets.
    wide: bool,
}
const TEAM: Team = Team { at: 0, step: 0, seats: 1, who: Who::Filled, called: Called::Inside(0, 0), level: 0, raise: 0, hp: (0, 0), now: None, low: false, mp: None, worn: &[], bare: 0, wide: false };

pub struct Sheet {
    pub system: &'static str,
    /// Ce qui la reconnaît dans la cartouche : le titre, ou les noms eux-mêmes, qui changent avec la langue.
    mark: &'static [(usize, &'static [u8])],
    letters: Letters,
    names: Names,
    /// Noms que la cartouche ne range pas avec les autres, à partir de `OWN`.
    own: &'static [&'static str],
    team: Option<Team>,
    bags: &'static [Bag],
    /// Rayons, par premier objet.
    shelves: &'static [(usize, &'static str, Icon)],
}

const OWN: usize = 512;

const FF6: Letters = Letters { runs: &[(0x80, 'A', 26), (0x9A, 'a', 26), (0xB4, '0', 10)], odd: &[(0xBE, "!"), (0xBF, "?"), (0xC0, "/"), (0xC3, "'"), (0xC4, "-"), (0xC5, "."), (0xFE, " "), (0xFF, " ")] };
const ASCII: Letters = Letters { runs: &[(0x20, ' ', 95)], odd: &[] };
const FF4: Letters = Letters { runs: &[(0x42, 'A', 26), (0x5C, 'a', 26), (0x80, '0', 10)], odd: &[(0xC0, "'"), (0xC1, "."), (0xC2, "-"), (0xFF, " ")] };

pub static SHEETS: &[Sheet] = &[
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"CHRONO TRIGGER")],
        letters: Letters { runs: &[(0xA0, 'A', 26), (0xBA, 'a', 26), (0xD4, '0', 10)], odd: &[(0xDE, "!"), (0xDF, "?"), (0xE3, "'"), (0xE4, "."), (0xEA, "-"), (0xFF, " ")] },
        names: Names::Even(0xC0B5E, 11, 11),
        own: &[],
        team: Some(Team {
            at: 0x7E2600, step: 0x50, seats: 7, who: Who::Listed(0x7E2980, 9, 0), called: Called::Beside(0x7E2C23, 6, 5),
            level: 0x12, hp: (3, 5), mp: Some((7, 9)), worn: &[("Arme", 0x29), ("Tête", 0x27), ("Corps", 0x28), ("Accessoire", 0x2A)], ..TEAM
        }),
        bags: &[Bag::Split(0x7E2400, 0x7E2500, 242)],
        shelves: &[(1, "Armes", Ammo), (91, "Tenues", Shield), (124, "Coiffes", Shield), (149, "Accessoires", Ring), (189, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"FINAL FANTASY 3")],
        letters: FF6, names: Names::Even(0x12B300, 13, 13),
        own: &[],
        team: Some(Team {
            at: 0x7E1600, step: 0x25, seats: 16, who: Who::Grouped(0x7E1850, 7, 0x7E1A6D), called: Called::Inside(2, 6),
            level: 8, hp: (9, 0xB), mp: Some((0xD, 0xF)), worn: &[("Arme", 0x1F), ("Autre main", 0x20), ("Tête", 0x21), ("Corps", 0x22), ("Relique", 0x23), ("Relique", 0x24)], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Split(0x7E1869, 0x7E1969, 255)],
        shelves: &[(0, "Armes", Ammo), (90, "Boucliers", Shield), (105, "Coiffes", Shield), (132, "Tenues", Shield), (163, "Outils", Star), (176, "Reliques", Ring), (231, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"FINAL FANTASY II ")],
        letters: FF4, names: Names::Even(0x78001, 9, 8),
        own: &[],
        team: Some(Team {
            at: 0x7E1000, step: 0x40, seats: 5, who: Who::Filled,
            called: Called::Fixed(Some((0, 0x1F)), &["", "Cecil", "Kain", "Rydia", "Tellah", "Edward", "Rosa", "Yang", "Palom", "Porom", "Tellah", "Cecil", "Tellah", "Yang", "Cid", "Kain", "Rosa", "Rydia", "Edge", "FuSoYa", "Kain", "Golbez"]),
            level: 2, hp: (7, 9), mp: Some((0xB, 0xD)), worn: &[("Main droite", 0x33), ("Main gauche", 0x35), ("Tête", 0x30), ("Corps", 0x31), ("Bras", 0x32)], ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E1440, 48)],
        shelves: &[(1, "Armes", Ammo), (0x61, "Boucliers", Shield), (0x6D, "Coiffes", Shield), (0x81, "Tenues", Shield), (0x9C, "Bras", Ring), (0xB0, "Objets", Flask), (0xFE, "", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"EARTH BOUND")],
        letters: Letters { runs: &[(0x71, 'A', 26), (0x91, 'a', 26), (0x60, '0', 10)], odd: &[(0x50, " "), (0x51, "!"), (0x57, "'"), (0x5D, "-"), (0x5E, "."), (0x5F, "/"), (0x90, "'")] },
        names: Names::Even(0x155000, 39, 25),
        own: &[],
        team: Some(Team {
            at: 0x7E99CE, step: 0x5F, seats: 4, who: Who::Listed(0x7E986F, 6, 1), called: Called::Inside(0, 5),
            level: 5, hp: (0x47, 0xA), mp: Some((0x4D, 0xC)), ..TEAM
        }),
        bags: &[Bag::Carried(0x23, 14, 0)],
        shelves: &[(1, "Objets", Icon::Bag)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"Secret of MANA"), (0xA88F9, b"\0\x9C\x8F\x8E\x82\x8F\x8E\0")],
        letters: Letters { runs: &[(0x81, 'a', 26), (0x9B, 'A', 26), (0xB5, '0', 10)], odd: &[(0x80, " "), (0xC2, "'"), (0xD8, "é"), (0xD9, "è")] },
        names: Names::Row(0xA88FA, 0), own: &[],
        team: Some(Team {
            at: 0x7EE000, step: 0x200, seats: 3, called: Called::Beside(0x7ECC00, 0xC, 6),
            level: 0x181, raise: 1, hp: (0x182, 0x184), low: true, mp: Some((0x186, 0x187)), ..TEAM
        }),
        bags: &[Bag::Packed(0x7ECC48, 12, 31, 0xFF)],
        shelves: &[(0, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"SECRET OF EVERMORE"), (0x41770, b"P\xE5tales\0")],
        letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[(0xE4, "è"), (0xE5, "é"), (0xE6, "ê"), (0xEB, "ï"), (0xD5, "ç")] },
        names: Names::Row(0x41770, 0),
        own: &["Cire", "Eau", "Vinaigre", "Racine", "Huile", "Champignon", "Poivron", "Météorite", "Calcaire", "Fer", "Poudre", "Graisse", "Plume", "Alcool", "Glace", "Cristal", "Argile", "Soufre", "Os", "Atlas", "Cendre", "Gland"],
        team: Some(Team {
            at: 0x7E0A35, step: 0x4A, seats: 2, called: Called::Fixed(None, &["Héros", "Chien"]),
            level: 0x1B, hp: (0, 0), now: Some((0x7E4EB3, 0xAE)), ..TEAM
        }),
        bags: &[Bag::Counts(0x7E2315, 8, 0), Bag::Counts(0x7E22FF, 22, OWN)],
        shelves: &[(0, "Objets", Flask), (OWN, "Ingrédients", Leaf)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"LUFIA II"), (0xF5DD3, b"No equip")],
        letters: ASCII, names: Names::Even(0xF5DD3, 12, 12), own: &[],
        team: Some(Team {
            who: Who::Pointed(0x7E0A80, 4), seats: 4, called: Called::Inside(0, 5),
            level: 0xE, hp: (0x11, 0x25), mp: Some((0x13, 0x27)), wide: true, worn: &[("Arme", 0x66), ("Corps", 0x68), ("Bouclier", 0x6A), ("Tête", 0x6C), ("Bague", 0x6E), ("Pierre", 0x70)], ..TEAM
        }),
        bags: &[Bag::Words(0x7E0A8D, 96, 0x1FF)],
        shelves: &[(1, "Objets", Flask), (54, "Armes", Ammo), (164, "Tenues", Shield), (227, "Boucliers", Shield), (272, "Coiffes", Shield), (323, "Bagues", Ring), (361, "Pierres", Star), (394, "Trésors", Key)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"SUPER MARIO RPG"), (0x3A46EF, b"\x7FWeapon")],
        letters: Letters { runs: ASCII.runs, odd: &[(0x7E, "'"), (0x7D, "-"), (0x81, ".")] },
        names: Names::Even(0x3A46F0, 15, 14), own: &[],
        team: Some(Team {
            at: 0x7FF800, called: Called::Fixed(None, &["Mario"]),
            hp: (1, 3), worn: &[("Arme", 0xC), ("Tenue", 0xD), ("Accessoire", 0xE)], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Each(0x7FF882, 29, 0xFF), Bag::Each(0x7FF864, 30, 0xFF), Bag::Each(0x7FF8A0, 15, 0xFF)],
        shelves: &[(5, "Armes", Ammo), (37, "Tenues", Shield), (74, "Accessoires", Ring), (96, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"MYSTIC QUEST LEGEND"), (0x63816, b"\x84\xAB")],
        letters: Letters { runs: &[(0x80, 'A', 26), (0xA0, 'a', 26)], odd: &[(0xFF, " "), (0x9A, "-"), (0xC2, "â"), (0xC5, "è"), (0xC6, "é"), (0xBE, "û")] },
        names: Names::Even(0x63816, 12, 12), own: &[],
        team: Some(Team {
            at: 0x7E1000, step: 0x80, seats: 2, called: Called::Inside(0, 8),
            level: 0x10, hp: (0x14, 0x16), ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E0E9E, 4), Bag::Bits(0x7E0EA6, 2, 0), Bag::Bits(0x7E1032, 2, 0x20), Bag::Bits(0x7E1035, 3, 0x2F), Bag::Bits(0x7E1038, 2, 0x14)],
        shelves: &[(0, "Trésors", Key), (0x10, "Objets", Flask), (0x14, "Magie", Star), (0x20, "Armes", Ammo), (0x2F, "Protections", Shield)],
    },
];

/// Fiche et mémoire d'un jeu de rôle connu.
pub struct Rpg { sheet: &'static Sheet, names: Vec<String> }

type Read<'a> = &'a dyn Fn(u32) -> u8;

impl Rpg {
    pub fn new(system: &str, rom: &[u8]) -> Option<Self> {
        let sheet = SHEETS.iter().find(|s| s.system == system && s.mark.iter().all(|(at, what)| rom.get(*at..).is_some_and(|r| r.starts_with(what))))?;
        Some(Self { sheet, names: names(sheet, rom) })
    }
    fn name(&self, i: usize) -> &str {
        if i >= OWN { self.sheet.own.get(i - OWN).copied().unwrap_or("") } else { self.names.get(i).map_or("", |n| n) }
    }
    fn seats(&self, t: &Team, read: Read) -> Vec<(u32, u32)> {
        let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]);
        // Rang et adresse de chacun.
        let place = |i: u32| (i, t.at + i * t.step);
        match t.who {
            Who::Filled => (0..t.seats).map(place).collect(),
            Who::Listed(at, n, first) => (0..n).map(|i| read(at + i).wrapping_sub(first) as u32).filter(|i| *i < t.seats).map(place).collect(),
            Who::Grouped(at, bits, now) => (0..t.seats).filter(|i| read(at + i) & bits != 0 && read(at + i) & bits == read(now) & bits).map(place).collect(),
            Who::Pointed(at, n) => (0..n).map(|i| (i, two(at + i * 2) as u32)).filter(|(_, a)| *a != 0).map(|(i, a)| (i, 0x7E0000 | a)).collect(),
        }
    }
    /// L'équipe ; vide tant que la partie n'a pas commencé.
    pub fn team(&self, read: Read) -> Vec<Monster> {
        let Some(t) = &self.sheet.team else { return vec![] };
        let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]) & 0x3FFF;
        self.seats(t, read).into_iter().filter_map(|(i, at)| {
            let (hp, hp_max, level) = (two(t.now.map_or(at + t.hp.0, |(a, step)| a + i * step)), two(at + t.hp.1), read(at + t.level).wrapping_add(t.raise));
            if hp_max == 0 || hp_max > 9999 || hp > 9999 || !(1..=99).contains(&level) {
                return None;
            }
            let bytes = |a: u32, n: u32| (0..n).map(|i| read(a + i)).collect::<Vec<_>>();
            let name = match t.called {
                Called::Inside(o, n) => self.sheet.letters.read(&bytes(at + o, n)),
                Called::Beside(a, step, n) => self.sheet.letters.read(&bytes(a + i * step, n)),
                Called::Fixed(by, list) => list.get(by.map_or(i as usize, |(o, bits)| (read(at + o) & bits) as usize))?.to_string(),
            };
            let worn = t.worn.iter().map(|(what, o)| (*what, if t.wide { two(at + o) as usize } else { read(at + o) as usize })).filter(|(_, i)| *i != t.bare as usize).map(|(what, i)| (what, self.name(i).to_string())).filter(|(_, n)| !n.is_empty()).collect();
            Some(Monster {
                species: name.clone(), name, level, hp, hp_max, status: (hp == 0).then_some("K.-O."), types: vec![], moves: vec![], picture: None, weak: vec![], secret: None,
                hero: Some(Hero { mp: t.mp.map(|(a, b)| if t.low { (read(at + a) as u16, read(at + b) as u16) } else { (two(at + a), two(at + b)) }).filter(|m| m.1 > 0), worn }),
            })
        }).collect()
    }
    /// Le sac, rangé.
    pub fn shelves(&self, read: Read) -> Vec<Shelf> {
        let mut have: Vec<(usize, u32)> = vec![];
        let each = |have: &mut Vec<(usize, u32)>, at: u32, n: u32, none: u8| (0..n).map(|i| read(at + i)).filter(|v| *v != none).for_each(|v| match have.iter_mut().find(|h| h.0 == v as usize) {
            Some(h) => h.1 += 1,
            None => have.push((v as usize, 1)),
        });
        for b in self.sheet.bags {
            match *b {
                Bag::Pairs(at, n) => have.extend((0..n).map(|i| (read(at + i * 2) as usize, read(at + i * 2 + 1) as u32))),
                Bag::Split(at, to, n) => have.extend((0..n).map(|i| (read(at + i) as usize, read(to + i) as u32))),
                Bag::Each(at, n, none) => each(&mut have, at, n, none),
                Bag::Carried(o, n, none) => self.sheet.team.iter().flat_map(|t| self.seats(t, read)).for_each(|(_, at)| each(&mut have, at + o, n, none)),
                Bag::Counts(at, n, first) => have.extend((0..n).map(|i| (first + i as usize, read(at + i) as u32))),
                Bag::Packed(at, n, bits, none) => have.extend((0..n).map(|i| read(at + i)).filter(|v| *v != none).map(|v| ((v & bits) as usize, (v >> bits.count_ones()) as u32))),
                Bag::Words(at, n, bits) => have.extend((0..n).map(|i| read(at + i * 2) as u32 | (read(at + i * 2 + 1) as u32) << 8).map(|v| ((v & bits) as usize, v >> bits.count_ones()))),
                Bag::Bits(at, n, first) => have.extend((0..n * 8).filter(|i| read(at + i / 8) & 0x80 >> (i % 8) != 0).map(|i| (first + i as usize, 1))),
            }
        }
        have.retain(|(i, n)| (1..=250).contains(n) && !self.name(*i).is_empty());
        let s = self.sheet.shelves;
        s.iter().enumerate().filter_map(|(k, (first, title, icon))| {
            // Un rayon sans nom : ce que le jeu range là sans que ce soient des objets.
            if title.is_empty() { return None }
            let end = s.get(k + 1).map_or(usize::MAX, |n| n.0);
            let things: Vec<Thing> = have.iter().filter(|h| (*first..end).contains(&h.0)).map(|(i, n)| Thing { count: *n, ..Thing::found(self.name(*i), true) }).collect();
            (!things.is_empty()).then_some(Shelf { title, icon: *icon, things })
        }).collect()
    }
}

/// Tous les noms, lus une fois pour toutes.
fn names(s: &Sheet, rom: &[u8]) -> Vec<String> {
    let read = |b: &[u8]| s.letters.read(b);
    let upto = |at: usize, end: u8| rom.get(at..).map(|r| &r[..r.iter().take(40).position(|b| *b == end).unwrap_or(0)]).unwrap_or(&[]);
    match s.names {
        Names::Even(at, step, n) => (0..OWN).map(|i| rom.get(at + i * step..at + i * step + n).map_or(String::new(), |b| read(&b[..b.iter().position(|b| *b == 0).unwrap_or(n)]))).collect(),
        Names::Row(at, end) => {
            let mut at = at;
            (0..OWN).map(|_| { let b = upto(at, end); at += b.len() + 1; read(b) }).collect()
        }
        Names::Table(at, bank, end) => (0..OWN).map(|i| rom.get(at + i * 2..at + i * 2 + 2).map_or(String::new(), |p| read(upto(bank + u16::from_le_bytes([p[0], p[1]]) as usize, end)))).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn game(system: &str, title: &str) -> &'static Sheet {
        SHEETS.iter().find(|s| s.system == system && s.mark[0].1.starts_with(title.as_bytes())).unwrap()
    }
    /// Cartouche inventée : le titre, et les noms donnés rangés comme dans le jeu.
    fn rom(s: &Sheet, items: &[(usize, &[u8])]) -> Vec<u8> {
        let mut rom = vec![0; 0x400000];
        s.mark.iter().for_each(|(at, what)| rom[*at..at + what.len()].copy_from_slice(what));
        let Names::Even(at, step, _) = s.names else { panic!() };
        items.iter().for_each(|(i, n)| rom[at + i * step..at + i * step + n.len()].copy_from_slice(n));
        rom
    }

    #[test]
    fn reads_the_team_and_the_bag_of_chrono_trigger() {
        let r = Rpg::new("snes", &rom(game("snes", "CHRONO"), &[(1, &[0xB6, 0xC8, 0xC8, 0xBD]), (0xBD, &[0xB3, 0xC8, 0xC7])])).unwrap();
        let mut ram: HashMap<u32, u8> = (0..9).map(|i| (0x7E2980 + i, 0x80)).collect();
        let empty = ram.clone();
        assert!(r.team(&|a| *empty.get(&a).unwrap_or(&0)).is_empty());
        ram.extend([(0x7E2980, 0), (0x7E2603, 60), (0x7E2605, 70), (0x7E2607, 8), (0x7E2609, 8), (0x7E2612, 1), (0x7E2629, 1), (0x7E2C23, 0xA0), (0x7E2C24, 0xBB)]);
        ram.extend([(0x7E2400, 0xBD), (0x7E2500, 5), (0x7E2401, 0xBD), (0x7E2501, 0)]);
        let read = |a: u32| *ram.get(&a).unwrap_or(&0);
        let team = r.team(&read);
        assert_eq!((team.len(), team[0].name.as_str(), team[0].hp, team[0].hp_max, team[0].level), (1, "Ab", 60, 70, 1));
        let h = team[0].hero.as_ref().unwrap();
        assert_eq!((h.mp, h.worn.clone()), (Some((8, 8)), vec![("Arme", "Wood".to_string())]));
        let bag = r.shelves(&read);
        assert_eq!((bag.len(), bag[0].title, bag[0].things.len(), bag[0].things[0].count), (1, "Objets", 1, 5));
    }

    #[test]
    fn reads_an_item_and_its_count_in_one_word() {
        let r = Rpg::new("snes", &rom(game("snes", "LUFIA II"), &[(4, b"Ex-Potion"), (300, b"Fury ribbon")])).unwrap();
        // 5 potions, puis un ruban dont le numéro dépasse un octet.
        let ram = HashMap::from([(0x7E0A8D, 4u8), (0x7E0A8E, 5 << 1), (0x7E0A8F, 44), (0x7E0A90, 1 << 1 | 1)]);
        let bag = r.shelves(&|a| *ram.get(&a).unwrap_or(&0));
        let all: Vec<_> = bag.iter().map(|s| (s.title, s.things[0].count)).collect();
        assert_eq!(all, [("Objets", 5), ("Coiffes", 1)]);
    }

    #[test]
    fn ignores_an_unknown_cartridge() {
        assert!(Rpg::new("snes", &vec![0; 0x400000]).is_none());
        assert!(Rpg::new("snes", &[]).is_none());
        assert!(Rpg::new("nes", &rom(game("snes", "CHRONO"), &[])).is_none());
    }

    #[test]
    fn keeps_shelves_in_order() {
        for s in SHEETS {
            assert!(s.shelves.windows(2).all(|w| w[0].0 < w[1].0), "{:?}", s.mark[0]);
        }
    }
}
