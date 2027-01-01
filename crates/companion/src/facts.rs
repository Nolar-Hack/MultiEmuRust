//! Vies, énergie, argent… lus en mémoire et ajoutés à la carte automatique.
//! Les grands classiques ont leur fiche ; pour les autres jeux, l'adresse est
//! déduite des codes de triche connus : « Infinite Lives » dit où sont les vies.

use crate::{learn, Fact, Guide, Icon, Order, Pick, Shelf, Status, Thing, loot::Bag, rpg::Rpg, stock};
use std::{collections::HashMap, sync::Arc};
use emu_core::cheat::Patch;
use emu_core::{Button, Core, Frame, Pad, Region};

/// Un code connu du jeu : ce qu'il annonce, et ce qu'il écrit.
pub struct Hint { pub name: String, pub patches: Vec<Patch> }

/// Titre réduit à l'essentiel : sans région, ponctuation, accents ni article.
pub fn key(name: &str) -> String {
    let t = name.split([' ', '_']).take_while(|w| !w.starts_with(['(', '['])).collect::<Vec<_>>().join(" ").to_lowercase();
    let t: String = t.chars().map(|c| match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' | 'ō' => 'o',
        'ù' | 'û' | 'ü' | 'ū' => 'u',
        'ç' => 'c',
        c => c,
    }).collect();
    t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && *w != "the").collect()
}

/// Titres sous lesquels chercher ce jeu dans une liste : le sien, puis celui d'un autre pays.
/// « Shadow Warriors » s'appelle « Ninja Gaiden » dans les codes américains.
pub fn names(system: &str, name: &str) -> Vec<String> {
    let own = key(name);
    let same = |s: &str| s == system || matches!((s, system), ("gb", "gbc") | ("gbc", "gb"));
    let mut out = vec![own.clone()];
    for l in include_str!("noms.txt").lines().filter(|l| !l.starts_with('#')) {
        if let [s, a, b] = l.split('|').collect::<Vec<_>>()[..] && same(s) && key(a) == own {
            let b = key(b);
            if !out.contains(&b) { out.push(b) }
        }
    }
    out
}

/// Pays d'une édition, tels qu'écrits entre parenthèses dans un nom de fichier.
fn lands(name: &str) -> Vec<&'static str> {
    const ALL: &[(&str, &str)] = &[
        ("USA", "USA"), ("U", "USA"), ("Canada", "USA"), ("Europe", "Europe"), ("E", "Europe"), ("Australia", "Europe"), ("Japan", "Japan"), ("J", "Japan"), ("Asia", "Japan"),
        ("France", "France"), ("F", "France"), ("Germany", "Germany"), ("G", "Germany"), ("Spain", "Spain"), ("Italy", "Italy"),
    ];
    for part in name.split('(').skip(1) {
        let part = part.split(')').next().unwrap_or("");
        if part == "World" { return vec!["USA", "Europe", "Japan"] }
        let found: Vec<_> = part.split(',').filter_map(|w| ALL.iter().find(|l| l.0 == w.trim()).map(|l| l.1)).collect();
        if !found.is_empty() { return found }
    }
    vec![]
}

/// Ces codes valent-ils pour ce jeu ? Sur PlayStation et Nintendo 64, chaque édition range
/// ses valeurs ailleurs : un code américain est faux sur un jeu européen.
pub fn same_land(system: &str, list: &str, game: &str) -> bool {
    if !matches!(system, "psx" | "n64") { return true }
    let own = match lands(game) { l if l.is_empty() => vec!["USA"], l => l };
    lands(list).iter().any(|l| own.contains(l))
}

/// Titre d'une liste de codes : « #Titre ». Un code peut aussi commencer par ce signe.
pub fn heading(line: &str) -> Option<&str> {
    line.strip_prefix('#').filter(|t| !t.contains('\t'))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum As {
    /// Nombre de tant d'octets, dans l'ordre du processeur.
    Num(u32),
    Bcd(u32),
    /// Le même, dont le dernier chiffre ne compte pas.
    Tens(u32),
    /// Nombre compté en dixièmes.
    Tenth(u32),
    /// Un chiffre par octet, le plus fort d'abord.
    Digits(u32),
    /// Décimal codé, octet fort d'abord.
    Pairs(u32),
    /// Nombre, octet fort d'abord ; un chiffre par octet, unités d'abord.
    Big(u32),
    Slid(u32),
    /// Deux chiffres par octet compté de 0 à 99, octet faible d'abord ; un dessin de chiffre par octet.
    Cent(u32),
    Tiles(u32),
    /// Fractions : tant d'unités par cœur.
    Part(u32),
    /// Cœurs entiers et leur nombre dans le même octet, puis ce qui reste du dernier.
    Hearts,
    /// Nom choisi dans une liste.
    Name(&'static [&'static str]),
    /// Énergie sans unité connue : en pourcentage du plus haut vu.
    Gauge(u32),
}

#[derive(Clone, Copy, Debug)]
struct Watch {
    icon: Icon,
    label: &'static str,
    at: u32,
    how: As,
    /// Adresse du maximum, lue de la même façon.
    max: Option<u32>,
    add: u32,
    /// Le jeu affiche tant de fois plus.
    by: u32,
    /// Au-delà, la valeur n'a pas de sens : écran titre, autre version du jeu.
    limit: u32,
    /// Montré en minutes et secondes.
    clock: bool,
}

const fn w(icon: Icon, label: &'static str, at: u32, how: As) -> Watch {
    Watch { icon, label, at, how, max: None, add: 0, by: 1, limit: 99_999_999, clock: false }
}
impl Watch {
    const fn max(self, at: u32) -> Self { Self { max: Some(at), ..self } }
    const fn add(self, add: u32) -> Self { Self { add, ..self } }
    const fn limit(self, limit: u32) -> Self { Self { limit, ..self } }
}

struct Sheet {
    system: &'static [&'static str],
    title: &'static [&'static str],
    list: &'static [Watch],
    /// Objets possédés : adresse, puis le nom selon la valeur, à partir de 1.
    items: &'static [(u32, &'static [&'static str])],
}

use As::*;
use Icon::*;

const LIVES: &str = "Vies";
const SONIC: &[Watch] = &[
    w(Life, LIVES, 0xFFFE12, Num(1)).limit(99), w(Ring, "Anneaux", 0xFFFE20, Num(2)).limit(999),
    w(Star, "Score", 0xFFFE26, Num(4)).limit(999_999),
];

/// Armes ou objets qu'on peut prendre en main depuis le compagnon.
struct Arsenal {
    system: &'static str,
    title: &'static [&'static str],
    /// Ce qui est en main.
    at: u32,
    /// Valeur, nom, puis où et sous quel masque se lit qu'on l'a.
    list: &'static [(u8, &'static str, u32, u8)],
    /// État du jeu où la manette commande vraiment le héros.
    play: (u32, &'static [u8]),
    how: How,
    hands: &'static [Button],
}
#[derive(Clone, Copy)]
enum How {
    /// Ce bouton passe au suivant.
    Cycle(Button),
    /// Start ouvre un menu, reconnu à cette valeur ; Droite y passe à l'objet suivant.
    Menu(u32, u8),
}

static ARSENALS: &[Arsenal] = &[
    Arsenal {
        system: "snes", title: &["supermetroid"], at: 0x7E09D2, play: (0x7E0998, &[8]), how: How::Cycle(Button::Select), hands: &[Button::X], list: &[
            (0, "Rayon", 0, 0), (1, "Missiles", 0x7E09C6, 0xFF), (2, "Super missiles", 0x7E09CA, 0xFF), (3, "Super bombes", 0x7E09CE, 0xFF),
            (4, "Grappin", 0x7E09A3, 0x40), (5, "Rayon X", 0x7E09A3, 0x80),
        ],
    },
    Arsenal {
        system: "snes", title: &["legendofzeldaalinktopast", "legendofzeldaparallelworlds", "legendofzeldaparalellworldsremodel", "zeldanodensetsukamigaminotriforce"], at: 0x7E0202, play: (0x7E0010, &[7, 9]), how: How::Menu(0x7E0010, 0x0E), hands: &[Button::Y], list: &[
            (1, "Arc", 0x7EF340, 0xFF), (2, "Boomerang", 0x7EF341, 0xFF), (3, "Grappin", 0x7EF342, 0xFF), (4, "Bombes", 0x7EF343, 0xFF),
            (5, "Poudre", 0x7EF344, 0xFF), (6, "Baguette de feu", 0x7EF345, 0xFF), (7, "Baguette de glace", 0x7EF346, 0xFF), (8, "Bombos", 0x7EF347, 0xFF),
            (9, "Éther", 0x7EF348, 0xFF), (10, "Quake", 0x7EF349, 0xFF), (11, "Lanterne", 0x7EF34A, 0xFF), (12, "Marteau", 0x7EF34B, 0xFF),
            (13, "Flûte ou pelle", 0x7EF34C, 0xFF), (14, "Filet", 0x7EF34D, 0xFF), (15, "Livre de Mudora", 0x7EF34E, 0xFF), (16, "Flacon", 0x7EF34F, 0xFF),
            (17, "Canne de Somaria", 0x7EF350, 0xFF), (18, "Canne de Byrna", 0x7EF351, 0xFF), (19, "Cape magique", 0x7EF352, 0xFF), (20, "Miroir", 0x7EF353, 0xFF),
        ],
    },
];

/// Va chercher un objet, un appui à la fois.
struct Fetch { want: u8, held: u8, rest: u8, button: Button, left: u16, done: bool }

