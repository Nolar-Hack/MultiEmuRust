//! Pokémon sur Game Boy : ce que chaque lieu contient, et ce que le jeu garde pour lui.

use super::*;
use crate::atlas::{self, Find};
use crate::{Secret, SpotKind, Stat, growth};

pub struct Extra {
    /// Première génération : fiches des lieux, leurs banques ; objets effaçables et leurs états.
    headers: [Rom; 2],
    toggles: [Rom; 2],
    /// Cachettes : lieux, couples lieu et adresse ou deux listes ; fonctions et positions des objets, des jetons.
    hidden: Rom,
    pairs: bool,
    loot: [(Rom, Rom); 2],
    /// Drapeaux : effaçables, objets cachés, jetons cachés. Seconde : événements, arbres.
    flags: [u16; 3],
    grass: u16,
    classes: Rom,
    trainers: Rom,
    /// Seconde : fruits de chaque arbre, personnages du lieu et leur place.
    fruits: Rom,
    folk: [u16; 2],
}
pub const RED: Extra = Extra {
    headers: [(0, 0x01AE), (3, 0x423D)], toggles: [(3, 0x48F5), (3, 0x4AEA)], hidden: (0x11, 0x6A40), pairs: false,
    loot: [((0x1D, 0x6688), (0x1D, 0x66B8)), ((0x1D, 0x6799), (0x1D, 0x6822))], flags: [0xD5A6, 0xD6F0, 0xD6FE], grass: 0xD535,
    classes: (0x0E, 0x59FF), trainers: (0x0E, 0x5D3B), fruits: (0, 0), folk: [0; 2],
};
pub const YELLOW: Extra = Extra {
    headers: [(0x3F, 0x41F2), (0x3F, 0x43E4)], toggles: [(3, 0x469B), (3, 0x4892)], hidden: (0x3C, 0x668D), pairs: true,
    loot: [((0x1D, 0x5F74), (0x1D, 0x5FAA)), ((0x1D, 0x608E), (0x1D, 0x611E))], flags: [0xD5A5, 0xD6EF, 0xD6FD], grass: 0xD534,
    classes: (0x0E, 0x597E), trainers: (0x0E, 0x5DD1), ..RED
};
pub const CRYSTAL: Extra = Extra { flags: [0xDA72, 0xDC27, 0], classes: (0x0B, 0x41EF), trainers: (0x0E, 0x5999), fruits: (0x11, 0x4097), folk: [0xD71E, 0xD4D6], ..RED };
pub const GOLD: Extra = Extra { flags: [0xD7B7, 0xD971, 0], classes: (0x6C, 0x4955), trainers: (0x0E, 0x593E), fruits: (0x11, 0x4091), folk: [0xD445, 0xD1FD], ..RED };
pub const RED_FR: Extra = Extra {
    loot: [((0x1D, 0x66CA), (0x1D, 0x66FA)), ((0x1D, 0x67DB), (0x1D, 0x6864))], flags: [0xD5AB, 0xD6F5, 0xD703], grass: 0xD53A,
    trainers: (0x0E, 0x5D3E), ..RED
};
pub const YELLOW_FR: Extra = Extra {
    hidden: (0x3C, 0x65CF), loot: [((0x1D, 0x5F69), (0x1D, 0x5F9F)), ((0x1D, 0x6083), (0x1D, 0x6113))], flags: [0xD5AA, 0xD6F4, 0xD702], grass: 0xD539,
    trainers: (0x0E, 0x5DD4), ..YELLOW
};
pub const GOLD_FR: Extra = Extra { classes: (0x6C, 0x4995), ..GOLD };

impl Extra {
    pub(super) fn headers(&self) -> [Rom; 2] { self.headers }
    pub(super) fn toggled(&self) -> u16 { self.flags[0] }
}

/// Famille du drapeau, dans l'octet de tête : un des trois tableaux, ou l'adresse d'un événement et son bit.
const EVENT: u32 = 3 << 24;

fn signed(v: u8) -> i16 {
    v as i16 - 4
}

