//! Les ennemis d'un jeu, lus dans sa cartouche : vie, points faibles, ce qu'on peut leur prendre.
//! Et ceux du combat en cours, lus dans sa mémoire.

use std::sync::Arc;

use crate::rpg::{ASCII, CHRONO, FF6, Letters, Read};

#[derive(Clone, PartialEq, Debug)]
pub struct Beast {
    pub number: u16,
    /// Dans la langue du jeu.
    pub name: String,
    pub hp: u32,
    pub level: u8,
    pub weak: Vec<&'static str>,
    /// Ces attaques-là le soignent.
    pub absorbs: Vec<&'static str>,
    /// Du plus courant au plus rare.
    pub steal: Vec<String>,
    pub drop: Vec<String>,
    /// Son rang parmi les boss, dans l'ordre de l'histoire.
    pub boss: Option<u8>,
}

/// Un ennemi du combat en cours. Sa case ne change pas pendant le combat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Foe { pub seat: u8, pub number: u16, pub hp: u32, pub hp_max: u32 }

/// Boss de Final Fantasy VI, dans l'ordre où l'histoire les amène ; à la fin, le monde est ouvert.
const FF6_BOSSES: &[u16] = &[
    308, 259, 300, 260, 262, 341, 330, 263, 301, 265, 264, 266, 267, 269, 270, 278, 302, 360, 303, 275, 279, 280,
    283, 284, 285, 286, 290, 362, 291, 292, 281, 272, 358, 329, 331, 332, 338, 339, 36, 336, 337, 257, 268, 273, 381, 295, 296, 297, 298,
];
const ELEMENTS: [&str; 8] = ["Feu", "Glace", "Foudre", "Poison", "Vent", "Sacré", "Terre", "Eau"];

/// Ceux de Chrono Trigger.
const CHRONO_BOSSES: &[u8] = &[
    0x90, 0x93, 0xD4, 0xA9, 0xB3, 0x99, 0x9B, 0x9E, 0x9F, 0xF9, 0x9C, 0x9A, 0xBC, 0xD1, 0x95, 0xA1, 0xA2, 0xF3,
    0xBE, 0xC7, 0xBD, 0xF6, 0xC0, 0xB8, 0x35, 0x37, 0x6F, 0x25, 0x0A, 0xB0, 0xCE,
];
/// Foudre, ombre, eau, feu : l'ordre du jeu.
const CHRONO_ELEMENTS: [&str; 4] = ["Foudre", "Ombre", "Eau", "Feu"];

/// Où lire les ennemis d'une cartouche : les fiches, puis la vie en combat quand on sait où elle est.
pub struct Beasts {
    /// Une liste par langue de la cartouche.
    books: Vec<Arc<Vec<Beast>>>,
    speech: u32,
    foes: Option<Foes>,
    /// La vie dépend du niveau de l'équipe : quatre nombres par ennemi, dans l'ordre de la liste.
    grows: Vec<[u8; 4]>,
}

type Foes = fn(Read, &[Beast]) -> Vec<Foe>;

impl Beasts {
    /// `file` : un fichier du disque, pour les consoles qui en ont.
    pub fn new(system: &str, rom: &[u8], file: crate::shelf_disc::File) -> Option<Self> {
        let at = |a: usize, t: &[u8]| rom.get(a..).is_some_and(|r| r.starts_with(t));
        let one = |l: Option<Vec<Beast>>| l.map(|l| (vec![l], 0));
        // Une cartouche retouchée a pu déplacer ses fiches : la vie du premier ennemi sert de repère.
        let mut grows = vec![];
        let ((mut books, speech), foes, first): ((Vec<Vec<Beast>>, u32), Option<Foes>, _) = match system {
            "snes" if at(0xFFC0, b"FINAL FANTASY 3") => (one(ff6(rom))?, Some(ff6_foes), 40),
            "snes" if at(0xFFC0, b"CHRONO TRIGGER") => (one(chrono(rom))?, Some(chrono_foes), 1234),
            "snes" if at(0x7FC0, b"FINAL FANTASY 2 ") || at(0x7FC0, b"FINAL FANTASY II ") => (one(ff4(rom))?, Some(ff4_foes), 6),
            "snes" if at(0x7FC0, b"FF MYSTIC QUEST") || at(0x7FC0, b"MYSTIC QUEST LEGEND") => (one(mystic(rom))?, None, 50),
            "snes" if at(0xFFC0, b"EARTH BOUND") => (one(earthbound(rom))?, None, 94),
            "snes" if at(0x7FC0, b"SUPER MARIO RPG") => (one(mario(rom))?, None, 10),
            "snes" if at(0xFFC0, b"BREATH OF FIRE 2") => (one(breath2(rom))?, None, 34),
            "snes" if at(0x7FC0, b"Lufia II") || at(0x7FC0, b"LUFIA II ") => (one(lufia2(rom))?, None, 102),
            "gba" if at(0xA0, b"FF6ADVANCE\0\0BZ6P") => (ff6_gba(rom, 0x737A46 - 8, 0x71BC50, 1056, 395)?, Some(ff6_gba_foes), 40),
            "gba" if at(0xA0, b"FF6ADVANCE\0\0BZ6E") => (ff6_gba(rom, 0x737992 - 8, 0x71BB9C, 1039, 378)?, Some(ff6_gba_foes), 40),
            "gba" if at(0xA0, b"FF5ADVANCE\0\0BZ5P") => (ff5_gba(rom, 0x14F118, 0x14D198, 4933)?, None, 16),
            "gba" if at(0xA0, b"FF5ADVANCE\0\0BZ5E") => (ff5_gba(rom, 0x14D228, 0x14B2A8, 4859)?, None, 16),
            "gba" if at(0xA0, b"FF4ADVANCE\0\0BZ4P") => (ff4_gba(rom, 0xFC41C, 0xFF140, 3278)?, Some(|r, l| ff4_gba_foes(r, l, 0x202309C, 0x2024490)), 6),
            "gba" if at(0xA0, b"FF4ADVANCE\0\0BZ4E") => (ff4_gba(rom, 0xF9114, 0xFBE38, 4395)?, Some(|r, l| ff4_gba_foes(r, l, 0x2023A18, 0x2024E0C)), 6),
            "gba" if at(0xAC, b"AGSE") => (one(golden(rom, 0x80EC8, 0x88E3C, 655, 386, 150))?, None, 0),
            "gba" if at(0xAC, b"AGSF") => (one(golden(rom, 0x85EC8, 0x8DE3C, 902, 364, 150))?, None, 0),
            "gba" if at(0xAC, b"AGFE") => (one(golden(rom, 0xB9EC8, 0xC6688, 1069, 607, 377))?, None, 0),
            "gba" if at(0xAC, b"AGFF") => (one(golden(rom, 0xBEEC8, 0xCB688, 1530, 607, 377))?, None, 0),
            "snes" if at(0xFFC0, b"SECRET OF EVERMORE") => (one(evermore(rom))?, None, 2000),
            "gba" if at(0xAC, b"A88") => (superstar(rom)?, None, 0),
            "md" if at(0x150, b"SHINING FORCE 2 ") || at(0x120, b"SHINING FORCE 2 ") => (one(shining2(rom))?, None, 10),
            "gba" if let Some(books) = crate::sheets::phantasia(rom) => (books, None, 0),
            "snes" | "gba" | "n64" | "gb" | "gbc" if let Some(all) = crate::sheets::tables(system, rom) => (one(Some(all))?, None, 0),
            _ if let Some(all) = crate::sheets::read(system, rom) => (one(Some(all))?, None, 0),
            "nes" => (one(ff1(rom).or_else(|| dragon(rom)).or_else(|| dragon2(rom)).or_else(|| dragon3(rom)).or_else(|| crate::sheets::tables("nes", rom)))?, None, 0),
            // Le fichier des combats n'a ce nom que sur les disques de Final Fantasy VII.
            "psx" => (one(ff7(file).or_else(|| ff8(file, &mut grows)).or_else(|| ff9(file)).or_else(|| legaia(file)).or_else(|| breath4(file)).or_else(|| breath3(file)).or_else(|| grandia(file)).or_else(|| crate::sheets::suikoden(file)).or_else(|| crate::sheets::symphony(file)).or_else(|| crate::sheets::vagrant(file)).or_else(|| crate::sheets::chocobo(file)).or_else(|| crate::sheets::destiny(file)).or_else(|| crate::sheets::places(file)))?, None, 0),
            "sms" => (one(phantasy(rom))?, None, 8),
            _ => return None,
        };
        books.iter_mut().for_each(|b| crate::sheets::loot(system, rom, b));
        let b = books.first()?.first()?;
        (first == 0 || b.number <= 1 && b.hp == first).then(|| Self { books: books.into_iter().map(Arc::new).collect(), speech, foes, grows })
    }
    /// Le niveau de l'équipe a changé : ses ennemis suivent.
    pub fn follow(&mut self, level: u8) {
        if level == 0 || self.grows.is_empty() || self.books[0].first().is_some_and(|b| b.level == level) { return }
        let list = Arc::make_mut(&mut self.books[0]);
        for (b, g) in list.iter_mut().zip(&self.grows) { (b.hp, b.level) = (ff8_life(*g, level), level) }
    }
    /// Les fiches, dans la langue choisie dans le jeu.
    pub fn list(&self, read: Read) -> &Arc<Vec<Beast>> {
        let i = if self.speech == 0 { 0 } else { read(self.speech) as usize };
        &self.books[i.min(self.books.len() - 1)]
    }
    pub fn foes(&self, read: Read) -> Vec<Foe> { self.foes.map_or(vec![], |f| f(read, self.list(read))) }
    pub fn live(&self) -> bool { self.foes.is_some() }
    #[cfg(test)]
    fn first(&self) -> &[Beast] { &self.books[0] }
}

