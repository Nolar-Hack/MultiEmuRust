//! Pokémon sur Game Boy Advance : ce que chaque lieu contient, et ce que le jeu garde pour lui.

use super::*;
use crate::atlas::{self, Find};
use crate::{Secret, SpotKind, Stat, growth};

/// Textes retrouvés dans la cartouche : noms et descriptions des talents, descriptions des attaques, attaques apprises.
#[derive(Default, Clone, Copy)]
pub struct Texts { abilities: u32, talents: u32, about: u32, learns: u32 }

/// Suite de pointeurs croissants vers des textes serrés, longue d'au moins `least`.
fn texts(rom: &[u8], least: usize, span: std::ops::Range<u32>, first: &[&str]) -> u32 {
    let word = |i: usize| rom.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    for f in first {
        let code: Vec<u8> = f.bytes().map(|c| match c { b' ' => 0, b'a'..=b'z' => 0xD5 + (c - b'a'), b'A'..=b'Z' => 0xBB + (c - b'A'), b'.' => 0xAD, _ => 0xFF }).collect();
        let mut from = 0;
        while let Some(a) = find(&rom[from..], &code).map(|a| a + from) {
            from = a + 1;
            let p = 0x0800_0000 + a as u32;
            let at = (0..rom.len() - 8).step_by(4).find(|i| word(*i) == p && (0..least).all(|k| span.contains(&word(i + k * 4 + 4).wrapping_sub(word(i + k * 4)))));
            if let Some(at) = at {
                return 0x0800_0000 + at as u32;
            }
        }
    }
    0
}

impl Texts {
    pub fn new(rom: &[u8]) -> Self {
        let word = |i: usize| rom.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let half = |i: usize| rom.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        // Attaques apprises de Bulbizarre : Charge puis Rugissement, au niveau 1 puis 4.
        let mut learns = 0;
        if let Some(a) = find(rom, &[0x21, 0x02, 0x2D, 0x08, 0x49, 0x0E]) {
            let p = 0x0800_0000 + a as u32;
            learns = (0..rom.len() - 8).step_by(4).find(|i| word(*i) == p && word(i + 4) > p && half((word(i + 4) & 0x1FF_FFFF) as usize) != 0)
                // Le rang 0 répète souvent le rang 1.
                .map_or(0, |i| 0x0800_0000 + i as u32 - if word(i + 4) == p { 0 } else { 4 });
        }
        Self {
            abilities: table(rom, &["STENCH", "PUANTEUR"], 13).unwrap_or(0),
            talents: texts(rom, 70, 5..60, &["No special ability."]),
            about: texts(rom, 340, 8..140, &["Pounds the foe with"]), learns,
        }
    }
}

const HIDDEN: u32 = 1 << 24;

impl Pokemon {
    /// Où mène une porte : le genre du bâtiment d'après sa musique, sinon le nom du lieu.
    fn beyond(&self, m: Mem, to: (u8, u8)) -> String {
        let head = m.w(m.w(self.groups.unwrap_or(0) + to.0 as u32 * 4) + to.1 as u32 * 4);
        let e = m.w(head + 4);
        // Dans Rouge Feu, le Centre se distingue de la Boutique par son étage.
        let floors = (0..m.b(e + 1).min(16) as u32).map(|i| m.w(m.w(e + 8) + i * 8 + 4) >> 16).collect::<std::collections::HashSet<_>>().len();
        let kind = match (m.h(head + 0x10), self.game.hoenn, m.b(head + 0x17)) {
            (303, false, 8) if floors < 2 => "Boutique",
            (400, true, 8) | (303, false, 8) => "Centre Pokémon",
            (404, true, 8) => "Boutique",
            (364, true, 8) | (275, false, 8) => "Arène",
            (_, _, 8) => "Maison",
            _ => "",
        };
        if kind.is_empty() { nice(&self.place_name(m, to)) } else { kind.into() }
    }

