//! Jeux de rôle : l'équipe et le sac, avec les vrais noms écrits dans la cartouche,
//! donc dans la langue du jeu.

use crate::shelf_disc::{self, File};
use crate::{Hero, Icon, Monster, Shelf, Thing};
use std::cell::OnceCell;
use Icon::{Ammo, Book, Flask, Key, Leaf, Ring, Shield, Star};

/// Comment le jeu écrit ses lettres : premier code, première lettre, nombre ; puis les cas à part.
pub struct Letters { pub(crate) runs: &'static [(u8, char, u8)], pub(crate) odd: &'static [(u8, &'static str)] }

impl Letters {
    pub(crate) fn read(&self, b: &[u8]) -> String {
        let mut t = String::new();
        for b in b {
            if let Some((_, s)) = self.odd.iter().find(|o| o.0 == *b) {
                t += s;
            } else if let Some((first, c, _)) = self.runs.iter().find(|r| (r.0..=r.0 + (r.2 - 1)).contains(b)) {
                t.extend(char::from_u32(*c as u32 + (b - first) as u32));
            }
        }
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Où sont les noms des objets dans la cartouche.
pub enum Names {
    /// Cases de même taille : début, écart, longueur du nom.
    Even(usize, usize, usize),
    /// Noms à la suite, chacun fini par cet octet : début, fin.
    Row(usize, u8),
    /// Adresses des noms sur deux octets : début de la table, début de la banque, fin d'un nom.
    Table(usize, usize, u8),
    /// Pareil, mais un code suivi d'un numéro y remplace un mot d'une autre table : table, banque, code, table des mots.
    Words(usize, usize, u8, usize),
    /// Textes comprimés de Golden Sun : table des arbres, table des blocs, numéro du premier nom.
    Trees(usize, usize, usize),
    /// Textes des Final Fantasy de la Game Boy Advance, en cinq langues.
    Bank(Bank),
    /// Textes comprimés des Fire Emblem.
    Emblem(Emblem),
    /// Dans la mémoire du jeu, dès qu'il les y a mis : les noms, une fois trouvés.
    Live(fn(Read) -> Option<Vec<String>>),
    /// Dans des fichiers du disque : les noms, puis ce que le jeu en dit.
    Disc(fn(File) -> [Vec<String>; 2]),
}

/// La banque de textes et son alphabet, que le jeu écrit lui-même en tête : lettres, chiffres, puis accents.
#[derive(Clone, Copy)]
pub struct Bank {
    /// Adresse du mot « TEXT », et numéro du premier objet.
    at: usize,
    first: usize,
    /// L'alphabet tient dans le premier texte, au lieu d'un texte par lettre.
    line: bool,
    /// Rang du « à » dans l'alphabet.
    accents: usize,
    /// Signes que l'alphabet ne dit pas.
    odd: &'static [(u32, char)],
    /// Combien de langues dans la cartouche, et où le jeu note la langue choisie : anglais, allemand, français, italien, espagnol.
    speeches: usize,
    speech: u32,
}

/// Fire Emblem : les noms sont des numéros de texte, rangés dans les fiches des objets, des héros et des classes.
#[derive(Clone, Copy)]
pub struct Emblem {
    /// L'arbre et son nombre de cases, la table des textes, le nombre de textes et de langues.
    tree: usize,
    nodes: usize,
    texts: usize,
    each: usize,
    speeches: usize,
    /// Fiches : objets, héros, classes.
    items: usize,
    people: usize,
    classes: usize,
    speech: u32,
}

/// Un rayon du sac.
pub enum Bag {
    /// Objet et quantité côte à côte : adresse, cases.
    Pairs(u32, u32),
    /// Pareil, pour une seule sorte d'objets : adresse, cases, premier nom.
    Sort(u32, u32, usize),
    /// Un objet, puis sa sorte et sa quantité dans le même octet : adresse, cases. Chaque sorte a 256 noms.
    Kinds(u32, u32),
    /// Objets d'un côté, quantités de l'autre, pour une seule sorte : adresse des uns, des autres, cases, premier nom.
    Aside(u32, u32, u32, usize),
    /// Objets d'un côté, quantités de l'autre : adresse des uns, des autres, cases.
    Split(u32, u32, u32),
    /// Un objet par case : adresse, cases, code d'une case vide.
    Each(u32, u32, u8),
    /// Une quantité pour chaque objet connu : adresse, nombre, premier nom.
    Counts(u32, u32, usize),
    /// Quantité et objet dans le même octet : adresse, cases, bits de l'objet, code d'une case vide.
    Packed(u32, u32, u8, u8),
    /// Les deux dans un mot, l'objet en bas : adresse, cases, bits de l'objet.
    Words(u32, u32, u32),
    /// Objet et quantité sur deux octets chacun : adresse, cases.
    Wide(u32, u32),
    /// Objets sur deux octets d'un côté, quantités sur un de l'autre : adresse des uns, des autres, cases, premier nom.
    Apart(u32, u32, u32, usize),
    /// Le sac propre à chacun, dans sa fiche : écart, cases, code d'une case vide.
    Carried(u32, u32, u8),
    /// Pareil, un mot par case, avec la quantité et si l'objet est porté : écart, cases.
    Pack(u32, u32),
    /// Un objet tous les tant d'octets : adresse, cases, écart, premier nom, code d'une case vide.
    Loose(u32, u32, u32, usize, u8),
    /// Un bit par objet, le plus fort d'abord : adresse, octets, premier nom.
    Bits(u32, u32, usize),
    /// Rangé à la façon de ce jeu seul : ses objets et leurs quantités.
    Found(fn(Read) -> Vec<(usize, u32)>),
}

/// Qui est dans l'équipe.
pub enum Who {
    /// Chacun a sa place, et sa jauge dit s'il est là.
    Filled,
    /// Liste des présents : adresse, nombre, numéro du premier.
    Listed(u32, u32, u8),
    /// Combien sont présents, puis leurs numéros : adresse du nombre, de la liste.
    Counted(u32, u32),
    /// Groupe de chacun : adresse, bits du groupe, adresse du groupe joué ; zéro là-bas, c'est le premier groupe formé.
    Grouped(u32, u8, u32),
    /// Unités de Fire Emblem : une fiche remplie, ni tombée, ni absente, ni laissée de côté.
    Units,
    /// Présent quand ces bits de la fiche sont à zéro : écart, bits.
    Clear(u32, u8),
    /// Adresses complètes des fiches des présents : adresse de la liste, nombre.
    Linked(u32, u32),
    /// Numéros des présents, chacun écrit aussi dans sa fiche : adresse de la liste, nombre, écart dans la fiche.
    Tagged(u32, u32, u32),
    /// Présent quand cet octet de la fiche n'est pas à 255 : écart.
    Enrolled(u32),
    /// Un bit par personnage, le plus faible d'abord : adresse.
    Flagged(u32),
    /// Adresses des fiches des présents : adresse de la liste, nombre.
    Pointed(u32, u32),
}

/// D'où vient le nom de chacun.
pub enum Called {
    /// Dans la fiche : écart, longueur.
    Inside(u32, u32),
    /// Pareil, fini par ce code : écart, longueur, code.
    Until(u32, u32, u8),
    /// Ailleurs : adresse, écart d'un nom à l'autre, longueur.
    Beside(u32, u32, u32),
    /// Ailleurs, rangé par personnage : écart et bits de son numéro dans la fiche, puis adresse, écart, longueur.
    Numbered(u32, u8, u32, u32, u32),
    /// Dans la cartouche : la fiche de l'unité dit où.
    People,
    /// Toujours le même ; l'octet de la fiche dit lequel, sinon le rang.
    Fixed(Option<(u32, u8)>, &'static [&'static str]),
}

pub struct Team {
    at: u32,
    step: u32,
    seats: u32,
    who: Who,
    called: Called,
    /// Écarts dans la fiche : niveau, vie, vie maximale, magie, magie maximale.
    level: u32,
    /// Ajouté au niveau lu.
    raise: u8,
    hp: (u32, u32),
    /// La vie du moment, quand elle est ailleurs : adresse, écart.
    now: Option<(u32, u32)>,
    /// La magie tient sur un octet.
    low: bool,
    /// La vie aussi.
    tiny: bool,
    /// Armes et objets d'une unité, avec les usages restants : écart, cases.
    arms: Option<(u32, u32)>,
    mp: Option<(u32, u32)>,
    /// Ce qu'il porte : intitulé, écart.
    worn: &'static [(&'static str, u32)],
    /// Premier nom de chacun de ces intitulés, quand les numéros repartent de zéro.
    from: &'static [usize],
    /// Code d'un emplacement vide.
    bare: u8,
    /// L'objet porté tient sur deux octets.
    wide: bool,
    /// Ce qu'il porte en plus, un objet et sa sorte par case, comme dans `Bag::Kinds` : écart, cases.
    extra: (u32, u32),
    /// Ce qu'il porte, quand ce n'est pas écrit dans sa fiche : intitulé, objet, et le nom que le joueur lui a donné.
    kit: Option<fn(Read, u32) -> Vec<(&'static str, usize, String)>>,
    /// Niveau, vie et vie maximale, quand le jeu les calcule au lieu de les garder.
    grown: Option<fn(Read, u32) -> (u8, u16, u16)>,
    /// La magie et son maximum, quand ils ne sont pas dans sa fiche.
    mana: Option<fn(Read, u32) -> (u16, u16)>,
}
const TEAM: Team = Team { at: 0, step: 0, seats: 1, who: Who::Filled, called: Called::Inside(0, 0), level: 0, raise: 0, hp: (0, 0), now: None, low: false, tiny: false, arms: None, mp: None, worn: &[], from: &[], bare: 0, wide: false, extra: (0, 0), kit: None, grown: None, mana: None };

pub struct Sheet {
    pub system: &'static str,
    /// Ce qui la reconnaît dans la cartouche : le titre, ou les noms eux-mêmes, qui changent avec la langue.
    mark: &'static [(usize, &'static [u8])],
    letters: Letters,
    names: Names,
    /// Ce que le jeu dit de chaque objet.
    tales: Option<Names>,
    /// Noms que la cartouche ne range pas avec les autres, à partir de `OWN`.
    own: &'static [&'static str],
    /// L'argent, quand on en est sûr : adresse, octets.
    money: Option<(u32, u8)>,
    team: Option<Team>,
    bags: &'static [Bag],
    /// Rayons, par premier objet.
    shelves: &'static [(usize, &'static str, Icon)],
}

/// Les unités du joueur dans les Fire Emblem.
const EMBLEM: Team = Team { step: 0x48, seats: 62, who: Who::Units, called: Called::People, level: 8, hp: (0x13, 0x12), tiny: true, arms: Some((0x1E, 5)), ..TEAM };
/// Les huit héros des deux Golden Sun.
const CAMELOT: Team = Team { at: 0x2000500, step: 0x14C, who: Who::Flagged(0x2000040), called: Called::Inside(0, 15), level: 0xF, hp: (0x38, 0x34), mp: Some((0x3A, 0x36)), ..TEAM };

pub(crate) const OWN: usize = 512;
/// Jeu sans niveaux : le niveau reste à zéro et ne s'affiche pas.
const NO_LEVEL: u32 = u32::MAX;

const FF6_SHELVES: &[(usize, &str, Icon)] = &[(0, "Armes", Ammo), (90, "Boucliers", Shield), (105, "Coiffes", Shield), (132, "Tenues", Shield), (163, "Outils", Star), (176, "Reliques", Ring), (231, "Objets", Flask)];
pub(crate) const CHRONO: Letters = Letters { runs: &[(0xA0, 'A', 26), (0xBA, 'a', 26), (0xD4, '0', 10)], odd: &[(0xDE, "!"), (0xDF, "?"), (0xE3, "'"), (0xE4, "."), (0xEA, "-"), (0xFF, " ")] };
pub(crate) const FF6: Letters = Letters { runs: &[(0x80, 'A', 26), (0x9A, 'a', 26), (0xB4, '0', 10)], odd: &[(0xBE, "!"), (0xBF, "?"), (0xC0, "/"), (0xC3, "'"), (0xC4, "-"), (0xC5, "."), (0xFE, " "), (0xFF, " ")] };
pub(crate) const ASCII: Letters = Letters { runs: &[(0x20, ' ', 95)], odd: &[] };
/// Les noms des héros dans les Final Fantasy IV et V de la Game Boy Advance.
const PIXEL: Letters = Letters { runs: &[(0, 'A', 26), (0x1A, 'a', 26)], odd: &[(0x3F, "?")] };
const FF4: Letters = Letters { runs: &[(0x42, 'A', 26), (0x5C, 'a', 26), (0x80, '0', 10)], odd: &[(0xC0, "'"), (0xC1, "."), (0xC2, "-"), (0xFF, " ")] };

