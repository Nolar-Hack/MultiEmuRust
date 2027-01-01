//! Pokémon Rouge, Bleu, Jaune, Or, Argent et Cristal, versions américaines et françaises.
//! Les adresses américaines sont celles documentées par les désassemblages de pret ; les françaises
//! ont été retrouvées en suivant les mêmes instructions dans les deux cartouches.

use crate::pokemon_gfx as gfx;
use crate::walk::{Cell, Walk};
use crate::region;
use crate::{Battle, Entry, Fact, Gb, Guide, Icon, Map, Mark, MarkKind, Monster, Move, Order, Picture, Species, Shelf, Status, Thing, Type, Wild, World, meet, rgb15};
use emu_core::{Button, Core, Frame, Pad};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

#[path = "pokemon_atlas.rs"]
mod relief;
#[path = "pokemon_wide.rs"]
mod large;
#[path = "pokemon_trade.rs"]
pub(crate) mod trade;

/// Banque et adresse dans la cartouche.
type Rom = (u8, u16);

#[derive(Clone, Copy, PartialEq)]
enum Edition { Red, Yellow, Crystal, Gold }

struct Game {
    edition: Edition,
    second: bool,
    /// Lettres accentuées à la française.
    french: bool,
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
    /// Première génération : ce qu'il reste du pas en cours, de 8 à 0. La position ne change qu'à la fin.
    stride: u16,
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
    /// Poche des Balls, seconde génération.
    balls: u16,
    /// Rencontres sauvages. Seconde : herbe et eau de Johto puis de Kanto, à la suite.
    wild: Rom,
    evolutions: Rom,
    /// Attaque de chaque capsule. Première : quels objets sont précieux. Seconde : textes des objets et des attaques.
    discs: Rom,
    texts: [Rom; 2],
    /// Objets clés, capsules (seconde génération), objets rangés au PC, jetons, économies chez Maman.
    keep: [u16; 5],
    /// Carte de région : tracés (le second pour Kanto), cases, palette de chaque case, couleurs.
    world: [Rom; 5],
    extra: relief::Extra,
    /// Numéro de la boîte ouverte, et son contenu.
    pc_box: u16,
    pc_open: u16,
}

const RED: Game = Game {
    edition: Edition::Red, second: false, french: false,
    proof: ((0x07, 0x421E), &[0x91, 0x87, 0x98, 0x83, 0x8E, 0x8D]),
    species: (0x07, 0x421E), moves: (0x0E, 0x4000), move_names: (0x2C, 0x4000), item_names: (0x01, 0x472B),
    stats: (0x0E, 0x43DE), matchups: (0x0F, 0x6474), places: [(0x1C, 0x5313), (0x1C, 0x5382)],
    art: [(0x10, 0x5024), (0x1C, 0x65C8), (0x1C, 0x6660)],
    tilemap: 0xC3A0, blocks: 0xC6E8, map: 0xD35E, at: 0xD361, stride: 0xCFC5, size: 0xD368, tileset: 0xD52B, colors: (0, 0), palettes: (0, 0),
    party: 0xD163, party_names: 0xD2B5, battle: 0xD057, mine: 0xD014, mine_name: 0xD009, enemy: 0xCFE5, enemy_name: 0xCFDA,
    money: 0xD347, badges: (0xD356, 0), caught: 0xD2F7, time: 0xDA41, bag: 0xD31D, balls: 0, wild: (0x03, 0x4EEB), evolutions: (0x0E, 0x705C),
    discs: (0x04, 0x7773), texts: [(0x03, 0x6799), (0, 0)], keep: [0, 0, 0xD53A, 0xD5A4, 0],
    world: [(0x1C, 0x5100), (0, 0), (0x04, 0x65A8), (0, 0), (0, 0)], extra: relief::RED, pc_box: 0xD5A0, pc_open: 0xDA80,
};
const YELLOW: Game = Game {
    edition: Edition::Yellow,
    proof: ((0x3A, 0x4000), &[0x91, 0x87, 0x98, 0x83, 0x8E, 0x8D]),
    species: (0x3A, 0x4000), move_names: (0x2F, 0x4000), item_names: (0x01, 0x45B7), matchups: (0x0F, 0x65FA),
    places: [(0x1C, 0x539C), (0x1C, 0x540B)], art: [(0x10, 0x50B1), (0x1C, 0x6921), (0x1C, 0x69B9)],
    map: 0xD35D, at: 0xD360, stride: 0xCFC4, size: 0xD367, tileset: 0xD52A, party: 0xD162, party_names: 0xD2B4, battle: 0xD056,
    mine: 0xD013, mine_name: 0xD008, enemy: 0xCFE4, enemy_name: 0xCFD9, money: 0xD346, badges: (0xD355, 0),
    caught: 0xD2F6, time: 0xDA40, bag: 0xD31C, wild: (0x03, 0x4B95), evolutions: (0x0E, 0x71E5),
    discs: (0x04, 0x632D), texts: [(0x03, 0x66DD), (0, 0)], keep: [0, 0, 0xD539, 0xD5A3, 0],
    world: [(0x1C, 0x518A), (0, 0), (0x04, 0x5138), (0, 0), (0, 0)], extra: relief::YELLOW, pc_box: 0xD59F, pc_open: 0xDA7F,
    ..RED
};
const CRYSTAL: Game = Game {
    edition: Edition::Crystal, second: true, french: false,
    proof: ((0x14, 0x7384), &[0x81, 0x94, 0x8B, 0x81, 0x80, 0x92]),
    species: (0x14, 0x7384), moves: (0x10, 0x5AFB), move_names: (0x72, 0x5F29), item_names: (0x72, 0x4000),
    stats: (0x14, 0x5424), matchups: (0x0D, 0x4BB1), places: [(0x25, 0x4000), (0x72, 0x68C3)],
    art: [(0x02, 0x68CE), (0x48, 0x4000), (0, 0)],
    tilemap: 0xC4A0, blocks: 0xC800, map: 0xDCB5, at: 0xDCB7, stride: 0, size: 0xD19E, tileset: 0xD1D9, colors: (0xD1E6, 0x13), palettes: (5, 0xD000),
    party: 0xDCD7, party_names: 0xDE41, battle: 0xD22D, mine: 0xC62C, mine_name: 0xC621, enemy: 0xD206, enemy_name: 0xC616,
    money: 0xD84E, badges: (0xD857, 0xD858), caught: 0xDE99, time: 0xD4C4, bag: 0xD892, balls: 0xD8D7, wild: (0x0A, 0x65E9), evolutions: (0x10, 0x65B1),
    discs: (0x04, 0x567A), texts: [(0x72, 0x4987), (0x0B, 0x4B52)], keep: [0xD8BC, 0xD859, 0xD8F1, 0xD855, 0xD851],
    world: [(0x24, 0x5FFF), (0x24, 0x6168), (0x3E, 0x4BA0), (0x24, 0x5F4B), (0x02, 0x7729)], extra: relief::CRYSTAL, pc_box: 0xDB72, pc_open: 0xAD10,
};
const GOLD: Game = Game {
    edition: Edition::Gold,
    proof: ((0x6C, 0x4B74), &[0x81, 0x94, 0x8B, 0x81, 0x80, 0x92]),
    species: (0x6C, 0x4B74), moves: (0x10, 0x5AFE), move_names: (0x6C, 0x5574), item_names: (0x6C, 0x4000),
    stats: (0x14, 0x5B0B), matchups: (0x0D, 0x4D01), places: [(0x25, 0x40ED), (0x24, 0x6382)],
    art: [(0x02, 0x6D3D), (0x12, 0x4000), (0, 0)],
    tilemap: 0xC3A0, blocks: 0xC700, map: 0xDA00, at: 0xDA02, size: 0xD087, tileset: 0xD0C2, colors: (0xD0CF, 0x02), palettes: (1, 0xC200),
    party: 0xDA22, party_names: 0xDB8C, battle: 0xD116, mine: 0xCB0C, mine_name: 0xCB01, enemy: 0xD0EF, enemy_name: 0xCAF6,
    money: 0xD573, badges: (0xD57C, 0xD57D), caught: 0xDBE4, time: 0xD1EB, bag: 0xD5B7, balls: 0xD5FC, wild: (0x0A, 0x6B35), evolutions: (0x10, 0x67BD),
    discs: (0x04, 0x5A66), texts: [(0x6E, 0x4000), (0x6D, 0x4000)], keep: [0xD5E1, 0xD57E, 0xD616, 0xD57A, 0xD576],
    world: [(0x24, 0x5F52), (0x24, 0x60BB), (0x3E, 0x4C92), (0x24, 0x5EAC), (0x02, 0x7B6E)], extra: relief::GOLD, pc_box: 0xD8BC, pc_open: 0xAD6C,
    ..CRYSTAL
};

