//! Zelda sur Game Boy : la carte se dessine au fil des salles traversées.
//!
//! Chaque salle est photographiée plusieurs fois ; pour chaque pixel on garde
//! la couleur la plus fréquente, ce qui lisse les décors animés. Le cœur fournit
//! le décor sans Link ni les ennemis.

use crate::stock::tally;
use crate::{Fact, Gb, Guide, Icon, Map, Mark, MarkKind, Order, Pick, Picture, Status, Shelf, Thing,};
use emu_core::{Button, Core, Frame, Pad, Scenery};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Title { Awakening, Ages, Seasons }

/// Taille d'une salle en pixels d'écran ; la carte la montre deux fois plus petite.
const CELL: (usize, usize) = (160, 128);
const HALF: (usize, usize) = (CELL.0 / 2, CELL.1 / 2);

/// Ce qu'est chacun des seize occupants d'une salle de Link's Awakening ; rien pour les
/// tirs, les blocs, les portes et tout ce qui n'intéresse pas le joueur.
fn being(kind: u8) -> Option<MarkKind> {
    match kind {
        0x09 | 0x0B | 0x0D..=0x12 | 0x14..=0x1C | 0x1E..=0x21 | 0x23 | 0x24 | 0x27..=0x29 | 0x2C | 0x50 | 0x51 | 0x55..=0x57 | 0x59..=0x60
        | 0x62 | 0x63 | 0x65 | 0x7A | 0x7C | 0x7E | 0x7F | 0x81 | 0x87..=0x89 | 0x8E..=0x93 | 0x99 | 0x9B | 0x9C | 0x9F..=0xA2 | 0xA9..=0xAC
        | 0xAE | 0xB0 | 0xB9..=0xBD | 0xBF | 0xC5 | 0xC6 | 0xCB | 0xD7..=0xDB | 0xE3 | 0xE4 | 0xE6 | 0xE9..=0xEE | 0xF3 | 0xF4 | 0xF6..=0xF9 => Some(MarkKind::Enemy),
        0x2D..=0x31 | 0x33..=0x3D | 0x86 | 0xAF | 0xE5 => Some(MarkKind::Item),
        0x3E..=0x40 | 0x4D | 0x4F | 0x54 | 0x6C..=0x79 | 0x7B | 0x84 | 0x95 | 0x96 | 0xAD | 0xB4..=0xB8 | 0xBE | 0xC1..=0xC4 | 0xC7 | 0xC8 | 0xCD
        | 0xD0..=0xD5 | 0xE0 | 0xFA => Some(MarkKind::Person),
        _ => None,
    }
}

/// Ceux qui sont dans la salle avec Link, en pixels depuis son coin.
fn beings(title: Title, gb: Gb, room: u8) -> Vec<(f32, f32, MarkKind)> {
    if title == Title::Awakening {
        return (0..16).filter_map(|i| {
            let r = |table: u16| gb.ram(table + i);
            // Présent, dans cette salle, à l'écran, et visible : un monstre caché sous terre le reste.
            if !(4..=8).contains(&r(0xC280)) || r(0xC3E0) != room || r(0xC220) != 0 || r(0xC230) != 0 { return None }
            let kind = being(r(0xC3A0))?;
            let boss = r(0xC430) & 0x84 != 0;
            if r(0xC3B0) == 0xFF && !boss { return None }
            Some((r(0xC200) as f32, r(0xC210) as f32 - 8.0 - r(0xC310) as f32, kind))
        }).collect();
    }
    // Les deux Oracle : une fiche par ennemi, rangée comme celle de Link.
    (0..16).filter_map(|i| {
        let r = |n: u16| gb.ram(0xD080 + i * 0x100 + n);
        (r(0) != 0 && r(0x24) & 0x80 != 0 && r(0x29) != 0).then(|| (r(0x0D) as f32, r(0x0B) as f32, MarkKind::Enemy))
    }).collect()
}

/// Un lieu : monde extérieur, donjon ou intérieur.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
struct Area { group: u8, map: u8 }

struct Room {
    /// Couleur gagnante de chaque pixel, et son avance au vote.
    pixels: Vec<([u8; 3], u8)>,
    size: (usize, usize),
    views: u32,
}

#[derive(Default)]
struct Place {
    rooms: BTreeMap<(i16, i16), Room>,
    /// Position de chaque salle déjà située.
    at: HashMap<u8, (i16, i16)>,
}