impl Pokemon {
    /// Où mène une porte : le genre du bâtiment d'après son décor, sinon le nom du lieu.
    fn beyond(&self, gb: Gb, map: u8, n: u8) -> String {
        let x = &self.game.extra;
        let kind = if self.game.second {
            let (bank, groups) = self.game.places[0];
            let head = gb.rom16(bank, groups + (map as u16 - 1) * 2).wrapping_add((n.max(1) as u16 - 1) * 9);
            let tiles = gb.rom(bank, head + 1);
            // Cristal a glissé un décor de plus parmi ceux d'Or et Argent.
            match (tiles + (tiles > 3 && x.flags[0] == GOLD.flags[0]) as u8, gb.rom(bank, head + 2), gb.rom(bank, head + 6)) {
                (7, ..) => "Centre Pokémon",
                (12, ..) => "Boutique",
                (_, 3, 27) => "Arène",
                (5 | 6 | 16 | 20, 3, _) => "Maison",
                (10, ..) => "Laboratoire",
                (8, ..) => "Poste de passage",
                _ => "",
            }
        } else if map < 0x25 { "" } else {
            match gb.rom(gb.rom(x.headers[1].0, x.headers[1].1 + map as u16), gb.rom16(x.headers[0].0, x.headers[0].1 + map as u16 * 2)) {
                1 | 4 | 8 => "Maison",
                2 => "Boutique",
                5 => "Dojo",
                6 => "Centre Pokémon",
                7 => "Arène",
                9 | 12 => "Poste de passage",
                10 => "Musée",
                20 => "Laboratoire",
                _ => "",
            }
        };
        if kind.is_empty() { nice(&self.place_name(gb, map, n)) } else { kind.into() }
    }

    fn item(&self, gb: Gb, id: u8) -> String {
        let g = &self.game;
        let disc = |i: u8| {
            let m = gb.rom(g.discs.0, g.discs.1 + i as u16).max(1) - 1;
            let tag = if i >= 50 { format!("CS{:02}", i - 49) } else { format!("CT{:02}", i + 1) };
            format!("{tag} {}", nice(&listed(g.french, gb, g.move_names, m)))
        };
        match (id, g.second) {
            (0, _) => String::new(),
            (0xC4..=0xC8, false) => disc(id - 0xC4 + 50),
            (0xC9..=0xFA, false) => disc(id - 0xC9),
            // Deux trous dans la numérotation des capsules.
            (0xBF.., true) => disc(id - 0xBF - (id > 0xC3) as u8 - (id > 0xDC) as u8),
            _ => nice(&listed(g.french, gb, g.item_names, id - 1)),
        }
    }

    fn team_of(&self, gb: Gb, class: u8, n: u8) -> (String, String) {
        let (kind, name, team) = self.roster(gb, class, n);
        let team: Vec<_> = team.into_iter().map(|(level, id)| format!("{} N.{level}", nice(&self.species_name(gb, id)))).collect();
        (if name.is_empty() { kind } else { format!("{kind} {name}") }, team.join(", "))
    }

