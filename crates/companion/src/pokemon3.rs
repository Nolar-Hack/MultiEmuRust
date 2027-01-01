//! Pokémon Rubis, Saphir, Émeraude, Rouge Feu et Vert Feuille.
//!
//! Les tables de la cartouche sont retrouvées par leur contenu, ce qui vaut pour toutes
//! les révisions. Les adresses de la mémoire vive viennent des désassemblages de pret.

use crate::automap::Automap;
use crate::pokemon::kind;
use crate::region::Third;
use crate::walk::{Cell, Walk};
use crate::{Battle, Entry, Fact, Guide, Icon, Map, Mark, MarkKind, Monster, Move, Order, Picture, Species, Status, Shelf, Thing, Type, Wild, meet, rgb15};
use emu_core::{Button, Core, Frame, Pad, Region};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

#[path = "pokemon3_atlas.rs"]
mod relief;
#[path = "pokemon3_dress.rs"]
pub mod dress;
#[path = "pokemon3_wide.rs"]
mod large;
#[path = "pokemon3_trade.rs"]
pub(crate) mod trade;

/// Mémoires vues par adresse.
#[derive(Clone, Copy)]
struct Mem<'a> { rom: &'a [u8], ewram: &'a [u8], iwram: &'a [u8] }
impl<'a> Mem<'a> {
    fn new(c: &'a dyn Core) -> Self {
        Self { rom: c.memory(Region::Rom), ewram: c.memory(Region::Ram), iwram: c.memory(Region::High) }
    }
    fn from(&self, a: u32) -> &'a [u8] {
        let (m, at) = match a >> 24 {
            2 => (self.ewram, a & 0x3_FFFF),
            3 => (self.iwram, a & 0x7FFF),
            8 | 9 => (self.rom, a & 0x1FF_FFFF),
            _ => return &[],
        };
        m.get(at as usize..).unwrap_or(&[])
    }
    fn b(&self, a: u32) -> u8 {
        self.from(a).first().copied().unwrap_or(0)
    }
    fn h(&self, a: u32) -> u16 {
        self.from(a).get(..2).map_or(0, |d| u16::from_le_bytes([d[0], d[1]]))
    }
    fn w(&self, a: u32) -> u32 {
        self.h(a) as u32 | (self.h(a + 2) as u32) << 16
    }
    fn text(&self, a: u32, max: usize) -> String {
        let mut s = String::new();
        let mut skip = false;
        for c in self.from(a).iter().take(max) {
            if std::mem::take(&mut skip) {
                continue;
            }
            match *c {
                0xFC => skip = true,
                0xFF => break,
                0 | 0xFE => s.push(' '),
                1..=0x29 => s.push(ACCENTS[*c as usize - 1]),
                0xA1..=0xAA => s.push((b'0' + (c - 0xA1)) as char),
                0xAB => s.push('!'), 0xAC => s.push('?'), 0xAD => s.push('.'), 0xAE => s.push('-'),
                0xB3 | 0xB4 => s.push('\''), 0xB5 => s.push('♂'), 0xB6 => s.push('♀'), 0xB8 => s.push(','), 0xBA => s.push('/'),
                0xBB..=0xD4 => s.push((b'A' + (c - 0xBB)) as char),
                0xD5..=0xEE => s.push((b'a' + (c - 0xD5)) as char),
                0xF0 => s.push(':'),
                _ => {}
            }
        }
        s
    }
    /// Données compressées de la console (LZ77).
    fn unpack(&self, a: u32) -> Option<Vec<u8>> {
        let d = self.from(a);
        let size = u32::from_le_bytes(d.get(..4)?.try_into().ok()?);
        if size & 0xFF != 0x10 || size >> 8 > 0x1_0000 {
            return None;
        }
        let size = (size >> 8) as usize;
        let mut out = Vec::with_capacity(size);
        let mut at = 4;
        while out.len() < size {
            let flags = *d.get(at)?;
            at += 1;
            for i in 0..8 {
                if out.len() >= size {
                    break;
                }
                if flags >> (7 - i) & 1 == 0 {
                    out.push(*d.get(at)?);
                    at += 1;
                } else {
                    let (a, b) = (*d.get(at)? as usize, *d.get(at + 1)? as usize);
                    at += 2;
                    let back = ((a & 15) << 8 | b) + 1;
                    for _ in 0..(a >> 4) + 3 {
                        out.push(*out.get(out.len().checked_sub(back)?)?);
                    }
                }
            }
        }
        out.truncate(size);
        Some(out)
    }
}
const ACCENTS: [char; 41] = [
    'À', 'Á', 'Â', 'Ç', 'È', 'É', 'Ê', 'Ë', 'Ì', ' ', 'Î', 'Ï', 'Ò', 'Ó', 'Ô', 'Œ', 'Ù', 'Ú', 'Û', 'Ñ', 'ß',
    'à', 'á', ' ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', ' ', 'î', 'ï', 'ò', 'ó', 'ô', 'œ', 'ù', 'ú', 'û', 'ñ',
];

/// Tables de la cartouche.
#[derive(Default, Clone, Copy)]
struct Tables { species: u32, moves: u32, move_data: u32, stats: u32, items: u32, effects: u32, fronts: u32, palettes: u32, places: u32,
    /// Fiches des dresseurs ; 0 : introuvables.
    trainers: u32,
/// Numéro national de chaque espèce, évolutions, rencontres sauvages.
    national: u32,
    evolutions: u32,
    wild: u32,
    /// Attaque de chaque capsule ; dessins des objets, absents de Rubis et Saphir.
    discs: u32,
    icons: u32,
}

fn encode(s: &str) -> Vec<u8> {
    s.bytes().map(|c| match c { b' ' => 0, b'\'' => 0xB4, b'-' => 0xAE, c => (c - b'A').wrapping_add(0xBB) }).chain([0xFF]).collect()
}
fn find(rom: &[u8], what: &[u8]) -> Option<usize> {
    // Le premier octet seul élimine presque tout.
    let (first, rest) = what.split_first()?;
    let mut at = 0;
    loop {
        at += rom.get(at..)?.iter().position(|b| b == first)?;
        if rom[at + 1..].starts_with(rest) {
            return Some(at);
        }
        at += 1;
    }
}
/// Première entrée d'une table dont on connaît le rang 1.
fn table(rom: &[u8], whats: &[&str], stride: usize) -> Option<u32> {
    whats.iter().find_map(|w| find(rom, &encode(w))).and_then(|a| a.checked_sub(stride)).map(|a| 0x0800_0000 + a as u32)
}