pub fn detect(core: &dyn Core) -> Option<Box<dyn Guide>> {
    let gb = Gb::new(core)?;
    let t = gb.title();
    let title = if t.starts_with(b"ZELDA NAYRU") { Title::Ages }
        else if t.starts_with(b"ZELDA DIN") { Title::Seasons }
        else if t.starts_with(b"ZELDA\0") { Title::Awakening }
        else { return None };
    let chests = match title { Title::Awakening => crate::chests::awakening(gb, dungeon), _ => crate::chests::oracle(gb, title == Title::Ages) };
    Some(Box::new(Zelda { chests, title, status: Status::default(), places: BTreeMap::new(), now: None, stable: 0, dirty: false, changed: false, version: 0, scene: Scenery::default(), owned: vec![], fetch: None }))
}

pub struct Zelda {
    title: Title,
    chests: Vec<crate::chests::Chest>,
    status: Status,
    places: BTreeMap<Area, Place>,
    now: Option<(Area, u8)>,
    /// Relevés passés dans cette salle sans défilement.
    stable: u32,
    /// La carte affichée est à refaire, le fichier à enregistrer.
    dirty: bool,
    changed: bool,
    version: u64,
    scene: Scenery,
    /// Emplacement de chaque objet proposé : 0 en B, 1 en A, puis le sac.
    owned: Vec<u8>,
    fetch: Option<Fetch>,
}

fn dungeon(m: u8) -> &'static str {
    match m {
        0 => "Cave du Flagello", 1 => "Grotte du Génie", 2 => "Caverne de la Clé", 3 => "Tunnel du Poisson",
        4 => "Gueule du Poisson-chat", 5 => "Sanctuaire du Visage", 6 => "Tour de l'Aigle", 7 => "Roc de la Tortue",
        8 => "Œuf du Poisson-Rêve", 0xFF => "Donjon des Couleurs", _ => "Intérieur",
    }
}

/// Va chercher un objet dans le sac : son code, le bouton voulu.
struct Fetch { item: u8, on: Button, held: u8, rest: u8, button: Button, left: u16, opened: bool, done: bool }

const ITEMS: [&str; 14] = ["", "Épée", "Bombes", "Bracelet de force", "Bouclier", "Arc", "Grappin", "Baguette magique",
    "Bottes de Pégase", "Ocarina", "Plume de Roc", "Pelle", "Poudre magique", "Boomerang"];

/// Ce que le jeu dit de l'instant présent.
struct Now {
    area: Area,
    room: u8,
    /// Les salles de ce lieu forment une grille de 16 de large.
    grid: bool,
    /// Dernier déplacement d'une salle à l'autre.
    step: (i16, i16),
    /// L'écran montre bien la salle, sans menu ni défilement.
    clear: bool,
    /// Position de Link dans la salle, et de la vue dans une grande salle.
    link: (f32, f32),
    camera: (usize, usize),
    top: usize,
}

impl Zelda {
    /// Les deux Oracle rangent les mêmes variables à deux adresses.
    fn pick(&self, ages: u16, seasons: u16) -> u16 {
        if self.title == Title::Ages { ages } else { seasons }
    }

    fn read(&self, gb: Gb) -> Option<Now> {
        if self.title == Title::Awakening {
            // Hors du jeu proprement dit : titre, choix de partie, carte...
            if gb.ram(0xDB95) != 0x0B {
                return None;
            }
            let indoor = gb.ram(0xDBA5);
            let room = gb.ram(0xFFF6);
            let step = [(1, 0), (-1, 0), (0, -1), (0, 1)][gb.ram(0xC125) as usize & 3];
            let clear = gb.ram(0xC124) == 0 && gb.ram(0xC19F) == 0 && gb.ram(0xC14F) == 0 && gb.ram(0xDB9A) == 0x80 && gb.ram(0xDB96) == 7;
            return Some(Now {
                area: if indoor == 0 { Area { group: 0, map: 0 } } else { Area { group: 1, map: gb.ram(0xFFF7) } },
                room, grid: indoor == 0, step, clear,
                link: (gb.ram(0xFF98) as f32, gb.ram(0xFF99) as f32 - 8.0),
                camera: (0, 0), top: 0,
            });
        }
        let group = gb.ram(self.pick(0xCC2D, 0xCC49));
        let room = gb.ram(self.pick(0xCC30, 0xCC4C));
        // Sans vie, aucune partie n'est ouverte : titre, choix de partie ou démonstration.
        if gb.ram(self.pick(0xC6AB, 0xC6A3)) == 0 || gb.ram(0xD000) == 0 || group > 7 {
            return None;
        }
        let step = [(0, -1), (1, 0), (0, 1), (-1, 0)][gb.ram(0xCD02) as usize & 3];
        let menu = gb.ram(0xCBCB) != 0 || gb.ram(0xCBA0) != 0;
        let cam = if self.title == Title::Ages { 0xFFAA } else { 0xFFA8 };
        let dungeon = gb.ram(self.pick(0xCC39, 0xCC55));
        Some(Now {
            area: Area { group, map: if group < 2 { 0 } else { dungeon } },
            room, grid: group < 2, step, clear: gb.ram(0xCD00) == 1 && !menu,
            link: (gb.ram(0xD00D) as f32, gb.ram(0xD00B) as f32),
            camera: (gb.ram(cam + 2) as usize, gb.ram(cam) as usize), top: 16,
        })
    }

