//! Bordures dessinées : la coque de chaque console en gros plan, autour de l'écran.
//! Tout est tracé ici à la taille de la fenêtre. Aucune image ni logo d'origine n'est repris.
//!
//! L'unité vaut un centième de la hauteur : l'écran va de -50 à 50, le centre est à zéro.

use crate::bezel::Rect;
use skrifa::{FontRef, MetadataProvider, instance::Size, outline::{DrawSettings, OutlinePen}};

pub type Rgb = [f32; 3];

/// Ce qui entoure l'écran du jeu.
#[derive(Clone, PartialEq, Debug)]
pub enum Scene {
    /// Une console, et la couleur de sa coque si ce n'est pas celle d'origine.
    Console(String, Option<Rgb>),
    Plain { body: Rgb, wood: bool },
}

pub const fn hex(v: u32) -> Rgb {
    [(v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0]
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Encre d'un mot posé sur la coque : éclaircie ou assombrie si on ne la lirait plus.
fn legible(ink: Rgb, on: Rgb) -> Rgb {
    let light = |c: Rgb| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    if (light(ink) - light(on)).abs() > 0.22 { ink } else { mix(on, if light(on) > 0.45 { INK } else { [1.0; 3] }, 0.68) }
}

const INK: Rgb = hex(0x101014);
const RED: Rgb = hex(0xE0202A);

/// Une bande de l'image : chaque cœur dessine la sienne.
struct Paper { top: usize, w: usize, px: Vec<[f32; 4]>, mid: (f32, f32), u: f32 }

/// Matière d'une pièce. `lift` : hauteur de l'arête, négative pour un creux.
#[derive(Clone, Copy)]
struct Skin { ink: Rgb, lift: f32, shadow: f32, fade: f32 }

fn flat(ink: Rgb) -> Skin { Skin { ink, lift: 0.0, shadow: 0.0, fade: 0.0 } }
fn raised(ink: Rgb, lift: f32) -> Skin { Skin { ink, lift, shadow: lift * 1.6, fade: 0.10 } }
fn sunk(ink: Rgb, lift: f32) -> Skin { Skin { ink, lift: -lift, shadow: 0.0, fade: 0.0 } }

/// Distance signée à un rectangle arrondi, donné par son centre et ses demi-côtés.
fn block(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh);
    let (qx, qy) = ((x - cx).abs() - hw + r, (y - cy).abs() - hh + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}
/// Distance à un trait épais, aux bouts ronds.
fn stick(x: f32, y: f32, a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    (x - a.0 - dx * t).hypot(y - a.1 - dy * t) - r
}

impl Paper {
    fn rows(&self) -> usize { self.px.len() / self.w }

    /// Passe sur les pixels d'une zone : place en unités, et la couleur à changer.
    fn each(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), mut f: impl FnMut(f32, f32, &mut [f32; 4])) {
        let (u, w, top, mid) = (self.u, self.w, self.top, self.mid);
        let col = |x: f32| ((x * u + mid.0).max(0.0) as usize).min(w);
        let line = |y: f32| ((y * u + mid.1).max(0.0) as usize).clamp(top, top + self.px.len() / w) - top;
        let (a, b) = (col(x0 - 0.1), col(x1 + 0.1 + 1.0 / u));
        for y in line(y0 - 0.1)..line(y1 + 0.1 + 1.0 / u) {
            let uy = ((y + top) as f32 + 0.5 - mid.1) / u;
            for (x, px) in self.px[y * w + a..y * w + b.max(a)].iter_mut().enumerate() {
                f(((x + a) as f32 + 0.5 - mid.0) / u, uy, px);
            }
        }
    }

    /// Une pièce, d'après sa distance signée : ombre, matière, arête éclairée d'en haut.
    fn shape(&mut self, zone: (f32, f32, f32, f32), s: Skin, d: impl Fn(f32, f32) -> f32) {
        let (u, spread) = (self.u, s.shadow);
        let (_, y0, _, y1) = zone;
        self.each((zone.0 - spread, zone.1 - spread, zone.2 + spread, zone.3 + spread * 1.8), |x, y, px| {
            let dist = d(x, y);
            let cover = (0.5 - dist * u).clamp(0.0, 1.0);
            if spread > 0.0 && cover < 1.0 {
                let k = (1.0 - d(x, y - spread * 0.7).max(0.0) / spread).clamp(0.0, 1.0);
                (0..3).for_each(|i| px[i] *= 1.0 - 0.55 * k * k);
            }
            if cover <= 0.0 { return }
            let mut light = 1.0 + s.fade * (0.5 - (y - y0) / (y1 - y0).max(0.1)) * 2.0;
            let edge = s.lift.abs();
            if edge > 0.0 && dist > -edge {
                let (nx, ny) = (d(x + 0.05, y) - d(x - 0.05, y), d(x, y + 0.05) - d(x, y - 0.05));
                let up = -(nx * 0.35 + ny * 0.94) / nx.hypot(ny).max(1e-4);
                light += s.lift.signum() * up * (1.0 + dist / edge) * 0.45;
            }
            // Un noir pur ne prendrait pas la lumière.
            let ink = s.ink.map(|c| c * light + (light - 1.0).max(0.0) * 0.12);
            (0..3).for_each(|i| px[i] += (ink[i] - px[i]) * cover);
        });
    }

    fn slab(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, s: Skin) {
        let (hw, hh) = (w / 2.0, h / 2.0);
        self.shape((x - hw, y - hh, x + hw, y + hh), s, |a, b| block(a, b, x, y, hw, hh, r));
    }
    fn disc(&mut self, x: f32, y: f32, r: f32, s: Skin) {
        self.shape((x - r, y - r, x + r, y + r), s, |a, b| (a - x).hypot(b - y) - r);
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), r: f32, s: Skin) {
        self.shape((a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r), s, |x, y| stick(x, y, a, b, r));
    }

    /// Croix directionnelle, posée dans son creux.
    fn cross(&mut self, x: f32, y: f32, r: f32, ink: Rgb) {
        let t = r * 0.34;
        self.shape((x - r, y - r, x + r, y + r), raised(ink, r * 0.10), |a, b| block(a, b, x, y, r, t, t * 0.35).min(block(a, b, x, y, t, r, t * 0.35)));
        self.disc(x, y, t * 0.72, sunk(ink, r * 0.05));
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let (px, py) = (x + dx * r * 0.70, y + dy * r * 0.70);
            let side = r * 0.13;
            self.line((px - dy * side, py - dx * side), (px + dy * side, py + dx * side), r * 0.035, flat(mix(ink, [0.0; 3], 0.45)));
        }
    }

    /// Bouton rond et bombé, avec son reflet.
    fn button(&mut self, x: f32, y: f32, r: f32, ink: Rgb, name: &str, on: Rgb) {
        self.disc(x, y, r * 1.12, sunk(mix(ink, [0.0; 3], 0.7), r * 0.10));
        self.disc(x, y, r, raised(ink, r * 0.16));
        let r2 = r * 0.72;
        self.each((x - r, y - r, x + r, y + r), |a, b, px| {
            let k = (1.0 - (a - x + r * 0.2).hypot((b - y + r * 0.35) * 1.4) / r2).clamp(0.0, 1.0);
            (0..3).for_each(|i| px[i] += (1.0 - px[i]) * 0.16 * k);
        });
        self.text(name, x, y, r * 0.95, 60.0, on);
    }

    /// Voyant et son halo.
    fn led(&mut self, x: f32, y: f32, r: f32, ink: Rgb, on: bool) {
        self.disc(x, y, r * 1.35, sunk(INK, r * 0.4));
        self.disc(x, y, r, flat(if on { ink } else { mix(ink, INK, 0.75) }));
        if !on { return }
        let far = r * 5.0;
        self.each((x - far, y - far, x + far, y + far), |a, b, px| {
            let d = (a - x).hypot(b - y);
            let (glow, core) = ((1.0 - d / far).max(0.0), (1.0 - d / (r * 0.7)).clamp(0.0, 1.0));
            (0..3).for_each(|i| px[i] += (ink[i] - px[i]) * 0.40 * glow * glow + (1.0 - px[i]) * core * 0.6);
        });
    }

    /// Fentes en biais ou droites, comme devant un haut-parleur.
    fn slots(&mut self, x: f32, y: f32, w: f32, n: usize, step: f32, lean: f32, ink: Rgb) {
        for i in 0..n {
            let y = y + (i as f32 - (n as f32 - 1.0) / 2.0) * step;
            self.line((x - w / 2.0, y + lean), (x + w / 2.0, y - lean), step * 0.24, sunk(mix(ink, [0.0; 3], 0.72), step * 0.22));
        }
    }
    fn holes(&mut self, x: f32, y: f32, r: f32, step: f32, ink: Rgb) {
        let n = (r / step) as i32;
        for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))).filter(|(i, j)| ((i * i + j * j) as f32).sqrt() * step <= r) {
            self.disc(x + i as f32 * step, y + j as f32 * step, step * 0.27, sunk(mix(ink, [0.0; 3], 0.8), step * 0.16));
        }
    }

    /// Une ligne centrée en `x`, `y`, réduite pour tenir dans `room`.
    fn text(&mut self, t: &str, x: f32, y: f32, size: f32, room: f32, ink: Rgb) {
        self.words(&[(t, ink)], x, y, size, room);
    }
    fn words(&mut self, list: &[(&str, Rgb)], x: f32, y: f32, size: f32, room: f32) {
        let whole: f32 = list.iter().map(|t| outline(t.0, 1.0).1).sum();
        if whole <= 0.0 { return }
        let size = size.min(room / whole);
        let mut at = x - whole * size / 2.0;
        for (t, ink) in list {
            let (lines, w) = outline(t, size);
            self.fill(&lines, at, y + size * 0.35, *ink);
            at += w;
        }
    }

    /// Remplit un contour : quatre passages par ligne, bords exacts en largeur.
    fn fill(&mut self, lines: &[[f32; 4]], x: f32, y: f32, ink: Rgb) {
        const PASSES: usize = 4;
        let (u, mid) = (self.u, self.mid);
        let lines: Vec<[f32; 4]> = lines.iter().map(|l| [(l[0] + x) * u + mid.0, (l[1] + y) * u + mid.1, (l[2] + x) * u + mid.0, (l[3] + y) * u + mid.1]).collect();
        let low = lines.iter().fold(f32::MAX, |m, l| m.min(l[1]).min(l[3])).max(0.0) as usize;
        let high = lines.iter().fold(0.0f32, |m, l| m.max(l[1]).max(l[3])) as usize + 1;
        let mut cover = vec![0.0f32; self.w];
        for row in low.max(self.top)..high.min(self.top + self.rows()) {
            cover.fill(0.0);
            for pass in 0..PASSES {
                let sy = row as f32 + (pass as f32 + 0.5) / PASSES as f32;
                let mut hits: Vec<(f32, i32)> = lines.iter().filter(|l| (l[1] <= sy) != (l[3] <= sy))
                    .map(|l| (l[0] + (sy - l[1]) / (l[3] - l[1]) * (l[2] - l[0]), if l[3] > l[1] { 1 } else { -1 })).collect();
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut turn = 0;
                for pair in hits.windows(2) {
                    turn += pair[0].1;
                    if turn == 0 { continue }
                    let (a, b) = (pair[0].0.clamp(0.0, self.w as f32), pair[1].0.clamp(0.0, self.w as f32));
                    for (c, i) in cover[a as usize..(b.ceil() as usize)].iter_mut().zip(a as usize..) {
                        *c += (b.min(i as f32 + 1.0) - a.max(i as f32)).max(0.0) / PASSES as f32;
                    }
                }
            }
            let from = (row - self.top) * self.w;
            for (px, c) in self.px[from..from + self.w].iter_mut().zip(&cover).filter(|c| *c.1 > 0.0) {
                (0..3).for_each(|i| px[i] += (ink[i] - px[i]) * c.min(1.0));
            }
        }
    }
}

