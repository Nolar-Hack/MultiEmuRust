//! Bestiaires des cartouches dont les fiches sont rangées simplement : une suite de noms,
//! et un tableau à pas fixe où se trouve la vie. Les deux sont cherchés par leur contenu.

use crate::beasts::{blank, rank, Beast};
use crate::rpg::{Letters, ASCII};

enum Names {
    /// Les noms se suivent, séparés par cet octet.
    Flow(&'static [u8], u8),
    /// Un nom tous les `pas` octets, sur `longueur` lettres.
    Every(&'static [u8], usize, usize),
    /// Chaque nom est précédé de sa longueur.
    Counted(&'static [u8]),
    /// La cartouche écrit ses noms d'une façon que nous ne lisons pas.
    Known(&'static str),
}
struct Sheet {
    names: Names,
    letters: Letters,
    /// Écart entre deux fiches, et la vie des premières (0 : n'importe laquelle), qui fait reconnaître le tableau.
    step: usize,
    lives: &'static [u16],
    big: bool,
    count: usize,
    bosses: &'static [&'static str],
}

fn value(rom: &[u8], at: usize, big: bool) -> Option<u16> {
    let b = [*rom.get(at)?, *rom.get(at + 1)?];
    Some(if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
}
fn find(rom: &[u8], what: &[u8]) -> Option<usize> { rom.windows(what.len()).position(|w| w == what) }

impl Sheet {
    fn read(&self, rom: &[u8]) -> Option<Vec<Beast>> {
        let text = |b: &[u8]| self.letters.read(b);
        let names: Vec<String> = match &self.names {
            Names::Flow(first, end) => rom[find(rom, first)?..].split(|b| b == end).take(self.count).map(text).collect(),
            Names::Every(first, step, len) => {
                let at = find(rom, first)?;
                (0..self.count).map_while(|i| rom.get(at + step * i..)?.get(..*len)).map(text).collect()
            }
            Names::Counted(first) => {
                let mut at = find(rom, first)?;
                (0..self.count).map_while(|_| { let n = *rom.get(at)? as usize; at += n + 1; rom.get(at - n..at) }).map(text).collect()
            }
            Names::Known(all) => all.split('|').map(str::to_string).collect(),
        };
        let table = (0..rom.len()).find(|a| self.lives.iter().enumerate().all(|(i, v)| *v == 0 || value(rom, a + self.step * i, self.big) == Some(*v)))?;
        let mut all: Vec<Beast> = vec![];
        for (i, name) in names.into_iter().enumerate() {
            let hp = value(rom, table + self.step * i, self.big)? as u32;
            // Les places vides, et la vie infinie des scènes qu'on ne peut pas gagner.
            if name.len() < 2 || matches!(hp, 0 | 1 | 32767 | 65535) || matches!(name.as_str(), "Dummy" | "Nothing" | "PET") || name.starts_with("Dhaos'") { continue }
            if !all.iter().any(|b| b.name == name && b.hp == hp) { all.push(blank(i, name, hp, 0)) }
        }
        rank(&mut all, self.bosses);
        Some(all)
    }
}

pub(crate) fn read(system: &str, rom: &[u8]) -> Option<Vec<Beast>> {
    let at = |a: usize, t: &[u8]| rom.get(a..).is_some_and(|r| r.starts_with(t));
    let sheet = match system {
        "snes" if at(0xFFC0, b"THE 7TH SAGA") => &SEVENTH,
        "snes" if at(0x7FC0, b"Breath of Fire ") || at(0xFFC0, b"Breath of Fire ") => &BREATH,
        "snes" if at(0x7FC0, b"Lufia I (") => return lufia(rom),
        "snes" if at(0xFFC0, b"Secret of MANA") => &MANA,
        "gba" if at(0xAC, b"ABF") => &BREATH_GBA,
        "gba" if at(0xAC, b"AB2") => &BREATH2_GBA,
        "gba" if at(0xAC, b"AN8") => &PHANTASIA,
        "gba" if at(0xAC, b"A2C") => &ARIA,
        "gba" if at(0xAC, b"ACH") => &HARMONY,
        "md" if at(0x120, b"SHINING FORCE   ") || at(0x150, b"SHINING FORCE   ") => &SHINING,
        "md" if at(0x120, b"PHANTASY STAR 2 ") || at(0x150, b"PHANTASY STAR 2 ") => return phantasy(rom, &STAR2),
        "md" if at(0x120, b"PHANTASY STAR The end") || at(0x150, b"PHANTASY STAR The end") => return phantasy(rom, &STAR4),
        "md" if at(0x150, b"PHANTASY STAR 3 ") => return star3(rom),
        "gbc" | "gb" if at(0x134, b"LUFIA RETUR") => return returns(rom),
        "gbc" | "gb" if at(0x134, b"DW1&2\0") || at(0x134, b"DW 3\0") => return warrior(rom),
        "gb" | "gbc" if at(0x134, b"SAGA\0") || at(0x134, b"SAGA2\0") => return saga(rom),
        "n64" if at(0x20, b"PAPER MARIO") => return paper(rom),
        _ => return None,
    };
    sheet.read(rom)
}

/// Les autres jeux : une ligne qui dit où sont les fiches, puis une ligne de noms (`*` devant un boss).
/// Cartouche : `console repère forme pas vies`. Disque : `psx - @ décalages 0`, chaque nom avec sa place et sa vie.
const PLACES: &str = include_str!("../assets/fiches.txt");
/// La vie selon la forme de la fiche : deux octets, un seul, ou un octet et le reste dans un autre réglage.
fn life(rom: &[u8], at: usize, shape: &str) -> Option<u32> {
    let one = |a: usize| rom.get(a).map(|b| *b as u32);
    Some(match shape {
        "1" => one(at)?,
        ">" => one(at)? << 8 | one(at + 1)?,
        // Mystic Quest : la vie est rangée divisée par quatre.
        "q" => one(at)? * 4,
        "t" => one(at)? | (one(at + 1)? & 3) << 8,
        // Final Fantasy II : un rang dans la liste des vies possibles.
        "f" => { let r = 0x30CC5 + 2 * (1..=31).contains(&one(at)?).then(|| one(at).map(|v| v as usize - 1)).flatten()?; one(r)? | one(r + 1)? << 8 }
        "d" => one(at)? | (one(at + 11)? & 3) << 8,
        _ => one(at)? | one(at + 1)? << 8,
    })
}
/// Les boss, du plus faible au plus fort : c'est à peu près l'ordre de l'histoire.
fn crown(all: &mut [Beast], bosses: &[(u32, usize)]) {
    let mut order = bosses.to_vec();
    order.sort();
    for (i, (_, n)) in order.iter().enumerate() { all[*n].boss = Some(i.min(255) as u8) }
}
/// Le titre écrit dans la cartouche commence par `m`.
fn marked(system: &str, rom: &[u8], m: &str) -> bool {
    let places: &[usize] = match system { "gba" => &[0xAC], "n64" => &[0x20], "gb" | "gbc" => &[0x134], "md" => &[0x120, 0x150], _ => &[0xFFC0, 0x7FC0] };
    places.iter().any(|a| rom.get(*a..).is_some_and(|r| r.starts_with(m.as_bytes())))
}
/// La vie de la première fiche, reconnue à celle des suivantes.
fn place(rom: &[u8], shape: &str, step: usize, lives: &[u32]) -> Option<usize> {
    (0..rom.len()).find(|a| lives.iter().enumerate().all(|(i, v)| life(rom, a + step * i, shape) == Some(*v)))
}

/// Ce que laissent les ennemis et ce qu'ils craignent, quand la fiche le dit à côté de la vie. Par jeu :
/// `= console forme pas vies titre`, puis `laisse places octets numéro=objet|…` et `craint élément:place:règle …`.
/// Un pas `28@195-999` ne vaut que pour ces ennemis-là, le premier ayant la première fiche.
/// Les places se comptent depuis la vie. Règle : `20-29`, ces valeurs-là ; `48/16`, ces bits-là valent seize.
const LOOT: &str = include_str!("../assets/butins.txt");
pub(crate) fn loot(system: &str, rom: &[u8], all: &mut [Beast]) { loot_of(LOOT, system, rom, all) }
fn loot_of(sheets: &'static str, system: &str, rom: &[u8], all: &mut [Beast]) {
    let rom = if rom.starts_with(b"NES\x1A") { &rom[16..] } else { rom };
    // La vie de la première fiche, l'écart entre deux, et les ennemis dont elles parlent.
    let mut now: Option<(usize, usize, std::ops::RangeInclusive<u16>)> = None;
    for line in sheets.lines() {
        if let Some(head) = line.strip_prefix("= ") {
            let h: Vec<&str> = head.splitn(5, ' ').collect();
            now = (h.len() == 5 && h[0] == system && (h[4] == "-" || marked(system, rom, h[4]))).then(|| {
                let (step, only) = h[2].split_once('@').unwrap_or((h[2], "0-9999"));
                let (step, (from, to)) = (step.parse().ok()?, only.split_once('-')?);
                Some((place(rom, h[1], step, &h[3].split(',').filter_map(|v| v.parse().ok()).collect::<Vec<_>>())?, step, from.parse().ok()?..=to.parse().ok()?))
            }).flatten();
            continue;
        }
        let Some((table, step, only)) = &now else { continue };
        for b in all.iter_mut().filter(|b| only.contains(&b.number)) {
            let life = table + step * (b.number - only.start()) as usize;
            tell(line, b, |off| rom.get(life.checked_add_signed(off)?).copied());
        }
    }
}
/// Ce qu'une ligne `laisse`, `vole` ou `craint` dit d'un ennemi. `byte` lit sa fiche, en comptant depuis la vie.
fn tell(line: &'static str, b: &mut Beast, byte: impl Fn(isize) -> Option<u8>) {
    let mut w = line.splitn(4, ' ');
    match w.next() {
        Some(what @ ("laisse" | "vole")) => {
            let (Some(slots), Some(wide), Some(items)) = (w.next(), w.next(), w.next()) else { return };
            let mut got: Vec<String> = vec![];
            for at in slots.split(',').filter_map(|s| s.parse::<isize>().ok()) {
                let Some(mut v) = byte(at).map(u32::from) else { continue };
                if wide == "2" { v |= (byte(at + 1).unwrap_or(0) as u32) << 8 }
                let Some(names) = items.split('|').filter_map(|i| i.split_once('=')).find(|(n, _)| n.parse() == Ok(v)) else { continue };
                for i in names.1.split(", ") { if !got.iter().any(|g| g == i) { got.push(i.into()) } }
            }
            if what == "vole" { b.steal = got } else { b.drop = got }
        }
        Some("craint") => b.weak = w.next().map_or(vec![], |_| line.split(' ').skip(1).filter_map(|r| {
            let mut r = r.split(':');
            let (name, off, rule) = (r.next()?, r.next()?, r.next()?);
            let v = byte(off.parse().ok()?)? as u32;
            let fits = match rule.split_once('/') {
                Some((mask, is)) => v & mask.parse::<u32>().ok()? == is.parse().ok()?,
                None => { let (low, high) = rule.split_once('-')?; (low.parse::<u32>().ok()?..=high.parse().ok()?).contains(&v) }
            };
            fits.then_some(name)
        }).collect()),
        _ => {}
    }
}

/// Tales of Phantasia, cartouche européenne : les noms des ennemis et des objets y sont en cinq langues.
/// Un ennemi, un objet : son numéro est son rang dans chaque liste.
pub(crate) fn phantasia(rom: &[u8]) -> Option<(Vec<Vec<Beast>>, u32)> {
    if rom.get(0xAC..0xB0)? != b"AN8P" { return None }
    let all = tables("gba", rom).or_else(|| read("gba", rom))?;
    let first = place(rom, "<", 56, &[9200, 3450, 20000, 50, 860])?;
    let list = |at: usize, n: usize| Some(rom.get(at..at + 0x2000)?.split(|b| *b == 0).take(n).map(|w| w.iter().map(|c| *c as char).collect::<String>().trim().to_string()).collect::<Vec<_>>());
    // Le jeu compte ses langues à partir de un : anglais, allemand, français, italien, espagnol.
    let lists = [(0x33E6E9, 0x347409), (0x33E6E9, 0x347409), (0x33EEA1, 0x34EECF), (0x33F5B3, 0x34FEA9), (0x33FCF7, 0x350ED9), (0x34042F, 0x351EEF)];
    let books = lists.iter().map(|(foes, items)| {
        let (foes, items) = (list(*foes, 187)?, list(*items, 403)?);
        Some(all.iter().map(|b| {
            let (mut b, i) = (b.clone(), b.number as usize);
            if let Some(n) = foes.get(i) { b.name = n.clone() }
            let got = |slots: &[usize]| {
                let mut out: Vec<String> = vec![];
                for at in slots {
                    let id = life(rom, first + 56 * i + at, "<").unwrap_or(0) as usize;
                    if let Some(n) = items.get(id) && !n.is_empty() && !out.contains(n) { out.push(n.clone()) }
                }
                out
            };
            (b.drop, b.steal) = (got(&[22, 24]), got(&[26]));
            b
        }).collect())
    }).collect::<Option<Vec<_>>>()?;
    Some((books, 0x200_32E0))
}

pub(crate) fn tables(system: &str, rom: &[u8]) -> Option<Vec<Beast>> { tables_of(PLACES, system, rom) }
fn tables_of(places: &str, system: &str, rom: &[u8]) -> Option<Vec<Beast>> {
    let rom = if rom.starts_with(b"NES\x1A") { &rom[16..] } else { rom };
    let (mut all, mut bosses, mut lines): (Vec<Beast>, Vec<(u32, usize)>, _) = (vec![], vec![], places.lines());
    while let (Some(head), Some(names)) = (lines.next(), lines.next()) {
        let h: Vec<&str> = head.split(' ').collect();
        let [own, mark, shape, step, lives] = h[..] else { continue };
        if own != system || mark != "-" && !mark.split(',').any(|m| marked(system, rom, m)) { continue }
        // Les fiches de Star Ocean sont compressées : toujours au même endroit de la cartouche.
        let open = if shape == "s" { unpack(rom, 0x1EEE09, 0x3000) } else { vec![] };
        let rom = if shape == "s" { &open[..] } else { rom };
        let (Ok(step), lives) = (step.parse::<usize>(), lives.split(',').filter_map(|v| v.parse::<u32>().ok()).collect::<Vec<_>>()) else { continue };
        let Some(table) = place(rom, shape, step, &lives) else { continue };
        let (before, first) = (all.len(), bosses.len());
        for (i, name) in names.split('|').enumerate() {
            let Some(hp) = life(rom, table + step * i, shape) else { continue };
            add(&mut all, &mut bosses, before + i, name, hp);
        }
        // Deux jeux sur une cartouche : les boss du premier d'abord.
        for b in &mut bosses[first..] { b.0 += before as u32 * 1_000_000 }
    }
    crown(&mut all, &bosses);
    (!all.is_empty()).then_some(all)
}
/// Un octet de réglages annonce huit morceaux : une lettre telle quelle, ou un passage déjà écrit à recopier.
fn unpack(rom: &[u8], mut at: usize, size: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(size + 300);
    let mut next = || { let b = rom.get(at).copied(); at += 1; b };
    while out.len() < size {
        let Some(flags) = next() else { break };
        for k in 0..8 {
            let Some(x) = next() else { return out };
            if flags >> k & 1 == 1 { out.push(x); continue }
            let Some(y) = next() else { return out };
            let (far, len) = (x as usize | (y as usize & 15) << 8, y >> 4);
            if len == 15 {
                // Le même octet, de nombreuses fois.
                let (byte, n) = if y & 15 == 0 { (next(), x as usize + 19) } else { (Some(x), (y as usize & 15) + 3) };
                let Some(byte) = byte else { return out };
                out.resize(out.len() + n, byte);
                continue;
            }
            if far == 0 || far > out.len() { return out }
            for _ in 0..len + 3 { out.push(out[out.len() - far]) }
        }
    }
    out
}

/// La compression de Namco : un octet de réglages pour huit morceaux, et 4 096 octets de mémoire tournante.
fn namco(b: &[u8], size: usize) -> Vec<u8> {
    let (mut ring, mut at, mut i) = ([0u8; 4096], 0xFEF, 0);
    let mut out = Vec::with_capacity(size + 300);
    while out.len() < size {
        let Some(flags) = b.get(i) else { break };
        i += 1;
        for k in 0..8 {
            let (Some(x), y) = (b.get(i), b.get(i + 1).copied().unwrap_or(0) as usize) else { return out };
            i += 1;
            let mut put = |c: u8, ring: &mut [u8; 4096]| { out.push(c); ring[at] = c; at = (at + 1) & 4095 };
            if flags >> k & 1 == 1 { put(*x, &mut ring); continue }
            i += 1;
            let from = *x as usize | (y & 0xF0) << 4;
            if y & 15 == 15 {
                let (c, n) = if from >> 8 == 0 { i += 1; (b.get(i - 1).copied().unwrap_or(0), from + 19) } else { (from as u8, (from >> 8) + 3) };
                for _ in 0..n { put(c, &mut ring) }
            } else {
                for z in 0..(y & 15) + 3 { put(ring[(from + z) & 4095], &mut ring) }
            }
        }
    }
    out
}
/// Tales of Destiny : chaque ennemi est un petit bloc compressé du fichier des combats, son nom en tête.
pub(crate) fn destiny(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    file("DAT/B.DAT@0+16")?;
    // Les ennemis occupent le milieu du fichier.
    let b = file("DAT/B.DAT@437+1951744")?;
    let mut all: Vec<Beast> = vec![];
    let mut at = 0;
    while let Some(h) = b.get(at..at + 10) {
        at += 1;
        let long = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]) as usize;
        // Un bloc d'ennemi fait toujours 1 384 octets une fois ouvert, ou un ou deux de plus.
        if h[0] != 3 || !(1384..=1386).contains(&long(5)) || long(1) > 1500 { continue }
        let s = namco(&b[at + 8..(at + 8 + long(1)).min(b.len())], 24);
        if s.len() < 24 || s[16] != 0 || !(1..100).contains(&s[17]) || !s[0].is_ascii_alphanumeric() || s[..16].iter().any(|c| !(32..127).contains(c)) { continue }
        let (name, hp) = (ASCII.read(&s[..16]), u16::from_le_bytes([s[18], s[19]]) as u32);
        if hp == 65535 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
        all.push(blank(all.len(), name, hp, s[17]));
    }
    all.sort_by_key(|b| b.level);
    for (i, b) in all.iter_mut().enumerate() { b.number = i as u16 }
    rank(&mut all, &["God Bear", "Leon", "Batista", "Khang", "Orgus Queen", "Kraaken", "Batista", "Tiberius", "Dalis", "Ice Golem", "Lydon", "Baldios", "Leon", "Rembrandt", "Ilene", "Baruk", "Hugo", "Wybern", "Leon", "Kronos", "Ultra Kronos", "False Ishtar", "Druaga"]);
    (all.len() > 50).then_some(all)
}

/// Paper Mario : les noms sont écrits l'un après l'autre dans chaque langue, un tableau dit lequel va à chaque ennemi,
/// et les fiches des combats (genre, niveau, vie) sont éparpillées dans la cartouche.
fn paper(rom: &[u8]) -> Option<Vec<Beast>> {
    const WORDS: Letters = Letters { runs: &[(0, ' ', 95)], odd: &[(0xF7, " ")] };
    let word = |a: usize| rom.get(a..a + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    // « Spiked Goomba » suit « Goomba » : la version anglaise est dans toutes les cartouches.
    let spiked: Vec<u8> = b"Spiked Goomba".iter().map(|c| if *c == b' ' { 0xF7 } else { c - 0x20 }).chain([0xFD]).collect();
    let second = find(rom, &spiked)?;
    let names: Vec<String> = std::iter::once("Goomba".to_string()).chain(rom[second..].split(|b| *b == 0xFD).take(127).map(|b| WORDS.read(b))).collect();
    // Goomba, Paragoomba, Goombapic, Fuzzy : genres 7 à 10. Le même ordre sert aussi aux descriptions, d'où le numéro de chapitre.
    let table = (0..rom.len() / 4).map(|i| i * 4).find(|a| word(*a) & 0xFFFF == 0 && word(*a) >> 16 != 0x1C && word(*a) != 0 && [2, 1, 9].iter().enumerate().all(|(i, n)| word(a + 4 + 4 * i) == word(*a) + n))? - 28;
    let first = word(table + 28);
    let mut seen: Vec<(u8, u8, u8)> = vec![];
    for a in (0..rom.len() - 40).step_by(4) {
        let s = &rom[a..a + 20];
        if s[4] != 0 || s[12] != 0x80 || s[16] != 0x80 || s[0] > 0x0F || s[8] != 0 || !(1..20).contains(&s[9]) || !(1..100).contains(&s[7]) { continue }
        if !seen.contains(&(s[5], s[6], s[7])) { seen.push((s[5], s[6], s[7])) }
    }
    seen.sort();
    let mut all: Vec<Beast> = vec![];
    for (kind, _, hp) in seen {
        let Some(name) = names.get(word(table + 4 * kind as usize).wrapping_sub(first) as usize) else { continue };
        if name.len() < 3 || name.contains('?') && name != "Spike?" || name == "Mario" || name.starts_with("Slot") || name == "Crystal Bit" || matches!(kind, 169 | 192) || hp == 99 && name != "Bowser" || kind < 2 || all.iter().any(|b| b.name == *name && b.hp == hp as u32) { continue }
        all.push(blank(kind as usize, name.clone(), hp as u32, 0));
    }
    rank(&mut all, &["Goomba King", "Koopa Bros.", "Tutankoopa", "Tubba's Heart", "Tubba Blubba", "Big Lantern Ghost", "General Guy", "Lava Piranha", "Huff N. Puff", "Crystal King", "Bowser", "Bowser"]);
    (all.len() > 40).then_some(all)
}

fn add(all: &mut Vec<Beast>, bosses: &mut Vec<(u32, usize)>, number: usize, name: &str, hp: u32) {
    let (boss, name) = name.strip_prefix('*').map_or((false, name), |n| (true, n));
    if name.is_empty() || matches!(hp, 0 | 1 | 65535) || all.iter().any(|b| b.name == name && b.hp == hp) { return }
    if boss { bosses.push((hp, all.len())) }
    all.push(Beast { number: number as u16, name: name.to_string(), hp, level: 0, weak: vec![], absorbs: vec![], steal: vec![], drop: vec![], boss: None });
}
/// Des disques sans dossier lisible : chaque fiche est à une place connue, décalée d'autant sur le second disque.
pub(crate) fn places(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let mut lines = PLACES.lines();
    while let (Some(head), Some(names)) = (lines.next(), lines.next()) {
        let Some(shifts) = head.strip_prefix("psx - @ ").and_then(|h| h.split(' ').next()) else { continue };
        let list: Vec<(usize, u32, &str)> = names.split('|').filter_map(|n| {
            let mut p = n.splitn(3, ':');
            Some((usize::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?, p.next()?))
        }).collect();
        for shift in std::iter::once(0).chain(shifts.split(',').filter_map(|s| s.parse::<i64>().ok())) {
            let holds = |at: usize, hp: u32| {
                let Some(b) = file(&format!("@{}+{}", (at / 2048) as i64 + shift, 4096)) else { return false };
                // Une vie au-delà de 65535 déborde sur les deux octets suivants.
                life(&b, at % 2048, "<") == Some(hp & 0xFFFF) && (hp < 65536 || life(&b, at % 2048 + 2, "<") == Some(hp >> 16))
            };
            if !list.iter().step_by(list.len() / 4).all(|(at, hp, _)| holds(*at, *hp)) { continue }
            let (mut all, mut bosses) = (vec![], vec![]);
            // Sur un disque, chaque fiche est à sa place : la ligne d'en-tête ne donne que leur nombre.
            let head = format!("= psx @ 0 {} -", list.len());
            let loot: Vec<&str> = LOOT.lines().skip_while(|l| *l != head).skip(1).take_while(|l| !l.starts_with("= ")).collect();
            for (i, (at, hp, name)) in list.iter().enumerate() {
                if !holds(*at, *hp) { continue }
                add(&mut all, &mut bosses, i, name, *hp);
                if loot.is_empty() { continue }
                let Some(b) = file(&format!("@{}+6144", (at / 2048) as i64 + shift - 1)) else { continue };
                for l in &loot { tell(l, all.last_mut()?, |off| b.get((2048 + at % 2048).checked_add_signed(off)?).copied()) }
            }
            crown(&mut all, &bosses);
            return Some(all);
        }
    }
    None
}

/// Ces deux cartouches n'ont que des majuscules : « FIRE ANT » devient « Fire Ant ».
fn phantasy(rom: &[u8], sheet: &Sheet) -> Option<Vec<Beast>> {
    let mut all = sheet.read(rom)?;
    for b in &mut all {
        let mut start = true;
        b.name = b.name.chars().map(|c| { let up = if start { c.to_ascii_uppercase() } else { c }; start = matches!(c, ' ' | '-' | '.'); up }).collect();
    }
    all.retain(|b| b.name != "Nothing" && !(b.name == "Zio" && b.hp > 10000));
    rank(&mut all, sheet.bosses);
    Some(all)
}

/// Phantasy Star III : chaque fiche porte le numéro de son nom. Les humains d'abord en 30 octets, les autres en 36.
fn star3(rom: &[u8]) -> Option<Vec<Beast>> {
    let names: Vec<String> = rom[find(rom, b"Glop\xFCOoze\xFC")?..].split(|b| *b == 0xFC).take(140).map(|b| ASCII.read(b)).collect();
    let near = (0x3A000..0x3B000usize).step_by(2);
    let start = near.clone().find(|a| [120, 32, 89].iter().enumerate().all(|(i, hp)| value(rom, a + 30 * i + 8, true) == Some(i as u16 + 1) && value(rom, a + 30 * i + 14, true).is_some_and(|v| v > 0 && v < 400 || v == *hp)))?;
    let mut all: Vec<Beast> = vec![];
    let (mut at, mut step) = (start, 30);
    while let (Some(id), Some(hp)) = (value(rom, at + 8, true), value(rom, at + 14, true)) {
        // Au-delà du 90e, les noms et les fiches ne se correspondent plus de façon sûre.
        if id > 90 { break }
        if id == 55 { step = 36 }
        if let Some(name) = names.get((id as usize).wrapping_sub(1)).filter(|_| hp > 0 && hp < 2000) {
            if !all.iter().any(|b| b.name == *name) { all.push(blank(id as usize, name.clone(), hp as u32, 0)) }
        }
        at += step;
    }
    Some(all)
}

/// Lufia : le nom sur dix lettres, puis la vie six octets plus loin.
fn lufia(rom: &[u8]) -> Option<Vec<Beast>> {
    let start = find(rom, b"Jellyfish ")?;
    let mut all: Vec<Beast> = vec![];
    for at in start..start + 0x2700 {
        let s = rom.get(at..at + 18)?;
        let plain = s[0].is_ascii_uppercase() && s[..10].iter().all(|c| c.is_ascii_alphanumeric() || b" .'-@".contains(c));
        // La lettre d'avant est un réglage de la fiche précédente, jamais le début d'un nom.
        if !plain || s[11] > 0x20 || s[10] & 0x60 != 0 && s[10] < 0x80 { continue }
        let (name, hp) = (ASCII.read(&s[..10]).replace('@', " ").trim().to_string(), u16::from_le_bytes([s[16], s[17]]) as u32);
        if name == "Dummy" || name.len() < 3 || hp == 0 || hp == 65535 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
        all.push(blank(all.len(), name, hp, 0));
    }
    rank(&mut all, &["Gades", "Amon", "Erim", "Daos"]);
    Some(all)
}

const WARRIOR: Letters = Letters { runs: &[(0, '0', 10), (10, 'A', 26), (36, 'a', 26)], odd: &[(0xDB, " "), (0xB0, " ")] };
/// Dragon Warrior I & II, puis III, sur Game Boy Color : les noms à la suite, et des fiches de taille fixe dans le même ordre.
fn warrior(rom: &[u8]) -> Option<Vec<Beast>> {
    let slime = [0xF0, 28, 47, 44, 48, 40, 0xF0];
    let two = rom.get(0x134..0x139)? == b"DW1&2";
    let (from, table, step, count) = if two { (0x39460, 0xD2CA9, 18, 122) } else { (0x182500, 0x42AFB, 26, 170) };
    let names = from + find(rom.get(from..from + 0x400)?, &slime)? + 1;
    let (mut all, mut bosses) = (vec![], vec![]);
    for (i, name) in rom.get(names..names + 0x1000)?.split(|b| *b == 0xF0).enumerate().take(count) {
        let b = rom.get(table + step * i..)?.get(..2)?;
        let (hp, boss) = if two {
            // Le combat remplace la vie des quatre derniers, trop grande pour la fiche.
            let hp = match i { 39 => 350, 119 => 320, 120 => 460, 121 => 1750, _ => b[0] as u32 };
            (hp, matches!(i, 24 | 36 | 38 | 39 | 117..=121))
        } else {
            // Des gains de loterie sont rangés au milieu des ennemis.
            if (140..=148).contains(&i) { continue }
            (u16::from_le_bytes([b[0], b[1]]) as u32, matches!(i, 101 | 102 | 112 | 130..=135 | 137 | 138 | 157))
        };
        add(&mut all, &mut bosses, i, &format!("{}{}", if boss { "*" } else { "" }, WARRIOR.read(name)), hp);
    }
    // Les boss du second jeu viennent après ceux du premier.
    if two { for (hp, n) in &mut bosses { if all[*n].number >= 40 { *hp += 1_000_000 } } }
    crown(&mut all, &bosses);
    (all.first()?.hp == if two { 3 } else { 8 }).then_some(all)
}

const SAGA: Letters = Letters { runs: &[(0x80, '0', 10), (0x8A, 'A', 26), (0xA4, 'a', 26)], odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-")] };
const SAGA2: Letters = Letters { runs: &[(0xB0, '0', 10), (0xBA, 'A', 26), (0xD4, 'a', 26)], odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-")] };
/// Final Fantasy Legend I et II : des noms de huit lettres. Dans le premier, la fiche ne donne qu'un rang dans la liste des vies.
fn saga(rom: &[u8]) -> Option<Vec<Beast>> {
    let second = rom.get(0x138)? == &b'2';
    let two = |a: usize| rom.get(a..a + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32);
    let (mut all, mut bosses) = (vec![], vec![]);
    for i in 0..if second { 256 } else { 200 } {
        let (letters, name, hp) = if second { (&SAGA2, 0x3EEC0 + 8 * i, two(0x36F82 + 10 * i)?) } else { (&SAGA, 0x14000 + 8 * i, two(0x1B254 + 2 * (*rom.get(0x1AAE9 + 9 * i)? as usize & 31))?) };
        // Les héros, leurs alliés et les modèles de personnages ne sont pas des ennemis.
        if if second { matches!(i, 225..=235 | 240..=244) } else { matches!(i, 173..=188) } { continue }
        let boss = if second { matches!(i, 236 | 239 | 248..=255) } else { i >= 189 };
        add(&mut all, &mut bosses, i, &format!("{}{}", if boss { "*" } else { "" }, letters.read(rom.get(name..name + 8)?)), hp);
    }
    crown(&mut all, &bosses);
    // Le premier ennemi sert de repère : une autre édition range tout ailleurs.
    all.first()?.name.eq_ignore_ascii_case(if second { "Fungus" } else { "Fly" }).then_some(all)
}

/// Lufia: The Legend Returns : les noms anglais et allemands alternés, et des fiches de taille variable rangées dans le même ordre.
fn returns(rom: &[u8]) -> Option<Vec<Beast>> {
    let two = |a: usize| rom.get(a..a + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let names = find(rom, b"None\0Frei\0Leech\0")?;
    // La table des places commence une page de la cartouche : la première fiche, vide, suit toujours la table.
    let table = (0..rom.len()).step_by(0x4000).find(|t| two(*t) == Some(0x800) && two(t + 2) == Some(0x822))?;
    let (mut all, mut bosses, mut before) = (vec![], vec![], 0);
    for (i, name) in rom[names..].split(|b| *b == 0).step_by(2).enumerate().take(0x400) {
        let place = two(table + 2 * i)?;
        if place <= before { break }
        before = place;
        let boss = matches!(i, 131 | 133..=136 | 138 | 139 | 141..=147 | 149..=165 | 209..=211);
        if i > 0 { add(&mut all, &mut bosses, i, &format!("{}{}", if boss { "*" } else { "" }, String::from_utf8_lossy(name)), two(table + place + 4)? as u32) }
    }
    crown(&mut all, &bosses);
    (!all.is_empty()).then_some(all)
}

/// Où sont les ennemis de Suikoden II : un fichier par ligne, puis leurs places dedans.
const SUIKODEN_PLACES: &str = include_str!("../assets/suikoden2.txt");
const SUIKODEN: Letters = Letters { runs: &[(0x11, 'a', 26), (0x3B, 'A', 26)], odd: &[(0x10, " "), (0x66, "."), (0x6C, "-"), (0x62, "'"), (0x55, "'"), (0x56, "'")] };
/// Suikoden II : le nom sur 16 lettres, sept caractéristiques, la vie, le niveau.
pub(crate) fn suikoden(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    file("CDROM/210_BOSS/NEC1.BIN@0+16")?;
    let mut all: Vec<Beast> = vec![];
    for line in SUIKODEN_PLACES.lines() {
        let mut parts = line.split(' ');
        let path = parts.next()?;
        for at in parts.filter_map(|p| p.parse::<usize>().ok()) {
            let Some(b) = file(&format!("CDROM/{path}@{}+4096", at / 2048)) else { continue };
            let Some(s) = b.get(at % 2048..).and_then(|b| b.get(..40)) else { continue };
            // Une autre édition du disque range ses fichiers autrement : rien n'est affiché au hasard.
            if s[33..36] != [0; 3] || !(1..100).contains(&s[32]) || !(0x3B..0x55).contains(&s[0]) { continue }
            let name = SUIKODEN.read(s[..16].split(|b| *b == 0).next()?);
            let hp = u16::from_le_bytes([s[30], s[31]]) as u32;
            if hp == 0 || name.chars().any(|c| c == '\'') || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
            all.push(blank(all.len(), name, hp, s[32]));
        }
    }
    all.sort_by_key(|b| (b.level, b.hp));
    for (i, b) in all.iter_mut().enumerate() { b.number = i as u16 }
    rank(&mut all, &["Mist Shade", "Double Head", "Rowd", "Pest rat", "Abomination", "Worm", "Neclord", "Sierra", "Golden Wolf", "Luca", "Lucia", "Bone Dragon", "Gorudo", "Stone Golem", "Harpy", "Culgan", "Seed", "Rune"]);
    (all.len() > 50).then_some(all)
}

/// Chocobo's Dungeon 2 : chaque donjon a sa liste, et les mêmes monstres reviennent de l'une à l'autre. Celles-ci les contiennent tous.
const DUNGEONS: [u32; 29] = [
    0xC66804, 0xE7B9E8, 0x10CA28C, 0x133A978, 0x13B54E4, 0x145835C, 0x14CDDFC, 0x154CC58, 0x16D7474, 0x174D470, 0x20338D4, 0x278D418, 0x2886FB8, 0x3086144, 0x317D2BC,
    0x34604E0, 0x34E1ABC, 0x39C2A54, 0x3C752DC, 0x42BADD4, 0x520CBBC, 0x57195A8, 0x592D2A8, 0x59A7520, 0x6060E1C, 0x66890BC, 0x6887D7C, 0x690A4AC, 0x6994B10,
];
pub(crate) fn chocobo(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let mut all: Vec<Beast> = vec![];
    for at in DUNGEONS {
        let b = file(&format!("ALLBIN.BIN@{}+4096", at / 2048))?;
        for r in b.get(at as usize % 2048..)?.chunks_exact(72).take(13) {
            // Dix-neuf octets de nom, puis la fiche : vie, expérience, attaque, défense.
            let end = r[..19].iter().position(|c| *c == 0).unwrap_or(19);
            let hp = u16::from_le_bytes([r[24], r[25]]) as u32;
            if end < 3 || !r[0].is_ascii_uppercase() || !r[..end].iter().all(|c| matches!(c, 32..=126)) || r[end..19].iter().any(|c| *c != 0) || hp == 0 { break }
            let name = String::from_utf8_lossy(&r[..end]).into_owned();
            if name != "Skull-hammer" && !all.iter().any(|b| b.name == name) { all.push(blank(all.len(), name, hp, 0)) }
        }
        if all.first()?.name != "Goblin" { return None }
    }
    rank(&mut all, &["Skull Hammer", "Imp Robo Boss", "Ultros", "Imp Robo Boss #99", "Glass Goth", "Glass Goth X", "Glass Goth Z", "Omega", "Leviathan"]);
    (all.len() > 150).then_some(all)
}

/// Symphony of the Night : une fiche tous les 40 octets, qui commence par l'adresse de son nom.
pub(crate) fn symphony(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let b = file("DRA.BIN")?;
    let word = |a: usize| b.get(a..a + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]).wrapping_sub(0x800A0000) as usize);
    let named = |a: usize| word(a).filter(|p| (0x3C000..0x43000).contains(p));
    let start = (0..b.len() - 1700).step_by(4).find(|a| (0..40).all(|k| named(a + 40 * k).is_some()) && !(0..5).all(|k| named(a + 4 + 40 * k).is_some()))?;
    let text = |p: usize| Some(b.get(p..)?.iter().take(40).take_while(|c| **c != 0xFF).filter(|c| **c < 0x5F).map(|c| (c + 0x20) as char).collect::<String>().trim().to_string());
    // Les objets : armes et choses à manger, puis ce qui se porte. Chaque liste se retrouve par l'un de ses noms.
    let list = |name: &str, before: usize| {
        let word: Vec<u8> = name.bytes().map(|c| c - 0x20).collect();
        let at = b.windows(word.len()).position(|w| w == word)?;
        (0..b.len() - 4).step_by(4).find(|a| named(*a) == Some(at))?.checked_sub(before)
    };
    let (arms, worn) = (list("Shield rod", 4 * 52), list("Cloth tunic", 32));
    let mut all: Vec<Beast> = vec![];
    for a in (start..).step_by(40).take(500) {
        let Some(p) = named(a) else { break };
        let (name, hp) = (text(p)?, value(&b, a + 4, false)? as u32);
        // Les morceaux d'un ennemi portent son nom avec une vie infinie ou d'un seul point.
        if name.len() < 3 || matches!(hp, 0 | 1) || hp >= 32767 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
        let mut one = blank(all.len(), name, hp, value(&b, a + 22, false)?.min(99) as u8);
        let kinds = |at: usize| value(&b, a + at, false).map(|v| [("Feu", 15), ("Glace", 13), ("Foudre", 14), ("Sacré", 12)].into_iter().filter(|(_, bit)| v >> bit & 1 != 0).map(|(n, _)| n).collect::<Vec<_>>());
        (one.weak, one.absorbs) = (kinds(14)?, kinds(20)?);
        if let (Some(arms), Some(worn)) = (arms, worn) {
            for id in [26, 28].into_iter().filter_map(|at| (value(&b, a + at, false)? as usize).checked_sub(128)) {
                let Some(item) = named(if id < 169 { arms + 52 * id } else { worn + 32 * (id - 169) }).and_then(text) else { continue };
                if !item.is_empty() && !one.drop.contains(&item) { one.drop.push(item) }
            }
        }
        all.push(one);
    }
    rank(&mut all, &["Slogra", "Gaibon", "Doppleganger10", "Hippogryph", "Lesser Demon", "Karasuman", "Olrox", "Minotaurus", "Werewolf", "Scylla", "Granfaloon", "Cerberos", "Richter Belmont", "Medusa", "The Creature", "Trevor", "Sypha", "Akmodan II", "Doppleganger40", "Beezelbub", "Death", "Galamoth", "Shaft", "Dracula"]);
    (all.len() > 50).then_some(all)
}

const VAGRANT: Letters = Letters { runs: &[(0x0A, 'A', 26), (0x24, 'a', 26), (0, '0', 10)], odd: &[(0xFA, " "), (0xA7, "-"), (0x8F, " ")] };
/// Vagrant Story : chaque zone du jeu a les fiches de ses ennemis.
pub(crate) fn vagrant(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    file("MAP/ZONE009.ZND@0+16")?;
    let mut all: Vec<Beast> = vec![];
    for zone in 0..256 {
        let path = format!("MAP/ZONE{zone:03}.ZND");
        let word = |b: &[u8], a: usize| b.get(a..a + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize);
        let Some(h) = file(&format!("{path}@0+2048")) else { continue };
        let (Some(at), Some(size)) = (word(&h, 8), word(&h, 12)) else { continue };
        if size < 1128 || size > 1 << 17 { continue }
        let Some(b) = file(&format!("{path}@{}+{}", at / 2048, at % 2048 + size)) else { continue };
        let Some(b) = b.get(at % 2048..) else { continue };
        let n = word(b, 0).unwrap_or(0).min(64);
        for s in (0..n).filter_map(|i| b.get(4 + 8 * n + 1124 * i..)?.get(..32)) {
            // Un espace s'écrit sur deux octets, le second donne sa largeur.
            let mut letters = vec![];
            let mut text = s[4..28].iter().take_while(|c| **c != 0xE7);
            while let Some(c) = text.next() { letters.push(*c); if *c == 0xFA { text.next(); } }
            let (name, hp) = (VAGRANT.read(&letters), u16::from_le_bytes([s[28], s[29]]) as u32);
            if name.len() < 3 || matches!(hp, 0 | 1) || hp > 9999 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
            all.push(blank(all.len(), name, hp, 0));
        }
    }
    rank(&mut all, &["Minotaur", "Dullahan", "Mandel", "Golem", "Dragon", "Duane", "Grissom", "Goodwin", "Sackheim", "Wyvern", "Rosencrantz", "Kraken", "Ogre", "Earth Dragon", "Snow Dragon", "Ifrit", "Marid", "Dao", "Djinn", "Arch Dragon", "Death", "Guildenstern"]);
    (all.len() > 50).then_some(all)
}

const SEVENTH: Sheet = Sheet {
    names: Names::Flow(&[0x23, 0x3E, 0x46, 0x48, 0x47, 0xF7], 0xF7),
    letters: Letters { runs: &[(0x20, 'A', 26), (0x3A, 'a', 26)], odd: &[(0x0D, " "), (0x6A, "."), (0x68, "-")] },
    step: 42, lives: &[30, 80, 210, 67, 250, 85], big: false, count: 95,
    bosses: &["Romus", "R-Pison", "M-Pison", "Doros", "Serpent", "Foma", "Dolosu", "Garius", "Gariso", "Goron", "Griffan", "Gorsia"],
};
const BREATH_BOSSES: &[&str] = &["Frog", "General", "Knight", "Wisp", "Squid", "Pincher", "Gremlin", "Cloud", "EyeSpy", "SandWorm", "Octo", "Bain", "GrimFowl", "Toad", "Avian", "Mothro", "Cerl", "Mote", "HornToad", "Goda", "Sara", "Zog", "Jade", "Goddess"];
const BREATH: Sheet = Sheet {
    names: Names::Every(&[0xC6, 0x92, 0x8F, 0x87, 0], 31, 8),
    letters: Letters { runs: &[(0xC1, 'A', 26), (0x81, 'a', 26)], odd: &[(0x2E, ".")] },
    step: 31, lives: &[180, 390, 0, 0, 180, 15, 3000, 25], big: false, count: 126, bosses: BREATH_BOSSES,
};
const GBA_LETTERS: Letters = Letters { runs: &[(0x2A, 'A', 26), (0x48, 'a', 26)], odd: &[(0xEF, "."), (0x02, " ")] };
const BREATH_GBA: Sheet = Sheet {
    names: Names::Flow(&[0x2F, 0x59, 0x56, 0x4E, 0, 0x34, 0x55], 0),
    letters: GBA_LETTERS, step: 31, lives: &[180, 390, 0, 0, 180, 15, 3000, 25], big: false, count: 126, bosses: BREATH_BOSSES,
};
const BREATH2_GBA: Sheet = Sheet {
    names: Names::Every(&[0x2B, 0x50, 0x59, 0x5C, 0x49, 0x5C, 0x59, 0x5C, 34, 0, 0, 0, 5], 32, 8),
    letters: GBA_LETTERS, step: 32, lives: &[34, 21, 105, 13, 136, 105], big: false, count: 200, bosses: crate::beasts::BREATH2_BOSSES,
};
const MANA: Sheet = Sheet {
    names: Names::Flow(&[0xAC, 0x81, 0x82, 0x89, 0x94, 0x85, 0], 0),
    letters: Letters { runs: &[(0x9B, 'A', 26), (0x81, 'a', 26), (0xB5, '0', 10)], odd: &[(0x80, " "), (0xC2, "'")] },
    step: 29, lives: &[20, 65, 60, 60, 36, 140], big: false, count: 127,
    bosses: &["Mantis Ant", "Tropicallo", "Spikey Tiger", "Wall Face", "Jabberwocky", "Spring Beak", "Great Viper", "Boreal Face", "Frost Gigas", "Minotaur", "Doom's Wall", "Vampire", "Metal Mantis", "Blue Spike", "Gorgon Bull", "Hydra", "Kettle Kin", "Fire Gigas", "Red Dragon", "Axe Beak", "Blue Dragon", "Snow Dragon", "Dragon Worm", "Aegagropilon", "Hexas", "Thunder Gigas", "Buffy", "Dread Slime", "Dark Lich", "Mana Beast"],
};
const PHANTASIA: Sheet = Sheet {
    names: Names::Flow(b"Arch Knight\0", 0), letters: ASCII, step: 56, lives: &[9200, 3450, 20000, 50, 860], big: false, count: 184,
    bosses: &["Jahmir", "Demitel", "Ishrantu", "Dhaos"],
};
const ARIA: Sheet = Sheet {
    names: Names::Flow(b"Bat\x06\x0A\0\0\0\0\0\x01\0Zombie", 0x0A), letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[] },
    step: 36, lives: &[10, 18, 20, 20, 60], big: false, count: 112,
    bosses: &["Creaking Skull", "Manticore", "Great Armor", "Big Golem", "Headhunter", "Death", "Legion", "Balore", "Graham", "Chaos"],
};
const HARMONY: Sheet = Sheet {
    names: Names::Known("Bat|Tiny Slime|Slime|Medusa Head|Zombie|Skeleton|Fleaman|Bone Soldier|Armor Knight|Giant Bat|Ghost|Bone Pillar|Large Ghost|White Dragon|Rock Armor|White Dragon Lv2|Lizard Man|Living Armor|Ectoplasm|Skeleton Blaze|Big Skeleton|Flying Bone|Peeping Eye|Skeleton Flail|Skeleton Spear|Red Skeleton|Skeleton Rib|Bone Thrower|Skeleton Ape|Gate Guarder|Golem|Skull Knight|Tiny Devil|Scarecrow|Skeleton Spider|Man-eater|Axe Armor|Witch|Siren|Bomber Armor|Minotaur|Balloon|Big Balloon|Bone Archer|Ruler Sword|Disc Armor|Devil|Merman|Fishman|Arabaki|Ruler Sword Lv2|Feather Demon|Guardian Armor|Boomerang Armor|Giant Merman|Max Slimer|Fleaman Armor|Gold Medusa|Mimic|White Dragon Lv3|Skeleton Mirror|O|Harpy|Axe Armor Lv2|Specter|Bronze Guarder|Peeping Big|Legion (saint)|Shadow|Melty Zombie|Bone Liquid|Ruler Sword Lv3|Poison Lizard|Pazuzu|Spriggan|Gorgon|Blaze Master|Arthro Skeleton|Rare Ghost|Skeleton Glass|Victory Armor|Hammer-Hammer|Disc Armor Lv2|Minotaur Lv2|Legion (corpse)|Talos|Death|Death 2|Pixie|Sylph|Master Lizard|Owl|Clear Bone|JP Bonepillar|Simon Wraith|Pike Master|Cyclops|Maxim|Dracula Wraith|Dracula Wraith 2"),
    letters: ASCII, step: 36, lives: &[1, 3, 32, 1, 2], big: false, count: 100,
    bosses: &["Giant Bat", "Golem", "Living Armor", "Skull Knight", "Devil", "Giant Merman", "Max Slimer", "Minotaur Lv2", "Peeping Big", "Legion (saint)", "Legion (corpse)", "Cyclops", "Shadow", "Pazuzu", "Talos", "Death", "Death 2", "Dracula Wraith", "Dracula Wraith 2"],
};
const SHINING: Sheet = Sheet {
    names: Names::Counted(b"\x06Goblin\x08Bow"), letters: ASCII, step: 16, lives: &[12, 18, 14, 16, 22, 12, 24], big: true, count: 73,
    bosses: &["Marionette", "Laser Eye", "Balbazak", "Elliott", "Cain", "Mishaela", "Chaos", "Colossus", "Ramladu", "Darksol", "Dark Dragon"],
};
const STAR2: Sheet = Sheet {
    names: Names::Every(&[0x10, 0x13, 0x1C, 0x0F, 0, 0x0B, 0x18, 0x1E], 10, 10),
    letters: Letters { runs: &[(0x0B, 'a', 26), (1, '0', 10)], odd: &[(0, " "), (0x46, "-")] },
    step: 64, lives: &[9, 23, 45, 9, 18, 47], big: true, count: 126, bosses: &["Neifirst", "Army Eye", "Darkfrce", "Mombrain"],
};
const STAR4: Sheet = Sheet {
    names: Names::Flow(&[0x08, 0x05, 0x0C, 0x05, 0x18, 0xFF], 0xFF),
    letters: Letters { runs: &[(1, 'a', 26), (0x1B, '0', 10)], odd: &[(0, " "), (0x31, "-"), (0x53, ".")] },
    step: 48, lives: &[90, 20, 70, 40, 100, 135], big: true, count: 152,
    bosses: &["Igglanova", "Juza", "Zio", "Gy-Laguiah", "Dark Force", "De-Vars", "Sa-Lews", "Lashiec", "Xe-A-Thoul", "King Rappy", "Prophallus"],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_tells_what_it_drops_and_fears() {
        const SHEET: &str = "= gba < 8 40,300 XYZ\nlaisse 2,3 1 1=Herb|2=Ring, Cape\ncraint Feu:-1:20-29 Eau:4:12/4\n= gba < 8 40,300 AUTRE\nlaisse 2 1 1=Rien\n= gba < 8@1-9 300 XYZ\nlaisse 3 1 9=Stick";
        let mut rom = vec![0u8; 0x200];
        rom[0xAC..0xAF].copy_from_slice(b"XYZ");
        // Vie, deux objets, faiblesse par bits ; l'autre faiblesse est juste avant la vie.
        rom[0xFF..0x105].copy_from_slice(&[22, 40, 0, 1, 2, 12]);
        rom[0x107..0x10D].copy_from_slice(&[30, 44, 1, 2, 9, 4]);
        let mut all = vec![blank(0, "A".into(), 40, 0), blank(1, "B".into(), 300, 0)];
        loot_of(SHEET, "gba", &rom, &mut all);
        assert_eq!((all[0].drop.join("/"), all[0].weak.clone()), ("Herb/Ring/Cape".into(), vec!["Feu"]));
        assert_eq!((all[1].drop.join("/"), all[1].weak.clone()), ("Stick".into(), vec!["Eau"]));
    }
    #[test]
    fn opens_the_blocks_of_namco() {
        // Trois lettres, quatre fois le même octet, puis les trois lettres recopiées.
        let b = [0b0000_0111, b'A', b'b', b'c', b'.', 0x1F, 0xEF, 0xF0];
        assert_eq!(namco(&b, 10), b"Abc....Abc");
    }

    #[test]
    fn reads_the_life_in_the_cartridge_and_ranks_the_bosses() {
        let places = "nes - t 2 10,300,20\nOgre|*King||*Imp";
        let mut rom = vec![0u8; 64];
        rom[33..41].copy_from_slice(&[10, 0, 44, 0xF1, 20, 0, 9, 0]);
        let all = tables_of(places, "nes", &rom).unwrap();
        assert_eq!(all.iter().map(|b| (b.name.as_str(), b.hp, b.boss)).collect::<Vec<_>>(), [("Ogre", 10, None), ("King", 300, Some(1)), ("Imp", 9, Some(0))]);
        rom[37] = 21;
        assert!(tables_of(places, "nes", &rom).is_none());
    }

    #[test]
    fn matches_names_with_their_life_wherever_they_stand() {
        let mut rom = vec![0u8; 0x2000];
        rom[0x100..0x118].copy_from_slice(b"\x06Goblin\x08Bowrider\x07Durahan");
        for (i, hp) in [12u16, 18, 14, 16, 22, 12, 24].iter().enumerate() { rom[0x800 + 16 * i..][..2].copy_from_slice(&hp.to_be_bytes()) }
        let all = SHINING.read(&rom).unwrap();
        assert_eq!(all[..3].iter().map(|b| (b.name.as_str(), b.hp)).collect::<Vec<_>>(), [("Goblin", 12), ("Bowrider", 18), ("Durahan", 14)]);
        // Sans son tableau de vie, une cartouche n'affiche rien.
        rom[0x810] = 0xFF;
        assert!(SHINING.read(&rom).is_none());
    }
}