    /// Range la salle dans son lieu et rend sa position.
    fn locate(&mut self, n: &Now) -> (i16, i16) {
        let before = self.now;
        let place = self.places.entry(n.area).or_default();
        if n.grid {
            return (n.room as i16 & 15, n.room as i16 >> 4);
        }
        if let Some(p) = place.at.get(&n.room) {
            return *p;
        }
        let near = before.filter(|b| b.0 == n.area).and_then(|b| place.at.get(&b.1)).map(|p| (p.0 + n.step.0, p.1 + n.step.1))
            .filter(|p| !place.at.values().any(|q| q == p));
        // Entrée par un escalier ou une porte : à part, sous ce qui est connu.
        let p = near.unwrap_or_else(|| match place.at.values().map(|p| p.1).max() {
            Some(low) => (0, low + 2),
            None => (0, 0),
        });
        place.at.insert(n.room, p);
        p
    }

    fn see(&mut self, n: &Now, at: (i16, i16), f: &Scenery) {
        if f.width != 160 || f.height < n.top + CELL.1 {
            return;
        }
        let (cx, cy) = n.camera;
        let large = cx > 0 || cy > 0;
        let room = self.places.entry(n.area).or_default().rooms.entry(at)
            .or_insert_with(|| Room { pixels: vec![([0; 3], 0); HALF.0 * HALF.1], size: HALF, views: 0 });
        // Une grande salle s'agrandit quand la vue y défile.
        let need = if large { (120, 88) } else { room.size };
        if need.0 > room.size.0 {
            let mut p = vec![([0; 3], 0); need.0 * need.1];
            for y in 0..room.size.1 {
                p[y * need.0..][..room.size.0].copy_from_slice(&room.pixels[y * room.size.0..][..room.size.0]);
            }
            (room.pixels, room.size) = (p, need);
        }
        for y in 0..HALF.1 {
            for x in 0..HALF.0 {
                if f.pixels[(n.top + y * 2) * 160 + x * 2][3] == 0 || f.pixels[(n.top + y * 2 + 1) * 160 + x * 2 + 1][3] == 0 {
                    continue;
                }
                // Moyenne de quatre pixels : la carte réduite reste lisible.
                let c: [u32; 3] = std::array::from_fn(|k| {
                    [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(dx, dy)| f.pixels[(n.top + y * 2 + dy) * 160 + x * 2 + dx][k] as u32).sum::<u32>() / 4
                });
                let c = c.map(|v| v as u8);
                let (px, py) = (x + cx / 2, y + cy / 2);
                if px >= room.size.0 || py >= room.size.1 {
                    continue;
                }
                let p = &mut room.pixels[py * room.size.0 + px];
                if p.1 == 0 {
                    *p = (c, 1);
                } else if p.0 == c {
                    p.1 = (p.1 + 1).min(12);
                } else {
                    p.1 -= 1;
                }
            }
        }
        room.views += 1;
        // Les premières vues comptent le plus : ensuite, une mise à jour de temps en temps suffit.
        if room.views < 6 || room.views % 10 == 0 {
            (self.dirty, self.changed) = (true, true);
        }
    }