const FF8_ELEMENTS: [&str; 8] = ["Feu", "Glace", "Foudre", "Terre", "Poison", "Vent", "Eau", "Sacré"];
/// Boss de Final Fantasy VIII, par numéro, dans l'ordre de l'histoire ; ceux qu'on peut aller chercher soi-même à la fin.
const FF8_BOSSES: &[u16] = &[
    61, 74, 73, 91, 92, 95, 66, 75, 34, 63, 62, 93, 85, 88, 135, 134, 101, 99, 77, 119, 120, 102, 65, 86, 100, 104, 105, 137, 136, 87, 112, 115, 116, 117,
    11, 12, 38, 30, 109, 94, 130, 133, 132, 121, 113, 122, 124, 126, 70, 83, 84, 67, 90, 114,
];
fn ff8_life([a, b, c, d]: [u8; 4], level: u8) -> u32 {
    let [a, b, c, d, l] = [a, b, c, d, level].map(u32::from);
    a * l * l / 20 + (a + 100 * c) * l + 10 * b + 1000 * d
}
/// Final Fantasy VIII : le premier secteur de l'archive range les programmes ; celui des combats sait où est chaque fiche.
fn ff8(file: crate::shelf_disc::File, grows: &mut Vec<[u8; 4]>) -> Option<Vec<Beast>> {
    let disk = (1..=4).find(|n| file(&format!("FF8DISC{n}.IMG@0+16")).is_some())?;
    let head = file(&format!("FF8DISC{disk}.IMG@0+2048"))?;
    let (at, size) = (long(&head, 25 * 8)?, long(&head, 25 * 8 + 4)?);
    let code = file(&format!("@{at}+{}", size.min(1 << 20)))?;
    // Une longue suite « secteur, taille » où chaque fichier commence là où finit le précédent.
    let pair = |a: usize| Some((long(&code, a)?, long(&code, a + 4)?));
    let follows = |a: usize| pair(a).zip(pair(a + 8)).is_some_and(|((l, n), (m, _))| l > at && n < 1 << 21 && m == l + n.div_ceil(2048));
    let table = (0..code.len()).step_by(4).find(|a| (0..60).all(|k| follows(a + 8 * k)))?;
    let piece = |lba: usize, from: usize, size: usize| Some(file(&format!("@{}+{}", lba + from / 2048, from % 2048 + size))?.split_off(from % 2048));
    let card = |k: usize| {
        let (lba, _) = pair(table + 8 * k)?;
        let h = piece(lba, 0, 64)?;
        (long(&h, 0)? == 11 && long(&h, 4)? == 52).then_some(())?;
        piece(lba, long(&h, 28)?, 380)
    };
    // Les monstres sont les seuls fichiers de onze chapitres. Le premier est un brouillon.
    let first = (0..400).find(|k| card(*k).is_some())?;
    let kernel = (827..860).find_map(|l| file(&format!("@{l}+{}", 1 << 16)).filter(|k| k.starts_with(&[56, 0, 0, 0])));
    let items = kernel.and_then(|k| crate::shelf_disc::ff8(&|a| k.get((a as usize).wrapping_sub(crate::shelf_disc::KERNEL as usize)).copied().unwrap_or(0))).unwrap_or_default();
    let mut all: Vec<Beast> = vec![];
    for n in 1..144 {
        let Some(s) = card(first + n) else { continue };
        let grow = [s[24], s[25], s[26], s[27]];
        // Le joueur choisit ce nom-là ; le jeu l'écrit avec un code.
        let name = if s[0] == 3 { "Griever".into() } else { crate::shelf_disc::eight(&|a| s.get(a as usize).copied().filter(|_| a < 24).unwrap_or(0), 0) };
        // Des décors et des acteurs, avec dix points de vie.
        if name.len() < 2 || grow == [0, 1, 0, 0] && name != "PuPu" { continue }
        if all.iter().zip(&*grows).any(|(b, g)| b.name == name && *g == grow) { continue }
        let kind = |keep: fn(u8) -> bool| FF8_ELEMENTS.iter().zip(&s[0x160..0x168]).filter(|(_, v)| keep(**v)).map(|(n, _)| *n).collect::<Vec<_>>();
        let loot = |at: usize| { let mut l: Vec<String> = s[at..at + 8].chunks(2).filter(|c| c[0] != 0).filter_map(|c| items.get(c[0] as usize).cloned()).filter(|n| !n.is_empty()).collect(); l.dedup(); l };
        let some = |l: Vec<String>, rate: u8| if rate == 0 { vec![] } else { l };
        all.push(Beast { weak: kind(|v| v < 80), absorbs: kind(|v| v > 90), steal: some(loot(0x11C), s[0x14C]), drop: some(loot(0x134), s[0x14D]), ..blank(n, name, ff8_life(grow, 10), 10) });
        grows.push(grow);
    }
    number(&mut all, FF8_BOSSES);
    (all.len() > 100).then_some(all)
}

const FF9_ELEMENTS: [&str; 8] = ["Feu", "Glace", "Foudre", "Terre", "Eau", "Vent", "Sacré", "Ombre"];
/// Boss de Final Fantasy IX. Chaque disque n'a que les siens.
const FF9_BOSSES: &[&str] = &[
    "Masked Man", "King Leo", "Prison Cage", "Plant Brain", "Black Waltz 1", "Sealion", "Black Waltz 2", "Black Waltz 3", "Gizamaluke", "Zaghnol", "Antlion", "Beatrix",
    "Zorn", "Thorn", "Lani", "Ralvuimago", "Hilgigars", "Soulcage", "Scarlet Hair", "Meltigemini", "Ark", "Valia Pira", "Earth Guardian", "Taharka", "Silver Dragon", "Garland", "Kuja",
    "Nova Dragon", "Maliris", "Tiamat", "Kraken", "Lich", "Deathguise", "Trance Kuja", "Necron", "Quale", "Hades", "Ozma",
];
/// Ceux dont l'histoire arrête le combat à 10 000 : le disque leur donne d'autant plus de vie.
const FF9_STOPPED: &[&str] = &["Armodullahan", "Ralvurahva", 
    "Masked Man", "King Leo", "Baku", "Prison Cage", "Plant Brain", "Black Waltz 2", "Black Waltz 3", "Zaghnol", "Beatrix", "Zorn", "Thorn", "Lani", "Ralvuimago", "Hilgigars", "Soulcage",
    "Scarlet Hair", "Antlion", "Valia Pira", "Silver Dragon", "Garland", "Kuja", "Nova Dragon", "Deathguise", "Trance Kuja", "Necron", "Hades", "Ozma",
];
/// Final Fantasy IX : le sixième dossier de l'archive a un paquet par combat, avec ses textes et ses fiches de 116 octets.
fn ff9(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let head = file("FF9.IMG@0+2048").filter(|h| h.starts_with(b"FF9 "))?;
    let (from, to) = (long(&head, 16 + 16 * 5 + 12)?, long(&head, 16 + 16 * 6 + 12)?);
    let data = file(&format!("FF9.IMG@{from}+{}", to.checked_sub(from)? * 2048))?;
    let read = |b: &[u8]| b.iter().take_while(|c| **c != 0xFF).map(|c| crate::shelf_disc::nine(*c)).collect::<Option<String>>();
    // Les noms des objets sont dans le programme, à la suite.
    let code = String::from_utf8(crate::shelf_disc::serial(file)).ok().and_then(|n| file(&n)).unwrap_or_default();
    let first = code.windows(14).position(|w| w == [0x17, 0x30, 0x3C, 0x3C, 0x34, 0x41, 0xFF, 0x13, 0x30, 0x36, 0x36, 0x34, 0x41, 0xFF]);
    let items: Vec<String> = first.map_or(vec![], |a| code[a..].split(|c| *c == 0xFF).take(255).map(|b| b.iter().filter_map(|c| crate::shelf_disc::nine(*c)).collect()).collect());
    let mut all: Vec<Beast> = vec![];
    for pack in data.chunks(2048).enumerate().filter(|(_, c)| c[0] == 0xDB && c[1] < 20 && c[2..4] == [0, 0]).map(|(i, _)| &data[i * 2048..]) {
        let part = |kind: usize| (0..pack[1] as usize).map(|k| 4 + 4 * k).find_map(|a| long(pack, a).filter(|v| v >> 24 == kind).map(|v| a + (v & 0xFF_FFFF) + 16));
        let (Some(text), Some(scene)) = (part(6), part(0x10)) else { continue };
        let Some(&[_, places, kinds, _]) = pack.get(scene..scene + 4) else { continue };
        for k in 0..kinds as usize {
            let Some(s) = pack.get(scene + 8 + 56 * places as usize + 116 * k..).and_then(|s| s.get(..116)) else { continue };
            let Some(name) = two(pack, text + 4 + 4 * k).and_then(|a| read(pack.get(text + 4 + a as usize..)?.get(..32)?)) else { continue };
            let mut hp = two(s, 12)?;
            // Acteurs et brouillons laissés par les auteurs du jeu.
            if name.len() < 2 || hp == 0 || ["Dummy", "Blank", "Garnet", "Weimar", "Haagen", "True", "False", "Type A"].contains(&name.as_str()) { continue }
            if hp > 10000 && FF9_STOPPED.contains(&name.as_str()) { hp -= 10000 }
            if all.iter().any(|b| b.name == name && b.hp == hp) { continue }
            let loot = |b: &[u8]| { let mut l: Vec<String> = b.iter().filter_map(|i| items.get(*i as usize).cloned()).filter(|n| !n.is_empty()).collect(); l.dedup(); l };
            all.push(Beast { weak: bits(s[63], &FF9_ELEMENTS), absorbs: bits(s[61], &FF9_ELEMENTS), drop: loot(&s[20..24]), steal: loot(&s[24..28]), ..blank(all.len(), name, hp, s[64]) });
        }
    }
    // La dernière forme d'un boss est la plus résistante ; les autres du même nom sont des ennemis ordinaires.
    all.sort_by_key(|b| (b.level, b.hp));
    for (i, n) in FF9_BOSSES.iter().enumerate() {
        if let Some(b) = all.iter_mut().filter(|b| b.name == *n).max_by_key(|b| b.hp) { b.boss = Some(i as u8) }
    }
    (all.len() > 20).then_some(all)
}