// Les jeux dont on connaît deux éditions : la fiche complète, reprise plus bas pour l'autre cartouche.
const PAUL: Team = Team { at: 0x7E0AB0, called: Called::Fixed(None, &["Paul"]), level: NO_LEVEL, hp: (0x1E, 0x1A), ..TEAM };
const FF4_SNES: Sheet = Sheet {
    system: "snes", mark: &[(0x7FC0, b"FINAL FANTASY II ")],
    letters: FF4, names: Names::Even(0x78001, 9, 8),
    tales: None, own: &[], money: Some((0x7E16A0, 3)),
    team: Some(Team {
        at: 0x7E1000, step: 0x40, seats: 5, who: Who::Filled,
        called: Called::Fixed(Some((0, 0x1F)), &["", "Cecil", "Kain", "Rydia", "Tellah", "Edward", "Rosa", "Yang", "Palom", "Porom", "Tellah", "Cecil", "Tellah", "Yang", "Cid", "Kain", "Rosa", "Rydia", "Edge", "FuSoYa", "Kain", "Golbez"]),
        level: 2, hp: (7, 9), mp: Some((0xB, 0xD)), worn: &[("Main droite", 0x33), ("Main gauche", 0x35), ("Tête", 0x30), ("Corps", 0x31), ("Bras", 0x32)], ..TEAM
    }),
    bags: &[Bag::Pairs(0x7E1440, 48)],
    shelves: &[(1, "Armes", Ammo), (0x61, "Boucliers", Shield), (0x6D, "Coiffes", Shield), (0x81, "Tenues", Shield), (0x9C, "Bras", Ring), (0xB0, "Objets", Flask), (0xFE, "", Flask)],
};
const FF8_SHEET: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_008.92")],
    letters: ASCII, names: Names::Live(shelf_disc::ff8), tales: None, own: &[], money: Some((0x77E84, 4)),
    team: Some(Team {
        at: 0x77808, step: 0x98, seats: 8, who: Who::Listed(0x77E6C, 3, 0),
        called: Called::Fixed(Some((8, 0xF)), &["Squall", "Zell", "Irvine", "Quistis", "Rinoa", "Selphie", "Seifer", "Edea", "Laguna", "Kiros", "Ward"]),
        level: NO_LEVEL, hp: (0, 0), grown: Some(shelf_disc::ff8_grown), worn: &[("Arme", 9)], from: &[256], bare: 0xFF, ..TEAM
    }),
    bags: &[Bag::Pairs(0x77EBC, 198)],
    shelves: &[(0, "Objets", Flask), (39, "Rouleaux et outils", Star), (101, "Munitions", Ammo), (109, "Matériaux", Leaf), (177, "Magazines", Book), (199, "", Flask)],
};
const FF9_SHEET: Sheet = Sheet {
    system: "psx", mark: &[],
    letters: Letters { runs: &[(0, '0', 10), (0x10, 'A', 26), (0x30, 'a', 26)], odd: &[(0x0B, "-"), (0x0F, " "), (0x7E, "'")] },
    names: Names::Live(shelf_disc::ff9), tales: None, own: &[], money: Some((0x8B7B0, 4)),
    team: Some(Team {
        at: 0x8B28C, step: 0x90, seats: 9, who: Who::Linked(0x8B79C, 4), called: Called::Inside(0, 10),
        level: 0xB, hp: (0x10, 0x18), mp: Some((0x12, 0x1A)), worn: &[("Arme", 0x39), ("Tête", 0x3A), ("Poignet", 0x3B), ("Corps", 0x3C), ("Accessoire", 0x3D)], bare: 0xFF, ..TEAM
    }),
    bags: &[Bag::Pairs(0x8B7C4, 256)],
    shelves: &[(0, "Armes", Ammo), (88, "Poignets", Shield), (112, "Coiffes", Shield), (148, "Tenues", Shield), (192, "Accessoires", Ring), (224, "Pierres", Star), (236, "Objets", Flask), (255, "", Flask)],
};
/// Chaque sorte d'objets a ses propres numéros : on les range à la suite, 256 par sorte.
const BREATH4: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_013.24")],
    letters: ASCII, names: Names::Live(shelf_disc::breath4), tales: None, own: &[], money: Some((0x11AD80, 4)),
    team: Some(Team {
        at: 0x11A94C, step: 0x98, seats: 7, who: Who::Listed(0x11B6AE, 6, 0), called: Called::Inside(0, 9),
        level: 0xA, hp: (0x14, 0x5C), mp: Some((0x18, 0x60)), worn: &[("Arme", 0x80), ("Protection", 0x81), ("Accessoire", 0x82)], from: &[256, 512, 768], ..TEAM
    }),
    bags: &[Bag::Sort(0x11AD98, 256, 0), Bag::Sort(0x11AF98, 256, 256), Bag::Sort(0x11B198, 256, 512), Bag::Sort(0x11B398, 256, 768)],
    shelves: &[(0, "Objets", Flask), (45, "Pêche et trouvailles", Leaf), (88, "Graines", Leaf), (105, "Objets", Flask), (256, "Armes", Ammo), (512, "Protections", Shield), (768, "Accessoires", Ring)],
};
const LEGAIA: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SCUS_942.54")],
    letters: ASCII, names: Names::Live(shelf_disc::legaia), tales: None, own: &[], money: Some((0x8459C, 4)),
    team: Some(Team {
        at: 0x84708, step: 0x414, seats: 3, who: Who::Counted(0x84594, 0x84598), called: Called::Inside(0x2A7, 9),
        level: 0x130, hp: (0x106, 0x104), mp: Some((0x10A, 0x108)), bare: 0,
        worn: &[("Arme", 0x198), ("Arme", 0x199), ("Tête", 0x197), ("Corps", 0x196), ("Pieds", 0x19A), ("Accessoire", 0x19B), ("Accessoire", 0x19C), ("Accessoire", 0x19D)], ..TEAM
    }),
    bags: &[Bag::Pairs(0x85958, 128)],
    shelves: &[(0, "Armes", Ammo), (52, "Coiffes", Shield), (67, "Tenues", Shield), (89, "Bottes", Shield), (106, "Clés", Star), (119, "Objets", Flask), (152, "Clés", Star), (192, "Accessoires", Ring), (253, "Clés", Star)],
};
const XENOGEARS: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_006.64")],
    letters: ASCII, names: Names::Live(|_| None), tales: None, own: &[], money: Some((0x6EF58, 4)),
    team: Some(Team {
        at: 0x6D8EC, step: 0xA4, seats: 11, who: Who::Listed(0x6F368, 3, 0),
        called: Called::Fixed(None, &["Fei", "Elly", "Citan", "Bart", "Billy", "Rico", "Emeralda", "Chu-Chu", "Maria", "Citan", "Emeralda"]),
        level: 0x16, hp: (0, 2), mp: Some((4, 6)), ..TEAM
    }),
    bags: &[], shelves: &[],
};
const BREATH3: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_004.22")],
    letters: ASCII, names: Names::Live(shelf_disc::breath3), tales: None, own: &[], money: Some((0x144F50, 4)),
    team: Some(Team {
        at: 0x144968, step: 0xA4, seats: 8, who: Who::Tagged(0x144F5A, 3, 5), called: Called::Inside(0, 5),
        level: NO_LEVEL, hp: (0x14, 0x1C), grown: Some(shelf_disc::breath3_grown), mp: Some((0x16, 0x1E)), from: &[256, 512, 512, 512, 768, 768],
        worn: &[("Arme", 0xE), ("Bouclier", 0xF), ("Tête", 0x10), ("Corps", 0x11), ("Accessoire", 0x12), ("Accessoire", 0x13)], ..TEAM
    }),
    bags: &[Bag::Aside(0x14504C, 0x14524C, 128, 0), Bag::Aside(0x1450CC, 0x1452CC, 128, 256), Bag::Aside(0x14514C, 0x14534C, 128, 512), Bag::Aside(0x1451CC, 0x1453CC, 128, 768)],
    shelves: &[(0, "Objets", Flask), (256, "Armes", Ammo), (512, "Protections", Shield), (768, "Accessoires", Ring)],
};
const CROSS: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_010.41")],
    letters: Letters { runs: &[(0x28, '0', 10), (0x32, 'A', 26), (0x4C, 'a', 26)], odd: &[(0x20, " "), (0x23, "-"), (0x73, "'")] },
    names: Names::Live(shelf_disc::cross), tales: None, own: &[], money: Some((0x719A8, 4)),
    team: Some(Team {
        at: 0x6EBDE, step: 0xCC, seats: 44, who: Who::Listed(0x719AC, 3, 0), called: Called::Beside(0x719B0, 16, 16),
        level: NO_LEVEL, hp: (0xA2, 0), wide: true,
        worn: &[("Arme", 0xA), ("Corps", 0xC), ("Accessoire", 0xE), ("Accessoire", 0x10), ("Accessoire", 0x12)], ..TEAM
    }),
    bags: &[Bag::Apart(0x712E0, 0x715E0, 384, 0), Bag::Apart(0x71760, 0x718E0, 192, 256)],
    shelves: &[(0, "Matériaux", Leaf), (32, "Armes", Ammo), (150, "Tenues", Shield), (192, "Accessoires", Ring), (256, "Éléments", Star), (353, "Soins", Flask), (364, "Éléments", Star)],
};
const TACTICS: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SCUS_942.21")],
    letters: Letters { runs: &[(0, '0', 10), (0x0A, 'A', 26), (0x24, 'a', 26)], odd: &[(0xFA, " ")] },
    names: Names::Disc(shelf_disc::tactics), tales: None, own: &[], money: Some((0x577CC, 4)),
    team: Some(Team {
        at: 0x57F74, step: 0x100, seats: 20, who: Who::Enrolled(1), called: Called::Until(0xBE, 16, 0xFE),
        level: 0x16, hp: (0, 0), grown: Some(shelf_disc::tactics_grown), bare: 0xFF,
        worn: &[("Main droite", 0x11), ("Main droite", 0x12), ("Main gauche", 0x13), ("Main gauche", 0x14), ("Tête", 0xE), ("Corps", 0xF), ("Accessoire", 0x10)], ..TEAM
    }),
    bags: &[Bag::Counts(0x596E0, 254, 0)],
    shelves: &[(1, "Armes", Ammo), (128, "Boucliers", Shield), (144, "Coiffes", Shield), (172, "Tenues", Shield), (208, "Accessoires", Ring), (240, "Objets", Flask)],
};
const SUIKODEN2: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_009.58")],
    letters: Letters { runs: &[(0x11, 'a', 26), (0x3B, 'A', 26), (0x98, '0', 10)], odd: &[(0x10, " "), (0x66, "."), (0xA6, "'")] },
    names: Names::Live(shelf_disc::suikoden2), tales: None, own: &[], money: Some((0x6A4F8, 4)),
    team: Some(Team {
        at: 0x69892, step: 0x24, seats: 83, who: Who::Listed(0x6A465, 6, 1), called: Called::Beside(0x68921, 9, 9),
        level: 0, hp: (4, 6), worn: &[("Tête", 0x13), ("Corps", 0x19), ("Bouclier", 0x1A)], from: &[256, 256, 256], extra: (0x1B, 3), ..TEAM
    }),
    bags: &[Bag::Kinds(0x6A4AE, 30)],
    shelves: &[(0, "Objets", Flask), (21, "Pierres", Star), (28, "Outils et souvenirs", Key), (256, "Coiffes", Shield), (269, "Tenues", Shield), (294, "Boucliers", Shield), (301, "Accessoires", Ring), (341, "Tenues", Shield), (512, "", Flask)],
};
const VAGRANT: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_010.40")],
    letters: ASCII, names: Names::Disc(shelf_disc::vagrant), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0x11FA58, called: Called::Fixed(None, &["Ashley"]), level: NO_LEVEL, hp: (0, 2), mp: Some((4, 6)), kit: Some(shelf_disc::vagrant_kit), ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::vagrant_bag)],
    shelves: &[(0, "Lames", Ammo), (96, "Gardes d'arme", Ammo), (127, "Boucliers", Shield), (143, "Tenues", Shield), (223, "Accessoires", Ring), (254, "Matériaux", Leaf), (259, "Pierres", Star), (323, "Objets", Flask), (386, "Grimoires", Book), (458, "Clés", Key)],
};
const GRANDIA: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SCUS_944.57")],
    letters: ASCII, names: Names::Disc(shelf_disc::grandia), tales: None, own: &[], money: Some((0x10164, 4)),
    team: Some(Team {
        at: 0x1026C, step: 0x80, seats: 8, who: Who::Listed(0x1016A, 4, 1),
        called: Called::Fixed(None, &["Justin", "Feena", "Sue", "Gadwin", "Rapp", "Milda", "Guido", "Liete"]),
        level: 3, hp: (0xC, 0xA), mp: Some((0x3C, 0x3D)), low: true, wide: true,
        worn: &[("Arme", 0x4C), ("Bouclier", 0x4E), ("Corps", 0x50), ("Tête", 0x52), ("Pieds", 0x54), ("Bijou", 0x56)], ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::grandia_bag)],
    shelves: &[(0, "Objets clés", Key), (36, "Objets", Flask), (65, "Armes", Ammo), (163, "Protections", Shield), (249, "Chaussures", Shield), (273, "Bijoux", Ring), (333, "Objets", Flask)],
};
const DESTINY: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_006.26")],
    letters: ASCII, names: Names::Disc(shelf_disc::destiny), tales: None, own: &[], money: Some((0x1CE76C, 4)),
    team: Some(Team {
        at: 0x1CE0A0, step: 0xAC, seats: 10, who: Who::Listed(0x1CE758, 12, 1), called: Called::Until(0xC, 12, 0),
        level: 2, hp: (0x30, 0x2E), mp: Some((0x36, 0x34)), wide: true,
        worn: &[("Arme", 0x82), ("Corps", 0x84), ("Bouclier", 0x86), ("Tête", 0x88), ("Mains", 0x8A), ("Accessoire", 0x8C), ("Accessoire", 0x8E)], ..TEAM
    }),
    bags: &[Bag::Counts(0x1CE780, 374, 0)],
    shelves: &[(1, "Épées parlantes", Star), (11, "Objets", Flask), (54, "Nourriture", Leaf), (68, "Armes", Ammo), (118, "Tenues", Shield), (138, "Boucliers", Shield), (150, "Coiffes", Shield), (165, "Mains", Shield), (175, "Accessoires", Ring), (225, "Disques", Star), (284, "Objets clés", Key), (309, "Nourriture", Leaf), (346, "Objets clés", Key)],
};
const DESTINY2: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_013.55")],
    letters: ASCII, names: Names::Disc(shelf_disc::destiny2), tales: None, own: &[], money: Some((0x134FD0, 4)),
    team: Some(Team {
        at: 0x1346A4, step: 0xD0, seats: 6, who: Who::Listed(0x134F94, 12, 1), called: Called::Until(0xC, 12, 0),
        level: 2, hp: (0x38, 0x36), mp: Some((0x3E, 0x3C)), wide: true,
        worn: &[("Arme", 0x6A), ("Corps", 0x6C), ("Bouclier", 0x6E), ("Tête", 0x70), ("Accessoire", 0x72), ("Accessoire", 0x74)], ..TEAM
    }),
    bags: &[Bag::Counts(0x134FE0, 364, 0)],
    shelves: &[(1, "Objets", Flask), (30, "Accessoires", Ring), (63, "Armes", Ammo), (123, "Boucliers", Shield), (140, "Armes", Ammo), (185, "Tenues", Shield), (247, "Nourriture", Leaf), (280, "Accessoires", Ring), (290, "Objets", Flask), (306, "Armes", Ammo), (308, "Objets", Flask), (318, "Objets clés", Key)],
};
const SYMPHONY: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_000.67")],
    letters: ASCII, names: Names::Live(shelf_disc::symphony), tales: None, own: &[], money: Some((0x97BF0, 4)),
    team: Some(Team {
        at: 0x97BA0, called: Called::Fixed(None, &["Alucard"]), level: 0x48, hp: (0, 4), mp: Some((0x10, 0x14)),
        worn: &[("Main gauche", 0x60), ("Main droite", 0x64), ("Tête", 0x68), ("Corps", 0x6C), ("Cape", 0x70), ("Accessoire", 0x74), ("Accessoire", 0x78)],
        from: &[0, 0, 169, 169, 169, 169, 169], ..TEAM
    }),
    bags: &[Bag::Counts(0x9798A, 169, 0), Bag::Counts(0x97A33, 90, 169), Bag::Found(shelf_disc::symphony_relics)],
    shelves: &[(1, "Objets", Flask), (4, "Armes", Ammo), (5, "Boucliers", Shield), (17, "Armes", Ammo), (29, "Nourriture", Leaf), (71, "À lancer", Ammo), (83, "Armes", Ammo), (138, "À lancer", Ammo), (139, "Armes", Ammo), (142, "Objets", Flask), (143, "Armes", Ammo), (144, "Objets", Flask), (163, "Armes", Ammo), (166, "Objets", Flask), (167, "Boucliers", Shield), (168, "Armes", Ammo), (169, "Tenues", Shield), (195, "Coiffes", Shield), (217, "Capes", Shield), (226, "Accessoires", Ring), (258, "Tenues", Shield), (300, "Reliques", Star)],
};
const DUNGEON2: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_008.14")],
    // Chaque lettre est précédée d'un octet qui ne s'écrit pas.
    letters: Letters { runs: &[(0xC1, 'A', 26), (0xE1, 'a', 26)], odd: &[] },
    names: Names::Live(shelf_disc::dungeon2), tales: None, own: &[], money: Some((0x103FA8, 4)),
    team: Some(Team { at: 0x1026B8, step: 0x18C, seats: 2, called: Called::Inside(4, 20), level: 3, raise: 1, hp: (0, 0x1C), ..TEAM }),
    bags: &[Bag::Found(shelf_disc::dungeon2_bag)],
    shelves: &[(1, "Livres", Book), (10, "Objets", Flask), (62, "Cartes", Star), (80, "Noix et graines", Leaf), (106, "Pierres d'invocation", Star), (117, "Griffes", Ammo), (155, "Selles", Shield), (184, "Colliers", Ring), (206, "Objets", Flask)],
};
const ORIGINS: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_015.41")],
    letters: Letters { runs: &[(0xA1, 'A', 26), (0xBB, 'a', 26)], odd: &[(0xFB, " ")] },
    names: Names::Live(shelf_disc::origins), tales: None, own: &[], money: Some((0xBE070, 4)),
    team: Some(Team {
        at: 0xBDE54, step: 0x50, seats: 4, called: Called::Until(0, 6, 0xFF), level: 0xA, hp: (0x10, 0x12), grown: Some(shelf_disc::origins_grown),
        worn: &[("Arme", 0x30), ("Bouclier", 0x31), ("Tête", 0x32), ("Corps", 0x33), ("Mains", 0x34)], ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::origins_bag)],
    shelves: &[(1, "Objets clés", Key), (32, "Objets", Flask), (64, "Armes", Ammo), (112, "Tenues", Shield), (128, "Boucliers", Shield), (137, "Coiffes", Shield), (144, "Mains", Shield)],
};
/// Le second jeu du même disque : pas de niveau, et un objet par case.
const ORIGINS2: Sheet = Sheet {
    letters: Letters { runs: &[(0x0A, 'A', 26), (0x24, 'a', 26)], odd: &[(0xF9, " ")] },
    names: Names::Live(shelf_disc::origins2), money: Some((0xAF7C4, 4)),
    team: Some(Team {
        at: 0xAF5E8, step: 0x76, seats: 4, called: Called::Until(2, 6, 0xFF), level: NO_LEVEL, hp: (0xA, 0xC), mp: Some((0xE, 0x10)), grown: Some(shelf_disc::origins2_grown),
        worn: &[("Main droite", 0x1B), ("Main gauche", 0x1C), ("Tête", 0x1D), ("Corps", 0x1E), ("Mains", 0x1F), ("Objet", 0x20), ("Objet", 0x21)], ..TEAM
    }),
    bags: &[Bag::Each(0xAF7D0, 63, 0)],
    shelves: &[(1, "Objets clés", Key), (16, "Objets", Flask), (49, "Boucliers", Shield), (58, "Armes", Ammo), (112, "Coiffes", Shield), (122, "Tenues", Shield), (142, "Mains", Shield), (152, "Parchemins", Book)],
    ..ORIGINS
};
/// Legend of Mana écrit en toutes lettres ce que chacun porte ; le sac n'est pas encore connu.
const LEGEND: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_010.13")],
    letters: Letters { runs: &[(0xA1, 'A', 26), (0xBB, 'a', 26)], odd: &[] },
    names: Names::Live(|_| None), tales: None, own: &[], money: Some((0x43004, 4)),
    team: Some(Team { at: 0x435C8, step: 0x250, seats: 3, called: Called::Until(0, 12, 0), level: 0x20, hp: (0x24, 0x24), kit: Some(shelf_disc::mana_kit), ..TEAM }),
    bags: &[], shelves: &[],
};
const OGRE64: Sheet = Sheet {
    system: "n64", mark: &[(0x20, b"OgreBattle64")],
    letters: ASCII, names: Names::Live(shelf_disc::ogre64), tales: None, own: &[], money: Some((0x196A6C, 4)),
    team: Some(Team { at: 0x193BF8, step: 0x38, seats: 100, called: Called::Until(0, 16, 0), level: 0x13, hp: (0x18, 0x16), grown: Some(shelf_disc::ogre64_grown), kit: Some(shelf_disc::ogre64_kit), ..TEAM }),
    bags: &[Bag::Found(shelf_disc::ogre64_bag)],
    shelves: &[(1, "Armes", Ammo), (135, "Boucliers", Shield), (153, "Tenues", Shield), (220, "Coiffes", Shield), (243, "Livres", Book), (253, "Accessoires", Ring)],
};
/// Tactics Ogre range la troupe en colonnes : tous les niveaux, puis toutes les vies… Une « fiche » est donc un rang.
const OGRE: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_005.60")],
    letters: Letters { runs: &[(0xC5, '0', 10), (0x21, 'A', 26), (0x3B, 'a', 26)], odd: &[(0x20, " ")] },
    names: Names::Live(shelf_disc::ogre), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0x13F9F0, step: 1, seats: 20, called: Called::Numbered(0x244, 0xFF, 0x13D250, 17, 16),
        level: 0, grown: Some(shelf_disc::ogre_grown), mana: Some(shelf_disc::ogre_mana), kit: Some(shelf_disc::ogre_kit), ..TEAM
    }),
    bags: &[], shelves: &[],
};
const PARASITE2: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_010.42")],
    letters: ASCII, names: Names::Live(shelf_disc::parasite2), tales: None, own: &[], money: Some((0x73B94, 4)),
    team: Some(Team {
        at: 0x73BA0, called: Called::Fixed(None, &["Aya"]), level: NO_LEVEL, hp: (0, 2), mp: Some((4, 6)), kit: Some(shelf_disc::parasite2_kit), ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::parasite2_bag)],
    shelves: &[(1, "Objets", Flask), (15, "", Star), (54, "Objets", Flask), (66, "Accessoires d'arme", Star), (96, "Tenues", Shield), (128, "Armes", Ammo), (160, "Munitions", Ammo), (193, "Clés", Key)],
};
const PARASITE: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_006.62")],
    letters: ASCII, names: Names::Live(shelf_disc::parasite), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0xB8A2C, called: Called::Fixed(None, &["Aya"]), level: 0x83DE, raise: 1, hp: (0, 0x10), kit: Some(shelf_disc::parasite_kit), ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::parasite_bag)],
    shelves: &[(1, "Objets", Flask), (29, "Améliorations", Star), (56, "Clés", Key), (63, "Armes", Ammo), (149, "Tenues", Shield), (200, "Clés", Key), (221, "Cartes à échanger", Leaf), (236, "", Flask)],
};
const MANA: Sheet = Sheet {
    system: "snes", mark: &[(0xFFC0, b"Secret of MANA"), (0xA88F9, b"\0\x9C\x8F\x8E\x82\x8F\x8E\0")],
    letters: Letters { runs: &[(0x81, 'a', 26), (0x9B, 'A', 26), (0xB5, '0', 10)], odd: &[(0x80, " "), (0xC2, "'"), (0xD8, "é"), (0xD9, "è")] },
    names: Names::Row(0xA88FA, 0), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0x7EE000, step: 0x200, seats: 3, called: Called::Beside(0x7ECC00, 0xC, 6),
        level: 0x181, raise: 1, hp: (0x182, 0x184), low: true, mp: Some((0x186, 0x187)), ..TEAM
    }),
    bags: &[Bag::Packed(0x7ECC48, 12, 31, 0xFF)],
    shelves: &[(0, "Objets", Flask)],
};
const EVERMORE: Sheet = Sheet {
    system: "snes", mark: &[(0xFFC0, b"SECRET OF EVERMORE"), (0x41770, b"P\xE5tales\0")],
    letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[(0xE4, "è"), (0xE5, "é"), (0xE6, "ê"), (0xEB, "ï"), (0xD5, "ç")] },
    names: Names::Row(0x41770, 0),
    tales: None, own: &["Cire", "Eau", "Vinaigre", "Racine", "Huile", "Champignon", "Poivron", "Météorite", "Calcaire", "Fer", "Poudre", "Graisse", "Plume", "Alcool", "Glace", "Cristal", "Argile", "Soufre", "Os", "Atlas", "Cendre", "Gland"], money: None,
    team: Some(Team {
        at: 0x7E0A35, step: 0x4A, seats: 2, called: Called::Fixed(None, &["Héros", "Chien"]),
        level: 0x1B, hp: (0, 0), now: Some((0x7E4EB3, 0xAE)), ..TEAM
    }),
    bags: &[Bag::Counts(0x7E2315, 8, 0), Bag::Counts(0x7E22FF, 22, OWN)],
    shelves: &[(0, "Objets", Flask), (OWN, "Ingrédients", Leaf)],
};
const LUFIA2: Sheet = Sheet {
    system: "snes", mark: &[(0x7FC0, b"LUFIA II"), (0xF5DD3, b"No equip")],
    letters: ASCII, names: Names::Even(0xF5DD3, 12, 12), tales: None, own: &[], money: Some((0x7E0A8A, 3)),
    team: Some(Team {
        who: Who::Pointed(0x7E0A80, 4), seats: 4, called: Called::Inside(0, 5),
        level: 0xE, hp: (0x11, 0x25), mp: Some((0x13, 0x27)), wide: true, worn: &[("Arme", 0x66), ("Corps", 0x68), ("Bouclier", 0x6A), ("Tête", 0x6C), ("Bague", 0x6E), ("Pierre", 0x70)], ..TEAM
    }),
    bags: &[Bag::Words(0x7E0A8D, 96, 0x1FF)],
    shelves: &[(1, "Objets", Flask), (54, "Armes", Ammo), (164, "Tenues", Shield), (227, "Boucliers", Shield), (272, "Coiffes", Shield), (323, "Bagues", Ring), (361, "Pierres", Star), (394, "Trésors", Key)],
};
const MYSTIC: Sheet = Sheet {
    system: "snes", mark: &[(0x7FC0, b"MYSTIC QUEST LEGEND"), (0x63816, b"\x84\xAB")],
    letters: Letters { runs: &[(0x80, 'A', 26), (0xA0, 'a', 26)], odd: &[(0xFF, " "), (0x9A, "-"), (0xC2, "â"), (0xC5, "è"), (0xC6, "é"), (0xBE, "û")] },
    names: Names::Even(0x63816, 12, 12), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0x7E1000, step: 0x80, seats: 2, called: Called::Inside(0, 8),
        level: 0x10, hp: (0x14, 0x16), ..TEAM
    }),
    bags: &[Bag::Pairs(0x7E0E9E, 4), Bag::Bits(0x7E0EA6, 2, 0), Bag::Bits(0x7E1032, 2, 0x20), Bag::Bits(0x7E1035, 3, 0x2F), Bag::Bits(0x7E1038, 2, 0x14)],
    shelves: &[(0, "Trésors", Key), (0x10, "Objets", Flask), (0x14, "Magie", Star), (0x20, "Armes", Ammo), (0x2F, "Protections", Shield)],
};
const SOUL_BLAZER: Sheet = Sheet {
    system: "snes", mark: &[(0x2D093, b"non %quip%/e\0")],
    letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[
        (0x25, "é"), (0x7B, "è"), (0x5B, "ê"), (0x28, "â"), (0x2A, "ç"), (0x60, "'"), (0x5D, "î"),
        (0x80, "Armure "), (0x85, "Emblème "), (0x88, "Epée "), (0x89, "Herbe "), (0x95, "Pierre "), (0xB0, "de "), (0xB2, "du "), (0xC2, "la "), (0xF7, "une "), (0xF8, "un "),
    ] },
    names: Names::Table(0x2D011, 0x20000, 0), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0x7E1B5E, called: Called::Inside(0x34, 8), level: 0xC, hp: (0x2A, 0x2C),
        worn: &[("Arme", 0), ("Armure", 2), ("Magie", 4), ("Objet", 6)], ..TEAM
    }),
    bags: &[Bag::Each(0x7E1B1E, 0x40, 0)],
    shelves: &[(1, "Armes", Ammo), (9, "Armures", Shield), (17, "Magie", Star), (25, "Objets", Flask), (65, "", Flask)],
};
const ILLUSION: Sheet = Sheet {
    system: "snes", mark: &[(0xFFC0, b"ILLUSION OF TIME FRA"), (0x1DE0F, b"\x8F\xDE\x90\xDE")],
    letters: Letters { runs: &[(0x20, ' ', 32), (0x41, 'A', 58)], odd: &[(0x40, " "), (0x0D, " "), (0x5C, "'"), (0x85, "â"), (0x87, "é"), (0x88, "è"), (0x8C, "ô"), (0x8E, "û")] },
    names: Names::Words(0x1DE0F, 0x10000, 0x10, 0x1F673), tales: Some(Names::Words(0x1E0E8, 0x10000, 0x10, 0x1F673)), own: &[], money: None,
    team: Some(PAUL),
    bags: &[Bag::Each(0x7E0AB4, 16, 0)],
    shelves: &[(1, "Objets", Flask)],
};
const GOLDEN_SUN: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"GOLDEN_SUN_AAGSF")],
    letters: ASCII, names: Names::Trees(0x37634, 0x73914, 364), tales: Some(Names::Trees(0x37634, 0x73914, 95)), own: &[], money: Some((0x2000250, 4)),
    team: Some(Team { seats: 8, ..CAMELOT }), bags: &[Bag::Pack(0xD8, 15)],
    shelves: &[(1, "Armes", Ammo), (75, "Tenues", Shield), (118, "Boucliers", Shield), (127, "Gants", Shield), (145, "Coiffes", Shield), (180, "Objets", Flask), (250, "Chemises", Shield), (256, "Bottes", Shield), (262, "Anneaux", Ring)],
};
const LOST_AGE: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"GOLDEN_SUN_BAGFF")],
    letters: ASCII, names: Names::Trees(0x60F08, 0xA8C58, 607), tales: Some(Names::Trees(0x60F08, 0xA8C58, 146)), own: &[], money: Some((0x2000250, 4)),
    team: Some(Team { at: 0x2000520, seats: 8, ..CAMELOT }), bags: &[Bag::Pack(0xD8, 15)],
    shelves: &[
        (1, "Armes", Ammo), (75, "Tenues", Shield), (118, "Boucliers", Shield), (127, "Gants", Shield), (145, "Coiffes", Shield), (180, "Objets", Flask), (250, "Chemises", Shield), (256, "Bottes", Shield), (262, "Anneaux", Ring),
        (272, "Armes", Ammo), (328, "Tenues", Shield), (353, "Boucliers", Shield), (361, "Gants", Shield), (374, "Coiffes", Shield), (398, "Chemises", Shield), (402, "Bottes", Shield), (409, "Anneaux", Ring), (417, "Objets", Flask),
    ],
};
const KNIGHTS: Team = Team { at: 0x2006078, step: 0x48, seats: 12, who: Who::Listed(0x2006066, 5, 0), called: Called::Beside(0x20063D8, 8, 8), level: 0xB, hp: (0, 2), mp: Some((4, 6)), worn: &[("Main droite", 0x24), ("Main gauche", 0x28), ("Tête", 0x2C), ("Corps", 0x2E), ("Bras", 0x30)], wide: true, ..TEAM };
const FF4_GBA: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FF4ADVANCE\0\0BZ4P")],
    letters: PIXEL, names: Names::Bank(Bank { at: 0x2EA45C, first: 1985, line: false, accents: 102, odd: &[(2, ' '), (0x1E, '\''), (0x32, '-'), (0x60, '+')], speeches: 5, speech: 0x2006072 }), tales: None, own: &[], money: Some((0x200693C, 4)),
    team: Some(KNIGHTS),
    bags: &[Bag::Wide(0x2006564, 168)],
    shelves: &[(1, "Armes", Ammo), (0x61, "Boucliers", Shield), (0x6D, "Coiffes", Shield), (0x81, "Tenues", Shield), (0x9C, "Bras", Ring), (0xB0, "Objets", Flask), (0xFE, "Armes", Ammo), (0x106, "Bras", Ring), (0x10D, "Objets", Flask), (0x116, "Tenues", Shield), (0x120, "Armes", Ammo)],
};
const WARRIORS: Team = Team { at: 0x200D870, step: 0x64, seats: 4, who: Who::Clear(0, 0x40), called: Called::Numbered(0, 7, 0x200DED8, 6, 6), level: 2, hp: (8, 0xA), mp: Some((0xC, 0xE)), worn: &[("Main droite", 0x1A), ("Main gauche", 0x1C), ("Bouclier", 0x16), ("Bouclier", 0x18), ("Tête", 0x10), ("Corps", 0x12), ("Accessoire", 0x14)], bare: 0x80, wide: true, ..TEAM };
const FF5_GBA: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FF5ADVANCE\0\0BZ5P")],
    letters: PIXEL, names: Names::Bank(Bank { at: 0x385F74, first: 3366, line: false, accents: 105, odd: &[(5, ' '), (0x1E, '\''), (0x2D, '-'), (0x61, '+')], speeches: 5, speech: 0x200DEB4 }), tales: None, own: &[], money: Some((0x200DE88, 4)),
    team: Some(WARRIORS),
    bags: &[Bag::Apart(0x200DA00, 0x200DC20, 272, 0)],
    shelves: &[(1, "Armes", Ammo), (0x81, "Protections", Shield), (0xE0, "Objets", Flask)],
};
const FF6_GBA: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FF6ADVANCE\0\0BZ6P")],
    letters: Letters { runs: &[(0x20, 'A', 26), (0x3A, 'a', 26)], odd: &[(0x5F, "?")] },
    names: Names::Bank(Bank { at: 0x800004, first: 395, line: true, accents: 95, odd: &[(1, ' '), (0x2C, '\''), (0x31, '-'), (0x40, '+')], speeches: 5, speech: 0x30027E0 }), tales: None, own: &[], money: Some((0x2001860, 3)),
    team: Some(Team {
        at: 0x2001600, step: 0x25, seats: 16, who: Who::Grouped(0x2001850, 7, 0x2001A6D), called: Called::Inside(2, 6),
        level: 8, hp: (9, 0xB), mp: Some((0xD, 0xF)), worn: &[("Arme", 0x1F), ("Autre main", 0x20), ("Tête", 0x21), ("Corps", 0x22), ("Relique", 0x23), ("Relique", 0x24)], bare: 0xFF, ..TEAM
    }),
    bags: &[Bag::Split(0x2039010, 0x2039130, 288)],
    shelves: FF6_SHELVES,
};
const EMBLEM7: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FIREEMBLEMX\0AE7X")],
    letters: ASCII, names: Names::Emblem(Emblem { tree: 0xC6C238, nodes: 4725, texts: 0xC70C10, each: 4810, speeches: 3, items: 0xCE1D1C, people: 0xCDC908, classes: 0xCDFC4C - 84, speech: 0x2028D74 }), tales: None, own: &[], money: None,
    team: Some(Team { at: 0x202BD50, ..EMBLEM }), bags: &[], shelves: &[],
};
const EMBLEM8: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FIREEMBLEM2PBE8P")],
    letters: ASCII, names: Names::Emblem(Emblem { tree: 0x356004, nodes: 5673, texts: 0x35B8AC, each: 3381, speeches: 5, items: 0xF05DAC, people: 0xEFFFCC, classes: 0xF033AC, speech: 0x2028E74 }), tales: None, own: &[], money: None,
    team: Some(Team { at: 0x202BE4C, ..EMBLEM }), bags: &[], shelves: &[],
};

