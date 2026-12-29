//! Pokémon Rouge, Bleu, Jaune, Or, Argent et Cristal, versions américaines.
//! Les adresses sont celles documentées par les désassemblages de pret.

use crate::pokemon_gfx as gfx;
use crate::{Battle, Fact, Gb, Guide, Icon, Map, Mark, MarkKind, Monster, Move, Order, Picture, Status, Type, rgb15};
use emu_core::{Button, Core, Frame, Pad};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Banque et adresse dans la cartouche.
type Rom = (u8, u16);

struct Game {
    second: bool,
    /// Preuve que c'est bien cette version : un texte à une adresse connue.
    proof: (Rom, &'static [u8]),
    species: Rom,
    moves: Rom,
    move_names: Rom,
    item_names: Rom,
    stats: Rom,
    matchups: Rom,
    /// Noms des lieux. Première génération : extérieurs, puis intérieurs.
    places: [Rom; 2],
    /// Première : ordre du Pokédex, palettes par espèce, couleurs. Seconde : palettes, images.
    art: [Rom; 3],
    tilemap: u16,
    blocks: u16,
    map: u16,
    /// Position : y puis x.
    at: u16,
    /// Hauteur puis largeur, en blocs.
    size: u16,
    /// Banque des cases, dans la forme propre à chaque génération.
    tileset: u16,
    /// Seconde génération : pointeur des couleurs des cases, et sa banque ; palettes du fond.
    colors: (u16, u8),
    palettes: (usize, u16),
    party: u16,
    party_names: u16,
    battle: u16,
    mine: u16,
    mine_name: u16,
    enemy: u16,
    enemy_name: u16,
    money: u16,
    badges: (u16, u16),
    caught: u16,
    time: u16,
    bag: u16,
}

const RED: Game = Game {
    second: false,
    proof: ((0x07, 0x421E), &[0x91, 0x87, 0x98, 0x83, 0x8E, 0x8D]),
    species: (0x07, 0x421E), moves: (0x0E, 0x4000), move_names: (0x2C, 0x4000), item_names: (0x01, 0x472B),
    stats: (0x0E, 0x43DE), matchups: (0x0F, 0x6474), places: [(0x1C, 0x5313), (0x1C, 0x5382)],
    art: [(0x10, 0x5024), (0x1C, 0x65C8), (0x1C, 0x6660)],
    tilemap: 0xC3A0, blocks: 0xC6E8, map: 0xD35E, at: 0xD361, size: 0xD368, tileset: 0xD52B, colors: (0, 0), palettes: (0, 0),
    party: 0xD163, party_names: 0xD2B5, battle: 0xD057, mine: 0xD014, mine_name: 0xD009, enemy: 0xCFE5, enemy_name: 0xCFDA,
    money: 0xD347, badges: (0xD356, 0), caught: 0xD2F7, time: 0xDA41, bag: 0xD31D,
};
const YELLOW: Game = Game {
    proof: ((0x3A, 0x4000), &[0x91, 0x87, 0x98, 0x83, 0x8E, 0x8D]),
    species: (0x3A, 0x4000), move_names: (0x2F, 0x4000), item_names: (0x01, 0x45B7), matchups: (0x0F, 0x65FA),
    places: [(0x1C, 0x539C), (0x1C, 0x540B)], art: [(0x10, 0x50B1), (0x1C, 0x6921), (0x1C, 0x69B9)],
    map: 0xD35D, at: 0xD360, size: 0xD367, tileset: 0xD52A, party: 0xD162, party_names: 0xD2B4, battle: 0xD056,
    mine: 0xD013, mine_name: 0xD008, enemy: 0xCFE4, enemy_name: 0xCFD9, money: 0xD346, badges: (0xD355, 0),
    caught: 0xD2F6, time: 0xDA40, bag: 0xD31C,
    ..RED
};
const CRYSTAL: Game = Game {
    second: true,
    proof: ((0x14, 0x7384), &[0x81, 0x94, 0x8B, 0x81, 0x80, 0x92]),
    species: (0x14, 0x7384), moves: (0x10, 0x5AFB), move_names: (0x72, 0x5F29), item_names: (0x72, 0x4000),
    stats: (0x14, 0x5424), matchups: (0x0D, 0x4BB1), places: [(0x25, 0x4000), (0x72, 0x68C3)],
    art: [(0x02, 0x68CE), (0x48, 0x4000), (0, 0)],
    tilemap: 0xC4A0, blocks: 0xC800, map: 0xDCB5, at: 0xDCB7, size: 0xD19E, tileset: 0xD1D9, colors: (0xD1E6, 0x13), palettes: (5, 0xD000),
    party: 0xDCD7, party_names: 0xDE41, battle: 0xD22D, mine: 0xC62C, mine_name: 0xC621, enemy: 0xD206, enemy_name: 0xC616,
    money: 0xD84E, badges: (0xD857, 0xD858), caught: 0xDE99, time: 0xD4C4, bag: 0xD892,
};
const GOLD: Game = Game {
    proof: ((0x6C, 0x4B74), &[0x81, 0x94, 0x8B, 0x81, 0x80, 0x92]),
    species: (0x6C, 0x4B74), moves: (0x10, 0x5AFE), move_names: (0x6C, 0x5574), item_names: (0x6C, 0x4000),
    stats: (0x14, 0x5B0B), matchups: (0x0D, 0x4D01), places: [(0x25, 0x40ED), (0x24, 0x6382)],
    art: [(0x02, 0x6D3D), (0x12, 0x4000), (0, 0)],
    tilemap: 0xC3A0, blocks: 0xC700, map: 0xDA00, at: 0xDA02, size: 0xD087, tileset: 0xD0C2, colors: (0xD0CF, 0x02), palettes: (1, 0xC200),
    party: 0xDA22, party_names: 0xDB8C, battle: 0xD116, mine: 0xCB0C, mine_name: 0xCB01, enemy: 0xD0EF, enemy_name: 0xCAF6,
    money: 0xD573, badges: (0xD57C, 0xD57D), caught: 0xDBE4, time: 0xD1EB, bag: 0xD5B7,
    ..CRYSTAL
};

pub fn detect(core: &dyn Core) -> Option<Box<dyn Guide>> {
    let gb = Gb::new(core)?;
    if !gb.title().starts_with(b"POKEMON") && !gb.title().starts_with(b"PM_CRYSTAL") {
        return None;
    }
    let game = [RED, YELLOW, CRYSTAL, GOLD].into_iter()
        .find(|g| g.proof.1.iter().enumerate().all(|(i, b)| gb.rom(g.proof.0.0, g.proof.0.1 + i as u16) == *b))?;
    Some(Box::new(Pokemon { game, status: Status::default(), corner: (0, 0), map_key: 0, map_base: 0, moved: (0, 0), settled: 0, calm: (0, 0), place: (0, 0), since: 0, pictures: HashMap::new(), pilot: None }))
}

struct Pilot { order: Order, held: u8, rest: u8, button: Button, left: u16, done: bool }

pub struct Pokemon {
    game: Game,
    status: Status,
    /// Bordure vide retirée à gauche et en haut de la carte.
    corner: (usize, usize),
    map_key: u64,
    /// La même, sans les cases animées.
    map_base: u64,
    moved: (u8, u8),
    /// Relevés faits depuis que le joueur est sur ce lieu.
    settled: u32,
    /// Dernier contenu relevé, et depuis combien de relevés il n'a pas changé.
    calm: (u64, u32),
    /// Lieu relevé en dernier, et nombre de relevés depuis qu'on y est.
    place: (u8, u8),
    since: u32,
    pictures: HashMap<u8, Option<Arc<Picture>>>,
    pilot: Option<Pilot>,
}

pub(crate) fn kind(id: u8) -> Type {
    let (name, color) = match id {
        0 => ("Normal", [0x9A, 0x9B, 0x86]),
        1 => ("Combat", [0xC8, 0x4A, 0x42]),
        2 => ("Vol", [0x8C, 0x9E, 0xE0]),
        3 => ("Poison", [0xA4, 0x55, 0xB0]),
        4 => ("Sol", [0xC9, 0xA3, 0x4E]),
        5 => ("Roche", [0xAD, 0x9A, 0x5B]),
        7 => ("Insecte", [0x92, 0xA8, 0x2C]),
        8 => ("Spectre", [0x70, 0x5C, 0x9C]),
        9 => ("Acier", [0x8B, 0x9C, 0xB2]),
        0x14 => ("Feu", [0xE8, 0x7A, 0x36]),
        0x15 => ("Eau", [0x4B, 0x8C, 0xE0]),
        0x16 => ("Plante", [0x5C, 0xAE, 0x4C]),
        0x17 => ("Électrik", [0xE3, 0xB9, 0x2C]),
        0x18 => ("Psy", [0xE8, 0x5C, 0x8A]),
        0x19 => ("Glace", [0x5F, 0xBF, 0xC4]),
        0x1A => ("Dragon", [0x6A, 0x5A, 0xE0]),
        0x1B => ("Ténèbres", [0x6E, 0x5B, 0x4F]),
        _ => ("???", [0x70, 0x70, 0x70]),
    };
    Type { name, color }
}

/// Texte des jeux américains, jusqu'à la marque de fin.
fn text(read: impl Fn(u16) -> u8, max: u16) -> String {
    let mut s = String::new();
    for c in (0..max).map(read) {
        match c {
            0x50 => break,
            0x80..=0x99 => s.push((b'A' + c - 0x80) as char),
            0xA0..=0xB9 => s.push((b'a' + c - 0xA0) as char),
            0xF6..=0xFF => s.push((b'0' + c - 0xF6) as char),
            0x7F | 0x1F | 0x4E | 0x22 => s.push(' '),
            0x54 | 0x24 => s.push_str("POKé"),
            0x9A => s.push('('), 0x9B => s.push(')'), 0x9C => s.push(':'),
            0xE0 => s.push('\''), 0xE3 => s.push('-'), 0xE6 => s.push('?'), 0xE7 => s.push('!'),
            0xE8 => s.push('.'), 0xEF => s.push('♂'), 0xF5 => s.push('♀'), 0xF4 => s.push(','), 0xF3 => s.push('/'),
            0xBA | 0xEA => s.push('é'),
            0xBD | 0xD4 => s.push_str("'s"),
            0xE1 => s.push_str("PK"), 0xE2 => s.push_str("MN"),
            _ => {}
        }
    }
    s
}

/// Rang `n` d'une liste de textes mis bout à bout.
fn listed(gb: Gb, list: Rom, n: u8) -> String {
    let mut at = list.1;
    for _ in 0..n {
        while gb.rom(list.0, at) != 0x50 && at < 0x7FFF {
            at += 1;
        }
        at += 1;
    }
    text(|i| gb.rom(list.0, at.wrapping_add(i)), 16)
}

/// Pokémon en forme brute, commune aux deux générations.
struct Raw { species: u8, level: u8, hp: u16, hp_max: u16, status: u8, types: [u8; 2], moves: [u8; 4], pp: [u8; 4] }

const ORDER: [(u8, u8); 4] = [(9, 14), (15, 14), (9, 16), (15, 16)];
const CURSOR: u8 = 0xED;

impl Pokemon {
    fn species_name(&self, gb: Gb, id: u8) -> String {
        let (bank, at) = self.game.species;
        text(|i| gb.rom(bank, at + (id as u16 - 1) * 10 + i), 10)
    }