/// Contours d'un texte, en petits segments, et sa largeur.
fn outline(t: &str, size: f32) -> (Vec<[f32; 4]>, f32) {
    struct Pen { out: Vec<[f32; 4]>, x: f32, at: (f32, f32), start: (f32, f32) }
    impl Pen {
        fn go(&mut self, x: f32, y: f32) {
            self.out.push([self.at.0 + self.x, -self.at.1, x + self.x, -y]);
            self.at = (x, y);
        }
    }
    impl OutlinePen for Pen {
        fn move_to(&mut self, x: f32, y: f32) { (self.at, self.start) = ((x, y), (x, y)) }
        fn line_to(&mut self, x: f32, y: f32) { self.go(x, y) }
        fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
            let a = self.at;
            for i in 1..=6 {
                let t = i as f32 / 6.0;
                let k = 1.0 - t;
                self.go(k * k * a.0 + 2.0 * k * t * cx + t * t * x, k * k * a.1 + 2.0 * k * t * cy + t * t * y);
            }
        }
        fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
            let a = self.at;
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                let k = 1.0 - t;
                let f = |a: f32, b: f32, c: f32, d: f32| k * k * k * a + 3.0 * k * k * t * b + 3.0 * k * t * t * c + t * t * t * d;
                self.go(f(a.0, ax, bx, x), f(a.1, ay, by, y));
            }
        }
        fn close(&mut self) { let s = self.start; self.go(s.0, s.1) }
    }
    let Ok(font) = FontRef::new(include_bytes!("../assets/Outfit.ttf")) else { return (vec![], 0.0) };
    let place = font.axes().location([("wght", 700.0)]);
    let (map, glyphs, wide) = (font.charmap(), font.outline_glyphs(), font.glyph_metrics(Size::new(size), &place));
    let mut pen = Pen { out: vec![], x: 0.0, at: (0.0, 0.0), start: (0.0, 0.0) };
    for id in t.chars().filter_map(|c| map.map(c)) {
        if let Some(g) = glyphs.get(id) { let _ = g.draw(DrawSettings::unhinted(Size::new(size), &place), &mut pen); }
        // Un peu d'air entre les lettres, comme sur un appareil.
        pen.x += wide.advance_width(id).unwrap_or(0.0) + size * 0.04;
    }
    (pen.out, pen.x)
}

/// Place de l'écran et des côtés.
#[derive(Clone, Copy)]
struct Plan {
    /// Moitié de la largeur visible.
    half: f32,
    /// Écran : centre et demi-côtés.
    y: f32, hw: f32, hh: f32,
    /// Cadre : demi-largeur, et marge en haut et en bas.
    fw: f32, up: f32, down: f32,
    /// Milieu d'un côté, sa largeur, et l'échelle de ce qu'on y pose.
    side: f32, room: f32, k: f32,
    led: bool, pad: bool,
}

const POCKET: [&str; 5] = ["gb", "gbc", "gba", "gg", "psp"];