impl Tables {
    fn new(rom: &[u8], first: bool) -> Option<Self> {
        let base = 0x0800_0000;
        let word = |i: usize| u32::from_le_bytes(rom[i..i + 4].try_into().unwrap());
        let mut t = Self {
            species: table(rom, &["BULBASAUR", "BULBIZARRE", "BISASAM"], 11)?,
            moves: table(rom, &["POUND", "ECRAS'FACE", "PFUND", "DESTRUCTOR", "BOTTA"], 13)?,
            items: table(rom, &["MASTER BALL", "MEISTERBALL"], 44)?,
            stats: base + find(rom, &[45, 49, 49, 45, 65, 65, 12, 3])? as u32 - 28,
            move_data: base + find(rom, &[0, 40, 0, 100, 35])? as u32 - 12,
            effects: base + find(rom, &[0, 5, 5, 0, 8, 5])? as u32,
            ..Self::default()
        };
        // Images : adresse, taille d'une image dépliée, rang. Palettes : adresse, rang.
        for i in (0..rom.len() - 16).step_by(4) {
            if word(i) >> 24 != 8 || word(i + 8) >> 24 != 8 {
                continue;
            }
            if t.fronts == 0 && word(i + 4) == 0x800 && word(i + 12) == 0x1_0800 {
                t.fronts = base + i as u32;
            } else if t.fronts != 0 && word(i + 4) == 0 && word(i + 12) == 1 {
                t.palettes = base + i as u32;
                break;
            }
        }
        // Noms des lieux : la première ville de chaque région, puis la table qui la désigne.
        // Dans celle de Kanto, le nom suivant est rangé juste après ; dans celle de Hoenn, chaque nom
        // est suivi de sa place sur la carte, et non d'une autre adresse.
        let (names, back): (&[&str], u32) = if first { (&["LITTLEROOT TOWN", "BOURG-EN-VOL"], 4) } else { (&["PALLET TOWN", "BOURG PALETTE"], 0x58 * 4) };
        for n in names {
            let mut forms = vec![encode(n)];
            if let Some((a, b)) = n.split_once(' ') {
                // Rubis marque la fin du nom propre avant le mot « ville ».
                let a = encode(a);
                forms.push([&a[..a.len() - 1], &[0xFC, 0, 0], &encode(b)].concat());
            }
            for form in forms {
                let mut from = 0;
                while let Some(a) = find(&rom[from..], &form).map(|a| a + from) {
                    from = a + 1;
                    let p = base + a as u32;
                    if let Some(i) = (0..rom.len() - 8).step_by(4).find(|i| word(*i) == p && if first { word(i + 4) >> 24 == 1 } else { word(i + 4) == p + form.len() as u32 }) {
                        t.places = base + i as u32 - back;
                    }
                }
            }
        }
        // Numéros nationaux : de 1 à 251 dans l'ordre, puis Arcko loin derrière.
        let count: Vec<u8> = (1..=251u16).flat_map(u16::to_le_bytes).collect();
        let mut from = 0;
        while let Some(a) = find(&rom[from..], &count).map(|a| a + from) {
            from = a + 1;
            if rom.get(a + 276 * 2..a + 276 * 2 + 2) == Some(&[252, 0]) {
                t.national = base + a as u32;
                break;
            }
        }
        // Bulbizarre au niveau 16, puis Herbizarre au niveau 32.
        let mut from = 0;
        while let Some(a) = find(&rom[from..], &[4, 0, 16, 0, 2, 0, 0, 0]).map(|a| a + from) {
            from = a + 1;
            if rom.get(a + 40..a + 46) == Some(&[4, 0, 32, 0, 3, 0]) {
                t.evolutions = base + a as u32 - 40;
                break;
            }
        }
        // Rencontres : une longue suite de fiches de vingt octets, un lieu chacune.
        let sheet = |i: usize| i + 20 <= rom.len() && rom[i + 2] == 0 && rom[i + 3] == 0 && rom[i] < 64
            && (1..5).all(|k| matches!(word(i + k * 4), 0 | 0x0800_0000..0x0A00_0000)) && (1..5).any(|k| word(i + k * 4) != 0);
        t.wild = (0..rom.len() - 1000).step_by(4).find(|i| {
            sheet(*i) && (0..40).all(|k| sheet(i + k * 20)) && {
                let p = (1..5).map(|k| word(i + k * 4)).find(|p| *p != 0).unwrap_or(0) as usize & 0x1FF_FFFF;
                p + 8 <= rom.len() && rom[p] <= 100 && rom[p + 1..p + 4] == [0; 3] && word(p + 4) >> 24 == 8
            }
        }).map_or(0, |i| base + i as u32);
        // Dresseurs : une fiche vide, puis des fiches de quarante octets ; les champions se suivent, tous du même rang.
        let team = |i: usize| i + 40 <= rom.len() && (2..=6).contains(&word(i + 32)) && word(i + 36) >> 24 == 8;
        let boss = if first { 265 } else { 414 };
        t.trainers = (0..rom.len() - 40 * 450).step_by(4).find(|i| {
            let a = i + boss * 40;
            team(a) && word(i + 32) == 0 && word(i + 36) == 0 && word(i + 72) != 0
                && (1..7).all(|k| team(a + k * 40) && rom[a + k * 40 + 1] == rom[a + 1]) && rom[a - 39] != rom[a + 1]
        }).map_or(0, |i| base + i as u32);
        // Mitra-Poing, Dracogriffe, Vibraqua, Plénitude : les quatre premières capsules.
        let first: Vec<u8> = [264u16, 337, 352, 347].iter().flat_map(|v| v.to_le_bytes()).collect();
        t.discs = find(rom, &first).map_or(0, |a| base + a as u32);
        // Une longue suite de couples : dessin de 24 pixels de côté, puis ses couleurs.
        let packed = |i: usize, size: [u8; 4]| i + 4 <= rom.len() && matches!(word(i) >> 24, 8 | 9) && rom.get((word(i) & 0x1FF_FFFF) as usize..).is_some_and(|d| d.starts_with(&size));
        let icon = |i: usize| packed(i, [0x10, 0x20, 1, 0]) && packed(i + 4, [0x10, 0x20, 0, 0]);
        t.icons = (0..rom.len() - 3000).step_by(4).find(|i| icon(*i) && (1..200).all(|k| icon(i + k * 8))).map_or(0, |i| base + i as u32);
        (t.fronts != 0 && t.palettes != 0).then_some(t)
    }
}

/// Adresses de mémoire vive.
struct Game {
    /// Région de Hoenn : autres tailles de décors, autres sacs.
    hoenn: bool,
    party: u32,
    fighters: u32,
    battle_kind: u32,
    in_battle: u32,
    /// État de la manette vu par le jeu.
    keys: u32,
    map: u32,
    grid: u32,
    people: u32,
    /// Sauvegardes en mémoire : adresse directe, ou pointeur vers elle.
    saves: [u32; 2],
    pointers: bool,
    /// Boîtes du PC, ou leur pointeur.
    boxes: u32,
    /// Dans la première : argent, drapeau du premier badge. Dans la seconde : clé de brouillage.
    money: u32,
    badges: u32,
    key: u32,
    pockets: [(u32, u32); 5],
    /// Fonction qui attend le joueur, curseurs du menu et des attaques.
    waits: u32,
    cursors: [u32; 2],
    /// Objets rangés au PC, et leur nombre ; jetons.
    pc: (u32, u32),
    coins: u32,
    /// Drapeaux de l'aventure, dans la première sauvegarde.
    flags: u32,
    /// Écran de l'équipe, où se lit le membre pointé ; 0 : inconnu.
    party_menu: u32,
    /// Écran du sac : poche ouverte, puis curseur et défilement de chacune ; 0 : inconnu.
    sack: [u32; 3],
    /// Rang à l'écran des poches de `pockets` ; 9 : rangée ailleurs.
    shown: [u8; 5],
}
const EMERALD: Game = Game {
    hoenn: true, party: 0x0202_44EC, fighters: 0x0202_4084, battle_kind: 0x0202_2FEC, in_battle: 0x0300_22C0 + 0x439, keys: 0x0300_22C0,
    map: 0x0203_7318, grid: 0x0300_5DC0, people: 0x0203_7350, saves: [0x0300_5D8C, 0x0300_5D90], pointers: true, boxes: 0x0300_5D94,
    money: 0x490, badges: 0x1270 * 8 + 0x867, key: 0xAC,
    pockets: [(0x560, 30), (0x650, 16), (0x790, 46), (0x690, 64), (0x5D8, 30)],
    waits: 0x0300_5D60, cursors: [0x0202_44AC, 0x0202_44B0], party_menu: 0x0203_CEC8,
    sack: [0x0203_CE5D, 0x0203_CE60, 0x0203_CE6A], shown: [0, 1, 3, 2, 4],
    pc: (0x498, 50), coins: 0x494, flags: 0x1270,
};
const RUBY: Game = Game {
    party: 0x0300_4360, fighters: 0x0202_4A80, battle_kind: 0x0202_39F8, in_battle: 0x0300_1770 + 0x43D, keys: 0x0300_1770,
    map: 0x0202_E828, grid: 0x0300_4870, people: 0x0300_48A0, saves: [0x0202_5734, 0x0202_4EA4], pointers: false, boxes: 0x0203_00A0,
    badges: 0x1220 * 8 + 0x807, key: 0,
    pockets: [(0x560, 20), (0x600, 16), (0x740, 46), (0x640, 64), (0x5B0, 20)],
    waits: 0x0300_4330, cursors: [0x0202_4E60, 0x0202_4E64], party_menu: 0, sack: [0; 3], flags: 0x1220,
    ..EMERALD
};
const FIRE: Game = Game {
    hoenn: false, party: 0x0202_4284, fighters: 0x0202_3BE4, battle_kind: 0x0202_2B4C, in_battle: 0x0300_30F0 + 0x439, keys: 0x0300_30F0,
    map: 0x0203_6DFC, grid: 0x0300_5040, people: 0x0203_6E38, saves: [0x0300_5008, 0x0300_500C], pointers: true, boxes: 0x0300_5010,
    money: 0x290, badges: 0xEE0 * 8 + 0x820, key: 0xF20,
    pockets: [(0x310, 42), (0x430, 13), (0x54C, 43), (0x464, 58), (0x3B8, 30)],
    waits: 0x0300_4FE0, cursors: [0x0202_3FF8, 0x0202_3FFC], party_menu: 0x0203_B0A0,
    sack: [0x0203_AD02, 0x0203_AD04, 0x0203_AD0A], shown: [0, 2, 9, 9, 1],
    pc: (0x298, 30), coins: 0x294, flags: 0xEE0,
};