pub static SHEETS: &[Sheet] = &[
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"CHRONO TRIGGER")],
        letters: CHRONO,
        names: Names::Even(0xC0B5E, 11, 11),
        tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E2600, step: 0x50, seats: 7, who: Who::Listed(0x7E2980, 9, 0), called: Called::Beside(0x7E2C23, 6, 5),
            level: 0x12, hp: (3, 5), mp: Some((7, 9)), worn: &[("Arme", 0x29), ("Tête", 0x27), ("Corps", 0x28), ("Accessoire", 0x2A)], ..TEAM
        }),
        bags: &[Bag::Split(0x7E2400, 0x7E2500, 242)],
        shelves: &[(1, "Armes", Ammo), (91, "Tenues", Shield), (124, "Coiffes", Shield), (149, "Accessoires", Ring), (189, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"FINAL FANTASY 3")],
        letters: FF6, names: Names::Even(0x12B300, 13, 13),
        tales: None, own: &[], money: Some((0x7E1860, 3)),
        team: Some(Team {
            at: 0x7E1600, step: 0x25, seats: 16, who: Who::Grouped(0x7E1850, 7, 0x7E1A6D), called: Called::Inside(2, 6),
            level: 8, hp: (9, 0xB), mp: Some((0xD, 0xF)), worn: &[("Arme", 0x1F), ("Autre main", 0x20), ("Tête", 0x21), ("Corps", 0x22), ("Relique", 0x23), ("Relique", 0x24)], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Split(0x7E1869, 0x7E1969, 255)],
        shelves: FF6_SHELVES,
    },
    FF4_SNES,
    Sheet {
        system: "psx", mark: &[(0, b"SCUS_941.6")],
        letters: Letters { runs: &[(0, ' ', 95)], odd: &[(0xFF, "")] },
        names: Names::Disc(shelf_disc::ff7), tales: None, own: &[], money: Some((0x9D260, 4)),
        team: Some(Team {
            at: 0x9C738, step: 0x84, seats: 9, who: Who::Listed(0x9CBDC, 3, 0), called: Called::Inside(0x10, 12),
            level: 1, hp: (0x2C, 0x38), mp: Some((0x30, 0x3A)), worn: &[("Arme", 0x1C), ("Bracelet", 0x1D), ("Accessoire", 0x1E)], from: &[128, 256, 288], bare: 0xFF, ..TEAM
        }),
        // Une case vide a tous ses bits levés : elle n'a pas de nom.
        bags: &[Bag::Words(0x9CBE0, 320, 0x1FF), Bag::Loose(0x9CE60, 200, 4, 320, 0xFF)],
        shelves: &[(0, "Objets", Flask), (128, "Armes", Ammo), (256, "Bracelets", Shield), (288, "Accessoires", Ring), (320, "Matérias", Star)],
    },
    FF8_SHEET,
    Sheet { mark: &[(0, b"SLUS_009.0")], ..FF8_SHEET },
    Sheet { mark: &[(0, b"SLUS_009.1")], ..FF8_SHEET },
    BREATH4,
    LEGAIA,
    XENOGEARS,
    BREATH3,
    CROSS,
    Sheet { mark: &[(0, b"SLUS_010.80")], ..CROSS },
    VAGRANT,
    GRANDIA,
    Sheet { mark: &[(0, b"SCUS_944.65")], ..GRANDIA },
    DESTINY,
    PARASITE,
    Sheet { mark: &[(0, b"SLUS_006.68")], ..PARASITE },
    DESTINY2,
    Sheet { mark: &[(0, b"SLUS_013.67")], ..DESTINY2 },
    Sheet { mark: &[(0, b"SLUS_013.68")], ..DESTINY2 },
    SYMPHONY,
    DUNGEON2,
    ORIGINS,
    LEGEND,
    OGRE64,
    OGRE,
    PARASITE2,
    Sheet { mark: &[(0, b"SLUS_010.55")], ..PARASITE2 },
    TACTICS,
    SUIKODEN2,
    Sheet { mark: &[(0, b"SLUS_006.69")], ..XENOGEARS },
    Sheet { mark: &[(0, b"SLUS_012.51")], ..FF9_SHEET },
    Sheet { mark: &[(0, b"SLUS_012.9")], ..FF9_SHEET },
    Sheet {
        mark: &[(0x7FC0, b"FINAL FANTASY 2 ")],
        ..FF4_SNES
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"EARTH BOUND")],
        letters: Letters { runs: &[(0x71, 'A', 26), (0x91, 'a', 26), (0x60, '0', 10)], odd: &[(0x50, " "), (0x51, "!"), (0x57, "'"), (0x5D, "-"), (0x5E, "."), (0x5F, "/"), (0x90, "'")] },
        names: Names::Even(0x155000, 39, 25),
        tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E99CE, step: 0x5F, seats: 4, who: Who::Listed(0x7E986F, 6, 1), called: Called::Inside(0, 5),
            level: 5, hp: (0x47, 0xA), mp: Some((0x4D, 0xC)), ..TEAM
        }),
        bags: &[Bag::Carried(0x23, 14, 0)],
        shelves: &[(1, "Objets", Icon::Bag)],
    },
    MANA,
    Sheet {
        mark: &[(0xFFC0, b"Secret of MANA"), (0xAA0E9, b"\0\0\x9D\x81\x8E\x84\x99\0")],
        letters: Letters { runs: &[(0x81, 'a', 26), (0x9B, 'A', 26), (0xB5, '0', 10)], odd: &[(0x80, " "), (0xC2, "'")] },
        names: Names::Row(0xAA0EB, 0),
        ..MANA
    },
    EVERMORE,
    Sheet {
        mark: &[(0xFFC0, b"SECRET OF EVERMORE"), (0x471FB, b"Petals\0")],
        names: Names::Row(0x471FB, 0),
        own: &["Wax", "Water", "Vinegar", "Root", "Oil", "Mushroom", "Mud Pepper", "Meteorite", "Limestone", "Iron", "Gunpowder", "Grease", "Feather", "Ethanol", "Dry Ice", "Crystal", "Clay", "Brimstone", "Bone", "Atlas Amulet", "Ash", "Acorn"], money: None,
        ..EVERMORE
    },
    LUFIA2,
    Sheet {
        mark: &[(0x7FC0, b"Lufia II"), (0xF47E8, b"No equip")],
        names: Names::Even(0xF47E8, 12, 12),
        ..LUFIA2
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"SUPER MARIO RPG"), (0x3A46EF, b"\x7FWeapon")],
        letters: Letters { runs: ASCII.runs, odd: &[(0x7E, "'"), (0x7D, "-"), (0x81, ".")] },
        names: Names::Even(0x3A46F0, 15, 14), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7FF800, called: Called::Fixed(None, &["Mario"]),
            hp: (1, 3), worn: &[("Arme", 0xC), ("Tenue", 0xD), ("Accessoire", 0xE)], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Each(0x7FF882, 29, 0xFF), Bag::Each(0x7FF864, 30, 0xFF), Bag::Each(0x7FF8A0, 15, 0xFF)],
        shelves: &[(5, "Armes", Ammo), (37, "Tenues", Shield), (74, "Accessoires", Ring), (96, "Objets", Flask)],
    },
    MYSTIC,
    Sheet {
        mark: &[(0x7FC0, b"FF MYSTIC QUEST"), (0x64123, b"\x9E\xBF")],
        letters: Letters { runs: &[(0x9A, 'A', 26), (0xB4, 'a', 26)], odd: &[(0xFF, " "), (0xDA, "-"), (0xD1, "'")] },
        names: Names::Even(0x64120, 12, 12),
        ..MYSTIC
    },
    SOUL_BLAZER,
    Sheet {
        mark: &[(0x7FC0, b"SOULBLAZER - 1 USA")],
        letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[(0x60, "'"), (0x85, "Dream "), (0x87, "Green "), (0x91, "The "), (0x97, ""), (0xCB, "of "), (0xD7, "s "), (0xE1, "")] },
        names: Names::Table(0x14F74, 0x8000, 0),
        ..SOUL_BLAZER
    },
    ILLUSION,
    Sheet {
        mark: &[(0xFFC0, b"ILLUSION OF GAIA USA"), (0x1DE9F, b"Red@Jewel")],
        names: Names::Words(0x1DE1E, 0x10000, 0x10, 0x1EB0F), tales: None,
        team: Some(Team { called: Called::Fixed(None, &["Will"]), ..PAUL }),
        ..ILLUSION
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"BREATH OF FIRE 2"), (0x70010, b"Herb\0")],
        letters: ASCII, names: Names::Even(0x70000, 16, 8), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E51E0, step: 0x40, seats: 9, who: Who::Listed(0x7E5050, 4, 9), called: Called::Inside(0, 4),
            level: 7, hp: (8, 0xA), mp: Some((0xC, 0xE)), worn: &[("Arme", 0x16), ("Bouclier", 0x18), ("Corps", 0x1A), ("Tête", 0x1C), ("Accessoire", 0x1E), ("Accessoire", 0x20)], ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E5060, 64)],
        shelves: &[(1, "Objets", Flask), (0x3F, "Accessoires", Ring), (0x57, "Objets", Flask), (0x5C, "Armes", Ammo), (0xB3, "Protections", Shield)],
    },
    GOLDEN_SUN,
    Sheet {
        mark: &[(0xA0, b"Golden_Sun_AAGSE")],
        names: Names::Trees(0x3842C, 0x736B8, 386), tales: Some(Names::Trees(0x3842C, 0x736B8, 117)),
        ..GOLDEN_SUN
    },
    LOST_AGE,
    Sheet {
        mark: &[(0xA0, b"GOLDEN_SUN_BAGFE")],
        names: Names::Trees(0x60C30, 0xA9F54, 607), tales: Some(Names::Trees(0x60C30, 0xA9F54, 146)),
        ..LOST_AGE
    },
    FF4_GBA,
    Sheet {
        mark: &[(0xA0, b"FF4ADVANCE\0\0BZ4E")],
        names: Names::Bank(Bank { at: 0x2E3674, first: 3997, line: false, accents: 9999, odd: &[
            (0x0, ' '), (0x1, 'e'), (0x2, 'o'), (0x3, 't'), (0x4, 'a'), (0x5, 'r'), (0x6, 'n'), (0x7, 's'), (0x8, 'i'), (0x9, 'h'), (0xA, 'l'), (0xD, 'u'), (0xE, 'd'),
            (0xF, 'm'), (0x10, 'y'), (0x11, 'g'), (0x12, 'c'), (0x13, 'w'), (0x15, 'f'), (0x17, 'p'), (0x18, 'b'), (0x19, 'v'), (0x1A, 'I'), (0x1B, 'k'), (0x1C, '\''), (0x1E, 'T'),
            (0x1F, 'S'), (0x21, 'W'), (0x22, 'C'), (0x23, 'A'), (0x24, 'B'), (0x25, 'M'), (0x26, 'H'), (0x27, 'G'), (0x28, 'R'), (0x29, 'Y'), (0x2A, 'D'), (0x2B, 'E'), (0x2C, 'L'),
            (0x2D, 'P'), (0x2E, 'O'), (0x2F, 'N'), (0x30, 'F'), (0x31, '-'), (0x32, 'z'), (0x34, 'K'), (0x37, 'U'), (0x38, 'j'), (0x39, 'x'), (0x40, 'Z'), (0x43, 'q'), (0x4A, 'V'),
            (0x57, 'J'), (0x58, 'X'),
        ], speeches: 1, speech: 0 }),
        letters: Letters { runs: &[(0xA3, 'A', 26), (0xBD, 'a', 26)], odd: &[] },
        team: Some(Team { at: 0x20069F8, who: Who::Listed(0x20069E6, 5, 0), called: Called::Beside(0x2006D58, 8, 8), ..KNIGHTS }),
        bags: &[Bag::Wide(0x2006EE4, 168)],
        money: Some((0x20072BC, 4)),
        ..FF4_GBA
    },
    FF5_GBA,
    Sheet {
        mark: &[(0xA0, b"FF5ADVANCE\0\0BZ5E")],
        names: Names::Bank(Bank { at: 0x36DD58, first: 3311, line: false, accents: 9999, odd: &[(0, ' '), (0x1A, '\''), (0x26, '-')], speeches: 1, speech: 0 }),
        team: Some(Team { at: 0x200DABC, called: Called::Numbered(0, 7, 0x200E124, 6, 6), ..WARRIORS }),
        bags: &[Bag::Apart(0x200DC4C, 0x200DE6C, 272, 0)],
        money: Some((0x200E0D4, 4)),
        ..FF5_GBA
    },
    FF6_GBA,
    Sheet {
        mark: &[(0xA0, b"FF6ADVANCE\0\0BZ6E")],
        names: Names::Bank(Bank { at: 0x1654FC, first: 378, line: true, accents: 9999, odd: &[(0, ' '), (0x33, '-')], speeches: 1, speech: 0 }),
        ..FF6_GBA
    },
    EMBLEM7,
    Sheet {
        mark: &[(0xA0, b"FIREEMBLEME\0AE7E")],
        names: Names::Emblem(Emblem { tree: 0xB7D71C, nodes: 3171, texts: 0xB808AC, each: 4926, speeches: 1, items: 0xBE222C, people: 0xBDCE18, classes: 0xBE015C, speech: 0 }),
        ..EMBLEM7
    },
    EMBLEM8,
    Sheet {
        mark: &[(0xA0, b"FIREEMBLEM2EBE8E")],
        names: Names::Emblem(Emblem { tree: 0x15A72C, nodes: 2903, texts: 0x15D48C, each: 3404, speeches: 1, items: 0x809B10, people: 0x803D30, classes: 0x807110, speech: 0 }),
        ..EMBLEM8
    },
];