pub struct Shell { pub rgba: Vec<u8>, pub hole: Rect, /** Largeur du bord qui reflète le jeu. */ pub band: f32 }

pub fn draw(scene: &Scene, led: bool, pad: bool, size: f32, width: u32, height: u32, aspect: f32) -> Shell {
    let (w, h) = (width as f32, height as f32);
    let id = match scene { Scene::Console(s, _) => s.as_str(), _ => "" };
    let pocket = POCKET.contains(&id);
    let sh = (h * size).min(w * size / aspect).floor();
    let sw = (sh * aspect).floor();
    let u = h / 100.0;
    let margin = 50.0 - sh / u / 2.0;
    // Le nom de la console s'écrit sous l'écran d'une portable.
    let shift = if matches!(id, "gbc" | "gba" | "gg") { -(margin * 0.24).min(2.6) } else { 0.0 };
    let hole = Rect { x: ((w - sw) / 2.0).floor(), y: ((h - sh) / 2.0 + shift * u).floor(), w: sw, h: sh };
    let (half, hw, hh) = (w / u / 2.0, sw / u / 2.0, sh / u / 2.0);
    let air = half - hw;
    let edge = margin.min(8.0);
    let fw = hw + (edge * if pocket { 1.05 } else { 0.85 }).min(air * 0.8);
    let room = half - fw;
    let g = Plan {
        half, y: shift, hw, hh, fw, up: (edge + shift) * 0.80, down: (edge - shift) * 0.80,
        side: (fw + half) / 2.0, room, k: (room / 25.0).clamp(0.4, 1.35), led, pad,
    };
    let band = if pocket { 1.3 } else { 3.6 } * (edge / 8.0).min(1.0);
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get()).min(6);
    let part = (height as usize).div_ceil(cores);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    std::thread::scope(|t| {
        for (i, out) in rgba.chunks_mut(part * width as usize * 4).enumerate() {
            t.spawn(move || {
                let mut p = Paper { top: i * part, w: width as usize, px: vec![[0.0, 0.0, 0.0, 1.0]; out.len() / 4], mid: (w / 2.0, h / 2.0), u };
                match scene {
                    Scene::Plain { body, wood } => plain(&mut p, &g, *body, *wood, band),
                    Scene::Console(id, coat) => console(&mut p, &g, id, *coat, band),
                }
                let r = if pocket { 0.7 } else { 1.8 };
                p.each((-hw - 2.0, shift - hh - 2.0, hw + 2.0, shift + hh + 2.0), |x, y, px| {
                    let d = (block(x, y, 0.0, shift, hw, hh, r) * u + 0.5).clamp(0.0, 1.0);
                    px[3] = px[3].min(d);
                });
                for (o, c) in out.chunks_exact_mut(4).zip(&p.px) {
                    (0..4).for_each(|i| o[i] = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                }
            });
        }
    });
    Shell { rgba, hole, band: band * u }
}

/// Fond en plastique : lumière d'en haut et grain très léger.
fn body(p: &mut Paper, ink: Rgb) {
    let u = p.u;
    p.each((-999.0, -60.0, 999.0, 60.0), |x, y, px| {
        let (a, b) = ((x * u + 9000.0) as u32, (y * u + 9000.0) as u32);
        let grain = ((a.wrapping_mul(374761393) ^ b.wrapping_mul(668265263)).wrapping_mul(1274126177) >> 24) as f32 / 255.0;
        let light = 0.97 - 0.0018 * y + (grain - 0.5) * 0.022;
        (0..3).for_each(|i| px[i] = ink[i] * light);
    });
}

/// Bord en biais entre le cadre et la vitre. Il laisse passer le reflet du jeu.
fn slope(p: &mut Paper, g: &Plan, ink: Rgb, band: f32, r: f32) {
    let u = p.u;
    let g = *g;
    p.each((-g.hw - band, g.y - g.hh - band, g.hw + band, g.y + g.hh + band), |x, y, px| {
        let cover = (0.5 - block(x, y, 0.0, g.y, g.hw + band, g.hh + band, r) * u).clamp(0.0, 1.0);
        if cover <= 0.0 { return }
        let (dx, dy) = (x.abs() - g.hw, (y - g.y).abs() - g.hh);
        let t = (dx.max(dy) / band).clamp(0.0, 1.0);
        let light = if dy > dx { if y < g.y { 0.45 } else { 1.5 } } else { 0.85 };
        let seam = 1.0 - 0.35 * (1.0 - (dx - dy).abs() / 0.35).max(0.0);
        let c = ink.map(|c| c * light * seam * (0.35 + 0.65 * t));
        (0..3).for_each(|i| px[i] += (c[i] - px[i]) * cover);
        px[3] = 1.0 - cover * 0.80 * (1.0 - t).powf(0.7);
    });
}

/// Télévision vue de face, à la couleur de la console.
fn tube(p: &mut Paper, g: &Plan, ink: Rgb, trim: Option<Rgb>, band: f32) {
    let (w, h, y) = (g.fw * 2.0, g.hh * 2.0 + g.up + g.down, g.y + (g.down - g.up) / 2.0);
    p.slab(0.0, y, w, h, 3.0, Skin { shadow: 3.2, fade: 0.14, ..raised(ink, 0.9) });
    let grow = band + 1.0;
    if let Some(t) = trim {
        p.slab(0.0, g.y, (g.hw + grow) * 2.0 + 0.9, (g.hh + grow) * 2.0 + 0.9, 3.0, flat(t));
    }
    p.slab(0.0, g.y, (g.hw + grow) * 2.0, (g.hh + grow) * 2.0, 2.8, sunk(mix(ink, INK, 0.75), 0.6));
    slope(p, g, mix(mix(ink, [0.5; 3], 0.2), INK, 0.45), band, 2.4);
}

/// Vitre d'une portable. Rend le milieu de la bande sous l'écran.
fn glass(p: &mut Paper, g: &Plan, ink: Rgb, r: f32, band: f32) -> f32 {
    let (top, bottom) = (g.y - g.hh - g.up, g.y + g.hh + g.down);
    p.slab(0.0, (top + bottom) / 2.0, g.fw * 2.0 + 1.0, bottom - top + 1.0, r + 0.5, sunk(mix(ink, INK, 0.6), 0.5));
    p.slab(0.0, (top + bottom) / 2.0, g.fw * 2.0, bottom - top, r, Skin { fade: 0.18, ..flat(ink) });
    slope(p, g, mix(ink, INK, 0.5), band, 1.4);
    (g.y + g.hh + band + bottom) / 2.0
}

fn plain(p: &mut Paper, g: &Plan, ink: Rgb, wood: bool, band: f32) {
    body(p, ink);
    if wood {
        p.each((-999.0, -60.0, 999.0, 60.0), |x, y, px| {
            // Veines : des lignes qui ondulent lentement.
            let v = y * 0.26 + (x * 0.017).sin() * 0.9 + (x * 0.053 + y * 0.03).sin() * 0.25;
            let k = 1.0 + 0.10 * (v * 2.1).sin() + 0.06 * (v * 6.7 + 1.3).sin() + 0.03 * (y * 6.0 + (x * 0.11).sin() * 2.0).sin();
            (0..3).for_each(|i| px[i] *= k);
        });
    }
    tube(p, g, if wood { hex(0x26262A) } else { mix(ink, INK, 0.35) }, None, band);
    if g.led { p.led(g.fw - 2.2, g.y + g.hh + g.down * 0.55 + band * 0.2, 0.45, RED, true); }
}