impl Game {
    /// Décale les adresses de la mémoire rapide. Dans Rubis et Saphir, l'état de la manette reste en place.
    fn shift(&mut self, by: i32) {
        let all = [&mut self.party, &mut self.map, &mut self.grid, &mut self.people, &mut self.boxes, &mut self.waits];
        let [a, b] = &mut self.saves;
        for at in all.into_iter().chain([a, b]).chain(self.pointers.then_some([&mut self.keys, &mut self.in_battle]).into_iter().flatten()) {
            if *at >> 24 == 3 {
                *at = at.wrapping_add_signed(by);
            }
        }
    }
}

pub fn detect(core: &dyn Core) -> Option<Box<dyn Guide>> {
    if core.info().id != "gba" {
        return None;
    }
    Some(Box::new(open(core)?))
}
fn open(core: &dyn Core) -> Option<Pokemon> {
    let m = Mem::new(core);
    let mut game = match m.rom.get(0xAC..0xAF)? {
        b"BPE" => EMERALD,
        b"BPR" | b"BPG" => FIRE,
        b"AXV" | b"AXP" => RUBY,
        _ => return None,
    };
    // Les versions d'Europe continentale rangent la mémoire rapide un peu ailleurs. Relevé sur les françaises.
    if matches!(m.rom.get(0xAF)?, b'F' | b'D' | b'I' | b'S') {
        let by = if game.hoenn && !game.pointers { 0x10 } else if !game.hoenn { -0xB0 } else { 0 };
        game.shift(by);
    }
    let tables = Tables::new(m.rom, game.hoenn)?;
    Some(Pokemon {
        texts: relief::Texts::new(m.rom), atlas: None, groves: vec![], far: vec![], won: 0, game, tables, status: Status::default(), auto: Automap::default(), tiles: HashMap::new(), pictures: HashMap::new(), key: 0, calm: 0, corner: (0, 0), waits: HashMap::new(), chooses: false, pilot: None, go: None, walk: None, flags: vec![], groups: None, wild_at: None, world: None, seen: None, icons: HashMap::new(), ticks: 0, wide: Default::default(),
    })
}

struct Pilot { order: Order, held: u8, rest: u8, button: Button, left: u16, done: bool, target: Option<u32>, opened: bool,
    /// Objet voulu : poche, rang dedans ; puis les appuis de confirmation déjà faits.
    item: Option<(u8, u32)>, sure: u8 }

struct Pokemon {
    game: Game,
    /// Badges de la dernière lecture.
    won: u8,
    tables: Tables,
    status: Status,
    /// Carte du défilement, tant que le jeu n'a pas chargé de lieu.
    auto: Automap,
    /// Décors dépliés, par adresse.
    tiles: HashMap<u32, Option<Arc<Vec<u8>>>>,
    pictures: HashMap<u16, Option<Arc<Picture>>>,
    key: u64,
    calm: u32,
    corner: (usize, usize),
    /// Fonctions d'attente déjà examinées, et le menu que chacune sert.
    waits: HashMap<u32, Option<usize>>,
    chooses: bool,
    pilot: Option<Pilot>,
    go: Option<(i32, i32)>,
    walk: Option<Walk>,
    flags: Vec<u8>,
    /// Table des lieux de la cartouche, retrouvée depuis le lieu en cours ; 0 : introuvable.
    groups: Option<u32>,
    wild_at: Option<(u8, u8)>,
    /// Cartes de région, et la dernière position connue ; `None` : pas encore cherchées.
    world: Option<Option<Third>>,
    seen: Option<(usize, [f32; 2])>,
    icons: HashMap<u16, Option<Arc<Picture>>>,
    ticks: u32,
    texts: relief::Texts,
    /// Relevé de la cartouche et nom du lieu de chaque ligne ; bosquets, et personnages hors de vue.
    atlas: Option<Arc<(Vec<crate::atlas::Find>, Vec<String>)>>,
    groves: Vec<(i32, i32)>,
    far: Vec<(i32, i32)>,
    wide: large::Wide,
}

struct Raw { species: u16, level: u8, hp: u16, hp_max: u16, status: u32, types: [u8; 2], moves: [u16; 4], pp: [u8; 4], bonus: u8 }

/// Types dans l'ordre des deux premières générations.
fn typed(id: u8) -> Type {
    kind(match id { 0..=8 => [0, 1, 2, 3, 4, 5, 7, 8, 9][id as usize], 10..=17 => 0x14 + id - 10, _ => 0xFF })
}

impl Pokemon {
    fn saves(&self, m: Mem) -> [u32; 2] {
        self.game.saves.map(|a| if self.game.pointers { m.w(a) } else { a })
    }
    fn species_name(&self, m: Mem, id: u16) -> String {
        m.text(self.tables.species + id as u32 * 11, 11)
    }
    /// Les champions et la Ligue, avec leur équipe. `won` : un bit par badge.
    fn leaders(&self, m: Mem, won: u8) -> Vec<crate::Leader> {
        if self.tables.trainers == 0 { return vec![] }
        let ids: &[(u32, Option<u32>)] = if self.game.hoenn {
            &[(265, Some(0)), (266, Some(1)), (267, Some(2)), (268, Some(3)), (269, Some(4)), (270, Some(5)), (271, Some(6)), (272, Some(7)), (261, None), (262, None), (263, None), (264, None), (335, None)]
        } else {
            &[(414, Some(0)), (415, Some(1)), (416, Some(2)), (417, Some(3)), (418, Some(4)), (420, Some(5)), (419, Some(6)), (350, Some(7)), (410, None), (411, None), (412, None), (413, None)]
        };
        ids.iter().map(|(id, badge)| {
            let r = self.tables.trainers + id * 40;
            let step = if m.b(r) & 1 != 0 { 16 } else { 8 };
            let team = (0..m.w(r + 32).min(6)).map(|k| {
                let p = m.w(r + 36) + k * step;
                let (own, level, id) = (m.h(p) as u32 * 31 / 255, m.b(p + 2), m.h(p + 4));
                let hp = (2 * m.b(self.tables.stats + id as u32 * 28) as u32 + own) * level as u32 / 100 + level as u32 + 10;
                crate::Rival { number: self.number(m, id), name: nice(&self.species_name(m, id)), level, hp: hp as u16, weak: self.weak(m, self.types(m, id)) }
            }).collect();
            crate::Leader { name: nice(&m.text(r + 4, 12)), beaten: badge.map(|b| won >> b & 1 != 0), team }
        }).collect()
    }
    fn types(&self, m: Mem, species: u16) -> [u8; 2] {
        let s = self.tables.stats + species as u32 * 28;
        [m.b(s + 6), m.b(s + 7)]
    }

    fn picture(&mut self, m: Mem, id: u16) -> Option<Arc<Picture>> {
        if let Some(p) = self.pictures.get(&id) {
            return p.clone();
        }
        let p = self.draw_species(m, id).map(Arc::new);
        self.pictures.insert(id, p.clone());
        p
    }

    fn draw_species(&self, m: Mem, id: u16) -> Option<Picture> {
        let t = self.tables;
        let data = m.unpack(m.w(t.fronts + id as u32 * 8))?;
        let colors = m.unpack(m.w(t.palettes + id as u32 * 8))?;
        if data.len() < 0x800 || colors.len() < 32 {
            return None;
        }
        let mut rgba = vec![0; 64 * 64 * 4];
        for y in 0..64 {
            for x in 0..64 {
                let b = data[(y / 8 * 8 + x / 8) * 32 + y % 8 * 4 + x % 8 / 2];
                let c = (b >> (x % 2 * 4) & 15) as usize;
                if c != 0 {
                    let color = rgb15(u16::from_le_bytes([colors[c * 2], colors[c * 2 + 1]]));
                    rgba[(y * 64 + x) * 4..][..4].copy_from_slice(&color);
                }
            }
        }
        Some(Picture { width: 64, height: 64, rgba })
    }