    /// Fiche d'espèce dans la cartouche.
    fn stats(&self, gb: Gb, id: u8) -> Rom {
        let (bank, at) = self.game.stats;
        if self.game.second {
            return (bank, at + (id as u16 - 1) * 32);
        }
        let dex = gb.rom(self.game.art[0].0, self.game.art[0].1 + id as u16 - 1);
        // Mew est rangé à part dans Rouge et Bleu.
        if dex == 151 && self.game.map == RED.map { (0x01, 0x425B) } else { (bank, at + (dex.max(1) as u16 - 1) * 28) }
    }

    fn picture(&mut self, gb: Gb, id: u8) -> Option<Arc<Picture>> {
        if let Some(p) = self.pictures.get(&id) {
            return p.clone();
        }
        let p = self.unpack(gb, id).map(Arc::new);
        self.pictures.insert(id, p.clone());
        p
    }

    fn unpack(&self, gb: Gb, id: u8) -> Option<Picture> {
        let art = &self.game.art;
        let (bank, at) = self.stats(gb, id);
        if self.game.second {
            // Zarbi a une image par lettre, rangée ailleurs.
            if id == 201 {
                return None;
            }
            let side = (gb.rom(bank, at + 17) & 15) as usize;
            let p = art[1].1 + (id as u16 - 1) * 6;
            let b = gb.rom(art[1].0, p);
            let b = match b {
                _ if self.game.map == CRYSTAL.map => b.wrapping_add(0x36),
                0x13 => 0x1F, 0x14 => 0x20, 0x1F => 0x2E,
                b => b,
            };
            let data = gfx::unpack_lz(gb, b, gb.rom16(art[1].0, p + 1), side * side * 16);
            if !(5..=7).contains(&side) || data.len() < side * side * 16 {
                return None;
            }
            let c = |i: u16| rgb15(gb.rom16(art[0].0, art[0].1 + id as u16 * 8 + i * 2));
            let colors = [[255; 4], c(0), c(1), [0, 0, 0, 255]];
            return Some(gfx::paint(side, side, &gfx::tiles_by_column(&data, side, side), colors));
        }
        let front = gb.rom16(bank, at + 11);
        let yellow = self.game.map == YELLOW.map;
        let pic = match id {
            0x15 if !yellow => 0x01,
            0..=0x1E => 0x09,
            0x1F..=0x49 => 0x0A,
            0x4A..=0x73 => 0x0B,
            0x74..=0x98 => 0x0C,
            _ => 0x0D,
        };
        let (tw, th, px) = gfx::unpack_first(gb, pic, front)?;
        let dex = gb.rom(art[0].0, art[0].1 + id as u16 - 1);
        let pal = gb.rom(art[1].0, art[1].1 + dex as u16);
        let colors = std::array::from_fn(|i| rgb15(gb.rom16(art[2].0, art[2].1 + pal as u16 * 8 + i as u16 * 2)));
        Some(gfx::paint(tw, th, &px, colors))
    }