/// Fiche et mémoire d'un jeu de rôle connu.
pub struct Rpg { sheet: &'static Sheet, names: Vec<String>, tales: Vec<String>, people: Vec<String>, classes: Vec<String>, kinds: Vec<u8>, live: OnceCell<Vec<String>>, twin: Option<Box<Rpg>> }

/// Les textes d'une cartouche à banque, à partir d'un certain numéro : une liste par langue. Et où le jeu note la langue.
pub(crate) fn texts(system: &str, rom: &[u8], first: usize) -> Option<(Vec<Vec<String>>, u32)> {
    let sheet = SHEETS.iter().find(|s| s.system == system && s.mark.iter().all(|(at, what)| rom.get(*at..).is_some_and(|r| r.starts_with(what))))?;
    let Names::Bank(b) = sheet.names else { return None };
    Some((bank(rom, Bank { first, ..b })?.chunks(OWN).map(<[_]>::to_vec).collect(), if b.speeches > 1 { b.speech } else { 0 }))
}

/// Les textes de Golden Sun, de `first` à `first + n`.
pub(crate) fn branches(rom: &[u8], first: usize, n: usize) -> Option<Vec<String>> {
    let sheet = SHEETS.iter().find(|s| s.system == "gba" && s.mark.iter().all(|(at, what)| rom.get(*at..).is_some_and(|r| r.starts_with(what))))?;
    let Names::Trees(trees, blocks, _) = sheet.names else { return None };
    Some((first..first + n).map(|n| camelot(rom, trees, blocks, n).unwrap_or_default()).collect())
}

pub(crate) type Read<'a> = &'a dyn Fn(u32) -> u8;

impl Rpg {
    /// Son sac se lit.
    pub fn carries(&self) -> bool { !self.sheet.bags.is_empty() }
    pub fn money(&self) -> Option<(u32, u8)> { self.sheet.money }
    /// L'autre jeu du même disque, quand c'est lui qui tourne.
    fn twin(&self, read: Read) -> Option<&Self> { self.twin.as_deref().filter(|_| shelf_disc::origins2_runs(read)) }
    /// La bourse du jeu qui tourne, s'il y en a deux sur le disque.
    pub fn purse(&self, read: Read) -> Option<u32> { self.twin.as_ref()?; self.twin(read).unwrap_or(self).sheet.money.map(|m| m.0) }
    /// `file` : un fichier du disque. Sur une console à disques, le numéro du disque tient lieu de cartouche.
    pub fn new(system: &str, rom: &[u8], file: File) -> Option<Self> {
        let serial = if system == "psx" { shelf_disc::serial(file) } else { vec![] };
        let rom = if system == "psx" { &serial[..] } else { rom };
        let sheet = SHEETS.iter().find(|s| s.system == system && s.mark.iter().all(|(at, what)| rom.get(*at..).is_some_and(|r| r.starts_with(what))))?;
        let (people, classes, kinds) = match sheet.names {
            Names::Emblem(e) => (emblem(rom, e, e.people, 52), emblem(rom, e, e.classes, 84), (0..OWN).map(|i| rom.get(e.items + i * 36 + 7).copied().unwrap_or(9)).collect()),
            _ => (vec![], vec![], vec![]),
        };
        if let Names::Disc(read) = sheet.names {
            let [names, tales] = read(file);
            return Some(Self { sheet, people, classes, kinds, names, tales, live: OnceCell::new(), twin: None });
        }
        // Deux jeux sur un même disque : la mémoire dira lequel tourne.
        let twin = (sheet.mark == ORIGINS.mark).then(|| Box::new(Self { sheet: &ORIGINS2, names: vec![], tales: vec![], people: vec![], classes: vec![], kinds: vec![], live: OnceCell::new(), twin: None }));
        Some(Self { twin, live: OnceCell::new(), sheet, people, classes, kinds, names: names(sheet, &sheet.names, rom), tales: sheet.tales.as_ref().map_or(vec![], |t| names(sheet, t, rom)) })
    }
    fn name(&self, i: usize, read: Read) -> &str {
        if let Names::Live(find) = self.sheet.names {
            if self.live.get().is_none() && let Some(all) = find(read) { let _ = self.live.set(all); }
            return self.live.get().and_then(|l| l.get(i)).map_or("", |n| n);
        }
        // Un jeu en plusieurs langues les range bout à bout.
        let speech = self.speech(read);
        let i = if let Some(k) = speech { i.min(OWN - 1) + OWN * k } else if i >= OWN { return self.sheet.own.get(i - OWN).copied().unwrap_or("") } else { i };
        self.names.get(i).map_or("", |n| n)
    }
    /// Rang de la langue choisie, pour les jeux qui en ont plusieurs.
    fn speech(&self, read: Read) -> Option<usize> {
        match &self.sheet.names {
            Names::Bank(b) => Some((read(b.speech) as usize).min(b.speeches - 1)),
            Names::Emblem(e) => Some((read(e.speech) as usize).min(e.speeches - 1)),
            _ => None,
        }
    }
    /// Nom d'un héros ou d'une classe, d'après l'adresse de sa fiche dans la cartouche.
    fn card(&self, list: &[String], base: usize, step: usize, at: u32, read: Read) -> String {
        let at = u32::from_le_bytes([0, 1, 2, 3].map(|i| read(at + i))).wrapping_sub(0x0800_0000) as usize;
        at.checked_sub(base).map(|a| a / step).filter(|i| *i < OWN).and_then(|i| list.get(i + OWN * self.speech(read)?)).cloned().unwrap_or_default()
    }
    fn seats(&self, t: &Team, read: Read) -> Vec<(u32, u32)> {
        let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]);
        // Rang et adresse de chacun.
        let place = |i: u32| (i, t.at + i * t.step);
        match t.who {
            Who::Filled => (0..t.seats).map(place).collect(),
            Who::Counted(n, at) => (0..(read(n) as u32).min(t.seats)).map(|i| read(at + i) as u32).filter(|i| *i < t.seats).map(place).collect(),
            Who::Listed(at, n, first) => (0..n).map(|i| read(at + i).wrapping_sub(first) as u32).filter(|i| *i < t.seats).map(place).collect(),
            Who::Grouped(at, bits, now) => {
                let group = |i: u32| read(at + i) & bits;
                let now = Some(read(now) & bits).filter(|g| *g != 0).or((0..t.seats).map(group).filter(|g| *g != 0).min());
                (0..t.seats).filter(|i| Some(group(*i)) == now).map(place).collect()
            }
            // État : 4 tombé, 8 laissé de côté, 0x10000 absent.
            Who::Units => (0..t.seats).map(place).filter(|(_, at)| read(at + 3) == 8 && read(at + 0xC) & 0xC == 0 && read(at + 0xE) & 1 == 0).collect(),
            Who::Clear(o, bits) => (0..t.seats).map(place).filter(|(_, at)| read(at + o) & bits == 0).collect(),
            Who::Tagged(at, n, o) => (0..n).map(|i| read(at + i)).filter(|v| *v != 0xFF).filter_map(|v| (0..t.seats).map(place).find(|(_, a)| read(a + o) == v)).collect(),
            Who::Enrolled(o) => (0..t.seats).map(place).filter(|(_, at)| read(at + o) != 0xFF).collect(),
            Who::Flagged(at) => (0..t.seats).filter(|i| read(at + i / 8) >> (i % 8) & 1 != 0).map(place).collect(),
            Who::Linked(at, n) => (0..n).map(|i| (i, u32::from_le_bytes([0, 1, 2, 3].map(|k| read(at + i * 4 + k))) & 0x1F_FFFF)).filter(|(_, a)| *a >= t.at && *a < t.at + t.seats * t.step).collect(),
            Who::Pointed(at, n) => (0..n).map(|i| (i, two(at + i * 2) as u32)).filter(|(_, a)| *a != 0).map(|(i, a)| (i, 0x7E0000 | a)).collect(),
        }
    }
    /// L'équipe ; vide tant que la partie n'a pas commencé.
    pub fn team(&self, read: Read) -> Vec<Monster> {
        if let Some(t) = self.twin(read) { return t.team(read) }
        let Some(t) = &self.sheet.team else { return vec![] };
        let two = |a: u32| u16::from_le_bytes([read(a), read(a + 1)]) & 0x3FFF;
        let one = |a: u32| if t.tiny { read(a) as u16 } else { two(a) };
        self.seats(t, read).into_iter().filter_map(|(i, at)| {
            let (hp, hp_max, level) = (one(t.now.map_or(at + t.hp.0, |(a, step)| a + i * step)), one(at + t.hp.1), if t.level == NO_LEVEL { 0 } else { read(at + t.level).wrapping_add(t.raise) });
            let (level, hp, hp_max) = t.grown.map_or((level, hp, hp_max), |f| f(read, at));
            if hp_max == 0 || hp_max > 9999 || hp > 9999 || t.level != NO_LEVEL && !(1..=99).contains(&level) {
                return None;
            }
            let bytes = |a: u32, n: u32| (0..n).map(|i| read(a + i)).collect::<Vec<_>>();
            let name = match t.called {
                Called::Inside(o, n) => self.sheet.letters.read(&bytes(at + o, n)),
                Called::Until(o, n, end) => self.sheet.letters.read(bytes(at + o, n).split(|c| *c == end).next().unwrap_or(&[])),
                Called::Beside(a, step, n) => self.sheet.letters.read(&bytes(a + i * step, n)),
                Called::Numbered(o, bits, a, step, n) => self.sheet.letters.read(&bytes(a + (read(at + o) & bits) as u32 * step, n)),
                Called::People => if let Names::Emblem(e) = &self.sheet.names { self.card(&self.people, e.people, 52, at, read) } else { String::new() },
                Called::Fixed(by, list) => list.get(by.map_or(i as usize, |(o, bits)| (read(at + o) & bits) as usize))?.to_string(),
            };
            // Sans nom, le jeu est encore en train de le demander.
            if name.is_empty() { return None }
            // Le sac dit lui-même ce qui est porté : le rayon donne l'intitulé.
            let packed = self.sheet.bags.iter().filter_map(|b| match b { Bag::Pack(o, n) => Some(pack(read, at + o, *n)), _ => None }).flatten().filter(|p| p.2)
                .filter_map(|(i, _, _)| Some((self.sheet.shelves.iter().rev().find(|s| s.0 <= i)?.1.trim_end_matches('s'), self.name(i, read).to_string())));
            // La classe d'une unité, puis ce qu'elle porte et combien de fois elle peut encore s'en servir.
            let mut unit = vec![];
            if let (Some((o, n)), Names::Emblem(e)) = (t.arms, &self.sheet.names) {
                unit.push(("Classe", self.card(&self.classes, e.classes, 84, at + 4, read)));
                for (id, left) in (0..n).map(|k| (read(at + o + k * 2) as usize, read(at + o + k * 2 + 1))).filter(|a| a.0 != 0) {
                    let kind = ["Épée", "Lance", "Hache", "Arc", "Bâton", "Magie", "Magie", "Magie"].get(self.kinds[id] as usize).copied().unwrap_or("Objet");
                    unit.push((kind, if left == 0 || self.name(id, read).is_empty() { self.name(id, read).to_string() } else { format!("{}  ·  {left}", self.name(id, read)) }));
                }
            }
            let worn = unit.into_iter().chain(t.worn.iter().enumerate().map(|(k, (what, o))| (*what, if t.wide { two(at + o) as usize } else { read(at + o) as usize }, t.from.get(k).copied().unwrap_or(0))).filter(|(_, i, _)| *i != t.bare as usize && !(t.wide && *i == 0)).map(|(what, i, from)| (what, self.name(i + from, read).to_string()))).chain(packed).chain(t.kit.map_or(vec![], |f| f(read, at)).into_iter().map(|(what, i, own)| (what, if own.is_empty() || own.starts_with(' ') { format!("{}{own}", self.name(i, read)) } else { own }))).chain((0..t.extra.1).filter_map(|k| kind(read, at + t.extra.0 + k * 2)).map(|(i, n)| ("Autre", if n > 1 { format!("{} x{n}", self.name(i, read)) } else { self.name(i, read).to_string() }))).filter(|(_, n)| !n.is_empty()).collect();
            Some(Monster {
                species: name.clone(), name, level, hp, hp_max, status: (hp == 0).then_some("K.-O."), types: vec![], moves: vec![], picture: None, weak: vec![], secret: None,
                hero: Some(Hero { mp: t.mana.map(|f| f(read, at)).or(t.mp.map(|(a, b)| if t.low { (read(at + a) as u16, read(at + b) as u16) } else { (two(at + a), two(at + b)) })).filter(|m| m.1 > 0), worn }),
            })
        }).collect()
    }
    /// Le sac, rangé.
    pub fn shelves(&self, read: Read) -> Vec<Shelf> {
        if let Some(t) = self.twin(read) { return t.shelves(read) }
        let mut have: Vec<(usize, u32)> = vec![];
        let each = |have: &mut Vec<(usize, u32)>, at: u32, n: u32, none: u8| (0..n).map(|i| read(at + i)).filter(|v| *v != none).for_each(|v| match have.iter_mut().find(|h| h.0 == v as usize) {
            Some(h) => h.1 += 1,
            None => have.push((v as usize, 1)),
        });
        for b in self.sheet.bags {
            match *b {
                Bag::Sort(at, n, first) => have.extend((0..n).map(|i| (read(at + i * 2) as usize, read(at + i * 2 + 1) as u32)).filter(|(i, _)| *i > 0).map(|(i, n)| (first + i, n))),
                Bag::Kinds(at, n) => have.extend((0..n).filter_map(|i| kind(read, at + i * 2))),
                Bag::Aside(at, to, n, first) => have.extend((0..n).map(|i| (read(at + i) as usize, read(to + i) as u32)).filter(|(i, _)| *i > 0).map(|(i, n)| (first + i, n))),
                Bag::Pairs(at, n) => have.extend((0..n).map(|i| (read(at + i * 2) as usize, read(at + i * 2 + 1) as u32))),
                Bag::Wide(at, n) => have.extend((0..n).map(|i| at + i * 4).map(|a| (read(a) as usize | (read(a + 1) as usize) << 8, read(a + 2) as u32))),
                Bag::Apart(at, to, n, first) => have.extend((0..n).map(|i| (read(at + i * 2) as usize | (read(at + i * 2 + 1) as usize) << 8, read(to + i) as u32)).filter(|(i, _)| first == 0 || *i > 0).map(|(i, n)| (first + i, n))),
                Bag::Split(at, to, n) => have.extend((0..n).map(|i| (read(at + i) as usize, read(to + i) as u32))),
                Bag::Each(at, n, none) => each(&mut have, at, n, none),
                Bag::Carried(o, n, none) => self.sheet.team.iter().flat_map(|t| self.seats(t, read)).for_each(|(_, at)| each(&mut have, at + o, n, none)),
                Bag::Pack(o, n) => self.sheet.team.iter().flat_map(|t| self.seats(t, read)).flat_map(|(_, at)| pack(read, at + o, n)).for_each(|(i, count, _)| match have.iter_mut().find(|h| h.0 == i) {
                    Some(h) => h.1 += count,
                    None => have.push((i, count)),
                }),
                Bag::Counts(at, n, first) => have.extend((0..n).map(|i| (first + i as usize, read(at + i) as u32))),
                Bag::Packed(at, n, bits, none) => have.extend((0..n).map(|i| read(at + i)).filter(|v| *v != none).map(|v| ((v & bits) as usize, (v >> bits.count_ones()) as u32))),
                Bag::Words(at, n, bits) => have.extend((0..n).map(|i| read(at + i * 2) as u32 | (read(at + i * 2 + 1) as u32) << 8).map(|v| ((v & bits) as usize, v >> bits.count_ones()))),
                Bag::Loose(at, n, step, first, none) => (0..n).map(|i| read(at + i * step)).filter(|v| *v != none).map(|v| first + v as usize).for_each(|v| match have.iter_mut().find(|h| h.0 == v) {
                    Some(h) => h.1 += 1,
                    None => have.push((v, 1)),
                }),
                Bag::Found(f) => f(read).into_iter().for_each(|(i, n)| match have.iter_mut().find(|h| h.0 == i) {
                    Some(h) => h.1 += n,
                    None => have.push((i, n)),
                }),
                Bag::Bits(at, n, first) => have.extend((0..n * 8).filter(|i| read(at + i / 8) & 0x80 >> (i % 8) != 0).map(|i| (first + i as usize, 1))),
            }
        }
        // Ailleurs, un octet au-dessus de 250 veut dire « rien » ; un sac trouvé par le jeu dit de vrais nombres (320 balles).
        let most = if self.sheet.bags.iter().any(|b| matches!(b, Bag::Found(_))) { 9999 } else { 250 };
        have.retain(|(i, n)| (1..=most).contains(n) && !self.name(*i, read).is_empty());
        let s = self.sheet.shelves;
        s.iter().enumerate().filter_map(|(k, (first, title, icon))| {
            // Un rayon sans nom : ce que le jeu range là sans que ce soient des objets.
            if title.is_empty() { return None }
            let end = s.get(k + 1).map_or(usize::MAX, |n| n.0);
            let things: Vec<Thing> = have.iter().filter(|h| (*first..end).contains(&h.0)).map(|(i, n)| Thing { count: *n, about: self.tales.get(*i).cloned().unwrap_or_default(), quoted: *i < OWN || self.sheet.own.is_empty(), ..Thing::found(self.name(*i, read), true) }).collect();
            (!things.is_empty()).then_some(Shelf { title, icon: *icon, things })
        }).collect()
    }
}