static SHEETS: &[Sheet] = &[
    Sheet { system: &["gb", "gbc"], title: &["wariolandii"], items: &[], list: &[w(Coin, "Pièces", 0xD50E, Pairs(2)).limit(999)] },
    Sheet { system: &["nes"], title: &["supermariobros"], items: &[], list: &[
        w(Life, LIVES, 0x75A, Num(1)).add(1).limit(99), w(Coin, "Pièces", 0x75E, Num(1)).limit(99),
        w(Place, "Monde", 0x75F, Num(1)).add(1).limit(8), w(Time, "Temps", 0x7F8, Digits(3)),
    ] },
    Sheet { system: &["fds"], title: &["supermariobros2", "supermariobros2lostlevels"], items: &[], list: &[
        w(Life, LIVES, 0x75A, Num(1)).add(1).limit(99), w(Coin, "Pièces", 0x75E, Num(1)).limit(99),
        w(Place, "Monde", 0x75F, Num(1)).add(1).limit(9), w(Time, "Temps", 0x7EC, Digits(3)),
    ] },
    Sheet { system: &["nes"], title: &["supermariobros3"], items: &[], list: &[
        w(Life, LIVES, 0x736, Num(1)).limit(99), w(Coin, "Pièces", 0x7DA2, Num(1)).limit(99), w(Place, "Monde", 0x727, Num(1)).add(1).limit(8),
        w(Time, "Temps", 0x5EE, Digits(3)),
    ] },
    Sheet { system: &["nes", "fds"], title: &["legendofzelda", "zeldanodensetsu1hyrulefantasy", "zeldanodensetsuhyrulefantasy", "fallofthemoon", "legendofzeldaoutlandsfinalbygamemakr24"], items: &[
        (0x657, &["Épée en bois", "Épée blanche", "Épée magique"]), (0x659, &["Flèche", "Flèche d'argent"]), (0x65A, &["Arc"]),
        (0x65B, &["Bougie bleue", "Bougie rouge"]), (0x65C, &["Flûte"]), (0x65D, &["Appât"]), (0x65E, &["Potion bleue", "Potion rouge"]),
        (0x65F, &["Baguette magique"]), (0x660, &["Radeau"]), (0x661, &["Livre de magie"]), (0x662, &["Anneau bleu", "Anneau rouge"]),
        (0x663, &["Échelle"]), (0x664, &["Clé magique"]), (0x665, &["Bracelet de force"]), (0x666, &["Lettre"]),
        (0x674, &["Boomerang"]), (0x675, &["Boomerang magique"]), (0x676, &["Bouclier magique"]),
    ], list: &[
        w(Money, "Rubis", 0x66D, Num(1)), w(Key, "Clés", 0x66E, Num(1)), w(Bomb, "Bombes", 0x658, Num(1)).max(0x67C).limit(16),
    ] },
    Sheet { system: &["nes", "fds"], title: &["metroid"], items: &[], list: &[
        w(Energy, "Énergie", 0x106, Tens(2)).limit(699), w(Ammo, "Missiles", 0x6879, Num(1)).max(0x687A),
    ] },
    Sheet { system: &["nes"], title: &["castlevania"], items: &[], list: &[
        w(Life, LIVES, 0x2A, Num(1)).add(u32::MAX).limit(99), w(Heart, "Cœurs", 0x71, Num(1)).limit(99), w(Energy, "Énergie", 0x45, Gauge(1)),
        w(Time, "Temps", 0x42, Bcd(2)),
    ] },
    Sheet { system: &["snes"], title: &["supercastlevaniaiv"], items: &[], list: &[
        w(Life, LIVES, 0x7C, Bcd(1)).add(u32::MAX), w(Heart, "Cœurs", 0x13F2, Bcd(1)), w(Energy, "Énergie", 0x13F4, Gauge(1)),
        w(Time, "Temps", 0x13F0, Bcd(2)),
    ] },
    Sheet { system: &["snes"], title: &["supermarioworld"], items: &[], list: &[
        w(Life, LIVES, 0x7E0DBE, Num(1)).add(1).limit(99), w(Coin, "Pièces", 0x7E0DBF, Num(1)).limit(99),
        w(Time, "Temps", 0x7E0F31, Digits(3)), w(Star, "Pièces de Yoshi", 0x7E1420, Num(1)).limit(20), w(Badge, "Sorties trouvées", 0x7E1F2E, Num(1)).limit(96),
    ] },
    Sheet { system: &["snes"], title: &["supermetroid"], items: &[], list: &[
        w(Energy, "Énergie", 0x7E09C2, Num(2)).max(0x7E09C4).limit(1499), w(Ammo, "Missiles", 0x7E09C6, Num(2)).max(0x7E09C8).limit(230),
        w(Ammo, "Super missiles", 0x7E09CA, Num(2)).max(0x7E09CC).limit(50), w(Bomb, "Super bombes", 0x7E09CE, Num(2)).max(0x7E09D0).limit(50),
        w(Heart, "Réserve", 0x7E09D6, Num(2)).max(0x7E09D4).limit(400),
        w(Place, "Lieu", 0x7E079F, Name(&["Crateria", "Brinstar", "Norfair", "Épave", "Maridia", "Tourian", "Colonie Ceres"])),
    ] },
    Sheet { system: &["snes"], title: &["legendofzeldagodessofwisdom", "legendofzeldaalinktopast", "legendofzeldaparallelworlds", "legendofzeldaparalellworldsremodel", "zeldanodensetsukamigaminotriforce"], items: &[
        (0x7EF340, &["Arc", "Arc", "Arc et flèches d'argent", "Arc et flèches d'argent"]),
        (0x7EF341, &["Boomerang", "Boomerang magique"]), (0x7EF342, &["Grappin"]), (0x7EF343, &["Bombes"]), (0x7EF344, &["Champignon", "Poudre magique"]),
        (0x7EF345, &["Baguette de feu"]), (0x7EF346, &["Baguette de glace"]), (0x7EF347, &["Médaillon Bombos"]), (0x7EF348, &["Médaillon Éther"]),
        (0x7EF349, &["Médaillon Quake"]), (0x7EF34A, &["Lanterne"]), (0x7EF34B, &["Marteau"]), (0x7EF34C, &["Pelle", "Flûte", "Flûte"]),
        (0x7EF34D, &["Filet"]), (0x7EF34E, &["Livre de Mudora"]), (0x7EF350, &["Canne de Somaria"]), (0x7EF351, &["Canne de Byrna"]),
        (0x7EF352, &["Cape magique"]), (0x7EF353, &["Miroir", "Miroir magique"]),
    ], list: &[
        w(Heart, "Cœurs", 0x7EF36D, Part(8)).max(0x7EF36C).limit(160), w(Money, "Rubis", 0x7EF362, Num(2)).limit(999),
        w(Bomb, "Bombes", 0x7EF343, Num(1)).limit(50), w(Ammo, "Flèches", 0x7EF377, Num(1)).limit(70),
        w(Energy, "Magie", 0x7EF36E, Num(1)).limit(128), w(Key, "Petites clés", 0x7EF36F, Num(1)).limit(50),
    ] },
    Sheet { system: &["snes"], title: &["supermarioworld2yoshisisland", "supermarioyoshiisland"], items: &[], list: &[
        w(Life, LIVES, 0x7E0379, Num(2)).limit(999), w(Coin, "Pièces", 0x7E037B, Num(2)).limit(99),
    ] },
    Sheet { system: &["snes"], title: &["chronotrigger"], items: &[], list: &[w(Money, "Pièces d'or", 0x7E2C53, Num(3)).limit(9_999_999)] },
    Sheet { system: &["md"], title: &["sonichedgehog", "sonichedgehog2", "sonichedgehog3", "sonicknuckles", "sonicandknuckles", "sonic3knuckles", "sonicknucklessonichedgehog2", "sonicknucklessonichedgehog3"], items: &[], list: SONIC },
    Sheet { system: &["gb"], title: &["supermarioland"], items: &[], list: &[
        w(Life, LIVES, 0xDA15, Bcd(1)).limit(99), w(Coin, "Pièces", 0xFFFA, Bcd(1)).limit(99), w(Time, "Temps", 0xDA01, Bcd(2)).limit(400),
    ] },
    Sheet { system: &["gb"], title: &["metroidiireturnofsamus", "metroid2returnofsamus", "metroidii"], items: &[], list: &[
        w(Energy, "Énergie", 0xD051, Bcd(1)), w(Heart, "Réservoirs", 0xD052, Num(1)).limit(6), w(Ammo, "Missiles", 0xD053, Bcd(2)).limit(999),
        w(Badge, "Métroïdes restants", 0xD09A, Bcd(1)).limit(47),
    ] },
    Sheet { system: &["sms"], title: &["sonichedgehog"], items: &[], list: &[
        w(Life, LIVES, 0xD246, Num(1)).limit(99), w(Ring, "Anneaux", 0xD2AA, Bcd(1)),
    ] },
    Sheet { system: &["gg"], title: &["sonichedgehog"], items: &[], list: &[
        w(Life, LIVES, 0xD240, Num(1)).limit(99), w(Ring, "Anneaux", 0xD2A9, Bcd(1)),
    ] },
    Sheet { system: &["gba"], title: &["legendofzeldaminishcap", "zeldanodensetsufushiginoboushi"], items: &[], list: &[
        w(Heart, "Cœurs", 0x2002AEA, Part(8)).max(0x2002AEB).limit(160), w(Money, "Rubis", 0x2002B00, Num(2)).limit(999),
        w(Bomb, "Bombes", 0x2002AEC, Num(1)).limit(99), w(Ammo, "Flèches", 0x2002AED, Num(1)).limit(99),
        w(Badge, "Coquillages", 0x2002B02, Num(2)).limit(999), w(Star, "Quarts de cœur", 0x2002AE9, Num(1)).limit(4),
    ] },
    Sheet { system: &["gba"], title: &["metroidfusion", "metroid4fusion"], items: &[], list: &[
        w(Energy, "Énergie", 0x3001310, Num(2)).max(0x3001312).limit(2099), w(Ammo, "Missiles", 0x3001314, Num(2)).max(0x3001316).limit(999),
        w(Bomb, "Super bombes", 0x3001318, Num(1)).max(0x3001319).limit(99),
        w(Place, "Lieu", 0x300002C, Name(&["Pont principal", "Secteur 1 (SRX)", "Secteur 2 (TRO)", "Secteur 3 (PYR)", "Secteur 4 (AQA)", "Secteur 5 (ARC)", "Secteur 6 (NOC)"])),
    ] },
    Sheet { system: &["gba"], title: &["metroidzeromission"], items: &[], list: &[
        w(Energy, "Énergie", 0x3001536, Num(2)).max(0x3001530).limit(1299), w(Ammo, "Missiles", 0x3001538, Num(2)).max(0x3001532).limit(999),
        w(Ammo, "Super missiles", 0x300153A, Num(1)).max(0x3001534).limit(99), w(Bomb, "Super bombes", 0x300153B, Num(1)).max(0x3001535).limit(99),
        w(Place, "Lieu", 0x3000054, Name(&["Brinstar", "Kraid", "Norfair", "Ridley", "Tourian", "Crateria", "Chozodia"])),
    ] },
    Sheet { system: &["n64"], title: &["legendofzeldaocarinaoftime", "legendofzeldaocarinaoftimemasterquest"], items: &[], list: &[
        w(Heart, "Cœurs", OCARINA + 0x30, Part(16)).max(OCARINA + 0x2E).limit(320), w(Money, "Rubis", OCARINA + 0x34, Num(2)).limit(999),
        w(Energy, "Magie", OCARINA + 0x33, Num(1)).limit(96), w(Bomb, "Bombes", OCARINA + 0x8E, Num(1)).limit(50), w(Ammo, "Flèches", OCARINA + 0x8F, Num(1)).limit(50),
        w(Ammo, "Graines", OCARINA + 0x92, Num(1)).limit(50), w(Ammo, "Noix Mojo", OCARINA + 0x8D, Num(1)).limit(50), w(Ammo, "Bâtons Mojo", OCARINA + 0x8C, Num(1)).limit(50),
    ] },
    Sheet { system: &["n64"], title: &["legendofzeldamajorasmask"], items: &[], list: &[
        w(Heart, "Cœurs", MAJORA + 0x36, Part(16)).max(MAJORA + 0x34).limit(320), w(Money, "Rubis", MAJORA + 0x3A, Num(2)).limit(999),
        w(Energy, "Magie", MAJORA + 0x39, Num(1)).limit(96), w(Bomb, "Bombes", MAJORA + 0xA6, Num(1)).limit(50), w(Ammo, "Flèches", MAJORA + 0xA1, Num(1)).limit(50),
        w(Ammo, "Noix Mojo", MAJORA + 0xA9, Num(1)).limit(50), w(Ammo, "Bâtons Mojo", MAJORA + 0xA8, Num(1)).limit(50),
    ] },
    Sheet { system: &["n64"], title: &["papermario"], items: &[], list: &[
        w(Heart, "Vie", PAPER + 2, Num(1)).max(PAPER + 3).limit(99), w(Energy, "Fleurs", PAPER + 5, Num(1)).max(PAPER + 6).limit(99),
        w(Coin, "Pièces", PAPER + 0xC, Num(2)).limit(999), w(Star, "Niveau", PAPER + 9, Num(1)).limit(27), w(Star, "Points étoile", PAPER + 0x10, Num(1)).limit(100),
        w(Badge, "Points de badge", PAPER + 8, Num(1)).limit(30), w(Star, "Morceaux d'étoile", PAPER + 0xF, Num(1)).limit(160),
    ] },
    Sheet { system: &["gba"], title: &["goldensun"], items: &[], list: &[w(Money, "Pièces", 0x2000250, Num(4)).limit(9_999_999)] },
];

