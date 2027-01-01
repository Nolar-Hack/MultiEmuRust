//! Ce qu'il reste à prendre dans les coffres des jeux de rôle : la cartouche dit où ils sont et ce
//! qu'ils cachent, la mémoire dit lesquels sont ouverts.

use crate::facts::{MAJORA, OCARINA};
use crate::rpg::{Read, Rpg};
use crate::{Thing, Zone};

const PLACES: &str = include_str!("../assets/coffres.txt");
/// Ce qui est dans une salle qu'on n'a pas su rattacher à un lieu.
const ELSEWHERE: &str = "Autres lieux";

#[derive(PartialEq)]
enum What { Item(usize), Gold(u32), Foe, Spell, Named(&'static str),
    /// Un point de magie de Final Fantasy VIII : le sort, et s'il se recharge.
    Point(&'static str, bool),
    /// Un nom du jeu, laissé tel quel.
    Proper(&'static str) }
/// Les sorts de Final Fantasy VIII, dans l'ordre du jeu.
const MAGIC: &str = "Fire Fira Firaga Blizzard Blizzara Blizzaga Thunder Thundara Thundaga Water Aero Bio Demi Holy Flare Meteor Quake Tornado Ultima Apocalypse Cure Cura Curaga Life Full-life Regen Esuna Dispel Protect Shell Reflect Aura Double Triple Haste Slow Stop Blind Confuse Sleep Silence Break Death Drain Pain Berserk Float Zombie Meltdown Scan";
/// Final Fantasy VIII : le lieu affiché, et deux bits par point de magie (2 : vide, se recharge ; 3 : vide pour de bon).
const FF8_ROOM: u32 = 0x7737C;
const FF8_POINTS: u32 = 0x7814C;
const FF4_ROOM: u32 = 0x7E1702;
const ZELDA_SAVE: u32 = 0x7EF000;
const FF1_ROOM: u32 = 0x48;
/// Final Fantasy VII : le décor où l'on est, dans la partie en cours ; juste avant, 1 quand c'est bien un décor.
const FF7_ROOM: u32 = 0x9D27A;
/// Final Fantasy IX : le décor où l'on est, et les cases que cochent les programmes des décors.
const FF9_ROOM: u32 = 0x8B25C;
const FF9_FLAGS: u32 = 0x7AEF0;
/// EarthBound : la position du héros sur l'immense carte unique ; la musique de chaque secteur dit le lieu.
const BOUND_ROOM: u32 = 0x7E9877;
const BOUND_MUSIC: usize = 0x1CD637;
/// The Minish Cap : la zone et la salle où l'on est, et les cases de la partie.
const MINISH_ROOM: u32 = 0x3000BF4;
const MINISH_SAVE: u32 = 0x2002C9C;
/// Ajouté au drapeau de ce qui est caché dans un pot, un tonneau ou un tiroir.
const HIDDEN: u32 = 1 << 31;
/// Ajouté au drapeau d'un coffre gardé par un monstre.
const TRAP: u32 = 1 << 30;
/// Ajouté au drapeau d'un objet qui n'existe qu'en mode difficile.
const HARD: u32 = 1 << 29;
/// Les Castlevania de la Game Boy Advance : l'adresse de la fiche de la salle où l'on est.
const SORROW_ROOM: u32 = 0x20003CC;
const DISSONANCE_ROOM: u32 = 0x2000068;
/// Symphony of the Night : où la salle est posée sur le plan, à gauche puis en haut, sur quatre octets chacun ; et l'étage, dont une case dit le château inversé.
const SYMPHONY_ROOM: u32 = 0x730B0;
const SYMPHONY_STAGE: u32 = 0x974A0;
/// Paper Mario : le pays et la carte, puis les cases de la partie ; l'édition européenne, puis l'américaine.
const PAPER: [(u32, u32); 2] = [(0x713BA, 0xD83E0), (0x740AA, 0xDBC70)];
/// Circle of the Moon : la zone, puis la salle.
const MOON_ROOM: u32 = 0x2026040;
struct Chest { place: usize, room: u16, what: What, flag: u32 }

pub(crate) struct Hoard {
    chests: Vec<Chest>,
    places: Vec<String>,
    /// Lieu de chaque salle.
    rooms: Vec<(u16, usize)>,
    /// Où le jeu note la salle, et un bit par coffre ouvert.
    room: u32,
    opened: u32,
    /// EarthBound : la musique des 32 x 80 secteurs.
    music: Vec<u8>,
    /// Les Metroid de la Game Boy Advance : où le jeu note la zone et la salle, puis la liste de ce qui est pris.
    log: Option<(u32, u32)>,
    /// Les numéros d'un même coffre, quand il en a plusieurs.
    twins: Vec<Vec<u32>>,
    /// La salle de chaque coffre est sûre : on peut dire « dans cette salle ».
    exact: bool,
    /// Ocarina of Time : la salle derrière chaque porte.
    doors: Vec<(u16, u16)>,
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

/// Les objets de The Minish Cap qui peuvent être dans un coffre.
const MINISH: &[(u8, &str)] = &[
    (9, "Arc"), (11, "Boomerang"), (12, "Boomerang Magique"), (15, "Lanterne"), (17, "Pot Magique"), (18, "Bâton Sauteur"),
    (19, "Griffes de Taupe"), (20, "Cape de Roc"), (31, "Flacon"), (63, "Coquillages Surprise"), (69, "Bracelets de Force"), (70, "Palmes"),
    (80, "Carte du Donjon"), (81, "Boussole"), (82, "Grande Clé"), (83, "Petite Clé"), (84, "1 Rubis"), (85, "5 Rubis"),
    (86, "20 Rubis"), (87, "50 Rubis"), (88, "100 Rubis"), (89, "200 Rubis"), (92, "Fragment du Bonheur"), (98, "Réceptacle de Cœur"),
    (99, "Quart de Cœur"), (100, "Grande Bourse"), (101, "Grand Sac de Bombes"), (102, "Grand Carquois"),
];

/// The Minish Cap : chaque zone a ses salles, chaque salle la liste de ses coffres ; les cases d'une zone commencent à sa banque.
fn minish(rom: &[u8]) -> Option<Found> {
    const AREAS: usize = 0xD4828;
    const ABOUT: usize = 0x127468;
    const BANKS: usize = 0x11DB9C;
    let point = |at: usize| (two(rom, at + 2)? >> 9 == 4).then(|| Some(two(rom, at)? | (two(rom, at + 2)? & 0x1FF) << 16))?;
    let starts: Vec<usize> = (0..0x90).filter_map(|a| point(AREAS + a * 4)).chain([AREAS]).collect();
    let mut out = vec![];
    for area in 0..0x90 {
        let Some(rooms) = point(AREAS + area * 4) else { continue };
        let bank = two(rom, BANKS + *rom.get(ABOUT + area * 4 + 2)? as usize * 2)?;
        // La liste d'une zone s'arrête où la suivante commence.
        let end = *starts.iter().filter(|s| **s > rooms).min()?;
        for room in 0..((end - rooms) / 4).min(64) {
            let Some(list) = point(rooms + room * 4).and_then(|r| point(r + 12)) else { continue };
            for t in (0..64).map_while(|k| rom.get(list + k * 8..list + k * 8 + 8).filter(|t| t[0] != 0)) {
                if !(2..=3).contains(&t[0]) { continue }
                let name = MINISH.iter().find(|m| m.0 == t[2])?.1;
                out.push(((area << 6 | room) as u16, What::Named(name), (bank + t[1] as usize) as u32));
            }
        }
    }
    Some(out)
}

/// Les paquets cadeaux d'EarthBound : des personnages comme les autres, posés sur la carte.
fn earthbound(rom: &[u8]) -> Option<Found> {
    const WHO: usize = 0x0F8985;
    let music = rom.get(BOUND_MUSIC..BOUND_MUSIC + 2560)?;
    let mut out = vec![];
    for area in 0..1280 {
        let list = match two(rom, 0x0F61E7 + area * 2)? { 0 => continue, a => 0x0F0000 + a };
        for e in (0..two(rom, list)?).map(|k| list + 2 + k * 4) {
            let (who, y, x) = (two(rom, e)?, *rom.get(e + 2)? as usize, *rom.get(e + 3)? as usize);
            let at = WHO + who * 17;
            if who >= 1584 || *rom.get(at)? != 2 { continue }
            let (x, y) = (area % 32 * 256 + x, area / 32 * 256 + y);
            // Une petite salle de Winters joue la musique de l'homme-donjon : son lieu reste à éclaircir.
            let room = if (3840..4096).contains(&x) && (6528..6656).contains(&y) { 999 } else { music[y / 128 * 32 + x / 256] as u16 };
            let what = match two(rom, at + 13)? { 256 => continue, v @ 257.. => What::Gold(v as u32 - 256), v => What::Item(v) };
            out.push((room, what, (two(rom, at + 6)? as u32).checked_sub(1)?));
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

/// Final Fantasy V sur Super Nintendo : les mêmes salles et les mêmes coffres, sur quatre octets, sans la tour ajoutée ensuite.
fn ff5_snes(rom: &[u8]) -> Option<Found> {
    let (index, chests) = (rom.get(0x113000..0x113201)?, rom.get(0x113210..0x113610)?);
    Some((0..0x200).flat_map(|room| (index[room]..index[room + 1]).map(move |i| {
        let c = &chests[i as usize * 4..];
        (room as u16, match c[2] { k @ 0..=7 => What::Gold(c[3] as u32 * 10u32.pow(k as u32)), k if k & 0x20 != 0 && k & 0x80 == 0 => What::Spell, _ => What::Item(c[3] as usize) }, i as u32)
    })).collect())
}

/// Final Fantasy, le premier : pas de liste de coffres. Chaque décor a ses carreaux, et un carreau « coffre » porte
/// son numéro : il faut déplier les cartes pour savoir où il est posé.
fn ff1(rom: &[u8]) -> Option<Found> {
    let mut out = vec![];
    for map in 0..61 {
        let tiles = rom.get(0x800 + 256 * *rom.get(0x2CC0 + map)? as usize..)?.get(..256)?;
        let (mut at, mut drawn) = (0x10000 + two(rom, 0x10000 + map * 2)?, 0);
        while drawn < 4096 && *rom.get(at)? != 0xFF {
            let (tile, mut run) = (rom[at], 1);
            at += 1;
            if tile & 0x80 != 0 {
                run = match *rom.get(at)? { 0 => 256, n => n as usize };
                at += 1;
            }
            drawn += run;
            let t = &tiles[(tile & 0x7F) as usize * 2..];
            // Un octet par coffre, avec d'autres renseignements : le troisième bit dit qu'il est ouvert.
            if t[0] & 0x1F == 9 { out.push((map as u16, What::Item(*rom.get(0x3100 + t[1] as usize)? as usize), t[1] as u32 * 8 + 2)) }
        }
    }
    Some(out)
}

/// Final Fantasy I sur Game Boy Advance : chaque carte a sa liste de choses posées, où « 3 » est un coffre ; le contenu est à part.
/// Les tours ajoutées tirent leurs étages au sort : elles ne sont pas comptées.
fn dawn(rom: &[u8], maps: usize, chests: usize) -> Option<Found> {
    let place = |m: usize| two(rom, maps + m * 4).map(|a| a | (rom[maps + m * 4 + 2] as usize) << 16);
    let mut out = vec![];
    for map in 1..98 {
        for at in (place(map)? + 10..place(map + 1)?.saturating_sub(7)).step_by(8) {
            if two(rom, at)? != 3 { continue }
            let chest = two(rom, at + 2)?;
            let (what, kind) = (two(rom, chests + chest * 4)?, two(rom, chests + chest * 4 + 2)?);
            let id = what >> 8;
            out.push((map as u16, if kind & 0x8000 == 0 { What::Gold(what as u32) } else {
                match what & 0xFF { 0 => What::Named("objet important"), 1 => What::Item(id), 2 => What::Item(44 + id), _ => What::Item(109 + id) }
            }, chest as u32));
        }
    }
    // Celui du bourg de Cornélia répète un coffre du temple.
    out.retain(|c| c.0 != 58);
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

/// Final Fantasy IV sur Game Boy Advance : la fiche de chaque carte donne le numéro de sa liste de coffres,
/// et chaque coffre son drapeau, son objet, puis son argent ou le combat qui attend.
fn ff4_gba(rom: &[u8], maps: usize, lists: usize) -> Option<Found> {
    let mut out = vec![];
    for map in 1..489 {
        let list = match two(rom, maps + map * 28 + 12)? { n @ 1..190 => lists + n * 8, _ => continue };
        let at = (word(rom, list)? as usize).checked_sub(0x0800_0000)?;
        for c in (0..word(rom, list + 4)?.min(32) as usize).map(|k| at + k * 12) {
            let more = word(rom, c + 4)?;
            let what = match two(rom, c + 2)? { 0xFFFF => What::Gold(more), i => What::Item(i) };
            let trap = if matches!(what, What::Item(_)) && more != 0 { TRAP } else { 0 };
            out.push((map as u16, what, two(rom, c)? as u32 | trap));
        }
    }
    Some(out)
}

/// Ce qui se ramasse dans Super Metroid, dans l'ordre du jeu.
const SAMUS: [&str; 21] = [
    "Réservoir d'énergie", "Missiles", "Super missiles", "Super bombes", "Bombes", "Rayon de charge", "Rayon de glace", "Bottes de saut", "Accélérateur", "Rayon à ondes", "Spazer",
    "Boule bondissante", "Combinaison Varia", "Combinaison Gravity", "Vision à rayons X", "Rayon plasma", "Rayon grappin", "Saut spatial", "Attaque en vrille", "Boule Morphing", "Réservoir de secours",
];
/// Super Metroid : chaque salle a la liste de ce qui y est posé ; un objet porte son numéro, à nu, dans une statue ou caché.
fn super_metroid(rom: &[u8]) -> Option<(Vec<String>, Found, Vec<(u16, usize)>)> {
    const BANK: usize = 0x70000;
    // Le premier objet n'a pas le même numéro en Europe.
    let europe = *rom.get(0x7FD9)? > 1;
    let first = if europe { 0xEEDD } else { 0xEED7 };
    let bank = |a: usize| (a >= 0x8000).then_some(BANK + a);
    let (mut out, mut rooms): (Found, _) = (vec![], vec![]);
    for a in 0x8000..0xFF00 {
        let t = rom.get(BANK + a..BANK + a + 11)?;
        if t[1] > 5 || !(1..=16).contains(&t[4]) || !(1..=16).contains(&t[5]) || t[4] as u32 * t[5] as u32 > 50 || t[10] < 0x80 { continue }
        // Les états de la salle : le dernier est celui de départ.
        let (mut at, mut states) = (BANK + a + 11, vec![]);
        loop {
            let skip = match two(rom, at)? { 0xE5E6 => { states.push(at + 2); break } 0xE5EB => 4, 0xE612 | 0xE629 => 3, 0xE640 | 0xE652 | 0xE669 | 0xE678 => 2, _ => { states.clear(); break } };
            states.extend(bank(two(rom, at + skip)?));
            at += skip + 2;
        }
        if states.is_empty() { continue }
        rooms.push((a as u16, t[1] as usize));
        for list in states.iter().filter_map(|s| bank(two(rom, s + 20)?)) {
            for e in (0..64).map(|k| list + k * 6).take_while(|e| two(rom, *e).is_some_and(|i| i != 0)) {
                let Some(n) = two(rom, e)?.checked_sub(first).filter(|n| n % 4 == 0 && n / 4 < 63) else { continue };
                let hidden = if n / 4 >= 42 { HIDDEN } else { 0 };
                out.push((a as u16, What::Named(SAMUS[n / 4 % 21]), two(rom, e + 4)? as u32 & 0xFF | hidden));
            }
        }
    }
    Some((["Crateria", "Brinstar", "Norfair", "Épave", "Maridia", "Tourian"].map(String::from).to_vec(), out, rooms))
}

/// Aria of Sorrow et Harmony of Dissonance : des zones, leurs salles, et ce qui est posé dans chacune.
/// `list` dit où est cette liste dans la fiche d'une salle, `what` ce que vaut un objet : sorte, sous-sorte, numéro.
fn castle(rom: &[u8], zones: usize, list: usize, what: impl Fn(u8, u8, usize) -> Option<(What, u32)>) -> Option<(Found, Vec<(u16, usize)>)> {
    let point = |a: usize| word(rom, a).and_then(|v| (v as usize).checked_sub(0x0800_0000)).filter(|v| *v < rom.len());
    let things = |room: usize| {
        let at = point(room + list)?;
        let all: Vec<usize> = (0..90).map(|k| at + k * 12).take_while(|a| word(rom, *a).is_some_and(|w| w != 0x7FFF_7FFF)).collect();
        (all.len() < 90).then_some(all)
    };
    // La liste des zones : chacune est une suite de salles. Sa place change d'une cartouche à l'autre.
    let halls = |from: usize| (0..3).any(|k| point(from + k * 4).is_some_and(|r| word(rom, r).is_some_and(|w| w & 0xFF00 == 0x1F00) && things(r).is_some()));
    let table = (0x480000..0x540000).step_by(4).find(|a| (0..zones).all(|k| point(a + k * 4).is_some_and(|z| (0x480000..0x540000).contains(&z))) && (0..zones).all(|k| point(a + k * 4).is_some_and(halls)))?;
    let starts: Vec<usize> = (0..zones).filter_map(|k| point(table + k * 4)).collect();
    let (mut out, mut rooms): (Found, Vec<(u16, usize)>) = (vec![], vec![]);
    for (zone, from) in starts.iter().enumerate() {
        let end = starts.iter().copied().chain([table]).filter(|s| s > from).min().unwrap_or(from + 256);
        // Une case vide : rien à cet endroit de la zone.
        for r in (*from..end.min(from + 256)).step_by(4).take_while(|a| word(rom, *a) == Some(0) || point(*a).is_some()).filter_map(point) {
            let room = (r >> 2) as u16;
            if rooms.iter().any(|o| o.0 == room) { continue }
            rooms.push((room, zone));
            for t in things(r).unwrap_or_default() {
                let (kind, sort, flag, n) = (rom[t + 5], rom[t + 6], two(rom, t + 8)?, two(rom, t + 10)?);
                // Harmony range la sorte en haut de l'octet d'avant, et la sous-sorte à sa place.
                let (kind, sort) = if list == 0x18 { (rom[t + 4] >> 6, kind) } else { (kind, sort) };
                if flag == 0 || flag > 0x1FF { continue }
                if let Some((what, more)) = what(kind, sort, n) { out.push((room, what, flag as u32 | more)) }
            }
        }
    }
    Some((out, rooms))
}
/// Les sortes d'Aria of Sorrow : argent, objets, armes, protections, puis les âmes, comptées à partir de 1.
fn sorrow(kind: u8, sort: u8, n: usize) -> Option<(What, u32)> {
    let hard = match kind { 4 => 0, 5 => HARD, _ => return None };
    let what = match sort {
        1 => What::Gold(*[1, 10, 50, 100, 500, 1000, 2000].get(n)?),
        2 => What::Item(n), 3 => What::Item(32 + n), 4 => What::Item(91 + n),
        5 => What::Item(135 + n), 6 => What::Item(191 + n), 7 => What::Item(215 + n), 8 => What::Item(250 + n),
        _ => return None,
    };
    Some((what, hard))
}
/// Celles d'Harmony of Dissonance : objets, fouet, protections, livres, reliques, meubles, puis ce qui augmente un maximum.
fn dissonance(kind: u8, sort: u8, n: usize) -> Option<(What, u32)> {
    if kind != 3 { return None }
    let from = match sort { 3 => 0, 4 => 28, 5 => 37, 6 => 165, 7 => 170, 8 => 182, 9 => return Some((What::Named(if n == 0 { "Vie max +5" } else { "Cœurs max +5" }), 0)), _ => return None };
    Some((What::Item(from + n), 0))
}
/// Les zones d'Aria of Sorrow, telles que le jeu les nomme.
const SORROW: [&str; 12] = ["Couloir du château", "Chapelle", "Bureau", "Salle de bal", "Quartiers intérieurs", "Jardin flottant", "Tour de l'horloge", "Réservoir souterrain", "L'Arène", "Étage supérieur", "Zone interdite", "Royaume chaotique"];
/// Celles d'Harmony of Dissonance, chacune dans les deux châteaux.
const DISSONANCE: [&str; 10] = ["Entrée", "Couloir de marbre", "Sanctuaire des apostats", "Sommet du château", "Grotte aux squelettes", "Grotte lumineuse", "Aqueduc des dragons", "Chapelle de la dissonance", "Tour de l'horloge", "Trésorerie du château"];

/// Circle of the Moon : ce qui est posé dans chaque salle, en fiches de 12 octets ; ses zones, telles que les anglophones les connaissent.
const MOON: [&str; 15] = ["Salle scellée", "Catacombes", "Escalier des abysses", "Salle d'audience", "Couloir du triomphe", "Tour des machines", "Couloir éternel", "Tour de la chapelle", "Entrepôt souterrain", "Galerie souterraine", "Canal souterrain", "Muraille extérieure", "Tour d'observation", "Salle de cérémonie", "Arène de combat"];
fn moon(rom: &[u8]) -> Option<(Found, Vec<(u16, usize)>)> {
    const CARD: usize = 28;
    let point = |a: usize| word(rom, a).and_then(|v| (v as usize).checked_sub(0x0800_0000)).filter(|v| *v < rom.len());
    // La liste des zones suit leurs salles.
    let table = (0xC0000..0x100000).step_by(4).find(|a| (0..16).all(|k| point(a + k * 4).is_some_and(|z| z < *a && *a - z < 0x4000 && (*a - z) % CARD == 0)) && (1..16).all(|k| point(a + k * 4) > point(a + k * 4 - 4)))?;
    let (mut out, mut rooms): (Found, _) = (vec![], vec![]);
    for zone in 0..MOON.len() {
        let (from, to) = (point(table + zone * 4)?, point(table + zone * 4 + 4)?);
        for (n, card) in (from..to).step_by(CARD).enumerate() {
            let room = (zone << 8 | n) as u16;
            rooms.push((room, zone));
            for list in (0..CARD).step_by(4).filter_map(|k| point(card + k)).filter(|l| (0xC0000..table).contains(l)) {
                for t in (0..70).map(|k| list + k * 12).take_while(|t| two(rom, t + 10).is_some_and(|f| f & 0x8000 == 0)) {
                    let (kind, n, flag) = (two(rom, t + 4)?, two(rom, t + 6)?, two(rom, t + 8)?);
                    let what = match (kind, n) {
                        (0x1E4, 0) => "Cœurs max +6", (0x1E4, 1) => "Vie max +10", (0x1E4, 2) => "Magie max +10",
                        (0x1E8, 0) => "Bottes de course", (0x1E8, 1) => "Double saut", (0x1E8, 2) => "Charge brise-roche", (0x1E8, 3) => "Bottes de rebond", (0x1E8, 4) => "Anneau lourd",
                        (0x1E8, 6) => "Purification", (0x1E8, 7) => "Aile de Roc", (0x1E8, 8) => "Dernière clé",
                        _ => continue,
                    };
                    out.push((room, What::Named(what), flag as u32));
                }
            }
        }
    }
    Some((out, rooms))
}

/// Paper Mario : les petits programmes de chaque carte posent l'objet et disent sa case. `*` devant un nom à nous, sinon c'est celui du jeu.
fn told(book: &str) -> Option<Found> {
    let all = PLACES.split("= ").find(|b| b.lines().next() == Some(book))?;
    all.lines().skip(1).flat_map(|l| l.split('|')).filter(|t| !t.is_empty()).map(|t| {
        let mut p = t.splitn(3, ':');
        let (room, flag, name) = (p.next()?.parse().ok()?, u32::from_str_radix(p.next()?, 16).ok()?, p.next()?);
        Some((room, name.strip_prefix('*').map_or(What::Proper(name), What::Named), flag))
    }).collect()
}

/// Lufia II : où le jeu note la salle, et un bit par coffre ouvert.
const LUFIA_ROOM: u32 = 0x7E05AC;
/// Un nom de lieu : des lettres, et des renvois vers un bout d'un nom déjà écrit.
fn estpolis(rom: &[u8], base: usize, mut at: usize, mut most: usize, deep: u8, out: &mut String) -> Option<()> {
    while most > 0 {
        most -= 1;
        match *rom.get(at)? {
            0 => break,
            10 => {
                let w = two(rom, at + 1)?;
                if deep < 4 { estpolis(rom, base, base + (w & 0xFFF), (w >> 12) + 2, deep + 1, out)? }
                at += 3;
            }
            c => { out.push(c as char); at += 1; }
        }
    }
    Some(())
}
/// Lufia II : lieux, salles et coffres, lus là où le jeu les lit, quelle que soit l'édition.
fn lufia2(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let place = |at: usize| Some((*rom.get(at + 2)? as usize & 0x7F) << 15 | two(rom, at)? & 0x7FFF);
    let spot = |code: &[u8]| (4..0x8000).find(|i| rom.get(*i - 1) == Some(&0xBF) && rom.get(i + 3..i + 7) == Some(code));
    let (list, names) = (place(spot(&[0x8F, 0xA0, 0xD1, 0x7F])?)?, place(spot(&[0x8F, 0xC4, 0xD0, 0x7F])?)?);
    let base = names.checked_sub(0x16)?;
    let (mut places, mut rooms, mut found): (Vec<String>, _, _) = (vec![], vec![], vec![]);
    for room in 1..0x100 {
        let own = two(rom, list + room * 2)?;
        let mut at = list + own;
        if own == 0xFFFF || *rom.get(at)? == 0xFF { continue }
        let mut name = String::new();
        estpolis(rom, base, base + two(rom, names + room * 8)?, 99, 0, &mut name)?;
        // Un lieu par donjon, sans ses étages.
        if let Some((n, floor)) = name.rsplit_once(' ') && floor.chars().any(|c| c.is_ascii_digit()) { name = n.into() }
        // Deux noms coupés dans le jeu, et deux écrits autrement dans l'édition américaine.
        match room { 98 | 100 => name = "Phantom Tree Mountain".into(), 211 | 212 => name = "Gratze Castle".into(), 229 => name = "Kamirno Isl. Sealed Tower".into(), 239 => name = "Capsule Monsters Cave".into(), _ => {} }
        let k = places.iter().position(|p| *p == name).unwrap_or_else(|| { places.push(name); places.len() - 1 });
        rooms.push((room as u16, k));
        while *rom.get(at)? != 0xFF {
            let (kind, flag, item) = (*rom.get(at)?, *rom.get(at + 1)?, *rom.get(at + 2)?);
            found.push((room as u16, What::Item(item as usize | (kind as usize & 0x40) << 2), flag as u32));
            at += 3;
        }
    }
    (found.len() == 171).then_some((places, rooms, found))
}

/// Des numéros écrits « 1,5-6,1be », en base seize.
fn span(t: &str) -> Vec<u16> {
    t.split(',').filter_map(|s| { let (a, b) = s.split_once('-').unwrap_or((s, s)); Some(u16::from_str_radix(a, 16).ok()?..=u16::from_str_radix(b, 16).ok()?) }).flatten().collect()
}

/// Terranigma : la salle en cours, et un bit par coffre ouvert.
const TERRA_ROOM: u32 = 0x7E047E;
/// Chaque salle a sa liste : position, sorte, contenu, numéro du coffre. Le contenu est un objet, ou des gemmes écrites en chiffres.
fn terra(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    // Lire la ligne de la salle, puis en retirer le début de la table.
    let w = rom.windows(12).find(|w| w[..4] == [0xAE, 0x80, 0x04, 0xBF] && w[7..9] == [0x38, 0xE9] && w[9..11] == w[4..6] && w[11] == 0xAA)?;
    let (table, bank) = ((w[6] as usize & 0x3F) << 16 | (w[5] as usize) << 8 | w[4] as usize, (w[6] as usize & 0x3F) << 16);
    let (mut places, mut rooms, mut list): (Vec<String>, Vec<(u16, usize)>, Found) = (vec![], vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some("terra"))?.lines().skip(1) {
        let Some((name, own)) = l.split_once('|') else { continue };
        rooms.extend(span(own).into_iter().map(|r| (r, places.len())));
        places.push(name.to_string());
    }
    for room in 0..0x200usize {
        let mut at = bank | two(rom, table + 2 * room)?;
        while *rom.get(at)? != 0xFF {
            // Certains coffres attendent un moment de l'histoire, ou changent de contenu avec elle.
            let (what, flag, next) = match rom.get(at + 2)? >> 6 { 0 => (3, 5, 7), 1 => (5, 9, 11), _ => (5, 7, 9) };
            let (what, flag) = (two(rom, at + what)?, two(rom, at + flag)?);
            let gems = [12, 8, 4, 0].iter().fold(0, |n, s| n * 10 + ((what & 0x7FFF) >> s & 15) as u32);
            if flag >= 0x200 || list.len() > 200 { return None }
            list.push((room as u16, if what & 0x8000 != 0 { What::Gold(gems) } else { What::Item(what & 0xFF) }, flag as u32));
            at += next;
        }
    }
    Some((places, rooms, list))
}

/// Dragon Warrior IV : le lieu puis l'étage en cours, et un bit par coffre, le plus haut d'abord.
const ZENITHIA_ROOM: u32 = 0x63;
fn zenithia(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("dw4")?;
    let what = |v: u8| Some(match v {
        // Vide, et trois choses que l'histoire donne autrement.
        0xFF => return None,
        0xFD | 0xFE => What::Foe,
        0xE0.. => What::Named("Objet important"),
        // L'or est compté par quarante.
        0x80.. => What::Gold((v & 0x7F) as u32 * 40),
        _ => What::Item(v as usize),
    });
    let (mut list, mut at, mut n): (Found, usize, u32) = (vec![], 0x7BDC2, 0);
    while let [map, floor, count, ..] = *rom.get(at..)? && map != 0xFF {
        for _ in 0..count {
            if let Some(w) = what(*rom.get(0x7BEB9 + n as usize)?) { list.push((u16::from_be_bytes([map, floor]), w, n ^ 7)) }
            n += 1;
        }
        at += 3;
    }
    // Onze endroits où chercher par terre.
    for s in rom.get(0x7BF59..)?.chunks_exact(5).take_while(|s| s[0] != 0xFF) {
        let Some(k) = s[4].checked_sub(0xA0).filter(|k| *k < 11) else { continue };
        if let Some(w) = what(*rom.get(0x7BDB3 + k as usize)?) { list.push((u16::from_be_bytes([s[0], s[1]]), w, (168 + k as u32) ^ 7 | HIDDEN)) }
    }
    Some((places, rooms, list))
}

/// Dragon Warrior III : la salle en cours, et un bit par coffre, le plus haut d'abord.
const ALIAHAN_ROOM: u32 = 0x8B;
fn aliahan(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("dw3")?;
    let (mut list, mut n): (Found, u32) = (vec![], 0);
    // Une paire « salle, combien de coffres », puis ce qu'ils contiennent, dans le même ordre.
    for s in rom.get(0x29197..0x29217)?.chunks_exact(2) {
        for _ in 0..s[1] {
            let w = match *rom.get(0x29217 + n as usize)? {
                0xFF => None,
                0xFD | 0xFE => Some(What::Foe),
                0xFC => Some(What::Item(0x4B)),
                v @ 0..0x7D => Some(What::Item(v as usize)),
                // L'or est compté par huit.
                v => Some(What::Gold((v & 0x7F) as u32 * 8)),
            };
            if let Some(w) = w { list.push((s[0] as u16, w, n ^ 7)) }
            n += 1;
        }
    }
    // Huit endroits où chercher par terre : salle, colonne, ligne, objet.
    for (i, s) in rom.get(0x31B25..0x31B8D)?.chunks_exact(4).enumerate().filter(|(_, s)| s[2] & 0xC0 == 0x40) {
        list.push((s[0] as u16, What::Item(s[3] as usize), (0xB6 + i as u32) ^ 7 | HIDDEN));
    }
    Some((places, rooms, list))
}

/// Dragon Warrior III sur Game Boy Color : le lieu, puis deux octets plus loin l'étage.
const LORIK_ROOM: u32 = 0xCC78;
/// Une couche de carte : sa longueur, puis un bit par morceau, recopié tel quel ou repris plus haut.
fn sheet(rom: &[u8], mut p: usize) -> Option<Vec<u8>> {
    let (n, mut out) = (two(rom, p)?, vec![]);
    p += 2;
    while out.len() < n {
        let mut flags = *rom.get(p)?;
        p += 1;
        for _ in 0..8 {
            if flags & 1 != 0 {
                out.push(*rom.get(p)?);
                p += 1;
            } else {
                let w = two(rom, p)?;
                p += 2;
                for _ in 0..(w & 15) + 3 { out.push(out.len().checked_sub(w >> 4).and_then(|i| out.get(i)).copied().unwrap_or(0)) }
            }
            flags >>= 1;
        }
    }
    out.truncate(n);
    Some(out)
}
fn lorik(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("dw3c")?;
    let far = |bank: usize, at: usize| bank * 0x4000 + (at & 0x3FFF);
    let heads: Vec<usize> = (0..0x7F).map(|i| Some(far(3, two(rom, 0xCB0E + i * 2)?))).collect::<Option<_>>()?;
    let mut list: Found = vec![];
    for (map, head) in heads.iter().enumerate() {
        let end = heads.iter().filter(|h| *h > head).min().map_or(head + 3, |h| *h);
        for (floor, s) in rom.get(*head..end)?.chunks_exact(3).enumerate() {
            let (bank, at) = (s[2] as usize, far(s[2] as usize, two(s, 0)?));
            // Ce qu'il y a sur chaque case, et son numéro.
            let (kinds, numbers) = (sheet(rom, far(bank, two(rom, at + 0xE)?))?, sheet(rom, far(bank, two(rom, at + 0x10)?))?);
            for (kind, n) in kinds.into_iter().zip(numbers) {
                // Un coffre, un objet caché, ou un meuble à fouiller : leur liste, combien, où c'est écrit, et le premier bit.
                let (table, count, past, first, hidden) = match kind {
                    0x0C => (0x3C413, 256, 4, 0, 0),
                    0x21..=0x24 => (0x3CFD7, 107, 0, 0x180, HIDDEN),
                    0x25 => (0x3D183, 103, 0, 0x200, HIDDEN),
                    _ => continue,
                };
                let flag = first + n as u32 | hidden;
                // Six que le jeu coche lui-même dès le début d'une partie.
                if [0x1E4, 0x215, 0x21D, 0x22D, 0x245, 0x262].contains(&(flag & !HIDDEN)) { continue }
                if n as usize >= count || list.iter().any(|l| l.2 == flag) { continue }
                let at = far(15, two(rom, table + n as usize * 2)?) + past;
                let what = match (*rom.get(at)?, *rom.get(at + 1)?) {
                    (0, _) => continue,
                    (0xFC | 0xFD, _) => What::Foe,
                    (0xFE, n) => What::Gold(two(rom, 0x3D33A + n as usize * 2)? as u32),
                    (i, _) => What::Item(i as usize),
                };
                list.push(((map << 8 | floor) as u16, what, flag));
            }
        }
    }
    Some((places, rooms, list))
}

/// Final Fantasy Legend : la carte en cours, et un bit par coffre, le plus fort d'abord.
const TOWER_ROOM: u32 = 0xCCC7;
fn tower(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("ffl1")?;
    let at = |a: usize| rom.get(0x4000 + a).copied();
    let word = |a: usize| two(rom, 0x4000 + a);
    let (mut list, mut seen): (Found, Vec<(usize, u8, u8)>) = (vec![], vec![]);
    for map in 0..200 {
        let head = word(0x58D0 + 2 * map)?;
        if at(head + 6)? & 0x80 != 0 { continue }
        // Les habitants : sept octets, ou trois quand l'un répète le précédent ; 81 finit la liste, FF est un coffre.
        let mut p = word(head + 9)? + 1;
        while (0x4000..0x8000).contains(&p) && at(p)? != 0x81 {
            let first = at(p)?;
            // Le coffre d'une clé est écrit quatre fois à la même place : il ne compte qu'une fois.
            let spot = (map, at(p + 2)?, at(p + 3)?);
            if first == 0xFF && !seen.contains(&spot) {
                seen.push(spot);
                list.push((map as u16, What::Item(at(p + 5)? as usize), at(p + 1)? as u32 ^ 7));
            }
            p += if (0x80..0xFF).contains(&first) { 3 } else { 7 };
        }
    }
    Some((places, rooms, list))
}

/// Final Fantasy Legend III : la carte en cours, et un bit par coffre, le plus fort d'abord.
const TALON_ROOM: u32 = 0xC6E8;
fn talon(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("ffl3")?;
    let mut list = vec![];
    for map in 0..192 {
        // Six octets par habitant : quand il est là, son numéro, sa place, puis sa sorte ; 40 est un coffre.
        for s in rom.get(0x14000 + two(rom, 0x1AC58 + 2 * map)?..)?.chunks_exact(6).take_while(|s| s[0] != 0xFF) {
            if s[4] & 0xC0 != 0x40 || !(1..=0x80).contains(&s[1]) { continue }
            let n = s[1] as usize - 1;
            list.push((s[0] != 0, (map as u16, What::Item(*rom.get(0xF62A + n)? as usize), n as u32 ^ 7)));
        }
    }
    // Un coffre est parfois écrit sur plusieurs cartes : sa vraie place est celle où il est toujours là.
    list.sort_by_key(|l| l.0);
    Some((places, rooms, list.into_iter().map(|l| l.1).collect()))
}

/// Final Fantasy Legend II : l'adresse de la fiche de la carte en cours, et un bit par coffre.
const MAGI_ROOM: u32 = 0xC44B;
fn isis(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("ffl2")?;
    let at = |a: usize| rom.get(0x18000 + a).copied();
    // Chaque porte nomme la carte où elle mène.
    let mut maps: Vec<usize> = (0..511).map(|i| two(rom, 0x1C000 + 4 * i)).collect::<Option<_>>()?;
    maps.sort();
    maps.dedup();
    let mut list: Found = vec![];
    for map in maps {
        let kind = at(map + 3)?;
        if kind & 0x80 == 0 { continue }
        let doors = map + if kind & 0x40 != 0 { 6 } else { 4 };
        let mut p = doors + 1 + 2 * at(doors)? as usize;
        // Les dessins : six, ou moins et une marque de fin. Puis six octets par habitant ; un coffre commence par 80.
        let mut n = 0;
        while n < 6 && at(p)? != 0xFF { (n, p) = (n + 1, p + 1) }
        if n < 6 { p += 1 }
        while at(p)? != 0xFF {
            let (what, high) = (at(p + 4)? as usize, at(p + 5)? & 0xF);
            if at(p)? == 0x80 && what != 0xFF {
                list.push((map as u16, What::Item(if high == 0xA { crate::rpg::OWN + what } else { what }), at(p + 1)? as u32));
            }
            p += 6;
        }
    }
    Some((places, rooms, list))
}

/// Phantasy Star : l'étage en cours, et un octet par coffre, à 255 quand il est pris.
const ALGOL_ROOM: u32 = 0xC30D;
fn algol(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("algol")?;
    let (mut list, mut seen): (Found, Vec<&[u8]>) = (vec![], vec![]);
    // Étage, case, adresse de son octet, sorte, et deux octets pour le contenu.
    for s in rom.get(0xEF5C..)?.chunks_exact(7).take_while(|s| s[0] != 0xFF) {
        // Le jeu s'arrête au premier coffre écrit pour une case.
        if seen.contains(&&s[..2]) { continue }
        seen.push(&s[..2]);
        let (what, trap) = match (s[4], s[5], s[6]) {
            (0, i @ 1..0x41, trap) => (What::Item(i as usize), if trap != 0 { TRAP } else { 0 }),
            (1, low, high) => (What::Gold(u16::from_le_bytes([low, high]) as u32), 0),
            // Un monstre qui laisse un objet.
            (2, _, i @ 1..0x41) => (What::Item(i as usize), 0),
            _ => continue,
        };
        list.push((s[0] as u16, what, (u16::from_le_bytes([s[2], s[3]]) as u32).checked_sub(0xC500)? * 8 + 7 | trap));
    }
    Some((places, rooms, list))
}

/// Super Mario RPG : la salle en cours, dans la mémoire de la puce ; un bit par bloc, qui s'éteint quand il est vide.
const STARS_ROOM: u32 = 0x3030;
/// Les blocs sont numérotés dans l'ordre des salles. Deux blocs au même endroit sont le même, à deux moments de l'histoire.
type Stars = (Vec<String>, Vec<(u16, usize)>, Found, Vec<Vec<u32>>);
fn stars(rom: &[u8]) -> Option<Stars> {
    let (places, rooms) = book("mario")?;
    let (mut all, mut number): (Vec<(u16, [u8; 3], bool, What, Vec<u32>)>, u32) = (vec![], 0);
    for room in 0..0x1FFusize {
        let (from, to) = (0x140000 | two(rom, 0x148000 + 2 * room)?, 0x140000 | two(rom, 0x148002 + 2 * room)?);
        // Un octet pour la salle, puis douze par habitant, et quatre par copie de celui-ci.
        let mut at = from + 1;
        while at + 12 <= to {
            let o = rom.get(at..at + 12)?;
            let copies = (o[0] & 15) as usize;
            at += 12 + 4 * copies;
            if o[0] >> 4 != 1 { continue }
            let event = two(o, 6)? & 0xFFF;
            let hidden = o[5] == 0xC1 || [0x60A, 0x60B, 0x6F5, 0x906, 0xCEE].contains(&event);
            for c in std::iter::once(&o[8..12]).chain(rom.get(at - 4 * copies..at)?.chunks_exact(4)) {
                number += 1;
                let many = |n: u8| (n & 15) as u32;
                let what = match (event, c[0]) {
                    // Un monstre garde ces deux-là.
                    (0xC34, _) => What::Item(0x57),
                    (0xC36, _) => What::Item(0x4B),
                    (0xA19, _) => What::Item(0x6C),
                    (0x54A | 0x60A | 0x71F | 0x731 | 0xCAF | 0xCEE | 0xEA4, n) => What::Item(n as usize),
                    (0xD14, _) => What::Named("Récompense de l'épreuve"),
                    (0xEEA, _) => What::Gold(10),
                    (0x240 | 0x241, _) => What::Named("Fleur"),
                    (_, n @ 0x80..=0x8F) => What::Gold(many(n)),
                    (_, n @ 0xA0..=0xAF) => What::Gold(many(n) * 10),
                    (_, 0..=0x0F) => What::Named("Champignon"),
                    (_, 0x10..=0x1F) => What::Named("Étoile"),
                    (_, 0x20..=0x2F) => What::Named("Fleur"),
                    (_, 0x30..=0x3F) => What::Named("Pièce Grenouille"),
                    _ => continue,
                };
                // Machines à sous, blocs qui reviennent sans fin et salle jamais visitée.
                if [50, 197, 335, 421].contains(&room) || room == 199 && c[0] == 0x30 && c[2] == 0xCD { continue }
                let spot = [c[1] & 127, c[2] & 127, c[3] & 31];
                match all.iter_mut().find(|a| a.1 == spot && a.2 == hidden && room != 121) {
                    Some(a) => {
                        if a.0 == 31 { a.3 = what } else if a.3 != what { a.3 = What::Named("Contenu variable") }
                        a.4.push(number - 1);
                    }
                    None => all.push((room as u16, spot, hidden, what, vec![number - 1])),
                }
            }
        }
    }
    // Tous les bits d'un bloc, pour ceux qui en ont plusieurs.
    let twins = all.iter().filter(|a| a.4.len() > 1).map(|a| a.4.clone()).collect();
    let list = all.into_iter().map(|(room, _, hidden, what, n)| (room, what, n[0] | if hidden { HIDDEN } else if [14, 67].contains(&n[0]) { TRAP } else { 0 })).collect();
    Some((places, rooms, list, twins))
}

/// Les lieux d'un jeu et leurs salles, tels qu'ils sont écrits dans `coffres.txt`.
fn book(game: &str) -> Option<(Vec<String>, Vec<(u16, usize)>)> {
    let (mut places, mut rooms) = (vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some(game))?.lines().skip(1) {
        let Some((name, own)) = l.split_once('|') else { continue };
        rooms.extend(span(own).into_iter().map(|r| (r, places.len())));
        places.push(name.to_string());
    }
    Some((places, rooms))
}

/// Secret of Mana : la salle en cours, et un compteur d'un octet par chose qui arrive dans l'histoire.
const MANA_ROOM: u32 = 0x7E00DC;
/// Un coffre se montre tant que son compteur ne dépasse pas un nombre : celui des sphères de cette arme, ou 0 pour l'argent.
fn mana(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let (places, rooms) = book("mana")?;
    let mut list: Found = vec![];
    for room in 0..0x1FFusize {
        let (from, to) = (0x80000 | two(rom, 0x87000 + 2 * room)?, 0x80000 | two(rom, 0x87002 + 2 * room)?);
        // Huit octets pour la salle, puis huit par habitant ; un coffre est l'un d'eux.
        for o in rom.get(from..to.max(from))?.chunks_exact(8).skip(1).filter(|o| o[5] == 0xEB) {
            let event = (two(o, 6)? & 0xFFF).checked_sub(0x400)?;
            let at = 0xA0000 | two(rom, 0xA0000 + 2 * event)?;
            let does = rom.get(at..two(rom, 0xA0002 + 2 * event)? | 0xA0000)?;
            let what = match does {
                [0x20, 2, 0x25, n @ 0..=7, ..] => What::Named(["Sphère du Gant", "Sphère de l'Épée", "Sphère de la Hache", "Sphère de la Lance", "Sphère du Fouet", "Sphère de l'Arc", "Sphère du Boomerang", "Sphère du Javelot"][*n as usize]),
                [0x20, 2, 0x26, 0x7F, ..] => What::Gold(50),
                [0x20, 2, 0x26, 0x7E, ..] => What::Gold(1000),
                [0x20, 2, 0x50, ..] => What::Named(if o[0] == 0xD7 { "Corde magique" } else { "Fouet" }),
                _ => return None,
            };
            list.push((room as u16, what, (o[0] as u32) << 8 | (o[1] & 15) as u32));
        }
    }
    Some((places, rooms, list))
}

/// Secret of Evermore : la salle en cours, et un bit par calebasse ou ingrédient ramassé.
const EVER_ROOM: u32 = 0x7E0ADB;
/// Chaque salle a la liste des endroits où l'on peut appuyer, et chaque endroit un petit programme : « si telle case est cochée, rien ; sinon voici tel objet ».
/// Ce que le chien flaire passe par un autre programme que les calebasses : c'est caché.
fn evermore(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    // Les salles, les programmes, et le premier morceau de cartouche où ils sont écrits : édition française, puis américaine.
    let (maps, scripts, bank) = match (rom.get(0x41770..0x41776)?, rom.get(0x471FB..0x47201)?) {
        (b"P\xE5tale", _) => (0x20FDE5, 0x138294, 0x27),
        (_, b"Petals") => (0x1FFDE7, 0x128294, 0x25),
        _ => return None,
    };
    let (mut places, mut rooms, mut list): (Vec<String>, Vec<(u16, usize)>, Found) = (vec![], vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some("evermore"))?.lines().skip(1) {
        let Some((name, own)) = l.split_once('|') else { continue };
        rooms.extend(span(own).into_iter().map(|r| (r, places.len())));
        places.push(name.to_string());
    }
    for room in 0..127usize {
        let map = (*rom.get(maps + 4 * room + 2)? as usize & 0x3F) << 16 | two(rom, maps + 4 * room)?;
        // D'abord les endroits où l'on marche, puis ceux où l'on appuie.
        let pressed = map + 15 + two(rom, map + 13)?;
        for spot in 0..two(rom, pressed)? / 6 {
            let id = scripts + two(rom, pressed + 6 + 6 * spot)?;
            let (low, high) = (two(rom, id)?, *rom.get(id + 2)? as usize);
            let mut at = (bank + 2 * (high << 1 | low >> 15)) << 15 | low & 0x7FFF;
            // Certains regardent d'abord où en est l'histoire ; une maison de Gothica sert même à deux villes, avec deux contenus.
            let start = at;
            let mut reach = 24;
            while at <= start + reach {
                let Some((what, flag, hidden, long)) = gourd(rom, at) else { at += 1; continue };
                list.push((room as u16, what, flag | if hidden { HIDDEN } else { 0 }));
                if at == start || room != 0x7D { break }
                at += long;
                reach = 90;
            }
        }
    }
    Some((places, rooms, list))
}

/// Le petit programme d'une calebasse : son contenu, sa case, si le chien doit la flairer, et sa longueur.
fn gourd(rom: &[u8], start: usize) -> Option<(What, u32, bool, usize)> {
    let [0x08, 0x85, a, b, 0x0E..=0x30, 0, 0x09 | 0x17 | 0x18] = *rom.get(start..start + 7)? else { return None };
    let (mut at, mut what) = (start + 6, 0);
    // Écrire l'objet, sa quantité, le numéro de la calebasse ; parfois le contenu dépend de l'histoire.
    loop {
        let (to, kind) = (two(rom, at + 1)?, *rom.get(at + 3)?);
        let (value, long) = match (*rom.get(at)?, kind) {
            (0x09, _) => (0, 6),
            (0x04, _) => (0, 3),
            (0x17, _) => (two(rom, at + 3)?, 5),
            (0x18, 0x84) => (two(rom, at + 4)?, 6),
            (0x18, 0x82) => (*rom.get(at + 4)? as usize, 5),
            (0x18, _) => (kind as usize & 15, 4),
            _ => break,
        };
        if to == 0x139 { what = value }
        at += long;
    }
    let (0xA3, how @ 0x39..=0x3B, 0x0C | 0x18) = (*rom.get(at)?, *rom.get(at + 1)?, *rom.get(at + 2)?) else { return None };
    let what = match what { 1 => What::Named("argent"), 0x200..=0x215 => What::Item(crate::rpg::OWN + what - 0x200), 0x800..=0x807 => What::Item(what - 0x800), _ => What::Named("tenue") };
    Some((what, u16::from_le_bytes([a, b]) as u32, how == 0x39, at - start))
}

/// Illusion of Time : la salle en cours, un bit par coffre ou joyau, et un bit par salle vidée de ses monstres.
const GAIA_ROOM: u32 = 0x7E0644;
/// Vider une salle de ses monstres donne une fois un point de vie, de force ou de défense : ce sont les plus faciles à rater.
fn gaia(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    let find = |code: &[Option<u8>]| rom.windows(code.len()).position(|w| w.iter().zip(code).all(|(a, b)| b.is_none_or(|b| *a == b)));
    let code = |t: &[i16]| t.iter().map(|b| u8::try_from(*b).ok()).collect::<Vec<_>>();
    // Là où le jeu lit la liste des coffres, celle des bonus, et le petit programme d'un joyau caché.
    let chests = 0x10000 | two(rom, find(&code(&[0xBF, -1, -1, 0x81, 0x38, 0xE9, -1, -1, 0xAA, 0xE2, 0x20, 0xBF, -1, -1, 0x81, 0x30]))? + 1)?;
    let bonus = 0x10000 | two(rom, find(&code(&[0xAC, 0x44, 0x06, 0xB9, -1, -1, 0x29, 0x03, 0x00, 0x8D]))? + 4)?;
    let jewel = find(&code(&[0xA5, 0x0E, 0x18, 0x69, 0x80, 0x00, 0x22, -1, -1, 0x80, 0xB0, 0x18, 0x02, 0xD4, 0x01]))?.checked_sub(0x12)?;
    let (mut places, mut rooms, mut list): (Vec<String>, Vec<(u16, usize)>, Found) = (vec![], vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some("gaia"))?.lines().skip(1) {
        let Some((name, own)) = l.split_once('|') else { continue };
        rooms.extend(span(own).into_iter().map(|r| (r, places.len())));
        places.push(name.to_string());
    }
    for room in 0..0xFFusize {
        let mut at = 0x10000 | two(rom, chests + 2 * room)?;
        while let [0..=0x7F, _, what, flag] = *rom.get(at..at + 4)? {
            if what != 0 { list.push((room as u16, What::Item(what as usize), (flag & 0x7F) as u32)) }
            at += 4;
        }
        let what = match rom.get(bonus + room)? & 3 { 1 => "Vie max +1 (battre tous les monstres)", 2 => "Force +1 (battre tous les monstres)", 3 => "Défense +1 (battre tous les monstres)", _ => continue };
        list.push((room as u16, What::Named(what), 0x100 + room as u32));
    }
    // Les habitants de chaque salle : où, lequel, et son programme. Un joyau caché est l'un d'eux.
    let starts: Vec<usize> = (0..0xFF).filter_map(|r| two(rom, 0xC8000 + 2 * r)).collect();
    for at in 0xC8200..0xD0000 {
        if rom.get(at + 1..at + 4)? != [jewel as u8, (jewel >> 8) as u8, 0x80] { continue }
        let room = (0..starts.len()).filter(|r| starts[*r] <= at & 0xFFFF).max_by_key(|r| starts[*r])?;
        list.push((room as u16, What::Item(1), 0x80 + (rom[at] >> 1) as u32 | HIDDEN));
    }
    list.sort_by_key(|c| c.0);
    Some((places, rooms, list))
}

/// Breath of Fire, l'adresse des salles et celle des coffres ouverts : Super Nintendo, puis Game Boy Advance américaine et européenne.
const DROGEN: [(u32, u32); 3] = [(0x7E0C8E, 0x7E5400), (0x3002484, 0x202DF8E), (0x30031B4, 0x202DF8E)];
/// Chaque grande carte a sa liste de coffres, la même d'une console à l'autre : le premier numéro, puis position et contenu.
/// Plusieurs salles se partagent une carte : notre liste dit dans laquelle est chaque coffre.
fn drogen_one(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    const ROOMS: usize = 0x1F0;
    // La table commence par les mêmes salles dans toutes les éditions : vides, puis la 6, la 13, la 14 et la 15.
    let table = (0..rom.len().checked_sub(0x1000)?).step_by(4).find(|t| {
        [(6, 0xA6D), (13, 0xBF7), (14, 0x4C7), (15, 0x4F8)].iter().all(|(r, v)| two(rom, t + 2 * r) == Some(*v)) && rom[*t..t + 12].iter().all(|b| *b == 0)
    })?;
    let (mut places, mut rooms, mut home) = (vec![], vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some("bof1"))?.lines().skip(1) {
        let mut part = l.split('|');
        let (Some(name), Some(own), Some(chests)) = (part.next(), part.next(), part.next()) else { continue };
        let own = span(own);
        home.extend(span(chests).into_iter().map(|c| (c, own[0])));
        rooms.extend(own.into_iter().map(|r| (r, places.len())));
        places.push(name.to_string());
    }
    let mut list: Found = vec![];
    for room in 0..ROOMS {
        let mut at = match two(rom, table + 2 * room)? { 0 => continue, w => table + w };
        let first = *rom.get(at)? as u32 * 8;
        at += 1;
        for flag in first..first + 8 {
            let (x, what) = (two(rom, at)?, two(rom, at + 4)?);
            let id = what & 0xFF;
            let what = match what >> 12 {
                1 => What::Item(id),
                2 => What::Item(0x60 + id),
                _ if id < 8 => What::Gold([70, 150, 300, 650, 900, 1200, 2000, 3000][id]),
                _ => What::Item(0xF0 + id - 8),
            };
            // Ce qui est dans un meuble ne se voit pas.
            list.push((home.iter().find(|h| h.0 as u32 == flag).map_or(u16::MAX, |h| h.1), what, flag | if x & 2 != 0 { HIDDEN } else { 0 }));
            at += 6;
            if x & 1 != 0 { break }
        }
    }
    Some((places, rooms, list))
}

/// Breath of Fire II : la salle en cours, et un bit par coffre ouvert ; les objets cachés dans les meubles ont leurs cases 32 octets plus loin.
const BREATH_ROOM: u32 = 0x7E0C99;
/// Sur Super Nintendo, les quatre tables sont là où le programme les lit : contenus, salles, meubles, noms.
fn drogen_tables(rom: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let find = |code: &[Option<u8>]| rom.windows(code.len() + 3).find(|w| w.iter().zip(code).all(|(a, b)| b.is_none_or(|b| *a == b)));
    let table = |w: &[u8], k: usize| (w[k + 2] as usize & 0x3F) << 16 | (w[k + 1] as usize) << 8 | w[k] as usize;
    // Lire la ligne de la salle dans une table, puis ce que le jeu fait juste après.
    let by_room = |next: &[u8]| {
        let code: Vec<_> = [0xAD, 0x99, 0x0C, 0x0A, 0xAA, 0xBF].map(Some).into_iter().chain([None; 3]).chain(next.iter().copied().map(Some)).collect();
        find(&code).map(|w| table(w, 6))
    };
    let inside = find(&[0x8D, 0xB5, 0x0C, 0xAA, 0xBF].map(Some)).map(|w| table(w, 5))?;
    Some((inside, by_room(&[0xD0, 0x03, 0x4C])?, by_room(&[0xAA, 0xE2, 0x20, 0xF0, 0x5A, 0xBF])?, by_room(&[0x8D, 0x04, 0x00, 0x29, 0xFF])?))
}
/// Chaque salle a un petit programme qui pose ses portes, ses habitants et ses coffres, et le jeu la range sous un de ses propres noms de lieu.
/// Tout est lu là où le jeu le lit : `None` tient la place des octets qui changent avec l'édition.
fn drogen_two(rom: &[u8]) -> Option<(Vec<String>, Vec<(u16, usize)>, Found)> {
    // La version de poche a gardé les mêmes tables, ailleurs : européenne, puis américaine.
    let (inside, laid, hidden, named) = match rom.get(0xA0..0xB0) {
        Some(b"BOF2\0\0\0\0\0\0\0\0AB2P") => (0x138ECC, 0x2857E8, 0x35FFF4, 0x35BF10),
        Some(b"BOF2\0\0\0\0\0\0\0\0AB2E") => (0x138DCC, 0x2856E8, 0x35FEF4, 0x35BE10),
        _ => drogen_tables(rom)?,
    };
    let what = |i: u8| match i { 0 => None, 83 => Some(What::Gold(1)), 84 => Some(What::Gold(100)), 85 => Some(What::Gold(1000)), i => Some(What::Item(i as usize)) };
    let (mut places, mut ours) = (vec![], vec![]);
    for l in PLACES.split("= ").find(|b| b.lines().next() == Some("bof2"))?.lines().skip(1) {
        let Some((name, list)) = l.split_once('|') else { continue };
        ours.extend(list.split(',').filter_map(|n| Some((n.parse::<u16>().ok()?, places.len()))));
        places.push(name.to_string());
    }
    let rooms: Vec<(u16, usize)> = (0..0x1E0).filter_map(|r| { let n = *rom.get(named + 2 * r as usize)? as u16; Some((r, ours.iter().find(|o| o.0 == n)?.1)) }).collect();
    let mut list: Found = vec![];
    for room in 1..0x1E0usize {
        let start = two(rom, laid + 2 * room)?;
        let mut at = laid + start;
        for _ in 0..if start == 0 { 0 } else { 300 } {
            match *rom.get(at)? {
                0x80 => break,
                // Des conditions sur l'histoire, et leurs bornes.
                0x8E | 0x90 | 0x92 | 0x9A | 0xAC | 0xAE => at += 2,
                0x96 => at += 3,
                0x86 | 0x88 => at += 1,
                kind if kind < 0x10 => {
                    let own = *rom.get(at + 2)? & 0x20 != 0;
                    if let (3, true, n @ 1..=160) = (kind, own, *rom.get(at + 4)?) {
                        list.push((room as u16, what(*rom.get(inside + n as usize)?)?, n as u32));
                    }
                    at += if own { 5 } else { 4 };
                }
                _ => return None,
            }
        }
        let at = match two(rom, hidden + 2 * room)? { 0 => continue, w => hidden + w };
        for k in 0..*rom.get(at)? as usize {
            let (item, flag) = (*rom.get(at + 3 + 4 * k)?, *rom.get(at + 4 + 4 * k)?);
            if let (Some(what), 0..0x80) = (what(item), flag) { list.push((room as u16, what, 0x100 + flag as u32 | HIDDEN)) }
        }
    }
    Some((places, rooms, list))
}

/// Ocarina of Time : la salle en cours garde ses propres cases, recopiées dans la partie quand on en sort. Sa place change avec l'édition.
const HYRULE: [u32; 3] = [0xA_E110, 0xA_E0E0, 0xA_DED0];
/// Ses portes : à partir de tel numéro, elles mènent à telle salle.
fn doors() -> Option<Vec<(u16, u16)>> {
    PLACES.split("= ").find_map(|b| b.strip_prefix("ocarina portes\n"))?.trim().split(',').map(|d| { let (from, to) = d.split_once(':')?; Some((from.parse().ok()?, to.parse().ok()?)) }).collect()
}
/// Majora's Mask fait pareil, et dit en plus dans quelle salle on est : éditions européenne et américaine.
const TERMINA: [u32; 2] = [0x1F_7470, 0x1F_74B0];
/// La salle en cours d'un Zelda de Nintendo 64, et où le jeu la tient.
fn scene(game: u32, read: Read) -> Option<(u32, u16)> {
    let places: &[u32] = if game == OCARINA { &HYRULE } else { &TERMINA };
    places.iter().map(|p| game + p).find(|p| read(*p) == 0x80 && read(p + 0xA4) == 0 && read(p + 0xA5) < 0x71).map(|p| (p, match (game, read(p + 0xA5)) {
        // Le dégel, l'eau propre ou la tour à l'envers : le même lieu, avec les mêmes cases.
        (MAJORA, 0x00) => 0x45, (MAJORA, 0x18) => 0x16, (MAJORA, 0x48) => 0x4D, (MAJORA, 0x5A) => 0x50, (MAJORA, 0x5E) => 0x5D, (MAJORA, 0x59) => 0x58,
        (_, r) => r as u16,
    }))
}
/// La case d'un coffre ou d'un objet posé, dans la salle en cours plutôt que dans la partie.
fn hyrule(game: u32, room: u16, at: u32, read: Read) -> Option<u32> {
    let (first, laid, live) = if game == OCARINA { (0xD4, 12, 0x1D38) } else { (0xF8, 16, 0x1E68) };
    let own = at.checked_sub(first + room as u32 * 0x1C)?;
    let own = if own < 4 { own } else { own.checked_sub(laid).filter(|o| *o < 4)? + 12 };
    scene(game, read).filter(|s| s.1 == room).map(|s| s.0 + live + own)
}

/// Une couche de salle des Metroid de la Game Boy Advance : largeur, hauteur, puis les octets bas et hauts, tassés par répétition.
fn layer(rom: &[u8], mut at: usize) -> Option<(usize, Vec<u8>, Vec<u8>)> {
    let (w, h) = (*rom.get(at)? as usize, *rom.get(at + 1)? as usize);
    at += 2;
    let mut half = || {
        let (wide, mut out) = (*rom.get(at)? != 1, vec![]);
        at += 1;
        loop {
            let n = if wide { at += 2; (*rom.get(at - 2)? as usize) << 8 | *rom.get(at - 1)? as usize } else { at += 1; *rom.get(at - 1)? as usize };
            if n == 0 { break }
            let same = if wide { 0x8000 } else { 0x80 };
            if n & same != 0 { out.resize(out.len() + (n & (same - 1)), *rom.get(at)?); at += 1 } else { out.extend(rom.get(at..at + n)?); at += n }
            if out.len() > w * h { return None }
        }
        (out.len() == w * h).then_some(out)
    };
    let (low, high) = (half()?, half()?);
    Some((w, low, high))
}

/// Metroid Fusion et Zero Mission : les réservoirs sont des cases du décor. `kinds` dit lesquelles.
/// Le drapeau est la zone, la salle et la position, comme le jeu les note quand on les prend.
fn tanks(rom: &[u8], kinds: &[(u8, &'static str, bool)], places: &[&str]) -> Option<(Vec<String>, Found, Vec<(u16, usize)>)> {
    const ROOM: usize = 0x3C;
    let point = |a: usize| word(rom, a).and_then(|v| (v as usize).checked_sub(0x0800_0000)).filter(|v| *v < rom.len());
    let room = |a: usize| (2..7).all(|k| point(a + k * 4).is_some());
    // Les fiches de toutes les salles se suivent ; une petite liste dit où commence chaque zone.
    let all = (0x300000..0x440000).step_by(4).find(|a| room(*a) && (1..300).step_by(7).all(|k| room(a + k * ROOM)) && (1..300).all(|k| room(a + k * ROOM)))?;
    let areas = (0x700000..rom.len() - 64).step_by(4).find(|a| point(*a) == Some(all) && (1..places.len()).all(|k| point(a + k * 4).is_some_and(|v| v > all && (v - all) % ROOM == 0 && v - all < 500 * ROOM)))?;
    let starts: Vec<usize> = (0..places.len()).filter_map(|k| point(areas + k * 4)).collect();
    // Après la dernière zone jouable, Fusion range ses salles de mise au point.
    let next = point(areas + places.len() * 4).filter(|v| *v > all && (v - all) % ROOM == 0 && v - all < 500 * ROOM);
    let (mut out, mut rooms): (Found, _) = (vec![], vec![]);
    for (area, from) in starts.iter().enumerate() {
        let end = starts.iter().copied().chain(next).filter(|s| s > from).min().unwrap_or(from + 128 * ROOM);
        for (r, at) in (*from..end).step_by(ROOM).enumerate().take_while(|(r, at)| *r < 256 && room(*at)) {
            let code = (area << 8 | r) as u16;
            rooms.push((code, area));
            let (wide, low, high) = layer(rom, point(at + 20)?)?;
            for (i, _) in high.iter().enumerate().filter(|(_, h)| **h == 0) {
                let Some((_, name, hidden)) = kinds.iter().find(|k| k.0 == low[i]) else { continue };
                // Une salle qui change après un combat est là deux fois, avec le même réservoir à la même place.
                let (x, y) = (i % wide, i / wide);
                out.push((code, What::Named(name), (area as u32) << 24 | (r as u32) << 16 | (x as u32) << 8 | y as u32 | if *hidden { HIDDEN } else { 0 }));
            }
        }
    }
    Some((places.iter().map(|p| p.to_string()).collect(), out, rooms))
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

fn word(b: &[u8], a: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(a..a + 4)?.try_into().ok()?)) }

/// Les lieux des Golden Sun et celui de chaque salle.
/// `maps` donne le fichier et la région de chaque salle, `names` leurs noms, `title` le premier de ces noms dans les textes.
fn halls(rom: &[u8], count: usize, maps: usize, names: usize, title: usize) -> Option<(Vec<String>, Vec<(u16, usize)>)> {
    let texts = crate::rpg::branches(rom, title, 128)?;
    let mut places: Vec<String> = vec![];
    let mut rooms = vec![];
    for m in 0..count {
        let area = *rom.get(maps + m * 8 + 2)? as u32;
        // Un nom vaut pour toute la région, ou pour une seule salle ; le dernier qui convient est celui de tout le lieu.
        let fits = |a: &usize| word(rom, *a).is_some_and(|w| w >> 16 & 0x7FFF == 0x7FFF && w & 0xFFFF == if w >> 31 != 0 { m as u32 } else { area });
        let list = (names..names + 1024).step_by(8).take_while(|a| two(rom, *a).is_some_and(|k| k != 0xFFFF));
        let name = list.filter(fits).last().and_then(|a| texts.get(word(rom, a + 4)? as usize)).filter(|n| !n.is_empty())?;
        let place = places.iter().position(|p| p == name).unwrap_or_else(|| { places.push(name.clone()); places.len() - 1 });
        rooms.push((m as u16, place));
    }
    Some((places, rooms))
}

/// Golden Sun : chaque lieu est un petit programme, et ses trésors y sont en fiches de trois mots. `files` est la liste des fichiers.
fn golden(rom: &[u8], files: usize, maps: usize, names: usize, title: usize) -> Option<(Vec<String>, Found, Vec<(u16, usize)>)> {
    const MAPS: usize = 190;
    let (places, rooms) = halls(rom, MAPS, maps, names, title)?;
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

/// L'Âge Perdu : une seule table, à `list`. Un mot annonce la salle, puis viennent ses trésors : genre, rang, drapeau, contenu.
fn lost_age(rom: &[u8], list: usize, maps: usize, names: usize, title: usize) -> Option<(Vec<String>, Found, Vec<(u16, usize)>)> {
    let (places, rooms) = halls(rom, 320, maps, names, title)?;
    let (mut out, mut at, mut room) = (vec![], list, 0);
    while let (Some(kind), Some(rank)) = (two(rom, at), two(rom, at + 2)) {
        if rank == 0xFFFF {
            if kind >> 12 != 4 { break }
            (room, at) = ((kind & 0x1FF) as u16, at + 4);
            continue;
        }
        let (flag, what) = (two(rom, at + 4)? as u32, two(rom, at + 6)?);
        at += 8;
        if kind == 0 { break }
        // Le reste : pièges, Djinns et tablettes, qui ne se ramassent pas.
        let hidden = match kind { 0x80 | 0x83 | 0x85 => 0, 2 | 3 | 8 | 13 => HIDDEN, _ => continue };
        if what == 0 { continue }
        out.push((room, if what & 0x8000 != 0 { What::Gold(what as u32 & 0xFFF) } else { What::Item(what) }, flag | hidden));
    }
    Some((places, out, rooms))
}

/// Final Fantasy VII : chaque décor a son petit programme, qui donne l'objet puis coche une case de la partie.
/// La liste vient de là : décor, case, objet ; `m` devant une matéria. Final Fantasy IX fait pareil :
/// `+` devant un bonus de Symphony of the Night ;
/// `g` devant des gils, `c` devant une carte à jouer. Final Fantasy VIII : `s` devant un point de magie (+64 s'il se recharge).
fn listed(book: &str) -> Option<Found> {
    let all = PLACES.split("= ").find(|b| b.lines().next() == Some(book))?;
    all.lines().skip(1).flat_map(|l| l.split(' ')).map(|t| {
        let mut p = t.split(':');
        let (room, flag, what) = (p.next()?.parse().ok()?, u32::from_str_radix(p.next()?, 16).ok()?, p.next()?);
        let n = |t: &str| t.parse::<usize>().ok();
        Some((room, match what.split_at(1) {
            ("m", m) => What::Item(320 + n(m)?),
            ("g", g) => What::Gold(n(g)? as u32),
            ("s", s) => What::Point(MAGIC.split(' ').nth((n(s)? & 63).checked_sub(1)?)?, n(s)? & 64 != 0),
            ("c", _) => What::Named("carte à jouer"),
            ("+", n) => What::Named(if n == "1" { "Vie max +5" } else { "Cœurs max +5" }),
            _ => What::Item(n(what)?),
        }, flag))
    }).collect()
}

impl Hoard {
    pub fn new(system: &str, rom: &[u8], file: crate::shelf_disc::File) -> Option<Self> {
        let named = |at: usize, name: &[u8]| rom.get(at..).is_some_and(|r| r.starts_with(name));
        let sun = match system {
            "gba" if named(0xA0, b"GOLDEN_SUN_AAGSF") => golden(rom, 0x321800, 0xA4300, 0xA2F30, 3039),
            "gba" if named(0xA0, b"Golden_Sun_AAGSE") => golden(rom, 0x320000, 0x9F1A8, 0x9DDD8, 2459),
            "gba" if named(0xA0, b"GOLDEN_SUN_BAGFF") => lost_age(rom, 0xF71F8, 0xF679C, 0xF4498, 4133),
            "gba" if named(0xA0, b"GOLDEN_SUN_BAGFE") => lost_age(rom, 0xF2204, 0xF17A8, 0xEF4A4, 3672),
            _ => None,
        };
        if let Some((places, list, rooms)) = sun {
            let mut all = Self::build(places, rooms, list, if named(0xA0, b"GOLDEN_SUN_B") { 0x2000420 } else { 0x2000400 }, 0x2000040)?;
            // Plusieurs salles partagent la même fiche de trésors.
            all.exact = false;
            return Some(all);
        }
        if system == "snes" && named(0x7FC0, b"Super Metroid") {
            let (places, list, rooms) = super_metroid(rom)?;
            return Self::build(places, rooms, list, 0x7E079B, 0x7ED870);
        }
        if system == "gba" && named(0xA0, b"CASTLEVANIA2A2C") {
            let (list, rooms) = castle(rom, 12, 0x14, sorrow)?;
            return Self::build(SORROW.map(String::from).to_vec(), rooms, list, SORROW_ROOM, 0x2000360);
        }
        if system == "gba" && named(0xA0, b"CASTLEVANIA1ACH") {
            let (list, rooms) = castle(rom, 20, 0x18, dissonance)?;
            let places = (0..20).map(|k| format!("{}, château {}", DISSONANCE[k / 2], ["A", "B"][k % 2])).collect();
            return Self::build(places, rooms, list, DISSONANCE_ROOM, 0x2000330);
        }
        if system == "gba" && named(0xA0, b"DRACULA AGB1AAM") {
            let (list, rooms) = moon(rom)?;
            return Self::build(MOON.map(String::from).to_vec(), rooms, list, MOON_ROOM, 0x2025374);
        }
        let first = match system {
            "snes" if named(0x7FC0, b"Breath of Fire  ") => Some(0),
            "gba" if named(0xA0, b"BOF1\0") => Some(1),
            "gba" if named(0xA0, b"BOF EUR\0") => Some(2),
            _ => None,
        };
        if let Some(k) = first {
            let (places, rooms, list) = drogen_one(rom)?;
            return Self::build(places, rooms, list, DROGEN[k].0, DROGEN[k].1);
        }
        if system == "snes" && named(0xFFC0, b"TERRANIGMA ") {
            let (places, rooms, list) = terra(rom)?;
            return Self::build(places, rooms, list, TERRA_ROOM, 0x7E0760);
        }
        if system == "snes" && named(0xFFC0, b"BREATH OF FIRE 2") {
            let (places, rooms, list) = drogen_two(rom)?;
            return Self::build(places, rooms, list, BREATH_ROOM, 0x7E5630);
        }
        if system == "gba" && named(0xA0, b"BOF2\0\0\0\0\0\0\0\0AB2") {
            let (places, rooms, list) = drogen_two(rom)?;
            return Self::build(places, rooms, list, 0x3001220, 0x2006E14);
        }
        if system == "gbc" && named(0x181E43, b"\x1C\x37\x2C\x26\x2E\x51\xF0") {
            let (places, rooms, list) = lorik(rom)?;
            return Self::build(places, rooms, list, LORIK_ROOM, 0xCBBB);
        }
        if system == "gb" && named(0x14748, b"\xEC\x95\x98\x97\x90") {
            let (places, rooms, list) = tower(rom)?;
            return Self::build(places, rooms, list, TOWER_ROOM, 0xCCA5);
        }
        if system == "gb" && named(0x3B0FB, b"\xA1\xBB\xE5\xE2\xE1\xED\xD8") {
            let (places, rooms, list) = talon(rom)?;
            return Self::build(places, rooms, list, TALON_ROOM, 0xC780);
        }
        if system == "gb" && named(0x3E648, b"\xA7\xC5\xE2\xE1\xDA") {
            let (places, rooms, list) = isis(rom)?;
            return Self::build(places, rooms, list, MAGI_ROOM, 0xC306);
        }
        if system == "sms" && named(0x7DAB, b"WOODCANESHT. SWD") {
            let (places, rooms, list) = algol(rom)?;
            return Self::build(places, rooms, list, ALGOL_ROOM, 0xC500);
        }
        if system == "nes" && named(0xAD01, b"\x27\x23\x1A\x1C\x0F\x1D\x1D\xFF") {
            let (places, rooms, list) = aliahan(rom)?;
            return Self::build(places, rooms, list, ALIAHAN_ROOM, 0x608E);
        }
        if system == "nes" && named(0x7FFE0, b"DRAGON QUEST IV") {
            let (places, rooms, list) = zenithia(rom)?;
            return Self::build(places, rooms, list, ZENITHIA_ROOM, 0x625D);
        }
        if system == "snes" && named(0x7FC0, b"SUPER MARIO RPG") {
            let (places, rooms, list, twins) = stars(rom)?;
            return Some(Self { twins, ..Self::build(places, rooms, list, STARS_ROOM, 0x403D80)? });
        }
        if system == "snes" && named(0xFFC0, b"Secret of MANA") {
            let (places, rooms, list) = mana(rom)?;
            return Self::build(places, rooms, list, MANA_ROOM, 0x7ECF00);
        }
        if system == "snes" && named(0xFFC0, b"SECRET OF EVERMORE") {
            let (places, rooms, list) = evermore(rom)?;
            return Self::build(places, rooms, list, EVER_ROOM, 0x7E2258);
        }
        if system == "snes" && named(0xFFC0, b"ILLUSION OF ") {
            let (places, rooms, list) = gaia(rom)?;
            return Self::build(places, rooms, list, GAIA_ROOM, 0x7E0A40);
        }
        if system == "snes" && (named(0x7FC0, b"Lufia II") || named(0x7FC0, b"LUFIA II ")) {
            let (places, rooms, list) = lufia2(rom)?;
            return Self::build(places, rooms, list, LUFIA_ROOM, 0x7E093B);
        }
        // Zone et salle, liste de ce qui est pris, cases du décor, zones.
        let suit = match system {
            "gba" if named(0xA0, b"ZEROMISSION") => Some((0x3000054, 0x2036C00, &[
                (0x5C, "Réservoir d'énergie", false), (0x5D, "Missiles", false), (0x5E, "Super missiles", false), (0x5F, "Super bombes", false),
                (0x6C, "Réservoir d'énergie", true), (0x6D, "Missiles", true), (0x6E, "Super missiles", true), (0x6F, "Super bombes", true),
            ][..], ["Brinstar", "Kraid", "Norfair", "Ridley", "Tourian", "Crateria", "Chozodia"])),
            "gba" if named(0xA0, b"METROID4") => Some((0x300002C, 0x2037200, &[
                (0x62, "Missiles", false), (0x63, "Réservoir d'énergie", false), (0x64, "Missiles", true), (0x65, "Réservoir d'énergie", true),
                (0x66, "Missiles", false), (0x67, "Réservoir d'énergie", false), (0x68, "Super bombes", false), (0x69, "Super bombes", true), (0x6A, "Super bombes", false),
            ][..], ["Pont principal", "Secteur 1 (SRX)", "Secteur 2 (TRO)", "Secteur 3 (PYR)", "Secteur 4 (AQA)", "Secteur 5 (ARC)", "Secteur 6 (NOC)"])),
            _ => None,
        };
        if let Some((here, taken, kinds, names)) = suit {
            let (places, mut list, rooms) = tanks(rom, kinds, &names)?;
            // Norfair garde deux fois la même salle dans Zero Mission.
            if here == 0x3000054 { list.retain(|c| c.0 != 0x200 | 46) }
            let mut all = Self::build(places, rooms, list, here, taken)?;
            all.log = Some((here, taken));
            return Some(all);
        }
        let (book, list, room, opened) = match system {
            "psx" if crate::shelf_disc::serial(file).starts_with(b"SCUS_941.6") => ("ff7", listed("ff7 objets")?, FF7_ROOM, 0x9C6E4),
            "psx" if [&b"SLUS_012.51"[..], b"SLUS_012.95", b"SLUS_012.96", b"SLUS_012.97"].contains(&&crate::shelf_disc::serial(file)[..]) => ("ff9", listed("ff9 objets")?, FF9_ROOM, FF9_FLAGS),
            "psx" if [&b"SLUS_008.92"[..], b"SLUS_009.08", b"SLUS_009.09", b"SLUS_009.10"].contains(&&crate::shelf_disc::serial(file)[..]) => ("ff8", listed("ff8 objets")?, FF8_ROOM, FF8_POINTS),
            "psx" if crate::shelf_disc::serial(file).starts_with(b"SLUS_000.67") => ("sotn", listed("sotn objets")?, SYMPHONY_ROOM, 0x3BEEC),
            "n64" if named(0x20, b"PAPER MARIO") => { let (here, save) = PAPER[usize::from(rom.get(0x3E) == Some(&b'E'))]; ("paper", told("paper objets")?, here, save) }
            // Master Quest, sorti plus tard sur GameCube, range d'autres coffres sous le même nom.
            "n64" if named(0x20, b"THE LEGEND OF ZELDA") && rom.get(0x7000..0x8000).is_some_and(|r| r.windows(11).any(|w| w == b"zelda@srd44")) => ("ocarina", told("ocarina objets")?, OCARINA, OCARINA),
            "n64" if named(0x20, b"ZELDA MAJORA'S MASK") && matches!(rom[0x3E], b'P' | b'E') => ("majora", told("majora objets")?, MAJORA, MAJORA),
            "snes" if named(0xFFC0, b"FINAL FANTASY 3") => ("ff6", ff6(rom, 0x2D82F4, 0x2D8634)?, 0x7E1F64, 0x7E1E40),
            "gba" if named(0xA0, b"GBAZELDA MC\0BZMP") => ("minish", minish(rom)?, MINISH_ROOM, MINISH_SAVE),
            "gba" if named(0xA0, b"FF6ADVANCE") => ("ff6", ff6(rom, 0x62B2BC, 0x62B61C)?, 0x2001F64, 0x2001E40),
            "snes" if named(0x7FC0, b"FINAL FANTASY 2 ") || named(0x7FC0, b"FINAL FANTASY II ") => ("ff4", ff4(rom)?, FF4_ROOM, 0x7E12A0),
            "gba" if named(0xA0, b"FF4ADVANCE\0\0BZ4P") => ("ff4 gba", ff4_gba(rom, 0xE4574, 0xDFB50)?, 0x200D6D0, 0x2006940),
            "gba" if named(0xA0, b"FF4ADVANCE\0\0BZ4E") => ("ff4 gba", ff4_gba(rom, 0xE10B4, 0xDC690)?, 0x200E04C, 0x20072C0),
            "gba" if named(0xA0, b"FF5ADVANCE\0\0BZ5P") => ("ff5", ff5(rom)?, 0x200E062, 0x200DF1C),
            "gba" if named(0xA0, b"FF5ADVANCE\0\0BZ5E") => ("ff5", ff5(rom)?, 0x200E2AE, 0x200E168),
            "snes" if named(0x275878, b"\x64\x86\x89\x8D\x92") => ("ff5", ff5_snes(rom)?, 0x7E0AD6, 0x7E09D4),
            "nes" if named(0x2B9BD, b"\xA0\xB2\xB2\xA7\xA8\xB1") => ("ff1", ff1(rom)?, FF1_ROOM, 0x6200),
            "gba" if named(0xA0, b"FF1&2DAWNOFSBFFP") => ("ff1 gba", dawn(rom, 0x206E38, 0x27AA24)?, 0x2003274, 0x20033C8),
            "gba" if named(0xA0, b"FF1&2DAWNOFSBFFE") => ("ff1 gba", dawn(rom, 0x1E4F40, 0x217FB4)?, 0x2001F20, 0x2002074),
            "snes" if named(0xFFC0, b"EARTH BOUND") => ("earthbound", earthbound(rom)?, BOUND_ROOM, 0x7E9C08),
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
        let mut all = Self::build(places, rooms, list, room, opened)?;
        if room == BOUND_ROOM { (all.music, all.exact) = (rom.get(BOUND_MUSIC..BOUND_MUSIC + 2560)?.to_vec(), false) }
        Some(all)
    }

    fn build(mut places: Vec<String>, rooms: Vec<(u16, usize)>, list: Found, room: u32, opened: u32) -> Option<Self> {
        places.push(ELSEWHERE.into());
        let mut chests: Vec<Chest> = vec![];
        for (room, what, flag) in list {
            // Une salle qui change garde ses coffres : ils ne comptent qu'une fois.
            if chests.iter().any(|c| c.flag == flag) { continue }
            chests.push(Chest { place: rooms.iter().find(|r| r.0 == room).map_or(places.len() - 1, |r| r.1), room, what, flag });
        }
        (!chests.is_empty()).then_some(Self { chests, places, rooms, room, opened, music: vec![], log: None, twins: vec![], exact: true, doors: if room == OCARINA { doors()? } else { vec![] } })
    }

    fn paper(&self) -> bool { PAPER.iter().any(|p| p.0 == self.room) }

    /// La salle en cours ; `u16::MAX` quand on n'est dans aucune.
    fn room(&self, read: Read) -> u16 {
        if self.room == FF4_ROOM {
            // D'abord où l'on est : 3, dans un lieu ; puis le monde, puis la salle.
            if read(FF4_ROOM - 2) != 3 { u16::MAX } else { read(FF4_ROOM) as u16 | ((read(FF4_ROOM - 1) != 0) as u16) << 8 }
        } else if self.room == LORIK_ROOM {
            u16::from_be_bytes([read(LORIK_ROOM), read(LORIK_ROOM + 2)])
        } else if self.room == TOWER_ROOM || self.room == TALON_ROOM {
            read(self.room) as u16
        } else if self.room == MAGI_ROOM {
            u16::from_le_bytes([read(MAGI_ROOM), read(MAGI_ROOM + 1)])
        } else if self.room == ALGOL_ROOM {
            // Dehors, l'étage reste écrit : seul ce que le jeu affiche dit qu'on est dans un donjon.
            if matches!(read(0xC202), 0xA | 0xB) { read(ALGOL_ROOM) as u16 } else { u16::MAX }
        } else if self.room == ALIAHAN_ROOM {
            read(ALIAHAN_ROOM) as u16
        } else if self.room == ZENITHIA_ROOM {
            u16::from_be_bytes([read(ZENITHIA_ROOM), read(ZENITHIA_ROOM + 1)])
        } else if self.room == FF7_ROOM && read(FF7_ROOM - 2) != 1 {
            u16::MAX
        } else if self.room == BOUND_ROOM {
            let (x, y) = (read(BOUND_ROOM + 1) as usize, read(BOUND_ROOM + 5) as usize * 2 + (read(BOUND_ROOM + 4) >> 7) as usize);
            self.music.get(y * 32 + x % 32).map_or(u16::MAX, |m| *m as u16)
        } else if let Some((here, _)) = self.log {
            (read(here) as u16) << 8 | read(here + 1) as u16
        } else if self.room == MOON_ROOM {
            (read(MOON_ROOM) as u16) << 8 | read(MOON_ROOM + 1) as u16
        } else if self.room == OCARINA {
            let door = u16::from_be_bytes([read(OCARINA + 2), read(OCARINA + 3)]);
            self.doors.iter().rev().find(|d| d.0 <= door).map_or(u16::MAX, |d| d.1)
        } else if self.room == MAJORA {
            scene(MAJORA, read).map_or(u16::MAX, |s| s.1)
        } else if self.paper() {
            (read(self.room + 1) as u16) << 8 | read(self.room + 7) as u16
        } else if self.room == SYMPHONY_ROOM {
            (read(SYMPHONY_STAGE) as u16 & 0x20) << 7 | (read(SYMPHONY_ROOM + 4) as u16 & 63) << 6 | read(SYMPHONY_ROOM) as u16 & 63
        } else if [SORROW_ROOM, DISSONANCE_ROOM].contains(&self.room) {
            let at = u32::from_le_bytes([0, 1, 2, 3].map(|k| read(self.room + k)));
            if at >> 24 == 8 { (at >> 2) as u16 } else { u16::MAX }
        } else if self.room == MINISH_ROOM {
            (read(MINISH_ROOM) as u16) << 6 | read(MINISH_ROOM + 1) as u16 & 63
        } else if self.room == FF1_ROOM {
            // Dehors, le numéro du dernier lieu reste là.
            if read(0x2D) & 1 == 0 { u16::MAX } else { read(FF1_ROOM) as u16 }
        } else if self.opened == ZELDA_SAVE && read(0x7E001B) == 0 {
            // Dehors, le jeu garde le numéro de la dernière salle.
            u16::MAX
        } else { (read(self.room) as u16 | (read(self.room + 1) as u16) << 8) & match self.rooms.iter().map(|r| r.0).max() { Some(0x400..) => 0xFFFF, Some(0x200..) => 0x3FF, _ => 0x1FF } }
    }

    /// Le nom du lieu où l'on est.
    pub fn place(&self, read: Read) -> Option<&str> {
        let room = self.room(read);
        self.rooms.iter().find(|r| r.0 == room).map(|r| &self.places[r.1][..]).filter(|n| *n != ELSEWHERE)
    }

    /// Lieu par lieu, celui où l'on est en premier.
    pub fn zones(&self, rpg: Option<&Rpg>, read: Read) -> Vec<Zone> {
        // Deux jeux sur une cartouche : la liste est celle du premier.
        if rpg.is_some_and(|r| r.second_runs(read)) { return vec![] }
        // Le prologue de Symphony of the Night se joue avec Richter et toutes ses reliques : rien à ramasser.
        if self.room == SYMPHONY_ROOM && read(SYMPHONY_STAGE) == 0x1F { return vec![] }
        let room = self.room(read);
        let here = self.rooms.iter().find(|r| r.0 == room).map(|r| r.1);
        let mut out: Vec<(usize, Zone)> = self.places.iter().enumerate().map(|(i, n)| (i, Zone { name: n.to_string(), here: here == Some(i), things: vec![] })).collect();
        // Les Metroid de la Game Boy Advance notent chaque prise : salle, sorte, position. Fusion laisse deux places à sa première zone.
        let taken = |flag: u32| self.log.is_some_and(|(_, list)| {
            let [area, room, x, y] = flag.to_be_bytes();
            let (block, most) = match (self.room == 0x300002C, area) { (true, 0) => (0, 128), (true, a) => (a as u32 + 1, 64), (_, a) => (a as u32, 64) };
            (0..most).map(|k| list + block * 256 + k * 4).take_while(|a| read(*a) != 0xFF).any(|a| {
                let same = read(a) == room || (self.room, area, room, read(a)) == (0x3000054, 2, 42, 46);
                same && [(x, y), (y, x)].contains(&(read(a + 2), read(a + 3)))
            })
        });
        for c in &self.chests {
            // Aria of Sorrow note ici le mode de jeu.
            if c.flag & HARD != 0 && self.room == SORROW_ROOM && read(0x20000A1) & 0xF0 == 0 { continue }
            let hard = if self.room == SORROW_ROOM { HARD } else { 0 };
            let (flag, hidden) = (c.flag & !(HIDDEN | TRAP | hard), c.flag & HIDDEN != 0);
            let open = if self.log.is_some() { taken(flag) } else if self.room == STARS_ROOM {
                self.twins.iter().find(|t| t[0] == flag).map_or(&[flag][..], |t| t).iter().any(|n| read(self.opened + n / 8) >> (n % 8) & 1 == 0)
            } else if self.room == MANA_ROOM { read(self.opened + (flag >> 8)) as u32 > flag & 15 } else if let Some(at) = [OCARINA, MAJORA].contains(&self.room).then(|| hyrule(self.room, room, flag / 8, read)).flatten() {
                read(at) >> (flag % 8) & 1 != 0
            } else { read(self.opened + flag / 8 ^ if self.paper() { 3 } else { 0 }) >> (flag % 8) & 1 != 0 };
            // La clé et la boussole de Phantasy Star sont fermées tant que l'histoire n'en parle pas : prises, elles sont dans le sac.
            let open = open && !(self.room == ALGOL_ROOM && matches!(c.what, What::Item(i @ (0x2D | 0x35)) if !(0..32).any(|k| read(0xC4C0 + k) as usize == i)));
            let near = self.exact && !open && c.room == room;
            let name = match c.what { What::Item(i) => rpg.map_or(String::new(), |r| r.name(i, read).to_string()), What::Gold(1) => "1 pièce".into(), What::Gold(n) => format!("{n} pièces"), What::Foe => "Monstre".into(), What::Spell => "Magie".into(), What::Named(n) | What::Proper(n) | What::Point(n, _) => n.into() };
            if name.is_empty() { continue }
            let note = if let What::Point(_, again) = c.what {
                match (open, again) { (true, true) => "vide, se recharge", (true, false) => "vide", (false, true) => "se recharge", _ => "une seule fois" }
            } else if near {
                if hidden { "caché dans cette salle" } else { "dans cette salle" }
            } else if hidden { "objet caché" } else if c.flag & TRAP != 0 { "coffre piégé" } else if [FF7_ROOM, FF9_ROOM, 0x7E079B, SORROW_ROOM, DISSONANCE_ROOM, MOON_ROOM, SYMPHONY_ROOM].contains(&self.room) || self.paper() || self.log.is_some() { "à ramasser" } else if self.room == BOUND_ROOM { "cadeau" } else { "coffre" };
            out[c.place].1.things.push(Thing { note: note.into(), quoted: matches!(c.what, What::Item(_) | What::Proper(_) | What::Point(..)), ..Thing::found(&name, open) });
        }
        // Ce qui est tout près d'abord.
        for z in &mut out { z.1.things.sort_by_key(|t| !t.note.ends_with("dans cette salle")) }
        out.retain(|z| !z.1.things.is_empty());
        out.sort_by_key(|(i, z)| (!z.here, z.things.iter().all(|t| t.have), *i));
        out.into_iter().map(|z| z.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque objet de Final Fantasy VII et IX est dans un décor qui a un nom, et n'a qu'une case.
    #[test]
    fn every_listed_pickup_has_a_place() {
        for (serial, count, start, there, room) in [("SCUS_941.63", 297, 2, 116, FF7_ROOM), ("SLUS_012.51", 357, 0, 50, FF9_ROOM), ("SLUS_008.92", 100, 2, 145, FF8_ROOM), ("SLUS_000.67", 370, 9, 38 << 6 | 2, SYMPHONY_ROOM)] {
            let cnf = format!("BOOT = cdrom:\\{serial};1").into_bytes();
            let h = Hoard::new("psx", &[], &|n| (n == "SYSTEM.CNF").then(|| cnf.clone())).unwrap();
            assert_eq!((h.chests.len(), h.room), (count, room));
            assert!(h.chests.iter().all(|c| c.place < h.places.len() - 1 && ((c.flag & !HIDDEN) / 8 < 0x10F4 || room == SYMPHONY_ROOM)));
            let place = h.rooms.iter().find(|r| r.0 == there).unwrap().1;
            assert!(h.chests.iter().filter(|c| c.place == place).count() >= start.max(2));
        }
    }

    #[test]
    fn paper_mario_is_read_in_both_editions() {
        for (land, (room, save)) in [(b'P', PAPER[0]), (b'E', PAPER[1])] {
            let mut rom = vec![0; 0x40];
            rom[0x20..0x2B].copy_from_slice(b"PAPER MARIO");
            rom[0x3E] = land;
            let h = Hoard::new("n64", &rom, &|_| None).unwrap();
            assert!(h.chests.len() == 287 && h.chests.iter().all(|c| c.place < h.places.len() - 1));
            // Toad Ville, la place du château : la case 301 est le bit 13 du dixième mot, rangé à l'envers.
            let zones = h.zones(None, &|a| if a == room + 1 || a == room + 7 { 1 } else if a == save + 38 { 0x20 } else { 0 });
            assert!(zones[0].here && zones[0].name == "Toad Ville");
            assert_eq!(zones.iter().flat_map(|z| &z.things).filter(|t| t.have).count(), 1);
        }
    }

    #[test]
    fn ocarina_sees_a_chest_opened_in_the_room() {
        let mut rom = vec![0; 0x8000];
        rom[0x20..0x33].copy_from_slice(b"THE LEGEND OF ZELDA");
        assert!(Hoard::new("n64", &rom, &|_| None).is_none());
        rom[0x7920..0x792B].copy_from_slice(b"zelda@srd44");
        let h = Hoard::new("n64", &rom, &|_| None).unwrap();
        assert!(h.chests.len() == 276 && h.chests.iter().all(|c| c.place < h.places.len() - 1));
        // La maison de Mido, porte 0x433 : le coffre 1 vient d'être ouvert, la partie ne le sait pas encore.
        let play = OCARINA + HYRULE[0];
        let read = |a: u32| match a - OCARINA { 2 => 4, 3 => 0x33, _ if a == play => 0x80, _ if a == play + 0xA5 => 0x28, _ if a == play + 0x1D3B => 2, _ => 0 };
        let zones = h.zones(None, &read);
        assert!(zones[0].here && zones[0].name == "Forêt Kokiri");
        let open: Vec<&str> = zones.iter().flat_map(|z| &z.things).filter(|t| t.have).map(|t| &t.name[..]).collect();
        assert_eq!(open, ["5 rubis"]);
    }

    #[test]
    fn majora_keeps_one_list_for_both_seasons() {
        let mut rom = vec![0; 0x40];
        rom[0x20..0x33].copy_from_slice(b"ZELDA MAJORA'S MASK");
        rom[0x3E] = b'P';
        let h = Hoard::new("n64", &rom, &|_| None).unwrap();
        assert!(h.chests.len() == 133 && h.chests.iter().all(|c| c.place < h.places.len() - 1));
        let open = |place: u8, at: u32, v: u8| {
            let play = MAJORA + TERMINA[1];
            let read = move |a: u32| match a { _ if a == play => 0x80, _ if a == play + 0xA5 => place, _ if a == at => v, _ => 0 };
            let z = h.zones(None, &read);
            (z[0].name.clone(), z[0].here, z.iter().flat_map(|z| &z.things).filter(|t| t.have).map(|t| t.name.clone()).collect::<Vec<_>>())
        };
        // Le coffre 0 du sud de Bourg-Clocher, ouvert à l'instant puis vu de la plaine.
        assert_eq!(open(0x6F, MAJORA + TERMINA[1] + 0x1E6B, 1), ("Bourg-Clocher".into(), true, vec!["20 rubis".into()]));
        assert_eq!(open(0x2D, MAJORA + 0xF8 + 0x6F * 0x1C + 3, 1), ("Plaine Termina".into(), true, vec!["20 rubis".into()]));
        // Le quart de cœur du village Goron, au printemps.
        assert_eq!(open(0x48, MAJORA + TERMINA[1] + 0x1E74, 0x40), ("Village Goron et cimetière".into(), true, vec!["Quart de cœur".into()]));
    }

    /// Vraies cartouches : `BEASTS` dit où elles sont.
    #[test]
    #[ignore]
    fn finds_every_chest() {
        let dir = std::env::var("BEASTS").unwrap();
        for (file, n) in [("gb.ffl3", 128), ("gb.ffl1", 44), ("gb.ffl2", 100), ("sms.ps1", 90), ("gbc.dw3", 300), ("nes.dw3", 150), ("nes.dw4", 140), ("snes.smrpg", 142), ("snes.somfr", 32), ("snes.somus", 32), ("snes.soef", 824), ("snes.soe", 824), ("snes.iotfr", 147), ("snes.iogus", 147), ("gba.b2a", 176), ("gba.b2x", 176), ("snes.terrafr", 83), ("snes.terraeu", 83), ("snes.bof1", 335), ("gba.b1us", 335), ("gba.b1eu", 335), ("snes.bof2e", 176), ("snes.bof2u", 176), ("snes.lufia2e", 171), ("snes.lufia2u", 171), ("gba.u_CVcircle", 123), ("gba.aosa", 115), ("gba.hoda", 145), ("snes.sm", 100), ("gba.fusion", 100), ("gba.zm", 86), ("snes.ff6", 240), ("gba.ff4e", 500), ("gba.ff4a", 500), ("gba.ff6a", 240), ("gba.ff6e", 240), ("gba.ff5", 330), ("snes.ff5", 240), ("gba.ff12", 230), ("gba.ff12us", 230), ("nes.ff1", 241), ("gba.gs", 139), ("gba.zmc", 190), ("gba.gsf", 139), ("gba.gs2", 260), ("gba.gs2f", 260), ("snes.z3", 168), ("snes.ct", 230), ("snes.eb", 170), ("snes.ff4", 390), ("snes.ff4m", 390)] {
            let mut rom = std::fs::read(format!("{dir}/{file}")).unwrap();
            if file.starts_with("nes.") && rom.len() % 1024 == 16 { rom.drain(..16); }
            let system = file.split('.').next().unwrap();
            let h = Hoard::new(system, &rom, &|_| None).unwrap();
            let rpg = Rpg::new(system, &rom, &|_| None);
            // Rien d'ouvert, puis tout.
            // Super Mario RPG éteint un bit au lieu de l'allumer.
            let (none, full) = if h.room == STARS_ROOM { (0xFF, 0) } else { (0, 0xFF) };
            let zones = h.zones(rpg.as_ref(), &|_| none);
            let all: usize = zones.iter().map(|z| z.things.len()).sum();
            println!("{file} : {all} coffres, {} lieux", zones.len());
            for z in &zones { println!("  {} : {}", z.name, z.things.iter().map(|t| &t.name[..]).collect::<Vec<_>>().join(", ")); }
            assert!(all >= n && zones.iter().flat_map(|z| &z.things).all(|t| !t.have));
            // Les Metroid écrivent une liste : une fiche de quatre octets par prise.
            let mut told = std::collections::HashMap::new();
            if let Some((_, list)) = h.log {
                let mut counts = [0; 8];
                for c in &h.chests {
                    let [area, room, x, y] = (c.flag & !HIDDEN).to_be_bytes();
                    let block = if h.room == 0x300002C && area > 0 { area as u32 + 1 } else { area as u32 };
                    for (k, v) in [room, 1, x, y].into_iter().enumerate() { told.insert(list + block * 256 + counts[area as usize] * 4 + k as u32, v); }
                    counts[area as usize] += 1;
                }
            }
            // Phantasy Star : la clé et la boussole ne comptent comme prises qu'une fois dans le sac.
            if h.room == ALGOL_ROOM { told.extend([(0xC4C0, 0x2D), (0xC4C1, 0x35)]) }
            assert!(h.zones(rpg.as_ref(), &|a| *told.get(&a).unwrap_or(&full)).iter().flat_map(|z| &z.things).all(|t| t.have));
        }
    }
}