/// Un objet et, dans l'octet d'après, sa sorte et sa quantité ; une tenue n'a pas de quantité.
fn kind(read: Read, at: u32) -> Option<(usize, u32)> {
    let (i, k) = (read(at) as usize, read(at + 1));
    (i > 0).then_some(((k >> 4) as usize * 256 + i, (k as u32 & 15).max(1)))
}

/// Cases d'un sac de Golden Sun : objet, quantité, porté ou non.
fn pack(read: Read, at: u32, n: u32) -> Vec<(usize, u32, bool)> {
    (0..n).map(|i| read(at + i * 2) as u32 | (read(at + i * 2 + 1) as u32) << 8).filter(|v| v & 0x1FF != 0).map(|v| ((v & 0x1FF) as usize, (v >> 11) + 1, v & 0x200 != 0)).collect()
}

/// Les noms d'une banque de Final Fantasy, une langue après l'autre.
fn bank(rom: &[u8], b: Bank) -> Option<Vec<String>> {
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    const ACCENTS: &str = "ÀÁÂÄŒÇÈÉÊËÌÍÎÏÑÒÓÔÖÙÚÛÜàáâäœçèéêëìíîïñòóôöùúûüß";
    let far = |a: usize| Some(u32::from_le_bytes(rom.get(a..a + 4)?.try_into().ok()?) as usize);
    // Chaque lettre est un numéro d'ordre, écrit comme un caractère ordinaire.
    let line = |i: usize, speech: usize| {
        let at = b.at + 12 + (i * b.speeches + speech) * 4;
        std::str::from_utf8(rom.get(b.at - 4 + far(at)?..b.at - 4 + far(at + 4)?)?).ok()
    };
    let order: Vec<char> = if b.line { line(0, 0)?.chars().collect() } else { (0..140).filter_map(|i| line(i, 0)?.chars().next()).collect() };
    let mut letters: std::collections::HashMap<char, char> = b.odd.iter().filter_map(|(k, c)| Some((char::from_u32(*k)?, *c))).collect();
    for (rank, c) in LETTERS.chars().enumerate().chain(ACCENTS.chars().enumerate().map(|(i, c)| (b.accents - 23 + i, c))) {
        if let Some(k) = order.get(rank) { letters.entry(*k).or_insert(c); }
    }
    Some((0..b.speeches).flat_map(|speech| (0..OWN).map(move |i| (speech, i))).map(|(speech, i)| {
        line(b.first + i, speech).map_or(String::new(), |t| t.chars().filter_map(|c| letters.get(&c)).collect::<String>().trim().to_string())
    }).collect())
}