/// Première génération : toute la mémoire est cinq octets plus loin.
const RED_FR: Game = Game {
    french: true,
    proof: ((0x07, 0x421E), &[0x91, 0x87, 0x88, 0x8D, 0x8E, 0x85]),
    item_names: (0x01, 0x472D), matchups: (0x0F, 0x6489), places: [(0x1C, 0x5317), (0x1C, 0x5386)],
    art: [(0x10, 0x4FAA), (0x1C, 0x6599), (0x1C, 0x6631)],
    map: 0xD363, at: 0xD366, stride: 0xCFCA, size: 0xD36D, tileset: 0xD530, party: 0xD168, party_names: 0xD2BA, battle: 0xD05C,
    mine: 0xD019, mine_name: 0xD00E, enemy: 0xCFEA, enemy_name: 0xCFDF, money: 0xD34C, badges: (0xD35B, 0),
    caught: 0xD2FC, time: 0xDA46, bag: 0xD322, evolutions: (0x0E, 0x705F),
    discs: (0x04, 0x7782), texts: [(0x03, 0x6789), (0, 0)], keep: [0, 0, 0xD53F, 0xD5A9, 0],
    world: [(0x1C, 0x5103), (0, 0), (0x04, 0x65B8), (0, 0), (0, 0)], extra: relief::RED_FR, pc_box: 0xD5A5, pc_open: 0xDA85,
    ..RED
};
const YELLOW_FR: Game = Game {
    french: true,
    proof: ((0x3A, 0x4000), &[0x91, 0x87, 0x88, 0x8D, 0x8E, 0x85]),
    item_names: (0x01, 0x45B8), matchups: (0x0F, 0x6610), places: [(0x1C, 0x53A0), (0x1C, 0x540F)],
    art: [(0x10, 0x5036), (0x1C, 0x68F2), (0x1C, 0x698A)],
    map: 0xD362, at: 0xD365, stride: 0xCFC9, size: 0xD36C, tileset: 0xD52F, party: 0xD167, party_names: 0xD2B9, battle: 0xD05B,
    mine: 0xD018, mine_name: 0xD00D, enemy: 0xCFE9, enemy_name: 0xCFDE, money: 0xD34B, badges: (0xD35A, 0),
    caught: 0xD2FB, time: 0xDA45, bag: 0xD321, evolutions: (0x0E, 0x71E8),
    discs: (0x04, 0x633C), texts: [(0x03, 0x66CD), (0, 0)], keep: [0, 0, 0xD53E, 0xD5A8, 0],
    world: [(0x1C, 0x518D), (0, 0), (0x04, 0x5148), (0, 0), (0, 0)], extra: relief::YELLOW_FR, pc_box: 0xD5A4, pc_open: 0xDA84,
    ..YELLOW
};
/// Seconde génération : même mémoire, seules les tables de la cartouche ont bougé.
const CRYSTAL_FR: Game = Game {
    french: true,
    proof: ((0x14, 0x7377), &[0x81, 0x94, 0x8B, 0x81, 0x88, 0x99]),
    species: (0x14, 0x7377), moves: (0x10, 0x5B06), move_names: (0x72, 0x5F96), stats: (0x14, 0x5417), places: [(0x25, 0x4000), (0x72, 0x697F)],
    wild: (0x0A, 0x65F2), evolutions: (0x10, 0x65BC), discs: (0x04, 0x5679), texts: [(0x72, 0x49CC), (0x0B, 0x4B60)],
    world: [(0x24, 0x6016), (0x24, 0x617F), (0x3E, 0x4BA0), (0x24, 0x5F62), (0x02, 0x7729)],
    ..CRYSTAL
};
const GOLD_FR: Game = Game {
    french: true,
    proof: ((0x6C, 0x4BC5), &[0x81, 0x94, 0x8B, 0x81, 0x88, 0x99]),
    species: (0x6C, 0x4BC5), moves: (0x10, 0x5B09), move_names: (0x6C, 0x55C5), stats: (0x14, 0x5B10), places: [(0x25, 0x40ED), (0x27, 0x402D)],
    wild: (0x0A, 0x6BB2), evolutions: (0x10, 0x67C8), discs: (0x04, 0x5A65),
    world: [(0x24, 0x5F79), (0x24, 0x60E2), (0x3E, 0x4C92), (0x24, 0x5ED3), (0x02, 0x7B6E)], extra: relief::GOLD_FR,
    ..GOLD
};

pub fn detect(core: &dyn Core) -> Option<Box<dyn Guide>> { Some(Box::new(open(core)?)) }
fn open(core: &dyn Core) -> Option<Pokemon> {
    let gb = Gb::new(core)?;
    if !gb.title().starts_with(b"POKEMON") && !gb.title().starts_with(b"PM_CRYSTAL") {
        return None;
    }
    let game = [RED, YELLOW, CRYSTAL, GOLD, RED_FR, YELLOW_FR, CRYSTAL_FR, GOLD_FR].into_iter()
        .find(|g| g.proof.1.iter().enumerate().all(|(i, b)| gb.rom(g.proof.0.0, g.proof.0.1 + i as u16) == *b))?;
    Some(Pokemon { game, status: Status::default(), corner: (0, 0), map_key: 0, map_base: 0, moved: (0, 0), settled: 0, calm: (0, 0), place: (0, 0), since: 0, pictures: HashMap::new(), pilot: None, go: None, walk: None, flags: vec![], wild_at: (0, 0), regions: [None, None], seen: None, ticks: 0, atlas: None, groves: vec![], marked: 0, won: [0; 2], wide: Default::default() })
}

struct Pilot {
    order: Order, held: u8, rest: u8, button: Button, left: u16, done: bool,
    /// Le dernier appui est parti.
    last: bool,
    /// Objet cherché par son nom, et façon dont on fouille le sac.
    name: String,
    hunt: Hunt,
    /// L'essentiel est fait : le menu de combat qui revient est celui du tour suivant.
    sent: bool,
}
#[derive(Default)]
struct Hunt { up: bool, steps: u8, last: String, pockets: u8 }