    fn draw(&mut self, gb: Gb, n: &Now, at: (i16, i16)) {
        let Some(place) = self.places.get(&n.area) else { return };
        let shown: Vec<_> = place.rooms.iter().filter(|(p, _)| n.grid || island(place, at).contains(p)).collect();
        if shown.is_empty() {
            return;
        }
        let big = shown.iter().any(|(_, r)| r.size.0 > HALF.0);
        let cell = if big { (120, 88) } else { HALF };
        let min = (shown.iter().map(|r| r.0.0).min().unwrap_or(0), shown.iter().map(|r| r.0.1).min().unwrap_or(0));
        let max = (shown.iter().map(|r| r.0.0).max().unwrap_or(0), shown.iter().map(|r| r.0.1).max().unwrap_or(0));
        let (cols, rows) = ((max.0 - min.0 + 1) as usize, (max.1 - min.1 + 1) as usize);
        let origin = |p: (i16, i16)| ((p.0 - min.0) as usize * cell.0, (p.1 - min.1) as usize * cell.1);
        if self.dirty {
            let (w, h) = (cols * cell.0, rows * cell.1);
            let mut rgba = vec![0; w * h * 4];
            for (p, r) in &shown {
                let (ox, oy) = origin(**p);
                for y in 0..r.size.1.min(cell.1) {
                    for x in 0..r.size.0.min(cell.0) {
                        let (c, seen) = r.pixels[y * r.size.0 + x];
                        if seen > 0 {
                            rgba[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                        }
                    }
                }
            }
            self.dirty = false;
            self.version += 1;
            let title = self.name(n);
            let p = Picture { width: w, height: h, rgba };
            self.status.map = Some(Map { place: crate::place_id(&title, &p), origin: [0.0; 2], step: 1.0, title, image: Arc::new(p), version: self.version, marks: vec![], view: None, spots: Arc::default() });
        }
        if let Some(m) = &mut self.status.map {
            let (ox, oy) = origin(at);
            m.marks = vec![Mark { x: ox as f32 + n.link.0 / 2.0, y: oy as f32 + n.link.1 / 2.0, kind: MarkKind::Player }];
            m.marks.extend(beings(self.title, gb, n.room).into_iter().map(|(x, y, kind)| Mark { x: ox as f32 + x / 2.0, y: oy as f32 + y / 2.0, kind }));
            // Seuls les coffres des salles déjà placées ont une position connue.
            let group = if self.title != Title::Awakening { n.area.group } else if n.area.group == 0 { 0 } else if (6..0x1A).contains(&n.area.map) { 2 } else { 1 };
            m.spots = Arc::new(self.chests.iter().filter(|c| c.group == group).filter_map(|c| {
                let p = if n.grid { (c.room as i16 & 15, c.room as i16 >> 4) } else { *place.at.get(&c.room)? };
                place.rooms.contains_key(&p).then(|| { let (ox, oy) = origin(p); let (x, y) = if c.late { (HALF.0 as f32 / 2.0, HALF.1 as f32 / 2.0) } else { (c.x as f32 * 8.0 + 4.0, c.y as f32 * 8.0 + 4.0) }; c.spot(gb, ox as f32 + x, oy as f32 + y) })
            }).collect());
        }
    }

    fn name(&self, n: &Now) -> String {
        match (self.title, n.area.group) {
            (Title::Awakening, 0) => "Île Cocolint".into(),
            (Title::Awakening, _) => dungeon(n.area.map).into(),
            (Title::Ages, 0) => "Labrynna, présent".into(),
            (Title::Ages, 1) => "Labrynna, passé".into(),
            (Title::Seasons, 0) => "Holodrum".into(),
            (Title::Seasons, 1) => "Subrosia".into(),
            (_, 4..) if n.area.map != 0xFF => format!("Donjon {}", n.area.map),
            _ => "Intérieur".into(),
        }
    }

    fn stock(&mut self, gb: Gb) {
        let r = |a: u16| gb.ram(a);
        let bcd = |a: u16| { let v = r(a); (v >> 4) as u32 * 10 + (v & 15) as u32 };
        let level = |names: &[&str], v: u8| Thing::level(names, v as usize);
        let some = |name: &str, n: u32| Thing { count: n, ..Thing::found(name, n > 0) };
        let shelf = |title, icon, things| Shelf { title, icon, things };
        let all = if self.title == Title::Awakening {
            const TRADE: [&str; 14] = ["Poupée Yoshi", "Ruban", "Pâtée pour chien", "Bananes", "Bâton", "Rayon de miel", "Ananas", "Hibiscus", "Lettre", "Balai", "Hameçon", "Collier", "Écaille", "Loupe"];
            const MUSIC: [&str; 8] = ["Violoncelle", "Conque", "Cloche", "Harpe", "Marimba", "Triangle", "Orgue", "Tambour"];
            let mut quest: Vec<Thing> = [("Clé de la Queue", 0xDB11), ("Clé de l'Ange de mer", 0xDB12), ("Clé du Visage", 0xDB13), ("Clé de l'Oiseau", 0xDB14)].iter().map(|(n, a)| Thing::found(n, r(*a) != 0)).collect();
            quest.push(tally("Feuilles d'or", r(0xDB15).min(5) as u32, 5));
            quest.push(tally("Quarts de cœur", r(0xDB5C) as u32, 4));
            quest.push(Thing { note: "troc en cours".into(), ..level(&TRADE, r(0xDB0E)) });
            let mut parts = vec![];
            for d in 0..8u16 {
                let at = 0xDB16 + d * 5;
                let mut has: Vec<String> = [("carte", 0), ("boussole", 1), ("bec", 2), ("clé du boss", 3)].iter().filter(|(_, i)| r(at + i) != 0).map(|x| x.0.to_string()).collect();
                if (1..10).contains(&r(at + 4)) { has.push(format!("{} petite(s) clé(s)", r(at + 4))) }
                parts.push(Thing { note: has.join(", "), ..Thing::found(&format!("Donjon {}", d + 1), !has.is_empty()) });
            }
            vec![
                shelf("Équipement", Icon::Shield, vec![
                    level(&["Épée", "Épée légendaire"], r(0xDB4E)), level(&["Bouclier", "Bouclier miroir"], r(0xDB44)), level(&["Bracelet de force", "Super bracelet"], r(0xDB43)),
                    level(&["Tunique rouge", "Tunique bleue"], r(0xDC0F)), Thing::found("Palmes", r(0xDB0C) != 0),
                ]),
                shelf("Réserves", Icon::Bag, vec![some("Bombes", bcd(0xDB4D)), some("Flèches", bcd(0xDB45)), some("Poudre magique", bcd(0xDB4C)), some("Fiole de secours", r(0xDB0D) as u32)]),
                shelf("Quête", Icon::Key, quest),
                shelf("Instruments", Icon::Star, MUSIC.iter().enumerate().map(|(i, n)| Thing::found(n, r(0xDB65 + i as u16) & 2 != 0)).collect()),
                shelf("Donjons", Icon::Place, parts),
            ]
        } else {
            let ages = self.title == Title::Ages;
            let at = |a, s| if ages { a } else { s };
            let carried: Vec<u8> = (0..18).map(|i| r(at(0xC688, 0xC680) + i)).collect();
            let names: &[(u8, &str)] = if ages {
                &[(3, "Bombes"), (4, "Canne de Somaria"), (10, "Grappin échangeur"), (13, "Bombchus"), (14, "Flûte"), (15, "Lance-graines"), (17, "Harpe des Âges"), (21, "Pelle"), (22, "Bracelet de force"), (23, "Plume de Roc"), (25, "Sacoche à graines")]
            } else {
                &[(3, "Bombes"), (6, "Boomerang"), (7, "Baguette des Saisons"), (8, "Gants magnétiques"), (13, "Bombchus"), (14, "Flûte"), (19, "Lance-pierres"), (21, "Pelle"), (22, "Bracelet de force"), (23, "Plume de Roc"), (25, "Sacoche à graines")]
            };
            let seeds = at(0xC6B9, 0xC6B5);
            let mut stock: Vec<Thing> = ["Graines Braise", "Graines Senteur", "Graines Pégase", "Graines Tornade", "Graines Mystère"].iter().enumerate().map(|(i, n)| some(n, bcd(seeds + i as u16))).collect();
            stock.push(some("Graines Gasha", bcd(at(0xC6BE, 0xC6BA))));
            stock.push(some("Bombes", bcd(at(0xC6B0, 0xC6AA))));
            stock.push(some("Bombchus", bcd(at(0xC6B3, 0xC6AD))));
            vec![
                shelf("Équipement", Icon::Shield, vec![level(&["Épée en bois", "Épée noble", "Épée de légende"], r(at(0xC6B2, 0xC6AC))), level(&["Bouclier en bois", "Bouclier de fer", "Bouclier miroir"], r(at(0xC6AF, 0xC6A9)))]),
                shelf("Objets", Icon::Bag, names.iter().map(|(id, n)| Thing::found(n, carried.contains(id))).collect()),
                shelf("Réserves", Icon::Leaf, stock),
                shelf("Quête", Icon::Star, vec![tally("Essences", r(at(0xC6BF, 0xC6BB)).count_ones(), 8), tally("Quarts de cœur", r(at(0xC6AC, 0xC6A4)) as u32, 4)]),
            ]
        };
        self.status.stock = Arc::new(all);
        let here = self.status.map.as_ref().map_or("", |m| &m.title);
        self.status.zones = Arc::new(crate::chests::zones(&self.chests, here, gb));
    }

    fn facts(&mut self, gb: Gb) {
        let fact = |icon, label, value: String| Fact { icon, label, value };
        let bcd = |hi: u8, lo: u8| format!("{}", (hi & 15) as u32 * 100 + (lo >> 4) as u32 * 10 + (lo & 15) as u32);
        let hearts = |now: f32, max: u8| format!("{} / {max}", if now.fract() == 0.0 { format!("{now:.0}") } else { format!("{now:.2}").trim_end_matches('0').to_string() });
        if self.title == Title::Awakening {
            let instruments = (0..8).filter(|i| gb.ram(0xDB65 + i) & 2 != 0).count();
            let visited = (0..256u16).filter(|i| gb.ram(0xD800 + i) & 0x80 != 0).count();
            self.status.facts = vec![
                fact(Icon::Heart, "Cœurs", hearts(gb.ram(0xDB5A) as f32 / 8.0, gb.ram(0xDB5B))),
                fact(Icon::Money, "Rubis", bcd(gb.ram(0xDB5D), gb.ram(0xDB5E))),
                fact(Icon::Star, "Instruments", format!("{instruments} / 8")),
                fact(Icon::Badge, "Coquillages", format!("{:x}", gb.ram(0xDB0F))),
                fact(Icon::Place, "Île explorée", format!("{} %", visited * 100 / 256)),
            ];
            self.owned = (0..12).filter(|i| matches!(gb.ram(0xDB00 + *i as u16), 1..=13)).collect();
            self.status.hands = &[Button::B, Button::A];
            self.status.picks = self.owned.iter().map(|i| Pick {
                name: ITEMS[gb.ram(0xDB00 + *i as u16) as usize].into(), on: match i { 0 => Some(Button::B), 1 => Some(Button::A), _ => None },
            }).collect();
        } else {
            let (health, max) = (gb.ram(self.pick(0xC6AA, 0xC6A2)), gb.ram(self.pick(0xC6AB, 0xC6A3)));
            let money = self.pick(0xC6AD, 0xC6A5);
            self.status.facts = vec![
                fact(Icon::Heart, "Cœurs", hearts(health as f32 / 4.0, max / 4)),
                fact(Icon::Money, "Rubis", bcd(gb.ram(money + 1), gb.ram(money))),
                fact(Icon::Star, "Essences", format!("{} / 8", gb.ram(self.pick(0xC6BF, 0xC6BB)).count_ones())),
            ];
        }
    }
}

/// Salles reliées entre elles : on n'affiche que l'étage ou la maison où l'on est.
fn island(place: &Place, from: (i16, i16)) -> Vec<(i16, i16)> {
    let mut out = vec![from];
    let mut i = 0;
    while i < out.len() {
        let (x, y) = out[i];
        for p in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if place.rooms.contains_key(&p) && !out.contains(&p) {
                out.push(p);
            }
        }
        i += 1;
    }
    out
}