/// Valeurs vérifiées en jeu ; le format est décrit dans le fichier.
static CHECKED: &str = include_str!("valeurs.txt");
/// Valeurs trouvées par `chercheur`, qui les prouve en rejouant la partie ; même format.
static FOUND: &str = include_str!("trouvailles.txt");

/// Corrige une liste devinée avec ce qui a été vérifié. Rend les intitulés dont on est sûr.
fn correct(system: &str, titles: &[String], list: &mut Vec<Watch>) -> Vec<&'static str> {
    let (mut sure, mut changed) = (vec![], false);
    // L'autre nom d'abord : ce qui porte le nom exact du jeu le corrige ensuite.
    for title in titles.iter().rev() {
        // Ce qui a été vérifié à la main passe en dernier : il a raison, et se montre tel quel.
        // Le reste vaut pour une version du jeu, pas toujours pour les autres : on continue de le surveiller.
        let lines = FOUND.lines().map(|l| (l, false)).chain(CHECKED.lines().map(|l| (l, true)));
        for (l, trusted) in lines.filter(|(l, _)| l.starts_with(system) && !l.starts_with('#')) {
            let c: Vec<&'static str> = l.split('|').collect();
            let [sys, game, label, spec] = c[..] else { continue };
            if sys != system || key(game) != *title {
                continue;
            }
            let old = list.iter().position(|w| w.label == label);
            if spec == "-" {
                if let Some(i) = old { list.remove(i); }
                continue;
            }
            if let Some(add) = spec.strip_prefix('=') {
                if let (Some(i), Ok(n)) = (old, add.parse::<i32>()) { list[i].add = n as u32 }
            } else if let Some(mut w) = place(spec) {
                let word = WORDS.iter().chain(TRAITS).find(|x| x.2 == label);
                (w.label, w.icon, w.limit) = (label, word.map_or(Badge, |x| x.1), word.map_or(99_999_999, |x| x.3));
                match old { Some(i) => list[i] = w, None => list.push(w) }
                // Une autre valeur devinée au même endroit s'est trompée de nom.
                list.retain(|o| o.label == label || o.at != w.at);
            }
            changed = true;
            if trusted { sure.push(label) }
        }
    }
    // Les plus parlantes d'abord, comme pour les valeurs devinées.
    if changed {
        list.sort_by_key(|w| WORDS.iter().chain(TRAITS).position(|x| x.2 == w.label));
    }
    sure
}

/// « C0E0 n2-1x10 » : adresse, forme, correction, facteur.
fn place(spec: &str) -> Option<Watch> {
    let (at, form) = spec.split_once(' ')?;
    let (form, max) = match form.split_once('/') { Some((f, m)) => (f, Some(u32::from_str_radix(m, 16).ok()?)), None => (form, None) };
    if form == "h" {
        return Some(w(Badge, "", u32::from_str_radix(at, 16).ok()?, Hearts));
    }
    let (form, clock) = form.strip_suffix('m').map_or((form, false), |f| (f, true));
    let (form, by) = form.split_once('x').map_or((form, 1), |(f, b)| (f, b.parse().unwrap_or(1)));
    let cut = form.find(['+', '-']).unwrap_or(form.len());
    let (n, add) = (form.get(1..cut)?.parse().ok()?, form[cut..].parse::<i32>().unwrap_or(0));
    let how = match form.as_bytes()[0] { b'n' => Num(n), b'N' => Big(n), b'b' => Bcd(n), b'p' => Pairs(n), b'd' => Digits(n), b'e' => Slid(n), b'c' => Cent(n), b't' => Tiles(n), b'g' => Gauge(n), b's' => Tenth(n), _ => return None };
    Some(Watch { by, clock, max, ..w(Badge, "", u32::from_str_radix(at, 16).ok()?, how).add(add as u32) })
}

/// Octet vu par le processeur, sans effet sur le jeu.
fn byte(core: &dyn Core, a: u32) -> Option<u8> {
    let (region, i) = match core.info().id {
        "nes" | "fds" if a < 0x2000 => (Region::Ram, a & 0x7FF),
        "nes" | "fds" => (Region::SaveRam, a.checked_sub(0x6000)?),
        "gb" | "gbc" if a >= 0xFF80 && a < 0x1_0000 => (Region::High, a & 0x7F),
        "gb" | "gbc" if a >= 0xC000 => (Region::Ram, match a & 0x1FFF { o if o < 0x1000 => o, o => (a >> 16).max(1) << 12 | o & 0xFFF }),
        "gb" | "gbc" => (Region::SaveRam, a.checked_sub(0xA000)?),
        // Mémoire de la cartouche, où Shining Force range son armée.
        "sms" | "gg" if (0x8000..0xC000).contains(&a) => (Region::SaveRam, a - 0x8000),
        "sms" | "gg" => (Region::Ram, a.checked_sub(0xC000)? & 0x1FFF),
        "md" => (Region::Ram, a & 0xFFFF),
        "psx" => (Region::Ram, a & 0x1F_FFFF),
        // Dans la partie d'un Zelda ou de Paper Mario, où qu'elle soit.
        "n64" if a >> 24 != 0 => (Region::Ram, if a >> 24 == 3 { paper(core, a)? } else { legend(core.memory(Region::Ram), a)? } ^ 3),
        // Rangée par mots de quatre octets, dans l'ordre de nos processeurs.
        "n64" => (Region::Ram, a & 0x7F_FFFF ^ 3),
        // Mémoire de la cartouche, où les jeux à puce SA-1 rangent tout.
        "snes" if a >> 20 == 4 => (Region::SaveRam, a & 0xF_FFFF),
        // La petite mémoire rapide de cette même puce.
        "snes" if (0x3000..0x3800).contains(&a) => (Region::Vram, a & 0x7FF),
        "snes" => (Region::Ram, if a >> 17 == 0x3F { a & 0x1_FFFF } else { a & 0x1FFF }),
        "gba" if a >> 24 == 2 => (Region::Ram, a & 0x3_FFFF),
        "gba" if a >> 24 == 3 => (Region::High, a & 0x7FFF),
        _ => return None,
    };
    core.memory(region).get(i as usize).copied()
}

/// Où commence la partie de ces deux jeux.
pub(crate) const OCARINA: u32 = 0x100_0000;
pub(crate) const MAJORA: u32 = 0x200_0000;

pub(crate) const PAPER: u32 = 0x300_0000;

/// Paper Mario : une place par pays ; rien tant que Mario n'a pas de vie.
fn paper(core: &dyn Core, a: u32) -> Option<u32> {
    let base = if core.memory(Region::Rom).get(0x3E)? == &b'E' { 0x10_F290 } else { 0x10_DD90 };
    (core.memory(Region::Ram).get((base + 3 ^ 3) as usize)? != &0).then_some(base + (a & 0xFFFF))
}

/// Les Zelda de Nintendo 64 rangent leur partie ailleurs dans chaque édition, mais toujours pareil,
/// avec un mot écrit dedans dès qu'elle est ouverte.
fn legend(ram: &[u8], a: u32) -> Option<u32> {
    let (word, places): (&[u8; 6], &[u32]) = match a >> 24 {
        1 => (b"ZELDAZ", &[0x11_83D0, 0x11_8410, 0x11_A5D0, 0x11_A790, 0x11_AC80, 0x11_8958, 0x11_8938]),
        2 => (b"ZELDA3", &[0x1E_6B50, 0x1E_6EF0, 0x1E_F670, 0x1E_D830, 0x1E_5480]),
        _ => return None,
    };
    let at = if a >> 24 == 1 { 0x1C } else { 0x24 };
    let base = places.iter().find(|p| (0..6).all(|i| ram.get((*p + at + i ^ 3) as usize) == Some(&word[i as usize])))?;
    // Ce qui est juste après la partie, comme la salle en cours, se lit du même point de départ.
    Some(base + (a & 0xFF_FFFF))
}

/// Consoles qui rangent l'octet fort d'abord.
fn big(system: &str) -> bool {
    matches!(system, "md" | "n64")
}

fn number(core: &dyn Core, at: u32, how: As) -> Option<u32> {
    let big = big(core.info().id);
    let get = |n: u32| (0..n).try_fold(0u32, |v, i| Some(v << 8 | byte(core, at + if big { i } else { n - 1 - i })? as u32));
    Some(match how {
        Num(n) | Gauge(n) => get(n)?,
        Part(16) => get(2)?,
        Part(_) | Name(_) => get(1)?,
        Hearts => get(1)?,
        Bcd(n) => {
            let v = get(n)?;
            (0..n * 2).rev().try_fold(0, |x, i| Some(v >> (4 * i) & 15).filter(|d| *d < 10).map(|d| x * 10 + d))?
        }
        Pairs(n) => (0..n).try_fold(0, |x, i| byte(core, at + i).filter(|b| b & 15 < 10 && b >> 4 < 10).map(|b| x * 100 + (b >> 4) as u32 * 10 + (b & 15) as u32))?,
        Big(n) => (0..n).try_fold(0, |v, i| Some(v << 8 | byte(core, at + i)? as u32))?,
        Slid(n) => (0..n).rev().try_fold(0, |x, i| byte(core, at + i).filter(|d| *d < 10).map(|d| x * 10 + d as u32))?,
        Cent(n) => (0..n).rev().try_fold(0, |x, i| byte(core, at + i).filter(|b| *b < 100).map(|b| x * 100 + b as u32))?,
        Tiles(n) => (0..n).try_fold(0, |x, i| byte(core, at + i).filter(|b| b & 15 < 10).map(|b| x * 10 + (b & 15) as u32))?,
        Tens(n) => number(core, at, Bcd(n))? / 10,
        Tenth(n) => get(n)? / 10,
        Digits(n) => (0..n).try_fold(0, |x, i| byte(core, at + i).filter(|d| *d < 10).map(|d| x * 10 + d as u32))?,
    })
}