/// Les noms d'une suite de fiches de Fire Emblem, une langue après l'autre.
fn emblem(rom: &[u8], e: Emblem, from: usize, step: usize) -> Vec<String> {
    let two = |a: usize| Some(u16::from_le_bytes(rom.get(a..a + 2)?.try_into().ok()?) as usize);
    let text = |n: usize| -> Option<String> {
        let mut at = u32::from_le_bytes(rom.get(e.texts + n * 4..e.texts + n * 4 + 4)?.try_into().ok()?).wrapping_sub(0x0800_0000) as usize;
        let (mut bit, mut node, mut t) = (0, e.nodes - 1, String::new());
        while t.len() < 40 {
            let (left, right) = (two(e.tree + node * 4)?, two(e.tree + node * 4 + 2)?);
            if right == 0xFFFF {
                // Une feuille porte une ou deux lettres ; zéro finit le texte.
                for c in [left & 0xFF, left >> 8] {
                    match c {
                        0 => return Some(t.trim().to_string()),
                        0x20..=0xFF => t.extend(char::from_u32(c as u32)),
                        _ => {}
                    }
                }
                node = e.nodes - 1;
                continue;
            }
            node = if rom.get(at)? >> bit & 1 == 1 { right } else { left };
            (at, bit) = if bit == 7 { (at + 1, 0) } else { (at, bit + 1) };
        }
        None
    };
    (0..e.speeches).flat_map(|k| (0..OWN).map(move |i| (k, i))).map(|(k, i)| two(from + i * step).filter(|n| *n < e.each && i < 256).and_then(|n| text(k * e.each + n)).unwrap_or_default()).collect()
}