fn long(b: &[u8], a: usize) -> Option<usize> { Some(u32::from_le_bytes(b.get(a..a + 4)?.try_into().ok()?) as usize) }
/// Un dossier du disque : nom, secteur et taille de ce qu'il contient.
fn folder(file: crate::shelf_disc::File, path: &str) -> Option<Vec<(String, usize, usize)>> {
    let head = file("@16+2048")?;
    let (mut at, mut size) = (long(&head, 158)?, long(&head, 166)?);
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    loop {
        let data = file(&format!("@{at}+{}", size.min(1 << 18)))?;
        let mut all = vec![];
        for page in data.chunks(2048) {
            let mut i = 0;
            while let Some(r) = page.get(i).filter(|n| **n > 33).and_then(|n| page.get(i..i + *n as usize)) {
                let name = r.get(33..33 + r[32] as usize).unwrap_or(&[]).split(|c| *c == b';').next().unwrap_or(&[]);
                all.push((String::from_utf8_lossy(name).into_owned(), long(r, 2)?, long(r, 10)?));
                i += r.len();
            }
        }
        let Some(p) = parts.next() else { return Some(all) };
        (_, at, size) = all.into_iter().find(|f| f.0.eq_ignore_ascii_case(p))?;
    }
}
/// Les paquets de Breath of Fire : le morceau que le jeu charge à l'adresse `at`.
fn packed(file: crate::shelf_disc::File, sector: usize, at: usize) -> Option<Vec<u8>> {
    let head = file(&format!("@{sector}+2048"))?;
    let mut next = sector + 1;
    for k in 0..long(&head, 0)?.min(100) {
        let (size, to) = (long(&head, 16 + 16 * k)?, long(&head, 20 + 16 * k)?);
        if to == at { return file(&format!("@{next}+{size}")) }
        next += size.div_ceil(2048);
    }
    None
}
/// Un texte ordinaire ; Breath of Fire III écrit 255 pour l'espace et `>` pour le point.
fn ordinary(b: &[u8]) -> String {
    b.iter().take_while(|c| **c != 0).map(|c| match c { 0xFF => ' ', b'>' => '.', 0x8E => '\'', c => *c as char }).collect::<String>().trim().into()
}

/// Boss de Breath of Fire III, à peu près dans l'ordre de l'histoire.
const BREATH3_BOSSES: &[u16] = &[14, 42, 43, 62, 61, 37, 38, 39, 40, 41, 91, 65, 75, 71, 97, 100, 355, 354, 358, 105, 1130, 176, 177, 1141, 119, 148, 166, 167, 1192, 425, 180, 124];
/// Breath of Fire III : chaque lieu a les fiches de ses huit ennemis au plus.
fn breath3(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    folder(file, "BIN/BENEMY")?;
    let mut all: Vec<Beast> = vec![];
    for dir in 0..10 {
        for (name, sector, _) in folder(file, &format!("BIN/WORLD0{dir}")).unwrap_or_default() {
            if !name.starts_with("AREA") { continue }
            let Some(b) = packed(file, sector, 0x800E4000) else { continue };
            for s in (0..8).filter_map(|k| b.get(0x48 + 0x88 * k..)?.get(..0x88)) {
                let (name, id, hp) = (ordinary(&s[..8]), s[8] as usize + ((s[9] as usize) << 8), two(s, 32)?);
                if name.is_empty() || hp == 0 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
                all.push(blank(id, name, hp, 0));
            }
        }
    }
    number(&mut all, BREATH3_BOSSES);
    (all.len() > 50).then_some(all)
}

/// Breath of Fire IV : pareil, dans les lieux de combat ; les boss ont les leurs.
fn breath4(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let mut all: Vec<Beast> = vec![];
    for (file_name, sector, _) in folder(file, "BIN/BWORLD")? {
        let Some(b) = packed(file, sector, 0x801F5800) else { continue };
        for s in (0..8).filter_map(|k| b.get(0xA0 + 0x108 * k..)?.get(..0x108)) {
            let (name, hp) = (ordinary(&s[..8]), two(s, 40)?);
            if name.is_empty() || name == "Dummy" || name == "????" || hp == 0 || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
            let boss = file_name.starts_with("BOSS").then_some(all.len().min(255) as u8);
            all.push(Beast { boss, ..blank(all.len(), name, hp, 0) });
        }
    }
    (all.len() > 50).then_some(all)
}

/// Boss de Grandia, à peu près dans l'ordre de l'histoire ; les derniers sont facultatifs.
const GRANDIA_BOSSES: &[u16] = &[67, 254, 150, 204, 156, 209, 213, 211, 174, 164, 170, 172, 206, 215, 225, 47, 184, 179, 228, 212, 214, 210, 219, 220, 231, 234, 244, 222, 238, 237, 167, 196, 200, 190, 162, 217, 207, 250, 153, 159, 193, 187];
/// Grandia : `SYS.IDX` dit où se trouve chaque ennemi dans `M_DAT.BIN`.
fn grandia(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let places = folder(file, "BATLE")?;
    let start = places.iter().find(|f| f.0 == "M_DAT.BIN")?.1;
    let index = file("BATLE/SYS.IDX")?;
    let mut all: Vec<Beast> = vec![];
    for id in 0..256usize {
        let at = long(&index, 4)? + 8 * id;
        let (sector, size) = (start + two(&index, at)? as usize, two(&index, at + 2)?);
        if size == 0 { continue }
        let Some(to) = file(&format!("@{sector}+16")).and_then(|h| long(&h, 12)).filter(|t| *t < 1 << 20) else { continue };
        let Some(s) = file(&format!("@{}+4096", sector + to / 2048)) else { continue };
        let Some(s) = s.get(to % 2048..) else { continue };
        let (name, hp) = (ordinary(s.get(0x49..0x5C)?), two(s, 2)?);
        // Un boss à deux faces, ou l'œil d'une machine, compte une seule fois.
        if name.len() < 2 || hp == 0 || matches!(name.as_str(), "Skip" | "Eye") || all.iter().any(|b| b.name == name && b.hp == hp) { continue }
        all.push(blank(id, name, hp, s[1]));
    }
    number(&mut all, GRANDIA_BOSSES);
    (all.len() > 100).then_some(all)
}