/// Mots des codes publics, et ce qu'ils désignent.
const WORDS: &[(&[&str], Icon, &str, u32)] = &[
    (&["lives", "life counter", "ships", "tries", "extra lives", "men", "lifes", "rests", "retries", "chances", "stock", "guys"], Life, "Vies", 99),
    (&["health", "energy", "life", "hp", "hit points", "power", "vitality", "stamina", "hits", "life energy", "health energy", "energy bar", "life bar", "health bar", "damage", "current hp", "hitpoints", "lp", "life points", "life force", "main health", "life meter", "health meter", "energy meter", "hp character 1", "character 1 hp"], Energy, "Énergie", 65_000),
    (&["rings"], Ring, "Anneaux", 999),
    (&["money", "gold", "cash", "gil", "rupees", "gp", "zenny", "dollars", "credits (money)", "meseta", "g", "yen", "rupies", "gold pieces"], Money, "Argent", 9_999_999),
    (&["coins"], Coin, "Pièces", 9999),
    (&["gems", "diamonds", "emeralds", "jewels", "crystals"], Coin, "Gemmes", 9999),
    (&["bombs", "bomb", "grenades", "smart bombs", "hand grenades", "super bombs", "mega bombs", "granades", "bombas"], Bomb, "Bombes", 999),
    (&["dynamite"], Bomb, "Dynamite", 999),
    (&["ammo", "bullets", "shots", "ammunition", "special ammo", "weapon ammo"], Ammo, "Munitions", 9999),
    (&["missiles", "rockets", "torpedoes", "missles", "hellfires", "rocket ammo", "homing missiles", "guided missiles"], Ammo, "Missiles", 999),
    (&["arrows"], Ammo, "Flèches", 999),
    (&["shurikens", "stars", "throwing stars", "ninja stars"], Ammo, "Étoiles", 999),
    (&["knives", "daggers", "kunai", "axes"], Ammo, "Lames", 999),
    (&["batarangs"], Ammo, "Batarangs", 999),
    (&["weapon energy", "weapon power", "weapons", "weapon", "special weapons", "special weapon", "sub weapon"], Ammo, "Arme spéciale", 999),
    (&["magic", "mp", "magic power", "mana", "psi", "magic points", "sp", "current mp", "spells", "ki", "chi", "pp", "mp character 1", "character 1 mp"], Energy, "Magie", 9999),
    (&["special", "special attacks", "specials", "special power", "special moves", "super", "dash", "special meter", "special bar", "super bar", "super meter", "power bar", "power meter", "rage", "mutant power", "special attack", "pow", "gauge", "charge"], Star, "Attaque spéciale", 999),
    (&["hearts"], Heart, "Cœurs", 999),
    (&["keys", "key", "magic keys", "small keys"], Key, "Clés", 99),
    (&["credits", "continues", "continue", "credit"], Badge, "Crédits", 99),
    (&["fuel", "gas", "gasoline"], Flask, "Carburant", 65_000),
    (&["nitro", "turbo", "turbos", "boost", "nitros", "boosts"], Flask, "Turbo", 999),
    (&["air", "oxygen", "breath"], Flask, "Air", 65_000),
    (&["armor", "armour", "shield", "shields", "shield energy"], Shield, "Protection", 9999),
    (&["potions", "potion", "herbs", "herb", "medicine", "elixirs", "first aid kits", "medkits"], Flask, "Soins", 999),
    (&["food", "meat"], Leaf, "Nourriture", 9999),
    (&["thirst"], Flask, "Eau", 9999),
    (&["fatigue"], Energy, "Forme", 9999),
    (&["fruit", "fruits", "apples", "bananas", "cookies", "nuts", "pies", "acorns"], Leaf, "Fruits", 9999),
    (&["eggs"], Leaf, "Œufs", 999),
    (&["seeds"], Leaf, "Graines", 999),
    (&["balls"], Ball, "Balles", 99),
    (&["items", "item", "tools"], Bag, "Objets", 99),
    (&["lines"], Badge, "Lignes", 9999),
    (&["viruses", "virus"], Badge, "Virus restants", 99),
    (&["time", "timer"], Time, "Temps", 9999),
    (&["shotgun ammo", "shotgun shells", "shells", "shotgun"], Ammo, "Fusil", 9999),
    (&["machine gun ammo", "machinegun ammo", "chaingun ammo", "machine gun"], Ammo, "Mitrailleuse", 9999),
    (&["pistol ammo", "handgun ammo", "gun ammo"], Ammo, "Pistolet", 9999),
    (&["secondary weapon", "sub weapons", "subweapon"], Ammo, "Arme secondaire", 999),
    (&["mines"], Bomb, "Mines", 999),
    (&["flares", "smoke"], Bomb, "Leurres", 999),
    (&["boomerangs"], Ammo, "Boomerangs", 999),
    (&["web", "webbing", "web fluid", "webs"], Ammo, "Toile", 9999),
    (&["papers"], Bag, "Journaux", 99),
    (&["energy tanks", "e tanks", "energy tank"], Flask, "Réserves", 99),
    (&["hp character 2", "character 2 hp"], Energy, "Énergie 2", 65_000),
    (&["hp character 3", "character 3 hp"], Energy, "Énergie 3", 65_000),
    (&["hp character 4", "character 4 hp"], Energy, "Énergie 4", 65_000),
    (&["exp", "exp.", "experience", "experience points", "exp points", "xp"], Star, "Expérience", 9_999_999),
    (&["ability points", "attribute points", "skill points", "bonus points", "stat points"], Star, "Points à répartir", 9999),
    (&["team 1 score", "home team score", "team 1 points", "home team points"], Badge, "Score 1", 9999),
    (&["team 2 score", "away team score", "team 2 points", "away team points"], Badge, "Score 2", 9999),
    (&["score", "points"], Badge, "Score", 99_999_999),
];
/// Caractéristiques du héros, dans un jeu de rôle seulement : ailleurs, « level » est un tableau.
const TRAITS: &[(&[&str], Icon, &str, u32)] = &[
    (&["level", "lv", "lvl", "character level", "level character 1"], Star, "Niveau", 200),
    (&["strength", "str", "attack", "attack power", "atk", "offense", "power character 1"], Ammo, "Force", 9999),
    (&["defense", "defence", "def", "defense power", "vit"], Shield, "Défense", 9999),
    (&["intelligence", "int", "wisdom", "wis", "magic attack", "mind"], Energy, "Intelligence", 9999),
    (&["agility", "agl", "agi", "dexterity", "dex", "quickness"], Badge, "Agilité", 9999),
    (&["luck", "luk"], Star, "Chance", 9999),
];
/// Au-delà, la page serait illisible.
const MANY: usize = 10;

pub(crate) fn is_ram(system: &str, a: u32) -> bool {
    match system {
        // Beaucoup de jeux de rôle rangent tout dans la mémoire de la cartouche, ou du lecteur de disquettes.
        "nes" => a < 0x2000 || (0x6000..0x8000).contains(&a),
        "fds" => a < 0x2000 || (0x6000..0xE000).contains(&a),
        "gb" | "gbc" => (0xA000..0xC000).contains(&a) || (0xC000..0xE000).contains(&(a & 0xFFFF)) || a >= 0xFF80 && a < 0x1_0000,
        "sms" | "gg" => a >= 0xC000,
        "md" => a >= 0xFF_0000,
        "snes" => a >> 17 == 0x3F || a >> 20 == 4,
        "gba" => matches!(a >> 24, 2 | 3),
        "psx" => a < 0x20_0000,
        "n64" => a < 0x80_0000,
        _ => false,
    }
}

/// Déduit des codes connus où le jeu range ses valeurs.
fn guess(system: &str, hints: &[Hint], rom: &[u8]) -> Vec<Watch> {
    // Ce que chaque code désigne : intitulé, adresse, forme, et combien il compte.
    // Une adresse écrite noir sur blanc compte plus qu'une adresse déduite.
    const DIRECT: u32 = 3;
    const TRACED: u32 = 2;
    let mut clues: Vec<(String, u32, As, u32)> = vec![];
    // Ce que le jeu donne au départ : moins sûr, car il peut le recopier ailleurs.
    let mut starts: Vec<(String, u32, As, u32)> = vec![];
    for h in hints {
        if h.patches.len() <= 2 && let Some(topic) = learn::opening(&h.name) && WORDS.iter().any(|w| w.0.contains(&topic.as_str())) {
            for p in &h.patches {
                if let Some((at, n, _)) = learn::source(system, rom, p.addr, p.compare).filter(|f| is_ram(system, f.0)) {
                    starts.push((topic.clone(), at, Num(n), TRACED));
                }
            }
            continue;
        }
        let Some((topic, keeps)) = learn::topic(&h.name) else { continue };
        if h.patches.is_empty() || h.patches.len() > 4 || !WORDS.iter().chain(TRAITS).any(|w| w.0.contains(&topic.as_str())) {
            continue;
        }
        let mut bytes: Vec<(u32, u8)> = vec![];
        for p in &h.patches {
            match (p.wide, system) {
                (false, _) => bytes.push((p.addr, p.value as u8)),
                (_, "md" | "n64") => bytes.extend([(p.addr, (p.value >> 8) as u8), (p.addr + 1, p.value as u8)]),
                _ => bytes.extend([(p.addr, p.value as u8), (p.addr + 1, (p.value >> 8) as u8)]),
            }
        }
        bytes.sort();
        // Un code Mega Drive écrit toujours un mot : s'il finit par zéro, la valeur est l'octet de tête.
        if system == "md" && h.patches.len() == 1 && matches!(bytes[..], [(_, 1..), (_, 0)]) {
            bytes.pop();
        }
        // Ce processeur n'écrit jamais un mot à une adresse impaire : seul l'octet faible compte.
        if system == "md" && h.patches.len() == 1 && let [(a, 0), (_, v)] = bytes[..] && a & 1 == 1 {
            bytes = vec![(a, v)];
        }
        if bytes.iter().all(|b| is_ram(system, b.0)) {
            if !bytes.windows(2).all(|p| p[1].0 == p[0].0 + 1) || bytes.len() > 4 {
                continue;
            }
            let n = bytes.len() as u32;
            let how = if n > 1 && bytes.iter().all(|b| b.1 == 9) {
                Digits(n)
            } else if bytes.iter().any(|b| b.1 == 0x99) && bytes.iter().all(|b| b.1 & 15 < 10 && b.1 >> 4 < 10) {
                Bcd(n)
            } else {
                Num(n)
            };
            // « Max HP » écrit souvent le maximum, pas ce qu'il reste.
            let ceiling = h.name.to_lowercase().starts_with("max") && WORDS.iter().any(|w| matches!(w.2, "Énergie" | "Magie") && w.0.contains(&topic.as_str()));
            clues.push((topic, bytes[0].0, how, if ceiling { 1 } else { DIRECT }));
        } else if keeps {
            // Le code change le jeu : l'instruction qu'il neutralise dit où est la valeur.
            for p in &h.patches {
                if let Some((at, n, bcd)) = learn::trace(system, rom, p.addr, p.value, p.compare).filter(|f| is_ram(system, f.0) || system == "nes") {
                    clues.push((topic.clone(), at, if bcd { Bcd(n) } else { Num(n) }, TRACED));
                }
            }
        }
    }
    // Le départ ne parle que si aucun autre code ne le fait.
    for s in starts {
        let same = WORDS.iter().find(|w| w.0.contains(&s.0.as_str())).map_or(&[][..], |w| w.0);
        if !clues.iter().any(|c| same.contains(&c.0.as_str())) {
            clues.push(s);
        }
    }
    let mut out: Vec<Watch> = vec![];
    for (rank, (words, icon, label, limit)) in WORDS.iter().chain(TRAITS).enumerate() {
        if rank == WORDS.len() && !out.iter().any(|w| matches!(w.label, "Expérience" | "Magie")) {
            break;
        }
        // Adresse, forme, voix.
        let mut seen: Vec<(u32, As, u32)> = vec![];
        for (_, at, how, votes) in clues.iter().filter(|c| words.contains(&c.0.as_str())) {
            // Un code peut n'écrire que l'octet faible d'un mot de la Mega Drive.
            let same = |s: &(u32, As, u32)| s.0 == *at || big(system) && s.0 & !1 == *at & !1 && (s.1 == Num(2) && s.0 & 1 == 0 || *how == Num(2) && *at & 1 == 0);
            match seen.iter_mut().find(|s| same(s)) {
                Some(s) => {
                    if *how == Num(2) && *at < s.0 { (s.0, s.1) = (*at, *how) }
                    s.2 += votes;
                    // Un 99 en décimal codé tranche ; un code plus long aussi.
                    if matches!(how, Bcd(_)) { s.1 = *how }
                }
                None => seen.push((*at, *how, *votes)),
            }
        }
        // À voix égales, le premier : les listes les plus fournies viennent d'abord.
        let best = seen.iter().map(|s| s.2).max().unwrap_or(0);
        // Le même code pour chaque ville ou chaque armée : aucune n'est « le joueur ».
        if matches!(*label, "Argent" | "Nourriture" | "Vies") && seen.iter().filter(|s| s.2 == best).count() > 5 {
            continue;
        }
        if let Some(s) = seen.iter().find(|s| s.2 == best) && !out.iter().any(|w| w.at == s.0) {
            let mut s = *s;
            if big(system) && s.1 == Num(2) {
                // L'instruction lue dans le jeu connaît la taille exacte ; à défaut, un code d'un seul octet.
                let near = |c: &&(String, u32, As, u32)| words.contains(&c.0.as_str()) && c.1 & !1 == s.0;
                let traced = clues.iter().filter(near).find(|c| c.3 == TRACED);
                let short = clues.iter().filter(near).find(|c| c.3 != TRACED && c.2 == Num(1) && c.1 == s.0);
                if let Some(c) = traced.or(short) { (s.0, s.1) = (c.1, c.2) }
            }
            let how = match s.1 { Num(n) if matches!(*label, "Énergie" | "Énergie 2" | "Énergie 3" | "Énergie 4" | "Carburant" | "Air") => Gauge(n), h => h };
            out.push(w(*icon, label, s.0, how).limit(*limit));
        }
    }
    out.truncate(MANY);
    out
}