    /// Effet d'un type sur un autre, en quarts.
    fn effect(&self, gb: Gb, attack: u8, target: [u8; 2]) -> u8 {
        let (bank, mut at) = self.game.matchups;
        let mut k = 4u32;
        loop {
            match gb.rom(bank, at) {
                0xFF => return k as u8,
                // Séparateur : la suite ne vaut que pour Clairvoyance.
                0xFE => return k as u8,
                a => {
                    let d = gb.rom(bank, at + 1);
                    if a == attack && (d == target[0] || d == target[1] && target[0] != target[1]) {
                        k = k * gb.rom(bank, at + 2) as u32 / 10;
                    }
                }
            }
            at += 3;
            if at > 0x7FF0 {
                return k as u8;
            }
        }
    }

    fn monster(&mut self, gb: Gb, r: &Raw, name: String, against: Option<[u8; 2]>) -> Monster {
        let (size, second) = if self.game.second { (7, true) } else { (6, false) };
        let moves = r.moves.iter().zip(r.pp).filter(|(m, _)| **m != 0).map(|(m, pp)| {
            let (bank, at) = self.game.moves;
            let at = at + (*m as u16 - 1) * size;
            let (power, t, acc, base) = (gb.rom(bank, at + 2), gb.rom(bank, at + 3), gb.rom(bank, at + 4), gb.rom(bank, at + 5));
            Move {
                name: listed(gb, self.game.move_names, m - 1),
                kind: kind(t), power,
                accuracy: (acc as u32 * 100).div_ceil(256) as u8,
                pp: pp & 63, pp_max: base + base / 5 * (pp >> 6),
                effect: against.filter(|_| power > 0).map(|a| self.effect(gb, t, a)),
            }
        }).collect();
        let mut types = vec![kind(r.types[0])];
        if r.types[1] != r.types[0] {
            types.push(kind(r.types[1]));
        }
        let all = [0, 1, 2, 3, 4, 5, 7, 8, 9, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B];
        let mut weak: Vec<_> = all.into_iter().filter(|t| second || !matches!(t, 9 | 0x1B))
            .map(|t| (kind(t), self.effect(gb, t, r.types))).filter(|w| w.1 > 4).collect();
        weak.sort_by_key(|w| std::cmp::Reverse(w.1));
        let status = match r.status {
            _ if r.hp == 0 => Some("K.O."),
            0 => None,
            s if s & 7 != 0 => Some("Sommeil"),
            s if s & 8 != 0 => Some("Poison"),
            s if s & 16 != 0 => Some("Brûlure"),
            s if s & 32 != 0 => Some("Gel"),
            _ => Some("Paralysie"),
        };
        let species = self.species_name(gb, r.species);
        Monster {
            name: if name.is_empty() { species.clone() } else { name },
            species, level: r.level, hp: r.hp, hp_max: r.hp_max, status, types, moves,
            picture: self.picture(gb, r.species), weak,
        }
    }