/// Un texte compressé à la manière de l'époque : des lettres, ou des renvois vers les 4096 derniers octets.
fn unroll(b: &[u8], n: usize) -> Vec<u8> {
    let (mut ring, mut p, mut out, mut i, mut flags) = ([0u8; 4096], 0xFEE, vec![], 0, 0u32);
    while out.len() < n {
        flags >>= 1;
        if flags & 0x100 == 0 {
            let Some(f) = b.get(i) else { break };
            flags = *f as u32 | 0xFF00;
            i += 1;
        }
        let mut put = |c: u8, ring: &mut [u8; 4096]| { out.push(c); ring[p] = c; p = (p + 1) & 4095 };
        let Some(c) = b.get(i).copied() else { break };
        i += 1;
        if flags & 1 != 0 { put(c, &mut ring); continue }
        let Some(d) = b.get(i).copied() else { break };
        i += 1;
        let from = c as usize | (d as usize & 0xF0) << 4;
        for k in 0..(d as usize & 15) + 3 { let c = ring[(from + k) & 4095]; put(c, &mut ring) }
    }
    out
}
/// Boss de Legend of Legaia, dans l'ordre de l'histoire ; Lapis est facultatif.
const LEGAIA_BOSSES: &[u16] = &[72, 74, 76, 138, 135, 136, 137, 161, 162, 163, 181, 164, 165, 168, 167, 169, 178, 179, 180, 166];
/// Legend of Legaia : un monstre tous les 0x14000 octets, sa fiche au début.
fn legaia(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    let first = (0x3963000 - 9 * 0x14000) / 2048;
    let mut all = vec![];
    for i in 0..186 {
        let b = file(&format!("PROT.DAT@{}+2048", first + i * 40))?;
        let d = unroll(b.get(4..)?, 512);
        let name = ordinary(d.get(long(&d, 0)?..)?);
        // En tête, le signe de son élément ; à la fin, son niveau de Seru.
        let name = name.strip_prefix('^').and_then(|n| n.get(2..)).unwrap_or(&name).replace(" $", " ");
        let hp = two(&d, 12)?;
        if i == 0 && (name.as_str(), hp) != ("Evil Fly", 82) { return None }
        if name.is_empty() || all.iter().any(|b: &Beast| b.name == name && b.hp == hp) { continue }
        all.push(blank(i, name, hp, 0));
    }
    number(&mut all, LEGAIA_BOSSES);
    Some(all)
}

/// Secret of Evermore : fiches de 74 octets, la même place dans les éditions américaine et française.
fn evermore(rom: &[u8]) -> Option<Vec<Beast>> {
    let mut all = vec![];
    for i in 0..66 {
        let s = rom.get(0xECC70 + 74 * i..)?.get(..74)?;
        let name: String = rom.get(0x40000 + two(s, 0)? as usize..)?.iter().take(24).take_while(|c| **c != 0).map(|c| match c {
            // Les accents de l'édition française ont pris la place d'autres lettres.
            0xE4 => 'è', 0xE5 => 'é', 0xEE => 'ô', c => *c as char,
        }).collect();
        let hp = two(s, 15)?;
        if s[2] != 0xC4 || name.is_empty() { return None }
        if hp > 1 { all.push(blank(i, name, hp, 0)) }
    }
    number(&mut all, &[42, 30, 11, 6, 9, 12, 43, 2, 0, 3, 1, 39, 41, 63, 48, 65]);
    Some(all)
}

/// Mario & Luigi : fiches de 44 octets, qu'on retrouve à la suite des niveaux et des vies des premiers ennemis.
fn superstar(rom: &[u8]) -> Option<(Vec<Vec<Beast>>, u32)> {
    let long = |a: usize| Some(u32::from_le_bytes(rom.get(a..a + 4)?.try_into().ok()?) as usize & 0x1FF_FFFF);
    let first = (0..rom.len().saturating_sub(44 * 200)).step_by(4).find(|a| [[3, 5], [4, 5], [5, 6], [6, 8], [6, 16]].iter().enumerate()
        .all(|(k, [level, hp])| rom[a + 44 * k..].starts_with(&[*level, 0, *hp, 0])))? - 44 * 14;
    let speech = if rom.get(0xAF) == Some(&b'P') { 0x300_218A } else { 0 };
    let books = (0..if speech != 0 { 5 } else { 1 }).map(|lang| {
        let mut all = vec![];
        for i in (14..86).chain(90..186) {
            let a = first + 44 * i;
            let (level, hp) = (two(rom, a)?, two(rom, a + 2)?);
            let at = long(long(long(a - 4)? + 4 * lang)?)?;
            let name: String = rom.get(at..)?.iter().take(28).take_while(|c| **c != 0).map(|c| *c as char).collect();
            // Une fiche de niveau 99 sert à une scène ; 5000 de trop : l'histoire décide de la fin du combat.
            if level >= 99 || hp == 1 || hp % 5000 == 0 || name.contains("????") { continue }
            all.push(blank(i, name, if hp > 5000 { hp - 5000 } else { hp }, level as u8));
        }
        number(&mut all, &[90, 91, 94, 98, 111, 118, 125, 128, 129, 130, 132, 135, 150, 142, 144, 146, 148, 151, 154, 155, 156, 157, 158, 159, 160, 161, 171, 175, 178]);
        Some(all)
    }).collect::<Option<Vec<_>>>()?;
    Some((books, speech))
}

/// Shining Force II : les noms à la suite, chacun précédé de sa longueur ; les fiches à part, de 56 octets.
fn shining2(rom: &[u8]) -> Option<Vec<Beast>> {
    let start = rom.windows(9).position(|w| w == b"\x08HUGE RAT")?;
    let stats = 0x1B1A9E;
    let (mut at, mut all) = (start, vec![]);
    for i in 0..98 {
        let n = *rom.get(at)? as usize;
        let name = String::from_utf8(rom.get(at + 1..at + 1 + n)?.to_vec()).ok()?;
        at += 1 + n;
        let hp = u16::from_be_bytes([*rom.get(stats + 56 * i + 12)?, *rom.get(stats + 56 * i + 13)?]) as u32;
        // Les noms sont tout en capitales.
        let name = name.split(' ').map(|w| w.chars().take(1).chain(w.chars().skip(1).map(|c| c.to_ascii_lowercase())).collect::<String>()).collect::<Vec<_>>().join(" ");
        all.push(blank(i, name, hp, 0));
    }
    number(&mut all, &[86, 87, 89, 90, 91, 92, 93, 94, 95, 96, 97]);
    Some(all)
}

const FF7_ELEMENTS: [&str; 9] = ["Feu", "Glace", "Foudre", "Terre", "Poison", "Gravité", "Eau", "Vent", "Sacré"];
/// Boss de Final Fantasy VII, dans l'ordre de l'histoire ; les Armes facultatives à la fin.
const FF7_BOSSES: &[u16] = &[
    22, 33, 37, 48, 64, 66, 67, 68, 71, 91, 95, 111, 127, 139, 154, 163, 164, 177, 178, 179, 180, 181, 182, 193, 195, 196, 228, 229, 234, 258, 281, 10, 299, 305, 306, 309, 324, 325, 331, 336, 11, 13,
];
/// Des paquets de seize combats, chacun compressé à part ; trois sortes d'ennemis par combat.
fn ff7(file: crate::shelf_disc::File) -> Option<Vec<Beast>> {
    use std::io::Read;
    let data = file("BATTLE/SCENE.BIN")?;
    let [names, _] = crate::shelf_disc::ff7(file);
    let mut all: std::collections::BTreeMap<u32, Beast> = Default::default();
    for block in data.chunks(0x2000) {
        let at = |i: usize| Some(u32::from_le_bytes(block.get(i * 4..i * 4 + 4)?.try_into().ok()?)).filter(|v| *v < 0x800);
        for i in 0..16 {
            let Some(from) = at(i) else { break };
            let mut fight = vec![];
            if flate2::read::GzDecoder::new(block.get(from as usize * 4..)?).take(0x2000).read_to_end(&mut fight).is_err() { continue }
            for k in 0..3 {
                let (Some(id), Some(s)) = (two(&fight, k * 2), fight.get(0x298 + 184 * k..0x298 + 184 * (k + 1))) else { continue };
                let name = crate::shelf_disc::seven(&s[..32], 0);
                let hp = u32::from_le_bytes([s[0xA4], s[0xA5], s[0xA6], s[0xA7]]);
                // Les combats d'essai du début ont gardé des noms japonais, illisibles ici.
                if id == 0xFFFF || name.is_empty() || hp == 0 || id < 10 { continue }
                let pick = |rate: u8| (0..8).filter(|j| s[0x30 + j] == rate).filter_map(|j| FF7_ELEMENTS.get(s[0x28 + j] as usize).copied()).collect::<Vec<_>>();
                // Une chance à partir de 128 : l'objet se vole ; en dessous, l'ennemi le laisse.
                let loot = |stolen: bool| {
                    let mut l: Vec<String> = (0..4).filter(|j| s[0x88 + j] != 255 && (s[0x88 + j] >= 128) == stolen).filter_map(|j| names.get(two(s, 0x8C + 2 * j)? as usize).cloned()).filter(|n| !n.is_empty()).collect();
                    l.dedup();
                    l
                };
                all.entry(id).or_insert_with(|| Beast { weak: pick(2), absorbs: pick(6), steal: loot(true), drop: loot(false), ..blank(id as usize, name, hp, s[0x20]) });
            }
        }
    }
    let mut all: Vec<_> = all.into_values().collect();
    number(&mut all, FF7_BOSSES);
    Some(all)
}

