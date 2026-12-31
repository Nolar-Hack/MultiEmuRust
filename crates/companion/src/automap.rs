//! Carte de n'importe quel jeu, assemblée en suivant le défilement du décor.
//!
//! Le cœur donne le décor sans les sprites et sa position. Chaque image est
//! comparée à ce qui est déjà connu à cet endroit : si elle n'y ressemble plus,
//! le joueur a changé de lieu, déjà visité ou nouveau.

use crate::crowd::{Cast, Crowd, gap};
use crate::{Guide, Map, Mark, MarkKind, Picture, Status};
use emu_core::{BEHIND, Button, Core, Frame, Pad, Scenery};
use std::collections::HashMap;
use std::sync::Arc;

const TILE: i32 = 64;
const ZONES: usize = 24;
const PIECES: usize = 1500;
/// Relevés, soit une demi-minute, avant de prendre un écran fixe pour un lieu.
const WAIT: u32 = 450;
/// Un repère au moins toutes les tant de pixels.
const STEP: i32 = 48;

type Pos = [i32; 2];

struct Zone {
    id: u32,
    /// Carrés de `TILE` pixels : couleur et confiance.
    pieces: HashMap<(i32, i32), Vec<([u8; 3], u8)>>,
    /// Endroits déjà vus, avec le défilement brut qu'ils avaient : ils servent à se retrouver.
    keys: Vec<(Pos, Pos)>,
    size: Pos,
}

impl Zone {
    fn new(id: u32) -> Self {
        Self { id, pieces: HashMap::new(), keys: vec![], size: [0; 2] }
    }
    fn at(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        let p = self.pieces.get(&(x.div_euclid(TILE), y.div_euclid(TILE)))?;
        let (c, n) = p[(y.rem_euclid(TILE) * TILE + x.rem_euclid(TILE)) as usize];
        (n > 0).then_some(c)
    }

    /// Ressemblance de l'image avec le décor connu, de -1 à 1, sans tenir compte
    /// de la luminosité : un fondu ne doit pas passer pour un nouveau lieu.
    fn likeness(&self, s: &Scenery, pos: Pos) -> Option<f32> {
        let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0);
        let mut seen = 0;
        for y in (2..s.height as i32).step_by(5) {
            for x in (2..s.width as i32).step_by(5) {
                let c = s.pixels[y as usize * s.width + x as usize];
                if c[3] <= BEHIND {
                    continue;
                }
                seen += 1;
                let Some(k) = self.at(pos[0] + x, pos[1] + y) else { continue };
                let (p, q) = (light(&c), light(&k));
                n += 1.0;
                a += p; b += q; aa += p * p; bb += q * q; ab += p * q;
            }
        }
        if n < 60.0 || n * 6.0 < seen as f32 {
            return None;
        }
        let (va, vb) = (aa / n - (a / n).powi(2), bb / n - (b / n).powi(2));
        // Deux aplats : rien à comparer.
        if va < 4.0 || vb < 4.0 { None } else { Some((ab / n - a / n * b / n) / (va * vb).sqrt()) }
    }

    fn learn(&mut self, s: &Scenery, pos: Pos) {
        for y in 0..s.height as i32 {
            for x in 0..s.width as i32 {
                let c = s.pixels[y as usize * s.width + x as usize];
                if c[3] == 0 {
                    continue;
                }
                let (wx, wy) = (pos[0] + x, pos[1] + y);
                let at = (wx.div_euclid(TILE), wy.div_euclid(TILE));
                if !self.pieces.contains_key(&at) && self.pieces.len() >= PIECES {
                    continue;
                }
                let p = self.pieces.entry(at).or_insert_with(|| vec![([0; 3], 0); (TILE * TILE) as usize]);
                let p = &mut p[(wy.rem_euclid(TILE) * TILE + wx.rem_euclid(TILE)) as usize];
                let far = c[3] == BEHIND;
                let c = [c[0], c[1], c[2]];
                if far {
                    // Sans confiance : montré faute de mieux, jamais comparé. Le noir pur veut dire inconnu.
                    if p.1 == 0 { p.0 = c.map(|v| v.max(1)) }
                } else if p.1 == 0 {
                    *p = (c, 1);
                } else if p.0 == c {
                    p.1 = (p.1 + 1).min(8);
                } else {
                    p.1 -= 1;
                }
            }
        }
    }

    /// Coins, en pixels : gauche, haut, droite, bas.
    fn bounds(&self) -> [i32; 4] {
        let f = |g: fn(&(i32, i32)) -> i32| self.pieces.keys().map(g);
        [f(|k| k.0).min().unwrap_or(0) * TILE, f(|k| k.1).min().unwrap_or(0) * TILE,
         (f(|k| k.0).max().unwrap_or(0) + 1) * TILE, (f(|k| k.1).max().unwrap_or(0) + 1) * TILE]
    }
}