    fn valid(&self, gb: Gb, species: u8, level: u8) -> bool {
        let known = if self.game.second { species <= 251 } else {
            species <= 190 && (1..=151).contains(&gb.rom(self.game.art[0].0, self.game.art[0].1 + species.max(1) as u16 - 1))
        };
        species != 0 && known && (1..=100).contains(&level)
    }

    fn party(&mut self, gb: Gb) -> Vec<Monster> {
        let at = self.game.party;
        let count = gb.ram(at) as u16;
        if count > 6 {
            return vec![];
        }
        let size = if self.game.second { 48 } else { 44 };
        (0..count).filter_map(|i| {
            let p = at + 8 + i * size;
            let four = |o: u16| [0, 1, 2, 3].map(|k| gb.ram(p + o + k));
            let species = gb.ram(p);
            let r = if self.game.second {
                let level = gb.ram(p + 31);
                self.valid(gb, species, level).then(|| {
                    let (b, s) = self.stats(gb, species);
                    Raw { species, level, hp: gb.big(p + 34), hp_max: gb.big(p + 36), status: gb.ram(p + 32), types: [gb.rom(b, s + 7), gb.rom(b, s + 8)], moves: four(2), pp: four(23) }
                })
            } else {
                let level = gb.ram(p + 33);
                self.valid(gb, species, level).then(|| Raw {
                    species, level, hp: gb.big(p + 1), hp_max: gb.big(p + 34), status: gb.ram(p + 4), types: [gb.ram(p + 5), gb.ram(p + 6)], moves: four(8), pp: four(29),
                })
            }?;
            let n = self.game.party_names + i * 11;
            let name = text(|k| gb.ram(n + k), 11);
            Some(self.monster(gb, &r, name, None))
        }).collect()
    }