    fn item(&self, m: Mem, id: u32) -> String {
        let t = &self.tables;
        if (289..=346).contains(&id) && t.discs != 0 {
            let tag = if id > 338 { format!("CS{:02}", id - 338) } else { format!("CT{:02}", id - 288) };
            return format!("{tag} {}", nice(&m.text(t.moves + m.h(t.discs + (id - 289) * 2) as u32 * 13, 13)));
        }
        nice(&m.text(t.items + id * 44, 14))
    }

    fn survey(&mut self, m: Mem) -> Vec<Find> {
        let Some(groups) = self.groups.filter(|g| *g != 0) else { return vec![] };
        let rom = |p: u32| p >> 24 == 8 || p >> 24 == 9;
        let lists: Vec<u32> = (0..60).map(|g| m.w(groups + g * 4)).take_while(|p| rom(*p) && p & 3 == 0).collect();
        let mut out: Vec<Find> = vec![];
        for (g, list) in lists.iter().enumerate() {
            for n in 0..120u32 {
                let at = list + n * 4;
                let head = m.w(at);
                // Un groupe s'arrête où commence le suivant, ou la table des groupes.
                if n > 0 && (lists.contains(&at) || at == groups) || !rom(head) || !rom(m.w(head)) || !(rom(m.w(head + 4)) || m.w(head + 4) == 0) {
                    break;
                }
                let e = m.w(head + 4);
                if e == 0 {
                    continue;
                }
                let place = (g as u8, n as u8);
                let [people, doors, _, signs] = [0, 1, 2, 3].map(|i| m.b(e + i).min(64) as u32);
                let [lp, ld, _, ls] = [4, 8, 12, 16].map(|i| m.w(e + i));
                let pos = |p: u32| (m.h(p) as i16, m.h(p + 2) as i16);
                for i in 0..people {
                    let p = lp + i * 24;
                    let (x, y) = pos(p + 4);
                    let script = m.w(p + 16);
                    let flag = Some(m.h(p + 20) as u32).filter(|f| *f != 0 && *f < 0x4000);
                    let mut find = Find { place, x, y, kind: SpotKind::Person, name: String::new(), note: m.b(p).to_string(), flag, picture: None };
                    let b = |i: u32| m.b(script + i);
                    let h = |i: u32| m.h(script + i) as u32;
                    if [b(0), b(1), b(2)] == [0x1A, 0, 0x80] && [b(5), b(6), b(7)] == [0x1A, 1, 0x80] && [b(10), b(11)] == [9, 1] {
                        let (id, n) = (h(3), h(8));
                        find = Find { kind: SpotKind::Item, name: self.item(m, id), note: if n > 1 { format!("×{n}") } else { String::new() }, picture: self.icon(m, id), ..find };
                    } else if b(0) == 0x5C && m.h(p + 12) != 0 {
                        // Les drapeaux des dresseurs suivent tous les autres.
                        find = Find { kind: SpotKind::Trainer, name: "Dresseur".into(), note: String::new(), flag: Some(0x500 + h(2)), ..find };
                    } else if self.game.hoenn && m.b(p + 9) == 12 {
                        find = Find { kind: SpotKind::Tree, name: "Baies".into(), note: String::new(), flag: None, ..find };
                    } else if rom(script) && let Some(a) = (0..160u32).find(|i| b(*i) == 0xB6 && (1..=411).contains(&h(i + 1)) && (3..=80).contains(&b(i + 3)) && h(i + 4) <= 376 && (6..40).any(|k| b(i + k) == 0xB7)) {
                        find = Find { kind: SpotKind::Monster, name: nice(&self.species_name(m, h(a + 1) as u16)), note: format!("niveau {}", b(a + 3)), ..find };
                    }
                    out.push(find);
                }
                for i in 0..doors {
                    let p = ld + i * 8;
                    let (x, y) = pos(p);
                    let to = (m.b(p + 7), m.b(p + 6));
                    let name = if to.0 >= 0x7E { "Sortie".into() } else { self.beyond(m, to) };
                    out.push(Find { place, x, y, kind: SpotKind::Door, name, note: String::new(), flag: None, picture: None });
                }
                for i in 0..signs {
                    let p = ls + i * 12;
                    let (x, y) = pos(p);
                    if m.b(p + 5) != 7 {
                        continue;
                    }
                    let (id, rank) = (m.h(p + 8) as u32, m.h(p + 10) as u32);
                    let (rank, count) = if self.game.hoenn { (rank, 1) } else { (rank & 0xFF, rank >> 8 & 0x7F) };
                    // Sans numéro d'objet, Rouge Feu cache des jetons.
                    let name = if id == 0 { format!("{count} jetons") } else { self.item(m, id) };
                    let note = if id != 0 && count > 1 { format!("×{count}") } else { String::new() };
                    out.push(Find { place, x, y, kind: SpotKind::Hidden, name, note, flag: Some(HIDDEN | rank), picture: self.icon(m, id) });
                }
            }
        }
        out
    }