pub struct Pokemon {
    game: Game,
    /// Badges de la dernière lecture.
    won: [u8; 2],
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
    go: Option<(i32, i32)>,
    walk: Option<Walk>,
    /// Drapeaux du Pokédex déjà traduits.
    flags: Vec<u8>,
    wild_at: (u8, u8),
    /// Cartes de région déjà dessinées, avec leurs lieux ; dernière position connue.
    regions: [Option<(Arc<Picture>, Arc<Vec<(String, [f32; 2])>>)>; 2],
    seen: Option<(usize, [f32; 2])>,
    ticks: u32,
    /// Relevé de la cartouche et nom du lieu de chaque ligne ; bosquets du lieu en cours.
    atlas: Option<Arc<(Vec<crate::atlas::Find>, Vec<String>)>>,
    groves: Vec<(i32, i32)>,
    /// Dernière carte garnie.
    marked: u64,
    wide: large::Wide,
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

/// Lettres propres aux cartouches françaises, et mots abrégés d'une seule case.
const FRENCH: [&str; 38] = [
    "à", "è", "é", "ù", "ß", "ç", "Ä", "Ö", "Ü", "ä", "ö", "ü", "ë", "ï", "â", "ô", "û", "ê", "î",
    "", "", "", "", "", "", "", "c'", "d'", "j'", "l'", "m'", "n'", "p'", "s'", "'s", "t'", "u'", "y'",
];

/// Texte du jeu, jusqu'à la marque de fin.
fn text(french: bool, read: impl Fn(u16) -> u8, max: u16) -> String {
    let mut s = String::new();
    for c in (0..max).map(read) {
        match c {
            0xBA..=0xDF if french => s.push_str(FRENCH[c as usize - 0xBA]),
            0x50 => break,
            0x80..=0x99 => s.push((b'A' + (c - 0x80)) as char),
            0xA0..=0xB9 => s.push((b'a' + (c - 0xA0)) as char),
            0xF6..=0xFF => s.push((b'0' + (c - 0xF6)) as char),
            0x7F | 0x1F | 0x4E | 0x22 => s.push(' '),
            0x54 | 0x24 => s.push_str("POKé"),
            0x9A => s.push('('), 0x9B => s.push(')'), 0x9C => s.push(':'),
            0xE0 => s.push('\''), 0xE3 => s.push('-'), 0xE6 => s.push('?'), 0xE7 => s.push('!'),
            0xE8 => s.push('.'), 0xEF => s.push('♂'), 0xF5 => s.push('♀'), 0xF4 => s.push(','), 0xF3 => s.push('/'),
            0xBA | 0xEA => s.push('é'),
            0xBD | 0xD4 => s.push_str("'s"),
            0xE9 => s.push('&'), 0xE1 => s.push_str("PK"), 0xE2 => s.push_str("MN"),
            _ => {}
        }
    }
    s
}

/// Rang `n` d'une liste de textes mis bout à bout.
fn listed(french: bool, gb: Gb, list: Rom, n: u8) -> String {
    let mut at = list.1;
    for _ in 0..n {
        while gb.rom(list.0, at) != 0x50 && at < 0x7FFF {
            at += 1;
        }
        at += 1;
    }
    text(french, |i| gb.rom(list.0, at.wrapping_add(i)), 16)
}

/// Pokémon en forme brute, commune aux deux générations.
struct Raw { species: u8, level: u8, hp: u16, hp_max: u16, status: u8, types: [u8; 2], moves: [u8; 4], pp: [u8; 4] }

const CURSOR: u8 = 0xED;

impl Pokemon {
    fn species_name(&self, gb: Gb, id: u8) -> String {
        let (bank, at) = self.game.species;
        text(self.game.french, |i| gb.rom(bank, at + (id as u16 - 1) * 10 + i), 10)
    }

    /// Fiche d'espèce dans la cartouche.
    fn stats(&self, gb: Gb, id: u8) -> Rom {
        let (bank, at) = self.game.stats;
        if self.game.second {
            return (bank, at + (id as u16 - 1) * 32);
        }
        let dex = gb.rom(self.game.art[0].0, self.game.art[0].1 + id as u16 - 1);
        // Mew est rangé à part dans Rouge et Bleu.
        if dex == 151 && self.game.edition == Edition::Red { (0x01, 0x425B) } else { (bank, at + (dex.max(1) as u16 - 1) * 28) }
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
                _ if self.game.edition == Edition::Crystal => b.wrapping_add(0x36),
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
        let yellow = self.game.edition == Edition::Yellow;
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
        let size = if self.game.second { 7 } else { 6 };
        let moves = r.moves.iter().zip(r.pp).filter(|(m, _)| **m != 0).map(|(m, pp)| {
            let (bank, at) = self.game.moves;
            let at = at + (*m as u16 - 1) * size;
            let (power, t, acc, base) = (gb.rom(bank, at + 2), gb.rom(bank, at + 3), gb.rom(bank, at + 4), gb.rom(bank, at + 5));
            Move {
                name: listed(self.game.french, gb, self.game.move_names, m - 1),
                kind: kind(t), power,
                accuracy: (acc as u32 * 100).div_ceil(256) as u8,
                pp: pp & 63, pp_max: base + base / 5 * (pp >> 6),
                effect: against.filter(|_| power > 0).map(|a| self.effect(gb, t, a)),
                about: self.about_move(gb, *m),
            }
        }).collect();
        let mut types = vec![kind(r.types[0])];
        if r.types[1] != r.types[0] {
            types.push(kind(r.types[1]));
        }
        let weak = self.weak(gb, r.types);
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
            picture: self.picture(gb, r.species), weak, secret: None, hero: None,
        }
    }

    /// Types qui font mal à ceux-ci.
    fn weak(&self, gb: Gb, types: [u8; 2]) -> Vec<(Type, u8)> {
        let all = [0, 1, 2, 3, 4, 5, 7, 8, 9, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B];
        let mut weak: Vec<_> = all.into_iter().filter(|t| self.game.second || !matches!(t, 9 | 0x1B))
            .map(|t| (kind(t), self.effect(gb, t, types))).filter(|w| w.1 > 4).collect();
        weak.sort_by_key(|w| std::cmp::Reverse(w.1));
        weak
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
            let name = text(self.game.french, |k| gb.ram(n + k), 11);
            let mut m = self.monster(gb, &r, name, None);
            m.secret = Some(Arc::new(self.secret(gb, p, r.species, r.level)));
            Some(m)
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
        // Le coin du cadre distingue ce menu d'un texte. En français, « ATTAQ » le fait commencer plus à gauche.
        let left = [8, 6].into_iter().find(|x| self.tile(gb, *x, 12) == 0x79)? + 1;
        [(left, 14), (left + 6, 14), (left, 16), (left + 6, 16)].iter().position(|&(x, y)| self.tile(gb, x, y) == CURSOR)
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
        let mut foe = self.monster(gb, &enemy, text(self.game.french, |k| gb.ram(en + k), 11), None);
        // Le jeu ne dit pas ce que sait faire l'adversaire : nous non plus.
        foe.moves.clear();
        let mine = self.monster(gb, &mine, text(self.game.french, |k| gb.ram(mn + k), 11), Some(enemy.types));
        let ready = self.pilot.is_none() && (self.menu(gb).is_some() || self.attack_menu(gb).is_some());
        let choose = self.pilot.is_none() && self.party_menu(gb).is_some();
        let catch = (mode == 1).then(|| {
            let (b, s) = self.stats(gb, enemy.species);
            crate::growth::catch(self.game.second, false, gb.rom(b, s + if self.game.second { 9 } else { 8 }), enemy.hp, enemy.hp_max, foe.status)
        });
        Some(Battle { catch, enemy: foe, mine, trainer: mode == 2, ready, choose, switches: true, items: true })
    }