    fn fighter(&self, gb: Gb, p: u16) -> Option<Raw> {
        let species = gb.ram(p);
        let four = |o: u16| [0, 1, 2, 3].map(|k| gb.ram(p + o + k));
        let r = if self.game.second {
            Raw { species, level: gb.ram(p + 13), hp: gb.big(p + 16), hp_max: gb.big(p + 18), status: gb.ram(p + 14), types: [gb.ram(p + 30), gb.ram(p + 31)], moves: four(2), pp: four(8) }
        } else {
            Raw { species, level: gb.ram(p + 14), hp: gb.big(p + 1), hp_max: gb.big(p + 15), status: gb.ram(p + 4), types: [gb.ram(p + 5), gb.ram(p + 6)], moves: four(8), pp: four(25) }
        };
        (self.valid(gb, species, r.level) && r.hp_max > 0).then_some(r)
    }

    fn tile(&self, gb: Gb, x: u8, y: u8) -> u8 {
        gb.ram(self.game.tilemap + y as u16 * 20 + x as u16)
    }
    /// Curseur du menu de combat, ou rang de l'attaque pointée.
    fn menu(&self, gb: Gb) -> Option<usize> {
        // Le coin du cadre distingue ce menu d'un texte.
        (self.tile(gb, 8, 12) == 0x79).then(|| ORDER.iter().position(|&(x, y)| self.tile(gb, x, y) == CURSOR)).flatten()
    }
    fn attack_menu(&self, gb: Gb) -> Option<usize> {
        (self.tile(gb, 4, 12) == 0x79 || self.tile(gb, 4, 12) == 0x7A).then(|| (0..4).position(|i| self.tile(gb, 5, 13 + i) == CURSOR)).flatten()
    }

    fn battle(&mut self, gb: Gb) -> Option<Battle> {
        let mode = gb.ram(self.game.battle);
        if !matches!(mode, 1 | 2) {
            return None;
        }
        let (enemy, mine) = (self.fighter(gb, self.game.enemy)?, self.fighter(gb, self.game.mine)?);
        let (en, mn) = (self.game.enemy_name, self.game.mine_name);
        let mut foe = self.monster(gb, &enemy, text(|k| gb.ram(en + k), 11), None);
        // Le jeu ne dit pas ce que sait faire l'adversaire : nous non plus.
        foe.moves.clear();
        let mine = self.monster(gb, &mine, text(|k| gb.ram(mn + k), 11), Some(enemy.types));
        let ready = self.pilot.is_none() && (self.menu(gb).is_some() || self.attack_menu(gb).is_some());
        Some(Battle { enemy: foe, mine, trainer: mode == 2, ready })
    }