    /// Effet d'un type sur un autre, en quarts.
    fn effect(&self, m: Mem, attack: u8, target: [u8; 2]) -> u8 {
        let mut k = 4;
        for i in 0..200 {
            let a = self.tables.effects + i * 3;
            let [t, d, v] = [0, 1, 2].map(|o| m.b(a + o));
            // Séparateur : la suite ne vaut que pour Clairvoyance.
            if t >= 0xFE {
                break;
            }
            if t == attack && (d == target[0] || d == target[1]) {
                k = k * v as u32 / 10;
            }
        }
        k as u8
    }

    fn weak(&self, m: Mem, types: [u8; 2]) -> Vec<(Type, u8)> {
        let mut weak: Vec<_> = (0..18).filter(|t| *t != 9).map(|t| (typed(t), self.effect(m, t, types))).filter(|w| w.1 > 4).collect();
        weak.sort_by_key(|w| std::cmp::Reverse(w.1));
        weak
    }

    fn monster(&mut self, m: Mem, r: &Raw, name: String, against: Option<[u8; 2]>) -> Monster {
        let t = self.tables;
        let moves = r.moves.iter().enumerate().filter(|(_, id)| (1..=354).contains(*id)).map(|(i, id)| {
            let d = t.move_data + *id as u32 * 12;
            let (power, kind, accuracy, base) = (m.b(d + 1), m.b(d + 2), m.b(d + 3), m.b(d + 4));
            Move {
                name: m.text(t.moves + *id as u32 * 13, 13), kind: typed(kind), power, accuracy,
                pp: r.pp[i], pp_max: base + base / 5 * (r.bonus >> (i * 2) & 3),
                effect: against.filter(|_| power > 0).map(|a| self.effect(m, kind, a)), about: self.about_move(m, *id),
            }
        }).collect();
        let mut types = vec![typed(r.types[0])];
        if r.types[1] != r.types[0] {
            types.push(typed(r.types[1]));
        }
        let weak = self.weak(m, r.types);
        let status = match r.status {
            _ if r.hp == 0 => Some("K.O."),
            0 => None,
            s if s & 7 != 0 => Some("Sommeil"),
            s if s & 0x88 != 0 => Some("Poison"),
            s if s & 16 != 0 => Some("Brûlure"),
            s if s & 32 != 0 => Some("Gel"),
            s if s & 64 != 0 => Some("Paralysie"),
            _ => None,
        };
        let species = self.species_name(m, r.species);
        Monster {
            name: if name.is_empty() { species.clone() } else { name },
            species, level: r.level, hp: r.hp, hp_max: r.hp_max, status, types, moves, picture: self.picture(m, r.species), weak, secret: None, hero: None,
        }
    }

    /// Fiche de l'équipe : son contenu est brouillé et rangé dans un ordre variable.
    /// Fiche déchiffrée, et rang de ses quatre blocs : croissance, attaques, efforts, divers.
    fn unlock(&self, m: Mem, p: u32) -> Option<(Vec<u16>, [usize; 4])> {
        let (id, owner) = (m.w(p), m.w(p + 4));
        let half: Vec<u16> = (0..12).flat_map(|i| {
            let w = m.w(p + 0x20 + i * 4) ^ id ^ owner;
            [w as u16, (w >> 16) as u16]
        }).collect();
        if (id | owner) == 0 || half.iter().fold(0u16, |s, h| s.wrapping_add(*h)) != m.h(p + 0x1C) {
            return None;
        }
        // Rang du bloc `want` dans la permutation numéro `id % 24` des quatre blocs.
        let block = |want: usize| {
            let (mut left, mut n, mut size) = (vec![0, 1, 2, 3], id as usize % 24, 6);
            for place in 0..4 {
                let b = left.remove(n / size);
                if b == want {
                    return place * 6;
                }
                n %= size;
                size /= (3 - place).max(1);
            }
            0
        };
        let blocks = [0, 1, 2, 3].map(block);
        (1..=411).contains(&half[blocks[0]]).then_some((half, blocks))
    }
    fn member(&mut self, m: Mem, p: u32) -> Option<Monster> {
        let (half, blocks) = self.unlock(m, p)?;
        let [growth, attacks, _, misc] = blocks;
        let species = half[growth];
        let egg = half[misc + 3] & 0x4000 != 0;
        let pp = [half[attacks + 4].to_le_bytes(), half[attacks + 5].to_le_bytes()].concat();
        let r = Raw {
            species, level: m.b(p + 0x54), hp: m.h(p + 0x56), hp_max: m.h(p + 0x58), status: m.w(p + 0x50), types: self.types(m, species),
            moves: std::array::from_fn(|i| half[attacks + i]), pp: std::array::from_fn(|i| pp[i]), bonus: half[growth + 4] as u8,
        };
        if egg {
            return Some(Monster { name: "Œuf".into(), species: "Œuf".into(), level: 0, hp: 0, hp_max: 0, status: None, types: vec![], moves: vec![], picture: None, weak: vec![], secret: None, hero: None });
        }
        let secret = self.secret(m, p, &half, blocks);
        let mut one = self.monster(m, &r, m.text(p + 8, 10), None);
        one.secret = Some(Arc::new(secret));
        Some(one)
    }

    fn fighter(&self, m: Mem, i: u32) -> Option<Raw> {
        let p = self.game.fighters + i * 0x58;
        let r = Raw {
            species: m.h(p), level: m.b(p + 0x2A), hp: m.h(p + 0x28), hp_max: m.h(p + 0x2C), status: m.w(p + 0x4C), types: [m.b(p + 0x21), m.b(p + 0x22)],
            moves: [0, 1, 2, 3].map(|k| m.h(p + 0xC + k * 2)), pp: [0, 1, 2, 3].map(|k| m.b(p + 0x24 + k)), bonus: m.b(p + 0x3B),
        };
        ((1..=411).contains(&r.species) && (1..=100).contains(&r.level) && r.hp_max > 0 && r.hp <= r.hp_max).then_some(r)
    }

    /// Menu affiché : 0 pour les actions, 1 pour les attaques.
    fn menu(&mut self, m: Mem) -> Option<(usize, usize)> {
        let f = m.w(self.game.waits);
        if !self.waits.contains_key(&f) {
            let direct = (0..2).find(|n| self.reads(m, f, self.game.cursors[*n]));
            // Le combat d'initiation passe par une petite fonction qui appelle la vraie.
            let n = direct.or_else(|| self.callees(m, f).into_iter().find_map(|f| (0..2).find(|n| self.reads(m, f, self.game.cursors[*n]))));
            // Échanger deux attaques ressemble à en choisir une, mais vient toujours après.
            let swap = direct == Some(1) && std::mem::replace(&mut self.chooses, true);
            self.waits.insert(f, n.filter(|_| !swap));
        }
        let n = self.waits[&f]?;
        Some((n, (m.b(self.game.cursors[n]) & 3) as usize))
    }
    /// Cette fonction regarde-t-elle à la fois la manette et ce curseur ?
    fn reads(&self, m: Mem, f: u32, cursor: u32) -> bool {
        let (mut pad, mut found) = (false, false);
        for (a, op) in code(m, f, 0x300) {
            if op & 0xF800 == 0x4800 {
                let v = m.w((a + 4 & !3) + (op as u32 & 0xFF) * 4);
                pad |= v == self.game.keys;
                found |= v == cursor;
            }
        }
        pad && found
    }
    fn callees(&self, m: Mem, f: u32) -> Vec<u32> {
        code(m, f, 0x30).filter_map(|(a, op)| {
            let low = m.h(a + 2) as u32;
            let high = ((op as u32 & 0x7FF) << 21) as i32 >> 9;
            (op & 0xF800 == 0xF000 && low & 0xF800 == 0xF800).then(|| (a + 4).wrapping_add_signed(high) + ((low & 0x7FF) << 1) | 1)
        }).collect()
    }