impl Guide for Zelda {
    fn update(&mut self, core: &dyn Core, _: &Frame) {
        let Some(gb) = Gb::new(core) else { return };
        let Some(n) = self.read(gb) else {
            self.now = None;
            return;
        };
        self.facts(gb);
        self.stock(gb);
        if !n.clear {
            self.stable = 0;
            return;
        }
        let at = self.locate(&n);
        if self.now != Some((n.area, n.room)) {
            (self.now, self.stable, self.dirty) = (Some((n.area, n.room)), 0, true);
        }
        self.stable += 1;
        // Le fondu d'entrée est passé.
        if self.stable > 3 {
            let mut scene = std::mem::take(&mut self.scene);
            if core.scenery(&mut scene) {
                self.see(&n, at, &scene);
            }
            self.scene = scene;
        }
        self.draw(gb, &n, at);
    }

    fn status(&self) -> &Status {
        &self.status
    }

    fn order(&mut self, o: Order) {
        if let Order::Pick(i, on) = o && let Some(slot) = self.owned.get(i) {
            // Le code de l'objet est lu au premier pas : `item` porte d'abord son emplacement.
            self.fetch = Some(Fetch { item: *slot, on, held: 0, rest: 1, button: Button::A, left: 900, opened: false, done: false });
        }
    }

