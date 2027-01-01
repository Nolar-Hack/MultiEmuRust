//! Jeux de rôle : l'équipe et le sac, avec les vrais noms écrits dans la cartouche,
//! donc dans la langue du jeu.

use crate::shelf_disc::{self, File};
use crate::{Hero, Icon, Monster, Shelf, Thing};
use std::cell::OnceCell;
use Icon::{Ammo, Book, Flask, Key, Leaf, Ring, Shield, Star, Sword};

/// Comment le jeu écrit ses lettres : premier code, première lettre, nombre ; puis les cas à part.
pub struct Letters { pub(crate) runs: &'static [(u8, char, u8)], pub(crate) odd: &'static [(u8, &'static str)] }

/// « か゛ » devient « が » : le signe suit sa lettre (゛ ゜) ou la précède (U+3099, U+309A).
fn voiced(t: &str) -> String {
    let (mut out, mut wait) = (String::new(), 0);
    for c in t.chars() {
        match c {
            '\u{3099}' => wait = 1, '\u{309A}' => wait = 2,
            '゛' | '゜' => if let Some(last) = out.pop() { out.extend(char::from_u32(last as u32 + if c == '゛' { 1 } else { 2 })) },
            _ => out.extend(char::from_u32(c as u32 + std::mem::take(&mut wait))),
        }
    }
    out
}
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
        if t.contains(['\u{3099}', '\u{309A}', '゛', '゜']) { t = voiced(&t) }
        // Un dessin mis devant le nom se lit après lui : « Long Sword ».
        if let Some((what, rest)) = t.strip_prefix('\u{1}').and_then(|t| t.split_once(' ')) { t = format!("{rest} {what}") }
        // Le dessin répète parfois le nom : « Club Club ».
        let mut words: Vec<&str> = t.split_whitespace().collect();
        words.dedup();
        words.join(" ")
    }
}

/// Où sont les noms des objets dans la cartouche.
pub enum Names {
    /// Cases de même taille : début, écart, longueur du nom.
    Even(usize, usize, usize),
    /// Noms à la suite, chacun fini par cet octet : début, fin.
    Row(usize, u8),
    /// Noms à la suite, chacun précédé de sa longueur : début, nombre.
    Sized(usize, usize),
    /// Pareil que `Row`, quand le numéro 0 veut dire « rien ».
    Late(usize, u8),
    /// Adresses des noms sur deux octets : début de la table, début de la banque, fin d'un nom.
    Table(usize, usize, u8),
    /// Pareil, mais tous les noms ont la même longueur, sans code de fin : début de la table, début de la banque, longueur.
    Cells(usize, usize, usize),
    /// Pareil, l'adresse étant au début de la fiche de chaque objet : début des fiches, écart, début de la banque de 16 Ko, fin d'un nom.
    Spread(usize, usize, usize, u8),
    /// Adresses complètes des noms, chacune ouvrant une fiche : début, écart, nombre de langues ; au-delà d'une, elle mène aux adresses du nom dans chaque langue, et le jeu note la langue choisie à l'adresse finale.
    Deep(usize, usize, usize, u32),
    /// Pareil que `Table`, mais un code suivi d'un numéro y remplace un mot d'une autre table : table, banque, code, table des mots.
    Words(usize, usize, u8, usize),
    /// Pareil que `Words` avec plusieurs dictionnaires : table, banque, fin, chaque code et sa table, code à sauter avec l'octet qui le suit.
    Coded(usize, usize, u8, &'static [(u8, usize)], u8),
    /// Une autre table, sans ses noms vides.
    Dense(&'static Names),
    /// Adresses complètes des noms, une table par langue : début, écart d'une langue à l'autre, adresse de la langue, ce que le jeu y écrit pour chacune.
    Tongues(usize, usize, u32, &'static [u8]),
    /// Une table par langue, n'importe où : adresse de la langue, ce que le jeu y écrit pour chacune.
    Speeches(&'static [Names], u32, &'static [u8]),
    /// Lus par une fonction, une fois par langue : adresse de la langue, ce que le jeu y écrit pour chacune.
    Told(fn(&[u8], usize) -> Vec<String>, u32, &'static [u8]),
    /// Deux tables l'une après l'autre : la première, combien de noms on y prend, la seconde.
    Both(&'static Names, usize, &'static Names),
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
    /// Pareil, le plus fort d'abord.
    Marked(u32),
    /// Rang du dernier présent, puis leurs numéros, sur deux octets chacun : adresse du rang, de la liste.
    Ranked(u32, u32),
    /// Adresses des fiches des présents : adresse de la liste, nombre.
    Pointed(u32, u32),
    /// Présent quand la fonction le dit de sa fiche.
    Seen(fn(Read, u32) -> bool),
    /// Rang et adresse de chacun, donnés par la fonction.
    Drawn(fn(Read) -> Vec<(u32, u32)>),
}

/// D'où vient le nom de chacun.
pub enum Called {
    /// Dans la fiche : écart, longueur.
    Inside(u32, u32),
    /// Pareil, fini par ce code : écart, longueur, code.
    Until(u32, u32, u8),
    /// Dans la fiche, en grandes lettres de deux octets : écart, nombre.
    Full(u32, u32),
    /// Ailleurs : adresse, écart d'un nom à l'autre, longueur.
    Beside(u32, u32, u32),
    /// Ailleurs, rangé par personnage : écart et bits de son numéro dans la fiche, puis adresse, écart, longueur.
    Numbered(u32, u8, u32, u32, u32),
    /// Dans la cartouche : la fiche de l'unité dit où.
    People,
    /// Toujours le même ; l'octet de la fiche dit lequel, sinon le rang.
    Fixed(Option<(u32, u8)>, &'static [&'static str]),
    /// Adresse complète du nom en tête de fiche, dans la mémoire ou dans ce morceau de la cartouche ; la fonction lit ses lettres.
    Signed(usize, usize, fn(&[u8]) -> String),
    /// Pareil, quand la fonction donne l'adresse : au-delà de `ROM`, c'est un écart dans ce morceau de la cartouche ; au-delà de `NTH`, le rang d'un mot fini par zéro.
    Aimed(usize, usize, fn(Read, u32) -> u32),
    /// Rangé avec les noms des objets : son rang.
    Among(fn(Read, u32) -> usize),
}
const ROM: u32 = 0x8000_0000;
const NTH: u32 = 0xC000_0000;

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
    /// Les nombres sont écrits le plus gros octet d'abord.
    big: bool,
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
const TEAM: Team = Team { at: 0, step: 0, seats: 1, who: Who::Filled, called: Called::Inside(0, 0), level: 0, raise: 0, hp: (0, 0), now: None, low: false, tiny: false, big: false, arms: None, mp: None, worn: &[], from: &[], bare: 0, wide: false, extra: (0, 0), kit: None, grown: None, mana: None };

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

const FF6_SHELVES: &[(usize, &str, Icon)] = &[(0, "Armes", Sword), (90, "Boucliers", Shield), (105, "Coiffes", Shield), (132, "Tenues", Shield), (163, "Outils", Star), (176, "Reliques", Ring), (231, "Objets", Flask)];
pub(crate) const CHRONO: Letters = Letters { runs: &[(0xA0, 'A', 26), (0xBA, 'a', 26), (0xD4, '0', 10)], odd: &[(0xDE, "!"), (0xDF, "?"), (0xE3, "'"), (0xE4, "."), (0xEA, "-"), (0xFF, " ")] };
pub(crate) const FF6: Letters = Letters { runs: &[(0x80, 'A', 26), (0x9A, 'a', 26), (0xB4, '0', 10)], odd: &[(0xBE, "!"), (0xBF, "?"), (0xC0, "/"), (0xC3, "'"), (0xC4, "-"), (0xC5, "."), (0xFE, " "), (0xFF, " ")] };
/// Ordinaires, avec un saut de ligne au milieu d'un nom.
const BREAKS: Letters = Letters { runs: &[(0x20, ' ', 95)], odd: &[(9, " "), (0xB, " "), (0xD, " ")] };
pub(crate) const ASCII: Letters = Letters { runs: &[(0x20, ' ', 95)], odd: &[] };
/// Les noms des héros dans les Final Fantasy IV et V de la Game Boy Advance.
const PIXEL: Letters = Letters { runs: &[(0, 'A', 26), (0x1A, 'a', 26)], odd: &[(0x3F, "?")] };
const FF4: Letters = Letters { runs: &[(0x42, 'A', 26), (0x5C, 'a', 26), (0x80, '0', 10)], odd: &[(0xC0, "'"), (0xC1, "."), (0xC2, "-"), (0xFF, " ")] };
/// Final Fantasy II, sur la même cartouche que le premier : il est en cours quand son équipe est là.
/// Un jeu Mega Drive porté tel quel sur Game Boy Advance, sa mémoire rangée à l'envers.
const TURNED: &str = "gba retournée";
/// La même case, vue par une fiche écrite pour la Mega Drive.
fn turned(sheet: &Sheet, at: u32) -> u32 { if sheet.system == TURNED { 0x200_FFFF - (at & 0xFFFF) } else { at } }
/// Un nombre en deux colonnes : les unités, puis les 256 cinq cases plus loin.
fn split(r: Read, at: u32) -> u16 { u16::from_le_bytes([r(at), r(at + 5)]) }
const FF12_MARK: &[(usize, &[u8])] = &[(0x2B9BD, b"\xDE\xCB\xE5"), (0x6AABB, b"\xDE\xCB\xE5\0")];
const FF2_SHELVES: &[(usize, &str, Icon)] = &[(1, "Objets clés", Key), (0x10, "Objets", Flask), (0x31, "Boucliers", Shield), (0x3A, "Armes", Sword), (0x70, "Casques", Shield), (0x7A, "Armures", Shield), (0x8E, "Accessoires", Ring), (0x98, "Livres", Book)];
/// Ce que porte un héros de Final Fantasy II, puis ses caractéristiques.
fn palamecia(r: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    [("Casque", 0x19), ("Armure", 0x1A), ("Bras", 0x1B), ("Main droite", 0x1C), ("Main gauche", 0x1D)].into_iter().map(|(w, o)| (w, r(at + o) as usize, String::new())).filter(|t| t.1 != 0 && t.1 != 0x30)
        .chain(["Force", "Agilité", "Vitalité", "Intelligence", "Esprit", "Magie"].into_iter().zip(0x10..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
}
const DAWN2: [Sheet; 5] = [
    // Final Fantasy I et II de la NES : le nom tient sur quatre lettres dans le premier, sur six dans le second.
    Sheet {
        system: "nes", mark: FF12_MARK, letters: KANA_2, tales: None, own: &[], money: Some((0x601C, 3)), names: Names::Row(0x6A920, 0),
        team: Some(Team {
            at: 0x6100, step: 0x40, seats: 4, who: Who::Seen(|r, at| r(at + 6) != 0), called: Called::Inside(2, 6), level: NO_LEVEL, hp: (8, 0xA), mp: Some((0xC, 0xE)), kit: Some(palamecia), ..TEAM
        }),
        bags: &[Bag::Each(0x6060, 32, 0)],
        shelves: FF2_SHELVES,
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"FF1&2DAWNOFSBFFE")],
        letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[] },
        names: Names::Deep(0x1A3E84, 4, 1, 0), tales: None, own: &[], money: Some((0x2002134, 3)),
        team: Some(Team {
            at: 0x2001F32, step: 0x80, seats: 4, called: Called::Full(0, 6), level: NO_LEVEL, hp: (0x10, 0x12), mp: Some((0x14, 0x16)),
            worn: &[("Main droite", 0x21), ("Main gauche", 0x22), ("Tête", 0x23), ("Corps", 0x24), ("Mains", 0x25)], bare: 0x30, ..TEAM
        }),
        bags: &[Bag::Split(0x2002140, 0x2002200, 192)],
        shelves: &[(1, "Objets", Flask), (0x31, "Boucliers", Shield), (0x3A, "Armes", Sword), (0x70, "Équipements", Shield), (0x98, "Livres", Book)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"FF1&2DAWNOFSBFFP")],
        letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[] },
        names: Names::Deep(0x1D1E90, 4, 5, 0x2000F24), tales: None, own: &[], money: Some((0x2003488, 3)),
        team: Some(Team {
            at: 0x2003286, step: 0x80, seats: 4, called: Called::Full(0, 6), level: NO_LEVEL, hp: (0x10, 0x12), mp: Some((0x14, 0x16)),
            worn: &[("Main droite", 0x21), ("Main gauche", 0x22), ("Tête", 0x23), ("Corps", 0x24), ("Mains", 0x25)], bare: 0x30, ..TEAM
        }),
        bags: &[Bag::Split(0x2003494, 0x2003554, 192)],
        shelves: &[(1, "Objets", Flask), (0x31, "Boucliers", Shield), (0x3A, "Armes", Sword), (0x70, "Équipements", Shield), (0x98, "Livres", Book)],
    },
    // Phantasy Star Collection : le II, puis le III. Leur mémoire est celle de la Mega Drive, retournée.
    Sheet {
        system: TURNED, mark: &[(0xA0, b"PHANTASY STAAYCP")],
        letters: Letters { runs: &[(0x0B, 'A', 26), (0x27, 'A', 26)], odd: &[(0, " ")] },
        names: Names::Told(|rom, _| (0..128).map(|i| (0..10).filter_map(|k| match rom.get(0x4886C9 - 0x12D68 - i * 16 - k)? {
            0 => Some(' '), c @ 0x0B..=0x24 => Some((c - 0x0B + b'A') as char), c @ 0x27..=0x40 => Some((c - 0x27 + b'A') as char), _ => None,
        }).collect::<String>().trim().to_string()).collect(), 0, &[0]),
        tales: None, own: &[], money: Some((0x20039DC, 4)),
        team: Some(Team {
            at: 0xC000, step: 0x40, seats: 8, who: Who::Ranked(0xC600, 0xC608), called: Called::Inside(0x3C, 4),
            level: 0xB, big: true, hp: (4, 2), mp: Some((8, 6)), worn: &[("Tête", 0x20), ("Main droite", 0x21), ("Main gauche", 0x22), ("Corps", 0x23), ("Jambes", 0x24)], ..TEAM
        }),
        bags: &[Bag::Found(palm)],
        shelves: &[(1, "Objets", Flask), (23, "Coiffes", Shield), (43, "Tenues", Shield), (71, "Boucliers", Shield), (86, "Armes", Sword), (123, "Objets", Star)],
    },
    Sheet {
        system: TURNED, mark: &[(0xA0, b"PHANTASY STAAYCP")], letters: ASCII, names: Names::Told(|_, _| Vec::new(), 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0xC0A7, step: 0x80, seats: 8, who: Who::Seen(|r, at| r(at - 0x27) & 0x80 != 0 && r(at).is_ascii_uppercase()), called: Called::Until(0, 6, 0xFC),
            level: 6, big: true, hp: (0xB, 7), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
];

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
    shelves: &[(1, "Armes", Sword), (0x61, "Boucliers", Shield), (0x6D, "Coiffes", Shield), (0x81, "Tenues", Shield), (0x9C, "Bras", Ring), (0xB0, "Objets", Flask), (0xFE, "", Flask)],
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
    shelves: &[(0, "Armes", Sword), (88, "Poignets", Shield), (112, "Coiffes", Shield), (148, "Tenues", Shield), (192, "Accessoires", Ring), (224, "Pierres", Star), (236, "Objets", Flask), (255, "", Flask)],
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
    shelves: &[(0, "Objets", Flask), (45, "Pêche et trouvailles", Leaf), (88, "Graines", Leaf), (105, "Objets", Flask), (256, "Armes", Sword), (512, "Protections", Shield), (768, "Accessoires", Ring)],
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
    shelves: &[(0, "Armes", Sword), (52, "Coiffes", Shield), (67, "Tenues", Shield), (89, "Bottes", Shield), (106, "Clés", Star), (119, "Objets", Flask), (152, "Clés", Star), (192, "Accessoires", Ring), (253, "Clés", Star)],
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
    shelves: &[(0, "Objets", Flask), (256, "Armes", Sword), (512, "Protections", Shield), (768, "Accessoires", Ring)],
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
    shelves: &[(0, "Matériaux", Leaf), (32, "Armes", Sword), (150, "Tenues", Shield), (192, "Accessoires", Ring), (256, "Éléments", Star), (353, "Soins", Flask), (364, "Éléments", Star)],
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
    shelves: &[(1, "Armes", Sword), (128, "Boucliers", Shield), (144, "Coiffes", Shield), (172, "Tenues", Shield), (208, "Accessoires", Ring), (240, "Objets", Flask)],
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
    shelves: &[(0, "Lames", Sword), (96, "Gardes d'arme", Sword), (127, "Boucliers", Shield), (143, "Tenues", Shield), (223, "Accessoires", Ring), (254, "Matériaux", Leaf), (259, "Pierres", Star), (323, "Objets", Flask), (386, "Grimoires", Book), (458, "Clés", Key)],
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
    shelves: &[(0, "Objets clés", Key), (36, "Objets", Flask), (65, "Armes", Sword), (163, "Protections", Shield), (249, "Chaussures", Shield), (273, "Bijoux", Ring), (333, "Objets", Flask)],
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
    shelves: &[(1, "Épées parlantes", Star), (11, "Objets", Flask), (54, "Nourriture", Leaf), (68, "Armes", Sword), (118, "Tenues", Shield), (138, "Boucliers", Shield), (150, "Coiffes", Shield), (165, "Mains", Shield), (175, "Accessoires", Ring), (225, "Disques", Star), (284, "Objets clés", Key), (309, "Nourriture", Leaf), (346, "Objets clés", Key)],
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
    shelves: &[(1, "Objets", Flask), (30, "Accessoires", Ring), (63, "Armes", Sword), (123, "Boucliers", Shield), (140, "Armes", Sword), (185, "Tenues", Shield), (247, "Nourriture", Leaf), (280, "Accessoires", Ring), (290, "Objets", Flask), (306, "Armes", Sword), (308, "Objets", Flask), (318, "Objets clés", Key)],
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
    shelves: &[(1, "Objets", Flask), (4, "Armes", Sword), (5, "Boucliers", Shield), (17, "Armes", Sword), (29, "Nourriture", Leaf), (71, "À lancer", Ammo), (83, "Armes", Sword), (138, "À lancer", Ammo), (139, "Armes", Sword), (142, "Objets", Flask), (143, "Armes", Sword), (144, "Objets", Flask), (163, "Armes", Sword), (166, "Objets", Flask), (167, "Boucliers", Shield), (168, "Armes", Sword), (169, "Tenues", Shield), (195, "Coiffes", Shield), (217, "Capes", Shield), (226, "Accessoires", Ring), (258, "Tenues", Shield), (300, "Reliques", Star)],
};
const DUNGEON2: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_008.14")],
    // Chaque lettre est précédée d'un octet qui ne s'écrit pas.
    letters: Letters { runs: &[(0xC1, 'A', 26), (0xE1, 'a', 26)], odd: &[] },
    names: Names::Live(shelf_disc::dungeon2), tales: None, own: &[], money: Some((0x103FA8, 4)),
    team: Some(Team { at: 0x1026B8, step: 0x18C, seats: 2, called: Called::Inside(4, 20), level: 3, raise: 1, hp: (0, 0x1C), ..TEAM }),
    bags: &[Bag::Found(shelf_disc::dungeon2_bag)],
    shelves: &[(1, "Livres", Book), (10, "Objets", Flask), (62, "Cartes", Star), (80, "Noix et graines", Leaf), (106, "Pierres d'invocation", Star), (117, "Griffes", Sword), (155, "Selles", Shield), (184, "Colliers", Ring), (206, "Objets", Flask)],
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
    shelves: &[(1, "Objets clés", Key), (32, "Objets", Flask), (64, "Armes", Sword), (112, "Tenues", Shield), (128, "Boucliers", Shield), (137, "Coiffes", Shield), (144, "Mains", Shield)],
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
    shelves: &[(1, "Objets clés", Key), (16, "Objets", Flask), (49, "Boucliers", Shield), (58, "Armes", Sword), (112, "Coiffes", Shield), (122, "Tenues", Shield), (142, "Mains", Shield), (152, "Parchemins", Book)],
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
    shelves: &[(1, "Armes", Sword), (135, "Boucliers", Shield), (153, "Tenues", Shield), (220, "Coiffes", Shield), (243, "Livres", Book), (253, "Accessoires", Ring)],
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
    shelves: &[(1, "Objets", Flask), (15, "", Star), (54, "Objets", Flask), (66, "Accessoires d'arme", Star), (96, "Tenues", Shield), (128, "Armes", Sword), (160, "Munitions", Ammo), (193, "Clés", Key)],
};
const PARASITE: Sheet = Sheet {
    system: "psx", mark: &[(0, b"SLUS_006.62")],
    letters: ASCII, names: Names::Live(shelf_disc::parasite), tales: None, own: &[], money: None,
    team: Some(Team {
        at: 0xB8A2C, called: Called::Fixed(None, &["Aya"]), level: 0x83DE, raise: 1, hp: (0, 0x10), kit: Some(shelf_disc::parasite_kit), ..TEAM
    }),
    bags: &[Bag::Found(shelf_disc::parasite_bag)],
    shelves: &[(1, "Objets", Flask), (29, "Améliorations", Star), (56, "Clés", Key), (63, "Armes", Sword), (149, "Tenues", Shield), (200, "Clés", Key), (221, "Cartes à échanger", Leaf), (236, "", Flask)],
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
    shelves: &[(1, "Objets", Flask), (54, "Armes", Sword), (164, "Tenues", Shield), (227, "Boucliers", Shield), (272, "Coiffes", Shield), (323, "Bagues", Ring), (361, "Pierres", Star), (394, "Trésors", Key)],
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
    shelves: &[(0, "Trésors", Key), (0x10, "Objets", Flask), (0x14, "Magie", Star), (0x20, "Armes", Sword), (0x2F, "Protections", Shield)],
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
    shelves: &[(1, "Armes", Sword), (9, "Armures", Shield), (17, "Magie", Star), (25, "Objets", Flask), (65, "", Flask)],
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
    shelves: &[(1, "Armes", Sword), (75, "Tenues", Shield), (118, "Boucliers", Shield), (127, "Gants", Shield), (145, "Coiffes", Shield), (180, "Objets", Flask), (250, "Chemises", Shield), (256, "Bottes", Shield), (262, "Anneaux", Ring)],
};
const LOST_AGE: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"GOLDEN_SUN_BAGFF")],
    letters: ASCII, names: Names::Trees(0x60F08, 0xA8C58, 607), tales: Some(Names::Trees(0x60F08, 0xA8C58, 146)), own: &[], money: Some((0x2000250, 4)),
    team: Some(Team { at: 0x2000520, seats: 8, ..CAMELOT }), bags: &[Bag::Pack(0xD8, 15)],
    shelves: &[
        (1, "Armes", Sword), (75, "Tenues", Shield), (118, "Boucliers", Shield), (127, "Gants", Shield), (145, "Coiffes", Shield), (180, "Objets", Flask), (250, "Chemises", Shield), (256, "Bottes", Shield), (262, "Anneaux", Ring),
        (272, "Armes", Sword), (328, "Tenues", Shield), (353, "Boucliers", Shield), (361, "Gants", Shield), (374, "Coiffes", Shield), (398, "Chemises", Shield), (402, "Bottes", Shield), (409, "Anneaux", Ring), (417, "Objets", Flask),
    ],
};
const KNIGHTS: Team = Team { at: 0x2006078, step: 0x48, seats: 12, who: Who::Listed(0x2006066, 5, 0), called: Called::Beside(0x20063D8, 8, 8), level: 0xB, hp: (0, 2), mp: Some((4, 6)), worn: &[("Main droite", 0x24), ("Main gauche", 0x28), ("Tête", 0x2C), ("Corps", 0x2E), ("Bras", 0x30)], wide: true, ..TEAM };
const FF4_GBA: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FF4ADVANCE\0\0BZ4P")],
    letters: PIXEL, names: Names::Bank(Bank { at: 0x2EA45C, first: 1985, line: false, accents: 102, odd: &[(2, ' '), (0x1E, '\''), (0x32, '-'), (0x60, '+')], speeches: 5, speech: 0x2006072 }), tales: None, own: &[], money: Some((0x200693C, 4)),
    team: Some(KNIGHTS),
    bags: &[Bag::Wide(0x2006564, 168)],
    shelves: &[(1, "Armes", Sword), (0x61, "Boucliers", Shield), (0x6D, "Coiffes", Shield), (0x81, "Tenues", Shield), (0x9C, "Bras", Ring), (0xB0, "Objets", Flask), (0xFE, "Armes", Sword), (0x106, "Bras", Ring), (0x10D, "Objets", Flask), (0x116, "Tenues", Shield), (0x120, "Armes", Sword)],
};
const WARRIORS: Team = Team { at: 0x200D870, step: 0x64, seats: 4, who: Who::Clear(0, 0x40), called: Called::Numbered(0, 7, 0x200DED8, 6, 6), level: 2, hp: (8, 0xA), mp: Some((0xC, 0xE)), worn: &[("Main droite", 0x1A), ("Main gauche", 0x1C), ("Bouclier", 0x16), ("Bouclier", 0x18), ("Tête", 0x10), ("Corps", 0x12), ("Accessoire", 0x14)], bare: 0x80, wide: true, ..TEAM };
const FF5_GBA: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"FF5ADVANCE\0\0BZ5P")],
    letters: PIXEL, names: Names::Bank(Bank { at: 0x385F74, first: 3366, line: false, accents: 105, odd: &[(5, ' '), (0x1E, '\''), (0x2D, '-'), (0x61, '+')], speeches: 5, speech: 0x200DEB4 }), tales: None, own: &[], money: Some((0x200DE88, 4)),
    team: Some(WARRIORS),
    bags: &[Bag::Apart(0x200DA00, 0x200DC20, 272, 0)],
    shelves: &[(1, "Armes", Sword), (0x81, "Protections", Shield), (0xE0, "Objets", Flask)],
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