    fn battle(&mut self, m: Mem) -> Option<Battle> {
        if m.b(self.game.in_battle) & 2 == 0 {
            return None;
        }
        let (mine, enemy) = (self.fighter(m, 0)?, self.fighter(m, 1)?);
        let flags = m.w(self.game.battle_kind);
        let base = self.game.fighters + 0x30;
        let name = |i: u32| m.text(base + i * 0x58, 10);
        let mut foe = self.monster(m, &enemy, name(1), None);
        foe.moves.clear();
        let mine = self.monster(m, &mine, name(0), Some(enemy.types));
        // À deux contre deux, il faut aussi choisir une cible : le jeu garde la main.
        let ready = flags & 1 == 0 && self.pilot.is_none() && self.menu(m).is_some();
        let catch = (flags & 8 == 0).then(|| crate::growth::catch(true, true, m.b(self.tables.stats + enemy.species as u32 * 28 + 8), enemy.hp, enemy.hp_max, foe.status));
        Some(Battle { catch, enemy: foe, mine, trainer: flags & 8 != 0, ready, choose: false, switches: self.game.party_menu != 0, items: false })
    }

    fn place(&self, m: Mem) -> String {
        self.section(m, m.b(self.game.map + 0x14))
    }
    /// Nom d'une région de la carte du monde.
    fn section(&self, m: Mem, id: u8) -> String {
        let id = id as u32;
        let t = self.tables.places;
        match (t, self.game.hoenn) {
            (0, _) => String::new(),
            (_, true) => m.text(m.w(t + id * 8 + 4), 24).trim().to_string(),
            _ if id < 0x58 => String::new(),
            _ => m.text(m.w(t + id * 4), 20).trim().to_string(),
        }
    }

    /// Dessine le lieu entier et l'amorce de ses voisins, comme le jeu les garde en mémoire.
    fn draw(&mut self, m: Mem, colors: &[[u8; 4]]) -> Option<Picture> {
        let (w, h, map) = (m.w(self.game.grid) as usize, m.w(self.game.grid + 4) as usize, m.w(self.game.grid + 8));
        let layout = m.w(self.game.map);
        let sets = [m.w(layout + 0x10), m.w(layout + 0x14)];
        // Rouge Feu donne plus de place au décor commun.
        let (split, first) = if self.game.hoenn { (512, 6) } else { (640, 7) };
        let tiles = sets.map(|s| {
            let a = m.w(s + 4);
            let packed = m.b(s) != 0;
            self.tiles.entry(a).or_insert_with(|| if packed { m.unpack(a) } else { m.from(a).get(..0x5000).map(<[u8]>::to_vec) }.map(Arc::new)).clone()
        });
        let tiles = [tiles[0].clone()?, tiles[1].clone()?];
        let pals: Vec<[u8; 4]> = (0..16 * 16u32).map(|i| {
            let set = sets[(i / 16 >= first) as usize];
            let c = m.h(m.w(set + 8) + i * 2) & 0x7FFF;
            colors.get(c as usize).copied().unwrap_or(rgb15(c))
        }).collect();
        let edge = m.w(layout + 8);
        let (bw, bh) = if self.game.hoenn { (2, 2) } else { (m.b(layout + 0x18).clamp(1, 7) as usize, m.b(layout + 0x19).clamp(1, 7) as usize) };
        let stride = w * 16;
        let mut rgba = vec![0; stride * h * 16 * 4];
        for by in 0..h {
            for bx in 0..w {
                let mut block = (m.h(map + ((by * w + bx) * 2) as u32) & 0x3FF) as u32;
                if block == 0x3FF {
                    // Hors du lieu : le motif de bordure.
                    let (x, y) = (bx + bw * 8 - 7, by + bh * 8 - 7);
                    block = (m.h(edge + ((y % bh * bw + x % bw) * 2) as u32) & 0x3FF) as u32;
                }
                let set = (block >= split) as usize;
                let def = m.w(sets[set] + 12) + (block - set as u32 * split) * 16;
                for cell in 0..8u32 {
                    let t = m.h(def + cell * 2) as u32;
                    let id = t & 0x3FF;
                    let set = (id >= split) as usize;
                    let Some(data) = tiles[set].get((id - set as u32 * split) as usize * 32..).and_then(|d| d.get(..32)) else { continue };
                    let (ox, oy) = (bx * 16 + (cell & 1) as usize * 8, by * 16 + (cell >> 1 & 1) as usize * 8);
                    for y in 0..8 {
                        let row = if t & 0x800 != 0 { 7 - y } else { y };
                        for x in 0..8 {
                            let col = if t & 0x400 != 0 { 7 - x } else { x };
                            let c = (data[row * 4 + col / 2] >> (col % 2 * 4) & 15) as usize;
                            // La couche du bas remplit, celle du haut se superpose.
                            if c != 0 || cell < 4 {
                                let color = if c == 0 { pals[0] } else { pals[(t >> 12) as usize * 16 + c] };
                                rgba[((oy + y) * stride + ox + x) * 4..][..4].copy_from_slice(&color);
                            }
                        }
                    }
                }
            }
        }
        Some(Picture { width: stride, height: h * 16, rgba })
    }

    fn update_map(&mut self, m: Mem, colors: &[[u8; 4]]) -> bool {
        let g = &self.game;
        let (w, h, map) = (m.w(g.grid), m.w(g.grid + 4), m.w(g.grid + 8));
        let layout = m.w(g.map);
        // Bordures de sept cases à gauche et en haut, huit à droite, sept en bas.
        if layout >> 24 != 8 || !(16..=255).contains(&w) || !(15..=255).contains(&h) || w * h > 0x2800 || m.w(layout) + 15 != w || m.w(layout + 4) + 14 != h {
            return false;
        }
        let mut hash = DefaultHasher::new();
        (layout, m.b(g.map + 0x14)).hash(&mut hash);
        m.from(map).get(..(w * h * 2) as usize).hash(&mut hash);
        colors.iter().step_by(997).for_each(|c| c.hash(&mut hash));
        let key = hash.finish();
        self.calm = if key == self.key { 0 } else { self.calm + 1 };
        if self.calm > 2 || key != self.key && self.status.map.is_none() {
            let Some((p, corner)) = self.draw(m, colors).map(trim) else { return false };
            (self.corner, self.key, self.calm) = (corner, key, 0);
            let title = self.place(m);
            self.status.map = Some(Map { place: crate::place_id(&title, &p), origin: [0.0; 2], step: 1.0, title, image: Arc::new(p), version: key, marks: vec![], view: None, spots: Arc::default() });
            self.groves = crate::atlas::groves(&self.grass(m));
        }
        let at = self.saves(m)[0];
        let g = &self.game;
        if let Some(map) = &mut self.status.map {
            let corner = self.corner;
            let mark = |x: i32, y: i32, kind| Mark { x: (x * 16 + 8) as f32 - corner.0 as f32, y: (y * 16 + 8) as f32 - corner.1 as f32, kind };
            map.marks.clear();
            for i in 1..16 {
                let p = g.people + i * 0x24;
                let flags = m.w(p);
                if flags & 1 != 0 && flags >> 13 & 1 == 0 && flags >> 16 & 1 == 0 {
                    map.marks.push(mark(m.h(p + 0x10) as i16 as i32, m.h(p + 0x12) as i16 as i32, MarkKind::Person));
                }
            }
            map.marks.extend(self.far.iter().map(|(x, y)| mark(x + 7, y + 7, MarkKind::Person)));
            map.marks.push(mark(m.h(at) as i16 as i32 + 7, m.h(at + 2) as i16 as i32 + 7, MarkKind::Player));
        }
        true
    }

    // --- Pokédex ---

    fn number(&self, m: Mem, id: u16) -> u16 {
        if (1..=411).contains(&id) && self.tables.national != 0 { m.h(self.tables.national + (id as u32 - 1) * 2) } else { 0 }
    }
    fn by_number(&self, m: Mem, number: u16) -> Option<u16> {
        (1..=411u16).find(|id| self.number(m, *id) == number && number != 0 && number <= 386)
    }