/// Un texte de Golden Sun. Chaque lettre se lit dans un arbre choisi par la lettre d'avant ;
/// l'arbre donne le rang de la feuille, et les lettres des feuilles sont rangées à rebours devant lui.
fn camelot(rom: &[u8], trees: usize, blocks: usize, n: usize) -> Option<String> {
    let far = |a: usize| Some(u32::from_le_bytes(rom.get(a..a + 4)?.try_into().ok()?).wrapping_sub(0x0800_0000) as usize);
    let two = |a: usize| Some(u16::from_le_bytes(rom.get(a..a + 2)?.try_into().ok()?) as usize);
    let (mut at, mut size) = (far(blocks + n / 256 * 8)?, far(blocks + n / 256 * 8 + 4)?);
    for _ in 0..n % 256 {
        while *rom.get(size)? == 255 {
            (at, size) = (at + 255, size + 1);
        }
        (at, size) = (at + rom[size] as usize, size + 1);
    }
    let bit = |base: usize, i: &mut usize| { let b = rom.get(base + *i / 8)? >> (*i % 8) & 1; *i += 1; Some(b == 1) };
    let (base, offsets) = (far(trees)?, far(trees + 4)?);
    let (mut text, mut last, mut read) = (String::new(), 0, 0);
    while text.len() < 160 {
        let tree = base + Some(two(offsets + last * 2)?).filter(|o| *o != 0x8000)?;
        let (mut node, mut leaf) = (0, 0);
        while !bit(tree, &mut node)? {
            if bit(at, &mut read)? {
                // À droite : toute la branche de gauche se saute.
                let mut open = 1;
                while open > 0 {
                    if bit(tree, &mut node)? { (open, leaf) = (open - 1, leaf + 1) } else { open += 1 }
                    if leaf > 4096 { return None }
                }
            }
        }
        let v = two(tree.checked_sub(2 + leaf * 12 / 8)?)?;
        let c = if leaf % 2 == 1 { v & 0xFFF } else { v >> 4 };
        match c {
            0 => return Some(if text.trim_matches('?').is_empty() { String::new() } else { text.trim().to_string() }),
            3 => text.push(' '),
            0xBD => text.push('Œ'),
            0xBE => text.push('œ'),
            0x20..=0xFF => text.extend(char::from_u32(c as u32)),
            _ => {}
        }
        last = c & 0xFF;
    }
    Some(text)
}