/// Textes où un code sur deux octets donne un dessin (0x87), une grande lettre (0x81, 0x82) ou une lettre accentuée ; le reste est ordinaire.
fn western(b: &[u8]) -> String {
    const ACCENTS: &str = "àáâä?çèéêëìí?îñòóôöùúûü";
    let (mut t, mut i) = (String::new(), 0);
    while i < b.len() {
        if b[i] < 0x80 { t.push(b[i] as char); i += 1; continue }
        let c = b.get(i + 1).copied().unwrap_or(0);
        match (b[i], c) {
            (0x82, 0x4F..=0x58) => t.push((c - 0x4F + b'0') as char),
            (0x82, 0x60..=0x79) => t.push((c - 0x60 + b'A') as char),
            (0x82, 0x81..=0x9A) => t.push((c - 0x81 + b'a') as char),
            (0x82, 0x9F) => t.push('Œ'),
            (0x82, 0xA0) => t.push('œ'),
            (0x82, 0xA6) => t.push('Ä'),
            (0x82, 0xA9) => t.push('É'),
            (0x82, 0xB9) => t.push('ß'),
            (0x82, 0xBA..=0xBF) => t.extend(ACCENTS.chars().nth(c as usize - 0xBA)),
            (0x83, 0x40..=0x4F) => t.extend(ACCENTS.chars().nth(c as usize - 0x40 + 7)),
            (0x81, 0x40) => t.push(' '),
            (0x81, 0x44) => t.push('.'),
            (0x81, 0x66) => t.push('\''),
            (0x81, 0x7B) => t.push('+'),
            (0x81, 0x7C | 0x5D) => t.push('-'),
            _ => {}
        }
        i += 2;
    }
    t.trim().to_string()
}
/// Dawn of Souls : la sorte (objet, arme, armure), le numéro, puis combien.
fn dawn(read: Read, at: u32) -> Vec<(usize, u32)> {
    (0..64).map(|k| at + k * 4).map(|a| (read(a), read(a + 1) as usize, read(a + 2) as u32)).filter(|v| v.1 > 0 && v.2 > 0)
        .filter_map(|(sort, i, n)| Some((i + *[0, 44, 109].get((sort as usize).checked_sub(1)?)?, n))).collect()
}
fn dawn_us(read: Read) -> Vec<(usize, u32)> { dawn(read, 0x20027EC) }
fn dawn_eu(read: Read) -> Vec<(usize, u32)> { dawn(read, 0x2003B40) }
/// Final Fantasy Legend I et II : huit objets chacun, avec ce qu'il leur reste d'usages.
fn saga2(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..8).map(|k| at + 0xF + k * 2).map(|a| (read(a), read(a + 1))).filter(|(i, _)| *i != 0xFF)
        .map(|(i, n)| ("Objet", i as usize, if n < 100 { format!("  ·  {n}") } else { " ".into() })).collect()
}
/// Final Fantasy Legend III : ce que chacun porte, et la place d'après le numéro.
fn saga3(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..16).map(|k| read(at + 0x40 + k)).filter(|v| *v != 0xFF).map(|v| (match v { ..0x78 => "Arme", ..0x84 => "Bouclier", ..0x90 => "Tête", ..0xA0 => "Corps", ..0xAA => "Mains", ..0xB4 => "Pieds", _ => "Accessoire" }, v as usize, String::new())).collect()
}
/// Dragon Quest I et II : dix cases chacun, le bit fort dit « porté ». Les deux jeux se partagent une liste d'objets, la même sur toutes les consoles.
const BOF1: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"BOF1\0\0\0\0\0\0\0\0ABFE")],
    letters: BOF2.letters, names: Names::Both(&Names::Row(0x14F730, 0), 0x60, &Names::Both(&Names::Row(0x14FB50, 0), 0x90, &Names::Row(0x14F246, 0))), tales: None, own: &[], money: Some((0x202DBF0, 4)),
    team: Some(Team { at: 0x3002B98, step: 0x124, seats: 4, called: Called::Inside(0, 4), level: 0xA, hp: (0xE, 0xC), mp: Some((0x12, 0x10)), kit: Some(|r, at| drogen(r, at + 0x2A)), ..TEAM }),
    bags: &[Bag::Found(|r| drogen_bag(r, 0x202DDD4))],
    shelves: &[(0, "Armes", Sword), (0x60, "Protections", Shield), (0xF0, "Objets", Flask)],
};
const BOF2: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"BOF2\0\0\0\0\0\0\0\0AB2E")],
    letters: Letters { runs: &[(0x20, '0', 10), (0x2A, 'A', 26), (0x48, 'a', 26)], odd: &[
        (0x62, "'"), (0xEF, "."), (0xF0, "-"), (0x6C, "â"), (0x6D, "ç"), (0x6E, "è"), (0x6F, "é"), (0x70, "ê"), (0x72, "î"), (0x74, "ô"),
        (0x77, "ä"), (0x78, "ö"), (0x79, "ü"), (0x7A, "ß"), (0x7C, "Ö"), (0x7D, "Ü"),
    ] }, names: Names::Row(0x13BD6C, 0), tales: None, own: &[], money: Some((0x2006870, 4)),
    team: Some(Team {
        at: 0x20069FC, step: 0x38, seats: 9, who: Who::Listed(0x2006876, 4, 9), called: Called::Inside(0, 4),
        level: 7, hp: (8, 0xA), mp: Some((0xC, 0xE)), worn: &[("Arme", 0x18), ("Bouclier", 0x1A), ("Corps", 0x1C), ("Tête", 0x1E), ("Accessoire", 0x20), ("Accessoire", 0x22)], ..TEAM
    }),
    bags: &[Bag::Pairs(0x200687E, 64)],
    shelves: &[(1, "Objets", Flask), (0x3F, "Accessoires", Ring), (0x57, "Objets", Flask), (0x5C, "Armes", Sword), (0xB3, "Protections", Shield)],
};
const FORCE: Letters = Letters {
    runs: &[(0x2B, 'A', 26), (0x48, 'a', 26)],
    odd: &[(0x10, " "), (0x17, "'"), (0x69, "'"), (0x22, "-"), (0x23, "."), (0x25, " "), (0x71, "Á"), (0x79, "É"), (0x8A, "ß"), (0x8B, "à"), (0x8C, "á"), (0x8D, "â"), (0x8F, "ä"), (0x92, "ç"), (0x93, "è"), (0x94, "é"), (0x95, "ê"), (0x96, "ë"), (0x98, "í"), (0x99, "î"), (0x9A, "ï"), (0x9B, "ñ"), (0x9D, "ó"), (0x9E, "ô"), (0xA0, "ö"), (0xA2, "ú"), (0xA3, "û"), (0xA4, "ü"), (0xA7, "Œ")],
};
/// Les jeux du studio Produce, qui écrivent des paires de lettres dans un seul octet.
const PRODUCE: Letters = Letters {
    runs: &[(0x20, 'A', 26), (0x3A, 'a', 26), (1, '1', 9)],
    odd: &[
        (0x1F, " "), (0x17, "."), (0x66, "'"), (0x68, "-"), (0xCA, "th"), (0xCB, "ou"), (0xCC, "a "), (0xCD, "ar"), (0xCE, "an"), (0xD0, "re"), (0xD2, "de"), (0xD3, "me"), (0xD4, "is"), (0xD5, "er"), (0xD6, "ll"),
        (0xD7, "se"), (0xD8, "es"), (0xDA, "'s "), (0xDC, "it"), (0xDE, "to "), (0xE0, "we"), (0xE1, "Su"), (0xE4, "in"), (0xE5, "nd"), (0xE6, "oo"), (0xE7, "st"), (0xE8, "ed"), (0xE9, "on"), (0xEA, "y "), (0xEB, "d "), (0xEC, "n "), (0xED, "e "),
    ],
};
/// Tecmo Secret of the Stars : arme, tenue, coiffe et chaussures à la suite.
fn stars(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Arme", "Corps", "Tête", "Pieds"].into_iter().zip(0..).map(|(w, k)| (w, read(at + 0x22 + k) as usize, String::new())).filter(|v| v.1 != 0xFF).collect()
}
/// Tales of Phantasia (Game Boy Advance) : sept places, et un sac trié dont les quantités tiennent sur quatre bits.
fn phantasia(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Arme", "Corps", "Bouclier", "Tête", "Bras", "Accessoire", "Accessoire"].into_iter().zip(0..).map(|(w, k)| (w, word(read, at + 0x3C + k * 2))).filter(|v| v.1 != 0).map(|(w, v)| (w, v + 1, String::new())).collect()
}
fn phantasia_bag(read: Read) -> Vec<(usize, u32)> {
    (0..375).map(|k| word(read, 0x300109C + k * 2)).take_while(|v| *v != 0).map(|v| (v + 1, (read(0x3000F9C + v as u32 / 2) >> (v % 2 * 4) & 0xF) as u32)).collect()
}
fn word(read: Read, at: u32) -> usize { read(at) as usize | (read(at + 1) as usize) << 8 }
/// Shining Soul : chaque objet tient sur deux octets, sa sorte puis son numéro ; les noms sont rangés objets, armes, protections.
fn soul(read: Read, at: u32) -> Option<(&'static str, usize)> {
    let v = word(read, at);
    let n = v >> 7 & 0x7F;
    Some(match v >> 4 & 7 { 1 => ("Objet", n), 2 => ("Arme", 64 + n), 3 => ("Protection", 192 + n), _ => return None })
}
fn soul_kit(read: Read, _: u32) -> Vec<(&'static str, usize, String)> { (0..6).filter_map(|k| soul(read, 0x3003D80 + k * 4)).map(|(w, v)| (w, v, String::new())).collect() }
fn soul_bag(read: Read) -> Vec<(usize, u32)> { tally((0..25).filter_map(|k| soul(read, 0x3003D98 + k * 4))) }
/// Shining Soul II : pareil, sur quatre octets.
fn soul2(read: Read, at: u32) -> Option<(&'static str, usize)> {
    let n = word(read, at + 2);
    Some(match word(read, at) { 1 => ("Objet", n), 2 => ("Arme", 128 + n), 3 => ("Protection", 704 + n), _ => return None })
}
fn soul2_kit(read: Read, _: u32) -> Vec<(&'static str, usize, String)> { (0..14).filter_map(|k| soul2(read, 0x2003C40 + k * 16)).map(|(w, v)| (w, v, String::new())).collect() }
fn soul2_bag(read: Read) -> Vec<(usize, u32)> { tally((0..25).filter_map(|k| soul2(read, 0x2003D20 + k * 16))) }
/// Leurs noms : des cases de même taille, objets, armes puis protections ; début, écart, place d'une langue, nombre.
fn soul_names(rom: &[u8], speech: usize) -> Vec<String> {
    shelf(rom, speech, &[(0x55D088, 0x48C, 0x38, 64), (0x4B8B30, 0x41C, 0x38, 128), (0x4D74D0, 0x38C, 0x20, 128)], |b| b.chunks_exact(2).map(|c| u32::from(c[0]) | u32::from(c[1]) << 8).take_while(|v| *v != 0).filter_map(|v| char::from_u32(match v {
        0xA4 => 0x2D, 0xAF => 0x2E, 0xD0 => 0x27, 0xFF => 0x20, 0xEF..=0xF8 => v - 0xEF + 0x30,
        0xB1..=0xCA => v - 0xB1 + 0x41, 0xD1..=0xEA => v - 0xD1 + 0x61, 0x5CD..=0x5E6 => v - 0x5CD + 0x41, 0x5E7..=0x600 => v - 0x5E7 + 0x61, 0x501..=0x540 => v - 0x501 + 0xC0, _ => return None,
    })).collect())
}
fn soul2_names(rom: &[u8], speech: usize) -> Vec<String> {
    const SIGNS: [(u8, char); 31] = [(0x20, '\''), (0x4D, '-'), (0x4F, '.'), (0x50, ','), (0x51, ' '), (0x54, 'é'), (0x66, 'É'), (0x77, 'ß'), (0x81, 'à'), (0x82, 'á'), (0x83, 'ä'), (0x84, 'â'), (0x85, 'è'), (0x88, 'ê'), (0x8A, 'í'), (0x8B, 'î'), (0x8E, 'ó'), (0x8F, 'ö'),
        (0x92, 'ú'), (0x93, 'ü'), (0x94, 'û'), (0x96, 'ñ'), (0xC3, 'N'), (0x41, '0'), (0x42, '1'), (0x43, '2'), (0x44, '3'), (0x45, '4'), (0x46, '5'), (0x47, '6'), (0x48, '7')];
    shelf(rom, speech, &[(0x44A820, 0xAC, 0x1F, 128), (0x4506D0, 0xC4, 0x1F, 576), (0x434738, 0xB8, 0x1F, 540)], |b| b.iter().take_while(|v| **v != 0).filter_map(|v| match *v {
        0x01..=0x1A => Some((v + 0x40) as char), 0x21..=0x3A => Some((v + 0x40) as char), v => SIGNS.iter().find(|s| s.0 == v).map(|s| s.1),
    }).collect())
}
fn shelf(rom: &[u8], speech: usize, rows: &[(usize, usize, usize, usize)], read: impl Fn(&[u8]) -> String) -> Vec<String> {
    rows.iter().flat_map(|&(at, step, wide, n)| (0..n).map(move |i| at + i * step + speech * wide).map(move |a| (a, wide))).map(|(a, wide)| rom.get(a..a + wide).map_or(String::new(), &read)).collect()
}
/// Summon Night : des noms en grandes lettres de deux octets, une case par objet.
fn forge_names(rom: &[u8], at: usize, n: usize) -> Vec<String> {
    shelf(rom, 0, &[(at, 0x84, 0x28, n)], |b| b.chunks_exact(2).take_while(|c| c[0] != 0).filter_map(|c| Some(match (c[0], c[1]) {
        (0x81, 0x40) => ' ', (0x81, 0x66) => '\'', (0x81, 0x69) => '(', (0x81, 0x6A) => ')', (0x81, 0x7C | 0x5D) => '-', (0x81, 0x44) => '.',
        (0x82, v @ (0x4F..=0x58 | 0x60..=0x79)) => (v - 0x1F) as char, (0x82, v @ 0x81..=0x9A) => (v - 0x20) as char, _ => return None,
    })).collect())
}
/// Riviera : la plupart des lettres suivent un 0xA2, les signes sont seuls, et 0xFF finit.
fn riviera(text: &[u8]) -> String {
    let (mut name, mut pair) = (String::new(), false);
    for c in text.iter().take(64).take_while(|c| **c != 0xFF) {
        if *c == 0xA2 && !pair { pair = true; continue }
        pair = false;
        name.extend(match c {
            0x04..=0x0D => Some((c - 0x04 + b'0') as char), 0x0E..=0x27 => Some((c - 0x0E + b'A') as char), 0x28..=0x41 => Some((c - 0x28 + b'a') as char),
            0x49 => Some('\''), 0x50 => Some('-'), 0x5D => Some('.'), 0x8A => Some(' '), _ => None,
        });
    }
    name
}
fn riviera_names(rom: &[u8], _: usize) -> Vec<String> {
    (0..160).map(|i| far(rom, 0xCE79B0 + i * 4).and_then(|to| rom.get(to..)).map_or(String::new(), riviera)).collect()
}
/// Adresse complète écrite là dans la cartouche.
fn far(rom: &[u8], at: usize) -> Option<usize> {
    let p = rom.get(at..at + 4)?;
    Some(u32::from_le_bytes([p[0], p[1], p[2], p[3]]).checked_sub(0x0800_0000)? as usize)
}
/// Le nombre de fois qu'un objet servira encore ; cent, c'est sans fin.
fn riviera_bag(read: Read) -> Vec<(usize, u32)> {
    (0..15).map(|i| 0x2006DBC + i * 4).map(|a| (read(a) as usize, read(a + 1) as u32)).filter(|v| v.1 > 0).map(|(i, n)| (i, if n == 100 { 1 } else { n })).collect()
}
/// Mazes of Fate : chaque objet a dix-huit adresses, dont ses noms en anglais, français, italien, allemand et espagnol.
fn mazes_names(rom: &[u8], speech: usize) -> Vec<String> {
    (0..351).map(|i| far(rom, 0x8BE74 + i * 72 + [1, 10, 11, 12, 13][speech] * 4).and_then(|to| rom.get(to..to + 40)).map_or(String::new(), |b| b.iter().take_while(|c| **c != 0).map(|c| *c as char).collect())).collect()
}
fn mazes_kit(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..9).map(|k| (match k { 3 => "Bras", 4 => "Arme", 8 => "Pieds", _ => "Équipement" }, word(read, at + 0x24 + k * 2))).filter(|v| v.1 != 0).map(|(w, v)| (w, v, String::new())).collect()
}
/// Les mots d'une liste finis par un zéro, à partir de `at`, la première lettre en capitale.
fn listed(rom: &[u8], at: usize, n: usize) -> Vec<String> {
    rom.get(at..).unwrap_or(&[]).split(|b| *b == 0).take(n).map(|t| t.iter().enumerate().map(|(k, c)| if k == 0 { c.to_ascii_uppercase() as char } else { *c as char }).collect()).collect()
}
/// Le rayon d'un objet, d'après les premiers numéros de chaque rayon.
fn sorted(i: usize, sorts: &[(usize, &'static str)]) -> &'static str { sorts.iter().rev().find(|s| s.0 <= i).map_or("Objet", |s| s.1) }
/// Wizardry V : huit objets sur chacun.
fn llylgamyn(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..8).map(|k| read(at + 0x4B + k) as usize).filter(|v| *v != 0).map(|v| (sorted(v, &[(0, "Objet"), (4, "Arme"), (15, "Armure"), (20, "Bouclier"), (22, "Casque"), (23, "Gants"), (24, "Arme"), (33, "Armure"), (38, "Bouclier"), (41, "Casque"), (42, "Gants"), (44, "Arme"), (56, "Armure"), (62, "Bouclier"), (63, "Casque"), (65, "Gants"), (67, "Arme"), (68, "Armure"), (69, "Bouclier"), (70, "Casque"), (72, "Gants"), (73, "Objet"), (74, "Arme"), (77, "Armure"), (78, "Objet")]), v, String::new())).collect()
}
/// Les deux premiers Wizardry partagent une liste d'objets ; le rayon de chacun.
const PROVING: &[(usize, &str)] = &[(0, "Objet"), (1, "Arme"), (7, "Bouclier"), (9, "Armure"), (14, "Casque"), (15, "Objet"), (17, "Arme"), (21, "Objet"), (22, "Armure"), (25, "Bouclier"), (26, "Armure"), (27, "Objet"), (29, "Arme"), (34, "Casque"), (35, "Armure"), (38, "Bouclier"), (39, "Objet"), (42, "Arme"), (45, "Objet"), (47, "Gants"), (48, "Armure"), (51, "Bouclier"), (52, "Casque"), (53, "Objet"), (55, "Arme"), (60, "Objet"), (61, "Arme"), (62, "Armure"), (64, "Bouclier"), (65, "Objet"),
    (68, "Arme"), (73, "Armure"), (77, "Bouclier"), (78, "Casque"), (79, "Armure"), (80, "Gants"), (81, "Arme"), (84, "Armure"), (86, "Arme"), (88, "Armure"), (90, "Bouclier"), (91, "Objet")];
/// Ce que Knight of Diamonds ajoute, puis la liste à part de Legacy of Llylgamyn.
const KNIGHT: &[(usize, &str)] = &[(94, "Arme"), (95, "Objet"), (96, "Armure"), (97, "Gants"), (98, "Objet"), (99, "Arme"), (105, "Objet"), (106, "Armure"), (108, "Arme"), (109, "Objet")];
const LEGACY: &[(usize, &str)] = &[
    (0, "Objet"), (12, "Arme"), (21, "Bouclier"), (23, "Armure"), (28, "Casque"), (29, "Objet"), (31, "Arme"), (37, "Objet"), (38, "Armure"), (42, "Bouclier"), (43, "Casque"), (44, "Gants"), (45, "Objet"), (47, "Arme"), (53, "Objet"), (54, "Arme"), (56, "Bouclier"), (57, "Armure"), (61, "Casque"), (62, "Objet"),
    (66, "Arme"), (73, "Gants"), (74, "Objet"), (75, "Armure"), (76, "Bouclier"), (77, "Armure"), (81, "Casque"), (82, "Armure"), (83, "Arme"), (88, "Objet"), (101, "Arme"), (102, "Casque"), (103, "Gants"), (104, "Arme"), (106, "Armure"), (107, "Objet"), (108, "Arme"), (109, "Objet"),
];
/// Wizardry II : deux anneaux y sont collés l'un à l'autre, sans rien entre eux.
fn diamond(rom: &[u8], _: usize) -> Vec<String> {
    rom.get(0x110B6..).unwrap_or(&[]).split(|b| *b == 0).take(112).flat_map(|t| match t { b"RING SUFFOCATIONRING MOVEMENT" => vec![&t[..16], &t[16..]], t => vec![t] })
        .map(|t| t.iter().map(|c| match c { 0xA0 => " OF ".into(), 0xA2 => "POTION".into(), 0xA3 => "SCROLL".into(), c => (*c as char).to_string() }).collect::<String>()).collect()
}
/// Destiny of an Emperor : quarante-huit objets, précédés chacun de leur prix, puis les généraux, dont la fiche commence vingt octets avant le nom.
fn han(rom: &[u8], _: usize) -> Vec<String> {
    let read = |t: &[u8]| t.iter().map(|c| match c { 0x10..=0x29 => (c - 0x10 + b'A') as char, 0x30..=0x3F => (c - 0x30 + b'a') as char, 0x60 => 'q', 0x64..=0x69 => (c - 0x64 + b'u') as char, 0x2D => 'r', 0x2E => 's', 0x2F => 't', _ => ' ' }).collect::<String>();
    let word = |at: usize| rom.get(at..).and_then(|t| t.split(|b| *b == 0xFF).next()).unwrap_or(&[]);
    // Deux octets de prix devant chaque nom ; les adresses ne font que monter.
    let mut at = 0x2FBF3;
    let mut all: Vec<String> = (0..64).map(|i| match rom.get(0x2FA40 + i) {
        Some(l) if i < 48 => { at = (at & !0xFF | *l as usize) + if (*l as usize) < at & 0xFF { 0x100 } else { 0 }; read(word(at + 2)) }
        _ => String::new(),
    }).collect();
    all.extend((0..0xD4).map(|i| match (rom.get(0x32600 + i), rom.get(0x32700 + i)) {
        (Some(l), Some(h)) if i > 0 => { let a = 0x32000 + ((*h as usize & 0x1F) << 8 | *l as usize) + 19; read(word(a + (rom.get(a) == Some(&0xFF)) as usize)) }
        _ => String::new(),
    }));
    all
}
const HAN: &[(usize, &str)] = &[(0, "Arme"), (19, "Armure"), (38, "Casque")];
fn liu_bei(r: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let i = at - 0x60A8;
    [("Force", 0, r(0x619C + i).to_string()), ("Intelligence", 0, r(0x61A8 + i).to_string())].into_iter().chain((0..8).map(|k| r(0x6100 + i * 8 + k)).filter(|v| *v != 0).map(|v| {
        let id = (v & 0x3F) as usize;
        (if v & 0x80 != 0 { sorted(id, HAN) } else { "Dans le sac" }, id, String::new())
    })).collect()
}
/// The Sword of Hope II : armes, armures, boucliers, puis objets, trente-deux par rayon ; la longueur écrite devant un nom la compte aussi.
fn theo(rom: &[u8], _: usize) -> Vec<String> {
    let mut at = 0xAD0A;
    (0..128).map(|_| {
        let n = rom.get(at).copied().unwrap_or(1).max(1) as usize;
        at += n;
        rom.get(at + 1 - n..at).unwrap_or(&[]).iter().map(|c| match c { 0xB1..=0xCA => (c - 0xB1 + b'A') as char, 0xFE => ' ', _ => '\'' }).collect()
    }).collect()
}
/// Mystic Quest de la Game Boy, en français : cinquante-sept objets, puis quarante-six pièces d'équipement. Quelques noms sont dessinés d'un bloc au lieu d'être écrits.
fn mana_fr(rom: &[u8], _: usize) -> Vec<String> {
    (0..104).map(|i| {
        let t = rom.get(0x9E55 + i * 16..).unwrap_or(&[]).iter().take(8);
        let name: String = t.filter_map(|c| match c { 0xBA..=0xD3 => Some((c - 0xBA + b'A') as char), 0xB0..=0xB9 => Some((c - 0xB0 + b'0') as char), 0xF0 => Some('.'), 0xF2 => Some('-'), _ => None }).collect();
        if i > 0 && name.len() < 3 && name != "OR" && name != "OS" { format!("N° {i}") } else { name }
    }).collect()
}
/// L'alphabet japonais de Final Fantasy III, puis celui de Final Fantasy II : seules les lettres accentuées changent de place.
/// L'alphabet de Sweet Home : les lettres que le japonais écrit pareil des deux façons n'y sont qu'une fois.
const KANA_SWEET: Letters = Letters { runs: &[], odd: &[(0x00, "あ"), (0x01, "い"), (0x02, "う"), (0x03, "え"), (0x04, "お"), (0x05, "か"), (0x06, "き"), (0x07, "く"), (0x08, "け"), (0x09, "こ"), (0x0A, "さ"), (0x0B, "し"), (0x0C, "す"), (0x0D, "せ"), (0x0E, "そ"), (0x0F, "た"), (0x10, "ち"), (0x11, "つ"), (0x12, "て"), (0x13, "と"), (0x14, "な"), (0x15, "に"), (0x16, "ぬ"), (0x17, "ね"), (0x18, "の"), (0x19, "ま"), (0x1A, "み"), (0x1B, "む"), (0x1C, "め"), (0x1D, "も"), (0x1E, "や"), (0x1F, "ゆ"), (0x20, "よ"), (0x21, "ら"), (0x22, "り"), (0x23, "る"), (0x24, "れ"), (0x25, "ろ"), (0x26, "わ"), (0x27, "を"), (0x28, "ん"), (0x29, "っ"), (0x2A, "ゃ"), (0x2B, "ょ"), (0x2C, "。"), (0x2E, "？"), (0x2F, "！"), (0x30, "イ"), (0x31, "ゅ"), (0x32, "カ"), (0x33, "キ"), (0x34, "ク"), (0x35, "ケ"), (0x36, "コ"), (0x37, "ス"), (0x38, "ソ"), (0x39, "タ"), (0x3A, "ッ"), (0x3B, "ト"), (0x3C, "ナ"), (0x3D, "マ"), (0x3E, "メ"), (0x3F, "ラ"), (0x40, "ル"), (0x42, "ロ"), (0x43, "ン"), (0x44, "0"), (0x45, "1"), (0x46, "2"), (0x4E, "ー"), (0x4F, "…"), (0x50, "は"), (0x51, "ひ"), (0x52, "ふ"), (0x53, "へ"), (0x54, "ほ"), (0x55, "ハ"), (0x56, "ヒ"), (0x57, "フ"), (0x5F, " "), (0x85, "が"), (0x86, "ぎ"), (0x87, "ぐ"), (0x88, "げ"), (0x89, "ご"), (0x8A, "ざ"), (0x8B, "じ"), (0x8C, "ず"), (0x8D, "ぜ"), (0x8E, "ぞ"), (0x8F, "だ"), (0x90, "ぢ"), (0x91, "づ"), (0x92, "で"), (0x93, "ど"), (0xB2, "ガ"), (0xB3, "ギ"), (0xB8, "ジ"), (0xBB, "ド"), (0xD0, "ば"), (0xD1, "び"), (0xD2, "ぶ"), (0xD3, "べ"), (0xD4, "ぼ"), (0xD5, "バ"), (0xD6, "ビ"), (0xD8, "ボ"), (0xE0, "ぱ"), (0xE1, "ぴ"), (0xE2, "ぷ"), (0xE3, "ぺ"), (0xE4, "ぽ"), (0xE6, "ピ"), (0xE7, "プ"), (0xE8, "ポ")] };
/// Les Dragon Quest japonais de la Super Nintendo, puis d'autres jeux de rôle restés au Japon.
/// Fire Emblem, la guerre sainte : chaque unité tient une adresse vers ses jauges et une vers sa fiche dans la cartouche.
fn jugdral(r: Read) -> Vec<(u32, u32)> {
    (0..24).map(|i| 0x7E29CE - i * 0x19).filter(|at| r(at + 1) == 0x19 && r(at + 0xC) == 0x7E && r(at + 0xF) == 0x83).filter_map(|at| {
        let who = (word(r, at + 0xD) as u32).checked_sub(0xB274)?;
        (who % 0x26 == 0 && who / 0x26 < JUGDRAL.len() as u32).then(|| (who / 0x26, 0x7E0000 | word(r, at + 0xA) as u32))
    }).collect()
}
const JUGDRAL: &[&str] = &["Sigurd", "Naoise", "Alec", "Arden", "Finn", "Quan", "Midir", "Lewyn", "Chulainn", "Azelle", "Jamke", "Claud", "Beowolf", "Lex", "Dew", "Deirdre", "Ethlyn", "Lachesis", "Ayra", "Erinys", "Tailtiu", "Silvia", "Edain", "Brigid", "Seliph", "Shannan", "Dalvin", "Asaello", "Leif", "Iuchar", "Charlot", "Hawk", "Tristan", "Finn", "Deimne", "Hannibal", "Ares", "Amid", "Oifey", "Daisy", "Creidne", "Muirne", "Julia", "Altena", "Hermina", "Linda", "Laylea", "Jeanne", "Iucharba", "Scáthach", "Febail", "Coirpre", "Ced", "Diarmuid", "Lester", "Arthur", "Patty", "Larcei", "Lana", "Fee", "Tine", "Lene", "Nanna"];
/// Thracia 776 : les suivants rejoignent Leif plus tard ; leur nom n'est pas vérifié, ils gardent leur numéro.
const THRACIA: &[&str] = &["", "Leif", "Finn", "Osian", "Halvan", "Eyvel", "Dagdar", "Ralph", "Marty", "Ronan", "Miranda", "Safy", "Lara", "Brighton", "Fergus", "Eda", "Asbel", "N° 17", "N° 18", "Nanna", "N° 20", "N° 21", "N° 22", "N° 23", "N° 24", "N° 25", "N° 26", "N° 27", "N° 28", "N° 29", "N° 30", "N° 31", "N° 32", "N° 33", "N° 34", "N° 35", "N° 36", "N° 37", "N° 38", "N° 39", "N° 40", "N° 41", "N° 42", "N° 43", "N° 44", "N° 45", "N° 46", "N° 47", "N° 48", "N° 49", "N° 50", "N° 51", "N° 52", "N° 53", "N° 54", "N° 55", "N° 56", "N° 57", "N° 58", "N° 59", "N° 60", "N° 61", "N° 62", "N° 63"];
/// Buu's Fury : seul Goku est identifié, les autres gardent leur rang dans le jeu.
const BUU: &[&str] = &["Goku", "N° 2", "N° 3", "N° 4", "N° 5", "N° 6", "N° 7", "N° 8", "N° 9", "N° 10"];
fn buu(r: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let mut v: Vec<_> = ["Force", "Pouvoir", "Endurance", "Vitesse"].into_iter().zip(0x12..).map(|(w, o)| (w, 0, r(at + o).to_string())).collect();
    v.push(("Expérience", 0, word(r, at + 0xE).to_string()));
    v
}
/// Ys III : chaque objet a sa case, dans l'ordre du menu.
const YS3: [&str; 41] = [
    "Short Sword", "Long Sword", "Broad Sword", "Banded Sword", "Flame Sword", "Leather Armor", "Chain Mail", "Plate Mail", "Banded Armor", "Battle Armor",
    "Wood Shield", "Small Shield", "Large Shield", "Banded Shield", "Battle Shield", "Power Ring", "Shield Ring", "Time Ring", "Healing Ring", "Protection Ring",
    "Medicinal Herb", "Brocia's Medicine", "Mirror of Illusion", "Amulet", "Ogre's Ball of Fire",
    "Warehouse Key", "Robert's Pendant", "Firedragon's Amulet", "Mission's Tablet", "Judgement Staff", "Garnet Bracelet", "Prison Key", "Blue Bracelet",
    "The Evil Night", "Fairy Necklace", "Edgar's Letter", "Shining Crystal", "Statue 1", "Statue 2", "Statue 3", "Statue 4",
];
/// E.V.O. : la vie et la défense sont écrites en décimal, le reste non.
fn decimal(v: u8) -> u16 { (v >> 4) as u16 * 10 + (v & 15) as u16 }
fn eden(r: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let points = (0..3).map(|k| (r(at + 13 + k) as u32) << (k * 8)).sum::<u32>();
    std::iter::once(("Points d'évolution", 0, points.to_string()))
        .chain(["Morsure", "Force", "Coup de pied", "Charge", "Corne"].into_iter().zip(4..).map(|(w, o)| (w, 0, r(at + o).to_string())))
        .chain([("Défense", 0, decimal(r(at + 10)).to_string())]).collect()
}
/// Harvest Moon : les réserves, les bêtes, puis l'affection des filles du village.
fn farm(r: Read, _: u32) -> Vec<(&'static str, usize, String)> {
    [("Bois", word(r, 0x7F1F0C)), ("Foin", word(r, 0x7F1F10)), ("Vaches", r(0x7F1F0A) as usize), ("Poules", r(0x7F1F0B) as usize)].into_iter().map(|(w, n)| (w, 0, n.to_string()))
        .chain(["Maria", "Ann", "Nina", "Ellen", "Eva"].into_iter().zip(0..).map(|(w, k)| (w, word(r, 0x7F1F1F + k * 2))).filter(|t| t.1 != 0).map(|(w, n)| (w, 0, n.to_string()))).collect()
}
const KANA_LOCUS: Letters = Letters { runs: &[(0x30, '0', 10), (0x41, 'A', 26)], odd: &[(0x05, "か"), (0x06, "が"), (0x07, "き"), (0x08, "ぎ"), (0x09, "く"), (0x0A, "ぐ"), (0x0B, "け"), (0x0C, "げ"), (0x0D, "こ"), (0x0E, "ご"), (0x0F, "さ"), (0x10, "ざ"), (0x11, "し"), (0x12, "じ"), (0x13, "す"), (0x14, "ず"), (0x15, "せ"), (0x16, "ぜ"), (0x17, "そ"), (0x18, "ぞ"), (0x19, "た"), (0x1A, "だ"), (0x1B, "ち"), (0x1C, "ぢ"), (0x1D, "っ"), (0x1E, "つ"), (0x1F, "づ"), (0x20, " "), (0x2D, "ー"), (0x60, "う"), (0x61, "ぇ"), (0x62, "え"), (0x63, "ぉ"), (0x64, "お"), (0x7C, "あ"), (0x7D, "ぃ"), (0x7E, "い"), (0x7F, "ぅ"), (0x80, "て"), (0x81, "で"), (0x82, "と"), (0x83, "ど"), (0x84, "な"), (0x85, "に"), (0x86, "ぬ"), (0x87, "ね"), (0x88, "の"), (0x89, "は"), (0x8A, "ば"), (0x8B, "ぱ"), (0x8C, "ひ"), (0x8D, "び"), (0x8E, "ぴ"), (0x8F, "ふ"), (0x90, "ぶ"), (0x91, "ぷ"), (0x92, "へ"), (0x93, "べ"), (0x94, "ぺ"), (0x95, "ほ"), (0x96, "ぼ"), (0x97, "ぽ"), (0x98, "ま"), (0x99, "み"), (0x9A, "む"), (0x9B, "め"), (0x9C, "も"), (0x9D, "ゃ"), (0x9E, "や"), (0x9F, "ゅ"), (0xA0, "ゆ"), (0xA1, "ょ"), (0xA2, "よ"), (0xA3, "ら"), (0xA4, "り"), (0xA5, "る"), (0xA6, "れ"), (0xA7, "ろ"), (0xA8, "わ"), (0xA9, "を"), (0xAA, "ん"), (0xAD, "ァ"), (0xAE, "ア"), (0xAF, "ィ"), (0xB0, "イ"), (0xB1, "ゥ"), (0xB2, "ウ"), (0xB3, "ェ"), (0xB4, "エ"), (0xB5, "ォ"), (0xB6, "オ"), (0xB7, "カ"), (0xB8, "ガ"), (0xB9, "キ"), (0xBA, "ギ"), (0xBB, "ク"), (0xBC, "グ"), (0xBD, "ケ"), (0xBE, "ゲ"), (0xBF, "コ"), (0xC0, "ゴ"), (0xC1, "サ"), (0xC2, "ザ"), (0xC3, "シ"), (0xC4, "ジ"), (0xC5, "ス"), (0xC6, "ズ"), (0xC7, "セ"), (0xC8, "ゼ"), (0xC9, "ソ"), (0xCA, "ゾ"), (0xCB, "タ"), (0xCC, "ダ"), (0xCD, "チ"), (0xCE, "ヂ"), (0xCF, "ッ"), (0xD0, "ツ"), (0xD1, "ヅ"), (0xD2, "テ"), (0xD3, "デ"), (0xD4, "ト"), (0xD5, "ド"), (0xD6, "ナ"), (0xD7, "ニ"), (0xD8, "ヌ"), (0xD9, "ネ"), (0xDA, "ノ"), (0xDB, "ハ"), (0xDC, "バ"), (0xDD, "パ"), (0xDE, "ヒ"), (0xDF, "ビ"), (0xE0, "ピ"), (0xE1, "フ"), (0xE2, "ブ"), (0xE3, "プ"), (0xE4, "ヘ"), (0xE5, "ベ"), (0xE6, "ペ"), (0xE7, "ホ"), (0xE8, "ボ"), (0xE9, "ポ"), (0xEA, "マ"), (0xEB, "ミ"), (0xEC, "ム"), (0xED, "メ"), (0xEE, "モ"), (0xEF, "ャ"), (0xF0, "ヤ"), (0xF1, "ュ"), (0xF2, "ユ"), (0xF3, "ョ"), (0xF4, "ヨ"), (0xF5, "ラ"), (0xF6, "リ"), (0xF7, "ル"), (0xF8, "レ"), (0xF9, "ロ"), (0xFA, "ワ"), (0xFB, "ヲ"), (0xFC, "ン")] };
/// Wizardry sur Game Boy Color : douze octets par objet, l'adresse du nom anglais d'abord. Un zéro annonce un dessin de deux octets, deux zéros finissent le nom.
fn locus(rom: &[u8], _: usize) -> Vec<String> {
    std::iter::once(String::new()).chain((0..121).map(|i| {
        let Some(&[bank, lo, hi]) = rom.get(0x2800B + 12 * i..0x2800E + 12 * i) else { return String::new() };
        if bank != 10 || !(0x40..0x80).contains(&hi) { return String::new() }
        let (mut at, mut word) = (0x24000 + (hi as usize) * 256 + lo as usize, String::new());
        while word.len() < 32 {
            match rom.get(at..at + 3) {
                Some(&[0, 0, _]) | None => break,
                Some(&[0, a, b]) => { word += match (a, b) { (1, 0x38) => " of ", (4, 0x0E) => "RING", (4, 0x11) => "KEY", (4, 0x0F) => "POTION", (4, 0x10) => "SCROLL", _ => "" }; at += 3 }
                Some(t) => { if t[0].is_ascii_graphic() || t[0] == b' ' { word.push(t[0] as char) } at += 1 }
            }
        }
        word
    })).collect()
}
/// Les trois épisodes rangent leurs personnages de la même façon ; le groupe est une liste de rangs.
const fn overlord(mark: &'static [(usize, &'static [u8])], kit: fn(Read, u32) -> Vec<(&'static str, usize, String)>) -> Sheet {
    Sheet {
        system: "gbc", mark, letters: KANA_LOCUS, names: Names::Told(locus, 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team { at: 0xC0F9, step: 0x6E, seats: 20, who: Who::Counted(0xC109, 0xC103), called: Called::Inside(0x13, 8), level: 0x32, hp: (0x2E, 0x30), kit: Some(kit), ..TEAM }),
        bags: &[], shelves: &[],
    }
}
fn locus_kit(r: Read, at: u32, sorts: &[(usize, &'static str)]) -> Vec<(&'static str, usize, String)> {
    (0..8).map(|k| r(at + 0x5B + k) as usize).filter(|v| *v != 0 && *v != 0xFF).map(|v| (sorted(v, sorts), v, String::new()))
        .chain(["Force", "Intelligence", "Piété", "Vitalité", "Agilité", "Chance"].into_iter().zip(0x1C..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
}
const KANA_EMPIRE: Letters = Letters { runs: &[(0x30, '0', 10), (0x41, 'A', 26)], odd: &[(0x01, "を"), (0x02, "ぁ"), (0x03, "ぃ"), (0x04, "ぅ"), (0x05, "ぇ"), (0x06, "ぉ"), (0x07, "ゃ"), (0x08, "ゅ"), (0x09, "ょ"), (0x0A, "っ"), (0x0B, "あ"), (0x0C, "い"), (0x0D, "う"), (0x0E, "え"), (0x0F, "お"), (0x10, "か"), (0x11, "き"), (0x12, "く"), (0x13, "け"), (0x14, "こ"), (0x15, "さ"), (0x16, "し"), (0x17, "す"), (0x18, "せ"), (0x19, "そ"), (0x1A, "た"), (0x1B, "ち"), (0x1C, "つ"), (0x1D, "て"), (0x1E, "と"), (0x1F, "な"), (0x20, " "), (0x22, "ド"), (0x23, "バ"), (0x24, "ビ"), (0x26, "ブ"), (0x27, "ベ"), (0x28, "ボ"), (0x29, "パ"), (0x2B, "+"), (0x2C, "ピ"), (0x2D, "ー"), (0x3C, "プ"), (0x3E, "ポ"), (0x40, "に"), (0x5B, "ぬ"), (0x5C, "ね"), (0x5D, "の"), (0x5E, "は"), (0x5F, "ひ"), (0x60, "ふ"), (0x7C, "ほ"), (0x7D, "ま"), (0x7E, "み"), (0x7F, "む"), (0x80, "め"), (0x81, "も"), (0x82, "や"), (0x83, "ゆ"), (0x84, "よ"), (0x85, "ら"), (0x86, "り"), (0x87, "る"), (0x88, "れ"), (0x89, "ろ"), (0x8A, "わ"), (0x8B, "ん"), (0x8D, "が"), (0x8E, "ぎ"), (0x8F, "ぐ"), (0x90, "げ"), (0x91, "ご"), (0x92, "ざ"), (0x93, "じ"), (0x94, "ず"), (0x95, "ぜ"), (0x96, "ぞ"), (0x97, "だ"), (0x98, "ぢ"), (0x99, "づ"), (0x9A, "で"), (0x9B, "ど"), (0x9C, "ば"), (0x9D, "び"), (0x9E, "ぶ"), (0x9F, "ぼ"), (0xA0, "ぱ"), (0xA1, "ぴ"), (0xA2, "ぷ"), (0xA3, "ぽ"), (0xA5, " "), (0xA7, "ァ"), (0xA8, "ィ"), (0xA9, "ゥ"), (0xAA, "ェ"), (0xAB, "ォ"), (0xAC, "ャ"), (0xAD, "ュ"), (0xAE, "ョ"), (0xAF, "ッ"), (0xB0, "ー"), (0xB1, "ア"), (0xB2, "イ"), (0xB3, "ウ"), (0xB4, "エ"), (0xB5, "オ"), (0xB6, "カ"), (0xB7, "キ"), (0xB8, "ク"), (0xB9, "ケ"), (0xBA, "コ"), (0xBB, "サ"), (0xBC, "シ"), (0xBD, "ス"), (0xBE, "セ"), (0xBF, "ソ"), (0xC0, "タ"), (0xC1, "チ"), (0xC2, "ツ"), (0xC3, "テ"), (0xC4, "ト"), (0xC5, "ナ"), (0xC6, "ニ"), (0xC7, "ヌ"), (0xC8, "ネ"), (0xC9, "ノ"), (0xCA, "ハ"), (0xCB, "ヒ"), (0xCC, "フ"), (0xCD, "ヘ"), (0xCE, "ホ"), (0xCF, "マ"), (0xD0, "ミ"), (0xD1, "ム"), (0xD2, "メ"), (0xD3, "モ"), (0xD4, "ヤ"), (0xD5, "ユ"), (0xD6, "ヨ"), (0xD7, "ラ"), (0xD8, "リ"), (0xD9, "ル"), (0xDA, "レ"), (0xDB, "ロ"), (0xDC, "ワ"), (0xDD, "ン"), (0xE1, "ヴ"), (0xE2, "ガ"), (0xE3, "ギ"), (0xE4, "グ"), (0xE5, "ゲ"), (0xE6, "ゴ"), (0xE7, "ザ"), (0xE8, "ジ"), (0xE9, "ズ"), (0xEA, "ゼ"), (0xEB, "ゾ"), (0xEC, "ダ"), (0xED, "ヂ"), (0xEE, "ヅ"), (0xEF, "デ")] };
/// Wizardry Empire : quatorze objets sur chacun, suivis d'une marque ; le bit fort dit qu'il est porté.
const EMPIRE: &[(usize, &str)] = &[(0, "Arme"), (6, "Objet"), (11, "Arme"), (100, "Armure"), (130, "Bouclier"), (145, "Casque"), (159, "Gants"), (171, "Accessoire"), (179, "Objet"), (202, "Accessoire"), (212, "Arme")];
const EMPIRE1: &[(usize, &str)] = &[(215, "Armure"), (217, "Bouclier"), (219, "Casque"), (221, "Gants"), (223, "Objet")];
const EMPIRE2: &[(usize, &str)] = &[(214, "Objet"), (221, "Arme"), (222, "Casque"), (223, "Gants"), (224, "Armure"), (225, "Arme"), (226, "Bouclier"), (227, "Arme"), (230, "Armure"), (232, "Bouclier"), (234, "Casque"), (236, "Gants"), (238, "Objet")];
fn empire_kit(r: Read, at: u32, more: &[(usize, &'static str)]) -> Vec<(&'static str, usize, String)> {
    let gold = (0..3).map(|k| (r(at + 0x5A + k) as u32) << (k * 8)).sum::<u32>();
    (0..14).map(|k| (r(at + 0x12 + k * 2) as usize, r(at + 0x13 + k * 2))).filter(|t| t.0 != 0xFF)
        .map(|(v, on)| (if on & 0x80 == 0 { "Dans le sac" } else if v < more[0].0 { sorted(v, EMPIRE) } else { sorted(v, more) }, v, String::new()))
        .chain(["Force", "Intelligence", "Piété", "Vitalité", "Agilité", "Chance"].into_iter().zip(0x52..).map(|(w, o)| (w, 0, r(at + o).to_string()))).chain([("Or", 0, gold.to_string())]).collect()
}
const fn empire(mark: &'static [(usize, &'static [u8])], kit: fn(Read, u32) -> Vec<(&'static str, usize, String)>) -> Sheet {
    Sheet {
        system: "gbc", mark, letters: KANA_EMPIRE, names: Names::Even(0xA0000, 0x28, 17), tales: None, own: &[], money: None,
        team: Some(Team { at: 0xA000, step: 0x80, seats: 20, who: Who::Counted(0xCB85, 0xCB86), called: Called::Inside(1, 8), level: 0xE, hp: (0x63, 0x65), kit: Some(kit), ..TEAM }),
        bags: &[], shelves: &[],
    }
}
/// Shin Megami Tensei II et « if... » : six caractéristiques d'un octet à la suite.
const fn samael(mark: &'static [(usize, &'static [u8])], kit: fn(Read, u32) -> Vec<(&'static str, usize, String)>) -> Sheet {
    Sheet {
        system: "snes", mark, letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E1000, step: 0x60, seats: 2, who: Who::Seen(|r, at| r(at + 1) & 0x80 != 0), called: Called::Fixed(None, &["Héros", "Compagnon 2"]), level: 0xA, hp: (0x10, 0x12), mp: Some((0x14, 0x16)), kit: Some(kit), ..TEAM }),
        bags: &[], shelves: &[],
    }
}
fn samael_kit(r: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Force", "Intelligence", "Magie", "Vitalité", "Vitesse", "Chance"].into_iter().zip(at..).map(|(w, a)| (w, 0, r(a).to_string())).collect()
}
const KANA_DQ3: Letters = Letters { runs: &[], odd: &[(0x0C, "あ"), (0x0D, "い"), (0x0E, "う"), (0x0F, "え"), (0x10, "お"), (0x11, "か"), (0x12, "き"), (0x13, "く"), (0x14, "け"), (0x15, "こ"), (0x16, "さ"), (0x17, "し"), (0x18, "す"), (0x19, "せ"), (0x1A, "そ"), (0x1B, "た"), (0x1C, "ち"), (0x1D, "つ"), (0x1E, "て"), (0x1F, "と"), (0x20, "な"), (0x21, "に"), (0x22, "ぬ"), (0x23, "ね"), (0x24, "の"), (0x25, "は"), (0x26, "ひ"), (0x27, "ふ"), (0x28, "へ"), (0x29, "ほ"), (0x2A, "ま"), (0x2B, "み"), (0x2C, "む"), (0x2D, "め"), (0x2E, "も"), (0x2F, "や"), (0x30, "ゆ"), (0x31, "よ"), (0x32, "ら"), (0x33, "り"), (0x34, "る"), (0x35, "れ"), (0x36, "ろ"), (0x37, "わ"), (0x38, "を"), (0x39, "ん"), (0x3A, "ぁ"), (0x3B, "ぃ"), (0x3C, "ぅ"), (0x3D, "ぇ"), (0x3E, "ぉ"), (0x3F, "っ"), (0x40, "ゃ"), (0x41, "ゅ"), (0x42, "ょ"), (0x43, "ア"), (0x44, "イ"), (0x45, "ウ"), (0x46, "エ"), (0x47, "オ"), (0x48, "カ"), (0x49, "キ"), (0x4A, "ク"), (0x4B, "ケ"), (0x4C, "コ"), (0x4D, "サ"), (0x4E, "シ"), (0x4F, "ス"), (0x50, "セ"), (0x51, "ソ"), (0x52, "タ"), (0x53, "チ"), (0x54, "ツ"), (0x55, "テ"), (0x56, "ト"), (0x57, "ナ"), (0x58, "ニ"), (0x59, "ヌ"), (0x5A, "ネ"), (0x5B, "ノ"), (0x5C, "ハ"), (0x5D, "ヒ"), (0x5E, "フ"), (0x5F, "ヘ"), (0x60, "ホ"), (0x61, "マ"), (0x62, "ミ"), (0x63, "ム"), (0x64, "メ"), (0x65, "モ"), (0x66, "ヤ"), (0x67, "ユ"), (0x68, "ヨ"), (0x69, "ラ"), (0x6A, "リ"), (0x6B, "ル"), (0x6C, "レ"), (0x6D, "ロ"), (0x6E, "ワ"), (0x6F, "ヲ"), (0x70, "ン"), (0x71, "ァ"), (0x72, "ィ"), (0x73, "ゥ"), (0x74, "ェ"), (0x75, "ォ"), (0x76, "ッ"), (0x77, "ャ"), (0x78, "ュ"), (0x79, "ョ"), (0x7D, "ー"), (0xC9, "が"), (0xCA, "ぎ"), (0xCB, "ぐ"), (0xCC, "げ"), (0xCD, "ご"), (0xCE, "ざ"), (0xCF, "じ"), (0xD0, "ず"), (0xD1, "ぜ"), (0xD2, "ぞ"), (0xD3, "だ"), (0xD4, "ぢ"), (0xD5, "づ"), (0xD6, "で"), (0xD7, "ど"), (0xD8, "ば"), (0xD9, "び"), (0xDA, "ぶ"), (0xDB, "べ"), (0xDC, "ぼ"), (0xDE, "ガ"), (0xDF, "ギ"), (0xE0, "グ"), (0xE1, "ゲ"), (0xE2, "ゴ"), (0xE3, "ザ"), (0xE4, "ジ"), (0xE5, "ズ"), (0xE6, "ゼ"), (0xE7, "ゾ"), (0xE8, "ダ"), (0xE9, "ヂ"), (0xEA, "ヅ"), (0xEB, "デ"), (0xEC, "ド"), (0xED, "バ"), (0xEE, "ビ"), (0xEF, "ブ"), (0xF0, "ベ"), (0xF1, "ボ"), (0xF2, "ぱ"), (0xF3, "ぴ"), (0xF4, "ぷ"), (0xF5, "ぺ"), (0xF6, "ぽ"), (0xF7, "パ"), (0xF8, "ピ"), (0xF9, "プ"), (0xFA, "ペ"), (0xFB, "ポ")] };
const KANA_DQ5: Letters = Letters { runs: &[], odd: &[(0x10, "あ"), (0x11, "い"), (0x12, "う"), (0x13, "え"), (0x14, "お"), (0x15, "か"), (0x16, "き"), (0x17, "く"), (0x18, "け"), (0x19, "こ"), (0x1A, "さ"), (0x1B, "し"), (0x1C, "す"), (0x1D, "せ"), (0x1E, "そ"), (0x1F, "た"), (0x20, "ち"), (0x21, "つ"), (0x22, "て"), (0x23, "と"), (0x24, "な"), (0x25, "に"), (0x26, "ぬ"), (0x27, "ね"), (0x28, "の"), (0x29, "は"), (0x2A, "ひ"), (0x2B, "ふ"), (0x2C, "へ"), (0x2D, "ほ"), (0x2E, "ま"), (0x2F, "み"), (0x30, "む"), (0x31, "め"), (0x32, "も"), (0x33, "や"), (0x34, "ゆ"), (0x35, "よ"), (0x36, "ら"), (0x37, "り"), (0x38, "る"), (0x39, "れ"), (0x3A, "ろ"), (0x3B, "わ"), (0x3C, "を"), (0x3D, "ん"), (0x3E, "っ"), (0x3F, "ゃ"), (0x40, "ゅ"), (0x41, "ょ"), (0x42, "ア"), (0x43, "イ"), (0x44, "ウ"), (0x45, "エ"), (0x46, "オ"), (0x47, "カ"), (0x48, "キ"), (0x49, "ク"), (0x4A, "ケ"), (0x4B, "コ"), (0x4C, "サ"), (0x4D, "シ"), (0x4E, "ス"), (0x4F, "セ"), (0x50, "ソ"), (0x51, "タ"), (0x52, "チ"), (0x53, "ツ"), (0x54, "テ"), (0x55, "ト"), (0x56, "ナ"), (0x57, "ニ"), (0x58, "ヌ"), (0x59, "ネ"), (0x5A, "ノ"), (0x5B, "ハ"), (0x5C, "ヒ"), (0x5D, "フ"), (0x5E, "ヘ"), (0x5F, "ホ"), (0x60, "マ"), (0x61, "ミ"), (0x62, "ム"), (0x63, "メ"), (0x64, "モ"), (0x65, "ヤ"), (0x66, "ユ"), (0x67, "ヨ"), (0x68, "ラ"), (0x69, "リ"), (0x6A, "ル"), (0x6B, "レ"), (0x6C, "ロ"), (0x6D, "ワ"), (0x6E, "ヲ"), (0x6F, "ン"), (0x70, "ッ"), (0x71, "ャ"), (0x72, "ュ"), (0x73, "ョ"), (0x74, "ァ"), (0x75, "ィ"), (0x76, "ェ"), (0x77, "ォ"), (0x78, "ー"), (0x83, "\u{309A}"), (0x84, "\u{3099}")] };
const KANA_DQ6: Letters = Letters { runs: &[], odd: &[(0x01, "0"), (0x02, "1"), (0x03, "2"), (0x04, "3"), (0x05, "4"), (0x06, "5"), (0x07, "6"), (0x08, "7"), (0x09, "8"), (0x0A, "9"), (0x10, "あ"), (0x11, "い"), (0x12, "う"), (0x13, "え"), (0x14, "お"), (0x15, "か"), (0x16, "き"), (0x17, "く"), (0x18, "け"), (0x19, "こ"), (0x1A, "さ"), (0x1B, "し"), (0x1C, "す"), (0x1D, "せ"), (0x1E, "そ"), (0x1F, "た"), (0x20, "ち"), (0x21, "つ"), (0x22, "て"), (0x23, "と"), (0x24, "な"), (0x25, "に"), (0x26, "ぬ"), (0x27, "ね"), (0x28, "の"), (0x29, "は"), (0x2A, "ひ"), (0x2B, "ふ"), (0x2C, "へ"), (0x2D, "ほ"), (0x2E, "ま"), (0x2F, "み"), (0x30, "む"), (0x31, "め"), (0x32, "も"), (0x33, "や"), (0x34, "ゆ"), (0x35, "よ"), (0x36, "ら"), (0x37, "り"), (0x38, "る"), (0x39, "れ"), (0x3A, "ろ"), (0x3B, "わ"), (0x3C, "を"), (0x3D, "ん"), (0x3E, "っ"), (0x3F, "ゃ"), (0x40, "ゅ"), (0x41, "ょ"), (0x42, "ア"), (0x43, "イ"), (0x44, "ウ"), (0x45, "エ"), (0x46, "オ"), (0x47, "カ"), (0x48, "キ"), (0x49, "ク"), (0x4A, "ケ"), (0x4B, "コ"), (0x4C, "サ"), (0x4D, "シ"), (0x4E, "ス"), (0x4F, "セ"), (0x50, "ソ"), (0x51, "タ"), (0x52, "チ"), (0x53, "ツ"), (0x54, "テ"), (0x55, "ト"), (0x56, "ナ"), (0x57, "ニ"), (0x58, "ヌ"), (0x59, "ネ"), (0x5A, "ノ"), (0x5B, "ハ"), (0x5C, "ヒ"), (0x5D, "フ"), (0x5E, "ヘ"), (0x5F, "ホ"), (0x60, "マ"), (0x61, "ミ"), (0x62, "ム"), (0x63, "メ"), (0x64, "モ"), (0x65, "ヤ"), (0x66, "ユ"), (0x67, "ヨ"), (0x68, "ラ"), (0x69, "リ"), (0x6A, "ル"), (0x6B, "レ"), (0x6C, "ロ"), (0x6D, "ワ"), (0x6E, "ヲ"), (0x6F, "ン"), (0x70, "ッ"), (0x71, "ャ"), (0x72, "ュ"), (0x73, "ョ"), (0x74, "ァ"), (0x75, "ィ"), (0x76, "ェ"), (0x77, "ォ"), (0x78, "ー"), (0xC9, "が"), (0xCA, "ぎ"), (0xCB, "ぐ"), (0xCC, "げ"), (0xCD, "ご"), (0xCE, "ざ"), (0xCF, "じ"), (0xD0, "ず"), (0xD1, "ぜ"), (0xD2, "ぞ"), (0xD3, "だ"), (0xD4, "ぢ"), (0xD5, "づ"), (0xD6, "で"), (0xD7, "ど"), (0xD8, "ば"), (0xD9, "び"), (0xDA, "ぶ"), (0xDB, "べ"), (0xDC, "ぼ"), (0xDE, "ガ"), (0xDF, "ギ"), (0xE0, "グ"), (0xE1, "ゲ"), (0xE2, "ゴ"), (0xE3, "ザ"), (0xE4, "ジ"), (0xE5, "ズ"), (0xE6, "ゼ"), (0xE7, "ゾ"), (0xE8, "ダ"), (0xE9, "ヂ"), (0xEA, "ヅ"), (0xEB, "デ"), (0xEC, "ド"), (0xED, "バ"), (0xEE, "ビ"), (0xEF, "ブ"), (0xF0, "ベ"), (0xF1, "ボ"), (0xF2, "ぱ"), (0xF3, "ぴ"), (0xF4, "ぷ"), (0xF5, "ぺ"), (0xF6, "ぽ"), (0xF7, "パ"), (0xF8, "ピ"), (0xF9, "プ"), (0xFA, "ペ"), (0xFB, "ポ")] };
const KANA_DQ12: Letters = Letters { runs: &[], odd: &[(0x0F, "あ"), (0x10, "い"), (0x11, "う"), (0x12, "え"), (0x13, "お"), (0x14, "か"), (0x15, "き"), (0x16, "く"), (0x17, "け"), (0x18, "こ"), (0x19, "さ"), (0x1A, "し"), (0x1B, "す"), (0x1C, "せ"), (0x1D, "そ"), (0x1E, "た"), (0x1F, "ち"), (0x20, "つ"), (0x21, "て"), (0x22, "と"), (0x23, "な"), (0x24, "に"), (0x25, "ぬ"), (0x26, "ね"), (0x27, "の"), (0x28, "は"), (0x29, "ひ"), (0x2A, "ふ"), (0x2B, "へ"), (0x2C, "ほ"), (0x2D, "ま"), (0x2E, "み"), (0x2F, "む"), (0x30, "め"), (0x31, "も"), (0x32, "や"), (0x33, "ゆ"), (0x34, "よ"), (0x35, "ら"), (0x36, "り"), (0x37, "る"), (0x38, "れ"), (0x39, "ろ"), (0x3A, "わ"), (0x3B, "を"), (0x3C, "ん"), (0x3D, "っ"), (0x3E, "ゃ"), (0x3F, "ゅ"), (0x40, "ょ"), (0x41, "ア"), (0x42, "イ"), (0x43, "ウ"), (0x44, "エ"), (0x45, "オ"), (0x46, "カ"), (0x47, "キ"), (0x48, "ク"), (0x49, "ケ"), (0x4A, "コ"), (0x4B, "サ"), (0x4C, "シ"), (0x4D, "ス"), (0x4E, "セ"), (0x4F, "ソ"), (0x50, "タ"), (0x51, "チ"), (0x52, "ツ"), (0x53, "テ"), (0x54, "ト"), (0x55, "ナ"), (0x56, "ニ"), (0x57, "ヌ"), (0x58, "ネ"), (0x59, "ノ"), (0x5A, "ハ"), (0x5B, "ヒ"), (0x5C, "フ"), (0x5D, "ヘ"), (0x5E, "ホ"), (0x5F, "マ"), (0x60, "ミ"), (0x61, "ム"), (0x62, "メ"), (0x63, "モ"), (0x64, "ヤ"), (0x65, "ユ"), (0x66, "ヨ"), (0x67, "ラ"), (0x68, "リ"), (0x69, "ル"), (0x6A, "レ"), (0x6B, "ロ"), (0x6C, "ワ"), (0x6D, "ヲ"), (0x6E, "ン"), (0x6F, "ッ"), (0x70, "ャ"), (0x71, "ュ"), (0x72, "ョ"), (0x73, "ァ"), (0x74, "ィ"), (0x75, "ェ"), (0x76, "ォ"), (0x77, "ー"), (0x82, "゜"), (0x83, "゛"), (0x84, "゜")] };
const KANA_RS3: Letters = Letters { runs: &[], odd: &[(0x50, " "), (0x82, "ア"), (0x83, "イ"), (0x84, "ウ"), (0x85, "エ"), (0x86, "オ"), (0x87, "カ"), (0x88, "キ"), (0x89, "ク"), (0x8A, "ケ"), (0x8B, "コ"), (0x8C, "サ"), (0x8D, "シ"), (0x8E, "ス"), (0x8F, "セ"), (0x90, "ソ"), (0x91, "タ"), (0x92, "チ"), (0x93, "ツ"), (0x94, "テ"), (0x95, "ト"), (0x96, "ナ"), (0x97, "ニ"), (0x98, "ヌ"), (0x99, "ネ"), (0x9A, "ノ"), (0x9B, "ハ"), (0x9C, "ヒ"), (0x9D, "フ"), (0x9E, "ヘ"), (0x9F, "ホ"), (0xA0, "マ"), (0xA1, "ミ"), (0xA2, "ム"), (0xA3, "メ"), (0xA4, "モ"), (0xA5, "ヤ"), (0xA6, "ユ"), (0xA7, "ヨ"), (0xA8, "ラ"), (0xA9, "リ"), (0xAA, "ル"), (0xAB, "レ"), (0xAC, "ロ"), (0xAD, "ワ"), (0xAE, "ン"), (0xAF, "ァ"), (0xB0, "ィ"), (0xB1, "ゥ"), (0xB2, "ェ"), (0xB3, "ォ"), (0xB4, "ャ"), (0xB5, "ュ"), (0xB6, "ョ"), (0xB7, "ッ"), (0xCB, "ガ"), (0xCC, "ギ"), (0xCD, "グ"), (0xCE, "ゲ"), (0xCF, "ゴ"), (0xD0, "ザ"), (0xD1, "ジ"), (0xD2, "ズ"), (0xD3, "ゼ"), (0xD4, "ゾ"), (0xD5, "ダ"), (0xD6, "ヂ"), (0xD7, "ヅ"), (0xD8, "デ"), (0xD9, "ド"), (0xDA, "バ"), (0xDB, "ビ"), (0xDC, "ブ"), (0xDD, "ベ"), (0xDE, "ボ"), (0xDF, "パ"), (0xE0, "ピ"), (0xE1, "プ"), (0xE2, "ペ"), (0xE3, "ポ"), (0xE4, "ヴ"), (0xE5, "ー"), (0xE6, "・")] };
const KANA_TALES: Letters = Letters { runs: &[], odd: &[(0x10, "0"), (0x11, "1"), (0x12, "2"), (0x13, "3"), (0x14, "4"), (0x15, "5"), (0x16, "6"), (0x17, "7"), (0x18, "8"), (0x19, "9"), (0x1F, "?"), (0x21, "A"), (0x22, "B"), (0x23, "C"), (0x24, "D"), (0x25, "E"), (0x26, "F"), (0x27, "G"), (0x28, "H"), (0x29, "I"), (0x2A, "J"), (0x2B, "K"), (0x2C, "L"), (0x2D, "M"), (0x2E, "N"), (0x2F, "O"), (0x30, "P"), (0x31, "Q"), (0x32, "R"), (0x33, "S"), (0x34, "T"), (0x35, "U"), (0x36, "V"), (0x37, "W"), (0x38, "X"), (0x39, "Y"), (0x3A, "Z"), (0x44, "ァ"), (0x45, "ィ"), (0x46, "ゥ"), (0x47, "ェ"), (0x48, "ォ"), (0x49, "ャ"), (0x4A, "ュ"), (0x4B, "ョ"), (0x4C, "ッ"), (0x4D, "ー"), (0x4E, "ア"), (0x4F, "イ"), (0x50, "ウ"), (0x51, "エ"), (0x52, "オ"), (0x53, "カ"), (0x54, "キ"), (0x55, "ク"), (0x56, "ケ"), (0x57, "コ"), (0x58, "サ"), (0x59, "シ"), (0x5A, "ス"), (0x5B, "セ"), (0x5C, "ソ"), (0x5D, "タ"), (0x5E, "チ"), (0x5F, "ツ"), (0x60, "テ"), (0x61, "ト"), (0x62, "ナ"), (0x63, "ニ"), (0x64, "ヌ"), (0x65, "ネ"), (0x66, "ノ"), (0x67, "ハ"), (0x68, "ヒ"), (0x69, "フ"), (0x6A, "ヘ"), (0x6B, "ホ"), (0x6C, "マ"), (0x6D, "ミ"), (0x6E, "ム"), (0x6F, "メ"), (0x70, "モ"), (0x71, "ヤ"), (0x72, "ユ"), (0x73, "ヨ"), (0x74, "ラ"), (0x75, "リ"), (0x76, "ル"), (0x77, "レ"), (0x78, "ロ"), (0x79, "ワ"), (0x7A, "ン"), (0xC0, "ヴ"), (0xC1, "ガ"), (0xC2, "ギ"), (0xC3, "グ"), (0xC4, "ゲ"), (0xC5, "ゴ"), (0xC6, "ザ"), (0xC7, "ジ"), (0xC8, "ズ"), (0xC9, "ゼ"), (0xCA, "ゾ"), (0xCB, "ダ"), (0xCC, "ヂ"), (0xCD, "ヅ"), (0xCE, "デ"), (0xCF, "ド"), (0xD0, "バ"), (0xD1, "ビ"), (0xD2, "ブ"), (0xD3, "ベ"), (0xD4, "ボ"), (0xE9, "パ"), (0xEA, "ピ"), (0xEB, "プ"), (0xEC, "ペ"), (0xED, "ポ")] };
const KANA_ARK: Letters = Letters { runs: &[], odd: &[(0x20, "ア"), (0x21, "イ"), (0x22, "ウ"), (0x23, "エ"), (0x24, "オ"), (0x25, "カ"), (0x26, "キ"), (0x27, "ク"), (0x28, "ケ"), (0x29, "コ"), (0x2A, "サ"), (0x2B, "シ"), (0x2C, "ス"), (0x2D, "セ"), (0x2E, "ソ"), (0x2F, "タ"), (0x30, "チ"), (0x31, "ツ"), (0x32, "テ"), (0x33, "ト"), (0x34, "ナ"), (0x35, "ニ"), (0x36, "ヌ"), (0x37, "ネ"), (0x38, "ノ"), (0x39, "ハ"), (0x3A, "ヒ"), (0x3B, "フ"), (0x3C, "ヘ"), (0x3D, "ホ"), (0x3E, "マ"), (0x3F, "ミ"), (0x40, "ム"), (0x41, "メ"), (0x42, "モ"), (0x43, "ヤ"), (0x44, "ユ"), (0x45, "ヨ"), (0x46, "ラ"), (0x47, "リ"), (0x48, "ル"), (0x49, "レ"), (0x4A, "ロ"), (0x4B, "ワ"), (0x4C, "ン"), (0x57, "あ"), (0x58, "い"), (0x59, "う"), (0x5A, "え"), (0x5B, "お"), (0x5C, "か"), (0x5D, "き"), (0x5E, "く"), (0x5F, "け"), (0x60, "こ"), (0x61, "さ"), (0x62, "し"), (0x63, "す"), (0x64, "せ"), (0x65, "そ"), (0x66, "た"), (0x67, "ち"), (0x68, "つ"), (0x69, "て"), (0x6A, "と"), (0x6B, "な"), (0x6C, "に"), (0x6D, "ぬ"), (0x6E, "ね"), (0x6F, "の"), (0x70, "は"), (0x71, "ひ"), (0x72, "ふ"), (0x73, "へ"), (0x74, "ほ"), (0x75, "ま"), (0x76, "み"), (0x77, "む"), (0x78, "め"), (0x79, "も"), (0x7A, "や"), (0x7B, "ゆ"), (0x7C, "よ"), (0x7D, "ら"), (0x7E, "り"), (0x7F, "る"), (0x80, "れ"), (0x81, "ろ"), (0x82, "わ"), (0x83, "ん")] };
const KANA_1: Letters = Letters { runs: &[], odd: &[(0x42, "ヴ"), (0x48, "が"), (0x49, "ぎ"), (0x4A, "ぐ"), (0x4B, "げ"), (0x4C, "ご"), (0x4D, "ざ"), (0x4E, "じ"), (0x4F, "ず"), (0x50, "ぜ"), (0x51, "ぞ"), (0x52, "だ"), (0x53, "ぢ"), (0x54, "づ"), (0x55, "で"), (0x56, "ど"), (0x57, "ば"), (0x58, "び"), (0x59, "ぶ"), (0x5A, "べ"), (0x5B, "ぼ"), (0x5C, "ガ"), (0x5D, "ギ"), (0x5E, "グ"), (0x5F, "ゲ"), (0x60, "ゴ"), (0x61, "ザ"), (0x62, "ジ"), (0x63, "ズ"), (0x64, "ゼ"), (0x65, "ゾ"), (0x66, "ダ"), (0x67, "ヂ"), (0x68, "ヅ"), (0x69, "デ"), (0x6A, "ド"), (0x6B, "バ"), (0x6C, "ビ"), (0x6D, "ブ"), (0x6E, "ベ"), (0x6F, "ボ"), (0x70, "ぱ"), (0x71, "ぴ"), (0x72, "ぷ"), (0x73, "ぺ"), (0x74, "ぽ"), (0x75, "パ"), (0x76, "ピ"), (0x77, "プ"), (0x78, "ペ"), (0x79, "ポ"), (0x7B, "を"), (0x7C, "っ"), (0x7D, "ゃ"), (0x7E, "ゅ"), (0x7F, "ょ"), (0x80, "0"), (0x81, "1"), (0x82, "2"), (0x83, "3"), (0x84, "4"), (0x85, "5"), (0x86, "6"), (0x87, "7"), (0x88, "8"), (0x89, "9"), (0x8A, "あ"), (0x8B, "い"), (0x8C, "う"), (0x8D, "え"), (0x8E, "お"), (0x8F, "か"), (0x90, "き"), (0x91, "く"), (0x92, "け"), (0x93, "こ"), (0x94, "さ"), (0x95, "し"), (0x96, "す"), (0x97, "せ"), (0x98, "そ"), (0x99, "た"), (0x9A, "ち"), (0x9B, "つ"), (0x9C, "て"), (0x9D, "と"), (0x9E, "な"), (0x9F, "に"), (0xA0, "ぬ"), (0xA1, "ね"), (0xA2, "の"), (0xA3, "は"), (0xA4, "ひ"), (0xA5, "ふ"), (0xA6, "へ"), (0xA7, "ほ"), (0xA8, "ま"), (0xA9, "み"), (0xAA, "む"), (0xAB, "め"), (0xAC, "も"), (0xAD, "や"), (0xAE, "ゆ"), (0xAF, "よ"), (0xB0, "ら"), (0xB1, "り"), (0xB2, "る"), (0xB3, "れ"), (0xB4, "ろ"), (0xB5, "わ"), (0xB6, "ん"), (0xB7, "ァ"), (0xB8, "ィ"), (0xB9, "ゥ"), (0xBA, "ェ"), (0xBB, "ォ"), (0xBC, "ッ"), (0xBD, "ャ"), (0xBE, "ュ"), (0xBF, "ョ"), (0xC0, "、"), (0xC1, "？"), (0xC2, "ー"), (0xC3, "‥"), (0xC4, "！"), (0xCA, "ア"), (0xCB, "イ"), (0xCC, "ウ"), (0xCD, "エ"), (0xCE, "オ"), (0xCF, "カ"), (0xD0, "キ"), (0xD1, "ク"), (0xD2, "ケ"), (0xD3, "コ"), (0xD4, "サ"), (0xD5, "シ"), (0xD6, "ス"), (0xD7, "セ"), (0xD8, "ソ"), (0xD9, "タ"), (0xDA, "チ"), (0xDB, "ツ"), (0xDC, "テ"), (0xDD, "ト"), (0xDE, "ナ"), (0xDF, "ニ"), (0xE0, "ヌ"), (0xE1, "ネ"), (0xE2, "ノ"), (0xE3, "ハ"), (0xE4, "ヒ"), (0xE5, "フ"), (0xE6, "ヘ"), (0xE7, "ホ"), (0xE8, "マ"), (0xE9, "ミ"), (0xEA, "ム"), (0xEB, "メ"), (0xEC, "モ"), (0xED, "ヤ"), (0xEE, "ユ"), (0xEF, "ヨ"), (0xF0, "ラ"), (0xF1, "リ"), (0xF2, "ル"), (0xF3, "レ"), (0xF4, "ロ"), (0xF5, "ワ"), (0xF6, "ン"), (0xFF, " ")] };
const KANA_3: Letters = Letters { runs: &[], odd: &[(0x29, "が"), (0x2A, "ぎ"), (0x2B, "ぐ"), (0x2C, "げ"), (0x2D, "ご"), (0x2E, "ざ"), (0x2F, "じ"), (0x30, "ず"), (0x31, "ぜ"), (0x32, "ぞ"), (0x33, "だ"), (0x34, "ぢ"), (0x35, "づ"), (0x36, "で"), (0x37, "ど"), (0x38, "ば"), (0x39, "び"), (0x3A, "ぶ"), (0x3B, "べ"), (0x3C, "ぼ"), (0x3D, "ぱ"), (0x3E, "ぴ"), (0x3F, "ぷ"), (0x40, "ぺ"), (0x41, "ぽ"), (0x42, "ヴ"), (0x43, "ガ"), (0x44, "ギ"), (0x45, "グ"), (0x46, "ゲ"), (0x47, "ゴ"), (0x48, "ザ"), (0x49, "ジ"), (0x4A, "ズ"), (0x4B, "ゼ"), (0x4C, "ゾ"), (0x4D, "ダ"), (0x4E, "ヂ"), (0x4F, "ヅ"), (0x50, "デ"), (0x51, "ド"), (0x52, "バ"), (0x53, "ビ"), (0x54, "ブ"), (0x55, "ベ"), (0x56, "ボ"), (0x57, "パ"), (0x58, "ピ"), (0x59, "プ"), (0x5A, "ペ"), (0x5B, "ポ"), (0x7B, "を"), (0x7C, "っ"), (0x7D, "ゃ"), (0x7E, "ゅ"), (0x7F, "ょ"), (0x80, "0"), (0x81, "1"), (0x82, "2"), (0x83, "3"), (0x84, "4"), (0x85, "5"), (0x86, "6"), (0x87, "7"), (0x88, "8"), (0x89, "9"), (0x8A, "あ"), (0x8B, "い"), (0x8C, "う"), (0x8D, "え"), (0x8E, "お"), (0x8F, "か"), (0x90, "き"), (0x91, "く"), (0x92, "け"), (0x93, "こ"), (0x94, "さ"), (0x95, "し"), (0x96, "す"), (0x97, "せ"), (0x98, "そ"), (0x99, "た"), (0x9A, "ち"), (0x9B, "つ"), (0x9C, "て"), (0x9D, "と"), (0x9E, "な"), (0x9F, "に"), (0xA0, "ぬ"), (0xA1, "ね"), (0xA2, "の"), (0xA3, "は"), (0xA4, "ひ"), (0xA5, "ふ"), (0xA6, "へ"), (0xA7, "ほ"), (0xA8, "ま"), (0xA9, "み"), (0xAA, "む"), (0xAB, "め"), (0xAC, "も"), (0xAD, "や"), (0xAE, "ゆ"), (0xAF, "よ"), (0xB0, "ら"), (0xB1, "り"), (0xB2, "る"), (0xB3, "れ"), (0xB4, "ろ"), (0xB5, "わ"), (0xB6, "ん"), (0xB7, "ァ"), (0xB8, "ィ"), (0xB9, "ゥ"), (0xBA, "ェ"), (0xBB, "ォ"), (0xBC, "ッ"), (0xBD, "ャ"), (0xBE, "ュ"), (0xBF, "ョ"), (0xC0, "、"), (0xC1, "？"), (0xC2, "ー"), (0xC3, "‥"), (0xC4, "！"), (0xCA, "ア"), (0xCB, "イ"), (0xCC, "ウ"), (0xCD, "エ"), (0xCE, "オ"), (0xCF, "カ"), (0xD0, "キ"), (0xD1, "ク"), (0xD2, "ケ"), (0xD3, "コ"), (0xD4, "サ"), (0xD5, "シ"), (0xD6, "ス"), (0xD7, "セ"), (0xD8, "ソ"), (0xD9, "タ"), (0xDA, "チ"), (0xDB, "ツ"), (0xDC, "テ"), (0xDD, "ト"), (0xDE, "ナ"), (0xDF, "ニ"), (0xE0, "ヌ"), (0xE1, "ネ"), (0xE2, "ノ"), (0xE3, "ハ"), (0xE4, "ヒ"), (0xE5, "フ"), (0xE6, "ヘ"), (0xE7, "ホ"), (0xE8, "マ"), (0xE9, "ミ"), (0xEA, "ム"), (0xEB, "メ"), (0xEC, "モ"), (0xED, "ヤ"), (0xEE, "ユ"), (0xEF, "ヨ"), (0xF0, "ラ"), (0xF1, "リ"), (0xF2, "ル"), (0xF3, "レ"), (0xF4, "ロ"), (0xF5, "ワ"), (0xF6, "ン"), (0xFF, " ")] };
const KANA_2: Letters = Letters { runs: &[], odd: &[(0x3C, "が"), (0x3D, "ぎ"), (0x3E, "ぐ"), (0x3F, "げ"), (0x40, "ご"), (0x41, "ざ"), (0x42, "じ"), (0x43, "ず"), (0x44, "ぜ"), (0x45, "ぞ"), (0x46, "だ"), (0x47, "ぢ"), (0x48, "づ"), (0x49, "で"), (0x4A, "ど"), (0x4B, "ば"), (0x4C, "び"), (0x4D, "ぶ"), (0x4E, "べ"), (0x4F, "ぼ"), (0x50, "ガ"), (0x51, "ギ"), (0x52, "グ"), (0x53, "ゲ"), (0x54, "ゴ"), (0x55, "ザ"), (0x56, "ジ"), (0x57, "ズ"), (0x58, "ゼ"), (0x59, "ゾ"), (0x5A, "ダ"), (0x5B, "ヂ"), (0x5C, "ヅ"), (0x5D, "デ"), (0x5E, "ド"), (0x5F, "バ"), (0x60, "ビ"), (0x61, "ブ"), (0x62, "ベ"), (0x63, "ボ"), (0x64, "ぱ"), (0x65, "ぴ"), (0x66, "ぷ"), (0x67, "ぺ"), (0x68, "ぽ"), (0x69, "パ"), (0x6A, "ピ"), (0x6B, "プ"), (0x6C, "ペ"), (0x6D, "ポ"), (0x7B, "を"), (0x7C, "っ"), (0x7D, "ゃ"), (0x7E, "ゅ"), (0x7F, "ょ"), (0x80, "0"), (0x81, "1"), (0x82, "2"), (0x83, "3"), (0x84, "4"), (0x85, "5"), (0x86, "6"), (0x87, "7"), (0x88, "8"), (0x89, "9"), (0x8A, "あ"), (0x8B, "い"), (0x8C, "う"), (0x8D, "え"), (0x8E, "お"), (0x8F, "か"), (0x90, "き"), (0x91, "く"), (0x92, "け"), (0x93, "こ"), (0x94, "さ"), (0x95, "し"), (0x96, "す"), (0x97, "せ"), (0x98, "そ"), (0x99, "た"), (0x9A, "ち"), (0x9B, "つ"), (0x9C, "て"), (0x9D, "と"), (0x9E, "な"), (0x9F, "に"), (0xA0, "ぬ"), (0xA1, "ね"), (0xA2, "の"), (0xA3, "は"), (0xA4, "ひ"), (0xA5, "ふ"), (0xA6, "へ"), (0xA7, "ほ"), (0xA8, "ま"), (0xA9, "み"), (0xAA, "む"), (0xAB, "め"), (0xAC, "も"), (0xAD, "や"), (0xAE, "ゆ"), (0xAF, "よ"), (0xB0, "ら"), (0xB1, "り"), (0xB2, "る"), (0xB3, "れ"), (0xB4, "ろ"), (0xB5, "わ"), (0xB6, "ん"), (0xB7, "ァ"), (0xB8, "ィ"), (0xB9, "ゥ"), (0xBA, "ェ"), (0xBB, "ォ"), (0xBC, "ッ"), (0xBD, "ャ"), (0xBE, "ュ"), (0xBF, "ョ"), (0xC0, "、"), (0xC1, "？"), (0xC2, "ー"), (0xC3, "‥"), (0xC4, "！"), (0xCA, "ア"), (0xCB, "イ"), (0xCC, "ウ"), (0xCD, "エ"), (0xCE, "オ"), (0xCF, "カ"), (0xD0, "キ"), (0xD1, "ク"), (0xD2, "ケ"), (0xD3, "コ"), (0xD4, "サ"), (0xD5, "シ"), (0xD6, "ス"), (0xD7, "セ"), (0xD8, "ソ"), (0xD9, "タ"), (0xDA, "チ"), (0xDB, "ツ"), (0xDC, "テ"), (0xDD, "ト"), (0xDE, "ナ"), (0xDF, "ニ"), (0xE0, "ヌ"), (0xE1, "ネ"), (0xE2, "ノ"), (0xE3, "ハ"), (0xE4, "ヒ"), (0xE5, "フ"), (0xE6, "ヘ"), (0xE7, "ホ"), (0xE8, "マ"), (0xE9, "ミ"), (0xEA, "ム"), (0xEB, "メ"), (0xEC, "モ"), (0xED, "ヤ"), (0xEE, "ユ"), (0xEF, "ヨ"), (0xF0, "ラ"), (0xF1, "リ"), (0xF2, "ル"), (0xF3, "レ"), (0xF4, "ロ"), (0xF5, "ワ"), (0xF6, "ン"), (0xFF, " ")] };
/// Les deux premiers Fire Emblem écrivent l'accent des lettres japonaises à part, derrière elles.
fn emblem_kana(t: &[u8]) -> String {
    const ROWS: [&str; 2] = ["あいうえおかきくけこさしすせそ゛たちつてとなにぬねのはひふへほ゜", "まみむめもやゆよらりるれろわをん"];
    let kana = |i: usize| if i < 32 { ROWS[0].chars().nth(i) } else { ROWS[1].chars().nth(i - 32) };
    let mut out = String::new();
    for c in t {
        let letter = match c {
            // L'accent change la lettre d'avant : « カ » devient « ガ », « ハ » devient « バ » ou « パ ».
            0x0F | 0x1F => { if let Some(l) = out.pop() { out.extend(char::from_u32(l as u32 + 1 + (*c == 0x1F) as u32)) } continue }
            0x00..=0x2F => kana(*c as usize),
            0x3F => Some('ー'),
            0x30..=0x5F => kana(*c as usize - 0x30).and_then(|k| char::from_u32(k as u32 + 0x60)),
            0x60..=0x69 => Some((b'0' + c - 0x60) as char),
            0x6A..=0x83 => Some((b'A' + c - 0x6A) as char),
            0x84..=0x87 => "っゃゅょ".chars().nth(*c as usize - 0x84),
            0x88..=0x8B => "ャッュョ".chars().nth(*c as usize - 0x88),
            0xA6..=0xAA => "ァィゥェォ".chars().nth(*c as usize - 0xA6),
            _ => Some(' '),
        };
        out.extend(letter);
    }
    out
}
/// Objets, personnages, puis classes : trois tables d'adresses.
fn emblem_names(rom: &[u8], tables: [(usize, usize); 3]) -> Vec<String> {
    tables.into_iter().flat_map(|(table, n)| (0..n).map(move |i| {
        let at = 0x30000 + rom.get(table + 2 * i..table + 2 * i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        emblem_kana(rom.get(at..).and_then(|t| t.split(|b| *b == 0xEF).next()).filter(|t| t.len() < 24).unwrap_or(&[]))
    })).collect()
}
/// Fire Emblem : quatre-vingt-douze objets, cinquante-trois personnages et vingt-deux classes.
fn marth(rom: &[u8], _: usize) -> Vec<String> { std::iter::once(String::new()).chain(emblem_names(rom, [(0x3DAD5, 92), (0x3DE2B, 53), (0x3DA1F, 22)])).collect() }
/// Fire Emblem Gaiden : cinquante-neuf objets, trente-quatre personnages et vingt-quatre classes.
fn alm(rom: &[u8], _: usize) -> Vec<String> { emblem_names(rom, [(0x3DCAD, 59), (0x3DEA9, 34), (0x3DB73, 24)]) }
/// Ys : chaque objet a sa case, à un s'il est là ; la cartouche comprime leurs noms.
const YS: [&str; 26] = [
    "Short Sword", "Long Sword", "Talwarl", "Silver Sword", "Flame Sword", "Small Shield", "Middle Shield", "Large Shield", "Silver Shield", "Battle Shield",
    "Chain Mail", "Plate Mail", "Reflex", "Silver Armor", "Battle Armor", "Potion", "Wing", "Mirror", "Mask", "Blue Necklace", "Hammer",
    "Power Ring", "Ring Mail", "Timer Ring", "Heal Ring", "Evil Ring",
];
/// Might and Magic II : six objets portés, six dans le sac ; III : dix-huit à la suite.
const CRON: &[(usize, &str)] = &[(1, "Arme"), (115, "Bouclier"), (126, "Armure"), (154, "Casque"), (159, "Objet")];
const ISLES: &[(usize, &str)] = &[(1, "Arme"), (34, "Armure"), (42, "Bouclier"), (43, "Casque"), (46, "Gants"), (47, "Accessoire"), (48, "Bottes"), (49, "Accessoire"), (61, "Objet")];
fn cron(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let gold = [0, 1, 2].iter().map(|k| (read(at + 0x6A + k) as u32) << (k * 8)).sum::<u32>();
    (0..6).map(|k| read(at + 0x2D + k) as usize).filter(|v| *v != 0).map(|v| (sorted(v, CRON), v, String::new()))
        .chain((0..6).map(|k| read(at + 0x3F + k) as usize).filter(|v| *v != 0).map(|v| ("Dans le sac", v, String::new()))).chain((gold > 0).then(|| ("Or", 0, gold.to_string()))).collect()
}
fn isles(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..18).map(|k| read(at + 0xE9 + k) as usize).filter(|v| *v != 0).map(|v| (sorted(v, ISLES), v, String::new())).collect()
}
/// Ogre Battle : chaque mesure a son tableau, une case par soldat. Ses noms sont en capitales, et un dessin remplace parfois un mot.
fn zeteginea(t: &[u8]) -> String {
    let (mut word, mut what) = (String::new(), "");
    for c in t {
        match *c {
            0x8F if word.is_empty() => word += "DRAGON ",
            0x8F => what = " DRAGON", 0x91 => what = " HELM", 0x92 => what = " ARMOR", 0x93 => what = " SHIELD", 0x94 => what = " CLAW", 0x95 => what = " SWORD", 0x96 => what = " SPEAR", 0x97 => what = " AXE", 0x99 => what = " MACE",
            c if c < 0x80 => word.push(c as char),
            _ => {}
        }
    }
    (word + what).split(' ').map(|w| w.char_indices().map(|(k, c)| if k == 0 { c } else { c.to_ascii_lowercase() }).collect::<String>()).collect::<Vec<_>>().join(" ")
}
/// Monster Rancher : les notes du monstre, dans l'ordre du jeu ; la vie est dite à part.
fn rancher(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Puissance", "Intelligence", "Précision", "Vitesse", "Défense"].into_iter().zip(0..).map(|(w, k)| (w, 0, word(read, at + k * 2).to_string())).collect()
}
const fn ranch(mark: &'static [(usize, &'static [u8])], at: u32, notes: u32, kit: fn(Read, u32) -> Vec<(&'static str, usize, String)>, money: Option<(u32, u8)>) -> Sheet {
    Sheet {
        system: "gba", mark, letters: Letters { runs: &[(1, 'A', 26), (0x1B, 'a', 26)], odd: &[(0, "")] }, names: Names::Told(|_, _| Vec::new(), 0, &[0]), tales: None, own: &[], money,
        team: Some(Team { at, called: Called::Until(0, 24, 0xFD), level: NO_LEVEL, hp: (notes + 10, notes + 10), kit: Some(kit), ..TEAM }),
        bags: &[], shelves: &[],
    }
}
/// Robopon 2 : objets, pièces et logiciels se suivent, séparés par des 1 ; « SolarSys » est le dixième.
fn robopon_names(rom: &[u8], _: usize) -> Vec<String> {
    let Some(at) = rom.windows(9).skip(0x4A000).take(0x2000).position(|w| w == b"SolarSys\x01") else { return vec![] };
    let mut all: Vec<String> = (0..10).map(|_| String::new()).collect();
    all.extend(rom[0x4A000 + at..].split(|b| *b == 1).take(430).map(|t| t.iter().take(12).filter(|c| c.is_ascii_graphic() || **c == b' ').map(|c| *c as char).collect()));
    // Les batteries sont numérotées dans un autre ordre que leurs noms.
    if all.len() > 148 { let cells: Vec<String> = all[131..149].to_vec(); for (i, k) in [1, 2, 4, 6, 8, 9, 11, 12, 13, 14, 15, 16, 0, 3, 5, 7, 10, 17].into_iter().enumerate() { all[131 + i] = cells[k].clone(); } }
    all
}
fn robopon(r: Read, at: u32) -> Vec<(usize, u32)> { (0..20).map(|i| word(r, at + i * 2)).take_while(|v| *v != 0).map(|v| (v, 1)).collect() }
const ROBOPON: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"ROBOPON2CROSACVE")], letters: ASCII, names: Names::Told(robopon_names, 0, &[0]), tales: None, own: &[], money: None,
    team: Some(Team { at: 0x20106A0, step: 0x40, seats: 8, called: Called::Until(1, 9, 1), level: 0x10, hp: (0x14, 0x16), mp: Some((0x18, 0x1A)), ..TEAM }),
    bags: &[Bag::Found(|r| [0x201009A, 0x20100EA, 0x2010112].into_iter().flat_map(|a| robopon(r, a)).fold(vec![], |mut all: Vec<(usize, u32)>, v| { match all.iter_mut().find(|h| h.0 == v.0) { Some(h) => h.1 += 1, None => all.push(v) } all }))],
    shelves: &[(1, "Objets", Flask), (128, "Logiciels", Star), (256, "Pièces", Ammo)],
};
/// Lufia, The Ruins of Lore : un objet porté est rangé en double de son numéro.
fn lore_kit(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Arme", "Armure", "Bouclier", "Casque", "Accessoire"].into_iter().zip(0..).map(|(w, k)| (w, word(read, at + 0x38 + k * 2) / 2)).filter(|v| v.1 != 0).map(|(w, v)| (w, v, String::new())).collect()
}
/// Tactics Ogre : les noms trop longs pour une ligne sont des dessins, lus à l'écran.
const LODIS: &[(usize, &str)] = &[
    (5, "Firedrake Sword"), (8, "Sword of Tiamat"), (29, "Dragon Gem Sword"), (31, "Peridot Sword"), (32, "Needle of Light"), (36, "Earth Dragon Axe"),
    (38, "Bloody Cleaver"), (44, "Hammer of Tears"), (45, "Mystic Hammer"), (48, "Hyacinth Fan"), (49, "Gypsy Queen"), (50, "Scipplay's Staff"),
    (55, "Ripple's Staff"), (63, "Earth Javelin"), (64, "Osric's Spear"), (67, "Leather Whip"), (70, "Rapture Rose"), (73, "Thunder Bow"),
    (75, "Sandstorm Bow"), (78, "Sherwood Bow"), (80, "Composite Bow"), (82, "Tower Shield"), (83, "Dragon Shield"), (84, "Thunder Shield"),
    (85, "Flame Shield"), (86, "Earth Shield"), (88, "Saint's Shield"), (90, "Chocolate Shield"), (91, "Hard Leather"), (93, "Thunder Chain"),
    (94, "Flame Leather"), (95, "Earth Leather"), (97, "Saint's Garb"), (98, "Cursed Garment"), (100, "Heavy Armor"), (101, "Peregrine Mail"),
    (102, "Phoenix Mail"), (103, "Nathalork Mail"), (104, "Leviathan Mail"), (107, "Southern Cross"), (108, "Dragon Armor"), (109, "Grincer Coat"),
    (110, "Candy Armor"), (114, "Robe of the Wise"), (119, "Cloak of Oath"), (120, "Robe of Abyss"), (122, "Pure-White Dress"), (123, "Cloak of Authority"),
    (124, "Leather Hat"), (126, "Plumed Headband"), (132, "Sherwood Hat"), (135, "Circlet of Wisdom"), (136, "Winged Shoes"), (138, "Greasy Boots"),
    (140, "Forest Boots"), (141, "Ring of Flight"), (143, "Ring of Flotation"), (144, "Armlet of Wisdom"), (145, "Armlet of Agility"), (147, "Firedrake Ring"),
    (152, "Dragon Eyes"), (153, "Ring of the Dead"), (154, "Necklace of Resist"), (155, "Pearl Necklace"), (158, "Cassowary Feather"), (159, "Glass Pumpkin"),
    (161, "Sacrificial Doll"), (162, "Sacred Stone of Bliss"), (163, "Transferring Stone"), (164, "Seraph's Plume"), (165, "Healing Leaf"), (166, "Healing Seed"),
    (167, "Healing Salve"), (168, "Healing Essence"), (169, "Magic Leaf"), (170, "Magic Seed"), (171, "Magic Salve"), (172, "Magic Essence"),
    (175, "Revive Stone"), (179, "Savage Bugle"), (182, "Reincarnation"), (183, "Sword Emblem"), (184, "Crown of Intellect"), (185, "Stone of Swiftness"),
    (186, "Tome of Discipline"), (187, "Urn of Chaos"), (188, "Mirror of the Gods"), (190, "Sorcerer's Cup"), (191, "Altar of Resurrection"), (192, "Mark of the Elite"),
];
fn lodis_names(rom: &[u8], _: usize) -> Vec<String> {
    (0..193).map(|i| LODIS.iter().find(|l| l.0 == i).map(|l| l.1.to_string()).unwrap_or_else(|| {
        let Some(at) = i.checked_sub(1).map(|i| 0x616F84 + i * 36) else { return String::new() };
        let Some(text) = rom.get(at..at + 2).and_then(|b| far(rom, 0x623678 + u16::from_le_bytes([b[0], b[1]]) as usize * 4)).and_then(|a| rom.get(a..a + 24)) else { return String::new() };
        text.iter().take_while(|c| **c != 0xFF).filter_map(|c| match *c { c @ 0..=25 => Some((b'A' + c) as char), c @ 26..=51 => Some((b'a' + c - 26) as char), 0x4C => Some('-'), 0x46 => Some('\''), 0x89 => Some(' '), _ => None }).collect()
    })).collect()
}
/// Onimusha Tactics : deux octets par lettre ; un nom tient sur deux lignes, calées par des espaces.
fn oni_names(rom: &[u8], _: usize) -> Vec<String> {
    let name = |at: usize| rom.get(at..at + 40).map_or(String::new(), |b| b.chunks(2).take_while(|c| c[0] != 0).map(|c| match u16::from_be_bytes([c[0], c[1]]) {
        c @ 0x8260..=0x8279 => (b'A' + (c - 0x8260) as u8) as char, c @ 0x8281..=0x829A => (b'a' + (c - 0x8281) as u8) as char, c @ 0x824F..=0x8258 => (b'0' + (c - 0x824F) as u8) as char,
        0x8166 => '\'', 0x817B => '+', 0x817C | 0x815D => '-', _ => ' ',
    }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "));
    std::iter::once(String::new()).chain((0..252).map(|i| name(0x71E8AA + i * 156)).map(|n| if n == "NULL" { String::new() } else { n })).collect()
}
/// Mega Man Battle Network : les noms des puces suivent une table d'écarts ; une seconde liste, juste après, a les 256 suivantes.
/// La place change d'une édition à l'autre : « Cannon » puis « HiCannon » la trouvent.
fn chips(rom: &[u8], capital: u8, small: u8, end: u8, signs: &[(u8, &str)], more: usize) -> Vec<String> {
    let code = |word: &str| word.bytes().map(|c| if c.is_ascii_uppercase() { c - b'A' + capital } else { c - b'a' + small }).collect::<Vec<u8>>();
    let half = |at: usize| rom.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let spell = |at: usize| {
        let mut name = String::new();
        for c in rom.get(at..).unwrap_or(&[]).iter().take(24).take_while(|c| **c != end) {
            match *c {
                0 => name.push(' '), c if (capital..capital + 26).contains(&c) => name.push((b'A' + c - capital) as char), c if (small..small + 26).contains(&c) => name.push((b'a' + c - small) as char),
                c @ 1..=10 => name.push((b'0' + c - 1) as char), c => if let Some(s) = signs.iter().find(|s| s.0 == c) { name.push_str(s.1) },
            }
        }
        name.trim().to_string()
    };
    let (cannon, next) = (code("Cannon"), code("HiCannon"));
    let base = (0..rom.len().saturating_sub(40)).filter(|a| rom[*a..].starts_with(&cannon) && rom[*a + 6] == end && (rom[*a + 7..].starts_with(&next) || rom[*a + 11..].starts_with(&next)))
        .find_map(|a| (a.saturating_sub(0x420)..a).find(|b| half(*b) == 512 && b + half(b + 2) == a));
    let Some(base) = base else { return Vec::new() };
    let mut names: Vec<String> = (0..256).map(|i| spell(base + half(base + i * 2))).collect();
    let last = (0..256).map(|i| base + half(base + i * 2)).max().unwrap_or(base);
    let after = last + rom[last..].iter().position(|c| *c == end).unwrap_or(0) + 1;
    names.extend((0..more).map(|i| spell(after + half(after + i * 2))));
    names
}
/// Les trente puces du dossier, une tous les tant d'octets ; la lettre de la puce est dans les bits du haut.
fn folder(read: Read, at: u32, step: u32, mask: usize) -> Vec<(usize, u32)> {
    tally((0..30).map(|i| ("", word(read, at + i * step) & mask)).filter(|c| c.1 > 0 && c.1 != mask))
}
/// Un Mega Man Battle Network : son code, sa vie, ses noms, son dossier.
const fn battle(mark: &'static [(usize, &'static [u8])], hp: u32, names: fn(&[u8], usize) -> Vec<String>, bags: &'static [Bag], money: Option<(u32, u8)>) -> Sheet {
    Sheet {
        system: "gba", mark, letters: Letters { runs: &[], odd: &[] }, names: Names::Told(names, 0, &[0]), tales: None, own: &[], money,
        team: Some(Team { at: hp, called: Called::Fixed(None, &["MegaMan"]), level: NO_LEVEL, hp: (0, 2), ..TEAM }), bags, shelves: &[(0, "Puces du dossier", Ammo)],
    }
}
/// Castlevania, Aria of Sorrow : deux octets, le nom, puis 6. Chaque langue a 964 phrases.
fn sorrow(rom: &[u8], at: usize) -> Vec<String> {
    (0..257).map(|i| far(rom, at + i * 4).and_then(|to| rom.get(to + 2..to + 40)).map_or(String::new(), |b| b.iter().take_while(|c| **c >= 32).map(|c| *c as char).collect())).collect()
}
/// Castlevania, Harmony of Dissonance : deux octets par lettre, et 0xF006 finit le nom.
fn dissonance(rom: &[u8], _: usize) -> Vec<String> {
    let name = |to: usize| rom.get(to..to + 64).map_or(String::new(), |b| b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0xF006).filter_map(|c| match c {
        0x8260..=0x8279 => Some((b'A' + (c - 0x8260) as u8) as char), 0x8548..=0x8561 => Some((b'a' + (c - 0x8548) as u8) as char), 0x824F..=0x8258 => Some((b'0' + (c - 0x824F) as u8) as char),
        0x8540 => Some(' '), 0x8547 => Some('I'), 0x8562 => Some('\''), 0x817C => Some('-'), _ => None,
    }).collect());
    (0..213).map(|i| far(rom, 0x495588 + i * 4).map_or(String::new(), name)).collect()
}
const SOMA: Team = Team {
    at: 0x2013268, called: Called::Fixed(None, &["Soma"]), level: 0x11, hp: (0x12, 0x16), mp: Some((0x14, 0x18)),
    worn: &[("Arme", 0), ("Corps", 4), ("Accessoire", 5)], from: &[32, 91, 91], bare: 0xFF, ..TEAM
};
/// Mario & Luigi : chaque nom est suivi de son explication ; objets, badges, pantalons puis accessoires, une langue après l'autre.
fn bros(rom: &[u8], speech: usize, lists: [usize; 4]) -> Vec<String> {
    lists.iter().zip([25, 44, 46, 7]).flat_map(|(at, n)| (0..n).map(move |i| at + (speech * n + i) * 8))
        .map(|a| far(rom, a).and_then(|to| rom.get(to..to + 32)).map_or(String::new(), |b| b.iter().take_while(|c| **c != 0).map(|c| *c as char).collect())).collect()
}
const BROS: Team = Team {
    at: 0x2004866, step: 0x3C, seats: 2, called: Called::Fixed(None, &["Mario", "Luigi"]), level: 0x22, hp: (0, 2), mp: Some((6, 8)),
    worn: &[("Badge", 0x23), ("Pantalon", 0x24), ("Accessoire", 0x25)], from: &[25, 69, 115], bare: 0xFF, ..TEAM
};
/// Final Fantasy Tactics Advance : un octet par lettre après un 1, sinon deux ; 0x40 règle les espaces.
fn ivalice(text: impl Fn(usize) -> u8) -> String {
    const SIGNS: &str = "\u{0}ÀÂÁ\u{0}ÄÈÉÊËÍÎÏÑÓÔÖÙÛÚ\u{0}\u{0}Üßàáâäèéêëìíîïñòóôöùúû\u{0}ü\u{0}\u{0}ç";
    let (single, mut i, mut name) = (text(0) == 1, usize::from(text(0) == 1), String::new());
    while i < 64 && text(i) != 0 {
        let c = if single { i += 1; text(i - 1) - 1 } else {
            i += 2;
            match text(i - 2) {
                0x80 => text(i - 1),
                _ => {
                    if text(i - 1) != 0x3C { name.push(' ') }
                    if text(i - 1) != 0x73 { i += 1 }
                    continue;
                }
            }
        };
        name.extend(match c {
            0xB0..=0xC9 => Some((c - 0xB0 + b'A') as char), 0xCA..=0xE3 => Some((c - 0xCA + b'a') as char), 0xA6..=0xAF => Some((c - 0xA6 + b'0') as char),
            0xE4 => Some('.'), 0xF4 => Some('\''), 0xFD => Some('+'), 0xFE => Some('-'), 0x14 => Some('Ú'), c => SIGNS.chars().nth(c as usize).filter(|c| *c != '\0'),
        });
    }
    name
}
fn ivalice_names(rom: &[u8], speech: usize) -> Vec<String> {
    let at = [0x724E20, 0x73375C, 0x740DD0, 0x74F414, 0x75E4BC][speech];
    (0..440).map(|i| {
        far(rom, at + i * 4).filter(|to| i > 0 && *to < rom.len()).map_or(String::new(), |to| ivalice(|k| rom.get(to + k).copied().unwrap_or(0)))
    }).collect()
}
/// Le même objet plusieurs fois dans le sac se compte.
fn tally(have: impl Iterator<Item = (&'static str, usize)>) -> Vec<(usize, u32)> {
    let mut all: Vec<(usize, u32)> = Vec::new();
    for (_, v) in have {
        match all.iter_mut().find(|a| a.0 == v) { Some(a) => a.1 += 1, None => all.push((v, 1)) }
    }
    all
}
/// Brain Lord : un numéro et sa sorte, le bit fort dit « porté » ; premier nom de chaque sorte.
fn remeer(read: Read) -> impl Iterator<Item = (bool, usize, usize)> {
    const FIRST: [usize; 8] = [0, 0x62, 0x7A, 0x73, 0x80, 0x87, 0x54, 0x21];
    (0..40).filter_map(move |k| {
        let (v, sort) = (read(0x7E0920 + k * 2), read(0x7E0921 + k * 2) as usize);
        (v & 0x7F != 0 && sort < 8).then(|| (v & 0x80 != 0, sort, FIRST[sort] + (v & 0x7F) as usize - 1))
    })
}
/// Terranigma : le coffret range tout à la suite, objets, armes, habits, bagues et médailles.
const TERRA: Sheet = Sheet {
    system: "snes", mark: &[(0xFFC0, b"TERRANIGMA F")],
    letters: Letters {
        runs: &[(0x21, 'A', 26), (0x41, 'a', 26), (0x63, '0', 10)],
        odd: &[(0x20, " "), (0x3C, "à"), (0x3D, "â"), (0x3E, "ç"), (0x3F, "é"), (0x5B, "è"), (0x5C, "ê"), (0x5D, "î"), (0x5F, "ô"), (0x77, "û"), (0x76, "'"), (0x7C, "-"), (0x7F, "…")],
    },
    names: Names::Coded(0x128192, 0x120000, 0xD4, &[(0xE5, 0x12C68D), (0xE6, 0x12D015)], 0xC9), tales: None, own: &[], money: None,
    team: Some(Team { at: 0x7E0656, called: Called::Fixed(None, &["Ark"]), level: 0, hp: (1, 7), ..TEAM }),
    bags: &[Bag::Pairs(0x7F8000, 80)],
    shelves: &[(1, "Bagues", Ring), (0xB, "Médailles", Star), (0x10, "Objets", Flask), (0x30, "Objets clés", Key), (0x80, "Armes", Sword), (0xA0, "Tenues", Shield), (0xC0, "Objets", Flask)],
};
const MAX: Team = Team {
        at: 0x2000238, step: 0x148, seats: 1, called: Called::Until(0x150, 13, 0), level: 0x80, hp: (0x88, 0x8C), mp: Some((0x90, 0x94)), kit: Some(|r, at| resurrection(r, at, 0x081E_173C)), ..TEAM
    };
const RESURRECTION: Sheet = Sheet {
    system: "gba", mark: &[(0xA0, b"SHININGFORCEAF5E")],
    letters: FORCE, names: Names::Row(0x1DD941, 0), tales: None, own: &[], money: None,
    // Les vingt-neuf autres ont leur fiche dès le début : on ne sait pas encore qui a rejoint l'armée.
    team: Some(MAX),
    bags: &[], shelves: &[],
};
const FF5S: Letters = Letters { runs: &[(0x53, '0', 10), (0x60, 'A', 26), (0x7A, 'a', 26)], odd: &[(0x96, " "), (0xFF, " "), (0xC5, "-")] };
const LOTO3: &[(usize, &str, Icon)] = &[(1, "Armes", Sword), (61, "Tenues", Shield), (101, "Boucliers", Shield), (114, "Coiffes", Shield), (132, "Accessoires", Ring), (162, "Objets", Flask)];
const LOTO: &[(usize, &str, Icon)] = &[(1, "Armes", Sword), (8, "Équipements", Shield), (18, "Objets", Flask), (35, "Armes", Sword), (52, "Équipements", Shield), (71, "Objets", Flask)];
fn worn_loto(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let sort = |i: usize| match i { 1..=7 | 35..=51 => "Arme", 8..=14 | 52..=62 => "Corps", 15..=17 | 63..=67 => "Bouclier", 68..=70 => "Tête", _ => "Autre" };
    (0..10).map(|k| read(at + k)).filter(|v| v & 0x80 != 0).map(|v| (v & 0x7F) as usize).map(|i| (sort(i), i, String::new())).collect()
}
fn kept_loto(read: Read, at: u32) -> Vec<(usize, u32)> { (0..10).map(|k| read(at + k)).filter(|v| (1..0x80).contains(v)).map(|v| (v as usize, 1)).collect() }
fn loto(read: Read, at: u32) -> Vec<(&'static str, usize, String)> { worn_loto(read, at + 0x15) }
fn loto_bag(read: Read) -> Vec<(usize, u32)> { (0..3).map(|i| 0xC9E0 + i * 0x2A).filter(|at| read(at + 0xD) != 0).flat_map(|at| kept_loto(read, at + 0x15)).collect() }
fn roto(read: Read, at: u32) -> Vec<(&'static str, usize, String)> { worn_loto(read, 0x7E0CBE + (at - 0x7E0C01) * 10) }
fn roto_bag(read: Read) -> Vec<(usize, u32)> { (0..3).filter(|i| read(0x7E0C2D + i) != 0).flat_map(|i| kept_loto(read, 0x7E0CBE + i * 10)).collect() }
/// Les trois premiers Dragon Warrior : huit places chacun, et un bit dit ce qui est porté.
const ERDRICK: Letters = Letters { runs: &[(0, '0', 10), (0x0A, 'a', 26), (0x24, 'A', 26)], odd: &[(0x5F, " "), (0x40, "'"), (0x67, "'")] };
const ERDRICK3: Letters = Letters { runs: &[(1, '0', 10), (0x0B, 'a', 26), (0x25, 'A', 26)], odd: &[(0, " "), (0x50, " "), (0x68, "'"), (0x6B, "-")] };
fn carried(read: Read, from: u32, on: u8, sort: fn(usize) -> &'static str) -> Vec<(&'static str, usize, String)> {
    (0..8).map(|k| read(from + k)).filter(|v| v & on != 0 && *v != 0xFF).map(|v| (v & !on) as usize).map(|i| (sort(i), i, String::new())).collect()
}
/// Ce que chacun a sans le porter, tout le monde ensemble.
fn loose(read: Read, packs: impl Iterator<Item = u32>, on: u8, none: u8) -> Vec<(usize, u32)> {
    let mut all: Vec<(usize, u32)> = vec![];
    for v in packs.flat_map(|p| (0..8).map(move |k| p + k)).map(|a| read(a)).filter(|v| v & on == 0 && *v != none) {
        match all.iter_mut().find(|t| t.0 == v as usize) { Some(t) => t.1 += 1, None => all.push((v as usize, 1)) }
    }
    all
}
fn pair(read: Read, list: u32, at: u32) -> u16 { let a = list + (at - 0x700) * 2; u16::from_le_bytes([read(a), read(a + 1)]) }
/// Le premier : arme, armure et bouclier dans un octet, et deux objets par octet.
fn erdrick(read: Read, _: u32) -> Vec<(&'static str, usize, String)> {
    let g = read(0xBE) as usize;
    [("Arme", g >> 5, 0), ("Corps", g >> 2 & 7, 7), ("Bouclier", g & 3, 14)].into_iter().filter(|v| v.1 != 0).map(|(w, n, first)| (w, first + n - 1, String::new())).collect()
}
fn erdrick_bag(read: Read) -> Vec<(usize, u32)> {
    const NTH: [usize; 15] = [0, 18, 22, 20, 19, 25, 33, 34, 29, 31, 26, 32, 28, 27, 30];
    let mut all = vec![(17, read(0xC0) as u32), (21, read(0xBF) as u32)];
    for i in (0xC1..0xC5).flat_map(|a| [read(a) & 15, read(a) >> 4]).filter(|i| (1..15).contains(i)).map(|i| NTH[i as usize]) {
        match all.iter_mut().find(|t| t.0 == i) { Some(t) => t.1 += 1, None => all.push((i, 1)) }
    }
    all.retain(|t| t.1 != 0);
    all
}

/// Les objets de Dragon Warrior IV, dans l'ordre de leurs numéros ; la cartouche les garde comprimés.
/// Final Fantasy Legend II : les pierres MAGI, dans l'ordre du jeu.
const MAGI: &[&str] = &["MAGI Power", "MAGI Speed", "MAGI Mana", "MAGI Defense", "MAGI Fire", "MAGI Ice", "MAGI Thunder", "MAGI Poison", "MAGI Masmune", "MAGI Aegis", "MAGI TrueEye", "MAGI Heart", "MAGI Pegasus", "MAGI Prism"];
const ZENITHIA: &str = "Cypress Stick|Club|Copper Sword|Iron Claw|Chain Sickle|Iron Spear|Broad Sword|Battle Axe|Silver Tarot Cards|Thorn Whip|Morning Star|Boomerang|Abacus of Virtue|Iron Fan|Metal Babble Sword|Poison Needle|Staff of Force|Staff of Thunder|Demon Hammer|Multi-edge Sword|Zenithian Sword|Dragon Killer|Stiletto Earrings|Staff of Punishment|Sword of Lethargy|Venomous Dagger|Fire Claw|Ice Blade|Sword of Miracles|Staff of Antimagic|Magma Staff|Sword of Decimation|Staff of Healing|Zenithian Sword|Staff of Jubilation|Sword of Malice|Basic Clothes|Wayfarer's Clothes|Leather Armor|Chain Mail|Half Plate Armor|Iron Apron|Full Plate Armor|Silk Robe|Dancer's Costume|Bronze Armor|Metal Babble Armor|Fur Coat|Leather Dress|Pink Leotard|Dragon Mail|Cloak of Evasion|Sacred Robe|Water Flying Clothes|Mysterious Bolero|Zenithian Armor|Swordedge Armor|Robe of Serenity|Zombie Mail|Dress of Radiance|Demon Armor|Leather Shield|Scale Shield|Iron Shield|Shield of Strength|Mirror Shield|Aeolus' Shield|Dragon Shield|Zenithian Shield|Metal Babble Shield|Leather Hat|Wooden Hat|Iron Helm|Iron Mask|Feather Hat|Zenithian Helm|Mask of Corruption|Golden Barrette|Hat of Happiness|Metal Babble Helm|Meteorite Armband||Baron's Horn|Medical Herb|Antidote Herb|Fairy Water|Wing of Wyvern|Leaf of World Tree|Full Moon Herb|Wizard's Ring|Magic Potion|Dew of World Tree|Flute of Uncovering|Sphere of Silence|Scent Pouch|Sandglass of Regression|Sage's Stone|Strength Seed|Agility Seed|Luck Seed|Lifeforce Nuts|Mystic Acorns|Mirror of Ra|Lamp of Darkness|Staff of Transform|Small Medal|Stone of Drought|Iron Safe|Flying Shoes|Silver Statuette|Treasure Map|Symbol of Faith|Gunpowder Jar|Thief's Key|Magic Key|Final Key|Lunch|Birdsong Nectar|Golden Bracelet|Prince's Letter|Royal Scroll|Gum Pod|Boarding Pass|Padequia Root|Fire of Serenity|Gas Canister|Padequia Seed";

/// Dragon Quest III : douze cases chacun, sans dire ici ce qui est porté.
fn ortega(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..12).map(|k| read(at + 0x30 + k) as usize).filter(|i| *i != 0)
        .map(|i| (match i { ..61 => "Arme", ..101 => "Corps", ..114 => "Bouclier", ..132 => "Tête", ..162 => "Accessoire", _ => "Autre" }, i, String::new())).collect()
}
/// Dragon Quest V : douze cases, et un bit par case pour dire « porté ».
fn tenkuu_all(read: Read) -> Vec<(usize, bool)> {
    let on = read(0x7E2054) as u16 | (read(0x7E2055) as u16) << 8;
    (0..12).map(|k| (read(0x7E2056 + k) as usize, on >> k & 1 != 0)).filter(|(i, _)| *i != 0xFF).collect()
}
fn tenkuu(read: Read, _: u32) -> Vec<(&'static str, usize, String)> {
    tenkuu_all(read).into_iter().filter(|v| v.1).map(|(i, _)| (match i { 0x3E | 0x9A.. => "Accessoire", ..0x41 => "Arme", ..0x74 => "Corps", ..0x85 => "Bouclier", _ => "Tête" }, i, String::new())).collect()
}
fn tenkuu_bag(read: Read) -> Vec<(usize, u32)> { tenkuu_all(read).into_iter().filter(|v| !v.1).map(|(i, _)| (i, 1)).collect() }
/// Shining Force sur Game Gear : la vie et son maximum tiennent ensemble dans trois octets.
fn hajya(read: Read, at: u32) -> (u8, u16, u16) {
    let [a, b, c] = [0xC, 0xD, 0xE].map(|o| read(at + o) as u16);
    (read(at + 0xB), (b & 0xF) << 8 | c, a << 4 | b >> 4)
}
fn hajya_kit(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..4).map(|k| read(at + 0x1C + k)).filter(|v| v & 0x3F != 0x3F).map(|v| (if v & 0x80 != 0 { "Porté" } else { "Autre" }, (v & 0x3F) as usize, String::new())).collect()
}
/// Ce que porte un combattant de Shining Force II : quatre cases, le bit fort dit « porté ».
/// Shining Force sur Game Boy Advance : adresses des fiches des quatre objets portés, puis des quatre autres.
fn resurrection(read: Read, at: u32, none: u32) -> Vec<(&'static str, usize, String)> {
    let slot = |a: u32| (u32::from_le_bytes([0, 1, 2, 3].map(|k| read(a + k))).wrapping_sub(none) / 28) as usize;
    (0..8).map(|k| (if k < 4 { "Porté" } else { "Autre" }, slot(at + if k < 4 { 0xE4 } else { 0xA4 } + k * 8))).filter(|(_, i)| (1..120).contains(i)).map(|(w, i)| (w, i, String::new())).collect()
}
/// Breath of Fire : un numéro, puis sa sorte (1 arme, 2 protection, 0 objet) et combien.
fn drogen_one(read: Read, at: u32) -> Option<(usize, u32)> {
    let (i, kind) = (read(at) as usize, read(at + 1));
    match kind >> 4 { 1 => Some((i, 1)), 2 => Some((0x60 + i, 1)), _ if kind & 0xF != 0 && i >= 8 => Some((0xF0 + i - 8, (kind & 0xF) as u32)), _ => None }
}
fn drogen(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    ["Arme", "Bouclier", "Corps", "Tête", "Accessoire", "Accessoire"].into_iter().zip(0..).filter_map(|(w, k)| Some((w, drogen_one(read, at + k * 2)?.0, String::new()))).collect()
}
fn drogen_bag(read: Read, at: u32) -> Vec<(usize, u32)> { (0..64).filter_map(|k| drogen_one(read, at + k * 2)).collect() }
/// Arcana : chaque valeur est rangée par place, et l'équipement dit aussi qui le porte.
fn arcana(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let i = at - 0x7E12F3;
    [("Arme", 0x7E1283), ("Corps", 0x7E129B), ("Bouclier", 0x7E12B3), ("Accessoire", 0x7E12CB)].into_iter().map(|(w, a)| (w, read(a + i) as usize, String::new())).filter(|v| v.1 != 0).collect()
}
fn arcana_bag(read: Read) -> Vec<(usize, u32)> {
    let mut worn: Vec<usize> = (0..4).flat_map(|i| arcana(read, 0x7E12F3 + i * 2)).map(|w| w.1).collect();
    let cards = (0..8).map(|k| (read(0x7E13A9 + k * 2) as usize, read(0x7E13AA + k * 2) as u32)).filter(|(i, n)| (1..8).contains(i) && *n != 0).map(|(i, n)| (0x80 + i, n));
    let items = (0..48).map(|k| read(0x7E13B9 + k * 2) as usize).filter(|i| (1..19).contains(i)).map(|i| (0x90 + i, 1));
    let gear = (0..32).map(|k| read(0x7E1419 + k * 2) as usize).filter(|i| (1..121).contains(i)).filter(|i| match worn.iter().position(|w| w == i) { Some(k) => { worn.swap_remove(k); false } None => true }).map(|i| (i, 1)).collect::<Vec<_>>();
    cards.chain(items).chain(gear).collect()
}
/// Lufia : les quatre places se partagent des tableaux, un par valeur.
fn lufia(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let i = (at - 0x7E157F) / 2;
    ["Arme", "Corps", "Bouclier", "Tête", "Pieds", "Accessoire"].into_iter().zip(0..).map(|(w, k)| (w, read(0x7E16C0 + k * 4 + i) as usize, String::new())).filter(|v| v.1 != 0).collect()
}
/// Final Fantasy V : 256 cases, les numéros puis les nombres.
fn stash5(read: Read) -> Vec<(usize, u32)> {
    (0..256).map(|k| (read(0x7E0640 + k) as usize, read(0x7E0740 + k) as u32)).filter(|(i, n)| !matches!(i, 0 | 1 | 0x80) && *n != 0).collect()
}
fn shining1(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..4).map(|k| read(at + 0x1A + k)).filter(|v| v & 0x7F < 63).map(|v| (if v & 0x80 != 0 { "Porté" } else { "Autre" }, (v & 0x7F) as usize, String::new())).collect()
}
/// Dragon Quest III : le nombre d'objets, combien sont portés, puis les objets, ceux qu'on porte d'abord.
fn aliahan(read: Read, _: u32) -> Vec<(&'static str, usize, String)> {
    let sort = |i: usize| LOTO3.iter().rev().find(|s| s.0 <= i).map_or("Porté", |s| s.1.trim_end_matches('s'));
    (0..read(0x7E3954).min(12) as u32).map(|k| read(0x7E3955 + k) as usize).map(|i| (sort(i), i, String::new())).collect()
}
fn aliahan_bag(read: Read) -> Vec<(usize, u32)> {
    (read(0x7E3954) as u32..read(0x7E3953).min(12) as u32).map(|k| (read(0x7E3955 + k) as usize, 1)).filter(|v| v.0 != 0).collect()
}
fn shining2(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    (0..4).map(|k| read(at + 0x21 + k * 2)).filter(|v| v & 0x7F != 0x7F).map(|v| (if v & 0x80 != 0 { "Porté" } else { "Autre" }, (v & 0x7F) as usize, String::new())).collect()
}
/// Armes et armures des quatre héros du premier Final Fantasy : le bit fort dit « porté », et chaque sorte repart de un.
fn light(read: Read, at: u32) -> Vec<(&'static str, usize, String)> {
    let sort = |i: usize| match i { ..68 => "Arme", ..84 => "Corps", ..93 => "Bouclier", ..100 => "Tête", _ => "Mains" };
    (0..8).map(|k| (read(at + 0x18 + k), if k < 4 { 27 } else { 67 })).filter(|(v, _)| v & 0x7F != 0)
        .map(|(v, first)| (v, first + (v & 0x7F) as usize)).map(|(v, i)| (if v & 0x80 != 0 { sort(i) } else { "Autre" }, i, String::new())).collect()
}
/// Phantasy Star II : chacun a son sac, dont le nombre d'objets est écrit juste avant.
fn palm(read: Read) -> Vec<(usize, u32)> {
    (0..(read(0xC601) as u32 + 1).min(8)).map(|i| 0xC000 + (read(0xC609 + i * 2) as u32 & 7) * 0x40)
        .flat_map(|at| (0..(read(at + 0x27) as u32).min(16)).map(move |k| at + 0x28 + k)).map(|a| (read(a) as usize & 0x7F, 1)).collect()
}
/// La caravane de Shining Force II : combien d'objets, puis les objets.
fn caravan(read: Read) -> Vec<(usize, u32)> {
    (0..(read(0xF645) as u32).min(64)).map(|k| (read(0xF646 + k) as usize & 0x7F, 1)).collect()
}