/// Les quatre boutons de Sony : triangle, rond, croix, carré.
fn shapes(p: &mut Paper, l: f32, top: f32, d: f32, k: f32) {
    for (n, (dx, dy, ink)) in [(0.0, -1.0, hex(0x3FA78C)), (1.0, 0.0, hex(0xD8574F)), (0.0, 1.0, hex(0x7C9BD2)), (-1.0, 0.0, hex(0xCF86B4))].into_iter().enumerate() {
        let (x, y, s) = (l + dx * d, top + dy * d, 1.5 * k);
        p.button(x, y, 3.5 * k, hex(0x3A3A3F), "", INK);
        let mut line = |a: (f32, f32), b: (f32, f32)| p.line((x + a.0 * s, y + a.1 * s), (x + b.0 * s, y + b.1 * s), 0.24 * k, flat(ink));
        match n {
            0 => for (a, b) in [((0.0, -1.0), (0.95, 0.7)), ((0.95, 0.7), (-0.95, 0.7)), ((-0.95, 0.7), (0.0, -1.0))] { line(a, b) },
            1 => { p.disc(x, y, s, flat(ink)); p.disc(x, y, s - 0.5 * k, flat(hex(0x3A3A3F))); }
            2 => for (a, b) in [((-0.8, -0.8), (0.8, 0.8)), ((0.8, -0.8), (-0.8, 0.8))] { line(a, b) },
            _ => for (a, b) in [((-0.8, -0.8), (0.8, -0.8)), ((0.8, -0.8), (0.8, 0.8)), ((0.8, 0.8), (-0.8, 0.8)), ((-0.8, 0.8), (-0.8, -0.8))] { line(a, b) },
        }
    }
}