    fn place(&self, gb: Gb) -> String {
        let [a, b] = self.game.places;
        let name = |bank: u8, p: u16| text(|i| gb.rom(bank, p.wrapping_add(i)), 24);
        if self.game.second {
            let (group, n) = (gb.ram(self.game.map), gb.ram(self.game.map + 1));
            if group == 0 || n == 0 {
                return String::new();
            }
            let maps = gb.rom16(a.0, a.1 + (group as u16 - 1) * 2);
            let mark = gb.rom(a.0, maps.wrapping_add((n as u16 - 1) * 9 + 5)) as u16;
            return name(b.0, gb.rom16(b.0, b.1 + mark * 4 + 2));
        }
        let map = gb.ram(self.game.map);
        if map < 0x25 {
            return name(a.0, gb.rom16(a.0, a.1 + map as u16 * 3 + 1));
        }
        let mut at = b.1;
        while gb.rom(b.0, at) != 0xFF && map >= gb.rom(b.0, at) {
            at += 4;
        }
        name(b.0, gb.rom16(b.0, at + 2))
    }

    /// Dessine le lieu entier, avec l'amorce des lieux voisins que le jeu garde autour.
    fn draw(&self, gb: Gb, colors: &[[u8; 4]]) -> Option<Picture> {
        let (h, w) = (gb.ram(self.game.size) as usize, gb.ram(self.game.size + 1) as usize);
        if !(1..=60).contains(&w) || !(1..=90).contains(&h) || (w + 6) * (h + 6) > 0x600 {
            return None;
        }
        let (bw, bh) = (w + 6, h + 6);
        let t = self.game.tileset;
        let second = self.game.second;
        // Seconde génération : les cases sont compressées dans la cartouche, mais déjà en mémoire vidéo.
        let (gfx, defs) = if second {
            ((0, 0), (gb.ram(t + 3), gb.ram16(t + 4)))
        } else {
            let bank = gb.ram(t);
            ((bank, gb.ram16(t + 3)), (bank, gb.ram16(t + 1)))
        };
        let attrs = gb.ram16(self.game.colors.0);
        let pals: Vec<[u8; 4]> = (0..32u16).map(|i| {
            let (bank, at) = self.game.palettes;
            let c = u16::from_le_bytes([gb.ram_bank(bank, at + i * 2), gb.ram_bank(bank, at + i * 2 + 1)]) & 0x7FFF;
            // Avec le rendu d'écran choisi par l'utilisateur ; sur Game Boy simple, les couleurs du jeu.
            colors.get(c as usize).copied().unwrap_or(rgb15(c))
        }).collect();
        // Fondu au blanc ou au noir en cours.
        if second && pals.iter().all(|c| *c == pals[0]) {
            return None;
        }
        let grey = [[0xF2, 0xF2, 0xEC, 255], [0xB4, 0xBE, 0xB4, 255], [0x6A, 0x7A, 0x78, 255], [0x24, 0x2C, 0x34, 255]];
        let shades = if colors.len() == 12 { &colors[..4] } else { &grey };
        let stride = bw * 32;
        let mut rgba = vec![0; stride * bh * 32 * 4];
        for by in 0..bh {
            for bx in 0..bw {
                let block = gb.ram(self.game.blocks + (by * bw + bx) as u16) as u16;
                for cell in 0..16u16 {
                    let id = gb.rom(defs.0, defs.1.wrapping_add(block * 16 + cell));
                    let (mut pal, mut data) = (0, [0; 16]);
                    if second {
                        let a = gb.rom(self.game.colors.1, attrs.wrapping_add(id as u16 / 2)) >> (4 * (id & 1));
                        pal = (a & 7) as usize;
                        let base = if a & 8 != 0 { 0x3000 + (id as usize & 0x7F) * 16 } else { (0x1000 + id as i8 as isize * 16) as usize };
                        data.copy_from_slice(gb.vram.get(base..base + 16)?);
                    } else {
                        data = std::array::from_fn(|i| gb.rom(gfx.0, gfx.1.wrapping_add(id as u16 * 16 + i as u16)));
                    }
                    let (ox, oy) = (bx * 32 + cell as usize % 4 * 8, by * 32 + cell as usize / 4 * 8);
                    for y in 0..8 {
                        for x in 0..8 {
                            let bit = |b: u8| (b >> (7 - x) & 1) as usize;
                            let c = bit(data[y * 2]) | bit(data[y * 2 + 1]) << 1;
                            let color = if second { pals[pal * 4 + c] } else { shades[c] };
                            let at = ((oy + y) * stride + ox + x) * 4;
                            rgba[at..at + 4].copy_from_slice(&color);
                        }
                    }
                }
            }
        }
        Some(Picture { width: stride, height: bh * 32, rgba })
    }