    fn drive(&mut self, core: &dyn Core, pad: &mut Pad) -> bool {
        let (Some(gb), Some(mut f)) = (Gb::new(core), self.fetch.take()) else { return false };
        // Le joueur reprend la main dès qu'il touche à la manette.
        if pad.0 != 0 {
            return false;
        }
        if f.left == 900 {
            f.item = gb.ram(0xDB00 + f.item as u16);
        }
        if f.held > 0 {
            f.held -= 1;
            pad.set(f.button, true);
        } else if f.rest > 0 {
            f.rest -= 1;
        } else {
            let at = |slot: u16| gb.ram(0xDB00 + slot);
            let hand = if f.on == Button::B { 0 } else { 1 };
            let open = gb.ram(0xDB9A) != 0x80;
            let playing = gb.ram(0xDB95) == 0x0B && gb.ram(0xDB96) == 7 && gb.ram(0xC19F) == 0 && gb.ram(0xC124) == 0;
            (f.button, f.held, f.rest) = if at(hand) == f.item {
                // En main : on referme.
                if open && f.opened { (Button::Start, 4, 60) } else { f.done = true; (f.button, 0, 0) }
            } else if !open {
                if f.opened || !playing { f.done = true; (f.button, 0, 0) } else { f.opened = true; (Button::Start, 4, 60) }
            } else if at(1 - hand) == f.item {
                // Dans l'autre main : on l'y repose d'abord.
                (if hand == 0 { Button::A } else { Button::B }, 4, 12)
            } else {
                let cursor = gb.ram(0xDBA3) as u16 + 2;
                (if at(cursor) == f.item { f.on } else { Button::Right }, 4, 10)
            };
        }
        f.left = f.left.saturating_sub(1);
        if f.left > 0 && !f.done {
            self.fetch = Some(f);
        }
        true
    }

