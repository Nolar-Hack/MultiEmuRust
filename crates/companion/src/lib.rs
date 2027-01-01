//! Compagnon de jeu : lit la mémoire d'un jeu connu pour en tirer une carte,
//! une équipe ou un combat, montrés sur le second écran. Il ne modifie jamais
//! la mémoire. Tout ce qu'il montre (noms, images, cartes) vient de la cartouche
//! elle-même : rien n'est distribué avec l'application.

mod atlas;
mod beasts;
pub use beasts::{Beast, Foe};
mod chests;
mod automap;
mod crowd;
mod facts;
pub mod growth;
mod learn;
mod pokemon;
mod pokemon3;
mod pokemon_gfx;
mod region;
mod rpg;
mod sheets;
mod shelf_disc;
mod stock;
pub mod loot;
pub mod trade;
mod treasure;
mod walk;
mod zelda;

pub use facts::{Hint, boosts, complete, foresee, heading, key, names, same_land};
#[doc(hidden)]
pub use facts::{offered, peek, sources, subject};

use emu_core::{Button, Core, Frame, Pad};
use std::sync::Arc;

/// Image RGBA. `Arc` : l'affichage la garde sans la recopier.
#[derive(Clone, Default, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkKind { Player, Person, Enemy, Item }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mark {
    /// Centre, en pixels de l'image.
    pub x: f32,
    pub y: f32,
    pub kind: MarkKind,
}

/// Ce qui attend le joueur à un endroit précis de la carte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpotKind { Item, Hidden, Chest, Trainer, Monster, Tree, Door, Grass, Person }

#[derive(Clone)]
pub struct Spot {
    /// Centre, en pixels de l'image.
    pub x: f32,
    pub y: f32,
    pub kind: SpotKind,
    pub name: String,
    /// Équipe d'un dresseur, quantité…
    pub note: String,
    /// Déjà pris, ouvert ou battu.
    pub done: bool,
    pub picture: Option<Arc<Picture>>,
}

/// Un lieu du jeu et tout ce qu'on peut y ramasser.
#[derive(Clone)]
pub struct Zone { pub name: String, pub here: bool, pub things: Vec<Thing> }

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
    pub spots: Arc<Vec<Spot>>,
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
    /// Ce qu'elle fait.
    pub about: String,
}

/// Une statistique d'un Pokémon du joueur, et ce qui la compose.
#[derive(Clone, PartialEq, Debug)]
pub struct Stat {
    pub name: &'static str,
    pub value: u16,
    /// Celle de l'espèce.
    pub base: u8,
    /// Valeur de naissance et entraînement, avec leur maximum.
    pub iv: u8,
    pub iv_max: u8,
    pub ev: u16,
    pub ev_max: u16,
    /// 1 : la nature la monte ; -1 : elle la baisse.
    pub lean: i8,
}

/// Ce que le jeu garde pour lui sur un Pokémon du joueur.
#[derive(Clone, Default)]
pub struct Secret {
    pub stats: Vec<Stat>,
    /// En pour cent, d'après les valeurs de naissance.
    pub potential: u32,
    /// Expérience depuis ce niveau, et celle à gagner pour le suivant.
    pub exp: Option<(u32, u32)>,
    /// Nature, talent, objet tenu…
    pub lines: Vec<(&'static str, String)>,
    /// Prochaine attaque apprise.
    pub next: Option<(u8, String)>,
}

/// Un Pokémon rangé dans une boîte du PC.
#[derive(Clone)]
pub struct Stored { pub place: String, pub name: String, pub level: u8, pub moves: Vec<String>, pub secret: Arc<Secret> }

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
    pub secret: Option<Arc<Secret>>,
    /// Personnage de jeu de rôle, et non Pokémon.
    pub hero: Option<Hero>,
}

/// Ce qu'un personnage de jeu de rôle a de plus.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Hero {
    /// Magie, et son maximum.
    pub mp: Option<(u16, u16)>,
    /// Ce qu'il porte : où, et quoi.
    pub worn: Vec<(&'static str, String)>,
}

#[derive(Clone)]
pub struct Battle {
    /// Chances de l'attraper avec une simple Poké Ball, en pour cent.
    pub catch: Option<u8>,
    pub enemy: Monster,
    pub mine: Monster,
    pub trainer: bool,
    /// Le jeu attend un choix : une attaque peut être lancée d'ici.
    pub ready: bool,
    /// Le jeu demande quel Pokémon envoyer.
    pub choose: bool,
    /// Le compagnon sait changer de Pokémon, ou prendre un objet, lui-même.
    /// Sinon l'ordre ouvre seulement le menu du jeu.
    pub switches: bool,
    pub items: bool,
}

