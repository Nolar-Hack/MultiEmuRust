//! Compagnon de jeu : lit la mémoire d'un jeu connu pour en tirer une carte,
//! une équipe ou un combat, montrés sur le second écran. Il ne modifie jamais
//! la mémoire. Tout ce qu'il montre (noms, images, cartes) vient de la cartouche
//! elle-même : rien n'est distribué avec l'application.

mod automap;
mod facts;
mod pokemon;
mod pokemon3;
mod pokemon_gfx;
mod zelda;

pub use facts::{Hint, key};

use emu_core::{Core, Frame, Pad};
use std::sync::Arc;

/// Image RGBA. `Arc` : l'affichage la garde sans la recopier.
#[derive(Clone, Default, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkKind { Player, Person }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mark {
    /// Centre, en pixels de l'image.
    pub x: f32,
    pub y: f32,
    pub kind: MarkKind,
}

#[derive(Clone, Default)]
pub struct Map {
    pub title: String,
    pub image: Arc<Picture>,
    /// Numéro du lieu, le même d'une partie à l'autre.
    pub place: u64,
    /// Position du coin de l'image dans ce lieu, et pixels du jeu par pixel d'image.
    pub origin: [f32; 2],
    pub step: f32,
    /// Change avec l'image.
    pub version: u64,
    pub marks: Vec<Mark>,
    /// Partie visible à l'écran : gauche, haut, largeur, hauteur.
    pub view: Option<[f32; 4]>,
}

/// Couleur et nom d'un type.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Type { pub name: &'static str, pub color: [u8; 3] }

#[derive(Clone, PartialEq, Debug)]
pub struct Move {
    pub name: String,
    pub kind: Type,
    pub power: u8,
    /// En pour cent.
    pub accuracy: u8,
    pub pp: u8,
    pub pp_max: u8,
    /// Contre l'adversaire en cours, en quarts : 4 est neutre. Absent hors combat ou sans dégâts.
    pub effect: Option<u8>,
}

#[derive(Clone)]
pub struct Monster {
    pub name: String,
    pub species: String,
    pub level: u8,
    pub hp: u16,
    pub hp_max: u16,
    pub status: Option<&'static str>,
    pub types: Vec<Type>,
    pub moves: Vec<Move>,
    pub picture: Option<Arc<Picture>>,
    /// Types qui lui font mal, avec leur effet en quarts.
    pub weak: Vec<(Type, u8)>,
}

#[derive(Clone)]
pub struct Battle {
    pub enemy: Monster,
    pub mine: Monster,
    pub trainer: bool,
    /// Le jeu attend un choix : une attaque peut être lancée d'ici.
    pub ready: bool,
}

/// Une information courte, avec une icône choisie par l'affichage.
#[derive(Clone, PartialEq, Debug)]
pub struct Fact { pub icon: Icon, pub label: &'static str, pub value: String }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon { Heart, Money, Time, Badge, Book, Key, Star, Place, Life, Energy, Ammo, Bomb, Coin, Ring }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order { Attack(usize), Run }

#[derive(Default, Clone)]
pub struct Status {
    pub map: Option<Map>,
    pub team: Vec<Monster>,
    pub battle: Option<Battle>,
    pub facts: Vec<Fact>,
    /// Contenu du sac : nom et quantité.
    pub bag: Vec<(String, u32)>,
}

pub trait Guide: Send {
    /// Appelé toutes les quatre images. `screen` : l'image telle que la console la produit.
    fn update(&mut self, core: &dyn Core, screen: &Frame);
    fn status(&self) -> &Status;
    /// Vrai si une vie ou de l'énergie vient d'être perdue. Appelé toutes les quatre images.
    fn hit(&mut self, _core: &dyn Core) -> bool {
        false
    }
    /// Demande une action de combat, exécutée ensuite par `drive`.
    fn order(&mut self, _o: Order) {}
    /// Vrai si le compagnon tient la manette pour cette image.
    fn drive(&mut self, _core: &dyn Core, _pad: &mut Pad) -> bool {
        false
    }
    /// Lieux déjà visités, avec leur vignette.
    fn places(&self) -> Vec<(u64, Picture)> {
        vec![]
    }
    /// Montre un autre lieu que celui du joueur ; `None` : revient à lui.
    fn look(&mut self, _place: Option<u64>) {}
    /// Ce qu'il a appris du jeu et doit retenir, comme les lieux visités.
    fn save(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn load(&mut self, _data: &[u8]) {}
}

/// Le compagnon du jeu en cours : le sien s'il est connu, sinon la carte
/// assemblée au fil du défilement, qui vaut pour toute console, avec ce que le
/// nom du jeu et ses codes connus permettent de lire.
pub fn detect(core: &dyn Core, name: &str, hints: &[Hint]) -> Box<dyn Guide> {
    pokemon::detect(core).or_else(|| pokemon3::detect(core)).or_else(|| zelda::detect(core))
        .unwrap_or_else(|| facts::wrap(Box::new(automap::Automap::default()), core, name, hints))
}

/// Numéro d'un lieu connu par son nom et la taille de sa carte.
pub(crate) fn place_id(title: &str, p: &Picture) -> u64 {
    title.bytes().chain(p.width.to_le_bytes()).chain(p.height.to_le_bytes())
        .fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3))
}