fn two(rom: &[u8], at: usize) -> Option<u32> { Some(u16::from_le_bytes([*rom.get(at)?, *rom.get(at + 1)?]) as u32) }
fn bits(b: u8, of: &[&'static str; 8]) -> Vec<&'static str> { (0..8).filter(|i| b >> i & 1 != 0 && !of[*i].is_empty()).map(|i| of[i]).collect() }
pub(crate) fn blank(number: usize, name: String, hp: u32, level: u8) -> Beast {
    Beast { number: number as u16, name, hp, level, weak: vec![], absorbs: vec![], steal: vec![], drop: vec![], boss: None }
}
/// Range les boss dans l'ordre de l'histoire. Un nom cité deux fois désigne deux ennemis différents qui le portent.
pub(crate) fn rank(all: &mut [Beast], names: &[&str]) {
    for (i, n) in names.iter().enumerate() {
        if let Some(b) = all.iter_mut().find(|b| b.boss.is_none() && b.name.eq_ignore_ascii_case(n)) { b.boss = Some(i as u8) }
    }
}
fn number(all: &mut [Beast], ids: &[u16]) {
    for b in all { b.boss = ids.iter().position(|i| *i == b.number).map(|i| i as u8) }
}

/// Une même cartouche en plusieurs langues : les fiches ne changent que par leurs noms.
fn spoken(names: Vec<Vec<String>>, list: impl Fn(&[String]) -> Option<Vec<Beast>>) -> Option<Vec<Vec<Beast>>> { names.iter().map(|n| list(n)).collect() }

/// `items` : numéro du premier objet parmi les textes.
fn ff6_gba(rom: &[u8], stats: usize, drops: usize, names: usize, items: usize) -> Option<(Vec<Vec<Beast>>, u32)> {
    let (names, speech) = crate::rpg::texts("gba", rom, names)?;
    let (items, _) = crate::rpg::texts("gba", rom, items)?;
    let mut books = vec![];
    for (names, items) in names.iter().zip(&items) {
        let loot = |ids: [u8; 2]| { let mut l: Vec<String> = ids.into_iter().filter(|i| *i != 255).map(|i| items[i as usize].clone()).filter(|n| !n.is_empty()).collect(); l.dedup(); l };
        let mut all = vec![];
        for i in 0..423 {
            let s = rom.get(stats + 32 * i..)?.get(..32)?;
            // Les prises des ennemis ajoutés par cette édition ne sont pas rangées avec les autres.
            let t = rom.get(drops + 4 * i..)?.get(..4).filter(|_| i < 384).unwrap_or(&[255; 4]);
            let hp = u16::from_le_bytes([s[8], s[9]]) as u32;
            if names[i].is_empty() || hp == 0 { continue }
            all.push(Beast { absorbs: bits(s[23], &ELEMENTS), weak: bits(s[25], &ELEMENTS), steal: loot([t[1], t[0]]), drop: loot([t[3], t[2]]), ..blank(i, names[i].clone(), hp, s[16]) });
        }
        number(&mut all, &[FF6_BOSSES, &[388, 389, 407, 408, 409, 410, 411, 412, 413, 414, 418, 416, 417, 415, 406]].concat());
        books.push(all);
    }
    Some((books, speech))
}

/// Comme sur Super Nintendo, à quatre octets près.
fn ff6_gba_foes(read: Read, list: &[Beast]) -> Vec<Foe> { ff6_seats(read, 0x200338C, 0x2003C00, list) }

const FF5_ELEMENTS: [&str; 8] = ["Feu", "Glace", "Foudre", "Poison", "Sacré", "Terre", "Vent", "Eau"];
/// Boss de Final Fantasy V, dans l'ordre de l'histoire.
const FF5_BOSSES: &[u16] = &[
    256, 258, 260, 262, 263, 264, 265, 268, 269, 272, 274, 276, 277, 282, 283, 284, 285, 286, 290, 291, 292, 295, 302, 301, 303, 308, 310, 311,
    312, 315, 316, 321, 322, 325, 326, 327, 320, 328, 329, 330, 331, 333, 332, 342, 352, 343, 344, 346, 345, 349, 253, 361, 334, 385, 389, 397, 398, 391, 399, 
];
/// Les 256 premiers d'un côté, les boss de l'autre.
fn ff5_gba(rom: &[u8], low: usize, high: usize, names: usize) -> Option<(Vec<Vec<Beast>>, u32)> {
    let (names, speech) = crate::rpg::texts("gba", rom, names)?;
    let books = spoken(names, |names| {
        let mut all = vec![];
        for i in 0..400 {
            let s = rom.get(if i < 256 { low + 36 * i } else { high + 36 * (i - 256) }..)?.get(..36)?;
            let hp = u16::from_le_bytes([s[8], s[9]]) as u32;
            if hp == 0 || names[i].is_empty() { continue }
            all.push(Beast { absorbs: bits(s[21], &FF5_ELEMENTS), weak: bits(s[23], &FF5_ELEMENTS), ..blank(i, names[i].clone(), hp, s[30]) });
        }
        number(&mut all, FF5_BOSSES);
        Some(all)
    })?;
    Some((books, speech))
}

const FF4_ELEMENTS: [&str; 8] = ["Feu", "Glace", "Foudre", "Ténèbres", "Sacré", "Vent", "", ""];
/// Boss de Final Fantasy IV, dans l'ordre de l'histoire.
const FF4_BOSSES: &[u16] = &[
    0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xAA, 0xAC, 0xAD, 0xAE, 0xAF, 0xB1, 0xB3, 0xB4, 0xB6, 0xB8, 0xBB, 0xBF, 0xC0, 0xBD, 0xBC, 0xC1, 0xC5, 0xBE, 0x98, 0x95, 0x9A, 0x9E, 0x6B, 0xC8,
];
/// Ennemis de mise en scène : leur vie ne veut rien dire.
const FF4_ACTORS: &[u16] = &[0xAB, 0xB0, 0xB5, 0xB9, 0xBA, 0xC4, 0xC7, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF, 0xD0, 0xD1];
fn ff4_weak(res: u8, weak: u8) -> (Vec<&'static str>, Vec<&'static str>) {
    // Le bit 0x40 change ce que l'ennemi craint le moins en ce qui le soigne.
    (bits(weak, &FF4_ELEMENTS), if res & 0x40 != 0 { bits(res, &FF4_ELEMENTS) } else { vec![] })
}
fn ff4(rom: &[u8]) -> Option<Vec<Beast>> {
    let mut all = vec![];
    // Deux tirages de la cartouche : la table des fiches n'y est pas au même endroit.
    let table = (0x72600..0x72800).step_by(2).find(|t| (0..40).all(|i| two(rom, t + 2 * i + 2).zip(two(rom, t + 2 * i)).is_some_and(|(b, a)| (10..=20).contains(&(b as i32 - a as i32)))))?;
    for i in 0..0xD6usize {
        let s = rom.get(0x70000 + (two(rom, table + 2 * i)? as usize & 0x7FFF)..)?.get(..24)?;
        let name = FF4.read(rom.get(0x71800 + 8 * i..)?.get(..8)?);
        // Ce qui suit dépend de ce que l'ennemi a de particulier.
        let mut at = 10 + if s[9] & 0x80 != 0 { 3 } else { 0 };
        let res = if s[9] & 0x40 != 0 { at += 3; s[at - 3] } else { 0 };
        let (weak, absorbs) = ff4_weak(res, if s[9] & 0x20 != 0 { s[at] } else { 0 });
        if name.is_empty() || name == "Dummy" || FF4_ACTORS.contains(&(i as u16)) { continue }
        all.push(Beast { weak, absorbs, ..blank(i, name, u16::from_le_bytes([s[1], s[2]]) as u32, s[0] & 0x7F) });
    }
    number(&mut all, FF4_BOSSES);
    Some(all)
}
fn ff4_gba(rom: &[u8], stats: usize, weak: usize, names: usize) -> Option<(Vec<Vec<Beast>>, u32)> {
    let (names, speech) = crate::rpg::texts("gba", rom, names)?;
    let books = spoken(names, |names| {
        let mut all = vec![];
        for i in (0..0xD6).chain(224..242) {
            let hp = two(rom, stats + 28 * i)?;
            if hp == 0 || names[i].is_empty() || FF4_ACTORS.contains(&(i as u16)) { continue }
            let (weak, absorbs) = ff4_weak(*rom.get(weak + 8 * i)?, *rom.get(weak + 8 * i + 1)?);
            all.push(Beast { weak, absorbs, ..blank(i, names[i].clone(), hp, *rom.get(stats + 28 * i - 4)?) });
        }
        number(&mut all, FF4_BOSSES);
        Some(all)
    })?;
    Some((books, speech))
}
/// Les trois sortes d'ennemis du combat, puis la sorte de chaque place.
fn ff4_foes(read: Read, list: &[Beast]) -> Vec<Foe> {
    let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]) as u32;
    let all = (0..8u32).filter_map(|i| {
        let sort = read(0x7E29BD + i);
        (sort < 3).then(|| Foe { seat: i as u8, number: read(0x7E29B1 + sort as u32) as u16, hp: two(0x7E2287 + 0x80 * i), hp_max: two(0x7E2289 + 0x80 * i) })
    });
    sure(all.collect(), list)
}
/// `ids` : numéros, tous les 0x90 octets ; `at` : combattants, tous les 0x5C.
fn ff4_gba_foes(read: Read, list: &[Beast], ids: u32, at: u32) -> Vec<Foe> {
    let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]) as u32;
    let all = (0..8u32).map(|i| Foe { seat: i as u8, number: two(ids + 0x90 * i) as u16, hp: two(at + 0x5C * i + 4), hp_max: two(at + 0x5C * i + 0x28) });
    sure(all.filter(|f| f.hp_max > 0).collect(), list)
}
/// Des ennemis dont la vie maximum est bien celle de leur fiche. Un seul faux, et ce n'est pas un combat.
fn sure(all: Vec<Foe>, list: &[Beast]) -> Vec<Foe> {
    let good = all.iter().all(|f| f.hp <= f.hp_max && list.iter().any(|b| b.number == f.number && b.hp == f.hp_max));
    if good { all } else { vec![] }
}