fn console(p: &mut Paper, g: &Plan, id: &str, coat: Option<Rgb>, band: f32) {
    let coat = |own: u32| coat.unwrap_or(hex(own));
    // Sans place sur les côtés, il ne reste que la coque et le cadre.
    let full = g.room > 9.0;
    let (l, r, k, room) = (-g.side, g.side, g.k, g.room * 0.86);
    match id {
        "gb" => {
            let shell = coat(0xC8C5BC);
            let blue = legible(hex(0x2B3178), shell);
            body(p, shell);
            p.line((-g.half, -46.5), (g.half, -46.5), 0.25, sunk(mix(shell, INK, 0.35), 0.25));
            let low = glass(p, g, hex(0x62657A), 3.0, band);
            for (y, ink) in [(-0.62, hex(0x9A2257)), (0.62, hex(0x2B3178))] {
                p.line((-g.fw + 3.0, g.y - g.hh - g.up * 0.5 + y), (g.fw - 3.0, g.y - g.hh - g.up * 0.5 + y), 0.28, flat(ink));
            }
            p.slab(0.0, g.y - g.hh - g.up * 0.5, 48.0, 2.8, 0.0, flat(hex(0x696C81)));
            p.text(&crate::lang::tr("ÉCRAN À POINTS, SON STÉRÉO"), 0.0, g.y - g.hh - g.up * 0.5, 2.5, 45.0, hex(0xD9D8DC));
            let _ = low;
            if !full { return }
            p.led(-g.fw + (g.fw - g.hw - band) / 2.0, -12.0, 0.95, RED, g.led);
            p.text("Game Boy", l, -36.0, 7.0 * k, room, blue);
            if g.pad {
                p.disc(l, -4.0, 11.4 * k, sunk(mix(shell, INK, 0.08), 0.5));
                p.cross(l, -4.0, 9.4 * k, hex(0x232326));
                for (x, t) in [(-5.6, "SELECT"), (5.6, "START")] {
                    let x = l + x * k;
                    p.line((x - 3.6 * k, 27.0 + 1.5 * k), (x + 3.6 * k, 27.0 - 1.5 * k), 2.0 * k, sunk(mix(shell, INK, 0.16), 0.5));
                    p.line((x - 2.7 * k, 27.0 + 1.1 * k), (x + 2.7 * k, 27.0 - 1.1 * k), 1.15 * k, raised(hex(0x85868F), 0.4));
                    p.text(t, x, 27.0 + 5.0 * k, 2.2 * k, 11.0 * k, blue);
                }
                let berry = hex(0x9A2257);
                for (x, y, t) in [(-5.4, -3.0, "B"), (5.6, -9.0, "A")] {
                    p.button(r + x * k, y * k - 2.0, 4.6 * k, berry, "", berry);
                    p.text(t, r + (x + 1.2) * k, y * k - 2.0 + 7.2 * k, 3.4 * k, 9.0, blue);
            }
            }
            p.slots(r, 30.0, 14.0 * k, 6, 2.8 * k, 3.6 * k, shell);
        }
        "gbc" => {
            let shell = coat(0x6A3FA6);
            body(p, shell);
            p.slab(l, -45.5, room, 2.2, 1.0, sunk(mix(shell, INK, 0.25), 0.3));
            let low = glass(p, g, hex(0x141418), 5.0, band);
            let c = hex(0xDDDDE4);
            p.words(&[("GAME BOY ", c), ("C", hex(0xF0405A)), ("O", hex(0xB070F0)), ("L", hex(0x50D070)), ("O", hex(0xF8D030)), ("R", hex(0x50A8F8))], 0.0, low, 4.0, g.hw * 1.4);
            if !full { return }
            p.led(-g.fw + (g.fw - g.hw - band) / 2.0, -12.0, 0.8, RED, g.led);
            if g.pad {
                p.cross(l, -10.0, 9.4 * k, hex(0x1E1E22));
                for (x, t) in [(-5.6, "SELECT"), (5.6, "START")] {
                    let x = l + x * k;
                    p.slab(x, 24.0, 7.0 * k, 2.8 * k, 1.4 * k, raised(hex(0x2A2A30), 0.4));
                    p.text(t, x, 24.0 + 4.2 * k, 2.1 * k, 11.0 * k, mix(shell, [1.0; 3], 0.55));
                }
                for (x, y, t) in [(-5.4, -4.0, "B"), (5.6, -10.0, "A")] {
                    p.button(r + x * k, y * k - 3.0, 4.7 * k, hex(0x232328), t, hex(0x77777F));
            }
            }
            p.holes(r, 30.0, 8.6 * k, 2.6 * k, shell);
        }
        "gba" => {
            let shell = coat(0x4A47A0);
            body(p, hex(0x0C0C12));
            // Gâchettes, qui dépassent derrière la coque.
            for s in [-1.0, 1.0] {
                p.slab(s * (g.half - 7.0), -42.0, 44.0, 17.0, 8.0, raised(hex(0xA9ABB8), 0.8));
            }
            let (hw, y) = (g.half + 9.0, 3.0);
            p.shape((-hw, -52.0, hw, 58.0), Skin { fade: 0.12, ..raised(shell, 1.2) }, |a, b| {
                // Le haut se creuse vers les gâchettes.
                let (side, top) = (block(a, b, 0.0, y, hw, 54.0, 44.0), -48.5 - b + (a.abs() / g.half).powi(4) * 8.0);
                // Les deux courbes se rejoignent sans angle.
                let h = (8.0 - (side - top).abs()).max(0.0) / 8.0;
                side.max(top) + h * h * 2.0
            });
            let low = glass(p, g, hex(0x0D0D11), 9.0, band);
            p.text("GAME BOY ADVANCE", 0.0, low, 4.2, g.hw * 1.5, hex(0x9C9DAE));
            if !full { return }
            let key = hex(0xB9BAC6);
            if g.pad {
                p.cross(l, -9.0, 8.8 * k, key);
                for (y, t) in [(19.0, "START"), (30.0, "SELECT")] {
                    p.slab(l, y, 18.0 * k, 5.2 * k, 2.6 * k, sunk(mix(shell, INK, 0.18), 0.4));
                    p.text(t, l - 3.0 * k, y, 2.7 * k, 10.0 * k, mix(shell, INK, 0.55));
                    p.button(l + 6.0 * k, y, 2.1 * k, key, "", key);
            }
            }
            p.led(r - 3.0 * k, -29.0, 0.9, hex(0x5CF060), g.led);
            p.text("POWER", r + 4.5 * k, -29.0, 2.2 * k, 10.0 * k, mix(shell, INK, 0.5));
            if g.pad {
                for (x, y, t) in [(-5.4, -5.0, "B"), (5.8, -10.0, "A")] {
                    p.button(r + x * k, y * k - 2.0, 4.6 * k, key, t, mix(key, INK, 0.40));
            }
            }
            p.slots(r, 26.0, 15.0 * k, 5, 3.4 * k, 1.8 * k, shell);
        }
        "psp" => {
            // Une barre noire et brillante, arrondie des deux côtés.
            let shell = coat(0x17181C);
            body(p, hex(0x060608));
            p.shape((-g.half - 4.0, -52.0, g.half + 4.0, 52.0), Skin { fade: 0.22, ..raised(shell, 1.2) }, |a, b| block(a, b, 0.0, 0.0, g.half + 3.0, 50.5, 40.0));
            let low = glass(p, g, hex(0x08080A), 2.0, band);
            p.text("PSP", 0.0, low, 3.4, g.hw, hex(0xB9BBC4));
            if !full { return }
            if g.pad {
                p.cross(l, -14.0, 8.4 * k, hex(0x2C2D33));
                p.disc(l, 16.0, 6.0 * k, sunk(mix(shell, INK, 0.4), 0.6));
                p.disc(l, 16.0, 4.6 * k, raised(hex(0x3A3B42), 1.0));
                shapes(p, r, -14.0, 6.2 * k, k * 0.96);
                for (y, t) in [(14.0, "SELECT"), (22.0, "START")] {
                    p.slab(r, y, 8.0 * k, 3.0 * k, 1.5 * k, raised(hex(0x2C2D33), 0.5));
                    p.text(t, r, y + 4.0 * k, 2.0 * k, 11.0 * k, hex(0x8E9098));
                }
            }
            p.led(r, 34.0, 0.7, hex(0x5CF060), g.led);
            p.slots(l, 34.0, room * 0.5, 4, 2.4 * k, 1.0 * k, shell);
        }
        "gg" => {
            let shell = coat(0x25262B);
            body(p, hex(0x08080A));
            p.shape((-g.half - 6.0, -51.0, g.half + 6.0, 51.0), Skin { fade: 0.15, ..raised(shell, 1.2) }, |a, b| block(a, b, 0.0, 0.0, g.half + 5.0, 50.5, 26.0));
            let low = glass(p, g, hex(0x0B0B0E), 4.0, band);
            p.words(&[("GAME ", hex(0xE8E8EC)), ("GEAR", hex(0x4C9BF0))], 0.0, low, 4.0, g.hw * 1.3);
            for (i, ink) in [hex(0xE23B3B), hex(0x44C35A), hex(0x3B78E2)].into_iter().enumerate() {
                for s in [-1.0, 1.0] { p.slab(s * (17.0 + i as f32 * 3.2), low, 2.2, 1.2, 0.3, flat(ink)); }
            }
            if !full { return }
            if g.pad {
                p.disc(l, -8.0, 11.5 * k, sunk(mix(shell, INK, 0.35), 0.8));
                p.disc(l, -8.0, 9.6 * k, raised(hex(0x35363C), 0.7));
                p.cross(l, -8.0, 7.4 * k, hex(0x1C1C20));
            }
            p.slots(l, 27.0, 14.0 * k, 6, 2.9 * k, 0.0, shell);
            if g.pad {
                p.slab(r, -29.0, 10.0 * k, 3.6 * k, 1.8 * k, raised(hex(0x3E6FD0), 0.5));
                p.text("START", r, -29.0 + 4.6 * k, 2.4 * k, 12.0 * k, legible(hex(0xA9AAB2), shell));
                for (x, y, t) in [(-5.6, 2.0, "1"), (5.6, -3.0, "2")] {
                    p.button(r + x * k, y * k - 3.0, 4.7 * k, hex(0x3A3B42), t, hex(0xC9CAD2));
            }
            }
            p.led(r, 21.0, 0.9, RED, g.led);
            p.text("POWER", r, 25.0, 2.3 * k, 12.0 * k, legible(hex(0x8A8B94), shell));
            p.slab(r, 36.0, 9.0 * k, 9.0 * k, 4.5 * k, sunk(INK, 0.6));
            p.disc(r, 36.0, 3.6 * k, raised(hex(0x2D2E34), 0.5));
        }
        "nes" => {
            let (light, dark) = (coat(0xC9C6BF), hex(0x4A494E));
            body(p, light);
            p.slab(0.0, 36.0, g.half * 2.0 + 9.0, 34.0, 0.0, Skin { fade: 0.12, ..flat(dark) });
            p.slab(0.0, 17.6, g.half * 2.0 + 9.0, 3.0, 0.0, flat(INK));
            p.slab(0.0, 19.6, g.half * 2.0 + 9.0, 0.9, 0.0, flat(hex(0xB8202A)));
            if full {
                p.slots(l, -43.0, room, 4, 2.2, 0.0, light);
                // La manette, coupée en deux par l'écran.
                if g.pad {
                    p.slab(l, -12.0, room, 31.0, 1.6, raised(hex(0x1C1C1F), 0.6));
                    p.slab(l, -12.0 - 13.2, room * 0.86, 1.4, 0.4, flat(hex(0x8B8A88)));
                    p.slab(l, -12.0 + 13.2, room * 0.86, 1.4, 0.4, flat(hex(0x8B8A88)));
                    p.cross(l, -12.0, 8.6 * k, hex(0x2C2C30));
                }
                p.text("NES", r, -40.0, 8.5 * k, room, legible(hex(0xB8202A), light));
                if g.pad {
                    p.slab(r, -12.0, room, 31.0, 1.6, raised(hex(0x1C1C1F), 0.6));
                    for (x, t) in [(-4.8, "B"), (4.8, "A")] {
                        let x = r + x * k;
                        p.slab(x, -13.0, 8.6 * k, 8.6 * k, 1.0, raised(hex(0xC9C6BF), 0.3));
                        p.button(x, -13.0, 3.4 * k, hex(0xC81E2A), "", RED);
                        p.text(t, x + 2.2 * k, -13.0 + 7.4 * k, 3.4 * k, 9.0, hex(0xD8303A));
                }
                }
                p.led(l - 9.6 * k, 33.0, 0.8, RED, g.led);
                for (x, t) in [(-3.0, "POWER"), (6.6, "RESET")] {
                    p.slab(l + x * k, 33.0, 8.0 * k, 5.4, 0.7, raised(hex(0x9A9894), 0.5));
                    p.text(t, l + x * k, 33.0, 2.3 * k, 6.6 * k, hex(0xA01822));
                }
                for (x, t) in [(-6.0, "1"), (6.0, "2")] {
                    p.slab(r + x * k, 32.0, 9.0 * k, 11.0, 1.0, sunk(INK, 0.6));
                    for i in 0..6 { p.disc(r + (x - 1.6 + (i % 2) as f32 * 3.2) * k, 28.6 + (i / 2) as f32 * 3.3, 0.7, flat(hex(0x9A7A40))); }
                    p.text(t, r + x * k, 40.6, 3.0, 9.0, hex(0xB9B7B2));
                }
            }
            tube(p, g, hex(0x8F8C87), Some(hex(0xB8202A)), band);
        }
        "famicom" => {
            let (cream, red, gold) = (coat(0xE6DFCF), hex(0x8E1A26), hex(0xCDAE62));
            body(p, cream);
            p.slab(0.0, 38.0, g.half * 2.0 + 9.0, 30.0, 0.0, Skin { fade: 0.10, ..flat(red) });
            p.line((-g.half, 23.0), (g.half, 23.0), 0.3, sunk(mix(red, INK, 0.5), 0.3));
            if full {
                p.text("FAMICOM", l, -40.0, 7.0 * k, room, legible(red, cream));
                p.slots(r, -40.0, room, 4, 2.4, 0.0, cream);
                // Les deux moitiés de la manette, bordeaux et or.
                if g.pad {
                    for x in [l, r] {
                        p.slab(x, -9.0, room, 38.0, 1.6, raised(red, 0.8));
                        p.slab(x, -9.0, room * 0.90, 27.0, 0.8, flat(gold));
                    }
                    p.cross(l, -9.0, 8.6 * k, hex(0x222124));
                    for (x, t) in [(-4.8, "B"), (4.8, "A")] {
                        p.disc(r + x * k, -10.0, 4.4 * k, sunk(mix(gold, INK, 0.35), 0.4));
                        p.button(r + x * k, -10.0, 3.6 * k, hex(0x2A282B), "", INK);
                        p.text(t, r + x * k, -10.0 + 7.0 * k, 3.4 * k, 9.0, red);
                }
                }
                for (x, t) in [(-5.4, "POWER"), (5.4, "RESET")] {
                    p.slab(l + x * k, 34.0, 8.6 * k, 7.0, 0.7, raised(cream, 0.6));
                    p.text(t, l + x * k, 41.0, 2.2 * k, 9.0 * k, gold);
                }
                // Le bouton qui éjecte la cartouche, puis le voyant.
                p.slab(r, 33.0, 13.0 * k, 6.0, 0.8, raised(hex(0x3466A8), 0.7));
                p.text("EJECT", r, 39.6, 2.4 * k, 12.0 * k, gold);
                p.led(r, 45.0, 0.7, RED, g.led);
            }
            tube(p, g, hex(0x6E121C), Some(gold), band);
        }
        "fds" => {
            let (red, gold) = (coat(0x9E1B25), hex(0xD9B96C));
            body(p, red);
            for y in [-47.0, 47.0] { p.slab(0.0, y, g.half * 2.0 + 9.0, 3.0, 0.0, flat(gold)); }
            if full {
                // La disquette jaune, et le lecteur de l'autre côté.
                p.slab(l, -12.0, room, room * 1.12, 1.4, raised(hex(0xE9B92E), 0.6));
                p.slab(l, -12.0 - room * 0.14, room * 0.74, room * 0.52, 0.8, sunk(hex(0xF3E7C4), 0.3));
                p.text("DISK", l, -12.0 - room * 0.20, 5.0 * k, room * 0.6, red);
                p.text("SYSTEM", l, -12.0 - room * 0.05, 3.6 * k, room * 0.6, red);
                p.slab(l, -12.0 + room * 0.36, room * 0.42, room * 0.17, 1.0, sunk(INK, 0.5));
                p.text("A", l - room * 0.38, -12.0 + room * 0.40, 4.0 * k, 6.0, red);
                p.slots(l, 32.0, room, 6, 2.7, 0.0, red);
                p.slab(r, -12.0, room, 46.0, 1.6, raised(hex(0x1D1A1C), 0.8));
                p.slab(r, -24.0, room * 0.84, 5.0, 0.6, sunk([0.0; 3], 0.6));
                p.slab(r, -18.2, room * 0.84, 0.6, 0.0, flat(gold));
                p.text("DISK SYSTEM", r, -11.0, 4.0 * k, room * 0.84, gold);
                p.slab(r, 0.0, room * 0.5, 7.0, 0.8, raised(hex(0xE9B92E), 0.6));
                p.text("EJECT", r, 0.0, 2.6 * k, room * 0.44, INK);
                p.led(r, 28.0, 0.9, hex(0xFF5040), g.led);
                p.text("POWER", r, 32.0, 2.4 * k, room * 0.6, legible(gold, red));
            }
            tube(p, g, hex(0x5E1018), Some(gold), band);
        }
        "snes" | "sfc" => {
            let japan = id == "sfc";
            // Boutons du capot et filet : violets à l'ouest, gris au Japon.
            let trim = if japan { hex(0x5E5D68) } else { hex(0x6E5FB0) };
            let word = |s| legible(hex(0x55536A), s);
            let shell = coat(0xC4C2CC);
            body(p, shell);
            p.slab(0.0, 39.0, g.half * 2.0 + 9.0, 30.0, 0.0, Skin { fade: 0.08, ..flat(hex(0x9C9AA8)) });
            p.line((-g.half, 24.0), (g.half, 24.0), 0.3, sunk(hex(0x6C6A78), 0.3));
            if full {
                if g.pad {
                    for (x, t) in [(l, "L"), (r, "R")] {
                        p.slab(x, -46.0, room, 7.0, 3.0, raised(hex(0x8E8C9A), 0.7));
                        p.text(t, x, -46.0, 3.6, 9.0, hex(0xD6D5DE));
                }
                }
                p.text(if japan { "SUPER FAMICOM" } else { "SUPER NINTENDO" }, l, -35.0, 5.0 * k, room, word(shell));
                if g.pad {
                    p.disc(l, -8.0, 12.0 * k, raised(hex(0xB2B0BC), 0.6));
                    p.cross(l, -8.0, 9.0 * k, hex(0x3A3A42));
                    for (x, t) in [(-5.4, "SELECT"), (5.4, "START")] {
                        let x = l + x * k;
                        p.line((x - 2.6 * k, 14.0 + 1.6 * k), (x + 2.6 * k, 14.0 - 1.6 * k), 1.3 * k, raised(hex(0x55555F), 0.4));
                        p.text(t, x, 14.0 + 4.6 * k, 2.0 * k, 10.0 * k, word(shell));
                    }
                    let d = 6.3 * k;
                    p.disc(r, -8.0, 12.6 * k, raised(hex(0x85839A), 0.6));
                    for (x, y, ink, t) in [(0.0, -1.0, hex(0x3465C8), "X"), (1.0, 0.0, hex(0xD8303A), "A"), (0.0, 1.0, hex(0xF0C020), "B"), (-1.0, 0.0, hex(0x2FA050), "Y")] {
                        p.button(r + x * d, -8.0 + y * d, 3.5 * k, ink, t, mix(ink, INK, 0.45));
                }
                }
                p.text("16 BITS", r, -35.0, 5.0 * k, room * 0.8, word(shell));
                p.slab(l - 5.0 * k, 36.0, 7.0 * k, 11.0, 1.0, sunk(hex(0x6C6A78), 0.5));
                p.slab(l - 5.0 * k, 33.6, 5.6 * k, 5.4, 0.7, raised(trim, 0.6));
                p.text("POWER", l - 5.0 * k, 44.4, 2.1 * k, 9.0 * k, hex(0x44425A));
                p.slab(l + 5.0 * k, 36.0, 7.0 * k, 11.0, 1.0, sunk(hex(0x6C6A78), 0.5));
                p.slab(l + 5.0 * k, 38.4, 5.6 * k, 5.4, 0.7, raised(trim, 0.6));
                p.text("RESET", l + 5.0 * k, 44.4, 2.1 * k, 9.0 * k, hex(0x44425A));
                for x in [-6.0, 6.0] {
                    p.slab(r + x * k, 36.0, 10.0 * k, 7.0, 3.0, sunk(hex(0x2B2A33), 0.6));
                    for i in 0..5 { p.disc(r + (x - 2.8 + i as f32 * 1.4) * k, 36.0, 0.42, flat(hex(0xC0A050))); }
                }
                p.led(r, 44.0, 0.7, RED, g.led);
            }
            tube(p, g, hex(0x7C7A88), Some(trim), band);
        }
        "sms" => {
            let (shell, red) = (coat(0x17171A), hex(0xCF1F2B));
            body(p, shell);
            if full {
                // Le quadrillage blanc et rouge des boîtes.
                p.slab(r, -21.0, g.room + 2.0, 60.0, 0.0, flat(red));
                for i in 0..13 { p.line((g.fw - 1.0, -49.0 + i as f32 * 4.6), (g.half + 1.0, -49.0 + i as f32 * 4.6), 0.11, flat(mix(red, [1.0; 3], 0.35))); }
                for i in 0..9 { p.line((g.fw + i as f32 * 4.6, -51.0), (g.fw + i as f32 * 4.6, 9.0), 0.11, flat(mix(red, [1.0; 3], 0.35))); }
                p.slab(r, -21.0, room, 17.0, 1.0, raised(shell, 0.5));
                p.text("MASTER", r, -24.8, 6.0 * k, room * 0.86, [0.95; 3]);
                p.text("SYSTEM", r, -17.4, 6.0 * k, room * 0.86, [0.95; 3]);
                p.slab(r, 24.0, room, 17.0, 1.2, sunk(hex(0x0D0D0F), 0.6));
                for (x, t) in [(-5.4, "PAUSE"), (5.4, "RESET")] {
                    p.slab(r + x * k, 22.0, 8.2 * k, 6.0, 0.7, raised(hex(0x3A3A40), 0.6));
                    p.text(t, r + x * k, 28.4, 2.2 * k, 9.0 * k, hex(0xD8D8DC));
                }
                p.led(r - 5.0 * k, 41.0, 0.9, RED, g.led);
                p.text("POWER", r + 2.6 * k, 41.0, 2.8 * k, 12.0 * k, legible(hex(0xD8D8DC), shell));
                // Trappe de la cartouche, puis fente de la carte.
                p.slab(l, -23.0, room, 40.0, 1.4, raised(hex(0x232327), 0.8));
                p.slots(l, -29.0, room * 0.78, 8, 2.8, 0.0, hex(0x232327));
                p.text(&crate::lang::tr("CARTOUCHE"), l, -9.0, 2.8 * k, room * 0.8, hex(0x9A9AA2));
                p.slab(l, 11.0, room, 3.4, 0.8, sunk([0.0; 3], 0.6));
                p.text(&crate::lang::tr("CARTE"), l, 16.0, 2.6 * k, room * 0.8, legible(hex(0x9A9AA2), shell));
                p.slab(l, 24.0, room, 1.6, 0.3, flat(red));
                for x in [-6.0, 6.0] {
                    p.slab(l + x * k, 36.0, 10.0 * k, 9.0, 1.4, sunk(hex(0x060607), 0.6));
                    for i in 0..9 { p.disc(l + (x - 2.8 + (i % 5) as f32 * 1.4 + (i / 5) as f32 * 0.7) * k, 34.8 + (i / 5) as f32 * 2.4, 0.38, flat(hex(0xB8B8C0))); }
                }
            }
            tube(p, g, hex(0x222226), Some(red), band);
        }
        "md" => {
            let shell = coat(0x1A1B1F);
            body(p, shell);
            if full {
                // Le grand rond du capot, à moitié caché par l'écran et le bord.
                let (x, y, big) = (g.half - 1.0, -12.0, g.room * 1.02);
                p.disc(x, y, big + 3.0, raised(hex(0x222328), 1.0));
                p.disc(x, y, big + 0.6, flat(hex(0xA81E28)));
                p.disc(x, y, big - 0.6, sunk(hex(0x0C0C0F), 1.0));
                p.disc(x, y, big * 0.88, raised(hex(0x1D1E22), 0.9));
                p.text("16 BITS", r + 0.5, y, 5.6 * k, room * 0.86, hex(0xD7B765));
                p.slab(r, 26.0, room, 8.0, 1.0, raised(hex(0x26272C), 0.5));
                p.text("MEGA DRIVE", r, 26.0, 5.0 * k, room * 0.88, hex(0xE6E6EA));
                p.led(r - 5.0 * k, 38.0, 0.9, RED, g.led);
                p.text("POWER", r + 2.6 * k, 38.0, 2.8 * k, 12.0 * k, legible(hex(0xC8C8CE), shell));
                p.slab(l, -24.0, room, 44.0, 2.0, sunk(hex(0x141518), 0.8));
                for i in 0..11 { p.slab(l, -43.0 + i as f32 * 3.8, room * 0.88, 2.0, 0.8, raised(hex(0x2A2B31), 0.5)); }
                // Volume du casque, marche et remise à zéro.
                let x = l - 7.0 * k;
                p.slab(x, 24.0, 4.4 * k, 32.0, 0.8, sunk([0.02; 3], 0.6));
                for i in 0..9 { p.line((x + 3.2 * k, 11.0 + i as f32 * 3.2), (x + if i % 4 == 0 { 5.4 } else { 4.4 } * k, 11.0 + i as f32 * 3.2), 0.14, flat(hex(0xB8B8C0))); }
                p.slab(x, 20.0, 3.8 * k, 7.4, 0.5, raised(hex(0x4A4B52), 0.5));
                p.slab(x, 20.0, 3.8 * k, 0.8, 0.0, flat(RED));
                p.text("VOLUME", x, 43.0, 2.1 * k, 10.0 * k, legible(hex(0xB8B8C0), shell));
                let x = l + 5.0 * k;
                p.slab(x, 14.0, 10.0 * k, 5.4, 0.8, sunk([0.02; 3], 0.6));
                p.slab(x - 2.2 * k, 14.0, 4.4 * k, 4.4, 0.5, raised(hex(0x3A3B42), 0.5));
                p.slab(x - 2.2 * k, 14.0, 0.8 * k, 4.0, 0.0, flat(RED));
                p.text("ON   OFF", x, 19.0, 2.1 * k, 10.0 * k, legible(hex(0xB8B8C0), shell));
                p.slab(x, 30.0, 9.0 * k, 5.0, 0.7, raised(hex(0xD9D9DE), 0.6));
                p.text("RESET", x, 35.0, 2.1 * k, 10.0 * k, legible(hex(0xB8B8C0), shell));
            }
            tube(p, g, hex(0x2A2B30), Some(hex(0xA81E28)), band);
        }
        "psx" => {
            let (shell, dark) = (coat(0xBDBCB8), hex(0x77767A));
            body(p, shell);
            p.slab(0.0, 41.5, g.half * 2.0 + 9.0, 19.0, 0.0, Skin { fade: 0.08, ..flat(mix(shell, INK, 0.14)) });
            p.line((-g.half, 32.0), (g.half, 32.0), 0.3, sunk(mix(shell, INK, 0.45), 0.3));
            if full {
                // Le couvercle rond du disque, à moitié caché par l'écran.
                let (x, y, big) = (g.half - 1.0, -14.0, g.room * 1.02);
                p.disc(x, y, big + 1.4, sunk(mix(shell, INK, 0.35), 0.8));
                p.disc(x, y, big, raised(shell, 0.9));
                p.disc(x, y, big * 0.80, sunk(mix(shell, INK, 0.05), 0.5));
                p.disc(x, y, big * 0.77, raised(shell, 0.4));
                p.slab(r, 23.0, 13.0 * k, 5.0, 2.4, raised(mix(shell, INK, 0.10), 0.7));
                p.text("OPEN", r, 28.6, 2.2 * k, 12.0 * k, legible(dark, shell));
                p.text("PLAYSTATION", l, -43.0, 4.4 * k, room, legible(hex(0x55545A), shell));
                if g.pad {
                    // La manette : une croix en quatre touches, et les quatre formes.
                    p.disc(l, -20.0, 12.4 * k, raised(mix(shell, INK, 0.10), 0.7));
                    p.cross(l, -20.0, 8.8 * k, hex(0x3A3A3F));
                    p.disc(l, 9.0, 12.4 * k, raised(mix(shell, INK, 0.10), 0.7));
                    let d = 6.4 * k;
                    shapes(p, l, 9.0, d, k);
                } else {
                    p.slots(l, -14.0, room, 9, 2.7, 0.0, shell);
                }
                // Marche, remise à zéro, voyant.
                p.disc(l - 5.0 * k, 26.5, 2.7 * k, raised(mix(shell, INK, 0.10), 0.6));
                p.disc(l + 5.0 * k, 26.5, 1.9 * k, raised(mix(shell, INK, 0.10), 0.5));
                p.led(l, 26.5, 0.6, hex(0x52E070), g.led);
                // Prises des manettes, et cartes mémoire au-dessus.
                for (x, t) in [(l, "1"), (r, "2")] {
                    p.slab(x, 37.0, room * 0.66, 2.4, 0.6, sunk(hex(0x1C1C20), 0.5));
                    p.slab(x, 43.6, room * 0.74, 6.4, 2.6, sunk(hex(0x24242A), 0.6));
                    for i in 0..9 { p.disc(x + (i as f32 - 4.0) * room * 0.07, 43.6, 0.42, flat(hex(0xC0A050))); }
                    p.text(t, x - room * 0.44, 43.6, 2.6 * k, 4.0, legible(dark, shell));
                }
            }
            tube(p, g, hex(0x6E6D70), Some(hex(0x8D8C90)), band);
        }
        "n64" => {
            let shell = coat(0x3B3C42);
            let (dark, pale) = (mix(shell, INK, 0.35), legible(hex(0xC9C9CE), shell));
            body(p, shell);
            // Le socle avance sous la façade, plus sombre.
            p.slab(0.0, 42.5, g.half * 2.0 + 9.0, 17.0, 0.0, Skin { fade: 0.1, ..flat(mix(shell, INK, 0.28)) });
            p.line((-g.half, 34.0), (g.half, 34.0), 0.3, sunk(dark, 0.3));
            if full {
                // La cartouche dépasse de sa fente, entre deux bosses.
                p.slab(r, -30.0, room * 0.92, 26.0, 3.0, raised(mix(shell, [1.0; 3], 0.06), 0.8));
                p.slab(r, -20.0, room * 0.78, 4.0, 0.8, sunk([0.02; 3], 0.7));
                p.slab(r, -31.0, room * 0.66, 19.0, 2.4, raised(hex(0x6B6C72), 0.8));
                p.slab(r, -32.0, room * 0.52, 12.0, 0.8, flat(hex(0xE9E4D6)));
                p.slab(r, -35.2, room * 0.52, 5.6, 0.4, flat(hex(0x2F6FC4)));
                p.text("64", r, -29.0, 4.4 * k, room * 0.4, hex(0x3A3A40));
                p.slots(r, -6.0, room * 0.82, 5, 2.6, 0.0, shell);
                // Marche à gauche, remise à zéro à droite, voyant au milieu.
                for (x, t) in [(-5.2, "POWER"), (5.2, "RESET")] {
                    p.slab(r + x * k, 17.0, 7.4 * k, 9.0, 1.6, raised(mix(shell, [1.0; 3], 0.10), 0.8));
                    p.text(t, r + x * k, 25.4, 2.2 * k, 8.6 * k, pale);
                }
                p.led(r, 17.0, 0.7, RED, g.led);
                p.text("NINTENDO 64", l, -43.0, 4.4 * k, room, pale);
                if g.pad {
                    // La manette à trois branches : la croix, le stick, et six boutons de couleur.
                    let grey = hex(0xA9A9AE);
                    let k = k * 0.86;
                    let at = |x: f32, y: f32| (l + x * k, -14.0 + y * k);
                    for (x, y, w, h) in [(-9.6, 5.0, 6.4, 19.0), (9.6, 5.0, 6.4, 19.0), (0.0, 8.0, 6.8, 24.0), (0.0, 0.0, 26.4, 12.0)] {
                        let c = at(x, y);
                        p.slab(c.0, c.1, w * k, h * k, 3.2 * k, raised(grey, 0.7));
                    }
                    let c = at(-8.6, -0.4);
                    p.cross(c.0, c.1, 3.6 * k, hex(0x4A4A50));
                    let c = at(0.0, 5.6);
                    p.disc(c.0, c.1, 2.9 * k, sunk(mix(grey, INK, 0.3), 0.7));
                    p.disc(c.0, c.1, 1.8 * k, raised(hex(0xD6D6D9), 1.0));
                    for (x, y, size, ink) in [(0.0, -2.0, 1.1, RED), (4.6, -0.6, 1.3, hex(0x2F9A4E)), (6.4, 2.6, 1.3, hex(0x2C5FC0)), (9.4, -4.0, 1.0, hex(0xE8BE34)), (9.4, 0.4, 1.0, hex(0xE8BE34)), (7.2, -1.8, 1.0, hex(0xE8BE34)), (11.6, -1.8, 1.0, hex(0xE8BE34))] {
                        let c = at(x, y);
                        p.button(c.0, c.1, size * k, ink, "", INK);
                    }
                } else {
                    p.slots(l, -14.0, room, 9, 2.7, 0.0, shell);
                }
                // Les quatre prises des manettes.
                for (i, x) in [l - 5.0 * k, l + 5.0 * k, r - 5.0 * k, r + 5.0 * k].into_iter().enumerate() {
                    p.slab(x, 43.0, 8.4 * k, 7.4, 3.0, sunk(hex(0x0D0D10), 0.7));
                    for n in 0..3 { p.disc(x + (n as f32 - 1.0) * 1.8 * k, 43.0, 0.5, flat(hex(0xC0A050))); }
                    p.text(["1", "2", "3", "4"][i], x, 37.0, 2.4 * k, 4.0, pale);
                }
            }
            tube(p, g, hex(0x2C2D32), Some(hex(0x6B6C72)), band);
        }
        _ => plain(p, g, hex(0x2A2C31), false, band),
    }
}