    fn place(&self, gb: Gb) -> String {
        let g = &self.game;
        self.place_name(gb, gb.ram(g.map), if g.second { gb.ram(g.map + 1) } else { 0 })
    }
    /// Première génération : numéro du lieu. Seconde : son groupe, et son rang dedans.
    fn place_name(&self, gb: Gb, map: u8, n: u8) -> String {
        let [a, b] = self.game.places;
        let name = |bank: u8, p: u16| text(self.game.french, |i| gb.rom(bank, p.wrapping_add(i)), 24);
        if self.game.second {
            let group = map;
            if group == 0 || n == 0 {
                return String::new();
            }
            let maps = gb.rom16(a.0, a.1 + (group as u16 - 1) * 2);
            let mark = gb.rom(a.0, maps.wrapping_add((n as u16 - 1) * 9 + 5)) as u16;
            return name(b.0, gb.rom16(b.0, b.1 + mark * 4 + 2));
        }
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
        // Tous les blocs pareils : la partie vient d'être reprise, le lieu n'est pas encore chargé.
        let first = gb.ram(self.game.blocks);
        if (0..(bw * bh) as u16).all(|i| gb.ram(self.game.blocks.wrapping_add(i)) == first) {
            return None;
        }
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
                self.status.map = Some(Map { place: crate::place_id(&title, &p), origin: [0.0; 2], step: 1.0, title, image: Arc::new(p), version: key, marks: vec![], view: None, spots: Arc::default() });
                self.groves = crate::atlas::groves(&self.grass(gb));
            }
        }
        let folk = if self.game.second { self.folk(gb) } else { vec![] };
        let g = &self.game;
        if let Some(m) = &mut self.status.map {
            let (cx, cy) = (104.0 - self.corner.0 as f32, 104.0 - self.corner.1 as f32);
            let at = |x: f32, y: f32, kind| Mark { x: cx + x * 16.0, y: cy + y * 16.0, kind };
            m.marks.clear();
            if g.second {
                m.marks.extend(folk.iter().map(|(x, y)| at(*x as f32, *y as f32, MarkKind::Person)));
                m.marks.push(at(x as f32, y as f32, MarkKind::Player));
            }
        }
        self.advance(gb);
    }

    /// Première génération : les personnages présents, avec leur case. La place 0 est celle du joueur.
    fn crowd(gb: Gb) -> impl Iterator<Item = (u16, Cell)> {
        (1..16u16).filter_map(move |i| {
            let (pic, y, x) = (gb.ram(0xC100 + i * 16), gb.ram(0xC204 + i * 16) as i32, gb.ram(0xC205 + i * 16) as i32);
            // 0xFF : personnage retiré ou hors de l'écran, sans position sûre.
            (pic != 0 && gb.ram(0xC102 + i * 16) != 0xFF && y >= 4 && x >= 4).then_some((i, (x - 4, y - 4)))
        })
    }

    /// Première génération : tout le monde à sa place exacte, même au milieu d'un pas.
    fn advance(&mut self, gb: Gb) {
        let g = &self.game;
        let Some(m) = self.status.map.as_mut().filter(|_| !g.second) else { return };
        let left = gb.ram(g.stride);
        let done = if (1..8).contains(&left) { (8 - left) as f32 / 8.0 } else { 0.0 };
        let way = |a: u16| (gb.ram(a) as i8).clamp(-1, 1) as f32 * done;
        let (x, y) = (gb.ram(g.at + 1) as f32 + way(0xC105), gb.ram(g.at) as f32 + way(0xC103));
        let (cx, cy) = (104.0 - self.corner.0 as f32, 104.0 - self.corner.1 as f32);
        let at = |x: f32, y: f32, kind| Mark { x: cx + x * 16.0, y: cy + y * 16.0, kind };
        m.marks.clear();
        // Sur l'écran, le joueur ne bouge pas : les autres se placent par rapport à lui.
        let gap = |a: u16| (gb.ram(a) as f32 - gb.ram(0xC100 + (a & 0xF)) as f32) / 16.0;
        m.marks.extend(Self::crowd(gb).map(|(i, _)| at(x + gap(0xC106 + i * 16), y + gap(0xC104 + i * 16), MarkKind::Person)));
        m.marks.push(at(x, y, MarkKind::Player));
        self.status.smooth = true;
    }

    // --- Inventaire ---

    fn update_stock(&mut self, gb: Gb) {
        let g = &self.game;
        let about = |list: Rom, i: u8| if g.second { text(g.french, |k| gb.rom(list.0, gb.rom16(list.0, list.1 + i as u16 * 2).wrapping_add(k)), 60) } else { String::new() };
        // Capsule : son rang à partir de 0, les CS venant après cinquante CT.
        let disc = |i: u8, n: u8| {
            let (hidden, m) = (i >= 50, gb.rom(g.discs.0, g.discs.1 + i as u16));
            Thing {
                name: listed(g.french, gb, g.move_names, m.max(1) - 1), have: true, count: if hidden { 1 } else { n as u32 }, about: about(g.texts[1], m.max(1) - 1),
                note: if hidden { format!("CS{:02}", i - 49) } else { format!("CT{:02}", i + 1) }, quoted: true, picture: None,
            }
        };
        let thing = |id: u8, n: u8| match id {
            0xC4..=0xC8 if !g.second => disc(id - 0xC4 + 50, n),
            0xC9..=0xFA if !g.second => disc(id - 0xC9, n),
            _ => Thing { name: listed(g.french, gb, g.item_names, id - 1), have: true, count: n as u32, about: about(g.texts[0], id - 1), quoted: true, ..Thing::default() },
        };
        let pairs = |at: u16, max: u8| -> Vec<(u8, u8)> {
            let n = gb.ram(at);
            if at == 0 || n > max { return vec![] }
            (0..n as u16).map(|i| (gb.ram(at + 1 + i * 2), gb.ram(at + 2 + i * 2))).take_while(|p| p.0 != 0xFF && p.0 != 0).collect()
        };
        let precious = |id: u8| !g.second && id < 0xC4 && gb.rom(g.texts[0].0, g.texts[0].1 + (id as u16 - 1) / 8) >> ((id - 1) % 8) & 1 != 0;
        let [keys, discs, pc, ..] = g.keep;
        let mut shelf: [Vec<Thing>; 5] = Default::default();
        for (id, n) in pairs(g.bag, 20) {
            let kind = if !g.second && id >= 0xC4 { 3 } else if !g.second && (1..=4).contains(&id) { 1 } else if precious(id) { 2 } else { 0 };
            shelf[kind].push(thing(id, if kind == 2 { 1 } else { n }));
        }
        if g.second {
            shelf[1].extend(pairs(g.balls, 12).into_iter().map(|(id, n)| thing(id, n)));
            let n = gb.ram(keys) as u16;
            if n <= 25 {
                shelf[2].extend((0..n).map(|i| gb.ram(keys + 1 + i)).take_while(|id| *id != 0xFF && *id != 0).map(|id| thing(id, 1)));
            }
            shelf[3].extend((0..57u8).map(|i| (i, gb.ram(discs + i as u16))).filter(|d| (1..=99).contains(&d.1)).map(|(i, n)| disc(i, n)));
        }
        shelf[4].extend(pairs(pc, 50).into_iter().map(|(id, n)| thing(id, n)));
        let titles = [("Objets", Icon::Bag), ("Balls", Icon::Ball), ("Objets clés", Icon::Key), ("CT et CS", Icon::Disc), ("Rangés au PC", Icon::Pc)];
        let mut all: Vec<Shelf> = titles.into_iter().zip(shelf).map(|((title, icon), things)| Shelf { title, icon, things }).collect();
        const KANTO: [&str; 8] = ["Roche", "Cascade", "Foudre", "Prisme", "Âme", "Marais", "Volcan", "Terre"];
        const JOHTO: [&str; 8] = ["Zéphyr", "Essaim", "Plaine", "Brume", "Minéral", "Choc", "Glacier", "Lever"];
        let badges = |title, names: [&str; 8], at: u16| Shelf { title, icon: Icon::Badge, things: names.iter().enumerate().map(|(i, n)| Thing::found(&format!("Badge {n}"), gb.ram(at) >> i & 1 != 0)).collect() };
        if g.second {
            all.push(badges("Badges de Johto", JOHTO, g.badges.0));
            all.push(badges("Badges de Kanto", KANTO, g.badges.1));
        } else {
            all.push(badges("Badges", KANTO, g.badges.0));
        }
        self.status.stock = Arc::new(all);
    }

    // --- Carte de région ---

    /// Première génération : l'octet de position d'un lieu, et son nom.
    fn town(&self, gb: Gb, map: u8) -> (u8, String) {
        let [a, b] = self.game.places;
        let at = if map < 0x25 { a.1 + map as u16 * 3 } else {
            let mut at = b.1;
            while gb.rom(b.0, at) != 0xFF && map >= gb.rom(b.0, at) {
                at += 4;
            }
            at + 1
        };
        (gb.rom(a.0, at), self.place_name(gb, map, 0))
    }
    /// Seconde génération : rang du lieu dans la carte de région.
    fn landmark(&self, gb: Gb, group: u8, n: u8) -> u8 {
        let a = self.game.places[0];
        if group == 0 || n == 0 {
            return 0;
        }
        gb.rom(a.0, gb.rom16(a.0, a.1 + (group as u16 - 1) * 2).wrapping_add((n as u16 - 1) * 9 + 5))
    }

    fn update_world(&mut self, gb: Gb) {
        // Premier lieu de Kanto dans la seconde génération.
        const KANTO: u8 = 0x2F;
        let g = &self.game;
        let (map, n) = (gb.ram(g.map), gb.ram(g.map + 1));
        let mut here = self.place(gb);
        if g.second {
            // Le Centre Pokémon et ses semblables renvoient au lieu d'où l'on vient.
            let back = g.map - if g.edition == Edition::Crystal { 8 } else { 10 };
            let mark = match self.landmark(gb, map, n) {
                0 => {
                    here = self.place_name(gb, gb.ram(back), gb.ram(back + 1));
                    self.landmark(gb, gb.ram(back), gb.ram(back + 1))
                }
                m => m,
            };
            if (1..0x5F).contains(&mark) {
                let (bank, at) = g.places[1];
                let at = at + mark as u16 * 4;
                self.seen = Some(((mark >= KANTO) as usize, region::second_at(gb.rom(bank, at), gb.rom(bank, at + 1))));
            }
        } else if map < 0xF8 {
            self.seen = Some((1, region::first_at(self.town(gb, map).0)));
        }
        let Some((which, at)) = self.seen else { return };
        if self.regions[which].is_none() {
            let w = g.world;
            let image = if g.second {
                region::second(gb, w[which], w[3], w[4], &gfx::unpack_lz(gb, w[2].0, w[2].1, 0x300))
            } else {
                region::first(gb, w[0].0, w[0].1, w[2])
            };
            let Some(image) = image else { return };
            let mut spots: Vec<(String, [f32; 2])> = if g.second {
                let (bank, at) = g.places[1];
                (if which == 0 { 1..KANTO } else { KANTO..0x5E }).map(|i| at + i as u16 * 4)
                    .map(|a| (text(self.game.french, |i| gb.rom(bank, gb.rom16(bank, a + 2).wrapping_add(i)), 24), region::second_at(gb.rom(bank, a), gb.rom(bank, a + 1)))).collect()
            } else {
                (0..0x25).filter(|i| *i != 0x0B).map(|i| self.town(gb, i)).map(|(c, name)| (name, region::first_at(c))).collect()
            };
            spots.retain(|s| !s.0.is_empty());
            self.regions[which] = Some((Arc::new(image), Arc::new(spots)));
        }
        if let Some((image, spots)) = &self.regions[which] {
            self.status.world = Some(World {
                title: ["Johto", "Kanto"][which], image: image.clone(), key: which as u64, at: Some(at), here, spots: spots.clone(),
            });
        }
    }

    // --- Pokédex ---

    /// Numéro interne d'une espèce, d'après celui du Pokédex.
    fn by_number(&self, gb: Gb, number: u16) -> Option<u8> {
        let total = if self.game.second { 251 } else { 151 };
        if !(1..=total).contains(&number) {
            return None;
        }
        if self.game.second {
            return Some(number as u8);
        }
        let (bank, at) = self.game.art[0];
        (1..=190u8).find(|id| gb.rom(bank, at + *id as u16 - 1) as u16 == number)
    }
    fn number(&self, gb: Gb, id: u8) -> u16 {
        if self.game.second { id as u16 } else { gb.rom(self.game.art[0].0, self.game.art[0].1 + id.max(1) as u16 - 1) as u16 }
    }

    fn update_dex(&mut self, gb: Gb) {
        let (total, n) = if self.game.second { (251, 32) } else { (151, 19) };
        let flags: Vec<u8> = (0..n * 2).map(|i| gb.ram(self.game.caught + i)).collect();
        if flags != self.flags {
            let on = |base: u16, i: u16| flags[(base + i / 8) as usize] >> (i % 8) & 1 != 0;
            self.status.dex = Arc::new((1..=total).filter_map(|k| {
                let caught = on(0, k - 1);
                Some(Entry { number: k, name: self.species_name(gb, self.by_number(gb, k)?), seen: caught || on(n, k - 1), caught })
            }).collect());
            self.flags = flags;
        }
        let g = &self.game;
        let at = (gb.ram(g.map), if g.second { gb.ram(g.map + 1) } else { 0 });
        if at != self.wild_at || self.status.wild.is_empty() && self.since == 10 {
            self.wild_at = at;
            self.status.wild = self.wilds(gb).into_iter().filter(|w| w.0 == at).map(|w| w.1).collect();
            self.status.wild.sort_by_key(|w| (w.how, std::cmp::Reverse(w.chance)));
        }
    }

    /// Toutes les rencontres de la cartouche, avec leur lieu.
    fn wilds(&self, gb: Gb) -> Vec<((u8, u8), Wild)> {
        let (bank, mut at) = self.game.wild;
        let mut out = vec![];
        let mut add = |place, list: Vec<Wild>| out.extend(list.into_iter().map(|w| (place, w)));
        if !self.game.second {
            const ODDS: [u8; 10] = [20, 20, 15, 10, 10, 10, 5, 5, 4, 1];
            for map in 0..0xF8u8 {
                let mut p = gb.rom16(bank, at + map as u16 * 2);
                if !(0x4000..0x8000).contains(&p) {
                    break;
                }
                let mut list = vec![];
                for how in ["Herbe ou grotte", "En surfant"] {
                    let rate = gb.rom(bank, p);
                    p += 1;
                    if rate != 0 {
                        for (i, odds) in ODDS.into_iter().enumerate() {
                            let (level, id) = (gb.rom(bank, p + i as u16 * 2), gb.rom(bank, p + i as u16 * 2 + 1));
                            if self.valid(gb, id, level) {
                                meet(&mut list, self.number(gb, id), how, level, level, odds);
                            }
                        }
                        p += 20;
                    }
                }
                add((map, 0), list);
            }
            return out;
        }
        for table in 0..4 {
            while gb.rom(bank, at) != 0xFF && at < 0x7F00 {
                let place = (gb.rom(bank, at), gb.rom(bank, at + 1));
                if table % 2 == 1 {
                    let mut list = vec![];
                    for (i, odds) in [60, 30, 10].into_iter().enumerate() {
                        let p = at + 3 + i as u16 * 2;
                        meet(&mut list, gb.rom(bank, p + 1) as u16, "En surfant", gb.rom(bank, p), gb.rom(bank, p), odds);
                    }
                    add(place, list);
                    at += 9;
                    continue;
                }
                // Matin, jour et nuit ont chacun leurs rencontres.
                let day: Vec<Vec<Wild>> = (0..3u16).map(|time| {
                    let mut list = vec![];
                    for (i, odds) in [30, 30, 20, 10, 5, 4, 1].into_iter().enumerate() {
                        let p = at + 5 + time * 14 + i as u16 * 2;
                        meet(&mut list, gb.rom(bank, p + 1) as u16, "Herbe ou grotte", gb.rom(bank, p), gb.rom(bank, p), odds);
                    }
                    list
                }).collect();
                let mut all: Vec<Wild> = vec![];
                for w in day.iter().flatten() {
                    if all.iter().any(|a| a.number == w.number) {
                        continue;
                    }
                    let same: Vec<Option<&Wild>> = day.iter().map(|d| d.iter().find(|x| x.number == w.number)).collect();
                    let when = match same.iter().map(|s| s.is_some()).collect::<Vec<_>>()[..] {
                        [true, false, false] => "matin", [false, true, false] => "jour", [false, false, true] => "nuit",
                        [true, true, false] => "matin et jour", [false, true, true] => "jour et nuit", [true, false, true] => "matin et nuit",
                        _ => "",
                    };
                    let found = || same.iter().flatten();
                    all.push(Wild {
                        when, low: found().map(|w| w.low).min().unwrap_or(0), high: found().map(|w| w.high).max().unwrap_or(0),
                        chance: found().map(|w| w.chance).max().unwrap_or(0), ..w.clone()
                    });
                }
                add(place, all);
                at += 47;
            }
            at += 1;
        }
        out
    }

    /// Évolutions d'une espèce : numéro interne et condition.
    fn evolutions(&self, gb: Gb, id: u8) -> Vec<(u8, String)> {
        let (bank, table) = self.game.evolutions;
        let mut p = gb.rom16(bank, table + (id as u16 - 1) * 2);
        let mut out = vec![];
        for _ in 0..8 {
            let b = |i: u16| gb.rom(bank, p.wrapping_add(i));
            let item = |n: u8| format!("avec {}", nice(&listed(self.game.french, gb, self.game.item_names, n.max(1) - 1)));
            let (size, to, how) = match (b(0), self.game.second) {
                (1, _) => (3, b(2), format!("niveau {}", b(1))),
                (2, false) => (4, b(3), item(b(1))),
                (3, false) => (3, b(2), "en l'échangeant".into()),
                (2, true) => (3, b(2), item(b(1))),
                (3, true) => (3, b(2), if b(1) == 0xFF { "en l'échangeant".into() } else { format!("échange, {}", item(b(1))) }),
                (4, true) => (3, b(2), match b(1) { 2 => "très heureux, le jour", 3 => "très heureux, la nuit", _ => "très heureux" }.into()),
                (5, true) => (4, b(3), format!("niveau {}, selon ses forces", b(1))),
                _ => break,
            };
            out.push((to, how));
            p = p.wrapping_add(size);
        }
        out
    }

    // --- Marche ---

    /// Peut-on se tenir sur cette case ?
    fn free(&self, gb: Gb, c: Cell) -> bool {
        let g = &self.game;
        let (h, w) = (gb.ram(g.size) as i32, gb.ram(g.size + 1) as i32);
        // Une case au-delà du bord mène au lieu voisin.
        if !(-1..=w * 2).contains(&c.0) || !(-1..=h * 2).contains(&c.1) {
            return false;
        }
        let (bx, by) = (c.0.div_euclid(2) + 3, c.1.div_euclid(2) + 3);
        let (qx, qy) = (c.0.rem_euclid(2) as u16, c.1.rem_euclid(2) as u16);
        let block = gb.ram(g.blocks.wrapping_add((by * (w + 6) + bx) as u16)) as u16;
        let t = g.tileset;
        if g.second {
            let kind = gb.rom(gb.ram(t + 6), gb.ram16(t + 7).wrapping_add(block * 4 + qy * 2 + qx));
            return matches!(kind, 0x00..=0x06 | 0x08 | 0x10 | 0x11 | 0x13 | 0x14 | 0x16..=0x19 | 0x1B | 0x1C | 0x1E | 0x1F | 0x23 | 0x2B | 0x40..=0x5F | 0x70..=0x7F | 0xB0..=0xBF);
        }
        let tile = gb.rom(gb.ram(t), gb.ram16(t + 1).wrapping_add(block * 16 + (qy * 2 + 1) * 4 + qx * 2));
        let list = gb.ram16(t + 5);
        // La version Jaune range ces listes en banque 1 ; les autres, dans la partie toujours visible.
        (0..64).map(|i| gb.rom(1, list.wrapping_add(i))).take_while(|v| *v != 0xFF).any(|v| v == tile)
    }
    fn here(&self, gb: Gb) -> (u64, Cell) {
        let g = &self.game;
        let place = (gb.ram(g.map) as u64) << 8 | if g.second { gb.ram(g.map + 1) as u64 } else { 0 };
        (place, (gb.ram(g.at + 1) as i32, gb.ram(g.at) as i32))
    }
    fn people(&self, gb: Gb) -> Vec<Cell> {
        if !self.game.second {
            // Pikachu, toujours à la place 15 dans la version Jaune, laisse passer son dresseur.
            let yellow = self.game.edition == Edition::Yellow;
            return Self::crowd(gb).filter(|(i, _)| !yellow || *i != 15).map(|(_, c)| c).collect();
        }
        let m = self.status.map.as_ref();
        m.iter().flat_map(|m| &m.marks).filter(|k| k.kind == MarkKind::Person).map(|k| self.cell(k.x as i32, k.y as i32)).collect()
    }
    /// Case sous ce point de l'image de la carte.
    fn cell(&self, x: i32, y: i32) -> Cell {
        ((x + self.corner.0 as i32 - 96).div_euclid(16), (y + self.corner.1 as i32 - 96).div_euclid(16))
    }
    fn walk(&mut self, gb: Gb, pad: &mut Pad) -> bool {
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 || gb.ram(self.game.battle) != 0 {
            (self.walk, self.go) = (None, None);
            return false;
        }
        let people = self.people(gb);
        let (place, at) = self.here(gb);
        if let Some((x, y)) = self.go.take() {
            let to = self.cell(x, y);
            self.walk = Walk::new(place, at, to, people.contains(&to), |_, b| self.free(gb, b) && !people.contains(&b));
        }
        let Some(mut w) = self.walk.take() else { return false };
        let Some(button) = w.step(place, at, |_, b| self.free(gb, b) && !people.contains(&b)) else { return false };
        if let Some(b) = button {
            pad.set(b, true);
        }
        self.walk = Some(w);
        true
    }

    // --- Menus de combat ---

    /// Curseur plein le plus à droite, celui du dernier menu ouvert, et le texte qui le suit.
    fn pointed(&self, gb: Gb) -> Option<(u8, u8, String)> {
        let (x, y) = (0..20).rev().flat_map(|x| (0..18).map(move |y| (x, y))).find(|(x, y)| self.tile(gb, *x, *y) == CURSOR)?;
        let line = text(self.game.french, |i| if x as u16 + 1 + i < 20 { self.tile(gb, x + 1 + i as u8, y) } else { 0x50 }, 20);
        Some((x, y, line.trim().to_string()))
    }
    /// Membre pointé dans la liste de l'équipe.
    fn party_menu(&self, gb: Gb) -> Option<usize> {
        let (x, y, _) = self.pointed(gb)?;
        let i = (y as usize).checked_sub(1)? / 2;
        let name = &self.status.team.get(i)?.name;
        // La première génération pointe la barre de vie, sous le nom.
        let line = text(self.game.french, |k| self.tile(gb, 3 + k as u8, y - !self.game.second as u8), 11);
        (x == 0 && y % 2 == 1 && !name.is_empty() && line.starts_with(name.trim())).then_some(i)
    }

    /// Prochain appui, d'après ce que le jeu affiche. Le booléen dit que c'est le dernier.
    fn steer(&self, gb: Gb, p: &mut Pilot) -> Option<(Button, bool)> {
        let toward = |at: usize, n: usize| if at < n { Button::Down } else { Button::Up };
        if let Some(at) = self.attack_menu(gb) {
            return Some(match p.order {
                Order::Attack(n) if at == n => (Button::A, true),
                Order::Attack(n) => (toward(at, n), false),
                _ => (Button::B, false),
            });
        }
        if let Some(at) = self.menu(gb) {
            if p.sent {
                p.done = true;
                return None;
            }
            let want = match p.order { Order::Run => 3, Order::Switch(_) => 1, Order::Item(_) => 2, _ => 0 };
            return Some(match (at, want) {
                (a, w) if a == w => (Button::A, p.order == Order::Run),
                (a, w) if a % 2 < w % 2 => (Button::Right, false),
                (a, w) if a % 2 > w % 2 => (Button::Left, false),
                (a, w) if a < w => (Button::Down, false),
                _ => (Button::Up, false),
            });
        }
        let list = self.party_menu(gb);
        match p.order {
            Order::Switch(n) => match list {
                Some(at) if at == n => { p.sent = true; Some((Button::A, false)) }
                Some(at) => Some((toward(at, n), false)),
                // Le petit menu de l'équipe commence par « envoyer ».
                None => self.pointed(gb).filter(|c| c.0 >= 10 && p.sent).map(|_| (Button::A, true)),
            },
            Order::Item(_) => {
                if let Some(at) = list {
                    // Un soin demande à qui le donner : au Pokémon qui se bat.
                    let mine = self.status.battle.as_ref().map(|b| &b.mine)?;
                    let n = self.status.team.iter().position(|m| m.name == mine.name && m.level == mine.level && m.hp == mine.hp)?;
                    return Some(if at == n { (Button::A, true) } else { (toward(at, n), false) });
                }
                let (_, _, line) = self.pointed(gb)?;
                if line.starts_with("USE") || line.starts_with("UTIL") {
                    p.sent = true;
                    return Some((Button::A, false));
                }
                let rest = line.strip_prefix(p.name.as_str());
                if rest.is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == ' ' && r.trim_start().starts_with(char::is_alphabetic))) {
                    p.sent = !self.game.second;
                    return Some((Button::A, false));
                }
                if p.sent {
                    return None;
                }
                // On descend, puis on remonte, puis on change de poche.
                let h = &mut p.hunt;
                h.steps += 1;
                let end = (line.starts_with("CANCEL") || line.starts_with("RETOUR")) && !h.up || h.up && h.last == line || h.steps > 40;
                h.last = line;
                if end {
                    (h.steps, h.last) = (0, String::new());
                    h.up = !h.up;
                    if h.up {
                        return Some((Button::Up, false));
                    }
                    h.pockets += 1;
                    if !self.game.second || h.pockets > 4 {
                        return Some((Button::B, true));
                    }
                    return Some((Button::Right, false));
                }
                Some((if h.up { Button::Up } else { Button::Down }, false))
            }
            _ => None,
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
        let won = [gb.ram(g.badges.0), if g.badges.1 != 0 { gb.ram(g.badges.1) } else { 0 }];
        if self.status.leaders.is_empty() || won != self.won {
            self.won = won;
            self.status.leaders = Arc::new(self.leaders(gb, won));
        }
        let g = &self.game;
        let coins = if g.second { gb.big(g.keep[3]) as u32 } else { gb.bcd(g.keep[3], 2) };
        if (1..=9999).contains(&coins) {
            self.status.facts.push(fact(Icon::Coin, "Jetons", coins.to_string()));
        }
        let saved = if g.second { (0..3).fold(0, |v, i| v << 8 | gb.ram(g.keep[4] + i) as u32) } else { 0 };
        if (1..=999_999).contains(&saved) {
            self.status.facts.push(fact(Icon::Money, "Chez Maman", format!("{saved} ¥")));
        }
        self.status.bag = [g.bag, g.balls].into_iter().filter(|b| *b != 0).flat_map(|bag| {
            let n = (gb.ram(bag) as u16).min(20);
            (0..n).map(move |i| (gb.ram(bag + 1 + i * 2), gb.ram(bag + 2 + i * 2))).take_while(|(id, _)| *id != 0xFF && *id != 0)
        }).map(|(id, q)| {
            let name = match id {
                0xC4..=0xC8 if !g.second => format!("{}{:02}", if g.french { "CS" } else { "HM" }, id - 0xC3),
                0xC9..=0xFA if !g.second => format!("{}{:02}", if g.french { "CT" } else { "TM" }, id - 0xC8),
                _ => listed(g.french, gb, g.item_names, id - 1),
            };
            (name, q as u32)
        }).collect();
    }
}