/// Codes qui rendent une valeur illimitée et qui collent vraiment à ce jeu :
/// chacun agit à l'endroit même où la valeur est lue. Rang du code, nom, icône.
pub fn boosts(core: &dyn Core, name: &str, hints: &[Hint]) -> Vec<(usize, &'static str, Icon)> {
    let (id, rom) = (core.info().id, core.memory(Region::Rom));
    if name.contains(" + ") {
        return vec![];
    }
    guess(id, hints, rom).iter().filter_map(|w| {
        let words = WORDS.iter().find(|x| x.2 == w.label)?.0;
        let there = |a: u32| a == w.at || big(id) && a & !1 == w.at & !1;
        hints.iter().position(|h| {
            learn::topic(&h.name).is_some_and(|t| t.1 && words.contains(&t.0.as_str())) && !h.patches.is_empty() && h.patches.len() <= 4
                && h.patches.iter().any(|p| there(p.addr) || learn::trace(id, rom, p.addr, p.value, p.compare).is_some_and(|f| there(f.0)))
        }).map(|i| (i, w.label, w.icon))
    }).collect()
}

/// Un chrono deviné n'est montré qu'après avoir avancé d'une unité par seconde
/// environ : les compteurs internes, eux, courent bien plus vite.
#[derive(Clone, Copy, Default)]
struct Clock { last: Option<u32>, since: u32, good: u8, fast: u8 }
impl Clock {
    /// À appeler quinze fois par seconde ; vrai si c'est bien un chrono.
    fn sees(&mut self, v: Option<u32>) -> bool {
        self.since = self.since.saturating_add(1);
        if let (Some(a), Some(b)) = (self.last, v) && a != b {
            match (a.abs_diff(b), self.since) {
                (1, 8..=45) => self.good = self.good.saturating_add(1),
                (_, 0..6) => self.fast = self.fast.saturating_add(1),
                _ => {}
            }
            self.since = 0;
        }
        self.last = v;
        self.good >= 3 && self.fast < 3
    }
}

/// Une adresse devinée peut servir à tout autre chose : ce qui change sans
/// arrêt n'est ni une vie ni une balle. Cela se cache, et revient une fois calmé.
#[derive(Clone, Copy, Default)]
struct Calm { last: u32, since: u16, noise: u8 }
impl Calm {
    /// À appeler quinze fois par seconde ; vrai si la valeur paraît crédible.
    fn sees(&mut self, v: u32) -> bool {
        if v == self.last {
            self.since = self.since.saturating_add(1);
            if self.since % 8 == 0 { self.noise = self.noise.saturating_sub(1) }
        } else {
            // Quelques changements rapprochés sont normaux : un chargeur vidé, une chute d'énergie.
            self.noise = if self.since < 3 { (self.noise + 1).min(40) } else { self.noise.saturating_sub(1) };
            (self.last, self.since) = (v, 0);
        }
        self.noise < 24
    }
}

/// Bien des jeux comptent en décimal codé : après 9 vient 10 en hexadécimal, soit sept de plus.
/// Les codes publics ne le disent pas ; la valeur le montre en bougeant.
#[derive(Clone, Copy, Default)]
struct Coded { last: Option<u32>, ones: u8, turns: u8, never: bool }
impl Coded {
    /// Vrai si la valeur se lit en décimal codé.
    fn sees(&mut self, v: u32) -> bool {
        self.never |= (0..8).any(|i| v >> (i * 4) & 15 > 9);
        if let Some(was) = self.last.replace(v) && was != v {
            let (low, high) = (was.min(v), was.max(v));
            self.ones = self.ones.saturating_add((high - low == 1) as u8);
            self.turns = self.turns.saturating_add((low & 15 == 9 && high - low == 7) as u8);
        }
        !self.never && (self.turns >= 3 || self.turns > 0 && self.ones >= 3)
    }
}

/// Carte automatique, plus ce qu'on sait lire de ce jeu.
pub struct Known {
    inner: Box<dyn Guide>,
    list: Vec<Watch>,
    items: &'static [(u32, &'static [&'static str])],
    gear: &'static [(&'static str, Icon, &'static [stock::Own])],
    /// Objets déduits des codes connus.
    bag: Bag,
    tick: u32,
    stock: Arc<Vec<Shelf>>,
    zones: Arc<Vec<crate::Zone>>,
    /// Plus haute valeur vue de chaque jauge.
    top: Vec<u32>,
    /// Tenue de chaque valeur devinée.
    calm: Vec<Calm>,
    /// Écriture de chaque valeur devinée, et forme annoncée par les codes.
    coded: Vec<(Coded, As)>,
    /// Dernières valeurs des vies et de l'énergie.
    last: Vec<Option<u32>>,
    /// Dernières valeurs de tout ce qui se perd ou se gagne au contact.
    purse: Vec<Option<u32>>,
    /// Compteurs d'invincibilité ; images depuis un coup vu par eux, puis depuis n'importe quel coup.
    dazes: Vec<Daze>,
    dazed: u8,
    sore: u8,
    status: Status,
    arsenal: Option<&'static Arsenal>,
    /// Équipe et sac d'un jeu de rôle connu.
    rpg: Option<Rpg>,
    beasts: Option<crate::beasts::Beasts>,
    /// Coffres d'un jeu de rôle connu.
    hoard: Option<crate::treasure::Hoard>,
    land: Option<String>,
    lands: HashMap<u64, String>,
    stay: ((u64, Option<String>), u32),
    /// Intitulés vérifiés en jeu : montrés tels quels.
    sure: Vec<&'static str>,
    /// Chrono deviné, à vérifier avant de le montrer.
    clock: Option<Clock>,
    /// Rang dans `Arsenal::list` de chaque objet proposé.
    owned: Vec<usize>,
    fetch: Option<Fetch>,
}

/// Ajoute au compagnon ce qu'on sait lire du jeu, s'il ne le dit pas déjà.
pub fn wrap(inner: Box<dyn Guide>, core: &dyn Core, name: &str, hints: &[Hint]) -> Box<dyn Guide> {
    let (id, title) = (core.info().id, key(name));
    let mut clock = Some(Clock::default());
    let (mut list, items) = match SHEETS.iter().find(|s| s.system.contains(&id) && s.title.contains(&title.as_str())) {
        Some(s) => { clock = None; (s.list.to_vec(), s.items) }
        // Une compilation a plusieurs jeux, dont les adresses se mélangent.
        None if name.contains(" + ") => (vec![], &[][..]),
        None => (guess(id, hints, core.memory(Region::Rom)), &[][..]),
    };
    let sure = correct(id, &names(id, name), &mut list);
    // Deux noms pour le même endroit : un seul dit vrai, et c'est presque toujours le premier.
    let mut seen = vec![];
    list.retain(|w| sure.contains(&w.label) || !matches!(w.how, Num(1) | Gauge(1)) || { let new = !seen.contains(&w.at); seen.push(w.at); new });
    let rpg = if name.contains(" + ") { None } else { Rpg::new(id, core.memory(Region::Rom), &|n| core.file(n)) };
    // L'équipe dit déjà la vie, la magie et le niveau ; le reste, deviné, mêlerait plusieurs personnages.
    if rpg.is_some() {
        list.retain(|w| matches!(w.icon, Money | Coin | Time) || sure.contains(&w.label) && !matches!(w.label, "Énergie" | "Magie" | "Niveau"));
    }
    // L'adresse de l'argent dépend de l'édition, que la fiche reconnaît à la cartouche.
    if let Some((at, n)) = rpg.as_ref().and_then(|r| r.money()) {
        // Une seule bourse : l'autre nombre deviné compte autre chose, comme les jetons d'un casino.
        let one = list.iter().position(|x| x.label == "Argent").or(list.iter().position(|x| x.label == "Pièces")).map(|i| list[i].label);
        list.retain(|x| !matches!(x.label, "Argent" | "Pièces") || Some(x.label) == one);
        match list.iter_mut().find(|x| Some(x.label) == one) {
            Some(x) => *x = w(x.icon, x.label, at, Num(n.into())),
            None => list.push(w(Money, "Argent", at, Num(n.into()))),
        }
    }
    let gear = stock::GEARS.iter().find(|g| g.system.contains(&id) && g.title.contains(&title.as_str())).map_or(&[][..], |g| g.shelves);
    // Une fiche écrite à la main vaut mieux que ce qu'on déduit des codes.
    let mut bag = Bag::new(id, if rpg.is_none() && gear.is_empty() && items.is_empty() && !name.contains(" + ") { hints } else { &[] });
    // Ce qui a déjà sa jauge n'est pas répété.
    bag.forget(|at| list.iter().any(|w| w.at & !1 == at & !1));
    let dazes = if name.contains(" + ") { vec![] } else { dazes(id, hints, core.memory(Region::Rom)) };
    let beasts = if name.contains(" + ") { None } else { crate::beasts::Beasts::new(id, core.memory(Region::Rom), &|n| core.file(n)) };
    if list.is_empty() && gear.is_empty() && bag.is_empty() && dazes.is_empty() && rpg.is_none() && beasts.is_none() {
        return inner;
    }
    let hoard = if name.contains(" + ") { None } else { crate::treasure::Hoard::new(id, core.memory(Region::Rom), &|n| core.file(n)) };
    Box::new(Known { beasts, hoard, land: None, lands: HashMap::new(), stay: Default::default(), rpg, dazes, dazed: 0, sore: 0, bag, sure, clock, gear, tick: 0, stock: Arc::default(), zones: Arc::default(), inner, top: vec![0; list.len()], calm: vec![Calm::default(); list.len()], coded: list.iter().map(|w| (Coded::default(), w.how)).collect(), last: vec![None; list.len()], purse: vec![None; list.len()], list, items, status: Status::default(), owned: vec![], fetch: None,
        arsenal: ARSENALS.iter().find(|a| a.system == id && a.title.contains(&title.as_str())) })
}

impl Known {
    /// Le vrai nom du lieu plutôt que « Lieu 41 ». Une carte regardée de loin garde le nom appris en y passant.
    fn christen(&mut self) {
        let Some(m) = self.status.map.as_mut().filter(|m| m.title.starts_with("Lieu ")) else { return };
        // Une porte passée, la carte d'avant reste un instant : attendre une seconde.
        if m.view.is_none() || self.stay.0 != (m.place, self.land.clone()) { self.stay = ((m.place, self.land.clone()), self.tick) }
        if let Some(n) = self.land.as_ref().filter(|_| self.tick.wrapping_sub(self.stay.1) >= 16) && self.lands.get(&m.place) != Some(n) { self.lands.insert(m.place, n.clone()); }
        if let Some(n) = self.lands.get(&m.place) { m.title.clone_from(n) }
    }