    fn taken(&self, m: Mem, one: u32, flag: u32) -> bool {
        let g = &self.game;
        let n = if flag & HIDDEN != 0 { (flag & 0xFFFF) + if !g.hoenn { 1000 } else if g.pointers { 500 } else { 600 } } else { flag };
        m.b(one + g.flags + n / 8) >> (n % 8) & 1 != 0
    }

    pub(super) fn update_atlas(&mut self, m: Mem) {
        if self.groups.is_none() {
            return;
        }
        if self.atlas.is_none() {
            let all = self.survey(m);
            let names = all.iter().map(|f| nice(&self.place_name(m, f.place))).collect();
            self.atlas = Some(Arc::new((all, names)));
        }
        let Some(a) = self.atlas.clone() else { return };
        let one = self.saves(m)[0];
        let here = (m.b(one + 4), m.b(one + 5));
        let corner = self.corner;
        let at = |x: i32, y: i32| (((x + 7) * 16 + 8) as f32 - corner.0 as f32, ((y + 7) * 16 + 8) as f32 - corner.1 as f32);
        let mut spots = atlas::spots(&a.0, here, |f| self.taken(m, one, f), at);
        spots.extend(self.groves.iter().map(|(x, y)| {
            let (x, y) = at(*x, *y);
            crate::Spot { x, y, kind: SpotKind::Grass, name: "Hautes herbes".into(), note: String::new(), done: false, picture: None }
        }));
        // Ceux que le jeu n'a pas encore chargés, loin de l'écran.
        let near: Vec<u8> = (1..16).map(|i| self.game.people + i * 0x24).filter(|p| m.b(*p) & 1 != 0 && (m.b(p + 9), m.b(p + 10)) == (here.1, here.0)).map(|p| m.b(p + 8)).collect();
        self.far = a.0.iter().filter(|f| f.place == here && f.kind == SpotKind::Person && !near.iter().any(|n| n.to_string() == f.note) && !f.flag.is_some_and(|f| self.taken(m, one, f)))
            .map(|f| (f.x as i32, f.y as i32)).collect();
        if let Some(map) = &mut self.status.map {
            map.spots = Arc::new(spots);
        }
        self.status.zones = Arc::new(atlas::zones(&a.0, &a.1, &nice(&self.place(m)), |f| self.taken(m, one, f)));
    }

    /// Hautes herbes du lieu en cours.
    pub(super) fn grass(&self, m: Mem) -> Vec<(i32, i32)> {
        let g = &self.game;
        let (w, h, map) = (m.w(g.grid) as i32, m.w(g.grid + 4) as i32, m.w(g.grid + 8));
        let layout = m.w(g.map);
        let split = if g.hoenn { 512 } else { 640 };
        let mut out = vec![];
        for y in 0..h - 14 {
            for x in 0..w - 15 {
                let block = m.h(map + (((y + 7) * w + x + 7) * 2) as u32) as u32 & 0x3FF;
                let (set, n) = if block < split { (m.w(layout + 0x10), block) } else { (m.w(layout + 0x14), block - split) };
                let yes = if g.hoenn { matches!(m.b(m.w(set + 0x10) + n * 2), 2 | 3 | 0x24) } else { m.w(m.w(set + 0x14) + n * 4) >> 24 & 7 == 1 && m.w(m.w(set + 0x14) + n * 4) & 0x1FF == 2 };
                if yes {
                    out.push((x, y));
                }
            }
        }
        out
    }