    /// Les champions et leur équipe. `badges` : les deux octets des badges.
    pub(super) fn leaders(&self, gb: Gb, badges: [u8; 2]) -> Vec<crate::Leader> {
        // Classe du dresseur, rang de son équipe, et son badge : octet et bit.
        const KANTO: [(u8, u8, Option<(usize, u8)>); 12] = [
            (34, 1, Some((0, 0))), (35, 1, Some((0, 1))), (36, 1, Some((0, 2))), (37, 1, Some((0, 3))), (38, 1, Some((0, 4))), (40, 1, Some((0, 5))), (39, 1, Some((0, 6))), (29, 3, Some((0, 7))),
            (44, 1, None), (33, 1, None), (46, 1, None), (47, 1, None),
        ];
        const JOHTO: [(u8, u8, Option<(usize, u8)>); 22] = [
            (1, 1, Some((0, 0))), (3, 1, Some((0, 1))), (2, 1, Some((0, 2))), (4, 1, Some((0, 3))), (7, 1, Some((0, 5))), (6, 1, Some((0, 4))), (5, 1, Some((0, 6))), (8, 1, Some((0, 7))),
            (11, 1, None), (15, 1, None), (13, 1, None), (14, 1, None), (16, 1, None),
            (17, 1, Some((1, 0))), (18, 1, Some((1, 1))), (19, 1, Some((1, 2))), (21, 1, Some((1, 3))), (26, 1, Some((1, 4))), (35, 1, Some((1, 5))), (46, 1, Some((1, 6))), (64, 1, Some((1, 7))),
            (63, 1, None),
        ];
        let list: &[_] = if self.game.second { &JOHTO } else { &KANTO };
        list.iter().map(|(class, n, badge)| {
            let (kind, name, team) = self.roster(gb, *class, *n);
            let team = team.into_iter().map(|(level, id)| {
                let (bank, at) = self.stats(gb, id);
                // Première génération : tous les dresseurs ont les mêmes valeurs cachées, sans entraînement.
                let hp = if self.game.second { 0 } else { ((gb.rom(bank, at + 1) as u32 + 8) * 2 * level as u32 / 100) as u16 + level as u16 + 10 };
                let kinds = if self.game.second { at + 7 } else { at + 6 };
                let types = [gb.rom(bank, kinds), gb.rom(bank, kinds + 1)];
                crate::Rival { number: self.number(gb, id), name: nice(&self.species_name(gb, id)), level, hp, weak: self.weak(gb, types) }
            }).collect();
            crate::Leader { name: if name.is_empty() { kind } else { name }, beaten: badge.map(|(k, bit)| badges[k] >> bit & 1 != 0), team }
        }).collect()
    }

    /// Le genre du dresseur, son nom s'il en a un, et son équipe : niveaux et espèces.
    fn roster(&self, gb: Gb, class: u8, n: u8) -> (String, String, Vec<(u8, u8)>) {
        let x = &self.game.extra;
        let kind = nice(&listed(self.game.french, gb, x.classes, class.max(1) - 1));
        let (bank, table) = x.trainers;
        let mut p = gb.rom16(bank, table + (class.max(1) as u16 - 1) * 2);
        let b = |p: u16| gb.rom(bank, p);
        let mut team = vec![];
        let mut add = |level: u8, id: u8| if self.valid(gb, id, level) { team.push((level, id)) };
        let end = if self.game.second { 0xFF } else { 0 };
        for _ in 1..n.max(1) {
            while b(p) != end && p < 0x7FF0 { p += 1 }
            p += 1;
        }
        if !self.game.second {
            let first = b(p);
            p += 1;
            for _ in 0..6 {
                if b(p) == 0 { break }
                if first == 0xFF { add(b(p), b(p + 1)); p += 2 } else { add(first, b(p)); p += 1 }
            }
            return (kind, String::new(), team);
        }
        let name = nice(&text(self.game.french, |i| b(p.wrapping_add(i)), 12));
        while b(p) != 0x50 && p < 0x7FF0 { p += 1 }
        let step = [2, 6, 3, 7][b(p + 1) as usize & 3];
        p += 2;
        for _ in 0..6 {
            if b(p) == 0xFF { break }
            add(b(p), b(p + 1));
            p += step;
        }
        (kind, name, team)
    }