fn light(c: &[u8]) -> f32 {
    c[0] as f32 * 0.3 + c[1] as f32 * 0.6 + c[2] as f32 * 0.1
}

/// Plus court chemin sur un décor qui se répète.
fn turn(from: Pos, to: Pos, wrap: Pos) -> Pos {
    std::array::from_fn(|i| {
        let w = wrap[i].max(1);
        (to[i] - from[i] + w / 2).rem_euclid(w) - w / 2
    })
}

#[derive(Default)]
pub struct Automap {
    status: Status,
    scene: Scenery,
    zones: Vec<Zone>,
    now: usize,
    /// Dernier vrai lieu parcouru, montré tant qu'on n'est que dans un menu ou une pièce fixe.
    home: Option<u32>,
    /// Relevés passés dans le lieu présent sans qu'il défile.
    still: u32,
    /// Lieu consulté à la place de celui du joueur.
    other: Option<u32>,
    pos: Pos,
    scroll: Pos,
    /// Relevés de suite qui ne ressemblent pas à la carte.
    lost: u32,
    /// Relevés de suite presque noirs.
    dim: u32,
    /// Relevés depuis le dernier dessin.
    age: u32,
    dirty: bool,
    changed: bool,
    version: u64,
    /// Ceux qui bougent, dans les jeux où l'on sait les lire.
    crowd: Option<Crowd>,
    /// Pour les autres jeux.
    cast: Option<Cast>,
    /// Le décor a défilé depuis le dernier relevé.
    moved: bool,
}

impl Automap {
    pub fn new(core: &dyn Core) -> Self {
        // WarioWare : une suite de mini-jeux. Ni lieu, ni joueur, ni ennemi.
        let flat = core.info().id == "gba" && matches!(core.memory(emu_core::Region::Rom).get(0xAC..0xAF), Some(b"AZW" | b"RZW"));
        let crowd = Crowd::detect(core);
        Self { cast: (crowd.is_none() && !flat).then(Cast::default), crowd, status: Status { flat, ..Status::default() }, ..Self::default() }
    }

    /// Place la vue et ceux qui bougent, d'après ce que le jeu en dit à cette image.
    fn place(&mut self, core: &dyn Core) {
        let (list, scroll): (Vec<([i32; 2], MarkKind)>, Pos) = if let Some(c) = &mut self.crowd {
            c.read(core);
            (c.list.clone(), c.scroll)
        } else if let Some(c) = &self.cast {
            // Un écran fixe n'est pas un lieu où l'on se promène : menu, puzzle, mini-jeu.
            let real = self.zones.get(self.now).is_some_and(|z| z.keys.len() > 1 || self.still >= WAIT);
            let mut all = c.sure([self.scene.width as i32, self.scene.height as i32]);
            if !real { all.retain(|m| m.1 == MarkKind::Player) }
            (all, self.scroll)
        } else {
            return;
        };
        let Some(m) = &mut self.status.map else { return };
        m.marks.clear();
        self.status.smooth = m.view.is_some() && self.lost == 0;
        let (Some(view), true) = (&mut m.view, self.status.smooth) else { return };
        let corner: [f32; 2] = std::array::from_fn(|i| (self.pos[i] + if self.crowd.is_some() { gap(self.scroll[i], scroll[i]) } else { 0 }) as f32 - m.origin[i]);
        (view[0], view[1]) = (corner[0] / m.step, corner[1] / m.step);
        m.marks.extend(list.iter().map(|(p, kind)| Mark { x: (corner[0] + p[0] as f32) / m.step, y: (corner[1] + p[1] as f32) / m.step, kind: *kind }));
    }