fn mystic(rom: &[u8]) -> Option<Vec<Beast>> {
    // La version française range ses noms ailleurs, avec un autre alphabet.
    let (at, step, letters) = if rom.get(0x7FC0) == Some(&b'M') { (0x64296, 14, MYSTIQUE) } else { (0x64BA0, 16, MYSTIC) };
    let mut all: Vec<_> = (0..81).map(|i| Some(blank(i, letters.read(rom.get(at + step * i..)?.get(..step)?), two(rom, 0x14275 + 14 * i)?, 0))).collect::<Option<_>>()?;
    if !["Brownie", "Plantfol"].contains(&all[0].name.as_str()) && all[67].name != "Minotaur" { return None }
    // Les deux premiers gardiens ne sont pas dans l'ordre.
    number(&mut all, &[66, 67, 74, 68, 69, 75, 70, 71, 76, 72, 73, 78, 64, 65, 77, 79, 80]);
    Some(all)
}

fn earthbound(rom: &[u8]) -> Option<Vec<Beast>> {
    let mut all: Vec<Beast> = vec![];
    for i in 1..231 {
        let s = rom.get(0x159589 + 94 * i..)?.get(..94)?;
        let name = EARTH.read(s[1..26].split(|b| *b == 0).next()?);
        let hp = u16::from_le_bytes([s[33], s[34]]) as u32;
        // Les formes de Giygas et les compagnons n'ont pas de vraie vie.
        if name.is_empty() || hp == 0 || hp == 9999 || hp == 999 { continue }
        all.push(blank(i, name, hp, s[54]));
    }
    rank(&mut all, &["Frank", "Frankystein Mark II", "Titanic Ant", "Captain Strong", "Everdred", "Mr. Carpainter", "Mondo Mole", "Boogey Tent", "Mini Barf", "Master Belch", "Trillionage Sprout",
        "Guardian Digger", "Dept. Store Spook", "Evil Mani-Mani", "Clumsy Robot", "Shrooom!", "Plague Rat of Doom", "Thunder and Storm", "Kraken", "Guardian General", "Master Barf", "Starman Deluxe",
        "Electro Specter", "Carbon Dog", "Diamond Dog", "Heavily Armed Pokey", "Giygas"]);
    Some(all)
}

const MARIO_ELEMENTS: [&str; 8] = ["", "", "", "", "Glace", "Foudre", "Feu", "Saut"];
fn mario(rom: &[u8]) -> Option<Vec<Beast>> {
    let mut all = vec![];
    for i in 0..256 {
        let s = rom.get(0x390000 + two(rom, 0x390026 + 2 * i)? as usize..)?.get(..16)?;
        let name = MARIO.read(rom.get(0x3992D1 + 13 * i..)?.get(..13)?);
        let hp = u16::from_le_bytes([s[0], s[1]]) as u32;
        // Dix points de vie : une fiche jamais remplie, sauf pour les tout premiers ennemis.
        if name.is_empty() || hp == 0 || hp == 10 && i > 2 { continue }
        all.push(Beast { weak: bits(s[13], &MARIO_ELEMENTS), ..blank(i, name, hp, 0) });
    }
    number(&mut all, &[27, 240, 224, 199, 230, 241, 208, 212, 246, 192, 193, 194, 216, 249, 226, 200, 195, 196, 218, 33, 204, 137, 205, 251, 220, 219, 210, 52, 233, 197, 221, 222, 50, 76, 114, 74, 51, 234, 237, 255]);
    Some(all)
}

/// Boss de Breath of Fire II, à peu près dans l'ordre de l'histoire.
pub(crate) const BREATH2_BOSSES: &[&str] = &["Joker", "Katt", "Baba", "Augus", "Terapin", "Witch", "Nimufu", "Wildcat", "Trout", "Kuwadora", "Palo", "M.C.Tusk", "Algernon", "Aruhamel", "Necroman", "Paladin", "Guardian", "Munmar", "Barubary", "Habaruku", "Deathevn"];
fn breath2(rom: &[u8]) -> Option<Vec<Beast>> {
    let mut all = vec![];
    for i in 0..200 {
        let s = rom.get(0x59000 + 32 * i..)?.get(..32)?;
        let name = ASCII.read(s[..8].split(|b| *b == 0).next()?);
        let hp = u16::from_le_bytes([s[8], s[9]]) as u32;
        if name.is_empty() || hp == 0 { continue }
        all.push(blank(i, name, hp, 0));
    }
    rank(&mut all, BREATH2_BOSSES);
    Some(all)
}

fn lufia2(rom: &[u8]) -> Option<Vec<Beast>> {
    let table = 0xB05C0;
    let mut all = vec![];
    for i in 0..two(rom, table)? as usize / 2 {
        let s = rom.get(table + two(rom, table + 2 * i)? as usize..)?.get(..24)?;
        let hp = u16::from_le_bytes([s[17], s[18]]) as u32;
        if hp == 0xFFFF { continue }
        all.push(blank(i, ASCII.read(&s[..13]), hp, s[13]));
    }
    rank(&mut all, &["Camu", "Tarantula", "Gades", "Idura", "Tank", "Fire Dragon", "Venge Ghost", "Amon", "Erim", "Daos", "Egg Dragon", "Master"]);
    Some(all)
}

const FF1_ELEMENTS: [&str; 8] = ["", "", "", "", "Feu", "Glace", "Foudre", "Terre"];
/// La cartouche garde ses seize octets d'en-tête, ou non.
fn nes(rom: &[u8]) -> &[u8] { if rom.starts_with(b"NES\x1A") { &rom[16..] } else { rom } }
fn ff1(rom: &[u8]) -> Option<Vec<Beast>> {
    let rom = nes(rom);
    let mut all = vec![];
    for i in 0..128 {
        let s = rom.get(0x30520 + 20 * i..)?.get(..20)?;
        let from = two(rom, 0x2D4E0 + 2 * i)? as usize + 0x24000;
        let name = FF1.read(rom.get(from..)?.split(|b| *b == 0).next()?);
        all.push(Beast { weak: bits(s[18], &FF1_ELEMENTS), ..blank(i, name, u16::from_le_bytes([s[4], s[5]]) as u32, 0) });
    }
    if all[0].name != "IMP" || all[0].hp != 8 { return None }
    rank(&mut all, &["GARLAND", "PIRATE", "ASTOS", "VAMPIRE", "LICH", "KARY", "KRAKEN", "TIAMAT", "WarMECH", "LICH", "KARY", "KRAKEN", "TIAMAT", "CHAOS"]);
    Some(all)
}

/// Le premier Dragon Warrior : les noms sont en deux moitiés, rangées l'une après l'autre.
fn dragon(rom: &[u8]) -> Option<Vec<Beast>> {
    let rom = nes(rom);
    let words: Vec<String> = rom.get(0x7C60..0x7E60)?.split(|b| *b == 0xFF).map(|w| DRAGON.read(w)).collect();
    let first = words.iter().position(|w| w == "Slime")?;
    let mut all = vec![];
    for i in 0..40 {
        let hp = *rom.get(0x5E4B + 16 * i + 2)? as u32;
        let name = format!("{} {}", words.get(first + i)?, words.get(first + 40 + i)?);
        all.push(blank(i, name.trim().into(), hp, 0));
    }
    if all[0].hp != 3 { return None }
    rank(&mut all, &["Green Dragon", "Golem", "Axe Knight", "Dragonlord", "Dragonlord"]);
    Some(all)
}

