//! Carte de région des jeux Pokémon, dessinée depuis la cartouche.
//! Sur console il faut ouvrir la Carte ou le Pokématos pour la voir.

use crate::{Gb, Picture, World};
use std::sync::Arc;

type Spots = Vec<(String, [f32; 2])>;

/// Ne garde que ce rectangle de l'image.
fn crop(p: Picture, x: usize, y: usize, w: usize, h: usize) -> Picture {
    let rgba = (y..y + h).flat_map(|l| p.rgba[(l * p.width + x) * 4..][..w * 4].iter().copied()).collect();
    Picture { width: w, height: h, rgba }
}
fn build(width: usize, height: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Picture {
    let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
    Picture { width, height, rgba }
}

// --- Première génération ---

/// Banque commune, tracé compressé et cases.
pub fn first(gb: Gb, bank: u8, mut at: u16, tiles: (u8, u16)) -> Option<Picture> {
    let mut cells = vec![];
    while cells.len() < 360 {
        let c = gb.rom(bank, at);
        at = at.wrapping_add(1);
        if c & 15 == 0 {
            return None;
        }
        cells.extend(std::iter::repeat_n(c >> 4, c as usize & 15));
    }
    // Le jeu n'a que des gris : chemins, mer, terre et contours.
    const INK: [[u8; 4]; 4] = [[244, 236, 204, 255], [104, 160, 232, 255], [112, 184, 96, 255], [40, 48, 56, 255]];
    let p = build(160, 144, |x, y| INK[gb_pixel(&|i| gb.rom(tiles.0, tiles.1 + i), cells[y / 8 * 20 + x / 8], x % 8, y % 8)]);
    // La première ligne attend le nom du lieu.
    Some(crop(p, 0, 8, 160, 136))
}
/// Centre d'une case, d'après l'octet où le jeu range colonne et ligne.
pub fn first_at(c: u8) -> [f32; 2] {
    [(c & 15) as f32 * 8.0 + 20.0, (c >> 4) as f32 * 8.0 + 4.0]
}
fn gb_pixel(read: &dyn Fn(u16) -> u8, tile: u8, x: usize, y: usize) -> usize {
    let at = tile as u16 * 16 + y as u16 * 2;
    let bit = |b: u8| (b >> (7 - x) & 1) as usize;
    bit(read(at)) | bit(read(at + 1)) << 1
}

// --- Seconde génération ---

/// Tracé, palette de chaque case, couleurs, puis cases déjà dépliées.
pub fn second(gb: Gb, map: (u8, u16), shades: (u8, u16), colors: (u8, u16), tiles: &[u8]) -> Option<Picture> {
    if tiles.len() < 48 * 16 {
        return None;
    }
    let p = build(160, 144, |x, y| {
        let c = gb.rom(map.0, map.1 + (y / 8 * 20 + x / 8) as u16);
        let n = (c & 0x3F).min(47);
        let shade = gb.rom(shades.0, shades.1 + n as u16 / 2) >> (n % 2 * 4) & 7;
        let (px, py) = (if c & 0x40 != 0 { 7 - x % 8 } else { x % 8 }, if c & 0x80 != 0 { 7 - y % 8 } else { y % 8 });
        let ink = gb_pixel(&|i| tiles[i as usize], n, px, py) as u16;
        crate::rgb15(gb.rom16(colors.0, colors.1 + shade as u16 * 8 + ink * 2))
    });
    // Sans le cadre.
    Some(crop(p, 8, 8, 144, 128))
}
pub fn second_at(x: u8, y: u8) -> [f32; 2] {
    [x as f32 - 16.0, y as f32 - 24.0]
}

// --- Troisième génération ---

/// Une carte de la cartouche : titre, image, lieux nommés.
pub struct Region { pub title: &'static str, pub image: Arc<Picture>, pub spots: Arc<Spots> }

pub struct Third {
    pub regions: Vec<Region>,
    /// Pour chaque lieu, sa carte et son centre.
    places: Vec<Option<(usize, [f32; 2])>>,
}

/// Numéro de la première section de Kanto.
const KANTO: usize = 0x58;
/// Lieux que le jeu dessine à part, sans donner leur case : grottes, bâtiments.
const INSIDE: [(u8, (u16, u16)); 14] = [
    (0x7E, (4, 6)), (0x7F, (8, 3)), (0x80, (14, 9)), (0x84, (2, 4)), (0x85, (11, 6)), (0x86, (14, 6)), (0x87, (4, 14)),
    (0x88, (12, 12)), (0x89, (2, 3)), (0x8A, (18, 3)), (0x8C, (18, 6)), (0x8D, (14, 3)), (0x8E, (18, 4)), (0xAF, (2, 3)),
];

impl Third {
    /// Position du lieu : sa carte, et son centre dans l'image.
    pub fn at(&self, section: u8) -> Option<(usize, [f32; 2])> {
        *self.places.get(section as usize)?
    }

    pub fn new(rom: &[u8], hoenn: bool, unpack: impl Fn(usize) -> Option<Vec<u8>>, name: impl Fn(u8) -> String, places: usize) -> Option<Self> {
        let half = |a: usize| rom.get(a..a + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let head = |h: [u8; 4]| (0..rom.len() - 4).step_by(4).filter(move |a| rom[*a..].starts_with(&h));
        let color = |a: usize| crate::rgb15(half(a));
        let (mut regions, mut found) = (vec![], vec![None; 256]);
        if hoenn {
            // Cases en 256 couleurs, suivies de leur tracé ; les couleurs sont juste avant.
            let (gfx, tiles, cells) = head([0x10, 0x40, 0x3A, 0]).find_map(|a| {
                let map = (a + 4..a + 0x2000).step_by(4).find(|m| rom.get(*m..*m + 4) == Some(&[0x10, 0, 0x10, 0]))?;
                Some((a, unpack(a)?, unpack(map).filter(|m| m.len() == 0x1000)?))
            })?;
            let p = build(240, 160, |x, y| {
                let c = tiles.get(cells[y / 8 * 64 + x / 8] as usize * 64 + y % 8 * 8 + x % 8).copied().unwrap_or(0) as usize;
                if (0x70..0x90).contains(&c) { color(gfx - 0x40 + (c - 0x70) * 2) } else { [104, 160, 232, 255] }
            });
            for (id, spot) in found.iter_mut().enumerate().take(KANTO) {
                let e = rom.get(places + id * 8..places + id * 8 + 4)?;
                // Coin, puis taille en cases.
                if e[2] > 0 && e[3] > 0 && e[0] < 28 && e[1] < 16 && (e[0], e[1]) != (0, 0) {
                    *spot = Some((0, [(e[0] as f32 + 1.0 + e[2] as f32 / 2.0) * 8.0, (e[1] as f32 + 2.0 + e[3] as f32 / 2.0) * 8.0]));
                }
            }
            regions.push(("Hoenn", p));
        } else {
            let gfx = head([0x10, 0, 0x28, 0]).find(|a| rom.get(a + 0x1280..a + 0x1284) == Some(&[0x10, 0xB0, 4, 0]))?;
            let tiles = unpack(gfx)?;
            for (title, off) in [("Kanto", 0x1280), ("Îles 1, 2 et 3", 0x14E0), ("Îles 4 et 5", 0x15F0), ("Îles 6 et 7", 0x16D4)] {
                let cells = unpack(gfx + off).filter(|c| c.len() == 0x4B0)?;
                let pixel = |x: usize, y: usize| {
                    let i = (y / 8 * 30 + x / 8) * 2;
                    let e = u16::from_le_bytes([cells[i], cells[i + 1]]) as usize;
                    let (px, py) = (if e & 0x400 != 0 { 7 - x % 8 } else { x % 8 }, if e & 0x800 != 0 { 7 - y % 8 } else { y % 8 });
                    let c = tiles.get((e & 1023) * 32 + py * 4 + px / 2).map_or(0, |b| b >> (px % 2 * 4) & 15) as usize;
                    color(gfx - 0x340 + ((e >> 12) * 16 + c) * 2)
                };
                // Le bouton du coin n'a pas de sens ici : la mer passe par-dessus.
                let p = build(240, 160, |x, y| if (196..212).contains(&x) && (131..149).contains(&y) { pixel(26, y) } else { pixel(x, y) });
                regions.push((title, crop(p, 24, 16, 192, 144)));
            }
            // Bourg Palette, Jadielle, Argenta… puis la taille des mêmes lieux.
            let first: Vec<u8> = [4u16, 11, 4, 8, 4, 4, 14, 3, 18, 6].iter().flat_map(|v| v.to_le_bytes()).collect();
            let table = (gfx..(gfx + 0x8000).min(rom.len() - 0x800)).step_by(2).find(|a| rom[*a..].starts_with(&first))?;
            for (id, spot) in found.iter_mut().enumerate().take(0xC4).skip(KANTO) {
                let a = table + (id - KANTO) * 4;
                let (mut x, mut y, w, h) = (half(a), half(a + 2), half(a + 0x318), half(a + 0x31A));
                if let Some(i) = INSIDE.iter().find(|i| i.0 as usize == id) {
                    (x, y) = i.1;
                }
                if (x, y) != (0, 0) && x < 22 && y < 15 && w > 0 {
                    let region = match id {
                        ..0x8F => 0,
                        0x8F..=0x91 | 0x96..=0x9A | 0xAF => 1,
                        0x92 | 0x93 | 0x9F..=0xA3 | 0xAE => 2,
                        0x94 | 0x95 | 0xA4..=0xAA | 0xBB => 3,
                        // Lieux prévus mais absents du jeu.
                        _ => continue,
                    };
                    *spot = Some((region, [(x as f32 + w as f32 / 2.0) * 8.0 + 8.0, (y as f32 + h as f32 / 2.0) * 8.0 + 16.0]));
                }
            }
        }
        let regions = regions.into_iter().enumerate().map(|(i, (title, image))| {
            let spots = found.iter().enumerate().filter_map(|(id, f)| f.filter(|f| f.0 == i).map(|f| (name(id as u8), f.1))).filter(|s| !s.0.is_empty()).collect();
            Region { title, image: Arc::new(image), spots: Arc::new(spots) }
        }).collect();
        Some(Self { regions, places: found })
    }

    pub fn world(&self, region: usize, at: Option<[f32; 2]>, here: String) -> World {
        let r = &self.regions[region];
        World { title: r.title, image: r.image.clone(), key: region as u64, at, here, spots: r.spots.clone() }
    }
}