    // --- Ce que le jeu ne montre pas ---

    pub(super) fn about_move(&self, m: Mem, id: u16) -> String {
        let t = self.texts.about;
        if t == 0 || id == 0 { String::new() } else { m.text(m.w(t + (id as u32 - 1) * 4), 160).split_whitespace().collect::<Vec<_>>().join(" ") }
    }
    fn ability(&self, m: Mem, id: u8) -> String {
        let t = self.texts;
        if t.abilities == 0 || !(1..=77).contains(&id) {
            return String::new();
        }
        let name = nice(&m.text(t.abilities + id as u32 * 13, 13));
        if t.talents == 0 { name } else { format!("{name} : {}", m.text(m.w(t.talents + id as u32 * 4), 60)) }
    }
    pub(super) fn learns(&self, m: Mem, id: u16) -> Vec<(u8, String)> {
        let t = self.texts.learns;
        if t == 0 {
            return vec![];
        }
        let p = m.w(t + id as u32 * 4);
        (0..30).map(|i| m.h(p + i * 2)).take_while(|v| *v != 0xFFFF && *v != 0).map(|v| ((v >> 9) as u8, nice(&m.text(self.tables.moves + (v & 0x1FF) as u32 * 13, 13)))).collect()
    }
    pub(super) fn lines(&self, m: Mem, id: u16) -> Vec<(&'static str, String)> {
        let s = self.tables.stats + id as u32 * 28;
        let mut out = vec![
            ("Taux de capture", format!("{} / 255", m.b(s + 8))), ("Expérience donnée", m.b(s + 9).to_string()),
            ("Sexe", match m.b(s + 16) { 0xFF => "aucun".into(), 0 => "toujours mâle".into(), 0xFE => "toujours femelle".into(), r => format!("{:.0} % de femelles", (r as f32 + 1.0) / 2.56) }),
        ];
        let effort = m.h(s + 10);
        let names = ["PV", "attaque", "défense", "vitesse", "att. spé.", "déf. spé."];
        let gives: Vec<String> = names.iter().enumerate().filter(|(i, _)| effort >> (i * 2) & 3 != 0).map(|(i, n)| format!("+{} {n}", effort >> (i * 2) & 3)).collect();
        if !gives.is_empty() {
            out.push(("EV donnés", gives.join(", ")));
        }
        let mut held: Vec<String> = [m.h(s + 12), m.h(s + 14)].iter().filter(|i| **i != 0).map(|i| self.item(m, *i as u32)).collect();
        held.dedup();
        if !held.is_empty() {
            out.push(("Tient parfois", held.join(", ")));
        }
        for i in [22, 23] {
            let a = self.ability(m, m.b(s + i));
            if !a.is_empty() && out.last().is_none_or(|l| l.1 != a) {
                out.push(("Talent", a));
            }
        }
        out.push(("Pour le niveau 100", format!("{} points d'expérience", growth::exp_at(m.b(s + 19), 100))));
        out
    }

