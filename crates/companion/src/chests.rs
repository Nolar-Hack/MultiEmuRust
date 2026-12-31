//! Coffres des Zelda sur Game Boy, relevés dans la cartouche avec leur contenu.

use crate::{Gb, SpotKind, Thing, Zone};

pub struct Chest {
    /// Famille de salles, puis salle.
    pub group: u8,
    pub room: u8,
    /// Case dans la salle.
    pub x: u8,
    pub y: u8,
    pub name: String,
    /// Le coffre n'est pas là d'emblée ; sa case est inconnue.
    pub late: bool,
    zone: String,
    flag: (u16, u8),
}
impl Chest {
    pub fn open(&self, gb: Gb) -> bool {
        gb.ram(self.flag.0) & self.flag.1 != 0
    }
    pub fn spot(&self, gb: Gb, x: f32, y: f32) -> crate::Spot {
        crate::Spot { x, y, kind: SpotKind::Chest, name: self.name.clone(), note: if self.late { "apparaît une fois la salle résolue" } else { "dans un coffre" }.into(), done: self.open(gb), picture: None }
    }
}

const RUPEES: [u16; 5] = [50, 20, 100, 200, 500];

pub fn awakening(gb: Gb, dungeon: impl Fn(u8) -> &'static str) -> Vec<Chest> {
    // Le contenu des coffres se reconnaît à ceux du premier donjon.
    const MARK: [u8; 7] = [0x19, 0, 0x18, 0, 0x20, 0x1C, 0x1A];
    let Some(table) = (0x4000..0x7000u16).find(|a| (0..7).all(|i| gb.rom(0x14, a + i) == MARK[i as usize])).map(|a| a - 8 - 256) else { return vec![] };
    // Les plans des donjons, soixante-quatre salles chacun, précèdent toujours de la même façon.
    let plans = (0x4200..0x4300u16).find(|a| [0, 0, 0, 0, 0, 0x18, 0x19].iter().enumerate().all(|(i, v)| gb.rom(0x14, a + i as u16) == *v));
    let mut out: Vec<Chest> = vec![];
    let mut add = |group: u8, room: u8, at: Option<u8>| {
        let what = gb.rom(0x14, table + group as u16 * 256 + room as u16);
        let name = match what {
            // Celui du sanctuaire ; ailleurs, la case est vide.
            0 => "Super bracelet".into(),
            1 => "Bouclier miroir".into(),
            4 => "Baguette magique".into(),
            5 => "Bottes de Pégase".into(),
            6 => "Ocarina".into(),
            7 => "Plume de Roc".into(),
            9 => "Poudre magique".into(),
            0x0C => "Palmes".into(),
            0x10 => "Fiole de secours".into(),
            0x11 => "Clé de la Queue".into(),
            0x16 => "Carte".into(),
            0x17 => "Boussole".into(),
            0x18 => "Bec de pierre".into(),
            0x19 => "Clé du boss".into(),
            0x1A => "Petite clé".into(),
            0x1B..=0x1F => format!("{} rubis", RUPEES[what as usize - 0x1B]),
            0x20 => "Coquillage".into(),
            0x21 => "Message".into(),
            0x22 => "Piège".into(),
            _ => "Trésor".to_string(),
        };
        let of = plans.and_then(|p| if group == 0 { None } else { (if group == 1 { 0..6 } else { 6..8 }).find(|d| (0..64).any(|k| gb.rom(0x14, p + *d as u16 * 64 + k) == room)) });
        if what == 0 && of != Some(5) || what > 0x22 {
            return;
        }
        let zone = match (group, of) { (0, _) => "Île Cocolint", (_, Some(d)) => dungeon(d), _ => "Grottes et maisons" };
        let c = at.unwrap_or(0xFF);
        out.push(Chest { group, room, x: c & 15, y: c >> 4, name, late: at.is_none(), zone: zone.into(), flag: (0xD800 + group as u16 * 256 + room as u16, 0x10) });
    };
    let mut seen = std::collections::HashSet::new();
    for (group, bank) in [(0u8, 9u8), (1, 10), (2, 11)] {
        for room in 0..=255u8 {
            let p = gb.rom16(bank, 0x4000 + room as u16 * 2);
            let bank = if group == 0 && room >= 0x80 { 0x1A } else { bank };
            if !(0x4000..0x7FF0).contains(&p) {
                continue;
            }
            let mut i = p + 2;
            for _ in 0..200 {
                let c = gb.rom(bank, i);
                match c {
                    0xFE => break,
                    0xE0..=0xEF => i += 5,
                    0x80..=0x9F | 0xC0..=0xDF => i += 3,
                    _ => {
                        if gb.rom(bank, i + 1) == 0xA0 {
                            add(group, room, Some(c));
                            seen.insert((group, room));
                        }
                        i += 2;
                    }
                }
            }
        }
    }
    // Les autres coffres n'apparaissent qu'une fois la salle nettoyée ou l'énigme résolue.
    for (group, room) in (0..3u8).flat_map(|g| (0..=255u8).map(move |r| (g, r))) {
        if !seen.contains(&(group, room)) && gb.rom(0x14, table + group as u16 * 256 + room as u16) != 0 {
            add(group, room, None);
        }
    }
    out
}