/// Noms coupés en deux listes : le début du nom, puis sa fin.
pub(crate) fn halves(rom: &[u8], at: usize, n: usize, skip: usize, letters: &Letters) -> Option<Vec<String>> {
    let words: Vec<String> = rom.get(at..at + 0x800)?.split(|b| *b == 0xFF).map(|w| letters.read(w)).collect();
    (0..n).map(|i| Some(format!("{} {}", words.get(i)?, words.get(n + skip + i)?).trim().to_string())).collect()
}
fn dragon2(rom: &[u8]) -> Option<Vec<Beast>> {
    let rom = nes(rom);
    let names = halves(rom, 0x1B718, 82, 1, &DRAGON)?;
    if names[0] != "Slime" { return None }
    let mut all = names.into_iter().enumerate().map(|(i, n)| Some(blank(i, n, *rom.get(0x137F5 + 15 * i)? as u32, 0))).collect::<Option<Vec<_>>>()?;
    rank(&mut all, &["Gremlin", "Evil Clown", "Atlas", "Bazuzu", "Zarlox", "Hargon", "Malroth"]);
    Some(all)
}
fn dragon3(rom: &[u8]) -> Option<Vec<Beast>> {
    let rom = nes(rom);
    let names = halves(rom, 0xB3BC, 139, 0, &DRAGON3)?;
    if names[0] != "Slime" { return None }
    let mut all = vec![];
    for (i, name) in names.into_iter().enumerate() {
        let s = rom.get(0x32D3 + 23 * i..)?.get(..23)?;
        // Les deux bits forts de la vie sont rangés plus loin.
        all.push(blank(i, name, s[7] as u32 | (s[21] as u32 & 3) << 8, 0));
    }
    rank(&mut all, &["Kandar", "Kandar", "Orochi", "Boss Troll", "Baramos", "King Hydra", "Baramos Bomus", "Baramos Gonus", "Zoma", "Zoma"]);
    Some(all)
}

const GOLDEN_ELEMENTS: [&str; 4] = ["Terre", "Eau", "Feu", "Vent"];
/// `soft` : ce que valent les quatre éléments, par profil. `names` et `items` : numéros des textes de la première fiche et du premier objet.
fn golden(rom: &[u8], at: usize, soft: usize, names: usize, items: usize, n: usize) -> Option<Vec<Beast>> {
    // Les fiches du second épisode sont plus courtes, et rangées autrement.
    let (step, kind, loot) = if n == 150 { (0x54, 52, 78) } else { (0x4C, 42, 68) };
    let items = crate::rpg::branches(rom, items, 480)?;
    let names = crate::rpg::branches(rom, names, n)?;
    let mut all = vec![];
    for (i, name) in names.into_iter().enumerate() {
        let s = rom.get(at + step * i..)?.get(..step)?;
        let hp = u16::from_le_bytes([s[16], s[17]]) as u32;
        // Sans niveau : une fiche jamais remplie.
        if name.is_empty() || s[15] == 0 || hp == 0 { continue }
        // « Serpent 6 » : un nom de travail resté dans la cartouche.
        if name.ends_with(|c: char| c.is_ascii_digit()) { continue }
        let guard: Vec<u16> = (0..4).filter_map(|k| two(rom, soft + 24 * s[kind] as usize + 6 + 4 * k)).map(|v| v as u16).collect();
        let (low, high) = (guard.iter().min().copied().unwrap_or(0), guard.iter().max().copied().unwrap_or(0));
        let weak = if low == high || s[kind] > 47 { vec![] } else { (0..guard.len()).filter(|k| guard[*k] == low).map(|k| GOLDEN_ELEMENTS[k]).collect() };
        // Un objet, et une chance sur deux, quatre, huit… de l'avoir ; zéro : jamais.
        let drop = items.get(u16::from_le_bytes([s[loot], s[loot + 1]]) as usize).filter(|n| s[loot] | s[loot + 1] != 0 && s[loot + 2] != 0 && !n.is_empty()).cloned().into_iter().collect();
        all.push(Beast { weak, drop, ..blank(i, name, hp, s[15]) });
    }
    if all.len() < 80 { return None }
    number(&mut all, if step == 0x54 { &[139, 115, 70, 123, 81, 113, 124, 126, 128, 133, 137, 138, 116, 118, 140, 141] } else { &[65, 68, 71, 79, 82, 89, 92, 95, 104, 101, 185, 200, 155, 212, 209, 360] });
    Some(all)
}

fn phantasy(rom: &[u8]) -> Option<Vec<Beast>> {
    if !rom.get(0xC69F..)?.starts_with(b"SWORM") { return None }
    let mut all = vec![];
    for i in 1..75 {
        let s = rom.get(0xC67F + 32 * i..)?.get(..32)?;
        all.push(blank(i, ASCII.read(s[..8].split(|b| *b == b'e').next()?), s[21] as u32, 0));
    }
    rank(&mut all, &["MEDUSA", "SHADOW", "LASSIC", "DARKFALZ"]);
    Some(all)
}

fn ff6(rom: &[u8]) -> Option<Vec<Beast>> {
    let item = |i: u8| rom.get(0x12B300 + 13 * i as usize..).and_then(|r| r.get(1..13)).map(|b| FF6.read(b)).filter(|n| i != 255 && !n.is_empty());
    let names = |ids: [u8; 2]| { let mut l: Vec<String> = ids.into_iter().filter_map(item).collect(); l.dedup(); l };
    let bits = |b: u8| bits(b, &ELEMENTS);
    let all = (0..384).filter_map(|i| {
        let (s, n, t) = (rom.get(0xF0000 + 32 * i..)?.get(..32)?, rom.get(0xFC050 + 10 * i..)?.get(..10)?, rom.get(0xF3000 + 4 * i..)?.get(..4)?);
        // Le combat contre Whelk finit avec sa tête : sa coquille a 50 000 points de vie pour rien.
        let name = if i == 308 { format!("{} ({})", FF6.read(rom.get(0xFC050 + 2560..)?.get(..10)?), FF6.read(n)) } else { FF6.read(n) };
        (!name.is_empty()).then(|| Beast {
            number: i as u16, name, hp: u16::from_le_bytes([s[8], s[9]]) as u32, level: s[16], absorbs: bits(s[23]), weak: bits(s[25]),
            steal: names([t[1], t[0]]), drop: names([t[3], t[2]]), boss: FF6_BOSSES.iter().position(|b| *b == i as u16).map(|b| b as u8),
        })
    });
    Some(all.collect())
}

fn chrono(rom: &[u8]) -> Option<Vec<Beast>> {
    let item = |i: u8| rom.get(0xC0B5E + 11 * i as usize..).and_then(|r| r.get(..11)).map(|b| CHRONO.read(b)).filter(|n| i != 0 && !n.is_empty());
    let all = (0..=0xFB).filter_map(|i| {
        let (s, t) = (rom.get(0xC4700 + 23 * i..)?.get(..23)?, rom.get(0xC5E00 + 7 * i..)?.get(..7)?);
        // Les jambes de Zombor n'ont pas de nom à elles.
        let name = CHRONO.read(rom.get(0xC6500 + 11 * if i == 0xB4 { 0xB3 } else { i }..)?.get(..11)?);
        // Un élément à 4 blesse normalement ; moins, il blesse plus ; le bit fort, il soigne.
        let pick = |f: fn(u8) -> bool| (0..4).filter(|k| f(s[16 + k])).map(|k| CHRONO_ELEMENTS[k]).collect::<Vec<_>>();
        (!name.is_empty()).then(|| Beast {
            number: i as u16, name, hp: u16::from_le_bytes([s[0], s[1]]) as u32, level: s[2], weak: pick(|v| (1..4).contains(&v)), absorbs: pick(|v| v & 0x80 != 0),
            steal: item(t[5]).into_iter().collect(), drop: item(t[4]).into_iter().collect(), boss: CHRONO_BOSSES.iter().position(|b| *b as usize == i).map(|b| b as u8),
        })
    });
    Some(all.collect())
}

/// Huit fiches. Ailleurs qu'en combat, cette mémoire sert à autre chose : toutes doivent se tenir.
fn chrono_foes(read: Read, list: &[Beast]) -> Vec<Foe> {
    let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]) as u32;
    let mut all = vec![];
    for i in 0..8u32 {
        let at = 0x7E5FAD + 0x80 * i;
        let f = Foe { seat: i as u8, number: read(at) as u16, hp: two(at + 3), hp_max: two(at + 5) };
        if f.number == 0xFF && f.hp_max <= 1 { continue }
        if f.hp > f.hp_max || f.hp_max == 0 { return vec![] }
        match list.iter().find(|b| b.number == f.number) {
            Some(b) if b.hp == f.hp_max => all.push(f),
            Some(_) => return vec![],
            None => {}
        }
    }
    all
}