/// Tous les noms, lus une fois pour toutes.
fn names(s: &Sheet, from: &Names, rom: &[u8]) -> Vec<String> {
    let read = |b: &[u8]| s.letters.read(b);
    let upto = |at: usize, end: u8| rom.get(at..).map(|r| &r[..r.iter().take(40).position(|b| *b == end).unwrap_or(0)]).unwrap_or(&[]);
    match *from {
        Names::Disc(_) | Names::Live(_) => vec![],
        Names::Bank(b) => bank(rom, b).unwrap_or_default(),
        Names::Emblem(e) => emblem(rom, e, e.items, 36),
        Names::Trees(trees, blocks, first) => (first..first + OWN).map(|n| camelot(rom, trees, blocks, n).unwrap_or_default()).collect(),
        Names::Even(at, step, n) => (0..OWN).map(|i| rom.get(at + i * step..at + i * step + n).map_or(String::new(), |b| read(&b[..b.iter().position(|b| *b == 0).unwrap_or(n)]))).collect(),
        Names::Row(at, end) => {
            let mut at = at;
            (0..OWN).map(|_| { let b = upto(at, end); at += b.len() + 1; read(b) }).collect()
        }
        Names::Words(at, bank, code, words) => {
            let find = |table: usize, i: usize| rom.get(table + i * 2..table + i * 2 + 2).map_or(&[][..], |p| upto(bank + u16::from_le_bytes([p[0], p[1]]) as usize, 0));
            (0..OWN).map(|i| {
                let (mut line, mut raw) = (vec![], find(at, i).iter());
                while let Some(b) = raw.next() {
                    if *b != code { line.push(*b) } else if let Some(n) = raw.next() { line.extend(find(words, *n as usize)) }
                }
                read(&line)
            }).collect()
        }
        Names::Table(at, bank, end) => (0..OWN).map(|i| rom.get(at + i * 2..at + i * 2 + 2).map_or(String::new(), |p| read(upto(bank + u16::from_le_bytes([p[0], p[1]]) as usize, end)))).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn game(system: &str, title: &str) -> &'static Sheet {
        SHEETS.iter().find(|s| s.system == system && s.mark[0].1.starts_with(title.as_bytes())).unwrap()
    }
    /// Cartouche inventée : le titre, et les noms donnés rangés comme dans le jeu.
    fn rom(s: &Sheet, items: &[(usize, &[u8])]) -> Vec<u8> {
        let mut rom = vec![0; 0x400000];
        s.mark.iter().for_each(|(at, what)| rom[*at..at + what.len()].copy_from_slice(what));
        let Names::Even(at, step, _) = s.names else { panic!() };
        items.iter().for_each(|(i, n)| rom[at + i * step..at + i * step + n.len()].copy_from_slice(n));
        rom
    }

    #[test]
    fn reads_the_team_and_the_bag_of_chrono_trigger() {
        let r = Rpg::new("snes", &rom(game("snes", "CHRONO"), &[(1, &[0xB6, 0xC8, 0xC8, 0xBD]), (0xBD, &[0xB3, 0xC8, 0xC7])]), &|_| None).unwrap();
        let mut ram: HashMap<u32, u8> = (0..9).map(|i| (0x7E2980 + i, 0x80)).collect();
        let empty = ram.clone();
        assert!(r.team(&|a| *empty.get(&a).unwrap_or(&0)).is_empty());
        ram.extend([(0x7E2980, 0), (0x7E2603, 60), (0x7E2605, 70), (0x7E2607, 8), (0x7E2609, 8), (0x7E2612, 1), (0x7E2629, 1), (0x7E2C23, 0xA0), (0x7E2C24, 0xBB)]);
        ram.extend([(0x7E2400, 0xBD), (0x7E2500, 5), (0x7E2401, 0xBD), (0x7E2501, 0)]);
        let read = |a: u32| *ram.get(&a).unwrap_or(&0);
        let team = r.team(&read);
        assert_eq!((team.len(), team[0].name.as_str(), team[0].hp, team[0].hp_max, team[0].level), (1, "Ab", 60, 70, 1));
        let h = team[0].hero.as_ref().unwrap();
        assert_eq!((h.mp, h.worn.clone()), (Some((8, 8)), vec![("Arme", "Wood".to_string())]));
        let bag = r.shelves(&read);
        assert_eq!((bag.len(), bag[0].title, bag[0].things.len(), bag[0].things[0].count), (1, "Objets", 1, 5));
    }

    #[test]
    fn reads_an_item_and_its_count_in_one_word() {
        let r = Rpg::new("snes", &rom(game("snes", "LUFIA II"), &[(4, b"Ex-Potion"), (300, b"Fury ribbon")]), &|_| None).unwrap();
        // 5 potions, puis un ruban dont le numéro dépasse un octet.
        let ram = HashMap::from([(0x7E0A8D, 4u8), (0x7E0A8E, 5 << 1), (0x7E0A8F, 44), (0x7E0A90, 1 << 1 | 1)]);
        let bag = r.shelves(&|a| *ram.get(&a).unwrap_or(&0));
        let all: Vec<_> = bag.iter().map(|s| (s.title, s.things[0].count)).collect();
        assert_eq!(all, [("Objets", 5), ("Coiffes", 1)]);
    }

    #[test]
    fn ignores_an_unknown_cartridge() {
        assert!(Rpg::new("snes", &vec![0; 0x400000], &|_| None).is_none());
        assert!(Rpg::new("snes", &[], &|_| None).is_none());
        assert!(Rpg::new("nes", &rom(game("snes", "CHRONO"), &[]), &|_| None).is_none());
    }

    /// Cartouche inventée, avec des morceaux posés à leur adresse.
    fn cart(title: &str, parts: &[(usize, &[u8])]) -> Rpg {
        let s = game("gba", title);
        let mut rom = vec![0; 0x1000000];
        for (at, what) in s.mark.iter().chain(parts) {
            rom[*at..at + what.len()].copy_from_slice(what);
        }
        Rpg::new("gba", &rom, &|_| None).unwrap()
    }
    fn far(at: usize) -> [u8; 4] {
        (0x0800_0000 + at as u32).to_le_bytes()
    }

    #[test]
    fn follows_the_language_of_final_fantasy() {
        // Une lettre par texte, puis le même objet en anglais et en français.
        let mut parts: Vec<(usize, Vec<u8>)> = vec![];
        let mut at = 0x400000;
        let letters = (0..140usize).map(|i| (i * 5, vec![i as u32]));
        for (k, text) in letters.chain([((3366 + 0xE0) * 5, vec![4, 53]), ((3366 + 0xE0) * 5 + 2, vec![4, 112])]) {
            let raw: String = text.iter().map(|i| char::from_u32(0x100 + i).unwrap()).chain(['\r']).collect();
            let start = (at - 0x385F70) as u32;
            parts.push((at, raw.clone().into_bytes()));
            parts.push((0x385F74 + 12 + k * 4, [start.to_le_bytes(), (start + raw.len() as u32).to_le_bytes()].concat()));
            at += raw.len();
        }
        let r = cart("FF5", &parts.iter().map(|(a, b)| (*a, &b[..])).collect::<Vec<_>>());
        for (speech, name) in [(0, "E1"), (2, "Eé")] {
            let ram = HashMap::from([(0x200DEB4, speech), (0x200DA00, 0xE0), (0x200DC20, 3)]);
            let bag = r.shelves(&|a| *ram.get(&a).unwrap_or(&0));
            assert_eq!((bag[0].title, bag[0].things[0].name.as_str(), bag[0].things[0].count), ("Objets", name, 3));
        }
    }

    #[test]
    fn reads_the_units_of_fire_emblem() {
        let (tree, texts, items, people, classes) = (0xC6C238, 0xC70C10, 0xCE1D1C, 0xCDC908, 0xCDFC4C - 84);
        let r = cart("FIREEMBLEMX", &[
            // Racine, puis « Ab », fin, embranchement, « Cd ».
            (tree + 4724 * 4, &[2, 0, 1, 0]), (tree, b"Ab\xFF\xFF\0\0\xFF\xFF\x03\0\x04\0"), (tree + 8, &[0, 0, 3, 0]), (tree + 12, b"Cd\xFF\xFF"),
            (texts + 4, &far(0x800000)), (texts + 4811 * 4, &far(0x800001)), (0x800000, &[0b100, 0b110]),
            (items + 36, &[1]), (people + 52, &[1]), (classes + 84, &[1]),
        ]);
        let mut ram: HashMap<u32, u8> = HashMap::from([(0x202BD58, 1), (0x202BD63, 13), (0x202BD62, 16), (0x202BD6E, 1), (0x202BD6F, 46)]);
        ram.extend(far(people + 52).into_iter().chain(far(classes + 84)).enumerate().map(|(i, b)| (0x202BD50 + i as u32, b)));
        for (speech, name) in [(0, "Ab"), (1, "Cd")] {
            ram.insert(0x2028D74, speech);
            let team = r.team(&|a| *ram.get(&a).unwrap_or(&0));
            assert_eq!((team.len(), team[0].name.as_str(), team[0].hp, team[0].hp_max), (1, name, 13, 16));
            assert_eq!(team[0].hero.as_ref().unwrap().worn, [("Classe", name.to_string()), ("Épée", format!("{name}  ·  46"))]);
        }
        // Une unité tombée ne compte plus.
        ram.insert(0x202BD5C, 4);
        assert!(r.team(&|a| *ram.get(&a).unwrap_or(&0)).is_empty());
    }

    #[test]
    fn reads_the_trees_and_the_bag_of_golden_sun() {
        let mut offsets = vec![0; 0x84];
        offsets[0x82] = 0x10;
        // Deux feuilles (B, A), puis après A une seule : la fin.
        let r = cart("GOLDEN_SUN_A", &[
            (0x37634, &[far(0x800100), far(0x800200)].concat()), (0x800200, &offsets), (0x8000FD, &[0x41, 0x20, 0x04, 0b110]), (0x800110, &[1]),
            (0x73914 + 8, &[far(0x800300), far(0x800400), far(0x800300), far(0x800400)].concat()), (0x800300, &[1]),
        ]);
        let ram = HashMap::from([(0x2000040, 1), (0x2000500, b'I'), (0x200050F, 5), (0x2000534, 30), (0x2000538, 20), (0x20005D8, 1), (0x20005D9, 2), (0x20005DA, 180), (0x20005DB, 2 << 3)]);
        let read = |a: u32| *ram.get(&a).unwrap_or(&0);
        let team = r.team(&read);
        assert_eq!((team[0].name.as_str(), team[0].hp, team[0].hp_max), ("I", 20, 30));
        assert_eq!(team[0].hero.as_ref().unwrap().worn, [("Arme", "A".to_string())]);
        let bag: Vec<_> = r.shelves(&read).iter().map(|s| (s.title, s.things[0].count)).collect();
        assert_eq!(bag, [("Armes", 1), ("Objets", 3)]);
    }

    #[test]
    fn puts_whole_words_back_in_illusion_of_time() {
        let s = game("snes", "ILLUSION");
        let mut rom = vec![0; 0x400000];
        for (at, what) in s.mark.iter().chain(&[(0x1DE90, &b"\x10\x03@bleue\0"[..]), (0x1F679, &[0, 0xF7]), (0x1F700, b"Herbe\0")]) {
            rom[*at..at + what.len()].copy_from_slice(what);
        }
        let ram = HashMap::from([(0x7E0AB4, 1)]);
        assert_eq!(Rpg::new("snes", &rom, &|_| None).unwrap().shelves(&|a| *ram.get(&a).unwrap_or(&0))[0].things[0].name, "Herbe bleue");
    }

    #[test]
    fn tells_two_editions_apart() {
        for (i, a) in SHEETS.iter().enumerate() {
            assert!(SHEETS[i + 1..].iter().all(|b| a.system != b.system || a.mark != b.mark), "{:?}", a.mark[0]);
        }
        // Le même jeu ne range pas son argent au même endroit en Europe et en Amérique.
        assert_ne!(game("gba", "FF5ADVANCE\0\0BZ5P").money, game("gba", "FF5ADVANCE\0\0BZ5E").money);
    }

    #[test]
    fn keeps_shelves_in_order() {
        for s in SHEETS {
            assert!(s.shelves.windows(2).all(|w| w[0].0 < w[1].0), "{:?}", s.mark[0]);
        }
    }
}
