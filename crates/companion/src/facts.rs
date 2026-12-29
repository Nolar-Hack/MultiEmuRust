//! Vies, énergie, argent… lus en mémoire et ajoutés à la carte automatique.
//! Les grands classiques ont leur fiche ; pour les autres jeux, l'adresse est
//! déduite des codes de triche connus : « Infinite Lives » dit où sont les vies.

use crate::{Fact, Guide, Icon, Order, Pick, Shelf, Status, Thing, stock};
use std::sync::Arc;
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

#[derive(Clone, Copy, PartialEq, Debug)]
enum As {
    /// Nombre de tant d'octets, dans l'ordre du processeur.
    Num(u32),
    Bcd(u32),
    /// Le même, dont le dernier chiffre ne compte pas.
    Tens(u32),
    /// Un chiffre par octet, le plus fort d'abord.
    Digits(u32),
    /// Fractions : tant d'unités par cœur.
    Part(u32),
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
    /// Au-delà, la valeur n'a pas de sens : écran titre, autre version du jeu.
    limit: u32,
}

const fn w(icon: Icon, label: &'static str, at: u32, how: As) -> Watch {
    Watch { icon, label, at, how, max: None, add: 0, limit: 99_999_999 }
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
        system: "snes", title: &["legendofzeldaalinktopast", "zeldanodensetsukamigaminotriforce"], at: 0x7E0202, play: (0x7E0010, &[7, 9]), how: How::Menu(0x7E0010, 0x0E), hands: &[Button::Y], list: &[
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
    Sheet { system: &["nes"], title: &["supermariobros"], items: &[], list: &[
        w(Life, LIVES, 0x75A, Num(1)).add(1).limit(99), w(Coin, "Pièces", 0x75E, Num(1)).limit(99),
        w(Place, "Monde", 0x75F, Num(1)).add(1).limit(8), w(Time, "Temps", 0x7F8, Digits(3)),
    ] },
    Sheet { system: &["nes"], title: &["supermariobros3"], items: &[], list: &[
        w(Life, LIVES, 0x736, Num(1)).limit(99), w(Coin, "Pièces", 0x7DA2, Num(1)).limit(99), w(Place, "Monde", 0x727, Num(1)).add(1).limit(8),
    ] },
    Sheet { system: &["nes", "fds"], title: &["legendofzelda", "zeldanodensetsu1hyrulefantasy", "zeldanodensetsuhyrulefantasy"], items: &[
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
    ] },
    Sheet { system: &["snes"], title: &["supercastlevaniaiv"], items: &[], list: &[
        w(Life, LIVES, 0x7C, Bcd(1)), w(Heart, "Cœurs", 0x13F2, Bcd(1)), w(Energy, "Énergie", 0x13F4, Gauge(1)),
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
    Sheet { system: &["snes"], title: &["legendofzeldaalinktopast", "zeldanodensetsukamigaminotriforce"], items: &[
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
    Sheet { system: &["md"], title: &["sonichedgehog", "sonichedgehog2", "sonichedgehog3", "sonicknuckles", "sonicandknuckles", "sonic3knuckles"], items: &[], list: SONIC },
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
    Sheet { system: &["gba"], title: &["goldensun"], items: &[], list: &[w(Money, "Pièces", 0x2000250, Num(4)).limit(9_999_999)] },
];

/// Octet vu par le processeur, sans effet sur le jeu.
fn byte(core: &dyn Core, a: u32) -> Option<u8> {
    let (region, i) = match core.info().id {
        "nes" | "fds" if a < 0x2000 => (Region::Ram, a & 0x7FF),
        "nes" | "fds" => (Region::SaveRam, a.checked_sub(0x6000)?),
        "gb" | "gbc" if a >= 0xFF80 && a < 0x1_0000 => (Region::High, a & 0x7F),
        "gb" | "gbc" if a >= 0xC000 => (Region::Ram, match a & 0x1FFF { o if o < 0x1000 => o, o => (a >> 16).max(1) << 12 | o & 0xFFF }),
        "gb" | "gbc" => (Region::SaveRam, a.checked_sub(0xA000)?),
        "sms" | "gg" => (Region::Ram, a.checked_sub(0xC000)? & 0x1FFF),
        "md" => (Region::Ram, a & 0xFFFF),
        "snes" => (Region::Ram, if a >> 17 == 0x3F { a & 0x1_FFFF } else { a & 0x1FFF }),
        "gba" if a >> 24 == 2 => (Region::Ram, a & 0x3_FFFF),
        "gba" if a >> 24 == 3 => (Region::High, a & 0x7FFF),
        _ => return None,
    };
    core.memory(region).get(i as usize).copied()
}

fn number(core: &dyn Core, at: u32, how: As) -> Option<u32> {
    let big = core.info().id == "md";
    let get = |n: u32| (0..n).try_fold(0u32, |v, i| Some(v << 8 | byte(core, at + if big { i } else { n - 1 - i })? as u32));
    Some(match how {
        Num(n) | Gauge(n) => get(n)?,
        Part(_) | Name(_) => get(1)?,
        Bcd(n) => {
            let v = get(n)?;
            (0..n * 2).rev().try_fold(0, |x, i| Some(v >> (4 * i) & 15).filter(|d| *d < 10).map(|d| x * 10 + d))?
        }
        Tens(n) => number(core, at, Bcd(n))? / 10,
        Digits(n) => (0..n).try_fold(0, |x, i| byte(core, at + i).filter(|d| *d < 10).map(|d| x * 10 + d as u32))?,
    })
}

/// Mots des codes publics, et ce qu'ils désignent.
const WORDS: &[(&[&str], Icon, &str, u32)] = &[
    (&["lives", "life counter"], Life, "Vies", 99),
    (&["health", "energy", "life", "hp", "hit points", "power", "vitality", "stamina"], Energy, "Énergie", 65_000),
    (&["rings"], Ring, "Anneaux", 999),
    (&["money", "gold", "cash", "gil", "rupees", "gp", "zenny", "dollars", "credits (money)"], Money, "Argent", 9_999_999),
    (&["coins"], Coin, "Pièces", 9999),
    (&["bombs", "bomb", "grenades", "smart bombs"], Bomb, "Bombes", 999),
    (&["ammo", "bullets", "missiles", "arrows", "shurikens", "rockets", "shots", "weapon energy", "weapon power"], Ammo, "Munitions", 999),
    (&["magic", "mp", "magic power", "mana", "psi"], Energy, "Magie", 9999),
    (&["hearts"], Heart, "Cœurs", 999),
    (&["keys"], Key, "Clés", 99),
    (&["credits", "continues"], Badge, "Crédits", 99),
];

fn is_ram(system: &str, a: u32) -> bool {
    match system {
        "nes" | "fds" => a < 0x2000,
        "gb" | "gbc" => (0xC000..0xE000).contains(&(a & 0xFFFF)) || a >= 0xFF80 && a < 0x1_0000,
        "sms" | "gg" => a >= 0xC000,
        "md" => a >= 0xFF_0000,
        "snes" => a >> 17 == 0x3F,
        "gba" => matches!(a >> 24, 2 | 3),
        _ => false,
    }
}

/// Déduit des codes connus où le jeu range ses valeurs.
fn guess(system: &str, hints: &[Hint]) -> Vec<Watch> {
    let mut out = vec![];
    for (words, icon, label, limit) in WORDS {
        // Adresse, forme, voix.
        let mut seen: Vec<(u32, As, u32, u32)> = vec![];
        for h in hints {
            let name = h.name.to_lowercase();
            let name = name.trim().trim_end_matches("(p1)").trim_end_matches("(player 1)").trim_end_matches(" p1").trim_end_matches(" player 1").trim_start_matches("p1 ").trim();
            let what = ["infinite ", "inf. ", "inf ", "unlimited "].iter().find_map(|p| name.strip_prefix(p));
            if !what.is_some_and(|x| words.contains(&x)) || h.patches.is_empty() || h.patches.len() > 4 {
                continue;
            }
            let mut bytes: Vec<(u32, u8)> = vec![];
            for p in &h.patches {
                match (p.wide, system) {
                    (false, _) => bytes.push((p.addr, p.value as u8)),
                    (_, "md") => bytes.extend([(p.addr, (p.value >> 8) as u8), (p.addr + 1, p.value as u8)]),
                    _ => bytes.extend([(p.addr, p.value as u8), (p.addr + 1, (p.value >> 8) as u8)]),
                }
            }
            bytes.sort();
            if !bytes.iter().all(|b| is_ram(system, b.0)) || !bytes.windows(2).all(|p| p[1].0 == p[0].0 + 1) || bytes.len() > 4 {
                continue;
            }
            let n = bytes.len() as u32;
            let how = if n > 1 && bytes.iter().all(|b| b.1 == 9) {
                Digits(n)
            } else if bytes.iter().any(|b| b.1 == 0x99) && bytes.iter().all(|b| b.1 & 15 < 10 && b.1 >> 4 < 10) {
                Bcd(n)
            } else if *label == "Énergie" {
                Gauge(n)
            } else {
                Num(n)
            };
            let code = bytes.iter().fold(0, |v, b| v.max(b.1 as u32));
            match seen.iter_mut().find(|s| s.0 == bytes[0].0) {
                Some(s) => {
                    s.2 += 1;
                    // Un 99 en décimal codé tranche ; un code plus long aussi.
                    if matches!(how, Bcd(_)) { s.1 = how }
                }
                None => seen.push((bytes[0].0, how, 1, code)),
            }
        }
        // À voix égales, le premier : les listes les plus fournies viennent d'abord.
        let best = seen.iter().map(|s| s.2).max().unwrap_or(0);
        if let Some(s) = seen.iter().find(|s| s.2 == best) {
            out.push(w(*icon, label, s.0, s.1).limit(*limit));
        }
    }
    out
}

/// Carte automatique, plus ce qu'on sait lire de ce jeu.
pub struct Known {
    inner: Box<dyn Guide>,
    list: Vec<Watch>,
    items: &'static [(u32, &'static [&'static str])],
    gear: &'static [(&'static str, Icon, &'static [stock::Own])],
    tick: u32,
    stock: Arc<Vec<Shelf>>,
    /// Plus haute valeur vue de chaque jauge.
    top: Vec<u32>,
    /// Dernières valeurs des vies et de l'énergie.
    last: Vec<Option<u32>>,
    status: Status,
    arsenal: Option<&'static Arsenal>,
    /// Rang dans `Arsenal::list` de chaque objet proposé.
    owned: Vec<usize>,
    fetch: Option<Fetch>,
}

/// Ajoute au compagnon ce qu'on sait lire du jeu, s'il ne le dit pas déjà.
pub fn wrap(inner: Box<dyn Guide>, core: &dyn Core, name: &str, hints: &[Hint]) -> Box<dyn Guide> {
    let (id, title) = (core.info().id, key(name));
    let (list, items) = match SHEETS.iter().find(|s| s.system.contains(&id) && s.title.contains(&title.as_str())) {
        Some(s) => (s.list.to_vec(), s.items),
        // Une compilation a plusieurs jeux, dont les adresses se mélangent.
        None if name.contains(" + ") => (vec![], &[][..]),
        None => (guess(id, hints), &[][..]),
    };
    let gear = stock::GEARS.iter().find(|g| g.system.contains(&id) && g.title.contains(&title.as_str())).map_or(&[][..], |g| g.shelves);
    if list.is_empty() && gear.is_empty() {
        return inner;
    }
    Box::new(Known { gear, tick: 0, stock: Arc::default(), inner, top: vec![0; list.len()], last: vec![None; list.len()], list, items, status: Status::default(), owned: vec![], fetch: None,
        arsenal: ARSENALS.iter().find(|a| a.system == id && a.title.contains(&title.as_str())) })
}

impl Known {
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
                self.top[i] = self.top[i].max(v);
                if self.top[i] == 0 { return None }
                format!("{} %", (v * 100).div_ceil(self.top[i]))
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
                None => v.wrapping_add(x.add).to_string(),
            },
        })
    }
}

impl Guide for Known {
    fn update(&mut self, core: &dyn Core, screen: &Frame) {
        self.inner.update(core, screen);
        self.status = self.inner.status().clone();
        for i in 0..self.list.len() {
            if let Some(value) = self.read(core, i) {
                self.status.facts.push(Fact { icon: self.list[i].icon, label: self.list[i].label, value });
            }
        }
        // Le vrai nom du lieu, quand on le connaît, vaut mieux qu'un numéro.
        if let Some(f) = self.status.facts.iter().find(|f| f.icon == Icon::Place) && let Some(m) = self.status.map.as_mut().filter(|m| m.view.is_some()) {
            m.title = f.value.clone();
        }
        // Deux fois par seconde suffisent.
        if self.tick % 8 == 0 {
            let read = |a| byte(core, a).unwrap_or(0);
            let mut all = stock::fill(self.gear, read);
            if !self.items.is_empty() {
                all.insert(all.len().min(1), Shelf { title: "Objets", icon: Icon::Bag, things: self.items.iter().map(|(a, names)| {
                    let v = read(*a) as usize;
                    // Une valeur de plus que les noms : une quantité.
                    let name = v.checked_sub(1).map_or(names[0], |v| names[v.min(names.len() - 1)]);
                    Thing::found(name, v > 0 && v != 0xFF)
                }).collect() });
            }
            // Rien du tout : écran titre, ou partie pas encore chargée.
            if !all.iter().any(|s| s.things.iter().any(|t| t.have)) || (self.status.facts.is_empty() && !self.list.is_empty()) {
                all.clear();
            }
            self.stock = Arc::new(all);
        }
        self.tick = self.tick.wrapping_add(1);
        self.status.stock = self.stock.clone();
        if let Some(a) = self.arsenal {
            let read = |at| byte(core, at).unwrap_or(0);
            self.owned = if self.status.facts.is_empty() { vec![] } else { (0..a.list.len()).filter(|i| a.list[*i].3 == 0 || read(a.list[*i].2) & a.list[*i].3 != 0).collect() };
            self.status.hands = a.hands;
            self.status.picks = self.owned.iter().map(|i| Pick { name: a.list[*i].1.into(), on: (a.list[*i].0 == read(a.at)).then_some(a.hands[0]) }).collect();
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
    }
    fn save(&mut self) -> Option<Vec<u8>> {
        self.inner.save()
    }
    fn load(&mut self, data: &[u8]) {
        self.inner.load(data);
        self.status = self.inner.status().clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(name: &str, sys: &str, code: &str) -> Hint {
        Hint { name: name.into(), patches: emu_core::cheat::parse(sys, code).unwrap() }
    }

    #[test]
    fn learns_from_codes() {
        let l = guess("nes", &[hint("Infinite Lives", "nes", "0075:63"), hint("Infinite Lives", "nes", "0040:09"), hint("Infinite Lives P1", "nes", "0040:03"),
            hint("Infinite Lives", "nes", "SXIOPO"), hint("Start With 9 Lives", "nes", "0011:09"), hint("Infinite Gold", "nes", "0050:99+0051:99")]);
        assert_eq!(l.iter().map(|w| (w.label, w.at, w.how)).collect::<Vec<_>>(), [("Vies", 0x40, Num(1)), ("Argent", 0x50, Bcd(2))]);
    }

    #[test]
    fn sheet_titles_are_already_reduced() {
        for t in SHEETS.iter().flat_map(|s| s.title) {
            assert_eq!(key(t), *t);
        }
        assert_eq!(key("Legend of Zelda, The - A Link to the Past (USA)"), "legendofzeldaalinktopast");
    }
}