/// Accès par adresse aux mémoires d'une Game Boy.
#[derive(Clone, Copy)]
pub(crate) struct Gb<'a> { rom: &'a [u8], ram: &'a [u8], vram: &'a [u8], high: &'a [u8] }

impl<'a> Gb<'a> {
    fn new(core: &'a dyn Core) -> Option<Self> {
        use emu_core::Region::*;
        if !matches!(core.info().id, "gb" | "gbc") {
            return None;
        }
        Some(Self { rom: core.memory(Rom), ram: core.memory(Ram), vram: core.memory(Vram), high: core.memory(High) })
    }
    fn title(&self) -> &'a [u8] {
        self.rom.get(0x134..0x143).unwrap_or(&[])
    }
    /// Cartouche : banque et adresse vue par le processeur.
    fn rom(&self, bank: u8, a: u16) -> u8 {
        let i = if a < 0x4000 { a as usize } else { (bank as usize) << 14 | a as usize & 0x3FFF };
        self.rom.get(i).copied().unwrap_or(0xFF)
    }
    fn rom16(&self, bank: u8, a: u16) -> u16 {
        u16::from_le_bytes([self.rom(bank, a), self.rom(bank, a.wrapping_add(1))])
    }
    /// Mémoire vive ; la banque 1 est celle que la Game Boy simple voit toujours.
    fn ram_bank(&self, bank: usize, a: u16) -> u8 {
        let a = a as usize & 0x1FFF;
        self.ram.get(if a < 0x1000 { a } else { bank << 12 | a & 0xFFF }).copied().unwrap_or(0)
    }
    fn ram(&self, a: u16) -> u8 {
        if a >= 0xFF80 { self.high.get(a as usize & 0x7F).copied().unwrap_or(0) } else { self.ram_bank(1, a) }
    }
    /// Ordre des octets naturel au processeur.
    fn ram16(&self, a: u16) -> u16 {
        u16::from_le_bytes([self.ram(a), self.ram(a + 1)])
    }
    /// Ordre inverse, celui des valeurs de Pokémon.
    fn big(&self, a: u16) -> u16 {
        u16::from_be_bytes([self.ram(a), self.ram(a + 1)])
    }
    /// Nombre décimal codé, deux chiffres par octet.
    fn bcd(&self, a: u16, n: u16) -> u32 {
        (0..n).fold(0, |v, i| {
            let b = self.ram(a + i) as u32;
            v * 100 + (b >> 4) * 10 + (b & 15)
        })
    }
}

/// Couleur 15 bits de la Game Boy Color.
pub(crate) fn rgb15(c: u16) -> [u8; 4] {
    let f = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [f(c), f(c >> 5), f(c >> 10), 255]
}