    fn survey_first(&self, gb: Gb) -> Vec<Find> {
        let x = &self.game.extra;
        let mut out: Vec<Find> = vec![];
        let mut known = vec![];
        for map in 0..0xF8u8 {
            let head = gb.rom16(x.headers[0].0, x.headers[0].1 + map as u16 * 2);
            let bank = gb.rom(x.headers[1].0, x.headers[1].1 + map as u16);
            // Les numéros inutilisés renvoient à la fiche d'un autre lieu.
            if !(0x4000..0x8000).contains(&head) || known.contains(&(bank, head)) {
                continue;
            }
            known.push((bank, head));
            let b = |a: u16| gb.rom(bank, a);
            let texts = gb.rom16(bank, head + 5);
            let mut p = gb.rom16(bank, head + 10 + (b(head + 9) & 15).count_ones() as u16 * 11) + 1;
            let mut add = |x: i16, y: i16, kind, name: String, note: String, flag| out.push(Find { place: (map, 0), x, y, kind, name, note, flag, picture: None });
            let n = b(p);
            for i in 0..n.min(32) as u16 {
                let w = p + 1 + i * 4;
                let to = b(w + 3);
                add(b(w + 1) as i16, b(w) as i16, SpotKind::Door, if to == 0xFF { "Sortie".into() } else { self.beyond(gb, to, 0) }, String::new(), None);
            }
            p += 1 + n as u16 * 4;
            p += 1 + b(p) as u16 * 3;
            let list = gb.rom16(x.toggles[0].0, x.toggles[0].1 + map as u16 * 2);
            let toggle = |i: u8| (0..32u16).map(|k| list.wrapping_add(k * 3)).take_while(|a| gb.rom(x.toggles[1].0, *a) == map)
                .find(|a| gb.rom(x.toggles[1].0, a + 1) == i).map(|a| a.wrapping_sub(x.toggles[1].1) as u32 / 3);
            let count = b(p);
            p += 1;
            for i in 1..=count.min(16) {
                let (y, x, text) = (signed(b(p + 1)), signed(b(p + 2)), b(p + 5));
                let gone = toggle(i);
                p += 6;
                if text & 0x80 != 0 {
                    let later = gone.is_some_and(|g| gb.rom(self.game.extra.toggles[1].0, self.game.extra.toggles[1].1 + g as u16 * 3 + 2) == 0x11);
                    let name = self.item(gb, b(p));
                    if !name.is_empty() {
                        add(x, y, SpotKind::Item, name, if later { "apparaît au fil de l'aventure".into() } else { String::new() }, gone.filter(|_| !later));
                    }
                    p += 1;
                } else if text & 0x40 != 0 {
                    let (who, n) = (b(p), b(p + 1));
                    p += 2;
                    if who < 200 {
                        add(x, y, SpotKind::Monster, nice(&self.species_name(gb, who.max(1))), format!("niveau {n}"), gone);
                        continue;
                    }
                    // Le texte du dresseur commence par désigner sa fiche, qui dit où est noté qu'il est battu.
                    let t = gb.rom16(bank, texts.wrapping_add((text as u16 & 0x3F) * 2 - 2));
                    let card = gb.rom16(bank, t + 2);
                    let flag = (b(t) == 8 && b(t + 1) == 0x21 && b(t + 4) == 0xCD && b(card) < 16)
                        .then(|| EVENT | (gb.rom16(bank, card + 2) as u32) << 3).map(|f| f + b(card) as u32);
                    let (name, team) = self.team_of(gb, who - 200, n);
                    add(x, y, SpotKind::Trainer, name, team, flag);
                } else {
                    add(x, y, SpotKind::Person, String::new(), String::new(), gone);
                }
            }
        }
        // Cachettes. Le rang d'un drapeau est celui de sa position dans une liste.
        let (bank, maps) = x.hidden;
        let total = (0..255u16).take_while(|i| gb.rom(bank, maps + i * if x.pairs { 3 } else { 1 }) != 0xFF).count() as u16;
        for i in 0..total {
            let (map, mut p) = if x.pairs { (gb.rom(bank, maps + i * 3), gb.rom16(bank, maps + i * 3 + 1)) } else { (gb.rom(bank, maps + i), gb.rom16(bank, maps + total + 1 + i * 2)) };
            while gb.rom(bank, p) != 0xFF && p < 0x7FF0 {
                let [y, x_, arg, b] = [0, 1, 2, 3].map(|k| gb.rom(bank, p + k));
                let routine = (b, gb.rom16(bank, p + 4));
                // Dans la version Bleue, tout y est un octet plus loin.
                if let Some((k, late)) = x.loot.iter().enumerate().find_map(|(k, l)| (0..2).find(|d| (l.0.0, l.0.1 + d) == routine).map(|d| (k, d))) {
                    let (cb, list) = (x.loot[k].1.0, x.loot[k].1.1 + late);
                    let rank = (0..112u16).take_while(|i| gb.rom(cb, list + i * 3) != 0xFF).find(|i| [0, 1, 2].map(|o| gb.rom(cb, list + i * 3 + o)) == [map, y, x_]);
                    let name = if k == 0 { self.item(gb, arg) } else { format!("{} jetons", arg.wrapping_sub(59)) };
                    out.push(Find { place: (map, 0), x: x_ as i16, y: y as i16, kind: SpotKind::Hidden, name, note: String::new(), flag: rank.map(|r| (k as u32 + 1) << 24 | r as u32), picture: None });
                }
                p += 6;
            }
        }
        out
    }