    fn update_dex(&mut self, m: Mem) {
        let [one, two] = self.saves(m);
        let flags: Vec<u8> = (0..52).map(|i| m.b(two + 0x28 + i)).chain((0..52).map(|i| m.b(two + 0x5C + i))).collect();
        if flags != self.flags && self.tables.national != 0 {
            let on = |base: usize, i: usize| flags[base + i / 8] >> (i % 8) & 1 != 0;
            let mut ids = vec![0; 387];
            for id in 1..=411 {
                if let Some(slot) = ids.get_mut(self.number(m, id) as usize) {
                    *slot = id;
                }
            }
            self.status.dex = Arc::new((1..=386usize).filter(|k| ids[*k] != 0).map(|k| {
                let caught = on(0, k - 1);
                Entry { number: k as u16, name: self.species_name(m, ids[k]), seen: caught || on(52, k - 1), caught }
            }).collect());
            self.flags = flags;
        }
        if self.groups.is_none() {
            self.groups = Some(self.find_groups(m, m.b(one + 4), m.b(one + 5)).unwrap_or(0));
        }
        let at = (m.b(one + 4), m.b(one + 5));
        if self.wild_at != Some(at) {
            self.wild_at = Some(at);
            self.status.wild = self.wilds(m).into_iter().filter(|w| w.0 == at).map(|w| w.1).collect();
            self.status.wild.sort_by_key(|w| (w.how, std::cmp::Reverse(w.chance)));
        }
    }

    /// Le lieu en cours est une copie d'une fiche de la cartouche : on remonte de
    /// celle-ci à la table de son groupe, puis à celle de tous les groupes.
    fn find_groups(&self, m: Mem, group: u8, n: u8) -> Option<u32> {
        let head = m.from(self.game.map).get(..16)?.to_vec();
        let word = |w: u32| m.rom.chunks_exact(4).position(|c| c == w.to_le_bytes()).map(|i| 0x0800_0000 + i as u32 * 4);
        let map = 0x0800_0000 + m.rom.chunks_exact(4).enumerate().position(|(i, c)| c == &head[..4] && m.rom[i * 4..].starts_with(&head))? as u32 * 4;
        let list = word(map)? - n as u32 * 4;
        Some(word(list)? - group as u32 * 4)
    }
    fn place_name(&self, m: Mem, (group, n): (u8, u8)) -> String {
        match self.groups {
            Some(t) if t != 0 => self.section(m, m.b(m.w(m.w(t + group as u32 * 4) + n as u32 * 4) + 0x14)),
            _ => String::new(),
        }
    }

    fn icon(&mut self, m: Mem, id: u32) -> Option<Arc<Picture>> {
        let t = self.tables.icons;
        if t == 0 {
            return None;
        }
        self.icons.entry(id as u16).or_insert_with(|| {
            let (data, colors) = (m.unpack(m.w(t + id * 8))?, m.unpack(m.w(t + id * 8 + 4))?);
            if data.len() < 0x120 || colors.len() < 32 {
                return None;
            }
            let rgba = (0..24 * 24).flat_map(|i| {
                let (x, y) = (i % 24, i / 24);
                let c = (data[(y / 8 * 3 + x / 8) * 32 + y % 8 * 4 + x % 8 / 2] >> (x % 2 * 4) & 15) as usize;
                if c == 0 { [0; 4] } else { rgb15(u16::from_le_bytes([colors[c * 2], colors[c * 2 + 1]])) }
            }).collect();
            Some(Arc::new(Picture { width: 24, height: 24, rgba }))
        }).clone()
    }

    fn update_stock(&mut self, m: Mem) {
        let [one, two] = self.saves(m);
        let (items, discs, names) = (self.tables.items, self.tables.discs, self.tables.moves);
        let key = if self.game.key != 0 { m.w(two + self.game.key) as u16 } else { 0 };
        let mut all = vec![];
        let [bag, balls, berries, tms, keys] = self.game.pockets;
        for (title, icon, (at, n), key) in [
            ("Objets", Icon::Bag, bag, key), ("Balls", Icon::Ball, balls, key), ("Objets clés", Icon::Key, keys, key), ("CT et CS", Icon::Disc, tms, key),
            ("Baies", Icon::Leaf, berries, key), ("Rangés au PC", Icon::Pc, self.game.pc, 0),
        ] {
            let things = (0..n).map(|i| one + at + i * 4).map(|p| (m.h(p) as u32, (m.h(p + 2) ^ key) as u32)).filter(|(id, _)| (1..=376).contains(id)).map(|(id, count)| {
                let about = m.text(m.w(items + id * 44 + 20), 120);
                let mut t = Thing { name: m.text(items + id * 44, 14), have: true, count: if icon == Icon::Key { 1 } else { count }, note: String::new(), about, quoted: true, picture: self.icon(m, id) };
                if (289..=346).contains(&id) && discs != 0 {
                    t.note = if id > 338 { format!("CS{:02}", id - 338) } else { format!("CT{:02}", id - 288) };
                    t.name = m.text(names + m.h(discs + (id - 289) * 2) as u32 * 13, 13);
                }
                t
            }).collect();
            all.push(Shelf { title, icon, things });
        }
        const HOENN: [&str; 8] = ["Roche", "Poing", "Dynamo", "Chaleur", "Balancier", "Plume", "Esprit", "Pluie"];
        const KANTO: [&str; 8] = ["Roche", "Cascade", "Foudre", "Prisme", "Âme", "Marais", "Volcan", "Terre"];
        let first = self.game.badges;
        all.push(Shelf { title: "Badges", icon: Icon::Badge, things: (0..8u32).map(|i| {
            let bit = first + i;
            Thing::found(&format!("Badge {}", if self.game.hoenn { HOENN } else { KANTO }[i as usize]), m.b(one + bit / 8) >> (bit % 8) & 1 != 0)
        }).collect() });
        self.status.stock = Arc::new(all);
    }

    fn update_world(&mut self, m: Mem) {
        if self.world.is_none() {
            let places = (self.tables.places & 0x1FF_FFFF) as usize;
            self.world = Some(if places == 0 { None } else {
                Third::new(m.rom, self.game.hoenn, |a| m.unpack(0x0800_0000 + a as u32), |id| self.section(m, id), places)
            });
        }
        let Some(Some(w)) = &self.world else { return };
        self.seen = w.at(m.b(self.game.map + 0x14)).or(self.seen);
        self.status.world = Some(w.world(self.seen.map_or(0, |s| s.0), self.seen.map(|s| s.1), self.place(m)));
    }