pub fn oracle(gb: Gb, ages: bool) -> Vec<Chest> {
    // La table commence par l'adresse de ce qui la suit ; l'édition européenne d'Ages la range plus tôt.
    let (bank, table) = if ages { (0x16, [0x5108, 0x4F5A].into_iter().find(|t| gb.rom16(0x16, *t) == t + 16).unwrap_or(0x5108)) } else { (0x15, 0x4F6C) };
    let mut out: Vec<Chest> = vec![];
    for group in 0..6u8 {
        let mut p = gb.rom16(bank, table + group as u16 * 2);
        if !(0x4000..0x8000).contains(&p) || group == 3 && p == gb.rom16(bank, table + 4) {
            continue;
        }
        for _ in 0..99 {
            let [at, room, what] = [0, 1, 2].map(|i| gb.rom(bank, p + i));
            if at == 0xFF {
                break;
            }
            p += 4;
            let name = match (what, ages) {
                (0, _) => continue,
                (1, _) => "Bouclier", (3, _) => "Bombes", (4, true) => "Canne de Somaria", (5, _) => "Épée", (6, _) => "Boomerang", (8, false) => "Gants magnétiques", (10, true) => "Grappin échangeur",
                (13, _) => "Bombchus", (15, true) => "Lance-graines", (19, false) => "Lance-pierres", (21, _) => "Pelle", (22, _) => "Bracelet de force", (23, _) => "Plume de Roc", (25, _) => "Sacoche à graines",
                (0x28, _) => "Rubis", (0x2A, _) => "Réceptacle de cœur", (0x2B, _) => "Quart de cœur", (0x2D, _) => "Anneau", (0x2E, _) => "Palmes", (0x2F, _) => "Potion",
                (0x30, _) => "Petite clé", (0x31, _) => "Clé du boss", (0x32, _) => "Boussole", (0x33, _) => "Carte", (0x34, _) => "Graine Gasha",
                _ => "Trésor",
            };
            let zone = match (group, ages) { (0, true) => "Labrynna, présent", (1, true) => "Labrynna, passé", (0, _) => "Holodrum", (1, _) => "Subrosia", _ => "Donjons et grottes" };
            let flags = match (group, ages) { (0, _) | (2, true) => 0xC700, (1..=3, _) => 0xC800, (4, _) => 0xC900, _ => 0xCA00 };
            out.push(Chest { group, room, x: at & 15, y: at >> 4, name: name.into(), late: false, zone: zone.into(), flag: (flags + room as u16, 0x20) });
        }
    }
    out
}

pub fn zones(all: &[Chest], here: &str, gb: Gb) -> Vec<Zone> {
    let mut out: Vec<Zone> = vec![];
    for c in all {
        let t = Thing { note: if c.late { "coffre à faire apparaître" } else { "coffre" }.into(), ..Thing::found(&c.name, c.open(gb)) };
        match out.iter_mut().find(|z| z.name == c.zone) {
            Some(z) => z.things.push(t),
            None => out.push(Zone { name: c.zone.clone(), here: c.zone == here, things: vec![t] }),
        }
    }
    out.sort_by_key(|z| (!z.here, z.things.iter().all(|t| t.have)));
    out
}