fn nice(name: &str) -> String {
    name.split(' ').map(|w| w.chars().take(1).chain(w.chars().skip(1).flat_map(char::to_lowercase)).collect::<String>()).collect::<Vec<_>>().join(" ")
}

impl Guide for Pokemon {
    fn update(&mut self, core: &dyn Core, _: &Frame) {
        let Some(gb) = Gb::new(core) else { return };
        self.status.team = self.party(gb);
        self.status.battle = self.battle(gb);
        if gb.ram(self.game.battle) == 0 {
            self.update_map(gb, core.colors());
        }
        // Avant de charger la partie, le lieu ne veut rien dire.
        if self.status.map.is_some() || !self.status.team.is_empty() {
            self.update_world(gb);
        }
        self.update_facts(gb);
        self.update_dex(gb);
        if self.ticks % 8 == 0 {
            if self.status.map.is_some() || !self.status.team.is_empty() { self.update_stock(gb) }
        }
        // Tout de suite sur une carte neuve, puis deux fois par seconde.
        if let Some(v) = self.status.map.as_ref().map(|m| m.version) && (self.ticks % 8 == 0 || v != self.marked) {
            self.marked = v;
            self.update_atlas(gb);
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.status.walks = true;
        self.status.wide = true;
    }

    fn widen(&mut self, core: &dyn Core, screen: &Frame, size: (usize, usize), relief: bool) -> Option<Picture> {
        let gb = Gb::new(core)?;
        // Porte, fondu : l'écran n'a plus qu'une couleur, toute la vue la prend.
        let plain = screen.pixels.first().filter(|c| gb.ram(self.game.size) > 0 && screen.pixels.iter().step_by(37).all(|p| p == *c));
        if let Some(c) = plain {
            self.wide.rest();
            return Some(Picture { width: size.0, height: size.1, rgba: c.repeat(size.0 * size.1) });
        }
        let mut wide = std::mem::take(&mut self.wide);
        let fight = gb.ram(self.game.battle) != 0;
        let mut picture = if fight { None } else { self.dusk(gb, &wide.arena, size) };
        let mut keep = false;
        if !fight && picture.is_none() {
            picture = if relief { self.tilt(gb, &mut wide, screen, size, core.colors()) } else { self.wide(gb, &mut wide, screen, size, core.colors()) };
            // Une image vide : garder la précédente.
            keep = std::mem::take(&mut wide.keep);
            if let Some(p) = &picture {
                wide.arena.full.clone_from(&p.rgba);
                wide.arena.leave();
            }
        }
        // Partie reprise en plein combat, ou taille changée : le lieu n'a pas encore été dessiné ainsi.
        if picture.is_none() && !keep && fight && wide.arena.back.len() != size.0 * size.1 * 4 {
            wide.blind = true;
            if relief { self.tilt(gb, &mut wide, screen, size, core.colors()) } else { self.wide(gb, &mut wide, screen, size, core.colors()) };
            (wide.blind, wide.keep) = (false, false);
            wide.arena.leave();
        }
        if picture.is_none() && !keep { picture = self.stage(gb, &mut wide.arena, screen, size) }
        self.wide = wide;
        if keep { Some(Picture { width: 0, height: 0, rgba: vec![] }) } else { picture }
    }

    fn pace(&mut self, core: &dyn Core) {
        if let Some(gb) = Gb::new(core).filter(|gb| gb.ram(self.game.battle) == 0) {
            self.advance(gb);
        }
    }

    fn portrait(&self, core: &dyn Core, number: u16) -> Option<Picture> {
        let gb = Gb::new(core)?;
        self.unpack(gb, self.by_number(gb, number)?)
    }

    fn stored(&self, core: &dyn Core, number: u16) -> Vec<crate::Stored> {
        Gb::new(core).map_or(vec![], |gb| self.boxes(gb, core.memory(emu_core::Region::SaveRam), number))
    }
    fn species(&self, core: &dyn Core, number: u16) -> Option<Species> {
        let gb = Gb::new(core)?;
        let id = self.by_number(gb, number)?;
        let (bank, at) = self.stats(gb, id);
        let second = self.game.second;
        let skip = second as u16;
        let kinds = [gb.rom(bank, at + 6 + skip), gb.rom(bank, at + 7 + skip)];
        let mut types = vec![kind(kinds[0])];
        if kinds[1] != kinds[0] {
            types.push(kind(kinds[1]));
        }
        let names: &[&str] = if second { &["PV", "Attaque", "Défense", "Vitesse", "Att. spé.", "Déf. spé."] } else { &["PV", "Attaque", "Défense", "Vitesse", "Spécial"] };
        let mut places: Vec<(String, Wild)> = vec![];
        for (p, w) in self.wilds(gb).into_iter().filter(|w| w.1.number == number) {
            let name = self.place_name(gb, p.0, p.1);
            // Les étages d'une grotte portent le même nom.
            match places.iter_mut().find(|q| q.0 == name && q.1.how == w.how && q.1.when == w.when) {
                Some(q) => (q.1.low, q.1.high, q.1.chance) = (q.1.low.min(w.low), q.1.high.max(w.high), q.1.chance.max(w.chance)),
                None => places.push((name, w)),
            }
        }
        places.sort_by_key(|p| std::cmp::Reverse(p.1.chance));
        let last = if second { 251 } else { 190 };
        Some(Species {
            types, weak: self.weak(gb, kinds), places,
            stats: names.iter().enumerate().map(|(i, n)| (*n, gb.rom(bank, at + 1 + i as u16))).collect(),
            evolves: self.evolutions(gb, id).into_iter().map(|(to, how)| (self.number(gb, to), how)).collect(),
            from: (1..=last).filter(|i| self.valid(gb, *i, 1)).find(|i| self.evolutions(gb, *i).iter().any(|e| e.0 == id)).map(|i| self.number(gb, i)),
            learns: self.learns(gb, id), lines: self.lines(gb, id),
        })
    }

    fn status(&self) -> &Status {
        &self.status
    }

    fn order(&mut self, order: Order) {
        if let Order::Go(x, y) = order {
            self.go = Some((x, y));
        } else if self.status.battle.as_ref().is_some_and(|b| b.ready || b.choose && matches!(order, Order::Switch(_))) {
            let name = if let Order::Item(i) = order { self.status.bag.get(i).map(|b| b.0.trim().to_string()).unwrap_or_default() } else { String::new() };
            let left = if matches!(order, Order::Item(_)) { 2400 } else { 600 };
            self.pilot = Some(Pilot { order, held: 0, rest: 0, button: Button::A, left, done: false, last: false, name, hunt: Hunt::default(), sent: false });
        }
    }

    fn drive(&mut self, core: &dyn Core, pad: &mut Pad) -> bool {
        let Some(gb) = Gb::new(core) else { return false };
        let Some(mut p) = self.pilot.take() else {
            return (self.go.is_some() || self.walk.is_some()) && self.walk(gb, pad);
        };
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 {
            return false;
        }
        if p.held > 0 {
            p.held -= 1;
            pad.set(p.button, true);
        } else if p.rest > 0 {
            p.rest -= 1;
        } else if let Some((b, last)) = self.steer(gb, &mut p) {
            // Le dernier appui se répète tant que l'écran n'a pas changé : un menu
            // qui vient de s'ouvrir l'ignore parfois.
            (p.button, p.held, p.rest, p.last) = (b, 4, if last { 20 } else { 8 }, last);
            if p.sent {
                p.left = p.left.min(300);
            }
        } else if p.last {
            p.done = true;
        }
        p.left = p.left.saturating_sub(1);
        if p.left > 0 && !p.done {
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