    /// Cherche un lieu connu qui ressemble à l'image, sinon en ouvre un nouveau.
    fn relocate(&mut self) {
        let mut best: Option<(f32, usize, Pos)> = None;
        for (i, z) in self.zones.iter().enumerate() {
            let mut tried: Vec<Pos> = vec![];
            for (pos, scroll) in &z.keys {
                let d = turn(*scroll, self.scroll, self.scene.wrap);
                let p = [pos[0] + d[0], pos[1] + d[1]];
                if d[0].abs() > self.scene.width as i32 / 2 || d[1].abs() > self.scene.height as i32 / 2 || tried.contains(&p) {
                    continue;
                }
                tried.push(p);
                if let Some(s) = z.likeness(&self.scene, p).filter(|s| *s > 0.8 && best.is_none_or(|b| b.0 < *s)) {
                    best = Some((s, i, p));
                }
            }
        }
        if let Some((_, i, p)) = best {
            (self.now, self.pos) = (i, p);
        } else {
            if self.zones.len() >= ZONES {
                // Le plus petit laisse sa place.
                let i = (0..self.zones.len()).min_by_key(|i| self.zones[*i].pieces.len()).unwrap_or(0);
                self.zones.swap_remove(i);
            }
            let id = self.zones.iter().map(|z| z.id).max().unwrap_or(0) + 1;
            self.zones.push(Zone::new(id));
            (self.now, self.pos) = (self.zones.len() - 1, [0; 2]);
        }
        (self.lost, self.dirty, self.age, self.still) = (0, true, 100, 0);
    }

