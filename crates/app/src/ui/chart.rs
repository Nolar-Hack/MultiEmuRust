//! Habillage de la carte : bords qui se dissolvent, halo, fond, et apparition
//! des endroits que l'on découvre.

use super::{Images, Look, mix};
use companion::Map;
use egui::{Color32, Mesh, Pos2, Rect, TextureHandle, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Marge ajoutée autour de l'image, en pixels de carte.
pub const PAD: usize = 24;
/// Largeur du bord qui se dissout.
const FRINGE: i32 = 14;
/// Côté des carrés qui apparaissent, et de ceux du halo.
const CELL: usize = 16;
const HALO: usize = 8;
/// Durée de l'apparition d'un carré, en secondes.
const BIRTH: f64 = 0.55;

#[derive(Clone, Copy, PartialEq)]
pub enum Style { Glow, Paper, Plain }

impl Style {
    pub fn of(s: &str) -> Self {
        match s { "paper" => Self::Paper, "plain" => Self::Plain, _ => Self::Glow }
    }
    fn ground(self, look: &Look) -> Color32 {
        match self { Self::Paper => Color32::from_rgb(0xE4, 0xD3, 0xA8), _ => look.panel }
    }
}

#[derive(Default)]
pub struct Chart {
    /// Carrés connus de chaque lieu, en cases du monde.
    known: HashMap<u64, Vec<(i32, i32)>>,
    /// Carrés en train d'apparaître, et depuis quand.
    born: Vec<((i32, i32), f64)>,
    place: u64,
    version: u64,
    /// Carte habillée en service, et celle qu'un autre fil prépare.
    worn: Option<Worn>,
    work: Option<Receiver<Worn>>,
}

type Pixels = (usize, usize, Vec<u8>);
struct Worn { map: Map, style: Style, look: Pixels, halo: Pixels }
impl Worn {
    fn new(map: Map, style: Style) -> Self {
        Self { look: dress(&map, style), halo: halo(&map), map, style }
    }
}
/// En dessous de tant de pixels, l'habillage est immédiat ; au-delà, il ne doit pas retarder le jeu.
const SMALL: usize = 200_000;

/// Trame ordonnée : le bord se défait en pixels, comme dans les jeux d'époque.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Image élargie, dont les bords débordent un peu sur l'inconnu.
pub fn dress(m: &Map, style: Style) -> (usize, usize, Vec<u8>) {
    let (w, h) = (m.image.width, m.image.height);
    let (tw, th) = (w + PAD * 2, h + PAD * 2);
    let mut out = vec![0u8; tw * th * 4];
    let src = &m.image.rgba;
    for y in 0..h {
        out[((y + PAD) * tw + PAD) * 4..][..w * 4].copy_from_slice(&src[y * w * 4..][..w * 4]);
    }
    if style == Style::Plain || w == 0 || h == 0 {
        return (tw, th, out);
    }
    let known = |x: i32, y: i32| x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && src[(y as usize * w + x as usize) * 4 + 3] != 0;
    // Huit pixels de côté suffisent à repérer les abords : le reste n'est pas parcouru.
    let (bw, bh) = (tw.div_ceil(8), th.div_ceil(8));
    let mut full = vec![0u8; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let n = (0..4).flat_map(|j| (0..4).map(move |i| (i, j)))
                .filter(|(i, j)| known((bx * 8 + i * 2 + 1) as i32 - PAD as i32, (by * 8 + j * 2 + 1) as i32 - PAD as i32)).count();
            full[by * bw + bx] = match n { 0 => 0, 16 => 2, _ => 1 };
        }
    }
    let near = |bx: usize, by: usize| (by.saturating_sub(2)..(by + 3).min(bh)).any(|y| (bx.saturating_sub(2)..(bx + 3).min(bw)).any(|x| full[y * bw + x] != 0));
    let ink = |c: [u8; 3]| match style {
        // Encre brune : les abords deviennent un lavis.
        Style::Paper => { let l = (c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32) / 10; [110 + l / 4, 78 + l / 4, 40 + l / 5].map(|v| v.min(255) as u8) }
        _ => c.map(|v| (v as u32 * 5 / 8) as u8),
    };
    for by in 0..bh {
        for bx in 0..bw {
            if full[by * bw + bx] == 2 || !near(bx, by) {
                continue;
            }
            for y in by * 8..(by * 8 + 8).min(th) {
                for x in bx * 8..(bx * 8 + 8).min(tw) {
                    let (sx, sy) = (x as i32 - PAD as i32, y as i32 - PAD as i32);
                    if known(sx, sy) {
                        continue;
                    }
                    // Le connu le plus proche, cherché dans huit directions.
                    let hit = (1..=FRINGE).find_map(|d| {
                        [(d, 0), (-d, 0), (0, d), (0, -d), (d * 5 / 7, d * 5 / 7), (-d * 5 / 7, d * 5 / 7), (d * 5 / 7, -d * 5 / 7), (-d * 5 / 7, -d * 5 / 7)]
                            .into_iter().map(|(i, j)| (sx + i, sy + j)).find(|p| known(p.0, p.1)).map(|p| (d, p))
                    });
                    let Some((d, (kx, ky))) = hit else { continue };
                    // Deux pixels à la fois : le grain reste visible une fois agrandi.
                    let grain = BAYER[y / 2 % 4][x / 2 % 4] as i32;
                    if (FRINGE - d) * 16 / FRINGE > grain {
                        let k = (ky as usize * w + kx as usize) * 4;
                        let c = ink([src[k], src[k + 1], src[k + 2]]);
                        out[(y * tw + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
        }
    }
    (tw, th, out)
}

/// Silhouette floue de l'exploré, en blanc : elle se teinte au dessin.
fn halo(m: &Map) -> (usize, usize, Vec<u8>) {
    let (w, h) = ((m.image.width + PAD * 2).div_ceil(HALO), (m.image.height + PAD * 2).div_ceil(HALO));
    let mut a: Vec<f32> = (0..w * h).map(|i| {
        let (x, y) = ((i % w * HALO + HALO / 2) as i32 - PAD as i32, (i / w * HALO + HALO / 2) as i32 - PAD as i32);
        (x >= 0 && y >= 0 && (x as usize) < m.image.width && (y as usize) < m.image.height && m.image.rgba[(y as usize * m.image.width + x as usize) * 4 + 3] != 0) as u8 as f32
    }).collect();
    for _ in 0..2 {
        for (dx, dy) in [(1, 0), (0, 1)] {
            let b = a.clone();
            let at = |x: i32, y: i32| if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { 0.0 } else { b[y as usize * w + x as usize] };
            for (i, v) in a.iter_mut().enumerate() {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                *v = (at(x - dx, y - dy) + at(x, y) * 2.0 + at(x + dx, y + dy)) / 4.0;
            }
        }
    }
    // Rien au bord de la texture : le halo n'y serait pas coupé net.
    let rgba = a.iter().enumerate().flat_map(|(i, v)| {
        let edge = i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1;
        [255, 255, 255, if edge { 0 } else { (v * 255.0) as u8 }]
    }).collect();
    (w, h, rgba)
}

/// Où et comment la carte est montrée : zone de l'écran, point de carte au centre, agrandissement.
#[derive(Clone, Copy)]
pub struct Frame { pub area: Rect, pub center: Pos2, pub zoom: f32 }
impl Frame {
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.area.center() + (pos2(x, y) - self.center) * self.zoom
    }
}

impl Chart {
    pub fn show(&mut self, ui: &egui::Ui, f: Frame, m: &Map, player: Pos2, style: Style, look: &Look, images: &mut Images, round: u8) {
        let ctx = ui.ctx();
        let clock = ui.input(|i| i.time);
        let p = ui.painter();
        let ground = style.ground(look);
        p.rect_filled(f.area, round, ground);
        if style != Style::Plain {
            self.grid(ui, f, m, style, look, round);
        }
        self.prepare(m, style);
        // En attendant la nouvelle, l'ancienne reste à sa place dans le monde.
        let Some(worn) = self.worn.take().filter(|w| w.map.place == m.place) else { return };
        let old = &worn.map;
        let whole = {
            let (pad, k) = (PAD as f32, old.step / m.step);
            let at = |x: f32, y: f32| f.at((old.origin[0] - m.origin[0]) / m.step + x * k, (old.origin[1] - m.origin[1]) / m.step + y * k);
            Rect::from_two_pos(at(-pad, -pad), at(old.image.width as f32 + pad, old.image.height as f32 + pad))
        };
        let t = images.get(ctx, &format!("carte {}", worn.style as u8), old.version, true, || worn.look.clone());
        if style != Style::Plain {
            let g = images.get(ctx, "halo", old.version, false, || worn.halo.clone());
            let (tint, shift) = match style {
                Style::Paper => (Color32::from_rgba_unmultiplied(70, 40, 10, 130), vec2(2.0, 4.0)),
                _ => (look.accent.gamma_multiply(0.42), Vec2::ZERO),
            };
            paste(p, &g, whole.translate(shift), f.area, round, tint);
        }
        let tint = if style == Style::Paper { Color32::from_rgb(255, 246, 224) } else { Color32::WHITE };
        paste(p, &t, whole, f.area, round, tint);
        self.reveal(ui, f, &worn.map, m, player, clock, look, ground, style);
        self.worn = Some(worn);
    }

    /// Habille la carte si elle a changé, dans un autre fil quand elle est grande.
    fn prepare(&mut self, m: &Map, style: Style) {
        if let Some(work) = &self.work {
            match work.try_recv() {
                Ok(w) => (self.worn, self.work) = (Some(w), None),
                Err(TryRecvError::Disconnected) => self.work = None,
                Err(TryRecvError::Empty) => return,
            }
        }
        if self.worn.as_ref().is_some_and(|w| w.map.version == m.version && w.map.place == m.place && w.style == style) {
            return;
        }
        let map = Map { marks: vec![], ..m.clone() };
        if m.image.width * m.image.height <= SMALL {
            self.worn = Some(Worn::new(map, style));
            return;
        }
        let (tx, rx) = channel();
        self.work = Some(rx);
        std::thread::spawn(move || tx.send(Worn::new(map, style)));
    }

    /// Papier quadrillé ou points, qui suivent la carte.
    fn grid(&self, ui: &egui::Ui, f: Frame, m: &Map, style: Style, look: &Look, round: u8) {
        let step = 32.0 * if f.zoom < 0.8 { 2.0 } else { 1.0 };
        let p = ui.painter_at(f.area.shrink(round as f32 / 3.0));
        let half = f.area.size() / f.zoom / 2.0;
        // Calé sur le monde : le motif ne saute pas quand l'image s'agrandit.
        let base = pos2(-m.origin[0] / m.step, -m.origin[1] / m.step);
        let first = |c: f32, half: f32, base: f32| ((c - half - base) / step).floor() * step + base;
        let (x0, y0) = (first(f.center.x, half.x, base.x), first(f.center.y, half.y, base.y));
        let (nx, ny) = ((half.x * 2.0 / step) as i32 + 2, (half.y * 2.0 / step) as i32 + 2);
        if nx * ny > 4000 {
            return;
        }
        let mut mesh = Mesh::default();
        match style {
            Style::Paper => {
                let line = Color32::from_rgba_unmultiplied(120, 84, 40, 38);
                for i in 0..nx {
                    let x = f.at(x0 + i as f32 * step, 0.0).x;
                    mesh.add_colored_rect(Rect::from_min_max(pos2(x, f.area.top()), pos2(x + 1.0, f.area.bottom())), line);
                }
                for j in 0..ny {
                    let y = f.at(0.0, y0 + j as f32 * step).y;
                    mesh.add_colored_rect(Rect::from_min_max(pos2(f.area.left(), y), pos2(f.area.right(), y + 1.0)), line);
                }
            }
            _ => {
                let dot = mix(look.panel, look.accent, 0.30);
                for j in 0..ny {
                    for i in 0..nx {
                        mesh.add_colored_rect(Rect::from_center_size(f.at(x0 + i as f32 * step, y0 + j as f32 * step), Vec2::splat(2.0)), dot);
                    }
                }
            }
        }
        p.add(mesh);
    }

    /// Les carrés tout juste découverts s'ouvrent en partant du joueur.
    fn reveal(&mut self, ui: &egui::Ui, f: Frame, m: &Map, shown: &Map, player: Pos2, clock: f64, look: &Look, ground: Color32, style: Style) {
        // Les jeux dont on lit la carte entière n'ont rien à découvrir.
        if shown.view.is_none() || style == Style::Plain {
            self.born.clear();
            return;
        }
        let unit = CELL as f32 / m.step;
        let offset = |c: (i32, i32)| pos2((c.0 as f32 * CELL as f32 - m.origin[0]) / m.step, (c.1 as f32 * CELL as f32 - m.origin[1]) / m.step);
        if self.version != m.version || self.place != m.place {
            if self.place != m.place {
                self.born.clear();
            }
            (self.version, self.place) = (m.version, m.place);
            let (w, h) = (m.image.width, m.image.height);
            let (x0, y0) = ((m.origin[0] / CELL as f32).floor() as i32, (m.origin[1] / CELL as f32).floor() as i32);
            let (nx, ny) = ((w as f32 / unit) as i32 + 1, (h as f32 / unit) as i32 + 1);
            let mut now = vec![];
            for j in 0..ny {
                for i in 0..nx {
                    let c = (x0 + i, y0 + j);
                    let q = offset(c) + Vec2::splat(unit / 2.0);
                    if q.x >= 0.0 && q.y >= 0.0 && (q.x as usize) < w && (q.y as usize) < h && m.image.rgba[(q.y as usize * w + q.x as usize) * 4 + 3] != 0 {
                        now.push(c);
                    }
                }
            }
            // Rangés ligne par ligne, donc triés.
            now.sort_unstable();
            if let Some(old) = self.known.get(&m.place) {
                let fresh: Vec<_> = now.iter().filter(|c| old.binary_search(c).is_err()).copied().collect();
                // Beaucoup d'un coup : une carte retrouvée, pas une découverte.
                if fresh.len() < 700 {
                    let far = |c: (i32, i32)| (offset(c) - player).length() * m.step;
                    let near = fresh.iter().map(|c| far(*c)).fold(f32::MAX, f32::min);
                    self.born.extend(fresh.into_iter().map(|c| {
                        // Un peu de désordre, toujours le même pour un carré donné.
                        let noise = (c.0.wrapping_mul(73) ^ c.1.wrapping_mul(151)).rem_euclid(17) as f64 / 17.0;
                        (c, clock + ((far(c) - near) as f64 / 420.0).min(0.6) + noise * 0.16)
                    }));
                }
            }
            if self.known.len() > 64 {
                self.known.clear();
            }
            self.known.insert(m.place, now);
        }
        self.born.retain(|b| clock - b.1 < BIRTH);
        let p = ui.painter_at(f.area);
        let mut mesh = Mesh::default();
        let glow = if style == Style::Paper { Color32::from_rgb(0x8A, 0x5A, 0x24) } else { look.accent };
        for (c, since) in &self.born {
            let q = offset(*c);
            // `f` est réglé sur la carte la plus récente.
            let at = |x: f32, y: f32| f.at((x * m.step + m.origin[0] - shown.origin[0]) / shown.step, (y * m.step + m.origin[1] - shown.origin[1]) / shown.step);
            let r = Rect::from_two_pos(at(q.x, q.y), at(q.x + unit, q.y + unit));
            if !r.intersects(f.area) {
                continue;
            }
            let t = ((clock - since) / BIRTH).clamp(0.0, 1.0) as f32;
            if t < 0.45 {
                // Le voile se retire vers le centre du carré, et laisse voir le décor.
                let k = 1.0 - (t / 0.45).powi(2);
                mesh.add_colored_rect(r.expand(0.5), ground.gamma_multiply(k));
                mesh.add_colored_rect(Rect::from_center_size(r.center(), r.size() * k * 0.72), glow.gamma_multiply(0.85 * t / 0.45));
            } else {
                mesh.add_colored_rect(r, glow.gamma_multiply(0.38 * (1.0 - (t - 0.45) / 0.55)));
            }
        }
        p.add(mesh);
    }
}

/// Partie visible d'une texture posée sur `whole`, coins arrondis.
fn paste(p: &egui::Painter, t: &TextureHandle, whole: Rect, area: Rect, round: u8, tint: Color32) {
    let seen = whole.intersect(area);
    if !seen.is_positive() {
        return;
    }
    let uv = |q: Pos2| pos2((q.x - whole.left()) / whole.width(), (q.y - whole.top()) / whole.height());
    // Seuls les coins de la zone sont ronds, pas ceux de la carte.
    let r = |on: bool| if on { round } else { 0 };
    let (l, t0, ri, b) = (seen.left() <= area.left() + 0.5, seen.top() <= area.top() + 0.5, seen.right() >= area.right() - 0.5, seen.bottom() >= area.bottom() - 0.5);
    let corners = egui::CornerRadius { nw: r(l && t0), ne: r(ri && t0), sw: r(l && b), se: r(ri && b) };
    p.add(egui::epaint::RectShape::filled(seen, corners, tint).with_texture(t.id(), Rect::from_min_max(uv(seen.min), uv(seen.max))));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une grande carte en escalier, bien plus découpée qu'en jeu.
    #[test]
    fn dresses_a_large_map_quickly() {
        let (w, h) = (2048usize, 1024usize);
        let rgba = (0..w * h).flat_map(|i| if (i % w / 64 + i / w / 64) % 3 == 0 { [0; 4] } else { [90, 160, 60, 255] }).collect();
        let image = std::sync::Arc::new(companion::Picture { width: w, height: h, rgba });
        let m = Map { title: String::new(), image, place: 1, origin: [0.0; 2], step: 1.0, version: 1, marks: vec![], view: None, spots: Default::default() };
        let t = std::time::Instant::now();
        let (tw, th, out) = dress(&m, Style::Glow);
        let first = t.elapsed();
        let _ = halo(&m);
        println!("bords {first:?}, halo {:?}", t.elapsed() - first);
        // Le connu reste intact, l'inconnu voisin reçoit des pixels.
        let at = |x: usize, y: usize| &out[((y + PAD) * tw + x + PAD) * 4..][..4];
        assert_eq!((tw, th), (w + PAD * 2, h + PAD * 2));
        assert_eq!(at(70, 5), [90, 160, 60, 255]);
        assert!((50..64).any(|x| at(x, 5)[3] == 255) && at(32, 32)[3] == 0);
    }
}