    fn update_map(&mut self, gb: Gb, colors: &[[u8; 4]]) {
        let g = &self.game;
        let (y, x) = (gb.ram(g.at), gb.ram(g.at + 1));
        let place = (gb.ram(g.map), if g.second { gb.ram(g.map + 1) } else { 0 });
        let (h, w) = (gb.ram(g.size), gb.ram(g.size + 1));
        let mut hash = DefaultHasher::new();
        (place, w, h, colors.iter().step_by(1 + colors.len() / 12).collect::<Vec<_>>()).hash(&mut hash);
        (0..(w as u16 + 6) * (h as u16 + 6)).for_each(|i| gb.ram(g.blocks.wrapping_add(i)).hash(&mut hash));
        if g.second {
            (0..64).for_each(|i| gb.ram_bank(g.palettes.0, g.palettes.1 + i).hash(&mut hash));
        }
        let base = hash.finish();
        if g.second {
            // Une partie des cases : elles arrivent en mémoire vidéo après le reste.
            // L'eau et les fleurs s'y animent : elles ne comptent pas pour juger du calme.
            gb.vram.get(0x1000..0x1600).hash(&mut hash);
        }
        let key = hash.finish();
        // Les menus effacent la mémoire vidéo : on ne redessine qu'en marchant.
        self.settled = if (x, y) != self.moved { self.settled + 1 } else { self.settled };
        let fresh = self.moved != (x, y);
        self.moved = (x, y);
        self.calm = if self.calm.0 == base { (base, self.calm.1 + 1) } else { (base, 0) };
        // Lieu tout juste atteint : aucun menu n'est encore ouvert. Ses données arrivent
        // en plusieurs fois, on redessine donc à chaque pause pendant quelques instants.
        self.since += 1;
        if place != self.place {
            (self.place, self.since) = (place, 0);
        }
        let calm = self.calm.1 > 5 && (self.since < 45 || self.status.map.is_none());
        let walk = fresh && self.settled > 1 && self.since >= 45 && (self.since < 300 || base != self.map_base);
        if key != self.map_key && (calm || walk) {
            if let Some((p, corner)) = self.draw(gb, colors).map(trim) {
                self.corner = corner;
                (self.map_key, self.map_base) = (key, base);
                let title = self.place(gb);
                self.status.map = Some(Map { place: crate::place_id(&title, &p), origin: [0.0; 2], step: 1.0, title, image: Arc::new(p), version: key, marks: vec![], view: None });
            }
        }
        let g = &self.game;
        if let Some(m) = &mut self.status.map {
            let (cx, cy) = (104.0 - self.corner.0 as f32, 104.0 - self.corner.1 as f32);
            let at = |x: f32, y: f32, kind| Mark { x: cx + x * 16.0, y: cy + y * 16.0, kind };
            m.marks.clear();
            if !g.second {
                // Personnages présents, la place 0 étant celle du joueur.
                for i in 1..16u16 {
                    let (pic, my, mx) = (gb.ram(0xC100 + i * 16), gb.ram(0xC204 + i * 16), gb.ram(0xC205 + i * 16));
                    // 0xFF : personnage retiré ou hors de l'écran, sans position sûre.
                    if pic != 0 && gb.ram(0xC102 + i * 16) != 0xFF && my >= 4 && mx >= 4 {
                        m.marks.push(at(mx as f32 - 4.0, my as f32 - 4.0, MarkKind::Person));
                    }
                }
            }
            m.marks.push(at(x as f32, y as f32, MarkKind::Player));
        }
    }