    fn wilds(&self, m: Mem) -> Vec<((u8, u8), Wild)> {
        const KINDS: [(&str, &[u8]); 4] = [
            ("Herbe ou grotte", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]), ("En surfant", &[60, 30, 5, 4, 1]), ("Sous les rochers", &[60, 30, 5, 4, 1]),
            ("À la canne", &[70, 30, 60, 20, 20, 40, 40, 15, 4, 1]),
        ];
        let mut out: Vec<((u8, u8), Wild)> = vec![];
        let mut p = self.tables.wild;
        let mut last = None;
        while p != 0 && m.b(p) != 0xFF {
            let place = (m.b(p), m.b(p + 1));
            // Un même lieu peut avoir plusieurs fiches ; seule la première sert d'ordinaire.
            if last != Some(place) {
                let mut list = vec![];
                for (k, (how, odds)) in KINDS.into_iter().enumerate() {
                    let info = m.w(p + 4 + k as u32 * 4);
                    if info == 0 {
                        continue;
                    }
                    let mons = m.w(info + 4);
                    for (i, o) in odds.iter().enumerate() {
                        let a = mons + i as u32 * 4;
                        let how = match (k, i) { (3, 0 | 1) => "À la canne", (3, 2..=4) => "À la super canne", (3, _) => "À la méga canne", _ => how };
                        let number = self.number(m, m.h(a + 2));
                        if number != 0 {
                            meet(&mut list, number, how, m.b(a), m.b(a + 1), *o);
                        }
                    }
                }
                out.extend(list.into_iter().map(|w| (place, w)));
            }
            last = Some(place);
            p += 20;
        }
        out
    }

    /// Évolutions : numéro interne et condition.
    fn evolutions(&self, m: Mem, id: u16) -> Vec<(u16, String)> {
        let t = self.tables.evolutions;
        if t == 0 {
            return vec![];
        }
        (0..5).filter_map(|i| {
            let p = t + id as u32 * 40 + i * 8;
            let (how, with, to) = (m.h(p), m.h(p + 2), m.h(p + 4));
            let item = || nice(&m.text(self.tables.items + with as u32 * 44, 14));
            let text = match how {
                1 => "très heureux".into(), 2 => "très heureux, le jour".into(), 3 => "très heureux, la nuit".into(),
                4 | 13 => format!("niveau {with}"), 5 => "en l'échangeant".into(), 6 => format!("échange, avec {}", item()), 7 => format!("avec {}", item()),
                8 => format!("niveau {with}, attaque plus forte"), 9 => format!("niveau {with}, attaque et défense égales"), 10 => format!("niveau {with}, défense plus forte"),
                11 | 12 => format!("niveau {with}, au hasard"), 14 => format!("niveau {with}, avec une place libre"), 15 => "très beau".into(),
                _ => return None,
            };
            (1..=411).contains(&to).then_some((to, text))
        }).collect()
    }

    // --- Marche ---

    fn cell(&self, x: i32, y: i32) -> Cell {
        ((x + self.corner.0 as i32).div_euclid(16) - 7, (y + self.corner.1 as i32).div_euclid(16) - 7)
    }
    fn pass(&self, m: Mem, a: Cell, b: Cell) -> bool {
        let g = self.game.grid;
        let (w, h, map) = (m.w(g) as i32, m.w(g + 4) as i32, m.w(g + 8));
        let read = |c: Cell| {
            let (x, y) = (c.0 + 7, c.1 + 7);
            ((0..w).contains(&x) && (0..h).contains(&y)).then(|| m.h(map + ((y * w + x) * 2) as u32))
        };
        // Une case au-delà du bord mène au lieu voisin.
        let inside = (-1..=w - 15).contains(&b.0) && (-1..=h - 14).contains(&b.1);
        let (Some(from), Some(to)) = (read(a), read(b)) else { return false };
        // Les hauteurs différentes, comme la terre et l'eau, ne communiquent pas.
        let (e, f) = (from >> 12, to >> 12);
        inside && to & 0xC00 == 0 && to & 0x3FF != 0x3FF && (e == f || matches!(e, 0 | 15) || matches!(f, 0 | 15))
    }
    fn walk(&mut self, m: Mem, pad: &mut Pad) -> bool {
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 || self.status.battle.is_some() || self.key == 0 {
            (self.walk, self.go) = (None, None);
            return false;
        }
        let map = self.status.map.as_ref();
        let people: Vec<Cell> = map.iter().flat_map(|m| &m.marks).filter(|k| k.kind == MarkKind::Person).map(|k| self.cell(k.x as i32, k.y as i32)).collect();
        let one = self.saves(m)[0];
        let (place, at) = (m.h(one + 4) as u64, (m.h(one) as i16 as i32, m.h(one + 2) as i16 as i32));
        if let Some((x, y)) = self.go.take() {
            let to = self.cell(x, y);
            self.walk = Walk::new(place, at, to, people.contains(&to), |a, b| self.pass(m, a, b) && !people.contains(&b));
        }
        let Some(mut w) = self.walk.take() else { return false };
        let Some(button) = w.step(place, at, |a, b| self.pass(m, a, b) && !people.contains(&b)) else { return false };
        if let Some(b) = button {
            pad.set(b, true);
        }
        self.walk = Some(w);
        true
    }

    fn update_facts(&mut self, m: Mem) {
        let g = &self.game;
        let [one, two] = self.saves(m);
        let key = if g.key != 0 { m.w(two + g.key) } else { 0 };
        let won = (0..8).map(|i| {
            let bit = g.badges + i;
            (m.b(one + bit / 8) >> (bit % 8) & 1) << i
        }).sum::<u8>();
        let badges = won.count_ones();
        if self.status.leaders.is_empty() || won != self.won {
            self.status.leaders = Arc::new(self.leaders(m, won));
            self.won = won;
        }
        let caught: u32 = (0..52).map(|i| m.b(two + 0x28 + i).count_ones()).sum();
        let fact = |icon, label, value: String| Fact { icon, label, value };
        self.status.facts = vec![
            fact(Icon::Money, "Argent", format!("{} ¥", m.w(one + g.money) ^ key)),
            fact(Icon::Badge, "Badges", format!("{badges} / 8")),
            fact(Icon::Book, "Pokédex", format!("{caught} / 386")),
            fact(Icon::Time, "Temps de jeu", format!("{} h {:02}", m.h(two + 0xE), m.b(two + 0x10))),
        ];
        let coins = m.h(one + g.coins) ^ key as u16;
        if (1..=9999).contains(&coins) {
            self.status.facts.push(fact(Icon::Coin, "Jetons", coins.to_string()));
        }
        self.status.bag = g.pockets.iter().flat_map(|(at, n)| (0..*n).map(move |i| one + at + i * 4)).filter_map(|p| {
            let id = m.h(p);
            (1..=376).contains(&id).then(|| (m.text(self.tables.items + id as u32 * 44, 14), (m.h(p + 2) ^ key as u16) as u32))
        }).collect();
    }
}

impl Pokemon {
    /// Où se trouve, à l'écran du sac, l'objet de ce rang dans `Status::bag`.
    fn shelf(&self, m: Mem, n: usize) -> Option<(u8, u32)> {
        let one = self.saves(m)[0];
        let g = &self.game;
        g.pockets.iter().zip(g.shown).flat_map(|((at, n), page)| {
            (0..*n).map(move |i| one + at + i * 4).filter(|p| (1..=376).contains(&m.h(*p))).enumerate().map(move |(i, _)| (page, i as u32))
        }).nth(n)
    }
}