    fn draw(&mut self) {
        let real = self.zones.get(self.now).is_some_and(|z| z.keys.len() > 1);
        let pick = self.other.or(self.home.filter(|h| !(real && *h == self.zones[self.now].id) && self.still < WAIT));
        let shown = pick.and_then(|id| self.zones.iter().position(|z| z.id == id)).unwrap_or(self.now);
        let Some(z) = self.zones.get(shown) else { return };
        let [x0, y0, x1, y1] = z.bounds();
        let step = 1 + (x1 - x0).max(y1 - y0) / 2048;
        let fixed = z.keys.len() <= 1;
        if self.dirty && self.age > 7 && !z.pieces.is_empty() {
            let (w, h) = ((x1 - x0) / step, (y1 - y0) / step);
            let mut rgba = vec![0; (w * h * 4) as usize];
            for (k, p) in &z.pieces {
                let (ox, oy) = (k.0 * TILE - x0, k.1 * TILE - y0);
                for y in (0..TILE).filter(|y| (oy + y) % step == 0) {
                    for x in (0..TILE).filter(|x| (ox + x) % step == 0) {
                        let (c, n) = p[(y * TILE + x) as usize];
                        let (px, py) = ((ox + x) / step, (oy + y) / step);
                        if (n > 0 || fixed && c != [0; 3]) && px < w && py < h {
                            rgba[((py * w + px) * 4) as usize..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                        }
                    }
                }
            }
            self.version += 1;
            (self.dirty, self.age) = (false, 0);
            self.status.map = Some(Map {
                title: format!("Lieu {}", z.id), place: z.id as u64, origin: [x0 as f32, y0 as f32], step: step as f32, version: self.version, marks: vec![], view: None, spots: Arc::default(),
                image: Arc::new(Picture { width: w as usize, height: h as usize, rgba }),
            });
        }
        if let Some(m) = &mut self.status.map {
            let f = |v: i32| v as f32 / step as f32;
            m.view = (shown == self.now).then(|| [f(self.pos[0] - x0), f(self.pos[1] - y0), f(self.scene.width as i32), f(self.scene.height as i32)]);
        }
    }

    /// Suit le défilement, et avec lui tous ceux qui bougent.
    fn advance(&mut self, core: &dyn Core) -> bool {
        if !core.scenery(&mut self.scene) {
            return false;
        }
        let d = turn(self.scroll, self.scene.scroll, self.scene.wrap);
        self.scroll = self.scene.scroll;
        self.pos = [self.pos[0] + d[0], self.pos[1] + d[1]];
        self.moved |= d != [0; 2];
        if let Some(c) = &mut self.cast {
            c.step(core, [self.scene.width as i32, self.scene.height as i32], d);
        }
        true
    }

    fn survey(&mut self) {
        // Un écran vide ou presque n'apprend rien : fondu, chargement.
        let lights: Vec<f32> = self.scene.pixels.iter().step_by(37).filter(|c| c[3] > BEHIND).map(|c| light(c)).collect();
        let mean = lights.iter().sum::<f32>() / lights.len().max(1) as f32;
        let spread = lights.iter().map(|l| (l - mean).powi(2)).sum::<f32>() / lights.len().max(1) as f32;
        if lights.len() < 60 || spread < 25.0 {
            // Sauf s'il dure : une pièce plongée dans la nuit.
            self.dim += 1;
            if lights.len() < 60 || spread < 1.0 || self.dim < 40 {
                return;
            }
        } else {
            self.dim = 0;
        }
        if self.zones.is_empty() {
            self.relocate();
        }
        self.age += 1;
        let z = &mut self.zones[self.now];
        let like = z.likeness(&self.scene, self.pos);
        if !z.pieces.is_empty() && like.is_none_or(|l| l < 0.5) {
            self.lost += 1;
            if self.lost > 4 {
                self.relocate();
            }
            return;
        }
        self.lost = 0;
        // Pendant un fondu, l'image ressemble mais ses couleurs sont fausses.
        let (mut diff, mut n) = (0.0, 0.0);
        for (i, c) in self.scene.pixels.iter().enumerate().step_by(53).filter(|(_, c)| c[3] > BEHIND) {
            if let Some(k) = z.at(self.pos[0] + (i % self.scene.width) as i32, self.pos[1] + (i / self.scene.width) as i32) {
                diff += (light(c) - light(&k)).abs();
                n += 1.0;
            }
        }
        // Une fois sur huit quand même : le jour peut s'être couché pour de bon.
        if n > 0.0 && diff / n > 24.0 && self.age % 8 != 0 {
            return;
        }
        let moved = std::mem::take(&mut self.moved);
        if moved || self.age % 4 == 0 {
            z.learn(&self.scene, self.pos);
            if moved || z.keys.is_empty() {
                (self.dirty, self.changed) = (true, true);
            }
        }
        if z.keys.iter().all(|(p, _)| (p[0] - self.pos[0]).abs() >= STEP || (p[1] - self.pos[1]).abs() >= STEP) {
            z.keys.push((self.pos, self.scroll));
        }
        z.size = [self.scene.width as i32, self.scene.height as i32];
        // Un logo qui glisse n'est pas un lieu : il faut de quoi remplir une bonne part de l'écran.
        let wide = z.pieces.len() as i32 * TILE * TILE * 5 > z.size[0] * z.size[1] * 3;
        if z.keys.len() > 1 && wide {
            if self.home != Some(z.id) {
                (self.home, self.dirty) = (Some(z.id), true);
            }
        } else {
            self.still += 1;
            self.dirty |= self.still == WAIT;
        }
        self.draw();
    }
}

impl Guide for Automap {
    fn update(&mut self, core: &dyn Core, screen: &Frame) {
        if self.status.flat { return }
        if self.advance(core) {
            if let Some(c) = &mut self.cast {
                c.check(screen, &self.scene);
            }
            self.survey();
        }
        self.place(core);
    }

    fn pace(&mut self, core: &dyn Core) {
        if !self.status.flat && (self.cast.is_none() || self.advance(core)) {
            self.place(core);
        }
    }

    fn felt(&mut self, hurt: bool) {
        if let Some(c) = &mut self.cast { c.felt(hurt) }
    }

    fn jumped(&mut self) {
        if let Some(c) = &mut self.cast { c.jumped() }
    }

    fn drive(&mut self, _: &dyn Core, pad: &mut Pad) -> bool {
        if let Some(c) = &mut self.cast {
            let way = |more, less| pad.pressed(more) as i32 - pad.pressed(less) as i32;
            c.pad = [way(Button::Right, Button::Left), way(Button::Down, Button::Up)];
        }
        false
    }

    fn status(&self) -> &Status {
        &self.status
    }