    fn update_facts(&mut self, gb: Gb) {
        let g = &self.game;
        let count = |at: u16, n: u16| (0..n).map(|i| gb.ram(at + i).count_ones()).sum::<u32>();
        let money = if g.second { (0..3).fold(0, |v, i| v << 8 | gb.ram(g.money + i) as u32) } else { gb.bcd(g.money, 3) };
        let badges = count(g.badges.0, 1) + if g.badges.1 != 0 { count(g.badges.1, 1) } else { 0 };
        let (hours, minutes) = if g.second { (gb.big(g.time), gb.ram(g.time + 2)) } else { (gb.ram(g.time) as u16, gb.ram(g.time + 2)) };
        let (caught, total) = if g.second { (count(g.caught, 32), 251) } else { (count(g.caught, 19), 151) };
        let fact = |icon, label, value: String| Fact { icon, label, value };
        self.status.facts = vec![
            fact(Icon::Money, "Argent", format!("{money} ¥")),
            fact(Icon::Badge, "Badges", format!("{badges} / {}", if g.second { 16 } else { 8 })),
            fact(Icon::Book, "Pokédex", format!("{caught} / {total}")),
            fact(Icon::Time, "Temps de jeu", format!("{hours} h {minutes:02}")),
        ];
        let n = (gb.ram(g.bag) as u16).min(20);
        self.status.bag = (0..n).map(|i| (gb.ram(g.bag + 1 + i * 2), gb.ram(g.bag + 2 + i * 2)))
            .take_while(|(id, _)| *id != 0xFF && *id != 0)
            .map(|(id, q)| {
                let name = match id {
                    0xC4..=0xC8 if !g.second => format!("HM{:02}", id - 0xC3),
                    0xC9..=0xFA if !g.second => format!("TM{:02}", id - 0xC8),
                    _ => listed(gb, g.item_names, id - 1),
                };
                (name, q as u32)
            }).collect();
    }
}

impl Guide for Pokemon {
    fn update(&mut self, core: &dyn Core, _: &Frame) {
        let Some(gb) = Gb::new(core) else { return };
        self.status.team = self.party(gb);
        self.status.battle = self.battle(gb);
        if gb.ram(self.game.battle) == 0 {
            self.update_map(gb, core.colors());
        }
        self.update_facts(gb);
    }

    fn status(&self) -> &Status {
        &self.status
    }

    fn order(&mut self, order: Order) {
        if self.status.battle.as_ref().is_some_and(|b| b.ready) {
            self.pilot = Some(Pilot { order, held: 0, rest: 0, button: Button::A, left: 240, done: false });
        }
    }

    fn drive(&mut self, core: &dyn Core, pad: &mut Pad) -> bool {
        let (Some(gb), Some(mut p)) = (Gb::new(core), self.pilot.take()) else { return false };
        *pad = Pad::default();
        if p.held > 0 {
            p.held -= 1;
            pad.set(p.button, true);
        } else if p.rest > 0 {
            p.rest -= 1;
        } else if !p.done {
            // Un pas de curseur à la fois, en regardant ce que le jeu affiche.
            let press = if let Some(at) = self.attack_menu(gb) {
                match p.order {
                    Order::Run => Some((Button::B, false)),
                    Order::Attack(n) if at < n => Some((Button::Down, false)),
                    Order::Attack(n) if at > n => Some((Button::Up, false)),
                    Order::Attack(_) => Some((Button::A, true)),
                }
            } else if let Some(at) = self.menu(gb) {
                let want = if p.order == Order::Run { 3 } else { 0 };
                Some(match (at, want) {
                    (a, w) if a == w => (Button::A, p.order == Order::Run),
                    (a, w) if a % 2 < w % 2 => (Button::Right, false),
                    (a, w) if a % 2 > w % 2 => (Button::Left, false),
                    (a, w) if a < w => (Button::Down, false),
                    _ => (Button::Up, false),
                })
            } else {
                None
            };
            if let Some((b, last)) = press {
                (p.button, p.held, p.rest, p.done) = (b, 4, 8, last);
            }
        }
        p.left = p.left.saturating_sub(1);
        if p.left > 0 && !(p.done && p.held == 0 && p.rest == 0) {
            self.pilot = Some(p);
        }
        true
    }
}

/// Le jeu entoure chaque lieu de trois blocs. Dehors on y voit le voisinage ;
/// à l'intérieur ils sont vides : on n'en garde qu'un liseré.
fn trim(p: Picture) -> (Picture, (usize, usize)) {
    const EDGE: usize = 96;
    const KEEP: usize = 16;
    let (w, h) = (p.width, p.height);
    let px = |x: usize, y: usize| &p.rgba[(y * w + x) * 4..][..4];
    let empty = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        let first = px(xs.start, ys.start);
        ys.clone().all(|y| xs.clone().all(|x| px(x, y) == first))
    };
    if w <= EDGE * 2 || h <= EDGE * 2 {
        return (p, (0, 0));
    }
    let cut = |e: bool| if e { EDGE - KEEP } else { 0 };
    let (l, r) = (cut(empty(0..EDGE, 0..h)), w - cut(empty(w - EDGE..w, 0..h)));
    let (t, b) = (cut(empty(0..w, 0..EDGE)), h - cut(empty(0..w, h - EDGE..h)));
    let rgba = (t..b).flat_map(|y| p.rgba[(y * w + l) * 4..(y * w + r) * 4].iter().copied()).collect();
    (Picture { width: r - l, height: b - t, rgba }, (l, t))
}