    fn save(&mut self) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let mut o = b"MRZL1".to_vec();
        for (a, p) in &self.places {
            for (room, at) in &p.at {
                o.extend([0, a.group, a.map, *room]);
                o.extend(at.0.to_le_bytes());
                o.extend(at.1.to_le_bytes());
            }
            for (at, r) in &p.rooms {
                o.extend([1, a.group, a.map, (r.size.0 > HALF.0) as u8]);
                o.extend(at.0.to_le_bytes());
                o.extend(at.1.to_le_bytes());
                r.pixels.iter().for_each(|(c, n)| o.extend([c[0], c[1], c[2], *n]));
            }
        }
        Some(o)
    }

    fn load(&mut self, data: &[u8]) {
        let Some(mut d) = data.strip_prefix(b"MRZL1") else { return };
        while d.len() >= 8 {
            let (h, rest) = d.split_at(8);
            d = rest;
            let at = (i16::from_le_bytes([h[4], h[5]]), i16::from_le_bytes([h[6], h[7]]));
            let place = self.places.entry(Area { group: h[1], map: h[2] }).or_default();
            if h[0] == 0 {
                place.at.insert(h[3], at);
                continue;
            }
            let size = if h[3] != 0 { (120, 88) } else { HALF };
            let n = size.0 * size.1 * 4;
            if d.len() < n {
                return;
            }
            let pixels = d[..n].chunks_exact(4).map(|c| ([c[0], c[1], c[2]], c[3])).collect();
            d = &d[n..];
            place.rooms.insert(at, Room { pixels, size, views: 6 });
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_is_who_on_the_island() {
        // Octorok, Moblin, une flèche, un cœur, Marine, un bloc qu'on pousse.
        assert_eq!([0x09, 0x0B, 0x0C, 0x2D, 0x3E, 0x06].map(being),
            [Some(MarkKind::Enemy), Some(MarkKind::Enemy), None, Some(MarkKind::Item), Some(MarkKind::Person), None]);
    }
}