    fn read(&mut self, core: &dyn Core, i: usize) -> Option<String> {
        let x = self.list[i];
        let v = number(core, x.at, x.how)?;
        if v.wrapping_add(x.add) > x.limit {
            return None;
        }
        let max = x.max.and_then(|a| number(core, a, x.how));
        Some(match x.how {
            Name(list) => list.get(v as usize)?.to_string(),
            Gauge(_) => {
                // Un maximum aperçu en un éclair vient du démarrage, pas du joueur.
                if self.calm[i].since >= 6 || self.clock.is_none() {
                    self.top[i] = self.top[i].max(v);
                }
                if self.top[i] == 0 { return None }
                format!("{} %", (v as u64 * 100).div_ceil(self.top[i] as u64).min(100))
            }
            Hearts => {
                let last = byte(core, x.at + 1).filter(|l| *l > 0 || v > 0)?;
                format!("{}{} / {}", (v & 15) + (last >= 0x80) as u32, if (1..0x80).contains(&last) { ",5" } else { "" }, (v >> 4) + 1)
            }
            Part(n) => {
                let max = max.filter(|m| *m > 0 && *m >= v)?;
                let t = format!("{:.2}", v as f32 / n as f32);
                format!("{} / {}", t.trim_end_matches('0').trim_end_matches('.'), max / n)
            }
            _ => match max {
                // Pas encore obtenu.
                Some(0) => return None,
                Some(m) => format!("{} / {m}", v.wrapping_add(x.add)),
                None if x.clock => {
                    // Un nombre compte des secondes ; en chiffres, les minutes sont déjà devant.
                    let v = v.wrapping_add(x.add);
                    let (m, s) = if matches!(x.how, Num(_) | Big(_)) { (v / 60, v % 60) } else { (v / 100, v % 100) };
                    format!("{m}:{s:02}")
                }
                None => (v.wrapping_add(x.add) * x.by).to_string(),
            },
        })
    }
}

/// Compteur d'invincibilité : il part de haut quand le joueur est touché, puis redescend à zéro.
#[derive(Clone, Copy, Default)]
struct Daze { at: u32, was: Option<u8>, falling: bool, proven: bool }
impl Daze {
    /// Vrai si le joueur vient d'être touché.
    fn sees(&mut self, now: Option<u8>) -> bool {
        let was = std::mem::replace(&mut self.was, now);
        let (Some(a), Some(b)) = (was, now) else { return false };
        let struck = a == 0 && b >= 8;
        if struck {
            self.falling = true;
        } else if b > a {
            // Il remonte en route : ce n'est pas un simple compte à rebours.
            (self.falling, self.proven) = (false, false);
        } else if b == 0 && a > 0 {
            // Une remise à zéro d'un coup ne prouve rien.
            self.proven |= std::mem::take(&mut self.falling) && a <= 4;
        }
        struck && self.proven
    }
}

/// Où les codes d'invincibilité rangent leur compteur.
fn dazes(system: &str, hints: &[Hint], rom: &[u8]) -> Vec<Daze> {
    const NOT: [&str; 12] = ["after", "longer", "blink", "star", "enem", "flash", "p2", "player 2", "cpu", "time", "debug", "level"];
    let mut out: Vec<Daze> = vec![];
    for h in hints {
        let n = h.name.to_lowercase();
        if !["invinc", "invuln", "no damage", "t take damage"].iter().any(|t| n.contains(t)) || NOT.iter().any(|t| n.contains(t)) || h.patches.len() > 2 {
            continue;
        }
        for p in &h.patches {
            let at = if is_ram(system, p.addr) { Some(p.addr) } else { learn::trace(system, rom, p.addr, p.value, p.compare).map(|f| f.0).filter(|a| is_ram(system, *a)) };
            if let Some(at) = at && out.len() < 4 && !out.iter().any(|d| d.at == at) {
                out.push(Daze { at, ..Default::default() });
            }
        }
    }
    out
}

impl Known {
    /// Ce que le joueur vient de perdre ou de gagner dit qui il a touché.
    fn feel(&mut self, core: &dyn Core) {
        let mut hurt = false;
        for (i, x) in self.list.iter().enumerate() {
            // Un score monte aussi quand on bat un ennemi.
            if x.clock || matches!(x.icon, Icon::Time | Icon::Place) || x.label == "Score" {
                continue;
            }
            let v = number(core, x.at, x.how).filter(|v| v.wrapping_add(x.add) <= x.limit);
            let (was, body) = (std::mem::replace(&mut self.purse[i], v), matches!(x.icon, Icon::Heart | Icon::Energy | Icon::Life));
            // Une valeur qui bouge sans arrêt ne dit rien.
            if self.clock.is_some() && self.calm[i].since < 6 {
                continue;
            }
            match (was, v) {
                // Le même coup ne compte qu'une fois.
                (Some(a), Some(b)) if b < a && body => if std::mem::take(&mut self.dazed) == 0 { self.inner.felt(true); hurt = true },
                (Some(a), Some(b)) if b > a => self.inner.felt(false),
                _ => {}
            }
        }
        self.dazed = if hurt { 0 } else { self.dazed.saturating_sub(1) };
        self.sore = if hurt { 30 } else { self.sore.saturating_sub(1) };
        for d in &mut self.dazes {
            if d.sees(byte(core, d.at)) && self.sore == 0 {
                self.inner.felt(true);
                (self.dazed, self.sore) = (30, 30);
            }
        }
    }
}

impl Guide for Known {
    fn jumped(&mut self) {
        self.purse.fill(None);
        self.dazes.iter_mut().for_each(|d| d.was = None);
        self.inner.jumped();
    }
    fn update(&mut self, core: &dyn Core, screen: &Frame) {
        if let Some(at) = self.rpg.as_ref().and_then(|r| r.purse(&|a| byte(core, a).unwrap_or(0))) {
            self.list.iter_mut().filter(|x| x.label == "Argent").for_each(|x| x.at = at);
        }
        self.feel(core);
        self.inner.update(core, screen);
        self.status = self.inner.status().clone();
        let mut still = false;
        for i in 0..self.list.len() {
            let sure = self.sure.contains(&self.list[i].label);
            let (coded, how) = &mut self.coded[i];
            if !sure && self.clock.is_some() && let Num(n) | Big(n) = *how && let Some(v) = number(core, self.list[i].at, *how) {
                self.list[i].how = match (coded.sees(v), &*how) { (false, h) => *h, (_, Big(_)) => Pairs(n), _ => Bcd(n) };
            }
            let x = self.list[i];
            if !sure && x.icon == Icon::Time && let Some(c) = &mut self.clock && !c.sees(number(core, x.at, x.how)) {
                continue;
            }
            // Seules les valeurs devinées ont une horloge à vérifier. Un score peut défiler.
            let calm = number(core, x.at, x.how).is_none_or(|v| self.calm[i].sees(v));
            if !sure && self.clock.is_some() && !calm && !matches!(x.icon, Icon::Time) && x.label != "Score" {
                continue;
            }
            // Une énergie vide depuis cinq secondes : le jeu n'a pas commencé, ou ce n'en était pas une.
            if !sure && self.clock.is_some() && matches!(x.how, Gauge(_)) && self.calm[i].last == 0 && self.calm[i].since > 75 {
                continue;
            }
            // Un compteur deviné qui n'a jamais quitté zéro n'apprend rien : il attend d'avoir bougé.
            if !sure && self.clock.is_some() && !matches!(x.how, Gauge(_) | Name(_)) && let Some(v) = number(core, x.at, self.list[i].how) {
                self.top[i] = self.top[i].max(v.wrapping_add(x.add));
                if self.top[i] == 0 {
                    still = true;
                    continue;
                }
            }
            if let Some(value) = self.read(core, i) {
                self.status.facts.push(Fact { icon: self.list[i].icon, label: self.list[i].label, value });
            }
        }
        // Le vrai nom du lieu, quand on le connaît, vaut mieux qu'un numéro.
        if let Some(f) = self.status.facts.iter().find(|f| f.icon == Icon::Place) && let Some(m) = self.status.map.as_mut().filter(|m| m.view.is_some()) {
            // « 1 » seul ne dirait rien : « Monde 1 ».
            m.title = if f.value.bytes().all(|b| b.is_ascii_digit()) { format!("{} {}", f.label, f.value) } else { f.value.clone() };
        }
        let read = |a| byte(core, a).unwrap_or(0);
        if let Some(r) = &self.rpg {
            self.status.team = r.team(&read);
        }
        // La liste est là dès le démarrage ; les ennemis présents, seulement quand une partie est ouverte.
        let open = self.rpg.is_none() || !self.status.team.is_empty();
        if let Some(b) = &mut self.beasts {
            let levels: Vec<u32> = self.status.team.iter().map(|m| m.level as u32).filter(|l| *l > 0).collect();
            if !levels.is_empty() { b.follow((levels.iter().sum::<u32>() / levels.len() as u32) as u8) }
            self.status.foes = if open { b.foes(&read) } else { vec![] };
            self.status.live = b.live();
            self.status.beasts = b.list(&read).clone();
        }
        // Deux fois par seconde suffisent.
        if self.tick % 8 == 0 {
            if let Some(h) = &self.hoard {
                let closed = if self.rpg.is_some() { self.status.team.is_empty() } else { self.status.facts.is_empty() };
                self.zones = if closed { Arc::default() } else { Arc::new(h.zones(self.rpg.as_ref(), &read)) };
                self.land = if closed { None } else { h.place(&read).map(String::from) };
            }
            // Tant que la partie n'est pas ouverte, il n'y a rien à lire.
            let closed = core.info().id == "n64" && [OCARINA, MAJORA, PAPER].iter().all(|a| byte(core, *a).is_none());
            let mut all = stock::fill(if closed { &[] } else { self.gear }, read);
            if let Some(r) = self.rpg.as_ref().filter(|_| !self.status.team.is_empty()) {
                all.extend(r.shelves(&read));
            }
            all.extend(self.bag.shelves(read));
            if !self.items.is_empty() {
                all.insert(all.len().min(1), Shelf { title: "Objets", icon: Icon::Bag, things: self.items.iter().map(|(a, names)| {
                    let v = read(*a) as usize;
                    // Une valeur de plus que les noms : une quantité.
                    let name = v.checked_sub(1).map_or(names[0], |v| names[v.min(names.len() - 1)]);
                    Thing::found(name, v > 0 && v != 0xFF)
                }).collect() });
            }
            // Rien du tout : écran titre, ou partie pas encore chargée. Un inventaire vide se montre dès que la partie est lue.
            if self.status.facts.is_empty() && !still && self.status.team.is_empty() && (!self.list.is_empty() || !all.iter().any(|s| s.things.iter().any(|t| t.have))) {
                all.clear();
            }
            self.stock = Arc::new(all);
        }
        self.tick = self.tick.wrapping_add(1);
        self.status.stock = self.stock.clone();
        if self.hoard.is_some() { self.status.zones = self.zones.clone() }
        self.christen();
        if let Some(a) = self.arsenal {
            let read = |at| byte(core, at).unwrap_or(0);
            self.owned = if self.status.facts.is_empty() && !still { vec![] } else { (0..a.list.len()).filter(|i| a.list[*i].3 == 0 || read(a.list[*i].2) & a.list[*i].3 != 0).collect() };
            self.status.hands = a.hands;
            self.status.picks = self.owned.iter().map(|i| Pick { name: a.list[*i].1.into(), on: (a.list[*i].0 == read(a.at)).then_some(a.hands[0]) }).collect();
        }
    }
    fn pace(&mut self, core: &dyn Core) {
        self.inner.pace(core);
        let s = self.inner.status();
        if s.smooth && let (Some(m), Some(n)) = (&mut self.status.map, &s.map) {
            m.marks.clone_from(&n.marks);
            m.view = n.view;
        }
    }
    fn order(&mut self, o: Order) {
        if let (Order::Pick(i, _), Some(a)) = (o, self.arsenal) && let Some(n) = self.owned.get(i) {
            self.fetch = Some(Fetch { want: a.list[*n].0, held: 0, rest: 0, button: Button::A, left: 900, done: false });
        } else {
            self.inner.order(o);
        }
    }
    fn status(&self) -> &Status {
        &self.status
    }
    fn hit(&mut self, core: &dyn Core) -> bool {
        let mut hit = false;
        for (x, last) in self.list.iter().zip(&mut self.last) {
            if !matches!(x.icon, Icon::Heart | Icon::Energy | Icon::Life) {
                continue;
            }
            let v = number(core, x.at, x.how).filter(|v| v.wrapping_add(x.add) <= x.limit);
            hit |= matches!((*last, v), (Some(a), Some(b)) if b < a);
            *last = v;
        }
        hit
    }
    fn drive(&mut self, core: &dyn Core, pad: &mut Pad) -> bool {
        let (Some(mut f), Some(a)) = (self.fetch.take(), self.arsenal) else { return self.inner.drive(core, pad) };
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 {
            return false;
        }
        if f.held > 0 {
            f.held -= 1;
            pad.set(f.button, true);
        } else if f.rest > 0 {
            f.rest -= 1;
        } else {
            let read = |at| byte(core, at).unwrap_or(0);
            let (found, playing) = (read(a.at) == f.want, a.play.1.contains(&read(a.play.0)));
            (f.button, f.held, f.rest) = match a.how {
                How::Cycle(b) if playing && !found => (b, 4, 8),
                // Le menu met un moment à descendre, puis à remonter.
                How::Menu(at, open) if read(at) == open => if found { (Button::Start, 4, 50) } else { (Button::Right, 4, 10) },
                How::Menu(..) if playing && !found => (Button::Start, 4, 60),
                _ => { f.done = true; (f.button, 0, 0) }
            };
        }
        f.left = f.left.saturating_sub(1);
        if f.left > 0 && !f.done {
            self.fetch = Some(f);
        }
        true
    }
    fn places(&self) -> Vec<(u64, crate::Picture)> {
        self.inner.places()
    }
    fn look(&mut self, place: Option<u64>) {
        self.inner.look(place);
        self.status.map = self.inner.status().map.clone();
        self.christen();
    }
    fn save(&mut self) -> Option<Vec<u8>> {
        self.inner.save()
    }
    fn load(&mut self, data: &[u8]) {
        self.inner.load(data);
        self.status = self.inner.status().clone();
    }
}

/// Comment une valeur est lue, corrections d'abord : « -1 x10 m Num(2) ».
fn told(w: &Watch) -> String {
    let add = if w.add != 0 { format!("{:+} ", w.add as i32) } else { String::new() };
    let by = if w.by != 1 { format!("x{} ", w.by) } else { String::new() };
    format!("{add}{by}{}{:?}", if w.clock { "m " } else { "" }, w.how)
}

/// Pour les outils de contrôle : un octet de la mémoire du jeu, à l'adresse que donnent les codes.
#[doc(hidden)]
pub fn peek(core: &dyn Core, a: u32) -> Option<u8> {
    byte(core, a)
}

/// Pour les outils de contrôle : la valeur dont parle un code, et s'il l'empêche de baisser.
#[doc(hidden)]
pub fn subject(code: &str) -> Option<(&'static str, bool)> {
    let (t, keeps) = learn::topic(code)?;
    WORDS.iter().find(|w| w.0.contains(&t.as_str())).map(|w| (w.2, keeps))
}

/// Les jeux qui ont leur propre compagnon, par leur nom : consoles, titres réduits, ce qui sera montré.
type Famous = (&'static [&'static str], &'static [&'static str], &'static [(&'static str, Icon)]);
const PARTY: &[(&str, Icon)] = &[("Équipe", Heart), ("Sac", Icon::Bag)];
const MONSTERS: &[(&str, Icon)] = &[("Équipe", Ball), ("Sac", Icon::Bag), ("Pokédex", Book), ("Combats", Star)];
const LEGEND: &[(&str, Icon)] = &[("Cœurs", Heart), ("Objets", Icon::Bag), ("Coffres", Key)];
const STARS: &[Famous] = &[
    (&["snes"], &["chronotrigger", "finalfantasyiii", "finalfantasyii", "earthbound", "secretofmana", "secretofevermore", "lufiaii", "lufiaiiriseofsinistrals", "lufia", "supermariorpglegendofsevenstars", "finalfantasymysticquest", "mysticquestlegend", "soulblazer", "illusionoftime", "illusionofgaia", "breathoffireii"], PARTY),
    (&["gba"], &["goldensun", "goldensunlostage", "goldensunlageperdu", "finalfantasyivadvance", "finalfantasyvadvance", "finalfantasyviadvance"], PARTY),
    (&["gba"], &["fireemblem", "fireemblemsacredstones"], &[("Équipe", Heart)]),
    (&["gb", "gbc", "gba"], &["pokemonversion", "pokemonred", "pokemonblue", "pokemonyellow", "pokemongold", "pokemonsilver", "pokemoncrystal", "pokemonruby", "pokemonsapphire", "pokemonemerald", "pokemonfirered", "pokemonleafgreen"], MONSTERS),
    (&["gb", "gbc"], &["legendofzeldalinksawakening", "legendofzeldaoracleof"], LEGEND),
];