pub static SHEETS: &[Sheet] = &[
    Sheet {
        system: "gb", mark: &[(0x14748, b"\xEC\x95\x98\x97\x90")],
        letters: Letters { runs: &[(0x80, '0', 10), (0x8A, 'A', 26), (0xA4, 'a', 26)], odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-"), (0x40, "H"), (0x41, "P"), (0xE8, "\u{1}Armor "), (0xE9, "\u{1}Shield "), (0xEA, "\u{1}Glove "), (0xEB, "\u{1}Shoes "), (0xEC, "\u{1}Sword "), (0xED, "\u{1}Helm "), (0xEF, "\u{1}Book ")] },
        names: Names::Even(0x14640, 8, 7), tales: None, own: &[], money: None,
        team: Some(Team { at: 0xCC00, step: 0x20, seats: 4, called: Called::Inside(1, 4), level: NO_LEVEL, hp: (6, 8), kit: Some(saga2), ..TEAM }),
        bags: &[Bag::Pairs(0xCC7C, 8)],
        shelves: &[(0, "Objets", Flask), (0x20, "Armes", Sword), (0x4B, "Protections", Shield), (0x67, "Objets", Flask), (0xFF, "", Flask)],
    },
    Sheet {
        system: "gb", mark: &[(0x3E648, b"\xA7\xC5\xE2\xE1\xDA")],
        letters: Letters { runs: &[(0xB0, '0', 10), (0xBA, 'A', 26), (0xD4, 'a', 26)], odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-"), (0xA1, "\u{1}Gun "), (0xA3, "\u{1}Shield "), (0xA4, "\u{1}Glove "), (0xA5, "\u{1}Staff "), (0xA6, "\u{1}Spear "), (0xA7, "\u{1}Sword "), (0xA8, "\u{1}Axe "), (0xA9, "\u{1}Bow "), (0xAA, "\u{1}Helm "), (0xAB, "\u{1}Glove "), (0xAC, "\u{1}Armor "), (0xAD, "\u{1}Shoes "), (0xAE, "\u{1}Book ")] },
        names: Names::Even(0x3E640, 8, 8), tales: None, own: MAGI, money: None,
        team: Some(Team { at: 0xC200, step: 0x20, seats: 4, called: Called::Inside(0, 4), level: NO_LEVEL, hp: (7, 9), kit: Some(saga2), ..TEAM }),
        bags: &[Bag::Pairs(0xC2B9, 16), Bag::Found(|read| (0..14).map(|i| (OWN + i as usize, read(0xC2DA + 2 * i) as u32)).collect())],
        shelves: &[(0, "Objets", Flask), (0xFF, "", Flask), (OWN, "Pierres MAGI", Star)],
    },
    Sheet {
        system: "gb", mark: &[(0x3B0FB, b"\xA1\xBB\xE5\xE2\xE1\xED\xD8")],
        letters: Letters { runs: &[(0xB0, '0', 10), (0xBA, 'A', 26), (0xD4, 'a', 26)], odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-"), (0x90, "\u{1}Sword "), (0x91, "\u{1}Sword "), (0xA1, "\u{1}Shield "), (0xA2, "\u{1}Helm "), (0xA3, "\u{1}Armor "), (0xA4, "\u{1}Glove "), (0xA5, "\u{1}Shoes "), (0x9D, "\u{1}Bow "), (0x8A, "\u{1}Stone "), (0x8C, "\u{1}Key "), (0x8F, "\u{1}Unit "), (0xA7, "\u{1}Magic "), (0xA8, "\u{1}Magic "), (0xA9, "\u{1}Magic ")] },
        names: Names::Both(&Names::Even(0x3AD9B, 6, 6), 0x30, &Names::Even(0x3AEBB, 8, 8)), tales: None, own: &[], money: None,
        team: Some(Team { at: 0xC500, step: 0x60, seats: 4, called: Called::Inside(7, 6), level: NO_LEVEL, hp: (0x10, 0x12), mp: Some((0x14, 0x16)), kit: Some(saga3), ..TEAM }),
        bags: &[Bag::Pairs(0xC701, 47)],
        shelves: &[(0, "Magie", Book), (0x30, "Armes", Sword), (0x78, "Équipements", Shield), (0xC0, "Objets", Flask), (0xFF, "", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"FF1&2DAWNOFSBFFE")],
        letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[] },
        names: Names::Deep(0x19E80C, 12, 1, 0), tales: Some(Names::Deep(0x19E814, 12, 1, 0)), own: &[], money: Some((0x2002AB4, 3)),
        team: Some(Team {
            at: 0x20026CC, step: 0x48, seats: 4, called: Called::Full(0, 6), level: 0xF, hp: (0x14, 0x16), mp: Some((0x18, 0x1A)),
            worn: &[("Arme", 0x28), ("Bouclier", 0x29), ("Tête", 0x2A), ("Corps", 0x2B), ("Mains", 0x2C)], from: &[44, 109, 109, 109, 109], ..TEAM
        }),
        bags: &[Bag::Found(dawn_us)],
        shelves: &[(1, "Objets", Flask), (45, "Armes", Sword), (110, "Équipements", Shield)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"FF1&2DAWNOFSBFFP")],
        letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[] },
        names: Names::Deep(0x1AF314, 8, 5, 0x2000F24), tales: Some(Names::Deep(0x1AF318, 8, 5, 0x2000F24)), own: &[], money: Some((0x2003E08, 3)),
        team: Some(Team {
            at: 0x2003A20, step: 0x48, seats: 4, called: Called::Full(0, 6), level: 0xF, hp: (0x14, 0x16), mp: Some((0x18, 0x1A)),
            worn: &[("Arme", 0x28), ("Bouclier", 0x29), ("Tête", 0x2A), ("Corps", 0x2B), ("Mains", 0x2C)], from: &[44, 109, 109, 109, 109], ..TEAM
        }),
        bags: &[Bag::Found(dawn_eu)],
        shelves: &[(1, "Objets", Flask), (45, "Armes", Sword), (110, "Équipements", Shield)],
    },
    Sheet {
        system: "gbc", mark: &[(0x385FD, b"\x0B\x24\x30\x25\x32\x32\x4B\xF0")],
        letters: Letters { runs: &[(0, '0', 10), (10, 'A', 26), (36, 'a', 26)], odd: &[(0xB0, " "), (0x9C, "-"), (0x48, " Sickle"), (0x49, " Sword"), (0x4A, " Spear"), (0x4B, " Club"), (0x4C, " Staff"), (0x4D, " Hammer"), (0x4E, " Axe"), (0x4F, " Armor"), (0x50, " Suit"), (0x51, " Shield"), (0x52, " Helm"), (0x53, " Mask"), (0x54, " Knife"), (0x55, " Flute")] },
        names: Names::Late(0x385FD, 0xF0), tales: None, own: &[], money: Some((0xCA88, 2)),
        team: Some(Team {
            at: 0xC9E0, step: 0x2A, seats: 3, called: Called::Until(0, 8, 0xF0), level: 8, raise: 1, tiny: true, low: true, hp: (0xC, 0xD), mp: Some((0xE, 0xF)), kit: Some(loto), ..TEAM
        }),
        bags: &[Bag::Found(loto_bag)],
        shelves: LOTO,
    },
    Sheet {
        system: "nes", mark: &[(0x7AB7, b"\x25\x0A\x16\x0B\x18\x18\xFF")],
        letters: ERDRICK, names: Names::Told(|rom, _| crate::beasts::halves(rom, 0x7AB7, 36, 0, &ERDRICK).unwrap_or_default(), 0, &[0]), tales: None, own: &[], money: Some((0xBC, 2)),
        team: Some(Team {
            at: 0xC5, step: 1, seats: 1, called: Called::Fixed(None, &["Hero"]), level: 2, tiny: true, low: true, hp: (0, 5), mp: Some((1, 6)), kit: Some(erdrick), ..TEAM
        }),
        bags: &[Bag::Found(erdrick_bag)],
        shelves: &[(0, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x1B2CA, b"\x25\x0A\x16\x0B\x18\x18\xFF")],
        letters: ERDRICK, names: Names::Told(|rom, _| std::iter::once(String::new()).chain(crate::beasts::halves(rom, 0x1B2CA, 64, 0, &ERDRICK).unwrap_or_default()).collect(), 0, &[0]),
        tales: None, own: &[], money: Some((0x624, 2)),
        team: Some(Team {
            at: 0x62D, step: 0x12, seats: 3, who: Who::Seen(|r, at| r(at) & 4 != 0), called: Called::Fixed(None, &["Prince of Midenhall", "Prince of Cannock", "Princess of Moonbrooke"]),
            level: 0x11, hp: (0xE, 3), mp: Some((0x10, 5)), kit: Some(|r, at| carried(r, 0x600 + (at - 0x62D) / 0x12 * 8, 0x40, |i| match i { ..0x11 => "Arme", ..0x1C => "Corps", ..0x21 => "Bouclier", ..0x24 => "Tête", _ => "Accessoire" })), ..TEAM
        }),
        bags: &[Bag::Found(|r| loose(r, (0..3).filter(|k| r(0x62D + k * 0x12) & 4 != 0).map(|k| 0x600 + k * 8), 0x40, 0))],
        shelves: &[(1, "Armes", Sword), (0x11, "Tenues", Shield), (0x1C, "Boucliers", Shield), (0x21, "Casques", Shield), (0x24, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0xAD01, b"\x27\x23\x1A\x1C\x0F\x1D\x1D\xFF")],
        letters: ERDRICK3, names: Names::Told(|rom, _| crate::beasts::halves(rom, 0xAD01, 125, 0, &ERDRICK3).unwrap_or_default(), 0, &[0]), tales: None, own: &[], money: Some((0x7BC, 3)),
        // Chaque valeur a sa liste : un octet par héros pour le niveau, deux pour la vie et la magie.
        team: Some(Team {
            at: 0x700, step: 1, seats: 4, called: Called::Beside(0x75C, 8, 8), level: 0,
            grown: Some(|r, at| (r(at), pair(r, 0x71C, at), pair(r, 0x724, at))), mana: Some(|r, at| (pair(r, 0x72C, at), pair(r, 0x734, at))),
            kit: Some(|r, at| carried(r, 0x77C + (at - 0x700) * 8, 0x80, |i| match i { ..0x20 => "Arme", ..0x38 => "Corps", ..0x3F => "Bouclier", ..0x47 => "Tête", _ => "Accessoire" })), ..TEAM
        }),
        bags: &[Bag::Found(|r| loose(r, (0..4).filter(|k| r(0x700 + k) != 0).map(|k| 0x77C + k * 8), 0x80, 0xFF))],
        shelves: &[(0, "Armes", Sword), (0x20, "Tenues", Shield), (0x38, "Boucliers", Shield), (0x3F, "Coiffes", Shield), (0x47, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x7FFE0, b"DRAGON QUEST IV")],
        letters: ASCII, names: Names::Told(|_, _| ZENITHIA.split('|').map(str::to_string).collect(), 0, &[0]), tales: None, own: &[], money: Some((0x6157, 3)),
        team: Some(Team {
            at: 0x6001, step: 0x1E, seats: 8, who: Who::Listed(0x616A, 8, 0x80), called: Called::Fixed(None, &["Hero", "Cristo", "Nara", "Mara", "Brey", "Taloon", "Ragnar", "Alena"]),
            level: 5, hp: (1, 0xC), mp: Some((3, 0xE)), ..TEAM
        }),
        // Huit places chacun ; le bit haut dit ce qui est porté.
        bags: &[Bag::Found(|r| {
            let mut all: Vec<(usize, u32)> = vec![];
            for v in (0..8).map(|k| r(0x616A + k)).filter(|v| (0x80..0x88).contains(v)).map(|v| v & 7).flat_map(|who| (0..8).map(move |k| 0x6014 + who as u32 * 0x1E + k)).map(|a| (r(a) & 0x7F) as usize).filter(|v| *v < 0x7F && *v != 0x51) {
                match all.iter_mut().find(|t| t.0 == v) { Some(t) => t.1 += 1, None => all.push((v, 1)) }
            }
            all
        })],
        shelves: &[(0, "Armes", Sword), (0x24, "Tenues", Shield), (0x3D, "Boucliers", Shield), (0x46, "Casques", Shield), (0x50, "Objets", Flask)],
    },
    Sheet {
        system: "gbc", mark: &[(0x181E43, b"\x1C\x37\x2C\x26\x2E\x51\xF0")],
        letters: Letters { runs: &[(0, '0', 10), (10, 'A', 26), (36, 'a', 26)], odd: &[(0xDB, " "), (0x9C, "-"), (0x4B, " Spear"), (0x4C, " Staff"), (0x4D, " Clothes"), (0x4E, " Helm"), (0x4F, " Dagger"), (0x50, " Sword"), (0x51, " Club"), (0x52, " Shears"), (0x53, " Armor"), (0x54, " Shield"), (0x55, " Ring"), (0x56, " Claw"), (0x57, " Flail"), (0x58, " Dress"), (0x59, " Axe"), (0x5A, " Hammer"), (0x5B, " Robe"), (0x5C, " Suit"), (0x5D, " Kilt"), (0x5E, " Hat"), (0x5F, " Crown"), (0x60, " Necklace"), (0x61, " Book"), (0x62, " Boomerang")] },
        names: Names::Late(0x181E43, 0xF0), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0xC55A, step: 0x48, seats: 4, called: Called::Inside(0, 4), level: 7, hp: (0x20, 0x1E), mp: Some((0x24, 0x22)), kit: Some(ortega), ..TEAM
        }),
        bags: &[Bag::Pairs(0xC310, 200)],
        shelves: LOTO3,
    },
    Sheet {
        system: "snes", mark: &[(0xD57D, b"\x11\x30\x3C\x31\x3E\x3E\x2A\x1F")],
        letters: Letters { runs: &[(0x10, 'A', 26), (0x30, 'a', 26)], odd: &[(0, " "), (0x2A, " "), (0x55, "'")] },
        names: Names::Table(0x4E927, 0, 0xFF), tales: None, own: &[], money: Some((0x7E0C81, 2)),
        // Chaque nombre a sa propre liste, un octet par héros.
        team: Some(Team {
            at: 0x7E0C01, step: 1, seats: 3, called: Called::Beside(0x7E0156, 9, 8), level: 0, tiny: true, low: true, hp: (8, 0x2C), mp: Some((0xC, 0x30)), kit: Some(roto), ..TEAM
        }),
        bags: &[Bag::Found(roto_bag)],
        shelves: LOTO,
    },
    Sheet {
        system: "snes", mark: &[(0x3BBD23, b"\x2A\x28\x16\x28\xDC\x12\xAC\x1F")], letters: KANA_DQ6, names: Names::Late(0x3BBD23, 0xAC), tales: None, own: &[], money: Some((0x7E3EA2, 3)),
        team: Some(Team { at: 0x7E402C, step: 0x2A, seats: 8, called: Called::Inside(0xF, 8), level: NO_LEVEL, hp: (2, 4), mp: Some((6, 8)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x11CE0E, b"\x07\x2A\x28\x16\x28\x84\x2D\x12")], letters: KANA_DQ5, names: Names::Sized(0x11CE0E, 0xB3), tales: None, own: &[], money: Some((0x7E2019, 3)),
        team: Some(Team {
            at: 0x7E2040, step: 0x2A, seats: 1, called: Called::Beside(0x7E2001, 8, 8), level: 0x12, hp: (2, 0xE), mp: Some((4, 0x10)), kit: Some(tenkuu), ..TEAM
        }),
        bags: &[Bag::Found(tenkuu_bag)],
        shelves: &[(0, "Armes", Sword), (0x3E, "Accessoires", Ring), (0x3F, "Armes", Sword), (0x41, "Tenues", Shield), (0x74, "Boucliers", Shield), (0x85, "Coiffes", Shield), (0x9A, "Accessoires", Ring), (0xA1, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x3ED0D5, b"\x26\x24\x12\x24\xDC\x0E\xAC\x15")], letters: KANA_DQ3, names: Names::Late(0x3ED0D5, 0xAC), tales: None, own: &[], money: Some((0x7E3696, 3)),
        team: Some(Team {
            // Le jeu tient la liste de ceux qui marchent avec le héros.
            at: 0x7E3925, step: 0x3C, seats: 12, who: Who::Seen(|r, at| (0..(r(0x7E36E2) as u32).min(4)).any(|i| word(r, 0x7E36E8 + i * 2) as u32 == at & 0xFFFF)),
            called: Called::Until(0x16, 8, 0xAC), level: NO_LEVEL, hp: (6, 4), mp: Some((0xA, 8)),
            kit: Some(|r, at| ["Force", "Agilité", "Vitalité", "Intelligence", "Chance"].into_iter().zip(0xC..).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[Bag::Each(0x7E3800, 128, 0)],
        shelves: &[(1, "Armes", Sword), (0x3D, "Armures", Shield), (0x65, "Boucliers", Shield), (0x72, "Casques", Shield), (0x84, "Accessoires", Ring), (0xA2, "Objets", Flask)],
    },
    Sheet {
        // Dragon Quest I et II : trois héros au plus, chaque nombre dans sa rangée.
        system: "snes", mark: &[(0xD82C, b"\x32\x16\x1D\x11\xFF\x32\x16\x1D\x11\x00")], letters: KANA_DQ12, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E0C81, 3)),
        team: Some(Team {
            at: 0x7E0C09, step: 1, seats: 3, who: Who::Seen(|r, at| r(at + 0x24) != 0), called: Called::Fixed(None, &["Héros", "Prince", "Princesse"]),
            level: NO_LEVEL, grown: Some(|r, at| (0, r(at) as u16, r(at + 0x24) as u16)),
            kit: Some(|r, at| vec![("Force", 0, r(at + 0x14).to_string()), ("Attaque", 0, r(at + 0x2C).to_string())]), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"DRAGONQUEST6")],
        letters: Letters { runs: &[(0x10, 'A', 26), (0x42, 'a', 26)], odd: &[(1, " ")] }, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E3EA2, 3)),
        team: Some(Team { at: 0x7E402C, step: 0x2A, seats: 8, called: Called::Inside(0xF, 8), level: NO_LEVEL, hp: (2, 4), mp: Some((6, 8)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x1834B5, b"\x0D\x0E\x4C\x43\x45\x38\x46\x46")],
        letters: Letters { runs: &[(0x0C, 'A', 26), (0x34, 'a', 26)], odd: &[(1, " "), (0x33, " "), (0x2E, "'"), (0x78, "-")] },
        names: Names::Sized(0x1834B5, 0xD8), tales: None, own: &[], money: Some((0x7E2019, 3)),
        // Les compagnons suivent le héros, mais rien ne dit encore lequel est lequel.
        team: Some(Team {
            at: 0x7E2040, step: 0x2A, seats: 1, called: Called::Beside(0x7E2001, 8, 8), level: 0x12, hp: (2, 0xE), mp: Some((4, 0x10)), kit: Some(tenkuu), ..TEAM
        }),
        bags: &[Bag::Found(tenkuu_bag)],
        shelves: &[(0, "Armes", Sword), (0x3E, "Accessoires", Ring), (0x3F, "Armes", Sword), (0x41, "Tenues", Shield), (0x74, "Boucliers", Shield), (0x85, "Coiffes", Shield), (0x9A, "Accessoires", Ring), (0xA1, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x2B9BD, b"\xA0\xB2\xB2\xA7\xA8\xB1")],
        letters: Letters { runs: &[(0x8A, 'A', 26), (0xA4, 'a', 26), (0x80, '0', 10)], odd: &[(0xFF, " "), (0xBE, "'"), (0xC0, "."), (0xC2, "-"), (0xD4, " Sword"), (0xD5, " Hammer"), (0xD6, " Knife"), (0xD7, " Axe"), (0xD8, " Staff"), (0xD9, " Nunchuck"), (0xDA, " Armor"), (0xDB, " Shield"), (0xDC, " Helmet"), (0xDD, " Gauntlet"), (0xDE, " Bracelet"), (0xDF, " Shirt"), (0xE1, " Potion")] },
        names: Names::Table(0x2B700, 0x20000, 0), tales: None, own: &[], money: Some((0x601C, 3)),
        team: Some(Team {
            at: 0x6100, step: 0x40, seats: 4, called: Called::Inside(2, 4), level: 0x26, raise: 1, hp: (0xA, 0xC), kit: Some(light), ..TEAM
        }),
        bags: &[Bag::Counts(0x6020, 28, 0)],
        shelves: &[(1, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x3D, b"\xD3\xF7\xEF\xF2\xE4\0")],
        letters: Letters { runs: &[(0xC1, 'A', 26), (0xE1, 'a', 26), (0xB0, '0', 10)], odd: &[(0xA0, " "), (0xA7, "'"), (0xAC, ","), (0xAD, "-"), (0xAE, ".")] },
        names: Names::Spread(0x1800, 8, 0, 0), tales: None, own: &[], money: Some((0x7410, 2)),
        team: Some(Team {
            at: 0x7440, step: 0x40, seats: 7, who: Who::Listed(0x7408, 4, 1), called: Called::Until(0x38, 8, 0), level: 0x10, hp: (0x14, 3), mp: Some((0x16, 5)),
            worn: &[("Arme", 0x28), ("Pièce", 0x29), ("Bague", 0x2A), ("Pendentif", 0x2B)], ..TEAM
        }),
        bags: &[Bag::Carried(0x20, 8, 0)],
        shelves: &[(1, "Objets", Flask)],
    },
    Sheet {
        system: "gg", mark: &[(0x7DF4B, b"\x0D\x18\x2A\x29\x2E\x28\x26\x31")],
        letters: Letters { runs: &[(0x0C, 'A', 26), (0x26, 'a', 26)], odd: &[(1, " ")] }, names: Names::Sized(0x7DF4B, 63),
        tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x8000, step: 0x28, seats: 24, who: Who::Marked(0x865E), called: Called::Until(0, 10, 0), level: 0xB, grown: Some(hajya), mp: Some((0x10, 0xF)), low: true, kit: Some(hajya_kit), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "sms", mark: &[(0x7DAB, b"WOODCANESHT. SWD")],
        letters: Letters { runs: &[(b'A', 'A', 26)], odd: &[(b'.', "."), (b' ', " ")] }, names: Names::Even(0x7DA3, 8, 8),
        tales: None, own: &[], money: Some((0xC4E0, 2)),
        team: Some(Team {
            at: 0xC400, step: 0x10, seats: 4, called: Called::Fixed(None, &["Alis", "Myau", "Odin", "Noah"]),
            level: 5, tiny: true, low: true, hp: (1, 6), mp: Some((2, 7)), worn: &[("Arme", 0xA), ("Tenue", 0xB), ("Bouclier", 0xC)], ..TEAM
        }),
        bags: &[Bag::Each(0xC4C0, 32, 0)],
        shelves: &[(1, "Armes", Sword), (16, "Tenues", Shield), (25, "Boucliers", Shield), (33, "Objets", Flask)],
    },
    Sheet {
        system: "md", mark: &[(0x12E78, b"\x17\x19\x18\x19\x17\x0B\x1E\x0F\xC4")],
        letters: Letters { runs: &[(0x0B, 'A', 26), (0x27, 'A', 26)], odd: &[(0, " ")] }, names: Names::Even(0x12D68, 16, 10),
        tales: None, own: &[], money: Some((0xC620, 4)),
        team: Some(Team {
            at: 0xC000, step: 0x40, seats: 8, who: Who::Ranked(0xC600, 0xC608), called: Called::Inside(0x3C, 4),
            level: 0xB, big: true, hp: (4, 2), mp: Some((8, 6)), worn: &[("Tête", 0x20), ("Main droite", 0x21), ("Main gauche", 0x22), ("Corps", 0x23), ("Jambes", 0x24)], ..TEAM
        }),
        // Un objet porté a son bit fort levé.
        bags: &[Bag::Found(palm)],
        shelves: &[(1, "Objets", Flask), (23, "Coiffes", Shield), (43, "Tenues", Shield), (71, "Boucliers", Shield), (86, "Armes", Sword), (123, "Objets", Star)],
    },
    Sheet {
        system: "md", mark: &[(0x2AAFB4, b"\x04\x01\x07\x07\x05\x12\xFE")],
        letters: Letters { runs: &[(1, 'A', 26), (0x39, 'a', 26)], odd: &[(0, " "), (0x31, "-"), (0x53, "."), (0x54, "'")] }, names: Names::Late(0x2AAFB4, 0xFE),
        tales: None, own: &[], money: Some((0xF438, 4)),
        team: Some(Team {
            at: 0xF500, step: 0x80, seats: 11, who: Who::Listed(0xF40A, 5, 0), called: Called::Until(0, 6, 0xFE),
            level: 9, big: true, hp: (0xE, 0x10), mp: Some((0x12, 0x14)), worn: &[("Main droite", 0x4C), ("Main gauche", 0x4D), ("Tête", 0x4E), ("Corps", 0x4F)], ..TEAM
        }),
        bags: &[Bag::Each(0xF410, 39, 0)],
        shelves: &[(1, "Équipements", Sword), (125, "Objets", Flask), (161, "", Flask)],
    },
    Sheet {
        system: "md", mark: &[(0x25640, b"\x0CMedical\tHerb")],
        letters: BREAKS, names: Names::Sized(0x25640, 63), tales: None, own: &[], money: Some((0x9C8E, 4)),
        team: Some(Team {
            at: 0x9C92, step: 0x28, seats: 30, who: Who::Listed(0xA18A, 12, 0), called: Called::Until(0, 10, 0),
            level: 0xB, big: true, hp: (0x12, 0x14), low: true, mp: Some((0x16, 0x17)), kit: Some(shining1), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"Star Ocean")],
        letters: Letters { runs: &[(0x21, 'A', 26), (0x42, 'a', 26)], odd: &[] }, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E0273, 3)),
        // Les noms des objets sont comprimés dans la cartouche.
        team: Some(Team { at: 0x7E73E2, step: 0x100, seats: 10, called: Called::Until(0xAD, 8, 0xFF), level: 0x59, hp: (0x51, 0x4F), mp: Some((0x57, 0x55)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x4181B2, b"\x0E\x3E\x35\x37\x2A\x38\x38")],
        letters: Letters { runs: &[(0x0C, 'A', 26), (0x26, 'a', 26)], odd: &[(0x61, " "), (0x4A, " "), (0x55, "'"), (0x52, "'"), (0x58, "-")] },
        names: Names::Late(0x4181B2, 0xAC), tales: None, own: &[], money: Some((0x7E3696, 3)),
        // Trois volontaires attendent dès le début chez Luida : on ne montre que le héros, dont on est sûr.
        team: Some(Team {
            at: 0x7E3900, step: 0x3C, seats: 1, called: Called::Beside(0x7E3EE0, 0, 8), level: NO_LEVEL, hp: (0x2B, 0x29), mp: Some((0x2F, 0x2D)), kit: Some(aliahan), ..TEAM
        }),
        bags: &[Bag::Found(aliahan_bag)], shelves: LOTO3,
    },
    Sheet {
        system: "md", mark: &[(0x1796E, b"\x0CMedical\rHerb")],
        letters: BREAKS, names: Names::Sized(0x1796E, 127),
        tales: None, own: &[], money: Some((0xF600, 4)),
        team: Some(Team {
            at: 0xE800, step: 0x38, seats: 30, who: Who::Marked(0xF686), called: Called::Until(0, 10, 0),
            level: 0xB, big: true, hp: (0xE, 0xC), low: true, mp: Some((0x11, 0x10)), kit: Some(shining2), ..TEAM
        }),
        bags: &[Bag::Found(caravan)],
        shelves: &[(0, "Objets", Flask), (19, "Bagues", Ring), (26, "Armes", Sword), (111, "Objets", Star)],
    },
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
        shelves: &[(1, "Armes", Sword), (91, "Tenues", Shield), (124, "Coiffes", Shield), (149, "Accessoires", Ring), (189, "Objets", Flask)],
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
        shelves: &[(0, "Objets", Flask), (128, "Armes", Sword), (256, "Bracelets", Shield), (288, "Accessoires", Ring), (320, "Matérias", Star)],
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
        shelves: &[(5, "Armes", Sword), (37, "Tenues", Shield), (74, "Accessoires", Ring), (96, "Objets", Flask)],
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
        letters: Letters { runs: &[(0x20, ' ', 28), (0x3D, '=', 66)], odd: &[(0x3C, "'")] }, names: Names::Even(0x70000, 16, 8), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E51E0, step: 0x40, seats: 9, who: Who::Listed(0x7E5050, 4, 9), called: Called::Inside(0, 4),
            level: 7, hp: (8, 0xA), mp: Some((0xC, 0xE)), worn: &[("Arme", 0x16), ("Bouclier", 0x18), ("Corps", 0x1A), ("Tête", 0x1C), ("Accessoire", 0x1E), ("Accessoire", 0x20)], ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E5060, 64)],
        shelves: &[(1, "Objets", Flask), (0x3F, "Accessoires", Ring), (0x57, "Objets", Flask), (0x5C, "Armes", Sword), (0xB3, "Protections", Shield)],
    },
    BOF1,
    // Édition européenne.
    Sheet { mark: &[(0xA0, b"BOF EUR\0\0\0\0\0ABFX")], names: Names::Speeches(&[
            Names::Both(&Names::Row(0x213468, 0), 0x60, &Names::Both(&Names::Row(0x213888, 0), 0x90, &Names::Row(0x212F7E, 0))),
            Names::Both(&Names::Row(0x20E0A5, 0), 0xF0, &Names::Row(0x20DD93, 0)),
            Names::Both(&Names::Row(0x2100CC, 0), 0xF0, &Names::Row(0x20FDC0, 0)),
        ], 0x3000860, &[1, 2, 3]),
        team: Some(Team { at: 0x30038C8, step: 0x124, seats: 4, called: Called::Inside(0, 4), level: 0xA, hp: (0xE, 0xC), mp: Some((0x12, 0x10)), kit: Some(|r, at| drogen(r, at + 0x2A)), ..TEAM }),
        ..BOF1 },
    Sheet {
        system: "snes", mark: &[(0x13E200, b"\xC4\x89\x92\x8B\0")],
        letters: Letters { runs: &[(0x30, '0', 10), (0x81, 'a', 26), (0xC1, 'A', 26)], odd: &[(0x2E, "."), (0x2D, "-"), (0x7F, " ")] },
        names: Names::Both(&Names::Even(0x13E200, 16, 8), 0xF0, &Names::Even(0x13F270, 14, 8)), tales: None, own: &[], money: Some((0x7E5020, 3)),
        team: Some(Team { at: 0x7E1040, step: 0xA0, seats: 4, called: Called::Inside(0, 4), level: 0xA, hp: (0xE, 0xC), mp: Some((0x12, 0x10)), kit: Some(|r, at| drogen(r, at + 0x28)), ..TEAM }),
        bags: &[Bag::Found(|r| drogen_bag(r, 0x7E5140))],
        ..BOF1
    },
    BOF2,
    // Édition européenne.
    Sheet { mark: &[(0xA0, b"BOF2\0\0\0\0\0\0\0\0AB2P")], names: Names::Row(0x13BE6C, 0), ..BOF2 },
    Sheet {
        system: "snes", mark: &[(0x2D68E, b"Dagger          \0Short Sword")],
        letters: ASCII, names: Names::Both(&Names::Even(0x2D67D, 17, 16), 0x80, &Names::Both(&Names::Even(0x2F038, 11, 11), 0x10, &Names::Even(0x2EE9A, 20, 19))), tales: None, own: &[], money: Some((0x7E1559, 2)),
        team: Some(Team {
            at: 0x7E12F3, step: 2, seats: 4, called: Called::Fixed(Some((0x268, 0xF)), &["Rooks", "Sylph", "Dao", "Marid", "Efrite", "Teefa", "Salah", "Darwin", "Axs"]),
            level: 0x88, hp: (0, 0xA0), mp: Some((0x30, 0xA8)), kit: Some(arcana), ..TEAM
        }),
        bags: &[Bag::Found(arcana_bag)], shelves: &[(1, "Armes", Sword), (41, "Protections", Shield), (81, "Boucliers", Shield), (92, "Accessoires", Ring), (0x80, "Cartes", Star), (0x90, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x55A00, b"Nothing     \x01"), (0x55A16, b"Knife")],
        letters: Letters { runs: &[(0x20, ' ', 95)], odd: &[(0x40, " ")] },
        names: Names::Cells(0x55800, 0x55800, 12), tales: None, own: &[], money: Some((0x7E14CF, 3)),
        team: Some(Team {
            at: 0x7E157F, step: 2, seats: 4, called: Called::Beside(0x7E14B6, 6, 5), grown: Some(|r, at| { let i = (at - 0x7E157F) / 2; let w = |a: u32| r(a) as u16 | (r(a + 1) as u16) << 8; (r(0x7E156F + i), w(at), w(at + 0x72)) }),
            mp: Some((8, 0x7A)), kit: Some(lufia), ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E14F7, 60)],
        shelves: &[(0, "Armes", Sword), (0x24, "Tenues", Shield), (0x39, "Boucliers", Shield), (0x48, "Coiffes", Shield), (0x57, "Chaussures", Shield), (0x66, "Accessoires", Ring), (0x94, "Objets", Flask), (0xE8, "Armes", Sword), (0xEB, "Objets", Flask), (0xEF, "Objets clés", Key)],
    },
    Sheet {
        system: "snes", mark: &[(0x243F5, b"\x93\x94\x81\x92\x83\x92\x85\x93\x94\xFF")],
        letters: Letters { runs: &[(0x81, 'A', 26), (0x70, '0', 10)], odd: &[(0x80, " "), (0x68, "-"), (0x61, "'"), (0x2F, "+")] },
        names: Names::Row(0x243F5, 0xFF), tales: None, own: &[], money: Some((0x7E53B3, 3)),
        // Les autres ont leur fiche dès le début : on ne sait pas encore qui suit le héros.
        team: Some(Team { at: 0x7E5000, called: Called::Until(0, 7, 0xFF), level: 8, hp: (0xF, 0x11), mp: Some((0x13, 0x15)), kit: Some(stars), ..TEAM }),
        bags: &[Bag::Each(0x7E5373, 60, 0xFF)],
        shelves: &[(1, "Objets", Flask), (3, "Armes", Sword), (0x34, "Tenues", Shield), (0x4E, "Coiffes", Shield), (0x59, "Chaussures", Shield), (0x64, "Objets", Flask)],
    },
    Sheet {
        // Ses noms d'objets sont comprimés.
        system: "snes", mark: &[(0x7FC0, b"PALADIN'S QUEST")], letters: ASCII, names: Names::Live(|_| None), tales: None, own: &[], money: Some((0x7E17C3, 3)),
        team: Some(Team { at: 0x7E15FA, called: Called::Fixed(None, &["Chezni"]), level: 0, hp: (4, 6), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"BRAIN LORD"), (0x67178, b"\x20\x49\x49\x45\x3E")],
        letters: PRODUCE, names: Names::Dense(&Names::Row(0x67178, 0xF7)), tales: None, own: &[], money: Some((0x7E0374, 3)),
        team: Some(Team {
            at: 0x7E08C2, called: Called::Fixed(None, &["Remeer"]), level: NO_LEVEL, hp: (0, 2),
            kit: Some(|r, _| remeer(r).filter(|t| t.0).map(|(_, sort, i)| (["Objet", "Arme", "Tête", "Corps", "Bouclier", "Accessoire", "Objet", "Objet"][sort], i, String::new())).collect()), ..TEAM
        }),
        bags: &[Bag::Found(|r| remeer(r).filter(|t| !t.0).map(|(_, _, i)| (i, 1)).collect())],
        shelves: &[(0, "Objets", Flask), (0x21, "Clés", Key), (0x53, "Jades", Ring), (0x62, "Armes", Sword), (0x73, "Tenues", Shield), (0x7A, "Coiffes", Shield), (0x80, "Boucliers", Shield), (0x87, "Accessoires", Ring)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"THE 7TH SAGA"), (0x73B4B, b"\x71\x0D\x33\x4B")],
        letters: Letters { odd: &[(0x0D, " "), (0x68, "-"), (0x6A, "."), (0x71, "\u{1}Sword"), (0x72, "\u{1}Sword"), (0x73, "\u{1}Staff"), (0x7D, "\u{1}Staff")], ..PRODUCE },
        names: Names::Row(0x738E5, 0xF7), tales: None, own: &[], money: Some((0x7E1DD8, 3)),
        team: Some(Team {
            at: 0x7E1DC0, called: Called::Fixed(Some((0, 7)), &["Kamil", "Olvan", "Esuna", "Wilme", "Lux", "Valsu", "Lejes"]), level: 2, hp: (4, 6), mp: Some((8, 0xA)),
            worn: &[("Arme", 0x12), ("Corps", 0x13), ("Accessoire", 0x14)], ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    // Trials of Mana en français ; un octet dit qui a rejoint le premier héros, et le niveau reste à trouver.
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"SeikenDensetsu3"), (0x480000, b"\xA90\x00\xA6.\x9F\x800")], letters: ASCII, names: Names::Live(|_| None), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7FEDF0, step: 0x300, seats: 3, called: Called::Beside(0x7E2C00, 12, 12), level: NO_LEVEL, mp: Some((4, 0x14)),
            grown: Some(|r, at| { let w = |a: u32| r(a) as u16 | (r(a + 1) as u16) << 8; if r(at + 0xC) == 0 { (0, 0, 0) } else { (0, w(at + 2), w(at + 0x12)) } }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    TERRA,
    Sheet { mark: &[(0xFFC0, b"TERRANIGMA P")], names: Names::Coded(0x1281A4, 0x120000, 0xD4, &[(0xE5, 0x12C793), (0xE6, 0x12D2BB)], 0xC9), letters: Letters { odd: &[(0x20, " "), (0x76, "'"), (0x7C, "-")], ..TERRA.letters }, ..TERRA },
    Sheet {
        system: "gba", mark: &[(0xA0, b"PHANTASIA\0\0\0AN8P")], letters: Letters { runs: &[(0x20, ' ', 95), (0xC0, 'À', 63)], odd: &[] },
        names: Names::Speeches(&[
            Names::Table(0x3470E2, 0x347408, 0), Names::Table(0x348490, 0x3487B6, 0), Names::Table(0x34994A, 0x349C70, 0), Names::Table(0x34AF0C, 0x34B232, 0), Names::Table(0x34C570, 0x34C896, 0),
        ], 0x20032E0, &[1, 2, 3, 4, 5]), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x3000A60, step: 0xA4, seats: 8, who: Who::Listed(0x3000F80, 8, 1), called: Called::Until(0xC, 8, 0), level: 2, hp: (0x14, 0x16), mp: Some((0x1A, 0x1C)), kit: Some(phantasia), ..TEAM }),
        bags: &[Bag::Found(phantasia_bag)],
        shelves: &[(2, "Objets clés", Key), (0x46, "Objets", Flask), (0x53, "Ingrédients", Leaf), (0x78, "Objets", Flask), (0xA3, "Armes", Sword), (0xFE, "Protections", Shield), (0x115, "Boucliers", Shield), (0x120, "Coiffes", Shield), (0x134, "Gants", Shield), (0x140, "Accessoires", Ring), (0x181, "Objets", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SHINING SOULAHU")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: None,
        names: Names::Told(soul_names, 0x3003CA8, &[1, 2, 3, 4, 5]),
        team: Some(Team { at: 0x3003D34, step: 0, seats: 1, called: Called::Fixed(None, &["Héros"]), level: 0x14, hp: (0x8C6, 0x89C), kit: Some(soul_kit), ..TEAM }),
        bags: &[Bag::Found(soul_bag)], shelves: &[(0, "Objets", Flask), (64, "Armes", Sword), (192, "Protections", Shield)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SHINING SOULAU2")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x2003EA4, 4)),
        names: Names::Told(soul2_names, 0x20025C0, &[0, 1, 2, 3, 4]),
        team: Some(Team { at: 0x2003BE0, step: 0, seats: 1, called: Called::Fixed(None, &["Héros"]), grown: Some(|r, at| (r(at + 0x10).wrapping_add(1), word(r, 0x3003DA4) as u16, word(r, 0x3003D42) as u16)), mana: Some(|r, _| (word(r, 0x3003DA2) as u16 / 10, word(r, 0x3003D40) as u16 / 10)), kit: Some(soul2_kit), ..TEAM }),
        bags: &[Bag::Found(soul2_bag)], shelves: &[(0, "Objets", Flask), (128, "Armes", Sword), (704, "Protections", Shield)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SUMMONIGHSCSAB4E")], letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[(0x48, "?")] }, tales: None, own: &[], money: Some((0x200000C, 4)),
        names: Names::Told(|rom, _| forge_names(rom, 0x1EF780, 140), 0, &[0]),
        team: Some(Team { at: 0x2002000, step: 0, seats: 1, called: Called::Full(0, 8), level: 0x20, hp: (0x1C, 0x1E), ..TEAM }),
        bags: &[Bag::Counts(0x2002257, 79, 60), Bag::Counts(0x20022A6, 60, 0)],
        shelves: &[(0, "Anneaux", Ring), (15, "Bracelets", Ring), (30, "Bottes", Shield), (45, "Colliers", Ring), (60, "Objets", Flask), (75, "Matériaux", Star)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SWORDCRAFT2\0BSKE")], letters: Letters { runs: &[(0x4F, '0', 10), (0x60, 'A', 26), (0x81, 'a', 26)], odd: &[(0x48, "?")] }, tales: None, own: &[], money: Some((0x2001524, 4)),
        names: Names::Told(|rom, _| forge_names(rom, 0x4E0B28, 172), 0, &[0]),
        team: Some(Team { at: 0x2001000, step: 0, seats: 1, called: Called::Full(4, 8), level: 1, hp: (0x20, 0x1E), ..TEAM }),
        bags: &[Bag::Counts(0x200142B, 172, 0)],
        shelves: &[(0, "Objets", Flask), (18, "Matériaux", Star), (100, "Anneaux", Ring), (116, "Bracelets", Ring), (130, "Bottes", Shield), (150, "Objets clés", Key)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"LUNAR LEGENDALNE")], tales: None, own: &[], money: Some((0x3002C38, 4)),
        letters: Letters { runs: &[(0x01, 'a', 26), (0x1C, '0', 10), (0xAC, 'A', 26)], odd: &[(0x1B, "'"), (0x20, " "), (0xCE, "."), (0xD0, "-")] },
        names: Names::Even(0x966E8, 8, 8),
        team: Some(Team {
            at: 0x3004AB0, step: 0x40, seats: 8, who: Who::Seen(|read, at| at == 0x3004AB0 || read(at + 0x10) != 0 || (8..12).any(|i| read(at + i) != 0)),
            called: Called::Fixed(None, &["Alex", "Luna", "Nash", "Mia", "Jessica", "Kyle", "Tempest", "Ramus"]), level: 0x10, raise: 1, hp: (0x12, 0x22), mp: Some((0x14, 0x24)),
            worn: &[("Arme", 0x34), ("Corps", 0x35), ("Bouclier", 0x36), ("Tête", 0x37), ("Accessoire", 0x38), ("Accessoire", 0x39)], ..TEAM
        }),
        bags: &[Bag::Counts(0x3004980, 0xFE, 0)],
        shelves: &[(1, "Armes", Sword), (0x44, "Protections", Shield), (0xA4, "Accessoires", Ring), (0xDD, "Objets", Flask), (0xEA, "Objets clés", Key)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"FFTA_INTER.\0AFXP")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x2001F64, 4)),
        names: Names::Told(ivalice_names, 0x2001F6E, &[0, 1, 2, 3, 4]),
        team: Some(Team {
            at: 0x2000080, step: 0x108, seats: 24, called: Called::Signed(0x720000, 0x40000, |b| ivalice(|k| b.get(k).copied().unwrap_or(0))), level: 9, hp: (0x18, 0x1A), mp: Some((0x1C, 0x1E)),
            wide: true, worn: &[("Équipement", 0x2A), ("Équipement", 0x2C), ("Équipement", 0x2E), ("Équipement", 0x30), ("Équipement", 0x32)], ..TEAM
        }),
        bags: &[Bag::Wide(0x2001940, 361), Bag::Wide(0x2001EE4, 14)],
        shelves: &[(1, "Armes", Sword), (253, "Boucliers", Shield), (265, "Coiffes", Shield), (288, "Protections", Shield), (339, "Accessoires", Ring), (362, "Objets", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"RIVIERA\0\0\0\0\0BREE")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: None,
        names: Names::Told(riviera_names, 0, &[0]),
        team: Some(Team { at: 0x20069F4, step: 0xA0, seats: 6, who: Who::Listed(0x20069DD, 5, 0), called: Called::Signed(0xCE0000, 0x8000, riviera), level: NO_LEVEL, hp: (4, 4), ..TEAM }),
        bags: &[Bag::Found(riviera_bag)], shelves: &[(0, "Armes", Sword), (92, "Objets", Flask), (107, "Accessoires", Ring), (126, "Objets", Flask), (145, "Accessoires", Ring)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"MARIO&LUIGIPA88P")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x20048E0, 2)), team: Some(BROS), bags: &[], shelves: &[],
        names: Names::Told(|rom, k| bros(rom, k, [0x3BD188, 0x3BE788, 0x3BF548, 0x3C03A8]), 0x2001E80, &[0, 1, 2, 3, 4]),
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"MARIO&LUIGIUA88E")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x20048E0, 2)), team: Some(BROS), bags: &[], shelves: &[],
        names: Names::Told(|rom, k| bros(rom, k, [0x3BB7F4, 0x3BCDF4, 0x3BDBB4, 0x3BEA14]), 0x2001E80, &[0, 1, 2, 3, 4]),
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SWORD OF MANAVSX")], letters: Letters { runs: &[(0x27, 'A', 26), (0x41, 'a', 26)], odd: &[] }, tales: None, own: &[], money: Some((0x2020D30, 4)), bags: &[], shelves: &[],
        names: Names::Even(0, 1, 1),
        team: Some(Team { at: 0x2002E10, called: Called::Beside(0x2021044, 0, 8), level: 0, hp: (2, 4), mp: Some((6, 8)), ..TEAM }),
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"SWORD OF MANAVSE")], letters: Letters { runs: &[(0x27, 'A', 26), (0x41, 'a', 26)], odd: &[(0, "")] }, tales: None, own: &[], money: Some((0x2020D20, 4)), bags: &[], shelves: &[],
        names: Names::Even(0, 1, 1),
        team: Some(Team { at: 0x2002E00, called: Called::Beside(0x2021030, 0, 12), level: 0, hp: (2, 4), mp: Some((6, 8)), ..TEAM }),
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"CASTLEVANIA2A2CP")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x2013290, 4)),
        names: Names::Told(|rom, k| sorrow(rom, 0x506CDC + k * 0xF10), 0x20004D0, &[1, 2, 3]), team: Some(SOMA),
        bags: &[Bag::Counts(0x2013294, 136, 0)], shelves: &[(0, "Objets", Flask), (32, "Armes", Sword), (91, "Protections", Shield), (116, "Accessoires", Ring)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"CASTLEVANIA2A2CE")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x2013290, 4)),
        names: Names::Told(|rom, _| sorrow(rom, 0x506CA4), 0, &[0]), team: Some(SOMA),
        bags: &[Bag::Counts(0x2013294, 136, 0)], shelves: &[(0, "Objets", Flask), (32, "Armes", Sword), (91, "Protections", Shield), (116, "Accessoires", Ring)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"CASTLEVANIA1ACHP")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x201879C, 4)),
        names: Names::Told(dissonance, 0, &[0]),
        team: Some(Team {
            at: 0x201854E, called: Called::Fixed(None, &["Juste"]), level: 0x22E, hp: (0, 0x238), mp: Some((2, 0x23A)),
            worn: &[("Fouet", 0x236), ("Corps", 0x232), ("Accessoire", 0x233), ("Accessoire", 0x234), ("Accessoire", 0x235)], from: &[28, 37, 37, 37, 37], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Counts(0x20187A0, 22, 0), Bag::Counts(0x20187BE, 128, 37)], shelves: &[(0, "Objets", Flask), (37, "Protections", Shield), (134, "Accessoires", Ring)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"DRACULA AGB1AAMP")], letters: Letters { runs: &[], odd: &[] }, names: Names::Told(|_, _| Vec::new(), 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x202562E, called: Called::Fixed(None, &["Nathan"]), level: 0x36, hp: (0, 4), mp: Some((8, 0xC)), ..TEAM }), bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"CASTLEVANIA1ACHE")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: Some((0x201879C, 4)),
        names: Names::Told(dissonance, 0, &[0]),
        team: Some(Team {
            at: 0x201854E, called: Called::Fixed(None, &["Juste"]), level: 0x22E, hp: (0, 0x238), mp: Some((2, 0x23A)),
            worn: &[("Fouet", 0x236), ("Corps", 0x232), ("Accessoire", 0x233), ("Accessoire", 0x234), ("Accessoire", 0x235)], from: &[28, 37, 37, 37, 37], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Counts(0x20187A0, 22, 0), Bag::Counts(0x20187BE, 128, 37)], shelves: &[(0, "Objets", Flask), (37, "Protections", Shield), (134, "Accessoires", Ring)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"DRACULA AGB1AAME")], letters: Letters { runs: &[], odd: &[] }, names: Names::Told(|_, _| Vec::new(), 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x202562E, called: Called::Fixed(None, &["Nathan"]), level: 0x36, hp: (0, 4), mp: Some((8, 0xC)), ..TEAM }), bags: &[], shelves: &[],
    },
    battle(&[(0xAC, b"AREP")], 0x200022C, |rom, _| chips(rom, 0x5F, 0x79, 0xE7, &[(0x5E, "-")], 0), &[Bag::Found(|r| folder(r, 0x20001C0, 2, 0xFF))], Some((0x2000284, 4))),
    battle(&[(0xAC, b"AREE")], 0x200022C, |rom, _| chips(rom, 0x5F, 0x79, 0xE7, &[(0x5E, "-")], 0), &[Bag::Found(|r| folder(r, 0x20001C0, 2, 0xFF))], Some((0x2000284, 4))),
    battle(&[(0xAC, b"AM2P")], 0x2001130, |rom, _| chips(rom, 0x25, 0x0B, 0xE7, &[(0x41, "-"), (0x46, "+"), (0x3F, " V2"), (0x40, " V3")], 0), &[Bag::Found(|r| folder(r, 0x2000AB0, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"AE2E")], 0x2001130, |rom, _| chips(rom, 0x25, 0x0B, 0xE7, &[(0x41, "-"), (0x46, "+"), (0x3F, " V2"), (0x40, " V3")], 0), &[Bag::Found(|r| folder(r, 0x2000AB0, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"A3XP")], 0x20018A0, |rom, _| chips(rom, 0x0B, 0x25, 0xE7, &[(0x3F, "-"), (0x43, "+"), (0x58, " V2"), (0x59, " V3"), (0x5A, " V4"), (0x5B, " V5")], 64), &[Bag::Found(|r| folder(r, 0x2001414, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"A3XE")], 0x20018A0, |rom, _| chips(rom, 0x0B, 0x25, 0xE7, &[(0x3F, "-"), (0x43, "+"), (0x58, " V2"), (0x59, " V3"), (0x5A, " V4"), (0x5B, " V5")], 64), &[Bag::Found(|r| folder(r, 0x2001414, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"A6BP")], 0x20018A0, |rom, _| chips(rom, 0x0B, 0x25, 0xE7, &[(0x3F, "-"), (0x43, "+"), (0x58, " V2"), (0x59, " V3"), (0x5A, " V4"), (0x5B, " V5")], 64), &[Bag::Found(|r| folder(r, 0x2001414, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"A6BE")], 0x20018A0, |rom, _| chips(rom, 0x0B, 0x25, 0xE7, &[(0x3F, "-"), (0x43, "+"), (0x58, " V2"), (0x59, " V3"), (0x5A, " V4"), (0x5B, " V5")], 64), &[Bag::Found(|r| folder(r, 0x2001414, 4, 0xFFFF))], None),
    battle(&[(0xAC, b"B4BP")], 0x20021CC, |rom, _| chips(rom, 0x0B, 0x26, 0xE5, &[(0x40, "-"), (0x46, "+")], 133), &[Bag::Found(|r| folder(r, 0x20026A8, 2, 0x1FF))], None),
    battle(&[(0xAC, b"B4BE")], 0x20021CC, |rom, _| chips(rom, 0x0B, 0x26, 0xE5, &[(0x40, "-"), (0x46, "+")], 133), &[Bag::Found(|r| folder(r, 0x20026A8, 2, 0x1FF))], None),
    battle(&[(0xAC, b"B4WP")], 0x200221C, |rom, _| chips(rom, 0x0B, 0x26, 0xE5, &[(0x40, "-"), (0x46, "+")], 133), &[Bag::Found(|r| folder(r, 0x20026F8, 2, 0x1FF))], None),
    battle(&[(0xAC, b"B4WE")], 0x200221C, |rom, _| chips(rom, 0x0B, 0x26, 0xE5, &[(0x40, "-"), (0x46, "+")], 133), &[Bag::Found(|r| folder(r, 0x20026F8, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BRKP")], 0x20052E6, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x93, "-"), (0x99, "+"), (0x9E, " SP"), (0x9F, " DS")], 168), &[Bag::Found(|r| folder(r, 0x2002DF4, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BRKE")], 0x20052E6, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x93, "-"), (0x99, "+"), (0x9E, " SP"), (0x9F, " DS")], 168), &[Bag::Found(|r| folder(r, 0x2002DF4, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BRBP")], 0x20052E6, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x93, "-"), (0x99, "+"), (0x9E, " SP"), (0x9F, " DS")], 168), &[Bag::Found(|r| folder(r, 0x2002DF4, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BRBE")], 0x20052E6, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x93, "-"), (0x99, "+"), (0x9E, " SP"), (0x9F, " DS")], 168), &[Bag::Found(|r| folder(r, 0x2002DF4, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BR6P")], 0x200480A, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x98, "-"), (0x9E, "+"), (0x42, " EX"), (0x43, " SP")], 168), &[Bag::Found(|r| folder(r, 0x2002178, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BR6E")], 0x200480A, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x98, "-"), (0x9E, "+"), (0x42, " EX"), (0x43, " SP")], 168), &[Bag::Found(|r| folder(r, 0x2002178, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BR5P")], 0x200480A, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x98, "-"), (0x9E, "+"), (0x42, " EX"), (0x43, " SP")], 168), &[Bag::Found(|r| folder(r, 0x2002178, 2, 0x1FF))], None),
    battle(&[(0xAC, b"BR5E")], 0x200480A, |rom, _| chips(rom, 0x0B, 0x26, 0xE6, &[(0x98, "-"), (0x9E, "+"), (0x42, " EX"), (0x43, " SP")], 168), &[Bag::Found(|r| folder(r, 0x2002178, 2, 0x1FF))], None),
    Sheet {
        system: "gba", mark: &[(0xA0, b"ONITAC1EU")], letters: Letters { runs: &[], odd: &[] }, tales: None, own: &[], money: None,
        names: Names::Told(oni_names, 0, &[0]),
        // Tout le monde est écrit dès le début : on montre Onimaru, puis ceux qui ont combattu.
        team: Some(Team {
            at: 0x2000278, step: 0x44, seats: 22, who: Who::Seen(|r, at| r(at) == 1 || word(r, at + 2) > 0),
            called: Called::Fixed(None, &["Onimaru", "Oboro", "Ageha", "Magoichi", "Kaidomaru", "Mitsuhide", "Kotaro", "Ekei", "Tsubame", "Hikoichi", "Bomaru", "Hanpeita", "Saizo", "Sandayu", "Okuni", "Yoichi", "Kabuki", "Kotetsu", "Sakura", "Shura", "Sanjuro", "Onikko"]),
            level: 1, hp: (6, 0xA), mp: Some((8, 0xC)), worn: &[("Arme", 0x24), ("Armure", 0x26), ("Accessoire", 0x28), ("Accessoire", 0x2A)], wide: true, ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"YGGDRA UNION")], letters: Letters { runs: &[], odd: &[] }, names: Names::Told(|_, _| Vec::new(), 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x2017D24, step: 0x28, seats: 12, who: Who::Seen(|r, at| r(at + 7) & 0x80 != 0),
            called: Called::Fixed(None, &["Milanor", "Yggdra", "Durant", "Nietzsche", "Roswell", "Rosary", "Russell", "Cruz", "Elena", "Kylier", "Gordon", "Flunky"]), level: 6, hp: (0xC, 0xE), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"PHANTASY STAAYCP")],
        letters: Letters { runs: &[(b'A', 'A', 26)], odd: &[(b'.', "."), (b' ', " ")] }, names: Names::Even(0x77A113, 8, 8),
        tales: None, own: &[], money: Some((0x2014C80, 2)),
        team: Some(Team {
            at: 0x2014BA0, step: 0x10, seats: 4, called: Called::Fixed(None, &["Alis", "Myau", "Odin", "Noah"]),
            level: 5, tiny: true, low: true, hp: (1, 6), mp: Some((2, 7)), worn: &[("Arme", 0xA), ("Tenue", 0xB), ("Bouclier", 0xC)], ..TEAM
        }),
        bags: &[Bag::Each(0x2014C60, 32, 0)],
        shelves: &[(1, "Armes", Sword), (16, "Tenues", Shield), (25, "Boucliers", Shield), (33, "Objets", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"MAZESOFFATE\0BFQE")], letters: ASCII, tales: None, own: &[], money: Some((0x2007240, 4)),
        names: Names::Told(mazes_names, 0x3002C64, &[0, 1, 2, 3, 4]),
        team: Some(Team { at: 0x200756E, called: Called::Until(0, 16, 0), level: 0x16, hp: (0x17, 0x19), tiny: true, mp: Some((0x18, 0x1A)), low: true, kit: Some(mazes_kit), ..TEAM }),
        bags: &[Bag::Found(|r| (0..60).map(|i| 0x2007244 + i * 4).map(|a| (word(r, a + 2), word(r, a) as u32)).filter(|v| v.0 > 0 && v.1 > 0).collect())], shelves: &[(0, "Objets", Flask)],
    },
    Sheet {
        // Boktai : les noms ne sont que dans les phrases « Got [GREEN APPLE]! ».
        system: "gba", mark: &[(0xA0, b"BOKTAI\0\0\0\0\0\0U3IP")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| rom.get(0xE32262..0xE326E0).unwrap_or(&[]).split(|b| *b == b'[').skip(1).map(|b| {
            let name: String = b.iter().take_while(|c| **c != b']').map(|c| *c as char).collect();
            match name.strip_prefix("\\2") { Some(n) => format!("×2{n}"), _ => name.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).collect() }
        }).collect(), 0, &[0]),
        team: Some(Team { at: 0x203D828, called: Called::Until(0, 12, 0), level: NO_LEVEL, hp: (0x18, 0xD2), ..TEAM }),
        bags: &[Bag::Found(|r| (0..word(r, 0x203DC18).min(40) as u32).map(|i| (word(r, 0x203DC1A + i * 2), word(r, 0x203DC6E + i * 2) as u32)).filter(|v| v.0 < 34).map(|v| (v.0, v.1.max(1))).collect())],
        shelves: &[(0, "Objets", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"TACTICSOGRE\0ATOE")], letters: Letters { runs: &[(0, 'A', 26), (26, 'a', 26)], odd: &[(0x89, " "), (0x46, "'"), (0x4C, "-")] },
        names: Names::Told(lodis_names, 0, &[0]), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x2000060, step: 0x68, seats: 32, called: Called::Until(0, 16, 0xFF), level: 0x22, hp: (0x10, 0x12), mp: Some((0x14, 0x16)),
            worn: &[("Équipement", 0x30), ("Équipement", 0x31), ("Équipement", 0x32), ("Équipement", 0x33)], ..TEAM
        }),
        bags: &[Bag::Found(|r| (0..28).map(|i| 0x2001118 + i * 4).map(|a| (r(a) as usize, r(a + 1) as u32)).filter(|v| (1..193).contains(&v.0) && v.1 > 0).collect())],
        shelves: &[(1, "Armes", Sword), (82, "Boucliers", Shield), (91, "Armures", Shield), (124, "Coiffes", Shield), (136, "Accessoires", Star), (165, "Objets", Flask)],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"LUFIA\0\0\0\0\0\0\0AGDE")], letters: ASCII, tales: None, own: &[], money: Some((0x203D190, 4)),
        names: Names::Told(|rom, _| (0..440).map(|i| rom.get(0x6FDEE8 + i * 232..).map_or(String::new(), |b| b.iter().take(20).take_while(|c| c.is_ascii() && **c != 0).map(|c| *c as char).collect())).collect(), 0, &[0]),
        team: Some(Team {
            at: 0x203D198, step: 0xC8, seats: 5, who: Who::Listed(0x203BCA0, 4, 1), called: Called::Until(0, 12, 0), level: 0x12, hp: (0x14, 0x16), mp: Some((0x1A, 0x1C)), kit: Some(lore_kit), ..TEAM
        }),
        bags: &[Bag::Found(|r| (1..440).filter_map(|i| { let n = r(0x203E110 + i * 4); (n & 1 != 0 && n > 1).then_some((i as usize, n as u32 >> 1)) }).collect())],
        shelves: &[(1, "Armes", Sword), (108, "Armures", Shield), (179, "Boucliers", Shield), (226, "Casques", Shield), (274, "Accessoires", Star), (308, "Objets", Flask)],
    },
    ROBOPON,
    Sheet { mark: &[(0xA0, b"ROBOPON2RINGARPE")], ..ROBOPON },
    ranch(&[(0xA0, b"MONSRANCHERAAMFE")], 0x2002388, 0x3C, |r, at| rancher(r, at + 0x3C), Some((0x3000E30, 4))),
    ranch(&[(0xA0, b"MONSTERRANC2A2QE")], 0x2006D48, 0x68, |r, at| rancher(r, at + 0x68), None),
    Sheet {
        // CIMA : chacun porte cinq objets sous la main et seize dans son sac ; qui n'est pas là n'a pas de place sur la carte.
        system: "gba", mark: &[(0xA0, b"CIMATHEENEMYBCME")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| rom.windows(18).skip(0xC3000).take(0x2000).position(|w| w == b"DUMMY\0Poison Block").map_or(vec![], |at| {
            rom[0xC3000 + at..].split(|b| *b == 0).take(28).map(|t| t.iter().map(|c| *c as char).collect()).collect()
        }), 0, &[0]),
        team: Some(Team {
            at: 0x2012A28, step: 0xDC, seats: 15, who: Who::Seen(|r, at| word(r, at + 0x24) != 0),
            called: Called::Fixed(None, &["Ark", "Ivy", "Vanrose", "Shelley", "Jean", "Eberle", "Halley", "Emmy", "Philis", "Telmia", "Doug", "Ileyda", "Rick", "Diana", "Yurald"]),
            level: NO_LEVEL, hp: (0x30, 0x31), tiny: true, ..TEAM
        }),
        bags: &[Bag::Found(|r| (0..15).map(|i| 0x2012A28 + i * 0xDC).filter(|at| word(r, at + 0x24) != 0).flat_map(|at| (0..21).map(move |k| r(at + 0xE + k) as usize)).filter(|v| (1..28).contains(v)).fold(vec![], |mut all: Vec<(usize, u32)>, v| {
            match all.iter_mut().find(|h| h.0 == v) { Some(h) => h.1 += 1, None => all.push((v, 1)) }
            all
        }))],
        shelves: &[(1, "Protections", Shield), (11, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"Wizardry 5")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| (0..135).map(|i| {
            let Some(p) = rom.get(0x1BB73 + i * 38..0x1BB75 + i * 38) else { return String::new() };
            let text = rom.get(0x18000 + (u16::from_le_bytes([p[0], p[1]]) as usize & 0x7FFF)..).unwrap_or(&[]);
            text.iter().take(20).take_while(|c| **c != 0).map(|c| match *c { 0xA0 => " OF ".into(), 0xA2 => "POTION".into(), 0xA3 => "SCROLL".into(), 0x81 => "HEART".into(), c if c < 0x80 => (c as char).to_string(), _ => String::new() }).collect()
        }).collect(), 0, &[0]),
        team: Some(Team { at: 0x7E1000, step: 0x80, seats: 6, called: Called::Inside(2, 8), level: 0x21, hp: (0x1D, 0x1F), kit: Some(llylgamyn), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"MIGHT AND MAGIC II ")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| std::iter::once(String::new()).chain(rom.windows(23).skip(0x52000).take(0x800).position(|w| w == b"Small Club\0Small Knife\0").map_or(vec![], |at| listed(rom, 0x52000 + at, 214))).collect(), 0, &[0]),
        team: Some(Team { at: 0x7FE000, step: 0x88, seats: 8, called: Called::Until(0, 12, 0), level: 0x25, hp: (0x62, 0x78), mp: Some((0x5C, 0x5E)), kit: Some(cron), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"MIGHT AND MAGIC III")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| std::iter::once(String::new()).chain(rom.windows(23).skip(0xE1000).take(0x800).position(|w| w == b"long sword\0short sword\0").map_or(vec![], |at| listed(rom, 0xE1000 + at, 110))).collect(), 0, &[0]),
        team: Some(Team { at: 0x7F82B4, step: 0x10A, seats: 30, who: Who::Counted(0x7E1A03, 0x7E1A05), called: Called::Until(0, 12, 0), level: 0x22, hp: (0x93, 0x93), kit: Some(isles), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"LAGOON")],
        letters: Letters { runs: &[(0x5D, 'a', 26), (b'A', 'A', 26)], odd: &[(0xFE, " "), (0x5C, "'")] },
        names: Names::Row(0x2031B, 0xFF), tales: None, own: &[], money: Some((0x7E0528, 2)),
        team: Some(Team {
            at: 0x7E0000, tiny: true, low: true, called: Called::Fixed(None, &["Nasir"]), level: 0x52C, hp: (0xD8, 0x520), mp: Some((0x51C, 0x522)),
            kit: Some(|r, _| ["Épée", "Armure", "Bouclier", "Anneau"].iter().enumerate().map(|(k, w)| (*w, k * 5 + r(0x7E0530 + k as u32) as usize, k)).filter(|t| t.1 > t.2 * 5).map(|t| (t.0, t.1 - 1, String::new())).collect()), ..TEAM
        }),
        bags: &[Bag::Found(|r| {
            let has = |at: u32, i: u32| r(at + i / 8) & (0x80 >> (i % 8)) != 0;
            (1..29).filter(|i| has(0x7E04D0, *i)).map(|i| (i as usize - 1, 1)).chain((0..25).filter(|i| has(0x7E04D4, *i)).map(|i| (i as usize + 29, 1))).collect()
        })],
        shelves: &[(0, "Équipement", Sword), (20, "Bâtons", Sword), (24, "Cristaux", Ring), (29, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"Brandish"), (0x153CF, b"Short Sword\0Rapier")], letters: ASCII,
        names: Names::Row(0x153CF, 0), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E0589, called: Called::Fixed(None, &["Varik"]), level: 0xC, tiny: true, low: true, hp: (0, 1), mp: Some((2, 3)),
            kit: Some(|r, at| {
                let worn = [(2, "Arme"), (1, "Armure"), (0, "Bouclier")].into_iter().map(|(k, w)| (w, r(0x7EDDC2 + k * 2) as usize, String::new())).filter(|t| t.1 != 0xFF);
                worn.chain([("Force", 6), ("Intelligence", 8), ("Résistance", 10)].map(|(w, k)| (w, 0, r(at + k).to_string()))).collect()
            }), ..TEAM
        }),
        // Les trois coffres magiques ne s'ouvrent qu'une fois trouvés.
        bags: &[Bag::Found(|r| {
            let row = |at: u32| (0..12).map(move |k| at + k * 2).filter(|a| r(*a) != 0xFF).map(|a| (r(a) as usize, if r(a + 1) == 0x7F { 1 } else { r(a + 1) as u32 })).collect::<Vec<_>>();
            let mut all = row(0x7EDDC8);
            for k in 0..3 { if all.iter().any(|t| t.0 == 53 + k) { all.extend(row(0x7EDDE0 + k as u32 * 24)) } }
            all
        })],
        shelves: &[(0, "Armes", Sword), (9, "Armures", Shield), (18, "Boucliers", Shield), (27, "Objets", Flask), (33, "Magies", Ring), (42, "Anneaux", Ring), (47, "Objets", Flask), (56, "Clés", Key)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"DRAKKHEN")], letters: Letters { runs: &[(0x50, 'A', 26)], odd: &[] },
        names: Names::Row(0, 0), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7EA000, step: 0x100, seats: 4, called: Called::Inside(0, 8), level: 0x2C, tiny: true, low: true, hp: (0x28, 0x29), mp: Some((0x2A, 0x2B)),
            kit: Some(|r, at| vec![("Jades", 0, [0x1B, 0x1C, 0x1D].iter().enumerate().map(|(k, b)| (r(at + b) as u32) << (k * 8)).sum::<u32>().to_string())]), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"Ogre Battle USA"), (0x3BED6, b"SONIC\x95")], letters: ASCII, tales: None, own: &[], money: Some((0x7E1578, 3)),
        names: Names::Told(|rom, _| {
            let list = |at: usize, n: usize| rom.get(at..).unwrap_or(&[]).split(|b| *b == 0).take(n).map(zeteginea).collect::<Vec<_>>();
            std::iter::once(String::new()).chain(list(0x3BED6, 200)).chain(list(0x8bb29, 110)).collect()
        }, 0, &[0]),
        team: Some(Team {
            at: 0x7E085A, step: 1, seats: 100, called: Called::Aimed(0x88000, 0x8000, |r, at| {
                let p = 0x7E0C7E + (at - 0x7E085A) * 2;
                let to = u16::from_le_bytes([r(p), r(p + 1)]) as u32;
                if to < 0x8000 { 0x7E0000 + to } else { ROM + to - 0x8000 }
            }),
            grown: Some(|r, at| {
                let i = at - 0x7E085A;
                let two = |a: u32| u16::from_le_bytes([r(a + i * 2), r(a + i * 2 + 1)]);
                (r(0x7EF148 + i), two(0x7E0ADA), two(0x7E099A))
            }),
            kit: Some(|r, at| {
                let i = at - 0x7E085A;
                let item = r(0x7EF5BC + i) as usize;
                [("Classe", 200 + r(at) as usize, String::new())].into_iter().chain((item != 0).then(|| ("Objet", item, String::new())))
                    .chain([("Force", 0x7EF24C), ("Agilité", 0x7EF2EC), ("Intelligence", 0x7EF38C), ("Charisme", 0x7EF42C), ("Alignement", 0x7E0C1A), ("Chance", 0x7EF490)].map(|(w, a)| (w, 0, r(a + i).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Pairs(0x7E157E, 63)],
        shelves: &[(0, "Objets", Flask), (1, "Armes", Sword), (50, "Objets", Flask), (72, "Armures", Shield), (83, "Casques", Shield), (91, "Armes", Sword), (93, "Boucliers", Shield), (100, "Trésors", Ring), (155, "Objets", Flask), (188, "Trésors", Ring)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"ININDO"), (0x1DBBF, b"Sword\0")], letters: ASCII,
        names: Names::Even(0x1DBBF, 17, 12), tales: None, own: &[], money: Some((0x7EF01B, 2)),
        team: Some(Team {
            at: 0x7EF0B6, step: 32, seats: 64, who: Who::Listed(0x7EF01E, 3, 0), level: 10, hp: (0, 2), mp: Some((4, 6)),
            called: Called::Aimed(0x1400C, 0x400, |_, at| if at == 0x7EF0B6 { 0x7EF0A9 } else { ROM + (at - 0x7EF0B6) / 2 }),
            worn: &[("Arme", 0x17), ("Casque", 0x15), ("Tenue", 0x16), ("Jet", 0x18), ("Accessoire", 0x19)], bare: 0xFF, ..TEAM
        }),
        bags: &[Bag::Each(0x7EF027, 40, 0xFF)],
        shelves: &[(0, "Armes", Sword), (20, "Casques", Shield), (30, "Tenues", Shield), (50, "Armes", Sword), (60, "Accessoires", Ring), (71, "Armes", Sword), (81, "Tenues", Shield), (95, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"ULTIMA 6")],
        letters: Letters { runs: &[(0x21, 'A', 26), (0x41, 'a', 26), (0x10, '0', 10)], odd: &[(0x5F, " ")] },
        names: Names::Row(0, 0), tales: None, own: &[], money: Some((0x7E014B, 2)),
        team: Some(Team {
            at: 0x7E8400, step: 2, seats: 255, who: Who::Listed(0x7E0137, 14, 0),
            called: Called::Aimed(0xC37A, 0x900, |_, at| match (at - 0x7E8400) / 2 { 1 => 0x7E0160, i => NTH + i.max(2) - 2 }),
            grown: Some(|r, at| (r(at + 0xA00) & 15, r(at + 0x201) as u16, r(at + 0x600) as u16)), mana: Some(|r, at| (r(at + 0x601) as u16, r(at + 0x800) as u16)),
            kit: Some(|r, at| [("Force", 0), ("Dextérité", 1), ("Intelligence", 0x200)].map(|(w, o)| (w, 0, r(at + o).to_string())).to_vec()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"SHADOWRUN")], letters: ASCII, names: Names::Row(0, 0), tales: None, own: &[], money: Some((0x7E3C0D, 3)),
        team: Some(Team {
            at: 0x7E33DE, called: Called::Fixed(None, &["Jake"]), level: NO_LEVEL, tiny: true, hp: (0, 0x822),
            kit: Some(|r, _| vec![("Karma", 0, r(0x7E3C11).to_string())]), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gb", mark: &[(0x14749, b"\x95\x98\x97\x90\xFF\xFF\x32")],
        letters: Letters {
            runs: &[(0x8A, 'A', 26), (0xA4, 'a', 26), (0x80, '0', 10)],
            odd: &[(0xFF, " "), (0xF0, "."), (0xF2, "-"), (0x40, "H"), (0x41, "P"), (0xE8, "\u{1}Armor "), (0xE9, "\u{1}Shield "), (0xEA, "\u{1}Glove "), (0xEB, "\u{1}Shoes "), (0xEC, "\u{1}Sword "), (0xED, "\u{1}Helm "), (0xEF, "\u{1}Book ")],
        },
        names: Names::Even(0x14640, 8, 7), tales: None, own: &[], money: None,
        team: Some(Team { at: 0xCC00, step: 0x1F, seats: 4, called: Called::Inside(1, 4), level: NO_LEVEL, hp: (6, 8), kit: Some(saga2), ..TEAM }),
        bags: &[Bag::Found(|r| (0..8).map(|k| (r(0xCC7C + k * 2) as usize, 1)).filter(|t| t.0 != 0xFF).collect())],
        shelves: &[(0, "Objets", Flask), (0x21, "Armes", Sword), (0x4B, "Équipements", Shield), (0x67, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x10112, b"BROKEN ITEM"), (0x10152, b"LONG SWORD")], letters: Letters { odd: &[(0x1E, " OF ")], ..ASCII }, tales: None, own: &[], money: None,
        names: Names::Even(0x10112, 0x40, 15),
        team: Some(Team {
            at: 0x6000, step: 0x100, seats: 6, called: Called::Inside(2, 8), level: 0x24, hp: (0x20, 0x22),
            kit: Some(|r, at| (0..8).map(|k| r(at + 0x54 + k) as usize).filter(|v| *v != 0).map(|v| (sorted(v, PROVING), v, String::new())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x110B6, b"BROKEN ITEM\0LONG SWORD")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(diamond, 0, &[0]),
        team: Some(Team {
            at: 0x6400, step: 0x60, seats: 6, called: Called::Inside(2, 8), level: 0x22, big: true, hp: (0x1C, 0x1E),
            kit: Some(|r, at| (0..8).map(|k| r(at + 0x4B + k) as usize).filter(|v| *v != 0 && *v != 0xFF).map(|v| (sorted(v, PROVING), v, String::new())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gbc", mark: &[(0x134, b"LUFIA RETURBLFP")], letters: ASCII, tales: None, own: &[], money: Some((0x3D551, 3)),
        // Anglais et allemand alternent.
        names: Names::Told(|rom, _| rom.get(0x24000..).unwrap_or(&[]).split(|b| *b == 0).step_by(2).take(420).map(|t| t.iter().filter(|c| **c >= b' ' && **c < 0x7F).map(|c| *c as char).collect()).collect(), 0, &[0]),
        team: Some(Team {
            at: 0x3D562, step: 0xCE, seats: 12, who: Who::Listed(0x6D153, 9, 0), called: Called::Fixed(None, &["Wain", "Seena", "Dei", "Aima", "Melphis", "Randolph", "Deckard", "Mousse", "Yurist", "Ruby", "Isaac", "Milka"]),
            level: 0, hp: (0xA, 0x18), mp: Some((0xC, 0x1A)),
            kit: Some(|r, at| {
                let id = |o: u32| { let v = word(r, at + o) as usize; if v < 420 { v } else { v & 0xFF } };
                [("Arme", id(0x72)), ("Armure", id(0x75))].into_iter().filter(|t| t.1 != 0).map(|(w, v)| (w, v, String::new()))
                    .chain(["Attaque", "Défense", "Vitesse", "Magie"].into_iter().zip([0x1C, 0x1E, 0x20, 0x22]).map(|(w, o)| (w, 0, word(r, at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x2FBF5, b"\x13\x30\x36\x36\x34\x2D\xFF\x64")], letters: ASCII, tales: None, own: &[], money: Some((0x76, 3)),
        names: Names::Told(han, 0, &[0]),
        // La « vie » d'un général, ce sont ses soldats.
        team: Some(Team {
            at: 0x60A8, step: 1, seats: 12, called: Called::Among(|r, at| 64 + r(at) as usize), level: NO_LEVEL, kit: Some(liu_bei),
            grown: Some(|r, at| { let i = (at - 0x60A8) * 4; (0, word(r, 0x6160 + i) as u16, word(r, 0x60D0 + i) as u16) }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x13808, b"\xEC\xE1\xED\xF0\xFF\xFF\xFF\xFF\xF3\xF0")], tales: None, own: &[], money: None,
        letters: Letters { runs: &[(0xE1, 'A', 26)], odd: &[(0xA4, "."), (0xB0, " "), (0x8C, "'")] }, names: Names::Even(0x13800, 8, 8),
        team: Some(Team {
            at: 0x4A0, step: 0, seats: 1, called: Called::Fixed(None, &["Maria"]), level: 0, tiny: true, hp: (1, 1),
            kit: Some(|r, at| vec![("Rêve", 0, ((r(at + 2) as u32) << 8 | r(at + 3) as u32).to_string())]), ..TEAM
        }),
        bags: &[Bag::Each(0x560, 16, 0)], shelves: &[(1, "Objets", Flask)],
    },
    Sheet {
        system: "gb", mark: &[(0x134, b"THE SWORD OFHOPE"), (0xF970, b"\xC7\xB8\xB5\xB1\xC4\xFF")], tales: None, own: &[], money: None,
        letters: Letters { runs: &[(0xB1, 'A', 26)], odd: &[(0xFE, " ")] }, names: Names::Even(0xF800, 16, 16),
        team: Some(Team {
            at: 0xC500, step: 0, seats: 1, called: Called::Fixed(None, &["Theo"]), level: 0x222, tiny: true, low: true, hp: (0x223, 9), mp: Some((0x224, 10)),
            kit: Some(|r, at| vec![("Endurance", 0, r(at + 8).to_string()), ("Agilité", 0, r(at + 11).to_string())]), ..TEAM
        }),
        bags: &[Bag::Found(|r| [(0xC503, 23), (0xC504, 25), (0xC505, 24)].into_iter().map(|(a, i)| (i, r(a) as u32)).filter(|t| t.1 != 0).collect())],
        shelves: &[(0, "Objets", Flask)],
    },
    Sheet {
        system: "gb", mark: &[(0x134, b"SWORD OF HOPE 2"), (0xAD0B, b"\xBB\xBE\xB9\xB6\xB5")], letters: ASCII, tales: None, own: &[], money: Some((0xD8F8, 2)),
        names: Names::Told(theo, 0, &[0]),
        team: Some(Team {
            at: 0xC870, step: 0x30, seats: 5, who: Who::Seen(|r, at| at == 0xC870 || word(r, at + 2) != 0), called: Called::Fixed(None, &["Theo", "Mute", "Nina", "Bogi", "Layl"]),
            level: NO_LEVEL, hp: (2, 0), mp: Some((6, 4)),
            kit: Some(|r, at| {
                let gear = 0xD888 + (at - 0xC870) / 12;
                ["Arme", "Armure", "Bouclier"].into_iter().zip(0..).map(|(w, k)| (w, r(gear + k) as usize)).filter(|t| t.1 >= 0x80).map(|(w, v)| (w, v - 0x80, String::new()))
                    .chain(["Force", "Agilité", "Défense"].into_iter().zip([8, 10, 12]).map(|(w, o)| (w, 0, word(r, at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Found(|r| (0..26).map(|k| (if k < 10 { 96 + k } else { 101 + k }, r(0xD870 + k as u32) as u32)).filter(|t| t.0 < 128 && t.1 != 0 && t.1 < 100).take(20).collect())],
        shelves: &[(0, "Armes", Sword), (32, "Armures", Shield), (64, "Boucliers", Shield), (96, "Objets", Flask)],
    },
    Sheet {
        system: "gg", mark: &[(0x5C07A, b"Ring one\x01Ring two\x01")], letters: ASCII, tales: None, own: &[], money: Some((0xDB78, 2)),
        names: Names::Late(0x5C07A, 1),
        // Le génie n'a pas de niveau : sa magie prend la place.
        team: Some(Team {
            at: 0xDA5A, step: 0x10, seats: 4, who: Who::Flagged(0xDB77), called: Called::Fixed(None, &["Prince", "Genie", "Saleem", "Agmar"]), level: NO_LEVEL,
            grown: Some(|r, at| (if at == 0xDA6A { 0 } else { r(at + 12) }, word(r, at + 5) as u16, word(r, at + 7) as u16)),
            mana: Some(|r, at| if at == 0xDA6A { (word(r, at + 12) as u16, word(r, at + 14) as u16) } else { (0, 0) }),
            kit: Some(|r, at| {
                let gear = (9..12).map(|o| r(at + o) as usize).filter(|v| *v != 0 && at != 0xDA6A);
                gear.map(|v| (sorted(v, &[(0, "Objet"), (14, "Arme"), (27, "Armure"), (36, "Coiffe")]), v, String::new()))
                    .chain(["Force", "Vitesse", "Endurance", "Volonté"].into_iter().zip(0..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Pairs(0xDB7E, 24)],
        shelves: &[(1, "Objets", Flask), (14, "Armes", Sword), (27, "Armures", Shield), (36, "Coiffes", Shield), (42, "Objets", Star)],
    },
    Sheet {
        system: "sms", mark: &[(0x40547, b"Hands\0Staff\0Dagger")], letters: ASCII, tales: None, own: &[], money: Some((0xC909, 2)),
        names: Names::Told(|rom, _| listed(rom, 0x40547, 24).into_iter().chain(listed(rom, 0x406C6, 8)).chain(["Torches", "Gems", "Keys", "Sextants"].map(String::from)).collect(), 0, &[0]),
        team: Some(Team {
            at: 0xC751, step: 0x1D, seats: 8, who: Who::Seen(|r, at| (at - 0xC751) / 0x1D < r(0xC957) as u32), called: Called::Until(13, 13, 0), level: NO_LEVEL,
            grown: Some(|r, at| { let max = word(r, at + 2) as u16; ((max / 100).clamp(1, 8) as u8, word(r, at) as u16, max) }), mana: Some(|r, at| (r(at + 9) as u16, r(at + 9) as u16)),
            kit: Some(|r, at| {
                [("Arme", r(at + 10) as usize), ("Armure", 16 + r(at + 11) as usize)].into_iter().map(|(w, v)| (w, v, String::new()))
                    .chain(["Force", "Dextérité", "Intelligence"].into_iter().zip(6..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Found(|r| {
            [(0xC920, 15, 1), (0xC918, 7, 17), (0xC92F, 8, 24), (0xC913, 4, 32)].into_iter().flat_map(|(at, n, first)| (0..n).map(move |k| (first + k as usize, at + k)))
                .map(|(i, a)| (i, r(a) as u32)).filter(|t| t.1 != 0 && t.1 < 100).collect()
        })],
        shelves: &[(0, "Armes", Sword), (16, "Armures", Shield), (24, "Réactifs", Flask), (32, "Objets", Star)],
    },
    Sheet {
        system: "sms", mark: &[(0x782, b"Ancient Ys Vanished Omen")], letters: ASCII, tales: None, own: &[], money: Some((0xC225, 2)),
        names: Names::Told(|_, _| YS.map(String::from).to_vec(), 0, &[0]),
        team: Some(Team {
            at: 0xC1A0, step: 0, seats: 1, called: Called::Fixed(None, &["Adol"]), level: 0, tiny: true, hp: (0x82, 0x8A),
            kit: Some(|r, at| vec![("Force", 0, r(at + 0x83).to_string()), ("Défense", 0, r(at + 0x84).to_string())]), ..TEAM
        }),
        bags: &[Bag::Found(|r| [(0xC1A4, 5, 0), (0xC1AA, 5, 5), (0xC1B0, 5, 10), (0xC1B6, 6, 15), (0xC1BD, 5, 21)].into_iter()
            .flat_map(|(at, n, first)| (0..n).map(move |k| (first + k as usize, at + k))).filter(|t| r(t.1) == 1).map(|t| (t.0, 1)).collect())],
        shelves: &[(0, "Épées", Sword), (5, "Boucliers", Shield), (10, "Armures", Shield), (15, "Objets", Flask), (21, "Anneaux", Ring)],
    },
    Sheet {
        system: "nes", mark: &[(0x1050C, b"Staff of\r Magius\xFF")], letters: ASCII, tales: None, own: &[], money: None,
        names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0xB8, step: 1, seats: 8, called: Called::Fixed(None, &["Tanis", "Caramon", "Raistlin", "Sturm", "Goldmoon", "Riverwind", "Tasslehoff", "Flint"]), level: NO_LEVEL,
            grown: Some(|r, at| { let max = [35, 36, 8, 29, 19, 34, 15, 42][(at - 0xB8) as usize & 7]; (0, (r(at) as u16).min(max), max) }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gb", mark: &[(0x134, b"MYSTIC QUEST"), (0x9E65, b"\xA9\xCF\xC2\xBE")], letters: Letters { runs: &[(0xBA, 'A', 26), (0xD4, 'a', 26)], odd: &[] }, tales: None, own: &[], money: Some((0xD7BE, 2)),
        names: Names::Told(mana_fr, 0, &[0]),
        team: Some(Team {
            at: 0xD7B2, step: 0, seats: 1, called: Called::Beside(0xD79D, 0, 4), level: 8, hp: (0, 2), mp: Some((4, 6)),
            kit: Some(|r, at| {
                [("Arme", 0xD6E9), ("Casque", 0xD6EA), ("Armure", 0xD6EC), ("Bouclier", 0xD6EE)].into_iter().map(|(w, a)| (w, (r(a) & 0x7F) as usize)).filter(|t| t.1 != 0).map(|(w, v)| (w, v + 57, String::new()))
                    .chain(["Endurance", "Force", "Sagesse", "Volonté"].into_iter().zip(15..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Found(|r| (0..16).map(|k| (0xD6C5 + k, 0)).chain((0..12).map(|k| (0xD6DD + k, 57))).map(|(a, first)| ((r(a) & 0x7F) as usize, first)).filter(|t| t.0 != 0).map(|(v, first)| (v + first, 1)).collect())],
        shelves: &[(1, "Objets", Flask), (58, "Armes", Sword), (74, "Armures", Shield), (85, "Boucliers", Shield), (96, "Casques", Shield)],
    },
    Sheet {
        system: "nes", mark: &[(0x28E81, b"Sword of Wind\0Sword of Fire\0")], letters: ASCII, tales: None, own: &[], money: Some((0x702, 2)), names: Names::Row(0x28E81, 0),
        team: Some(Team {
            at: 0x3C0, step: 0, seats: 1, called: Called::Fixed(None, &["Simea"]), level: 0x61, tiny: true, low: true, hp: (1, 0), mp: Some((0x348, 0x349)),
            kit: Some(|r, _| [("Attaque", 0x3E1), ("Défense", 0x401)].into_iter().map(|(w, a)| (w, 0, r(a).to_string())).collect()), ..TEAM
        }),
        bags: &[Bag::Each(0x6430, 0x30, 0xFF)],
        shelves: &[(0, "Épées", Sword), (5, "Bracelets", Ring), (13, "Boucliers", Shield), (21, "Armures", Shield), (29, "Objets", Flask), (64, "Magies", Star)],
    },
    Sheet {
        system: "nes", mark: &[(0x33B01, b"\x8D\x8A\x90\x90\x8E\x9B\0\0\0\xFD")], letters: Letters { runs: &[(0x8A, 'A', 26)], odd: &[] }, tales: None, own: &[], money: None,
        names: Names::Told(|rom, _| std::iter::once(String::new()).chain([(0x33B01, 15), (0x33B97, 7)].into_iter().flat_map(|(at, n)| (0..n).map(move |i| at + i * 10)).map(|at| {
            let t: String = rom.get(at..at + 9).unwrap_or(&[]).iter().map(|c| match c { 0x8A..=0xA3 => (c - 0x8A + b'A') as char, 4 => '\'', _ => ' ' }).collect();
            t.trim().to_string()
        })).collect(), 0, &[0]),
        team: Some(Team {
            at: 0x7200, step: 0x40, seats: 4, called: Called::Inside(0, 5), level: 0x33, mana: Some(|r, at| (r(at + 0x2F) as u16, r(at + 0x38).max(r(at + 0x2F)) as u16)),
            grown: Some(|r, at| { let hp = word(r, at + 0x2D) as u16; (r(at + 0x33), hp, hp.max(word(r, at + 0x36) as u16)) }),
            kit: Some(|r, at| {
                ["Force", "Dextérité", "Intelligence", "Sagesse"].into_iter().zip(7..).map(|(w, o)| (w, 0, r(at + o).to_string())).chain([("Or", 0, word(r, at + 0x30).to_string()), ("Nourriture", 0, word(r, at + 0x2B).to_string())])
                    .chain((0..22).filter(|k| r(at + 0xC + k) != 0).map(|k| (if k < 15 { "Arme" } else { "Armure" }, 1 + k as usize, match r(at + 0xC + k) { 1 => String::new(), n => format!(" x{n}") }))).collect()
            }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x66A84, b"Gwydion")], letters: ASCII, tales: None, own: &[], money: None, names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0x6334, step: 0x75, seats: 6, called: Called::Until(0, 8, 0), level: 0x14,
            grown: Some(|r, at| { let hp = r(0x6D68 + (at - 0x6334) / 0x75 * 0x16) as u16; (r(at + 0x14), hp, hp.max(r(at + 0x20) as u16)) }),
            kit: Some(|r, at| ["Force", "Intelligence", "Sagesse", "Dextérité", "Constitution", "Charisme"].into_iter().zip(8..).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Ultima IV range chaque mesure des huit héros dans sa propre liste ; on ne sait pas encore lesquels l'ont rejoint.
        system: "nes", mark: &[(0, b"\xA2\x04\xA5\x5F\x29\x0F\x05\x4B\xF0\x40\xBC\x00\x04\xC0")], letters: Letters { runs: &[(0x91, 'A', 26), (0xAB, 'a', 26)], odd: &[] }, tales: None, own: &[], money: None,
        names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0x6869, step: 0, seats: 1, called: Called::Beside(0x6802, 0, 5), level: 0, hp: (8, 24), mana: Some(|r, _| (r(0x6891) as u16, r(0x6899) as u16)),
            kit: Some(|r, _| [("Force", 0x68A1), ("Dextérité", 0x68A9), ("Intelligence", 0x68B1)].into_iter().map(|(w, a)| (w, 0, r(a).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gbc", mark: &[(0x134, b"HARRYPOTTER")], letters: ASCII, tales: None, own: &[], money: Some((0xCDFC, 2)), names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0xCDE1, step: 0, seats: 1, called: Called::Fixed(None, &["Harry"]), level: 0x1A, hp: (4, 0), mp: Some((6, 2)),
            kit: Some(|r, at| ["Force", "Défense", "Agilité", "Force magique", "Défense magique"].into_iter().zip([0xA, 0xC, 0xD, 0xB, 0xE]).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gbc", mark: &[(0x134, b"HPCOS")], letters: ASCII, tales: None, own: &[], money: Some((0xCE38, 2)), names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0xCDD2, step: 0, seats: 1, called: Called::Fixed(None, &["Harry"]), level: 0x65, hp: (4, 0), mp: Some((6, 2)),
            kit: Some(|r, at| ["Force", "Défense", "Agilité", "Force magique", "Défense magique"].into_iter().zip([0xA, 0xC, 0xD, 0xB, 0xE]).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gbc", mark: &[(0x134, b"SUN\0\0\0\0\0\0\0\0HREE"), (0xBB715, b"Sunny\0")], letters: ASCII, tales: None, own: &[], money: Some((0xC98A, 2)), names: Names::Told(|_, _| vec![], 0, &[0]),
        team: Some(Team {
            at: 0xC9B9, step: 0x24, seats: 4, called: Called::Until(1, 7, 0), level: 8, hp: (0xD, 0xF), mp: Some((0x11, 0x13)),
            kit: Some(|r, at| ["Attaque", "Défense", "Vitesse"].into_iter().zip([0x15, 0x18, 0x1A]).map(|(w, o)| (w, 0, word(r, at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x31B82, b"HAND DAGGER    \rLONG SWORD")], letters: ASCII, tales: None, own: &[], money: Some((0x392, 3)), names: Names::Even(0x31B82, 16, 14),
        team: Some(Team {
            at: 0x431, step: 0, seats: 1, called: Called::Fixed(None, &["Hero"]), level: NO_LEVEL, grown: Some(|r, _| (0, r(0x431) as u16, 80)), mana: Some(|r, _| (r(0x39A) as u16, 80)),
            kit: Some(|r, _| [("Arme", 0x3BD, 0), ("Armure", 0x3BE, 4), ("Bouclier", 0x3BF, 8), ("Magie", 0x3C0, 12)].into_iter().filter(|t| r(t.1) < 5).map(|(w, a, first)| (w, first + r(a) as usize, String::new())).collect()), ..TEAM
        }),
        bags: &[Bag::Found(|r| {
            let lists = [(0x3C2, 0x39D, 4, 0), (0x3C3, 0x3A1, 4, 4), (0x3C4, 0x3A5, 4, 8), (0x3C5, 0x3A9, 4, 12), (0x3C6, 0x3AD, 8, 17)];
            lists.into_iter().flat_map(|(n, at, most, first)| (0..r(n).min(most) as u32).map(move |i| (first + (r(at + i) & 0x1F) as usize, 1))).collect()
        })],
        shelves: &[(0, "Armes", Sword), (4, "Armures", Shield), (8, "Boucliers", Shield), (12, "Magies", Star), (17, "Objets", Flask)],
    },
    Sheet {
        // Might and Magic I : seize personnages à l'auberge, le premier est celui qu'on a créé.
        system: "nes", mark: &[(0x1CDD9, b"\x0C\x15\x1E\x0B\xFF\x0D\x0A\x10\x10\x0E\x1B\xFF")], letters: Letters { runs: &[(0, '0', 10), (10, 'A', 26), (36, 'a', 26)], odd: &[(0xFE, " ")] }, tales: None, own: &[], money: Some((0x6F29, 3)),
        names: Names::Late(0x1CDD9, 0xFF),
        team: Some(Team {
            at: 0x6F00, step: 0, seats: 1, called: Called::Beside(0x7F00, 0, 10), level: 0x13, hp: (0x23, 0x27),
            kit: Some(|r, at| {
                ["Intelligence", "Force", "Personnalité", "Endurance", "Vitesse", "Précision", "Chance"].into_iter().zip([6, 8, 0xA, 0xC, 0xE, 0x10, 0x12]).map(|(w, o)| (w, 0, r(at + o).to_string()))
                    .chain((0x31..0x37).map(|o| ("Équipement", r(at + o) as usize, String::new())).filter(|t| t.1 != 0)).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Each(0x6F37, 6, 0)], shelves: &[(1, "Objets", Flask)],
    },
    Sheet {
        system: "nes", mark: &[(0x3CCC9, b"\xDE\xCB\xE5\0")], letters: KANA_3, tales: None, own: &[], money: Some((0x601C, 3)), names: Names::Row(0x3CBD8, 0),
        team: Some(Team {
            at: 0x6100, step: 0x40, seats: 4, called: Called::Inside(6, 6), level: 1, grown: Some(|r, at| (r(at + 1).saturating_add(1), word(r, at + 0xC) as u16, word(r, at + 0xE) as u16)),
            kit: Some(|r, at| {
                [("Casque", 0x100), ("Armure", 0x101), ("Bras", 0x102), ("Main droite", 0x103), ("Main gauche", 0x105)].into_iter().map(|(w, o)| (w, r(at + o) as usize, String::new())).filter(|t| t.1 != 0)
                    .chain(["Force", "Agilité", "Vitalité", "Intelligence", "Esprit"].into_iter().zip(0x12..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[Bag::Found(|r| (0x60C0..0x60E0).filter(|a| r(*a) != 0 && r(a + 32) != 0).map(|a| (r(a) as usize, r(a + 32) as u32)).collect())],
        shelves: &[(1, "Armes", Sword), (0x58, "Boucliers", Shield), (0x62, "Casques", Shield), (0x72, "Armures", Shield), (0x8B, "Accessoires", Ring), (0x98, "Objets clés", Key), (0xA6, "Objets", Flask), (0xC8, "Magies", Star)],
    },
    Sheet {
        system: "nes", mark: &[(0x2AABB, b"\xDE\xCB\xE5\0")], letters: KANA_2, tales: None, own: &[], money: Some((0x601C, 3)), names: Names::Row(0x2A920, 0),
        team: Some(Team {
            at: 0x6100, step: 0x40, seats: 4, called: Called::Inside(2, 6), level: NO_LEVEL, hp: (8, 0xA), mp: Some((0xC, 0xE)),
            kit: Some(palamecia), ..TEAM
        }),
        bags: &[Bag::Each(0x6060, 32, 0)],
        shelves: FF2_SHELVES,
    },
    Sheet {
        system: "nes", mark: &[(0x3DE95, b"\x50\x5A\x3C\xEF\x3B\x0F\xA9")], letters: ASCII, tales: None, own: &[], money: None, names: Names::Told(marth, 0, &[0]),
        team: Some(Team {
            at: 0x6A90, step: 0x1B, seats: 20, who: Who::Seen(|r, at| (1..=53).contains(&r(at))), called: Called::Among(|r, at| 92 + r(at) as usize), level: 2, tiny: true, hp: (3, 4),
            kit: Some(|r, at| {
                [("Classe", 145 + r(at + 1) as usize, String::new())].into_iter().chain((0..4).map(|k| (r(at + 0x13 + k), r(at + 0x17 + k))).filter(|t| (1..=92).contains(&t.0)).map(|(v, left)| ("Objet", v as usize, format!(" x{left}"))))
                    .chain(["Force", "Technique", "Maniement", "Vitesse", "Chance", "Défense", "Déplacement", "Résistance"].into_iter().zip([7, 8, 9, 0xA, 0xB, 0xC, 0xD, 0xF]).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x3DEFF, b"\x30\x5A\x52\xEF\x3D\x59\x35\xEF")], letters: ASCII, tales: None, own: &[], money: None, names: Names::Told(alm, 0, &[0]),
        team: Some(Team {
            // La fiche ne garde que l'énergie maximale : celle du moment n'existe qu'en combat.
            at: 0x6AF8, step: 0xC, seats: 30, who: Who::Seen(|r, at| (1..=34).contains(&r(at))), called: Called::Among(|r, at| 58 + r(at) as usize), level: 2, tiny: true, hp: (3, 3),
            kit: Some(|r, at| {
                [("Classe", 92 + r(at + 1) as usize), ("Équipement", r(at + 0xB) as usize)].into_iter().filter(|t| !matches!(t.1, 0 | 1 | 92)).map(|(w, v)| (w, v, String::new()))
                    .chain(["Force", "Technique", "Vitesse", "Chance", "Défense", "Résistance"].into_iter().zip(5..).map(|(w, o)| (w, 0, r(at + o).to_string()))).collect()
            }), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: FF12_MARK, letters: KANA_1, tales: None, own: &[], money: Some((0x601C, 3)), names: Names::Table(0x2B700, 0x20000, 0),
        team: Some(Team {
            at: 0x6100, step: 0x40, seats: 4, called: Called::Inside(2, 4), level: 0x26, raise: 1, hp: (0xA, 0xC), kit: Some(light), ..TEAM
        }),
        bags: &[Bag::Counts(0x6020, 28, 0)],
        shelves: &[(1, "Objets", Flask)],
    },
    Sheet {
        // Sweet Home range ses cinq héros par colonnes, et tous les nombres partent de zéro.
        system: "nes", mark: &[(0x33E44, b"\x01\x26\xFF\x32\x3E\x3F\xFF")], letters: KANA_SWEET, tales: None, own: &[], money: None, names: Names::Row(0x33E44, 0xFF),
        team: Some(Team {
            at: 0x6194, step: 1, seats: 5, who: Who::Seen(|r, at| (1..=5).contains(&r(at + 0xC1))), called: Called::Fixed(None, &["Kazuo", "Akiko", "Taguchi", "Asuka", "Emi"]),
            grown: Some(|r, at| (r(at + 0x14).saturating_add(1), split(r, at).wrapping_add(1), split(r, at + 10).wrapping_add(1))),
            mana: Some(|r, at| (split(r, at + 0x32).wrapping_add(1), split(r, at + 0x1E).wrapping_add(1))),
            kit: Some(|r, at| [("Outil", 0xC1), ("Objet", 0xC6), ("Objet", 0xCB), ("Arme", 0xD0)].into_iter().map(|(w, o)| (w, r(at + o) as usize, String::new())).filter(|t| (1..0x48).contains(&t.1)).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x3D1480, b"\xA6\xA9\x82\xAE\x50\x50\x50\x50")], letters: KANA_RS3, names: Names::Even(0x3D1478, 8, 8), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7EF000, step: 0x80, seats: 6, who: Who::Seen(|r, at| (1..=45).contains(&r(at + 1))), called: Called::Among(|r, at| r(at + 1) as usize), level: NO_LEVEL, hp: (0x14, 0x16),
            kit: Some(|r, at| ["Force", "Adresse", "Vitesse", "Constitution", "Intelligence", "Volonté", "Charisme", "Épée", "Hache", "Bâton", "Arc", "Poings"].into_iter().zip(0x1E..).filter(|(_, o)| r(at + o) != 0).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x2F7B92, b"\x55\x77\x5A\xFF\x5E\x47\x5A\x5D")], letters: KANA_TALES, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E14B3, 3)),
        team: Some(Team { at: 0x7E6ACC, step: 0x1000, seats: 1, called: Called::Beside(0x7E07D1, 8, 7), level: 0xC, hp: (4, 0), mp: Some((0xA, 6)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x31620, b"\x85\x7A\xA4\xA8\x8E\x00\x00\x00")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team {
            at: 0x7E0C00, step: 0x80, seats: 4, who: Who::Seen(|r, at| r(at) & 0x80 != 0), level: 5, hp: (8, 0xA), mp: Some((0xC, 0xD)), low: true,
            called: Called::Fixed(Some((0x39, 0xFF)), &["Sion", "Dune", "Surlent", "Riza", "Foxy", "Teal", "Ramylles", "Legin", "Soak", "Lolo"]), ..TEAM
        }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x9D1B3, b"\x49\x3F\x16\x48\xF7\x3B\x51\x47")], letters: KANA_ARK, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7EB120, 2)),
        team: Some(Team { at: 0x7EB000, step: 0, seats: 1, called: Called::Until(0x80, 8, 0xF7), level: NO_LEVEL, hp: (4, 6), mp: Some((8, 0xA)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x3B274, b"\x01\x00\x00\x00\x01\x00\x00\x46\x1E\x05\x1E\x1E")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0, step: 0, seats: 24, who: Who::Drawn(jugdral), called: Called::Fixed(None, JUGDRAL), level: 9,
            grown: Some(|r, at| (r(at + 9), r(at - 2) as u16, r(at) as u16)), kit: Some(|r, at| vec![("Argent", 0, word(r, at + 0xB).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x31A8E, b"\x02\x00\x03\x04\x02\x03\x03\x00\x00\x03\x55\x1E\x05\x19\x23\x19")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E07F2, 3)),
        team: Some(Team { at: 0x7E5298, step: 0x41, seats: 48, who: Who::Seen(|r, at| r(at) != 0), called: Called::Fixed(Some((0, 0x3F)), THRACIA), level: 7, hp: (9, 0xA), tiny: true, ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Les héros de chaque époque, tous rangés au même endroit dès le début.
        system: "snes", mark: &[(0xFFC0, b"LIVE A LIVE     ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E0D00, step: 0x40, seats: 8, called: Called::Fixed(None, &["Oersted", "Pogo", "Cube", "Shifu", "Sundown", "Masaru", "Akira", "Oboromaru"]), level: 6, hp: (8, 0xA), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Les autres fiches sont déjà remplies avant les rencontres : seul le héros est sûr.
        system: "snes", mark: &[(0x7FC0, b"DIGITAL DEVIL STORY  ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E0405, 3)),
        team: Some(Team { at: 0x7E1000, step: 0x60, seats: 1, called: Called::Fixed(None, &["Héros"]), level: 0xA, hp: (0x2E, 0x30), mp: Some((0x32, 0x34)),
            kit: Some(|r, at| ["Force", "Intelligence", "Magie", "Vitalité", "Vitesse", "Chance"].into_iter().zip((0x10..).step_by(2)).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"HERAKLES 3 ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E155E, 2)),
        team: Some(Team { at: 0x7E0850, step: 0x10, seats: 4, who: Who::Seen(|r, at| r(at) != 0), called: Called::Fixed(None, &["Héros", "Compagnon 2", "Compagnon 3", "Compagnon 4"]), level: 0, hp: (0x52, 2), mp: Some((0x54, 4)),
            kit: Some(|r, at| vec![("Force", 0, word(r, at + 6).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Treasure Hunter G : la fiche du premier héros ; celles des autres ne sont pas encore repérées.
        system: "snes", mark: &[(0x7FC0, b"\xC4\xDA\xBC\xDE\xAC\xB0\xCA\xDD\xC0\xB0G")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E1930, step: 0, seats: 1, called: Called::Fixed(None, &["Red"]), level: 0, hp: (0x11, 0x13), mp: Some((0x15, 0x16)), low: true,
            kit: Some(|r, at| vec![("Attaque", 0, word(r, at + 0x35).to_string()), ("Défense", 0, word(r, at + 0x37).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Heracles IV.
        system: "snes", mark: &[(0x7FC0, b"\xCD\xD7\xB8\xDA\xBD4 ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E1D20, step: 0, seats: 1, called: Called::Fixed(None, &["Héros"]), level: 0, hp: (1, 3), mp: Some((5, 7)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"DRAGONBALL ZALF")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x30010B8, step: 0x1C, seats: 6, who: Who::Seen(|r, at| r(at + 0x14) & 1 != 0), called: Called::Fixed(None, &["Gohan", "Piccolo", "Vegeta", "Trunks", "Goku", "Hercule"]), level: NO_LEVEL, hp: (0, 2), mp: Some((4, 6)),
            kit: Some(|r, at| vec![("Force", 0, r(at + 0xB).to_string()), ("Pouvoir", 0, r(at + 0xD).to_string()), ("Endurance", 0, r(at + 0xF).to_string()), ("Expérience", 0, word(r, at + 0x10).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"RIVERCRANSOMBDT")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x2000414, step: 0, seats: 1, called: Called::Fixed(None, &["Alex"]), level: NO_LEVEL, hp: (0xA, 0xC),
            kit: Some(|r, at| vec![("Volonté", 0, word(r, at + 8).to_string()), ("Argent", 0, format!("{} $", word(r, at + 0x40) / 100))]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"DBZBUUSFURY")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x300155C, 4)),
        team: Some(Team { at: 0x3001576, step: 0x68, seats: 10, who: Who::Seen(|r, at| r(at - 0x16) & 1 != 0), called: Called::Fixed(None, BUU), level: NO_LEVEL, hp: (0, 2), mp: Some((4, 6)), kit: Some(buu), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"BUUGTCOLLECT")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x3001560, 4)),
        team: Some(Team { at: 0x300157A, step: 0x68, seats: 10, who: Who::Seen(|r, at| r(at - 0x16) & 1 != 0), called: Called::Fixed(None, BUU), level: NO_LEVEL, hp: (0, 2), mp: Some((4, 6)), kit: Some(buu), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "gba", mark: &[(0xA0, b"HARVESTMOGBAA4NP")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x2004080, 4)),
        team: None,
        bags: &[], shelves: &[],
    },
    Sheet {
        // Radia Senki : les compagnons ont déjà leur fiche avant la rencontre, seul le héros est sûr.
        system: "nes", mark: &[(0x2665, b"\x05\x01\x8D\x91\x61\x4C\xDF\xA6\xAD\x91\x61\x85")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &["Herb", "Potion", "Purify", "Unstun", "Wakeup", "Revive", "Meat", "Tusk", "Bone"], money: Some((0x60D0, 2)),
        team: Some(Team { at: 0x6010, step: 0, seats: 1, called: Called::Fixed(None, &["Héros"]), level: 5, hp: (4, 3), tiny: true,
            kit: Some(|r, at| ["Attaque", "Défense", "Agilité", "Vitesse"].into_iter().zip(6..).map(|(w, o)| (w, 0, r(at + o).to_string())).collect()), ..TEAM }),
        bags: &[Bag::Counts(0x60D2, 9, OWN)], shelves: &[(OWN, "Objets", Flask)],
    },
    Sheet {
        // Dragon Ball Z III : énergie et ki ; leur maximum n'est pas repéré.
        system: "nes", mark: &[(0x1EEE, b"\x02\x4C\xF9\x94\x20\x11\x9B\x4C\x2D\x9B\xAD\x2A")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x302, step: 0x18, seats: 8, called: Called::Fixed(None, &["Goku", "Piccolo", "N° 3", "Gohan", "Krillin", "Yamcha", "Tenshinhan", "Chaozu"]), level: NO_LEVEL, hp: (0, 0), mp: Some((2, 2)), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"WANDERERS FROM YS    ")], letters: ASCII, names: Names::Told(|_, _| YS3.map(String::from).to_vec(), 0, &[0]), tales: None, own: &[], money: Some((0x7E1297, 2)),
        team: Some(Team { at: 0x7E1293, step: 0, seats: 1, called: Called::Fixed(None, &["Adol"]), level: 0, tiny: true, hp: (1, 2), kit: Some(|r, at| vec![("Force", 0, r(at + 10).to_string()), ("Défense", 0, r(at + 11).to_string()), ("Expérience", 0, word(r, at + 6).to_string())]), ..TEAM }),
        bags: &[Bag::Found(|r| (0..41).filter(|k| r(0x7E12A0 + *k as u32) != 0).map(|k| (k, 1)).collect())], shelves: &[(0, "Épées", Sword), (5, "Armures", Shield), (10, "Boucliers", Shield), (15, "Anneaux", Ring), (20, "Objets", Flask)],
    },
    Sheet {
        system: "snes", mark: &[(0x7FC0, b"E.V.O.               ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E00C5, step: 0, seats: 1, called: Called::Fixed(None, &["Créature"]), level: NO_LEVEL, grown: Some(|r, at| (0, decimal(r(at)) + decimal(r(at + 1)) * 100, decimal(r(at + 2)) + decimal(r(at + 3)) * 100)), kit: Some(eden), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // L'endurance tient lieu de vie.
        system: "snes", mark: &[(0x7FC0, b"HARVEST MOON         ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: None,
        team: Some(Team { at: 0x7E0917, step: 0, seats: 1, called: Called::Fixed(None, &["Fermier"]), level: NO_LEVEL, tiny: true, hp: (1, 0), kit: Some(farm), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        // Cent vingt-huit unités font un point de vie.
        system: "snes", mark: &[(0x7FC0, b"Spike McFang         ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E0A57, 2)),
        team: Some(Team { at: 0x7E4C20, step: 0, seats: 1, called: Called::Fixed(None, &["Spike"]), level: NO_LEVEL, grown: Some(|r, at| (0, (word(r, at + 0xC0) as u16).div_ceil(128), (word(r, at) as u16).div_ceil(128))), kit: Some(|r, _| vec![("Expérience", 0, word(r, 0x7E0A5B).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "snes", mark: &[(0xFFC0, b"GUN HAZARD           ")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x7E72F1, 2)),
        team: Some(Team { at: 0x7E0E24, step: 0, seats: 1, called: Called::Fixed(None, &["Robot"]), level: NO_LEVEL, hp: (0, 0x1A), ..TEAM }),
        bags: &[], shelves: &[],
    },
    overlord(&[(0x134, b"WIZARDRY1")], |r, at| locus_kit(r, at, PROVING)),
    overlord(&[(0x134, b"WIZARDRY2")], |r, at| locus_kit(r, at, LEGACY)),
    overlord(&[(0x134, b"WIZARDRY3")], |r, at| { let more = [PROVING, KNIGHT].concat(); locus_kit(r, at, &more) }),
    empire(&[(0x134, b"WIZARDRY EMAEWJ")], |r, at| empire_kit(r, at, EMPIRE1)),
    empire(&[(0x134, b"WIZARDRY E2BFTJ")], |r, at| empire_kit(r, at, EMPIRE2)),
    samael(&[(0x7FC0, b"DIGITAL DEVIL STORY 2")], |r, at| samael_kit(r, at + 0x19)),
    samael(&[(0x7FC0, b"DIGITAL DEVIL STORY X")], |r, at| samael_kit(r, at + 0x18)),
    Sheet {
        system: "nes", mark: &[(0x1000, b"\x7C\xBB\xC7\x98\xE6\x3F\xE7\x19\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x35E, 2)),
        team: Some(Team { at: 0x358, step: 0, seats: 1, called: Called::Fixed(None, &["Adol"]), level: NO_LEVEL, tiny: true, hp: (0, 1), kit: Some(|r, at| vec![("Expérience", 0, word(r, at + 2).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x1000, b"\x00\xBD\x94\x01\xDC\x94\x02\xF0\x94\x03\xF8\x94\xFF\x02\xFD\x94")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0xAC, 2)),
        team: Some(Team { at: 0x9C, step: 0, seats: 1, called: Called::Fixed(None, &["Adol"]), level: 8, hp: (0, 0xA), kit: Some(|r, at| vec![("Force", 0, word(r, at + 4).to_string()), ("Défense", 0, word(r, at + 6).to_string()), ("Expérience", 0, word(r, at + 14).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    Sheet {
        system: "nes", mark: &[(0x1000, b"\x00\x00\x80\x5E\x00\x00\x00\x2D\x4B\x00\x2C\x2D\x00\x01\x00\xB8")], letters: ASCII, names: Names::Even(0, 0, 0), tales: None, own: &[], money: Some((0x505, 2)),
        team: Some(Team { at: 0x501, step: 0, seats: 1, called: Called::Fixed(None, &["Adol"]), level: NO_LEVEL, tiny: true, hp: (0, 1), kit: Some(|r, at| vec![("Force", 0, r(at + 2).to_string()), ("Défense", 0, r(at + 3).to_string()), ("Expérience", 0, word(r, at + 6).to_string())]), ..TEAM }),
        bags: &[], shelves: &[],
    },
    RESURRECTION,
    // Édition européenne, en cinq langues.
    Sheet {
        mark: &[(0xA0, b"SHININGFORCEAF5P")], names: Names::Tongues(0x7205A4, 18500, 0x30002FC, &[1, 3, 4, 6, 5]),
        team: Some(Team { kit: Some(|r, at| resurrection(r, at, 0x0839_04E8)), ..MAX }), ..RESURRECTION
    },
    Sheet {
        system: "snes", mark: &[(0x275878, b"\x64\x86\x89\x8D\x92")],
        letters: FF5S, names: Names::Even(0x275860, 24, 24), tales: None, own: &[], money: Some((0x7E0947, 3)),
        team: Some(Team {
            at: 0x7E0500, step: 0x50, seats: 4, who: Who::Clear(0, 0x40), called: Called::Fixed(Some((0, 7)), &["Butz", "Lenna", "Galuf", "Faris", "Krile"]),
            level: 2, hp: (6, 8), mp: Some((0xA, 0xC)), worn: &[("Tête", 0xE), ("Corps", 0xF), ("Accessoire", 0x10), ("Bouclier", 0x11), ("Bouclier", 0x12), ("Arme", 0x13), ("Arme", 0x14)], ..TEAM
        }),
        bags: &[Bag::Found(stash5)],
        shelves: &[(2, "Armes", Sword), (0x81, "Protections", Shield), (0xE0, "Objets", Flask)],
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
/// `script` : le morceau de la cartouche où lire des noms plus tard.
pub struct Rpg { sheet: &'static Sheet, names: Vec<String>, tales: Vec<String>, people: Vec<String>, classes: Vec<String>, kinds: Vec<u8>, script: Vec<u8>, live: OnceCell<Vec<String>>, twin: Option<Box<Rpg>> }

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
    fn twin(&self, read: Read) -> Option<&Self> { self.twin.as_deref().filter(|t| if t.sheet.system == "psx" { shelf_disc::origins2_runs(read) } else if t.sheet.system == TURNED { read(0x3001124) >= if t.twin.is_some() { 1 } else { 2 } } else { !t.team(read).is_empty() }) }
    /// La bourse du jeu qui tourne, s'il y en a plusieurs sur le disque.
    pub fn purse(&self, read: Read) -> Option<u32> { self.twin.as_ref()?; Some(self.running(read).sheet.money.map_or(u32::MAX, |m| m.0)) }
    /// Vrai si c'est le deuxième jeu de la cartouche qui tourne.
    pub(crate) fn second_runs(&self, read: Read) -> bool { self.twin(read).is_some() }
    fn running(&self, read: Read) -> &Self { self.twin(read).map_or(self, |t| t.running(read)) }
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
            return Some(Self { sheet, people, classes, kinds, names, tales, script: vec![], live: OnceCell::new(), twin: None });
        }
        // Deux jeux sur un même disque : la mémoire dira lequel tourne.
        let second = DAWN2.iter().rev().filter(|s| s.mark == sheet.mark && s.system.starts_with(sheet.system)).fold(None, |twin, s| Some(Box::new(Self {
            twin, script: vec![], live: OnceCell::new(), sheet: s, people: vec![], classes: vec![], kinds: vec![], names: names(s, &s.names, rom), tales: vec![],
        })));
        let twin = (sheet.mark == ORIGINS.mark).then(|| Box::new(Self { sheet: &ORIGINS2, names: vec![], tales: vec![], people: vec![], classes: vec![], kinds: vec![], script: vec![], live: OnceCell::new(), twin: None })).or(second);
        let script = match sheet.team { Some(Team { called: Called::Signed(from, n, _) | Called::Aimed(from, n, _), .. }) => rom.get(from..from + n).map_or(vec![], <[u8]>::to_vec), _ => vec![] };
        Some(Self { twin, script, live: OnceCell::new(), sheet, people, classes, kinds, names: names(sheet, &sheet.names, rom), tales: sheet.tales.as_ref().map_or(vec![], |t| names(sheet, t, rom)) })
    }
    pub(crate) fn name(&self, i: usize, read: Read) -> &str {
        if let Names::Live(find) = self.sheet.names {
            if self.live.get().is_none() && let Some(all) = find(read) { let _ = self.live.set(all); }
            return self.live.get().and_then(|l| l.get(i)).map_or("", |n| n);
        }
        // Un jeu en plusieurs langues les range bout à bout.
        let speech = self.speech(read);
        let i = if let Names::Told(_, _, codes) = self.sheet.names { let n = self.names.len() / codes.len(); i.min(n - 1) + n * speech.unwrap_or(0) }
            else if let Some(k) = speech { i.min(OWN - 1) + OWN * k } else if i >= OWN { return self.sheet.own.get(i - OWN).copied().unwrap_or("") } else { i };
        self.names.get(i).map_or("", |n| n)
    }
    /// Rang de la langue choisie, pour les jeux qui en ont plusieurs.
    fn speech(&self, read: Read) -> Option<usize> {
        match self.sheet.names {
            Names::Bank(b) => Some((read(b.speech) as usize).min(b.speeches - 1)),
            Names::Emblem(e) => Some((read(e.speech) as usize).min(e.speeches - 1)),
            Names::Tongues(_, _, speech, codes) | Names::Speeches(_, speech, codes) | Names::Told(_, speech, codes) => Some(codes.iter().position(|c| *c == read(speech)).unwrap_or(0)),
            // Le jeu compte ses langues à partir de un.
            Names::Deep(_, _, n, speech) if n > 1 => Some((read(speech) as usize).clamp(1, n) - 1),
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
            Who::Drawn(list) => list(read),
            Who::Seen(here) => (0..t.seats).map(place).filter(|(_, a)| here(read, *a)).collect(),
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
            Who::Marked(at) => (0..t.seats).filter(|i| read(at + i / 8) & 0x80 >> (i % 8) != 0).map(place).collect(),
            Who::Ranked(n, at) => (0..(read(n + 1) as u32 + 1).min(t.seats)).map(|i| read(at + i * 2 + 1) as u32).filter(|i| *i < t.seats).map(place).collect(),
            Who::Linked(at, n) => (0..n).map(|i| (i, u32::from_le_bytes([0, 1, 2, 3].map(|k| read(at + i * 4 + k))) & 0x1F_FFFF)).filter(|(_, a)| *a >= t.at && *a < t.at + t.seats * t.step).collect(),
            Who::Pointed(at, n) => (0..n).map(|i| (i, two(at + i * 2) as u32)).filter(|(_, a)| *a != 0).map(|(i, a)| (i, 0x7E0000 | a)).collect(),
        }
    }
    /// L'équipe ; vide tant que la partie n'a pas commencé.
    pub fn team(&self, read: Read) -> Vec<Monster> {
        if let Some(t) = self.twin(read) { return t.team(read) }
        let plain = read;
        let read: Read = &|a| plain(turned(self.sheet, a));
        let Some(t) = &self.sheet.team else { return vec![] };
        let two = |a: u32| (if t.big { u16::from_be_bytes } else { u16::from_le_bytes })([read(a), read(a + 1)]) & 0x3FFF;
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
                Called::Signed(from, _, tell) => {
                    let to = u32::from_le_bytes([0, 1, 2, 3].map(|k| read(at + k)));
                    match (to as usize).checked_sub(0x0800_0000 + from) { Some(k) => self.script.get(k..).map_or(String::new(), tell), None => tell(&bytes(to, 32)) }
                }
                Called::Aimed(_, _, aim) => {
                    let to = aim(read, at);
                    let text = if to >= NTH { self.script.split(|c| *c == 0).nth((to - NTH) as usize).unwrap_or(&[]).to_vec() } else { match to.checked_sub(ROM) { Some(k) => self.script.get(k as usize..).unwrap_or(&[]).iter().take(16).copied().collect(), None => bytes(to, 16) } };
                    self.sheet.letters.read(text.split(|c| *c == 0).next().unwrap_or(&[]))
                }
                Called::Among(rank) => self.name(rank(read, at), read).to_string(),
                Called::Until(o, n, end) => self.sheet.letters.read(bytes(at + o, n).split(|c| *c == end).next().unwrap_or(&[])),
                Called::Full(o, n) => self.sheet.letters.read(&(0..n).map(|k| at + o + k * 2).take_while(|a| read(*a) != 0).map(|a| read(a + 1)).collect::<Vec<_>>()),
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
        let plain = read;
        let read: Read = &|a| plain(turned(self.sheet, a));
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
        Names::Speeches(all, ..) => all.iter().flat_map(|n| names(s, n, rom).into_iter().chain(std::iter::repeat(String::new())).take(OWN)).collect(),
        Names::Told(tell, _, codes) => (0..codes.len()).flat_map(|k| tell(rom, k)).collect(),
        Names::Dense(all) => names(s, all, rom).into_iter().filter(|n| !n.trim().is_empty()).collect(),
        Names::Both(a, n, b) => names(s, a, rom).into_iter().take(n).chain(names(s, b, rom)).collect(),
        Names::Emblem(e) => emblem(rom, e, e.items, 36),
        Names::Trees(trees, blocks, first) => (first..first + OWN).map(|n| camelot(rom, trees, blocks, n).unwrap_or_default()).collect(),
        Names::Even(at, step, n) => (0..OWN).map(|i| rom.get(at + i * step..at + i * step + n).map_or(String::new(), |b| read(&b[..b.iter().position(|b| *b == 0 && !s.letters.odd.iter().any(|o| o.0 == 0)).unwrap_or(n)]))).collect(),
        Names::Cells(at, base, n) => (0..OWN).map(|i| {
            let p = base + rom.get(at + i * 2..at + i * 2 + 2).map_or(rom.len(), |p| p[0] as usize | (p[1] as usize) << 8);
            rom.get(p..p + n).map_or(String::new(), read)
        }).collect(),
        Names::Row(at, end) => {
            let mut at = at;
            (0..OWN).map(|_| { let b = upto(at, end); at += b.len() + 1; read(b) }).collect()
        }
        Names::Late(at, end) => {
            let mut at = at;
            std::iter::once(String::new()).chain((1..OWN).map(|_| { let b = upto(at, end); at += b.len() + 1; read(b) })).collect()
        }
        Names::Sized(at, n) => {
            let mut at = at;
            (0..n).map(|_| { let l = rom.get(at).copied().unwrap_or(0) as usize; at += l + 1; rom.get(at - l..at).map_or(String::new(), read) }).collect()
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
        Names::Coded(at, bank, end, books, skip) => {
            let find = |table: usize, i: usize| rom.get(table + i * 2..table + i * 2 + 2).map_or(&[][..], |p| upto(bank + u16::from_le_bytes([p[0], p[1]]) as usize, end));
            (0..OWN).map(|i| {
                let (mut line, mut raw) = (vec![], find(at, i).iter());
                while let Some(b) = raw.next() {
                    if *b == skip { raw.next(); continue }
                    let Some((_, words)) = books.iter().find(|k| k.0 == *b) else { line.push(*b); continue };
                    if let Some(n) = raw.next() { line.extend(find(*words, *n as usize)) }
                }
                read(&line)
            }).collect()
        }
        Names::Tongues(at, step, _, codes) => (0..codes.len()).flat_map(|k| (0..OWN).map(move |i| at + k * step + i * 4)).map(|a| {
            let p = rom.get(a..a + 4).map_or(0, |p| u32::from_le_bytes(p.try_into().unwrap())).wrapping_sub(0x0800_0000) as usize;
            read(upto(p, 0))
        }).collect(),
        Names::Deep(at, step, speeches, _) => {
            let far = |a: usize| Some((u32::from_le_bytes(rom.get(a..a + 4)?.try_into().ok()?) as usize).wrapping_sub(0x0800_0000)).filter(|a| *a < rom.len());
            let text = |a: usize| western(rom[a..].iter().take(160).position(|b| *b == 0).map_or(&[], |n| &rom[a..a + n]));
            (0..speeches).flat_map(|k| (0..OWN).map(move |i| (k, i))).map(|(k, i)| {
                let a = far(at + i * step)?;
                if speeches == 1 { Some(a) } else { far(a + k * 4) }
            }).map(|a| a.map_or(String::new(), text)).collect()
        }
        Names::Spread(at, step, bank, end) => (0..OWN).map(|i| rom.get(at + i * step..at + i * step + 2).map_or(String::new(), |p| read(upto(bank + (u16::from_le_bytes([p[0], p[1]]) & 0x3FFF) as usize, end)))).collect(),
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