    fn places(&self) -> Vec<(u64, Picture)> {
        self.zones.iter().filter(|z| z.keys.len() > 1 && !z.pieces.is_empty()).map(|z| {
            let [x0, y0, x1, y1] = z.bounds();
            let step = 1 + (x1 - x0).max(y1 - y0) / 256;
            let (w, h) = ((x1 - x0) / step, (y1 - y0) / step);
            let rgba = (0..w * h).flat_map(|i| z.at(x0 + i % w * step, y0 + i / w * step).map_or([0; 4], |c| [c[0], c[1], c[2], 255])).collect();
            (z.id as u64, Picture { width: w as usize, height: h as usize, rgba })
        }).collect()
    }

    fn look(&mut self, place: Option<u64>) {
        self.other = place.map(|p| p as u32);
        (self.dirty, self.age) = (true, 100);
        self.draw();
    }

    fn save(&mut self) -> Option<Vec<u8>> {
        let news = self.cast.as_mut().is_some_and(|c| std::mem::take(&mut c.news));
        if !std::mem::take(&mut self.changed) && !news {
            return None;
        }
        let mut o = b"MRAM3".to_vec();
        // D'abord qui fait mal, ce qui se ramasse, et à quoi ressemble le joueur.
        let known = self.cast.as_ref().map(|c| c.memory()).unwrap_or_default();
        o.extend((known.len() as i32).to_le_bytes());
        for (l, v) in known {
            o.extend(l.to_le_bytes());
            o.extend(v);
        }
        // Un écran seul (titre, menu) n'est pas un lieu.
        for z in self.zones.iter().filter(|z| z.keys.len() > 1) {
            let put = |o: &mut Vec<u8>, v: i32| o.extend(v.to_le_bytes());
            put(&mut o, z.id as i32);
            put(&mut o, z.pieces.len() as i32);
            put(&mut o, z.keys.len() as i32);
            z.keys.iter().flat_map(|(p, s)| [p[0], p[1], s[0], s[1]]).for_each(|v| put(&mut o, v));
            for (k, p) in &z.pieces {
                put(&mut o, k.0);
                put(&mut o, k.1);
                p.iter().for_each(|(c, n)| o.extend([c[0], c[1], c[2], *n]));
            }
        }
        Some(o)
    }