fn star(system: &str, name: &str) -> Option<&'static [(&'static str, Icon)]> {
    // Une copie sans licence ou une compilation n'en garde souvent que le nom.
    if name.contains("(Unl)") || name.contains("in-1") || name.contains(" + ") { return None }
    let (title, away) = (key(name), |l: &[&str]| l.iter().any(|l| name.contains(l)));
    // Un titre de Pokémon ou de Zelda continue par le nom de la version.
    let s = STARS.iter().find(|s| s.0.contains(&system) && s.1.iter().any(|t| if s.2.len() > 2 { title.starts_with(t) } else { title == *t }))?;
    // Les fiches sont celles des cartouches américaines et françaises.
    let other = away(&["(Japan", "(Korea", "(China", "(Taiwan"]) || system != "gba" && away(&["(Germany", "(Spain", "(Italy"]);
    (!other).then_some(s.2)
}

/// Ce que le compagnon devrait montrer de ce jeu, d'après son nom et ses codes connus : le jeu n'est pas ouvert.
pub fn foresee(system: &str, name: &str, hints: &[Hint]) -> Vec<(&'static str, Icon)> {
    offers(system, name, hints, &[], star(system, name))
}

/// Un des jeux que le compagnon connaît à fond : équipe, sac ou équipement complet.
pub fn complete(system: &str, name: &str) -> bool {
    let title = key(name);
    star(system, name).is_some() || stock::GEARS.iter().any(|g| g.system.contains(&system) && g.title.contains(&title.as_str()))
}

/// La même chose, une fois le jeu ouvert : pour contrôler `foresee`.
#[doc(hidden)]
pub fn offered(core: &dyn Core, name: &str, hints: &[Hint]) -> Vec<(&'static str, Icon)> {
    let (id, rom) = (core.info().id, core.memory(Region::Rom));
    let own = if crate::pokemon::detect(core).is_some() || crate::pokemon3::detect(core).is_some() { Some(MONSTERS) }
        else if crate::zelda::detect(core).is_some() { Some(LEGEND) }
        else { Rpg::new(id, rom, &|n| core.file(n)).map(|r| if r.carries() { PARTY } else { &PARTY[..1] }) };
    offers(id, name, hints, rom, own)
}