impl Guide for Pokemon {
    fn update(&mut self, core: &dyn Core, screen: &Frame) {
        let m = Mem::new(core);
        self.status.battle = self.battle(m);
        self.status.team = (0..6).filter_map(|i| self.member(m, self.game.party + i * 100)).collect();
        let ready = self.status.battle.is_some() || self.update_map(m, core.colors());
        if !ready && self.key == 0 {
            self.auto.update(core, screen);
            self.status.map = self.auto.status().map.clone();
        } else if self.key != 0 || self.status.battle.is_some() {
            self.update_facts(m);
            self.update_dex(m);
            self.update_world(m);
            if self.ticks % 8 == 0 {
                self.update_stock(m);
                self.update_atlas(m);
            }
            self.ticks = self.ticks.wrapping_add(1);
        }
        self.status.walks = self.key != 0;
        self.status.wide = true;
    }
    fn widen(&mut self, core: &dyn Core, screen: &Frame, size: (usize, usize), _relief: bool) -> Option<Picture> {
        let mut wide = std::mem::take(&mut self.wide);
        let picture = self.wide(core, &mut wide, screen, size);
        self.wide = wide;
        picture
    }
    fn portrait(&self, core: &dyn Core, number: u16) -> Option<Picture> {
        let m = Mem::new(core);
        self.draw_species(m, self.by_number(m, number)?)
    }
    fn stored(&self, core: &dyn Core, number: u16) -> Vec<crate::Stored> {
        self.boxes(Mem::new(core), number)
    }
    fn species(&self, core: &dyn Core, number: u16) -> Option<Species> {
        let m = Mem::new(core);
        let id = self.by_number(m, number)?;
        let kinds = self.types(m, id);
        let mut types = vec![typed(kinds[0])];
        if kinds[1] != kinds[0] {
            types.push(typed(kinds[1]));
        }
        let mut places: Vec<(String, Wild)> = vec![];
        for (p, w) in self.wilds(m).into_iter().filter(|w| w.1.number == number) {
            let name = self.place_name(m, p);
            match places.iter_mut().find(|q| q.0 == name && q.1.how == w.how) {
                Some(q) => (q.1.low, q.1.high, q.1.chance) = (q.1.low.min(w.low), q.1.high.max(w.high), q.1.chance.max(w.chance)),
                None => places.push((name, w)),
            }
        }
        places.sort_by_key(|p| std::cmp::Reverse(p.1.chance));
        let s = self.tables.stats + id as u32 * 28;
        Some(Species {
            types, weak: self.weak(m, kinds), places,
            stats: ["PV", "Attaque", "Défense", "Vitesse", "Att. spé.", "Déf. spé."].iter().enumerate().map(|(i, n)| (*n, m.b(s + i as u32))).collect(),
            evolves: self.evolutions(m, id).into_iter().map(|(to, how)| (self.number(m, to), how)).collect(),
            from: (1..=411).find(|i| self.evolutions(m, *i).iter().any(|e| e.0 == id)).map(|i| self.number(m, i)),
            learns: self.learns(m, id), lines: self.lines(m, id),
        })
    }
    fn status(&self) -> &Status {
        &self.status
    }
    fn order(&mut self, order: Order) {
        if let Order::Go(x, y) = order {
            self.go = Some((x, y));
        } else if self.status.battle.as_ref().is_some_and(|b| b.ready) {
            self.pilot = Some(Pilot { order, held: 0, rest: 0, button: Button::A, left: if matches!(order, Order::Item(_)) { 1500 } else { 600 }, done: false, target: None, opened: false, item: None, sure: 0 });
        }
    }
    fn drive(&mut self, core: &dyn Core, pad: &mut Pad) -> bool {
        let m = Mem::new(core);
        let Some(mut p) = self.pilot.take() else {
            return (self.go.is_some() || self.walk.is_some()) && self.walk(m, pad);
        };
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 {
            return false;
        }
        let g = &self.game;
        // Chaque Pokémon a un numéro à lui ; l'écran de l'équipe change leur ordre.
        if let (Order::Switch(n), None) = (p.order, p.target) {
            p.target = Some(m.w(g.party + n as u32 * 100));
        }
        if let (Order::Item(n), None) = (p.order, p.item) {
            p.item = Some(self.shelf(m, n).unwrap_or((9, 0)));
        }
        let g = &self.game;
        let screen = g.party_menu;
        if p.held > 0 {
            p.held -= 1;
            pad.set(p.button, true);
        } else if p.rest > 0 {
            p.rest -= 1;
        } else if !p.done && p.opened && let Some((pocket, rank)) = p.item {
            let [open, cursor, scroll] = g.sack;
            let now = m.b(open);
            let at = (m.h(cursor + now as u32 * 2) + m.h(scroll + now as u32 * 2)) as u32;
            (p.button, p.held, p.rest) = match p.sure {
                0 if now != pocket => (if now < pocket { Button::Right } else { Button::Left }, 4, 40),
                0 if at != rank => (if at < rank { Button::Down } else { Button::Up }, 4, 10),
                // Le choisir, « utiliser », puis sur celui qui se bat, en tête de l'équipe.
                0 => (Button::A, 4, 40),
                1 => (Button::A, 4, 130),
                _ => (Button::A, 4, 8),
            };
            if p.button == Button::A {
                p.sure += 1;
                p.done = p.sure == if pocket == g.shown[1] { 2 } else { 3 };
            }
        } else if !p.done && p.opened {
            let at = m.b(screen + 9) as u32;
            let want = (0..6).find(|i| Some(m.w(g.party + i * 100)) == p.target);
            (p.button, p.held, p.rest) = match want {
                // La fiche s'ouvre sur « échanger » : un second appui suffit.
                Some(w) if w == at && p.button == Button::A && p.left < 400 => { p.done = true; (Button::A, 4, 8) }
                Some(w) if w == at => { p.left = 399; (Button::A, 4, 30) }
                Some(w) => (if at < w { Button::Down } else { Button::Up }, 4, 8),
                None => { p.done = true; (Button::B, 4, 8) }
            };
        } else if !p.done && let Some((menu, at)) = self.menu(m) {
            // Un pas de curseur à la fois. Les deux menus font deux colonnes.
            let want = match (menu, p.order) { (0, Order::Run) => 3, (0, Order::Switch(_)) => 2, (0, Order::Item(_)) => 1, (1, Order::Attack(n)) => n, _ => 0 };
            let press = match (at, want) {
                _ if menu == 1 && !matches!(p.order, Order::Attack(_)) => (Button::B, false),
                (a, w) if a == w => (Button::A, menu == 1 || !matches!(p.order, Order::Attack(_))),
                (a, w) if a % 2 < w % 2 => (Button::Right, false),
                (a, w) if a % 2 > w % 2 => (Button::Left, false),
                (a, w) if a < w => (Button::Down, false),
                _ => (Button::Up, false),
            };
            (p.button, p.held, p.rest, p.done) = (press.0, 4, 8, press.1);
            if p.done && matches!(p.order, Order::Switch(_)) && screen != 0 {
                // L'écran de l'équipe met un bon moment à s'ouvrir.
                (p.done, p.opened, p.rest, p.button) = (false, true, 110, Button::A);
            }
            // Le sac de même. Une poche rangée ailleurs reste au joueur.
            if p.done && matches!(p.order, Order::Item(_)) && self.game.sack[0] != 0 && p.item.is_some_and(|i| i.0 < 9) {
                (p.done, p.opened, p.rest) = (false, true, 140);
            }
        }
        p.left = p.left.saturating_sub(1);
        if p.left > 0 && !(p.done && p.held == 0 && p.rest == 0) {
            self.pilot = Some(p);
        }
        true
    }
}

fn nice(name: &str) -> String {
    name.split(' ').map(|w| w.chars().take(1).chain(w.chars().skip(1).flat_map(char::to_lowercase)).collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// Instructions d'une fonction de la cartouche, jusqu'à son retour.
fn code<'a>(m: Mem<'a>, f: u32, max: u32) -> impl Iterator<Item = (u32, u16)> + 'a {
    let valid = f >> 24 == 8 && f & 1 == 1;
    (0..if valid { max } else { 0 }).map(move |i| (f & !1) + i * 2).map(move |a| (a, m.h(a))).take_while(|(_, op)| op & 0xFF87 != 0x4700)
}

/// À l'intérieur, la bordure est vide : on n'en garde qu'un liseré.
fn trim(p: Picture) -> (Picture, (usize, usize)) {
    const KEEP: usize = 16;
    let (w, h) = (p.width, p.height);
    let edge = 7 * 16;
    let same = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        // Motif répété de 32 pixels : c'est une bordure, pas un voisin.
        let px = |x: usize, y: usize| &p.rgba[(y * w + x) * 4..][..4];
        ys.clone().all(|y| xs.clone().all(|x| px(x, y) == px(xs.start + (x - xs.start) % 32, ys.start + (y - ys.start) % 32)))
    };
    let (mut l, mut t, mut r, mut b) = (0, 0, w, h);
    if same(0..edge, 0..h) { l = edge - KEEP }
    if same(0..w, 0..edge) { t = edge - KEEP }
    if same(w - edge - 16..w, 0..h) { r = w - edge - 16 + KEEP }
    if same(0..w, h - edge..h) { b = h - edge + KEEP }
    let rgba = (t..b).flat_map(|y| p.rgba[(y * w + l) * 4..(y * w + r) * 4].iter().copied()).collect();
    (Picture { width: r - l, height: b - t, rgba }, (l, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Cart(Vec<u8>);
    impl Core for Cart {
        fn info(&self) -> &'static emu_core::SystemInfo { unimplemented!() }
        fn run_frame(&mut self, _: &emu_core::Input, _: &mut Frame) {}
        fn reset(&mut self) {}
        fn configure(&mut self, _: &emu_core::Settings) {}
        fn save_state(&mut self) -> Vec<u8> { vec![] }
        fn load_state(&mut self, _: &[u8]) -> Result<(), String> { Ok(()) }
        fn memory(&self, r: Region) -> &[u8] { if r == Region::Rom { &self.0 } else { &[] } }
    }

    /// CHAMPIONS=dossier de cartouches : les champions de chacune.
    #[test]
    #[ignore = "demande de vraies cartouches"]
    fn shows_the_leaders_of_real_cartridges() {
        for f in std::fs::read_dir(std::env::var("CHAMPIONS").unwrap()).unwrap().flatten() {
            let core = Cart(std::fs::read(f.path()).unwrap());
            let p = open(&core).unwrap();
            let all = p.leaders(Mem::new(&core), 1);
            println!("== {:?}", f.file_name());
            for l in &all { println!("  {} {:?} {}", l.name, l.beaten, l.team.iter().map(|r| format!("{}:{} N{} {}PV {}", r.number, r.name, r.level, r.hp, r.weak.len())).collect::<Vec<_>>().join(", ")) }
            assert!(all.len() > 10 && all.iter().all(|l| l.team.len() > 1));
        }
    }
}