/// Hors d'un combat, le jeu remplit ces cases de 255.
fn ff6_foes(read: Read, list: &[Beast]) -> Vec<Foe> { ff6_seats(read, 0x7E3388, 0x7E3BFC, list) }
fn ff6_seats(read: Read, ids: u32, at: u32, _: &[Beast]) -> Vec<Foe> {
    let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]);
    (0..6u32).map(|i| Foe { seat: i as u8, number: two(ids + i * 2), hp: two(at + i * 2) as u32, hp_max: two(at + 0x28 + i * 2) as u32 })
        .filter(|f| f.number < 423 && f.hp_max > 0 && f.hp <= f.hp_max && f.hp_max != 0xFFFF).collect()
}

const FF4: Letters = Letters { runs: &[(0x42, 'A', 26), (0x5C, 'a', 26), (0x80, '0', 10)], odd: &[(0xC0, "'"), (0xC1, "."), (0xC2, "-"), (0xFF, " ")] };
const MYSTIC: Letters = Letters { runs: &[(0x9A, 'A', 26), (0xB4, 'a', 26), (0x90, '0', 10)], odd: &[(0x03, " "), (0xFF, " ")] };
const MYSTIQUE: Letters = Letters { runs: &[(0x80, 'A', 26), (0xA0, 'a', 26)], odd: &[(0x06, " "), (0x9E, "'"), (0x9F, "-"), (0xC2, "â"), (0xC3, "ô"), (0xC5, "è"), (0xC6, "é"), (0xC7, "ê"), (0xCA, "ï")] };
const EARTH: Letters = Letters { runs: &[(0x60, '0', 10), (0x71, 'A', 26), (0x91, 'a', 26)], odd: &[(0x50, " "), (0x51, "!"), (0x56, "&"), (0x57, "'"), (0x5D, "-"), (0x5E, "."), (0xAC, "Ness")] };
const MARIO: Letters = Letters { runs: &[(b'A', 'A', 26), (b'a', 'a', 26), (b'0', '0', 10)], odd: &[(b' ', " "), (b'.', "."), (0x7D, "-"), (0x7E, "'"), (b'-', "-")] };
const FF1: Letters = Letters { runs: &[(0x80, '0', 10), (0x8A, 'A', 26), (0xA4, 'a', 26)], odd: &[(0xBE, "'"), (0xC0, "."), (0xC2, "-"), (0xFF, " ")] };
const DRAGON3: Letters = Letters { runs: &[(1, '0', 10), (0x0B, 'a', 26), (0x25, 'A', 26)], odd: &[(0x50, " ")] };
const DRAGON: Letters = Letters { runs: &[(0, '0', 10), (0x0A, 'a', 26), (0x24, 'A', 26)], odd: &[] };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_foes_of_a_fight_and_nothing_elsewhere() {
        let mut ram = vec![0xFFu8; 0x20000];
        assert!(ff6_foes(&|a| ram[(a - 0x7E0000) as usize], &[]).is_empty());
        for (at, v) in [(0x3388, 0x19u16), (0x3BFC, 12), (0x3C24, 27)] { ram[at..at + 2].copy_from_slice(&v.to_le_bytes()) }
        assert_eq!(ff6_foes(&|a| ram[(a - 0x7E0000) as usize], &[]), [Foe { seat: 0, number: 0x19, hp: 12, hp_max: 27 }]);
        // Une mémoire vide, au démarrage : personne.
        assert!(ff6_foes(&|_| 0, &[]).is_empty());
    }

    #[test]
    fn trusts_the_foes_of_chrono_trigger_only_when_they_all_hold() {
        let b = Beast { number: 0x9F, name: "Flea".into(), hp: 4120, level: 21, weak: vec![], absorbs: vec![], steal: vec![], drop: vec![], boss: None };
        let mut ram = vec![0u8; 0x20000];
        for i in 0..8 { ram[0x5FAD + 0x80 * i..][..7].copy_from_slice(&[0xFF, 0, 0, 1, 0, 1, 0]) }
        ram[0x5FAD + 0x200..][..7].copy_from_slice(&[0x9F, 0, 0, 0x09, 0x0F, 0x18, 0x10]);
        let all = |ram: &[u8]| chrono_foes(&|a| ram[(a - 0x7E0000) as usize], std::slice::from_ref(&b));
        assert_eq!(all(&ram), [Foe { seat: 4, number: 0x9F, hp: 3849, hp_max: 4120 }]);
        ram[0x5FAD + 3] = 9;
        assert!(all(&ram).len() == 1);
        ram[0x5FAD] = 0x9F;
        assert!(all(&ram).is_empty());
    }

    #[test]
    fn reads_a_beast_in_the_cartridge() {
        let mut rom = vec![0xFFu8; 0x130000];
        rom[0xF0000..0xF4000].fill(0);
        rom[0xFFC0..0xFFCF].copy_from_slice(b"FINAL FANTASY 3");
        rom[0xF0008] = 40; rom[0xF0010] = 5; rom[0xF0019] = 0x21;
        rom[0xFC050..0xFC052].copy_from_slice(&[0x86, 0xAE]);
        rom[0xF3000..0xF3004].copy_from_slice(&[1, 2, 255, 2]);
        rom[0x12B300 + 14] = 0x80; rom[0x12B300 + 27] = 0x81;
        let b = Beasts::new("snes", &rom, &|_| None).unwrap();
        assert_eq!(b.first()[0], Beast { number: 0, name: "Gu".into(), hp: 40, level: 5, weak: vec!["Feu", "Sacré"], absorbs: vec![], steal: vec!["B".into(), "A".into()], drop: vec!["B".into()], boss: None });
        // Des fiches qui ne sont pas à leur place : on ne montre rien plutôt que des chiffres faux.
        rom[0xF0008] = 41;
        assert!(Beasts::new("snes", &rom, &|_| None).is_none());
    }

    #[test]
    fn beasts_grow_with_the_party() {
        // Ifrit au niveau 6, comme dans le jeu.
        assert_eq!(ff8_life([60, 60, 0, 0], 6), 1068);
        let mut b = Beasts { books: vec![Arc::new(vec![blank(61, "Ifrit".into(), 1500, 10)])], speech: 0, foes: None, grows: vec![[60, 60, 0, 0]] };
        b.follow(0);
        assert_eq!(b.first()[0].hp, 1500);
        b.follow(6);
        assert_eq!((b.first()[0].hp, b.first()[0].level), (1068, 6));
    }

    /// Avec de vraies cartouches : `BEASTS` donne un dossier de fichiers nommés « système.nom ».
    #[test]
    #[ignore]
    fn shows_the_beasts_of_real_cartridges() {
        for f in std::fs::read_dir(std::env::var("BEASTS").unwrap()).unwrap().flatten() {
            // « psx.jeu » est un petit texte : l'adresse du disque sur l'ordinateur.
            let (rom, name) = (std::fs::read(f.path()).unwrap_or_default(), f.file_name().into_string().unwrap());
            let disk = name.starts_with("psx").then(|| {
                let path = String::from_utf8(rom.clone()).unwrap();
                std::cell::RefCell::new(disc::Disc::open(vec![("jeu.chd".into(), Box::new(std::fs::File::open(path.trim()).unwrap()))]).unwrap())
            });
            let Some(b) = Beasts::new(name.split('.').next().unwrap(), &rom, &|n| disk.as_ref()?.borrow_mut().file(n)) else { println!("== {name} : RIEN"); continue };
            if std::env::var("SEUL").is_ok_and(|s| !name.contains(&s)) { continue }
            println!("== {name} : {} langues, {} ennemis, {} faibles, {} objets, {} vols", b.books.len(), b.first().len(), b.first().iter().filter(|b| !b.weak.is_empty()).count(), b.first().iter().filter(|b| !b.drop.is_empty()).count(), b.first().iter().filter(|b| !b.steal.is_empty()).count());
            for l in &b.books {
                println!("  {:?}", l.iter().step_by(l.len() / 7).map(|b| format!("{} {}", b.name, b.hp)).collect::<Vec<_>>());
            }
            let mut boss: Vec<_> = b.first().iter().filter(|b| b.boss.is_some()).collect();
            boss.sort_by_key(|b| b.boss);
            if std::env::var("TOUT").is_ok() { println!("{}", b.first().iter().map(|b| format!("{}:{} {}", b.number, b.name, b.hp)).collect::<Vec<_>>().join(", ")) }
            println!("  BOSS {}", boss.iter().map(|b| format!("{} {} N{} {:?}{:?}{:?}{:?}", b.name, b.hp, b.level, b.weak, b.absorbs, b.steal, b.drop)).collect::<Vec<_>>().join(" | "));
        }
    }
}