fn offers(system: &str, name: &str, hints: &[Hint], rom: &[u8], own: Option<&[(&'static str, Icon)]>) -> Vec<(&'static str, Icon)> {
    let (title, several) = (key(name), name.contains(" + "));
    let mut out = own.filter(|_| !several).map_or(vec![], |o| o.to_vec());
    // Ces deux familles disent tout elles-mêmes.
    if out.len() > 2 { return out }
    let sheet = SHEETS.iter().find(|s| s.system.contains(&system) && s.title.contains(&title.as_str()));
    let mut list = match sheet { Some(s) => s.list.to_vec(), None if several => vec![], None => guess(system, hints, rom) };
    correct(system, &names(system, name), &mut list);
    if !out.is_empty() { list.retain(|w| matches!(w.icon, Money | Coin)) }
    for w in &list {
        if !out.iter().any(|o| o.0 == w.label) { out.push((w.label, w.icon)) }
    }
    let gear = stock::GEARS.iter().any(|g| g.system.contains(&system) && g.title.contains(&title.as_str()));
    if own.is_none() && (gear || sheet.is_some_and(|s| !s.items.is_empty()) || sheet.is_none() && !several && !Bag::new(system, hints).is_empty()) {
        out.push(("Objets", Icon::Bag));
    }
    out
}

/// Pour les outils de contrôle : ce qui serait lu, où, sur combien d'octets,
/// et si c'est écrit à la main plutôt que déduit des codes.
#[doc(hidden)]
pub fn sources(core: &dyn Core, name: &str, hints: &[Hint]) -> (bool, Vec<(&'static str, u32, String)>) {
    let (id, title) = (core.info().id, key(name));
    let show = |l: &[Watch]| l.iter().map(|w| (w.label, w.at, told(w))).collect();
    match SHEETS.iter().find(|s| s.system.contains(&id) && s.title.contains(&title.as_str())) {
        Some(s) => (true, show(s.list)),
        None => {
            let mut l = guess(id, hints, core.memory(Region::Rom));
            correct(id, &names(id, name), &mut l);
            (false, show(&l))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zelda_is_found_wherever_it_sits() {
        for (word, game, at, base) in [(b"ZELDAZ", OCARINA, 0x1C, 0x11_A5D0u32), (b"ZELDAZ", OCARINA, 0x1C, 0x11_8958), (b"ZELDA3", MAJORA, 0x24, 0x1E_6B50)] {
            let mut ram = vec![0u8; 0x80_0000];
            assert_eq!(legend(&ram, game + 0x30), None);
            for (i, c) in word.iter().enumerate() { ram[(base + at + i as u32 ^ 3) as usize] = *c }
            assert_eq!(legend(&ram, game + 0x30), Some(base + 0x30));
        }
    }

    #[test]
    fn lists_follow_the_country() {
        assert!(same_land("n64", "Super Mario 64 (E) (V1.0)", "Super Mario 64 (Europe) (En,Fr,De)"));
        assert!(!same_land("n64", "Super Mario 64 (USA)", "Super Mario 64 (Europe) (En,Fr,De)"));
        assert!(same_land("psx", "Final Fantasy VII (USA) (GameShark)", "Final Fantasy VII (Disc 1)"));
        assert!(!same_land("psx", "Final Fantasy VII (France) (Disc 1) (Game Buster)", "Final Fantasy VII (Disc 1)"));
        assert!(same_land("snes", "Chrono Trigger (USA)", "Chrono Trigger (France)"));
    }

    #[test]
    fn the_same_game_under_another_name_is_found() {
        assert_eq!(names("nes", "Shadow Warriors - Ninja Gaiden (Europe)"), ["shadowwarriorsninjagaiden", "ninjagaiden"]);
        assert_eq!(names("gb", "Shadow Warriors (Europe)"), ["shadowwarriors", "ninjagaidenshadow"]);
        assert_eq!(names("snes", "Super Metroid (Europe)"), ["supermetroid"]);
        for l in include_str!("noms.txt").lines().filter(|l| !l.starts_with('#')) {
            let c: Vec<&str> = l.split('|').collect();
            assert!(c.len() == 3 && !key(c[1]).is_empty() && !key(c[2]).is_empty() && key(c[1]) != key(c[2]), "{l}");
        }
        assert_eq!((heading("#Zelda (USA)"), heading("# of Lives\t7E0010")), (Some("Zelda (USA)"), None));
    }

    #[test]
    fn a_game_is_announced_by_its_name() {
        let says = |sys, name| foresee(sys, name, &[]).iter().map(|o| o.0).collect::<Vec<_>>();
        assert!(says("gb", "Pokemon - Version Rouge (France)").contains(&"Équipe"));
        assert_eq!(says("snes", "Chrono Trigger (USA)")[..2], ["Équipe", "Sac"]);
        assert!(complete("gba", "Legend of Zelda, The - The Minish Cap (Europe)") && complete("gbc", "Legend of Zelda, The - Oracle of Ages (USA)"));
        // Copies, compilations et langues dont on n'a pas la fiche.
        for n in ["Pokemon Red-Blue 2-in-1 (Unl)", "Pokemon - Sapphire Version (USA) (Unl)", "Pocket Monsters - Aka (Japan)"] { assert!(!complete("gb", n), "{n}") }
        assert!(!complete("snes", "Secret of Mana (Germany)") && !complete("snes", "Super Mario World (USA)"));
        assert!(says("nes", "Jeu inconnu").is_empty());
    }

    #[test]
    fn checked_values_are_well_formed() {
        for l in FOUND.lines().chain(CHECKED.lines()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let c: Vec<_> = l.split('|').collect();
            assert!(c.len() == 4 && !key(c[1]).is_empty(), "{l}");
            assert!(c[3] == "-" || c[3].strip_prefix('=').is_some_and(|n| n.parse::<i32>().is_ok()) || place(c[3]).is_some(), "{l}");
            assert!(WORDS.iter().chain(TRAITS).any(|w| w.2 == c[2]) || matches!(c[2], "Lignes" | "Monde" | "Tours" | "Position" | "Vitesse"), "{l}");
        }
        let mut l = vec![w(Life, "Vies", 1, Num(1)), w(Money, "Argent", 0xC0E1, Num(1))];
        assert_eq!(correct("gb", &["atomicpunk".into()], &mut l), ["Argent"]);
        assert_eq!((l[1].at, l[1].how), (0xC0E0, Num(2)));
    }

    fn hint(name: &str, sys: &str, code: &str) -> Hint {
        Hint { name: name.into(), patches: emu_core::cheat::parse(sys, code).unwrap() }
    }

    #[test]
    fn reads_the_cartridge_memory_and_not_the_maximum() {
        let l = guess("nes", &[hint("Max HP", "nes", "6012:FF"), hint("Infinite HP", "nes", "6010:FF"), hint("Max Gold", "nes", "601C:FF+601D:FF")], &[]);
        assert_eq!(l.iter().map(|w| (w.label, w.at)).collect::<Vec<_>>(), [("Énergie", 0x6010), ("Argent", 0x601C)]);
        // Une ville parmi d'autres.
        let l: Vec<Hint> = (0..8).map(|n| hint("Max Gold", "nes", &format!("70{n}0:FF"))).collect();
        assert!(guess("nes", &l, &[]).is_empty());
    }

    #[test]
    fn invincibility_timers_tell_when_the_player_is_hit() {
        let l = dazes("nes", &[hint("Invincibility", "nes", "0055:10"), hint("Invincibility After Getting Hit", "nes", "0066:10")], &[]);
        assert_eq!(l.iter().map(|d| d.at).collect::<Vec<_>>(), [0x55]);
        let mut d = l[0];
        let mut hits = 0;
        // Le premier compte à rebours prouve l'adresse, le second parle.
        for _ in 0..2 {
            hits += [0, 0, 60].iter().map(|v| Some(*v)).chain((0..60).rev().map(Some)).filter(|v| d.sees(*v)).count();
        }
        assert_eq!(hits, 1);
        // Un compteur qui va dans les deux sens ne prouve rien.
        let mut e = l[0];
        assert!(!(0..400u32).any(|n| e.sees(Some((n * 7 % 50) as u8))));
    }

    #[test]
    fn learns_from_codes() {
        let l = guess("nes", &[hint("Infinite Lives", "nes", "0075:63"), hint("Infinite Lives", "nes", "0040:09"), hint("Infinite Lives P1", "nes", "0040:03"),
            hint("Infinite Lives", "nes", "SXIOPO"), hint("Start With 9 Lives", "nes", "0011:09"), hint("Infinite Gold", "nes", "0050:99+0051:99")], &[]);
        assert_eq!(l.iter().map(|w| (w.label, w.at, w.how)).collect::<Vec<_>>(), [("Vies", 0x40, Num(1)), ("Argent", 0x50, Bcd(2))]);
        // « Level » n'est celui du héros que dans un jeu de rôle.
        let [a, b] = [hint("Max Level", "nes", "0060:63"), hint("Max Experience", "nes", "0070:FF+0071:FF")];
        let two = [Hint { name: a.name.clone(), patches: a.patches.clone() }, b];
        assert!(guess("nes", &[a], &[]).is_empty());
        assert_eq!(guess("nes", &two, &[]).iter().map(|w| w.label).collect::<Vec<_>>(), ["Expérience", "Niveau"]);
    }

    #[test]
    fn believes_only_real_clocks() {
        let run = |step: u32| { let mut c = Clock::default(); (0..200u32).map(|i| c.sees(Some(300 - i / step))).last().unwrap() };
        assert!(run(15) && !run(1) && !run(120));
    }

    #[test]
    fn sheet_titles_are_already_reduced() {
        for t in SHEETS.iter().flat_map(|s| s.title) {
            assert_eq!(key(t), *t);
        }
        assert_eq!(key("Legend of Zelda, The - A Link to the Past (USA)"), "legendofzeldaalinktopast");
    }

    #[test]
    fn sees_how_a_number_is_written() {
        let run = |f: &dyn Fn(u32) -> u32| { let mut c = Coded::default(); (0..14).map(|i| c.sees(f(25 - i))).last().unwrap() };
        assert!(run(&|n| n / 10 * 16 + n % 10), "décimal codé");
        assert!(!run(&|n| n), "nombre ordinaire");
        // Un gain de sept points ne suffit pas.
        let mut c = Coded::default();
        assert!(![9, 16, 16, 20].map(|v| c.sees(v)).contains(&true));
    }

    #[test]
    fn hides_what_never_stops_moving() {
        let mut c = Calm::default();
        assert!((0..20).all(|n| c.sees(20 - n)), "un chargeur qui se vide reste affiché");
        assert!((0..60).map(|n| c.sees(n * 7 % 13)).last() == Some(false));
        assert!((0..400).map(|_| c.sees(3)).last() == Some(true));
    }
}
