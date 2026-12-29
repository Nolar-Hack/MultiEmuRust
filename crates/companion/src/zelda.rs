//! Zelda sur Game Boy : la carte se dessine au fil des salles traversées.
//!
//! Chaque salle est photographiée plusieurs fois ; pour chaque pixel on garde
//! la couleur la plus fréquente, ce qui lisse les décors animés. Le cœur fournit
//! le décor sans Link ni les ennemis.

use crate::{Fact, Gb, Guide, Icon, Map, Mark, MarkKind, Picture, Status};
use emu_core::{Core, Frame, Scenery};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Title { Awakening, Ages, Seasons }

/// Taille d'une salle en pixels d'écran ; la carte la montre deux fois plus petite.
const CELL: (usize, usize) = (160, 128);
const HALF: (usize, usize) = (CELL.0 / 2, CELL.1 / 2);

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
    Some(Box::new(Zelda { title, status: Status::default(), places: BTreeMap::new(), now: None, stable: 0, dirty: false, changed: false, version: 0, scene: Scenery::default() }))
}

pub struct Zelda {
    title: Title,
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
}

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

    fn draw(&mut self, n: &Now, at: (i16, i16)) {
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
            self.status.map = Some(Map { place: crate::place_id(&title, &p), origin: [0.0; 2], step: 1.0, title, image: Arc::new(p), version: self.version, marks: vec![], view: None });
        }
        if let Some(m) = &mut self.status.map {
            let (ox, oy) = origin(at);
            m.marks = vec![Mark { x: ox as f32 + n.link.0 / 2.0, y: oy as f32 + n.link.1 / 2.0, kind: MarkKind::Player }];
        }
    }

    fn name(&self, n: &Now) -> String {
        let dungeon = |m: u8| match m {
            0 => "Cave du Flagello", 1 => "Grotte du Génie", 2 => "Caverne de la Clé", 3 => "Tunnel du Poisson",
            4 => "Gueule du Poisson-chat", 5 => "Sanctuaire du Visage", 6 => "Tour de l'Aigle", 7 => "Roc de la Tortue",
            8 => "Œuf du Poisson-Rêve", 0xFF => "Donjon des Couleurs", _ => "Intérieur",
        };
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
            const ITEMS: [&str; 14] = ["", "Épée", "Bombes", "Bracelet de force", "Bouclier", "Arc", "Grappin", "Baguette magique",
                "Bottes de Pégase", "Ocarina", "Plume de Roc", "Pelle", "Poudre magique", "Boomerang"];
            self.status.bag = (0..12u16).filter_map(|i| Some((ITEMS.get(gb.ram(0xDB00 + i) as usize).filter(|n| !n.is_empty())?.to_string(), 1))).collect();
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
        self.draw(&n, at);
    }

    fn status(&self) -> &Status {
        &self.status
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