    fn survey_second(&self, gb: Gb) -> Vec<Find> {
        let x = &self.game.extra;
        let mut out: Vec<Find> = vec![];
        let (gbank, groups) = self.game.places[0];
        // La table des groupes s'arrête où commence le premier groupe.
        let total = (gb.rom16(gbank, groups).wrapping_sub(groups) / 2).min(40);
        for g in 0..total {
            let at = gb.rom16(gbank, groups + g * 2);
            let end = if g + 1 < total { gb.rom16(gbank, groups + g * 2 + 2) } else { at + 9 * 16 };
            for n in 0..end.saturating_sub(at) / 9 {
                let head = at + n * 9;
                let (abank, attr) = (gb.rom(gbank, head), gb.rom16(gbank, head + 3));
                if !(0x4000..0x8000).contains(&attr) || !(1..=9).contains(&gb.rom(gbank, head + 2)) {
                    break;
                }
                let place = (g as u8 + 1, n as u8 + 1);
                let bank = gb.rom(abank, attr + 6);
                let b = |a: u16| gb.rom(bank, a);
                let mut p = gb.rom16(abank, attr + 9) + 2;
                let mut add = |x: i16, y: i16, kind, name: String, note: String, flag: Option<u32>| out.push(Find { place, x, y, kind, name, note, flag, picture: None });
                let event = |f: u16| (f != 0xFFFF && f < 0x800).then_some(f as u32);
                let n = b(p);
                for i in 0..n.min(32) as u16 {
                    let w = p + 1 + i * 5;
                    let (to, map) = (b(w + 3), b(w + 4));
                    add(b(w + 1) as i16, b(w) as i16, SpotKind::Door, if to == 0xFF || to == 0 { "Sortie".into() } else { self.beyond(gb, to, map) }, String::new(), None);
                }
                p += 1 + n as u16 * 5;
                p += 1 + b(p) as u16 * 8;
                let n = b(p);
                for i in 0..n.min(32) as u16 {
                    let s = p + 1 + i * 5;
                    if b(s + 2) == 7 {
                        let h = gb.rom16(bank, s + 3);
                        add(b(s + 1) as i16, b(s) as i16, SpotKind::Hidden, self.item(gb, b(h + 2)), String::new(), event(gb.rom16(bank, h)));
                    }
                }
                p += 1 + n as u16 * 5;
                for i in 0..b(p).min(16) as u16 {
                    let o = p + 1 + i * 13;
                    let (y, x_) = (signed(b(o + 1)), signed(b(o + 2)));
                    let (script, flag) = (gb.rom16(bank, o + 9), event(gb.rom16(bank, o + 11)));
                    match b(o + 7) & 15 {
                        1 => add(x_, y, SpotKind::Item, self.item(gb, b(script)), match b(script + 1) { 0 | 1 => String::new(), n => format!("×{n}") }, flag),
                        2 => {
                            let (name, team) = self.team_of(gb, b(script + 2), b(script + 3));
                            add(x_, y, SpotKind::Trainer, name, team, event(gb.rom16(bank, script)));
                        }
                        _ if matches!(b(script), 0x9A | 0x9B) && (1..=30).contains(&b(script + 1)) && b(o) == 0x5D => {
                            let tree = b(script + 1);
                            add(x_, y, SpotKind::Tree, self.item(gb, gb.rom(x.fruits.0, x.fruits.1 + tree as u16 - 1)), "repousse chaque jour".into(), Some(1 << 24 | (tree as u32 - 1)));
                        }
                        _ => {
                            // Un script qui prépare un combat sauvage : espèce, niveau, puis combat.
                            let wild = (0..60).map(|i| script + i).find(|a| b(*a) == 0x5D && self.valid(gb, b(a + 1), b(a + 2)) && b(a + 2) > 2 && (3..9).any(|k| b(a + k) == 0x5F));
                            match wild {
                                Some(a) => add(x_, y, SpotKind::Monster, nice(&self.species_name(gb, b(a + 1))), format!("niveau {}", b(a + 2)), flag),
                                None => add(x_, y, SpotKind::Person, String::new(), String::new(), flag),
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn taken(&self, gb: Gb, flag: u32) -> bool {
        let n = flag & 0xFF_FFFF;
        if flag & 0xFF00_0000 == EVENT {
            return gb.ram((n >> 3) as u16) >> (n & 7) & 1 != 0;
        }
        gb.ram(self.game.extra.flags[(flag >> 24) as usize & 3] + (n / 8) as u16) >> (n % 8) & 1 != 0
    }

    /// Personnages du lieu, d'après ce que le jeu garde en mémoire.
    pub(super) fn folk(&self, gb: Gb) -> Vec<(i32, i32)> {
        let [folk, live] = self.game.extra.folk;
        (1..16u16).filter_map(|i| {
            let o = folk + i * 16;
            let (slot, pic, flag) = (gb.ram(o), gb.ram(o + 1), gb.ram16(o + 12));
            if pic == 0 || gb.ram(o + 8) & 15 != 0 || flag < 0x800 && self.taken(gb, flag as u32) {
                return None;
            }
            let (y, x) = if slot != 0xFF && slot < 13 {
                let s = live + slot as u16 * 40;
                (gb.ram(s + 0x11), gb.ram(s + 0x10))
            } else { (gb.ram(o + 2), gb.ram(o + 3)) };
            (x >= 4 && y >= 4 && x < 0xF0).then_some((x as i32 - 4, y as i32 - 4))
        }).collect()
    }

    /// Hautes herbes du lieu en cours.
    pub(super) fn grass(&self, gb: Gb) -> Vec<(i32, i32)> {
        let g = &self.game;
        let (h, w) = (gb.ram(g.size) as i32, gb.ram(g.size + 1) as i32);
        let t = g.tileset;
        let want = gb.ram(g.extra.grass);
        let mut out = vec![];
        for y in 0..(h * 2).min(180) {
            for x in 0..(w * 2).min(120) {
                let block = gb.ram(g.blocks.wrapping_add(((y / 2 + 3) * (w + 6) + x / 2 + 3) as u16)) as u16;
                let (qx, qy) = ((x & 1) as u16, (y & 1) as u16);
                let yes = if g.second {
                    matches!(gb.rom(gb.ram(t + 6), gb.ram16(t + 7).wrapping_add(block * 4 + qy * 2 + qx)), 0x14 | 0x18)
                } else {
                    want != 0xFF && gb.rom(gb.ram(t), gb.ram16(t + 1).wrapping_add(block * 16 + (qy * 2 + 1) * 4 + qx * 2)) == want
                };
                if yes {
                    out.push((x, y));
                }
            }
        }
        out
    }

    pub(super) fn update_atlas(&mut self, gb: Gb) {
        if self.atlas.is_none() {
            let all = if self.game.second { self.survey_second(gb) } else { self.survey_first(gb) };
            let names = all.iter().map(|f| nice(&self.place_name(gb, f.place.0, f.place.1))).collect();
            self.atlas = Some(Arc::new((all, names)));
        }
        let Some(a) = self.atlas.clone() else { return };
        let g = &self.game;
        let here = (gb.ram(g.map), if g.second { gb.ram(g.map + 1) } else { 0 });
        let (cx, cy) = (104.0 - self.corner.0 as f32, 104.0 - self.corner.1 as f32);
        let mut spots = atlas::spots(&a.0, here, |f| self.taken(gb, f), |x, y| (cx + x as f32 * 16.0, cy + y as f32 * 16.0));
        spots.extend(self.groves.iter().map(|(x, y)| crate::Spot { x: cx + *x as f32 * 16.0, y: cy + *y as f32 * 16.0, kind: SpotKind::Grass, name: "Hautes herbes".into(), note: String::new(), done: false, picture: None }));
        if let Some(m) = &mut self.status.map {
            m.spots = Arc::new(spots);
        }
        self.status.zones = Arc::new(atlas::zones(&a.0, &a.1, &nice(&self.place(gb)), |f| self.taken(gb, f)));
    }

    // --- Ce que le jeu ne montre pas ---

    pub(super) fn learns(&self, gb: Gb, id: u8) -> Vec<(u8, String)> {
        let (bank, table) = self.game.evolutions;
        let mut p = gb.rom16(bank, table + (id as u16 - 1) * 2);
        for _ in 0..8 {
            p += match (gb.rom(bank, p), self.game.second) { (0, _) => break, (2, false) | (5, true) => 4, _ => 3 };
        }
        (0..24u16).map(|i| (gb.rom(bank, p + 1 + i * 2), gb.rom(bank, p + 2 + i * 2))).take_while(|l| l.0 != 0)
            .map(|(l, m)| (l, nice(&listed(self.game.french, gb, self.game.move_names, m.max(1) - 1)))).collect()
    }

    pub(super) fn about_move(&self, gb: Gb, id: u8) -> String {
        if !self.game.second {
            return growth::first_effect(gb.rom(self.game.moves.0, self.game.moves.1 + (id as u16 - 1) * 6 + 1)).into();
        }
        let (bank, list) = self.game.texts[1];
        let p = gb.rom16(bank, list + (id as u16 - 1) * 2);
        text(self.game.french, |k| gb.rom(bank, p.wrapping_add(k)), 60).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub(super) fn lines(&self, gb: Gb, id: u8) -> Vec<(&'static str, String)> {
        let (b, s) = self.stats(gb, id);
        let v = |i: u16| gb.rom(b, s + i);
        let second = self.game.second;
        let mut out = vec![("Taux de capture", format!("{} / 255", v(if second { 9 } else { 8 }))), ("Expérience donnée", v(if second { 10 } else { 9 }).to_string())];
        if second {
            out.push(("Sexe", match v(13) { 0xFF => "aucun".into(), 0 => "toujours mâle".into(), 0xFE => "toujours femelle".into(), r => format!("{:.0} % de femelles", (r as f32 + 1.0) / 2.56) }));
            let mut held: Vec<String> = [v(11), v(12)].iter().filter(|i| **i != 0).map(|i| self.item(gb, *i)).collect();
            held.dedup();
            if !held.is_empty() {
                out.push(("Tient parfois", held.join(", ")));
            }
        }
        let top = growth::exp_at(v(if second { 22 } else { 19 }), 100);
        out.push(("Pour le niveau 100", format!("{top} points d'expérience")));
        out
    }

    /// Fiche cachée du Pokémon rangé à cette adresse.
    pub(super) fn secret(&self, gb: Gb, p: u16, species: u8, level: u8) -> Secret {
        let second = self.game.second;
        let (exp, train, dv, stats) = if second { (p + 8, p + 11, p + 21, p + 36) } else { (p + 14, p + 17, p + 27, p + 34) };
        let (a, b) = (gb.ram(dv), gb.ram(dv + 1));
        let [atk, def, spd, spc] = [a >> 4, a & 15, b >> 4, b & 15];
        let hp = (atk & 1) << 3 | (def & 1) << 2 | (spd & 1) << 1 | spc & 1;
        let (bank, at) = self.stats(gb, species);
        // Rang de naissance, d'entraînement, puis de l'espèce.
        let rows: &[(&'static str, u8, u16, u16)] = if second {
            &[("PV", hp, 0, 1), ("Attaque", atk, 1, 2), ("Défense", def, 2, 3), ("Vitesse", spd, 3, 4), ("Att. spé.", spc, 4, 5), ("Déf. spé.", spc, 4, 6)]
        } else {
            &[("PV", hp, 0, 1), ("Attaque", atk, 1, 2), ("Défense", def, 2, 3), ("Vitesse", spd, 3, 4), ("Spécial", spc, 4, 5)]
        };
        let stats: Vec<Stat> = rows.iter().enumerate().map(|(i, (name, iv, ev, base))| Stat {
            name, value: gb.big(stats + i as u16 * 2), base: gb.rom(bank, at + base), iv: *iv, iv_max: 15, ev: gb.big(train + ev * 2), ev_max: 65535, lean: 0,
        }).collect();
        let points = (gb.ram(exp) as u32) << 16 | gb.big(exp + 1) as u32;
        let mut lines = vec![("Expérience", points.to_string())];
        if second {
            let ratio = gb.rom(bank, at + 13);
            let mark = atk << 4 | spd;
            lines.push(("Sexe", match ratio { 0xFF => "aucun", 0xFE => "femelle", 0 => "mâle", r if mark <= r => "femelle", _ => "mâle" }.into()));
            if [def, spd, spc] == [10; 3] && atk & 2 != 0 {
                lines.push(("Couleur", "chromatique !".into()));
            }
            let item = gb.ram(p + 1);
            lines.push(("Objet tenu", if item == 0 { "aucun".into() } else { self.item(gb, item) }));
            lines.push(("Bonheur", format!("{} / 255", gb.ram(p + 27))));
            const KINDS: [u8; 16] = [1, 2, 3, 4, 5, 7, 8, 9, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B];
            let power = (5 * ((atk >> 3) << 3 | (def >> 3) << 2 | (spd >> 3) << 1 | spc >> 3) as u32 + (spc & 3) as u32) / 2 + 31;
            lines.push(("Puissance cachée", format!("{} {power}", kind(KINDS[((atk & 3) << 2 | def & 3) as usize]).name)));
        }
        Secret {
            potential: growth::potential(&stats), stats, exp: growth::progress(gb.rom(bank, at + if second { 22 } else { 19 }), level, points), lines,
            next: self.learns(gb, species).into_iter().find(|l| l.0 > level),
        }
    }

    /// Pokémon de cette espèce rangés dans les boîtes du PC. `save` : la mémoire de sauvegarde.
    pub(super) fn boxes(&self, gb: Gb, save: &[u8], number: u16) -> Vec<crate::Stored> {
        let g = &self.game;
        let second = g.second;
        // Boîte ouverte, et rangement des autres dans la sauvegarde.
        let (open, count, each, size, max) = if second { (gb.ram(g.pc_box) & 15, 14, 0x450, 32usize, 7) } else { (gb.ram(g.pc_box) & 0x7F, 12, 0x462, 33, 6) };
        let used = second || gb.ram(g.pc_box) & 0x80 != 0;
        let mut out = vec![];
        for n in 0..count {
            let data: Vec<u8> = if n == open as usize {
                if second { let at = 0x2000 + (g.pc_open as usize & 0x1FFF); save.get(at..at + each).unwrap_or(&[]).to_vec() } else { (0..each as u16).map(|i| gb.ram(g.pc_open + i)).collect() }
            } else if used {
                let at = 0x4000 + n / max * 0x2000 + n % max * each;
                save.get(at..at + each).unwrap_or(&[]).to_vec()
            } else { vec![] };
            let Some(total) = data.first().filter(|c| **c <= 20) else { continue };
            for i in 0..*total as usize {
                let Some(one) = data.get(22 + i * size..22 + (i + 1) * size) else { break };
                let level = one[if second { 31 } else { 3 }];
                // Un œuf ne dit pas ce qu'il contient.
                if !self.valid(gb, one[0], level) || self.number(gb, one[0]) != number || second && data[1 + i] == 0xFD {
                    continue;
                }
                let mut copy = one.to_vec();
                copy.resize(0x1000, 0);
                let mut secret = self.secret(Gb { ram: &copy, ..gb }, 0xC000, one[0], level);
                for (k, x) in secret.stats.iter_mut().enumerate() {
                    x.value = growth::early(x, level, k == 0);
                }
                let nick = 22 + 20 * size + 20 * 11 + i * 11;
                let name = text(self.game.french, |k| data.get(nick + k as usize).copied().unwrap_or(0x50), 11);
                let at = if second { 2 } else { 8 };
                let moves = one[at..at + 4].iter().filter(|m| **m != 0).map(|m| nice(&listed(g.french, gb, g.move_names, m - 1))).collect();
                out.push(crate::Stored { place: format!("Boîte {}", n + 1), name: nice(&name), level, moves, secret: Arc::new(secret) });
            }
        }
        out
    }
}