/// Une ligne du Pokédex.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry { pub number: u16, pub name: String, pub seen: bool, pub caught: bool }

/// Un champion et son équipe, lus dans la cartouche.
#[derive(Clone, PartialEq, Debug)]
pub struct Leader {
    pub name: String,
    /// Son badge est gagné ; rien pour la Ligue, qui n'en donne pas.
    pub beaten: Option<bool>,
    pub team: Vec<Rival>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Rival {
    pub number: u16,
    pub name: String,
    pub level: u8,
    /// Zéro quand la cartouche ne permet pas de la calculer juste.
    pub hp: u16,
    /// Types qui lui font mal, avec leur effet en quarts.
    pub weak: Vec<(Type, u8)>,
}

/// Un Pokémon sauvage d'un lieu.
#[derive(Clone, PartialEq, Debug)]
pub struct Wild {
    pub number: u16,
    /// Dans l'herbe, en surfant, à la canne…
    pub how: &'static str,
    /// « matin », « nuit » ; vide si toute la journée.
    pub when: &'static str,
    pub low: u8,
    pub high: u8,
    /// Chances en pour cent, au meilleur moment.
    pub chance: u8,
}

/// Fiche complète d'une espèce.
#[derive(Default)]
pub struct Species {
    pub types: Vec<Type>,
    pub weak: Vec<(Type, u8)>,
    /// PV, attaque, défense, vitesse, spécial (ou attaque et défense spéciales).
    pub stats: Vec<(&'static str, u8)>,
    pub places: Vec<(String, Wild)>,
    /// Numéro et condition.
    pub evolves: Vec<(u16, String)>,
    pub from: Option<u16>,
    /// Attaques apprises : niveau et nom.
    pub learns: Vec<(u8, String)>,
    /// Taux de capture, talents…
    pub lines: Vec<(&'static str, String)>,
}

/// Arme ou objet que le compagnon peut prendre en main.
#[derive(Clone, PartialEq, Debug)]
pub struct Pick {
    pub name: String,
    /// Bouton où il est actuellement ; `None` : au sac.
    pub on: Option<Button>,
}

/// Une information courte, avec une icône choisie par l'affichage.
#[derive(Clone, PartialEq, Debug)]
pub struct Fact { pub icon: Icon, pub label: &'static str, pub value: String }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon { Heart, Money, Time, Badge, Book, Key, Star, Place, Life, Energy, Ammo, Bomb, Coin, Ring, Bag, Ball, Disc, Leaf, Shield, Flask, Pc, Sword }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Attack(usize), Run,
    /// Envoyer ce membre de l'équipe.
    Switch(usize),
    /// Utiliser cet objet du sac.
    Item(usize),
    /// Marcher jusqu'à ce point de l'image de la carte.
    Go(i32, i32),
    /// Prendre cette arme ou cet objet, sur ce bouton.
    Pick(usize, Button),
}

/// Carte de toute la région, celle que le jeu cache derrière plusieurs menus.
#[derive(Clone)]
pub struct World {
    pub title: &'static str,
    pub image: Arc<Picture>,
    /// Change avec l'image.
    pub key: u64,
    /// Le joueur, en pixels de l'image ; dans une grotte, la dernière position connue.
    pub at: Option<[f32; 2]>,
    pub here: String,
    /// Lieux nommés, et leur centre.
    pub spots: Arc<Vec<(String, [f32; 2])>>,
}

/// Une chose possédée, ou qui reste à trouver.
#[derive(Clone, Default)]
pub struct Thing {
    pub name: String,
    /// Quantité ; 0 ou 1 ne s'affiche pas.
    pub count: u32,
    pub have: bool,
    /// Précision courte : attaque d'une capsule, total…
    pub note: String,
    /// Ce qu'en dit le jeu.
    pub about: String,
    /// Nom et description lus dans le jeu : ils restent dans sa langue.
    pub quoted: bool,
    pub picture: Option<Arc<Picture>>,
}
impl Thing {
    pub fn found(name: &str, have: bool) -> Self {
        Self { name: name.into(), have, ..Self::default() }
    }
    /// Un équipement qui s'améliore : son nom d'aujourd'hui, et le suivant. `level` part de 1, 0 : pas encore trouvé.
    pub fn level(names: &[&str], level: usize) -> Self {
        let have = (1..=names.len()).contains(&level);
        let note = match (have, names.len()) {
            (false, _) | (_, 1) => String::new(),
            (_, n) if level == n => "au maximum".into(),
            _ => format!("ensuite : {}", names[level]),
        };
        Self { note, ..Self::found(names[level.clamp(1, names.len()) - 1], have) }
    }
}
/// Rayon de l'inventaire.
#[derive(Clone)]
pub struct Shelf { pub title: &'static str, pub icon: Icon, pub things: Vec<Thing> }

#[derive(Default, Clone)]
pub struct Status {
    pub map: Option<Map>,
    pub world: Option<World>,
    pub team: Vec<Monster>,
    pub battle: Option<Battle>,
    pub facts: Vec<Fact>,
    /// Contenu du sac : nom et quantité.
    pub bag: Vec<(String, u32)>,
    /// Inventaire complet, rangé.
    pub stock: Arc<Vec<Shelf>>,
    /// Tout ce qui se ramasse dans le jeu, lieu par lieu.
    pub zones: Arc<Vec<Zone>>,
    pub dex: Arc<Vec<Entry>>,
    /// Les champions d'arène et la Ligue, dans l'ordre où on les affronte.
    pub leaders: Arc<Vec<Leader>>,
    /// Tous les ennemis du jeu, et ceux du combat en cours.
    pub beasts: Arc<Vec<Beast>>,
    pub foes: Vec<Foe>,
    /// La vie des ennemis se lit pendant les combats de ce jeu.
    pub live: bool,
    /// Pokémon sauvages du lieu où l'on est.
    pub wild: Vec<Wild>,
    /// Ce qu'on peut prendre en main, et les boutons possibles.
    pub picks: Vec<Pick>,
    pub hands: &'static [Button],
    /// Toucher la carte fait marcher le joueur.
    pub walks: bool,
    /// Ce jeu n'a pas de lieux à parcourir : pas de carte à attendre.
    pub flat: bool,
    /// La position du joueur avance point par point, avec le jeu, et non case par case.
    pub smooth: bool,
    /// Le décor peut se dessiner au-delà de l'écran du jeu.
    pub wide: bool,
}

pub trait Guide: Send {
    /// Appelé toutes les quatre images. `screen` : l'image telle que la console la produit.
    fn update(&mut self, core: &dyn Core, screen: &Frame);
    /// Place les personnages sur la carte. Appelé à chaque image : à garder léger.
    fn pace(&mut self, _core: &dyn Core) {}
    fn status(&self) -> &Status;
    /// L'image du jeu avec la suite du décor autour, à cette taille, à plat ou en relief ; rien si le jeu ne s'y prête pas en ce moment.
    /// De taille nulle : celle d'avant vaut encore.
    fn widen(&mut self, _core: &dyn Core, _screen: &Frame, _size: (usize, usize), _relief: bool) -> Option<Picture> {
        None
    }
    /// Vrai si une vie ou de l'énergie vient d'être perdue. Appelé toutes les quatre images.
    fn hit(&mut self, _core: &dyn Core) -> bool {
        false
    }
    /// Le joueur vient de perdre (`true`) ou de gagner quelque chose.
    fn felt(&mut self, _hurt: bool) {}
    /// La partie a fait un saut : état rechargé, retour en arrière.
    fn jumped(&mut self) {}
    /// Demande une action de combat, exécutée ensuite par `drive`.
    fn order(&mut self, _o: Order) {}
    /// Vrai si le compagnon tient la manette pour cette image.
    fn drive(&mut self, _core: &dyn Core, _pad: &mut Pad) -> bool {
        false
    }
    /// Dessin et fiche d'une espèce, par son numéro au Pokédex.
    fn portrait(&self, _core: &dyn Core, _number: u16) -> Option<Picture> {
        None
    }
    fn species(&self, _core: &dyn Core, _number: u16) -> Option<Species> {
        None
    }
    /// Ceux de cette espèce que le joueur a rangés dans le PC.
    fn stored(&self, _core: &dyn Core, _number: u16) -> Vec<Stored> {
        vec![]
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
        .unwrap_or_else(|| facts::wrap(Box::new(automap::Automap::new(core)), core, name, hints))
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

/// Ajoute une rencontre à une liste, en réunissant celles d'une même espèce.
pub(crate) fn meet(list: &mut Vec<Wild>, number: u16, how: &'static str, low: u8, high: u8, chance: u8) {
    match list.iter_mut().find(|w| w.number == number && w.how == how) {
        Some(w) => (w.low, w.high, w.chance) = (w.low.min(low), w.high.max(high), w.chance.saturating_add(chance)),
        None => list.push(Wild { number, how, when: "", low, high, chance }),
    }
}