    fn load(&mut self, data: &[u8]) {
        if self.status.flat { return }
        // L'ancien format ne numérotait pas les lieux.
        let (old, last) = (data.strip_prefix(b"MRAM1"), data.strip_prefix(b"MRAM3"));
        let new = data.strip_prefix(b"MRAM2").or(last);
        let Some(mut d) = new.or(old) else { return };
        let mut count = 0;
        let int = |d: &mut &[u8]| {
            let (v, rest) = d.split_at_checked(4)?;
            *d = rest;
            Some(i32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        };
        if last.is_some() {
            for _ in 0..int(&mut d).unwrap_or(0) {
                let (Some(l), Some(v)) = (int(&mut d), int(&mut d)) else { return };
                if let Some(c) = &mut self.cast {
                    c.remember(l, v.to_le_bytes());
                }
            }
        }
        let size = (TILE * TILE) as usize * 4;
        let mut read = || -> Option<Zone> {
            count += 1;
            let id = if new.is_some() { int(&mut d)? as u32 } else { count };
            let (pieces, keys) = (int(&mut d)?, int(&mut d)?);
            let mut z = Zone::new(id);
            for _ in 0..keys {
                z.keys.push(([int(&mut d)?, int(&mut d)?], [int(&mut d)?, int(&mut d)?]));
            }
            for _ in 0..pieces {
                let k = (int(&mut d)?, int(&mut d)?);
                let (p, rest) = d.split_at_checked(size)?;
                d = rest;
                z.pieces.insert(k, p.chunks_exact(4).map(|c| ([c[0], c[1], c[2]], c[3])).collect());
            }
            Some(z)
        };
        while self.zones.len() < ZONES && let Some(z) = read() {
            self.zones.push(z);
        }
        // Au premier relevé, on cherche parmi ces lieux celui de l'image.
        (self.now, self.lost) = (0, 100);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Décor imaginaire, différent en chaque point.
    fn world(x: i32, y: i32, place: i32) -> [u8; 4] {
        let v = ((x / 8).wrapping_mul(374761393) ^ (y / 8).wrapping_mul(668265263) ^ place.wrapping_mul(1442695041)).wrapping_mul(1274126177);
        let v = (v >> 16 & 3) as u8 * 80;
        [v, v, v, 255]
    }

    struct Fake { pos: Pos, place: i32, dark: f32 }
    impl Core for Fake {
        fn info(&self) -> &'static emu_core::SystemInfo { unimplemented!() }
        fn run_frame(&mut self, _: &emu_core::Input, _: &mut Frame) {}
        fn reset(&mut self) {}
        fn configure(&mut self, _: &emu_core::Settings) {}
        fn save_state(&mut self) -> Vec<u8> { vec![] }
        fn load_state(&mut self, _: &[u8]) -> Result<(), String> { Ok(()) }
        fn scenery(&self, o: &mut Scenery) -> bool {
            (o.width, o.height, o.wrap) = (160, 144, [256; 2]);
            o.scroll = self.pos.map(|v| v.rem_euclid(256));
            o.pixels = (0..144).flat_map(|y| (0..160).map(move |x| (x, y)))
                .map(|(x, y)| world(self.pos[0] + x, self.pos[1] + y, self.place).map(|v| (v as f32 * self.dark) as u8))
                .map(|c| [c[0], c[1], c[2], 255]).collect();
            true
        }
    }

    #[test]
    fn follows_scrolling_doors_and_returns() {
        let (mut a, mut c) = (Automap::default(), Fake { pos: [0, 0], place: 1, dark: 1.0 });
        let f = Frame::default();
        let walk = |a: &mut Automap, c: &mut Fake, dx: i32, n: i32| for _ in 0..n {
            c.pos[0] += dx;
            a.update(c, &f);
        };
        walk(&mut a, &mut c, 12, 60);
        assert_eq!((a.zones.len(), a.pos), (1, [720 - 12, 0]));
        // Fondu, autre lieu, puis retour au point de départ.
        c.dark = 0.4;
        walk(&mut a, &mut c, 0, 6);
        (c.pos, c.place, c.dark) = ([40, 80], 2, 1.0);
        walk(&mut a, &mut c, 4, 30);
        assert_eq!((a.zones.len(), a.now), (2, 1));
        (c.pos, c.place) = ([12, 0], 1);
        walk(&mut a, &mut c, 0, 10);
        assert_eq!((a.zones.len(), a.now, a.pos), (2, 0, [0, 0]));
        // La carte est exacte, et survit à l'enregistrement.
        for x in (12..700).step_by(31) {
            assert_eq!(a.zones[0].at(x - 12, 50), Some([world(x, 50, 1)[0]; 3]));
        }
        // Un menu ne prend pas la place de la carte ; une pièce où l'on reste, si.
        (c.pos, c.place) = ([0, 0], 3);
        walk(&mut a, &mut c, 0, 40);
        assert!(a.zones.len() == 3 && a.status().map.as_ref().is_some_and(|m| m.place == 1 && m.view.is_none()));
        walk(&mut a, &mut c, 0, 500);
        assert!(a.status().map.as_ref().is_some_and(|m| m.place == 3 && m.view.is_some()));
        (c.pos, c.place) = ([12, 0], 1);
        walk(&mut a, &mut c, 0, 10);
        assert!(a.status().map.as_ref().is_some_and(|m| m.place == 1 && m.view.is_some()));
        // Consulter l'autre lieu, puis revenir au sien.
        let ids: Vec<u64> = a.places().iter().map(|p| p.0).collect();
        assert_eq!(ids, [1, 2]);
        a.look(Some(2));
        let m = a.status().map.clone().unwrap();
        assert!(m.place == 2 && m.view.is_none());
        a.look(None);
        let m = a.status().map.clone().unwrap();
        assert!(m.place == 1 && m.view.is_some());
        let saved = a.save().unwrap();
        let mut b = Automap::default();
        b.load(&saved);
        c.pos = [300, 0];
        walk(&mut b, &mut c, 2, 12);
        assert_eq!(b.zones.len(), 2);
        assert_eq!(b.places().iter().map(|p| p.0).collect::<Vec<_>>(), ids);
        assert_eq!(b.zones[b.now].at(b.pos[0] + 9, 50), Some([world(c.pos[0] + 9, 50, 1)[0]; 3]));
    }
}