    /// `half` : fiche déchiffrée, et le rang de ses quatre blocs.
    pub(super) fn secret(&self, m: Mem, p: u32, half: &[u16], [growth_, _, efforts, misc]: [usize; 4]) -> Secret {
        let species = half[growth_] as u32;
        let s = self.tables.stats + species * 28;
        let (id, owner, level) = (m.w(p), m.w(p + 4), m.b(p + 0x54));
        let word = |i: usize| half[i] as u32 | (half[i + 1] as u32) << 16;
        let ivs = word(misc + 2);
        let nature = (id % 25) as u8;
        let iv: [u8; 6] = std::array::from_fn(|i| (ivs >> (i * 5) & 31) as u8);
        let ev: Vec<u8> = (0..3).flat_map(|i| half[efforts + i].to_le_bytes()).collect();
        let names = ["PV", "Attaque", "Défense", "Vitesse", "Att. spé.", "Déf. spé."];
        let stats: Vec<Stat> = (0..6).map(|i| Stat {
            name: names[i], value: m.h(p + 0x58 + i as u32 * 2), base: m.b(s + i as u32), iv: iv[i], iv_max: 31, ev: ev[i] as u16, ev_max: 255,
            lean: growth::leaning(nature, i),
        }).collect();
        let exp = word(growth_ + 2);
        let mut lines = vec![("Nature", growth::NATURES[nature as usize].to_string())];
        let talent = self.ability(m, m.b(s + 22 + (ivs >> 31 & (m.b(s + 23) != 0) as u32)));
        if !talent.is_empty() {
            lines.push(("Talent", talent));
        }
        let item = half[growth_ + 1] as u32;
        lines.push(("Objet tenu", if (1..=376).contains(&item) { self.item(m, item) } else { "aucun".into() }));
        lines.push(("Bonheur", format!("{} / 255", half[growth_ + 4] >> 8)));
        lines.push(("Sexe", match m.b(s + 16) { 0xFF => "aucun", 0xFE => "femelle", 0 => "mâle", r if (id as u8) < r => "femelle", _ => "mâle" }.into()));
        if ((owner ^ owner >> 16 ^ id ^ id >> 16) & 0xFFFF) < 8 {
            lines.push(("Couleur", "chromatique !".into()));
        }
        let bits = |n: usize| (0..6).map(|i| ((iv[i] >> n & 1) as u32) << i).sum::<u32>();
        let hidden = bits(0) * 15 / 63 + 1;
        lines.push(("Puissance cachée", format!("{} {}", typed(if hidden > 8 { hidden + 1 } else { hidden } as u8).name, bits(1) * 40 / 63 + 30)));
        lines.push(("Total des EV", format!("{} / 510", ev.iter().map(|e| *e as u32).sum::<u32>())));
        let (met, how) = (half[misc] >> 8, half[misc + 1] & 0x7F);
        let place = nice(&self.section(m, met as u8));
        if !place.is_empty() {
            lines.push(("Rencontré", if how == 0 { format!("{place}, dans un œuf") } else { format!("{place}, niveau {how}") }));
        }
        lines.push(("Expérience", exp.to_string()));
        Secret { potential: growth::potential(&stats), stats, exp: growth::progress(m.b(s + 19), level, exp), lines, next: self.learns(m, species as u16).into_iter().find(|l| l.0 > level) }
    }

    /// Pokémon de cette espèce rangés dans les quatorze boîtes du PC.
    pub(super) fn boxes(&self, m: Mem, number: u16) -> Vec<crate::Stored> {
        let base = if self.game.pointers { m.w(self.game.boxes) } else { self.game.boxes };
        if base >> 24 != 2 {
            return vec![];
        }
        (0..14 * 30u32).filter_map(|i| {
            let p = base + 4 + i * 80;
            if m.w(p) == 0 && m.w(p + 4) == 0 {
                return None;
            }
            let (half, blocks) = self.unlock(m, p)?;
            let species = half[blocks[0]];
            if self.number(m, species) != number || half[blocks[3] + 3] & 0x4000 != 0 {
                return None;
            }
            // Le PC ne garde ni le niveau ni les statistiques : on les recalcule comme le jeu.
            let s = self.tables.stats + species as u32 * 28;
            let exp = half[blocks[0] + 2] as u32 | (half[blocks[0] + 3] as u32) << 16;
            let level = growth::level(m.b(s + 19), exp);
            let mut one = m.from(p).get(..80)?.to_vec();
            one.resize(100, 0);
            one[0x54] = level;
            let copy = Mem { ewram: &one, ..m };
            let mut secret = self.secret(copy, 0x0200_0000, &half, blocks);
            for (k, x) in secret.stats.iter_mut().enumerate() {
                x.value = growth::third(x, level, k == 0, species == 303);
            }
            let moves = (0..4).map(|k| half[blocks[1] + k]).filter(|v| *v != 0).map(|v| nice(&m.text(self.tables.moves + v as u32 * 13, 13))).collect();
            Some(crate::Stored { place: format!("Boîte {}", i / 30 + 1), name: nice(&m.text(p + 8, 10)), level, moves, secret: Arc::new(secret) })
        }).collect()
    }
}
