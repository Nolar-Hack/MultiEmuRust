//! Tracés de la puce graphique, faits par plusieurs fils à la fois.
//!
//! Tout est dessiné à la taille d'origine, comme la console : c'est ce que le jeu relit et ce que
//! gardent les sauvegardes. À côté, une copie deux à quatre fois plus fine sert à l'écran.
//! Une case de 16 sur 16 y est « fine » si quelque chose y a été tracé, sinon elle vient d'ailleurs
//! (un décor, une vidéo) et seule l'image d'origine compte.

use crate::chip::Fine;
use emu_core::crew::Crew;
use emu_core::{Persist, StateIo};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering::Relaxed};

pub const W: usize = 1024;
pub const SIZE: usize = W * 512;

/// Dans la copie fine : effacé, et pas redessiné depuis.
pub const BARE: u32 = 1 << 25;

pub const TEX: u32 = 1;
pub const SHADE: u32 = 2;
pub const SEMI: u32 = 4;
pub const RAW: u32 = 8;
pub const DITHER: u32 = 16;

static DITHERS: [[i32; 4]; 4] = [[-4, 0, -3, 1], [2, -2, 3, -1], [-3, 1, -4, 0], [3, -1, 2, -2]];

#[derive(Clone, Copy, Default)]
pub struct Vertex { pub x: i32, pub y: i32, pub c: [i32; 3], pub u: i32, pub v: i32 }

/// Ce qui vaut pour tout un tracé.
#[derive(Clone, Copy)]
pub struct Brush {
    pub area: [i32; 4],
    /// Lignes à laisser : celles que l'écran montre quand l'image est entrelacée.
    /// Lignes que la console laisse pour l'image suivante. Un mouvement y laisse des rayures : l'image fine, elle, les dessine toutes.
    pub skip: Option<i32>,
    pub blend: u32,
    pub depth: u32,
    pub page: [i32; 2],
    pub palette: [usize; 2],
    pub window: [i32; 4],
    pub check: u16,
    pub force: u16,
}

/// Position exacte des trois sommets et leur distance, si on la connaît.
pub type Exact = Option<[[f32; 3]; 3]>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub scale: i32,
    /// Couleurs sans les points qui imitaient les dégradés.
    pub smooth_colors: bool,
    pub smooth_textures: bool,
    /// Textures droites, qui suivent la distance.
    pub straight: bool,
    /// Sur les jeux qui dessinent une ligne sur deux, faire de même.
    pub half: bool,
    /// L'image fine est l'affaire de la puce graphique, si elle en est capable.
    pub chip: bool,
}

pub enum Order {
    Triangle { b: Brush, flags: u32, v: [Vertex; 3], exact: Exact, look: Look, direct: bool },
    Rectangle { b: Brush, flags: u32, v: Vertex, size: [i32; 2], flip: u32, look: Look, direct: bool },
    Line { b: Brush, flags: u32, a: Vertex, z: Vertex, look: Look },
    Fill { x: u32, y: u32, w: u32, h: u32, color: u16, skip: Option<i32>, half: bool },
    Copy { from: [u32; 2], to: [u32; 2], size: [u32; 2], mask: u16, fine: bool, alone: bool },
    Upload { rect: [u32; 4], first: usize, data: Vec<u16>, mask: u16, fine: bool },
    /// Refait la copie fine de ces cases depuis l'image d'origine.
    Refine { tiles: [u64; 32] },
}

pub struct Vram {
    small: Box<[AtomicU16; SIZE]>,
    fine: Vec<AtomicU32>,
    scale: usize,
}

#[inline(always)]
pub fn expand(p: u16) -> u32 {
    let c = |v: u16| { let v = (v & 31) as u32; v << 3 | v >> 2 };
    c(p) | c(p >> 5) << 8 | c(p >> 10) << 16 | (p as u32 >> 15) << 24
}
#[inline(always)]
fn split(c: u32) -> [i32; 3] { [c as i32 & 255, c as i32 >> 8 & 255, c as i32 >> 16 & 255] }

/// Chaque membre de l'équipe tient des bandes de quatre lignes.
#[inline(always)]
fn mine(y: i32, k: usize, n: usize) -> bool { n == 1 || (y as usize & 511) / 4 % n == k }

#[inline(always)]
fn blend(mode: u32, above: u32, below: u32) -> u32 {
    let add = |a: u32, b: u32| {
        let sum = a + b;
        let carry = (sum - ((a ^ b) & 0x8421)) & 0x8420;
        (sum - carry) | (carry - (carry >> 5))
    };
    match mode {
        0 => { let b = below | 0x8000; ((above + b) - ((above ^ b) & 0x0421)) >> 1 }
        1 => add(above, below & 0x7FFF),
        2 => {
            let (b, a) = (below | 0x8000, above & 0x7FFF);
            let diff = b + 0x10_8420 - a;
            let borrow = (diff - ((b ^ a) & 0x10_8420)) & 0x10_8420;
            (diff - borrow) & (borrow - (borrow >> 5))
        }
        _ => add(above >> 2 & 0x1CE7 | 0x8000, below & 0x7FFF),
    }
}

/// Appelle la version du tracé faite pour ces options.
macro_rules! pick {
    ($f:expr, $s:ident . $m:ident $a:tt, $($n:literal)*) => {
        match $f { $( $n => pick!(@ $s $m $n $a), )* _ => {} }
    };
    (@ $s:ident $m:ident $n:literal ( $($a:expr),* )) => { $s.$m::<$n>($($a),*) };
}

impl Vram {
    fn new(scale: usize) -> Self {
        let small: Box<[AtomicU16]> = (0..SIZE).map(|_| AtomicU16::new(0)).collect();
        let fine = if scale > 1 { (0..SIZE * scale * scale).map(|_| AtomicU32::new(0)).collect() } else { vec![] };
        Self { small: small.try_into().ok().unwrap(), fine, scale }
    }
    #[inline(always)]
    pub fn get(&self, at: usize) -> u16 { self.small[at & (SIZE - 1)].load(Relaxed) }
    #[inline(always)]
    fn set(&self, at: usize, v: u16) { self.small[at & (SIZE - 1)].store(v, Relaxed) }
    /// Une ligne de la copie fine.
    #[inline(always)]
    pub fn fine_row(&self, y: usize) -> &[AtomicU32] {
        let w = W * self.scale;
        &self.fine[y * w..(y + 1) * w]
    }
    /// Un morceau de ligne, pour le relire d'un bloc quand plus personne n'y dessine.
    pub fn still(&self, y: usize, x: std::ops::Range<usize>) -> &[u32] {
        let r = &self.fine_row(y)[x];
        // Même taille et même alignement ; l'appelant a attendu l'équipe à cet endroit.
        unsafe { std::slice::from_raw_parts(r.as_ptr() as *const u32, r.len()) }
    }
    /// `n` points d'origine à la suite, quand plus personne n'y dessine.
    pub fn row(&self, at: usize, n: usize) -> &[u16] {
        let r = &self.small[at..at + n];
        // Même taille et même alignement ; l'appelant a attendu l'équipe à cet endroit.
        unsafe { std::slice::from_raw_parts(r.as_ptr() as *const u16, r.len()) }
    }
    fn refine(&self, x: usize, y: usize) {
        let (s, c) = (self.scale, expand(self.get(y * W + x)));
        for r in 0..s { self.fine_row(y * s + r)[x * s..(x + 1) * s].iter().for_each(|p| p.store(c, Relaxed)) }
    }

    pub fn draw(&self, k: usize, n: usize, o: &Order) {
        match o {
            Order::Triangle { b, flags, v, exact, look, direct } => {
                let (b, [p, q, r]) = (b, *v);
                pick!(*flags, self.triangle(b, p, q, r, k, n), 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);
                if self.scale > 1 {
                    pick!(*flags, self.fine_triangle(b, v, exact, look, *direct, k, n), 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);
                }
            }
            Order::Rectangle { b, flags, v, size, flip, look, direct } => pick!(*flags, self.rectangle(b, *v, *size, *flip, look, *direct, k, n), 0 1 4 5 9 13),
            Order::Line { b, flags, a, z, look } => {
                pick!(*flags, self.line(b, *a, *z, k, n), 0 2 4 6 16 18 20 22);
                if self.scale > 1 { pick!(*flags, self.fine_line(b, *a, *z, look, k, n), 0 2 4 6 16 18 20 22) }
            }
            Order::Fill { x, y, w, h, color, skip, half } => {
                let c = expand(*color) | BARE;
                for row in (*y..y + h).filter(|r| (self.scale > 1 && !half || *skip != Some(*r as i32 & 1)) && mine(*r as i32, k, n)) {
                    let skipped = *skip == Some(row as i32 & 1);
                    let row = (row & 511) as usize;
                    if !skipped { for i in *x..x + w { self.set(row * W + (i & 1023) as usize, *color) } }
                    if self.scale > 1 {
                        let s = self.scale;
                        for r in 0..s {
                            let line = self.fine_row(row * s + r);
                            for i in *x as usize * s..(x + w) as usize * s { line[i % (W * s)].store(c, Relaxed) }
                        }
                    }
                }
            }
            Order::Copy { from, to, size, mask, fine, alone } => {
                let (k, n) = if *alone { if k > 0 { return } (0, 1) } else { (k, n) };
                self.copy(*from, *to, *size, *mask, *fine, k, n);
            }
            Order::Upload { rect: [x, y, w, _], first, data, mask, fine } => {
                let (mut row, mut i, mut at) = ((first / *w as usize) as u32, first % *w as usize, 0);
                while at < data.len() {
                    let len = (*w as usize - i).min(data.len() - at);
                    if mine((y + row) as i32, k, n) {
                        let line = ((y + row) & 511) as usize;
                        for (c, v) in data[at..at + len].iter().enumerate() {
                            let px = (*x as usize + i + c) & 1023;
                            if mask & 2 == 0 || self.get(line * W + px) >> 15 == 0 {
                                self.set(line * W + px, v | (mask & 1) << 15);
                                if *fine { self.refine(px, line) }
                            }
                        }
                    }
                    (at, i, row) = (at + len, 0, row + 1);
                }
            }
            Order::Refine { tiles } => {
                for y in (0..512).filter(|y| tiles[y / 16] != 0 && mine(*y as i32, k, n)) {
                    let t = tiles[y / 16];
                    for x in (0..64).filter(|x| t >> x & 1 != 0) { (x * 16..x * 16 + 16).for_each(|x| self.refine(x, y)) }
                }
            }
        }
    }

    fn copy(&self, [sx, sy]: [u32; 2], [dx, dy]: [u32; 2], [w, h]: [u32; 2], mask: u16, fine: bool, k: usize, n: usize) {
        let (s, mut row, mut big) = (self.scale, [0u16; 128], vec![0u32; if fine { 128 * self.scale } else { 0 }]);
        for y in (0..h).filter(|y| mine((dy + y) as i32, k, n)) {
            let (from, to) = ((sy + y & 511) as usize, (dy + y & 511) as usize);
            // La puce travaille par morceaux de 128 : cela se voit quand ils se recouvrent.
            for x in (0..w).step_by(128) {
                let len = (w - x).min(128) as usize;
                let (a, b) = ((sx + x) as usize, (dx + x) as usize);
                let mut kept = 0u128;
                for i in 0..len { row[i] = self.get(from * W + (a + i & 1023)) }
                for i in 0..len {
                    let at = to * W + (b + i & 1023);
                    if mask & 2 == 0 || self.get(at) >> 15 == 0 { self.set(at, row[i] | (mask & 1) << 15); kept |= 1 << i }
                }
                if !fine { continue }
                for r in 0..s {
                    let (src, dst, wrap) = (self.fine_row(from * s + r), self.fine_row(to * s + r), W * s);
                    for i in 0..len * s { big[i] = src[(a * s + i) % wrap].load(Relaxed) }
                    for i in (0..len * s).filter(|i| kept >> (i / s) & 1 != 0) { dst[(b * s + i) % wrap].store(big[i] | (mask as u32 & 1) << 24, Relaxed) }
                }
            }
        }
    }

    // --- Taille d'origine ---

    #[inline(always)]
    fn texel(&self, b: &Brush, u: i32, v: i32) -> u16 {
        let u = (u & b.window[0] | b.window[2]) & 255;
        let v = (v & b.window[1] | b.window[3]) & 255;
        let row = ((v + b.page[1]) as usize & 511) * W;
        let at = |x: i32| self.get(row + ((b.page[0] + x) as usize & 1023));
        let color = |i: u16| self.get(b.palette[1] + (b.palette[0] + i as usize & 1023));
        match b.depth {
            0 => color(at(u >> 2) >> ((u & 3) * 4) & 15),
            1 => color(at(u >> 1) >> ((u & 1) * 8) & 255),
            _ => at(u),
        }
    }

    #[inline(always)]
    fn plot<const F: u32>(&self, b: &Brush, x: i32, y: i32, c: [i32; 3], u: i32, v: i32) {
        let at = y as usize * W + x as usize;
        let (mut force, mut semi) = (b.force, F & SEMI != 0);
        let c = if F & TEX != 0 {
            let t = self.texel(b, u, v);
            if t == 0 { return }
            semi &= t >> 15 != 0;
            force |= t & 0x8000;
            if F & RAW != 0 {
                return self.put(b, at, t as u32 & 0x7FFF, semi, force);
            }
            let t = t as i32;
            [(t & 31) * c[0] >> 4, (t >> 5 & 31) * c[1] >> 4, (t >> 10 & 31) * c[2] >> 4]
        } else {
            c
        };
        let c = if F & DITHER != 0 { let d = DITHERS[y as usize & 3][x as usize & 3]; c.map(|c| (c + d).clamp(0, 255) as u32) } else if F & TEX != 0 { c.map(|c| c.min(255) as u32) } else { c.map(|c| c as u32 & 255) };
        self.put(b, at, c[0] >> 3 | c[1] >> 3 << 5 | c[2] >> 3 << 10, semi, force);
    }
    #[inline(always)]
    fn put(&self, b: &Brush, at: usize, c: u32, semi: bool, force: u16) {
        let c = if semi || b.check != 0 {
            let p = self.get(at);
            if p >> 15 & b.check != 0 { return }
            if semi { blend(b.blend, c | 0x8000, p as u32) } else { c }
        } else {
            c
        };
        self.set(at, c as u16 & 0x7FFF | force);
    }

    fn triangle<const F: u32>(&self, br: &Brush, a: Vertex, b: Vertex, c: Vertex, k: usize, n: usize) {
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        // Pentes de chaque grandeur, vers la droite et vers le bas.
        let slope = |k: [i32; 3]| {
            let x = (b.y - c.y) as i64 * k[0] as i64 + (c.y - a.y) as i64 * k[1] as i64 + (a.y - b.y) as i64 * k[2] as i64;
            let y = (c.x - b.x) as i64 * k[0] as i64 + (a.x - c.x) as i64 * k[1] as i64 + (b.x - a.x) as i64 * k[2] as i64;
            [((x << 12) / area as i64) as i32, ((y << 12) / area as i64) as i32]
        };
        let zero = [[0; 2]; 3];
        let dc = if F & SHADE != 0 { std::array::from_fn(|i| slope([a.c[i], b.c[i], c.c[i]])) } else { zero };
        let (du, dv) = if F & TEX != 0 { (slope([a.u, b.u, c.u]), slope([a.v, b.v, c.v])) } else { ([0; 2], [0; 2]) };
        let base = [a, b, c].into_iter().min_by_key(|v| v.x).unwrap_or(a);

        let mut p = [a, b, c];
        p.sort_by_key(|v| v.y);
        let [t, m, l] = p;
        let edge = |a: Vertex, b: Vertex| {
            let step = if a.y == b.y { 0 } else { (((b.x - a.x) as i64) << 20).div_euclid((b.y - a.y) as i64) };
            (((a.x as i64) << 20) + 0xF_FFFF, step, a.y)
        };
        let at = |e: (i64, i64, i32), y: i32| ((e.0 + e.1 * (y - e.2) as i64) >> 20) as i32;
        let long = edge(t, l);
        let left = (m.x - t.x) as i64 * (l.y - t.y) as i64 - (l.x - t.x) as i64 * (m.y - t.y) as i64 <= 0;
        for (from, to, short) in [(t.y, m.y, edge(t, m)), (m.y, l.y, edge(m, l))] {
            for y in from.max(br.area[1])..to.min(br.area[3] + 1) {
                if br.skip == Some(y & 1) || !mine(y, k, n) { continue }
                let (mut x0, mut x1) = (at(short, y), at(long, y));
                if !left { std::mem::swap(&mut x0, &mut x1) }
                let (x0, x1) = (x0.max(br.area[0]), x1.min(br.area[2] + 1));
                if x0 >= x1 { continue }
                let (gx, gy) = (x0 - base.x, y - base.y);
                let start = |k: i32, d: [i32; 2]| ((k << 12) + (1 << 11)).wrapping_add(d[0].wrapping_mul(gx)).wrapping_add(d[1].wrapping_mul(gy));
                let mut c: [i32; 3] = std::array::from_fn(|i| if F & SHADE != 0 { start(base.c[i], dc[i]) } else { base.c[i] << 12 });
                let (mut u, mut v) = (start(base.u, du), start(base.v, dv));
                let y = y & 511;
                for x in x0..x1 {
                    let k = if F & SHADE != 0 { c.map(|c| (c >> 12).clamp(0, 255)) } else { base.c };
                    self.plot::<F>(br, x, y, k, u >> 12, v >> 12);
                    if F & SHADE != 0 { for i in 0..3 { c[i] = c[i].wrapping_add(dc[i][0]) } }
                    if F & TEX != 0 { (u, v) = (u.wrapping_add(du[0]), v.wrapping_add(dv[0])) }
                }
            }
        }
    }

    fn rectangle<const F: u32>(&self, b: &Brush, p: Vertex, size: [i32; 2], flip: u32, look: &Look, direct: bool, k: usize, n: usize) {
        let (x0, x1) = (p.x.max(b.area[0]), (p.x + size[0]).min(b.area[2] + 1));
        let (y0, y1) = (p.y.max(b.area[1]), (p.y + size[1]).min(b.area[3] + 1));
        let (u, du) = if flip & 1 != 0 { (p.u | 1, -1) } else { (p.u, 1) };
        let dv = if flip & 2 != 0 { -1 } else { 1 };
        let s = self.scale;
        for y in y0..y1 {
            if !mine(y, k, n) { continue }
            let skip = b.skip == Some(y & 1);
            if skip && (s == 1 || look.half) { continue }
            let v = p.v + (y - p.y) * dv;
            if !skip { for x in x0..x1 { self.plot::<F>(b, x, y & 511, p.c, u + (x - p.x) * du, v) } }
            if s == 1 { continue }
            // Le cas ordinaire (décors, textes) : chaque point de la console devient un carré uni.
            if !direct && b.check == 0 && look.smooth_colors {
                let first = (y & 511) as usize * s;
                let line = self.fine_row(first);
                for x in x0..x1 {
                    let (mut c, mut bit) = (p.c, false);
                    if F & TEX != 0 {
                        let t = self.texel(b, u + (x - p.x) * du, v);
                        if t == 0 { continue }
                        (c, bit) = (split(expand(t)), t >> 15 != 0);
                    }
                    let at = x as usize * s;
                    if F & SEMI != 0 && (F & TEX == 0 || bit) {
                        for r in 0..s { for i in 0..s { self.fine_put::<F>(b, look, self.fine_row(first + r), at + i, first + r, c, bit, p.c) } }
                        continue;
                    }
                    self.fine_put::<F>(b, look, line, at, first, c, bit, p.c);
                    let done = line[at].load(Relaxed);
                    for r in 0..s { self.fine_row(first + r)[at..at + s].iter().for_each(|p| p.store(done, Relaxed)) }
                }
                continue;
            }
            for r in 0..s {
                let line = self.fine_row((y & 511) as usize * s + r);
                for x in x0..x1 {
                    let u = u + (x - p.x) * du;
                    let mut t = 0;
                    if F & TEX != 0 && !direct {
                        t = self.texel(b, u, v);
                        if t == 0 { continue }
                    }
                    let (mut c, mut bit) = (split(expand(t)), t >> 15 != 0);
                    for i in 0..s {
                        if direct {
                            let f = |i: usize, d: i32| if d < 0 { s - 1 - i } else { i };
                            let t = self.direct(b, u, v, f(i, du), f(r, dv));
                            if t == 0 { continue }
                            (c, bit) = (split(t), t >> 24 != 0);
                        }
                        self.fine_put::<F>(b, look, line, x as usize * s + i, (y & 511) as usize * s + r, c, bit, p.c);
                    }
                }
            }
        }
    }

    fn line<const F: u32>(&self, br: &Brush, a: Vertex, b: Vertex, k: usize, n: usize) {
        let (a, b) = if a.x > b.x || a.x == b.x && a.y > b.y { (b, a) } else { (a, b) };
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let steps = dx.max(dy.abs());
        let slope = |d: i32| { let v = (d as i64) << 32; if steps == 0 { 0 } else { v / steps as i64 + (v % steps as i64).signum() } };
        let (sx, sy) = (slope(dx), slope(dy));
        let mut x = ((a.x as i64) << 32) + (1 << 31) - 1024;
        let mut y = ((a.y as i64) << 32) + (1 << 31) - if sy < 0 { 1024 } else { 0 };
        let mut c = a.c.map(|c| (c << 12) + (1 << 11));
        let dc: [i32; 3] = std::array::from_fn(|i| if steps == 0 { 0 } else { ((b.c[i] - a.c[i]) << 12) / steps });
        for _ in 0..=steps {
            let (px, py) = ((x >> 32) as i32, (y >> 32) as i32);
            if px >= br.area[0] && px <= br.area[2] && py >= br.area[1] && py <= br.area[3] && br.skip != Some(py & 1) && mine(py, k, n) {
                self.plot::<F>(br, px, py & 511, if F & SHADE != 0 { c.map(|c| (c >> 12).clamp(0, 255)) } else { a.c }, 0, 0);
            }
            (x, y) = (x + sx, y + sy);
            for i in 0..3 { c[i] += dc[i] }
        }
    }

    // --- Copie fine ---

    /// Une texture qui est elle-même une image fine.
    #[inline(always)]
    fn direct(&self, b: &Brush, u: i32, v: i32, i: usize, r: usize) -> u32 {
        let s = self.scale;
        self.fine_row(((v & 255) + b.page[1]) as usize % 512 * s + r)[((u & 255) + b.page[0]) as usize % W * s + i].load(Relaxed) & !BARE
    }

    /// `c` : couleur de la texture sur 0..255 ; `tint` : celle du sommet.
    #[inline(always)]
    fn fine_put<const F: u32>(&self, b: &Brush, look: &Look, line: &[AtomicU32], x: usize, y: usize, c: [i32; 3], bit: bool, tint: [i32; 3]) {
        let (mut force, mut semi) = ((b.force != 0) as u32, F & SEMI != 0);
        let mut c = c;
        if F & TEX != 0 {
            semi &= bit;
            force |= bit as u32;
            if F & RAW == 0 { for i in 0..3 { c[i] = (c[i] * tint[i] >> 7).min(255) } }
        } else {
            c = tint;
        }
        let p = &line[x];
        let old = if semi || b.check != 0 { p.load(Relaxed) } else { 0 };
        if b.check != 0 && old >> 24 & 1 != 0 { return }
        let out = if look.smooth_colors {
            if semi {
                let d = split(old);
                for i in 0..3 {
                    c[i] = match b.blend { 0 => (c[i] + d[i]) >> 1, 1 => (c[i] + d[i]).min(255), 2 => (d[i] - c[i]).max(0), _ => (d[i] + (c[i] >> 2)).min(255) };
                }
            }
            c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16
        } else {
            if F & DITHER != 0 { let d = DITHERS[y & 3][x & 3]; c = c.map(|c| (c + d).clamp(0, 255)) }
            let mut five = (c[0] >> 3 | c[1] >> 3 << 5 | c[2] >> 3 << 10) as u32;
            if semi {
                let d = old >> 3 & 31 | old >> 6 & 0x3E0 | old >> 9 & 0x7C00;
                five = blend(b.blend, five | 0x8000, d);
            }
            expand(five as u16 & 0x7FFF)
        };
        p.store(out | force << 24, Relaxed);
    }

    /// Mêle les quatre points voisins, sans ceux qui sont transparents.
    fn soft(&self, b: &Brush, u: f32, v: f32, [u0, u1, v0, v1]: [i32; 4]) -> Option<([i32; 3], bool)> {
        let (u, v) = (u - 0.5, v - 0.5);
        let (fu, fv) = (u.floor(), v.floor());
        let (x, y, tx, ty) = (fu as i32, fv as i32, ((u - fu) * 16.0) as i32, ((v - fv) * 16.0) as i32);
        let (mut sum, mut all, mut bit) = ([0; 3], 0, 0);
        for (dx, dy, w) in [(0, 0, (16 - tx) * (16 - ty)), (1, 0, tx * (16 - ty)), (0, 1, (16 - tx) * ty), (1, 1, tx * ty)] {
            if w == 0 { continue }
            let t = self.texel(b, (x + dx).clamp(u0, u1), (y + dy).clamp(v0, v1));
            if t == 0 { continue }
            let c = split(expand(t));
            for i in 0..3 { sum[i] += c[i] * w }
            all += w;
            if t >> 15 != 0 { bit += w }
        }
        (all >= 128).then(|| (sum.map(|c| c / all), bit * 2 >= all))
    }

    fn fine_triangle<const F: u32>(&self, br: &Brush, v: &[Vertex; 3], exact: &Exact, look: &Look, direct: bool, k: usize, n: usize) {
        let s = self.scale as i32;
        let sf = s as f64;
        // Les positions entières de la console désignent le milieu d'un point.
        let half = if exact.is_some() { 0.0 } else { 0.5 };
        let p: [[f64; 2]; 3] = match exact { Some(e) => e.map(|e| [e[0] as f64, e[1] as f64]), None => v.map(|v| [v.x as f64, v.y as f64]) };
        let [a, b, c] = p;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-3 { return }
        let slope = |k: [f64; 3]| -> [f64; 3] {
            let x = ((b[1] - c[1]) * k[0] + (c[1] - a[1]) * k[1] + (a[1] - b[1]) * k[2]) / area;
            let y = ((c[0] - b[0]) * k[0] + (a[0] - c[0]) * k[1] + (b[0] - a[0]) * k[2]) / area;
            [k[0] - x * a[0] - y * a[1], x, y]
        };
        let shade: [[f64; 3]; 3] = if F & SHADE != 0 { std::array::from_fn(|i| slope([v[0].c[i] as f64, v[1].c[i] as f64, v[2].c[i] as f64])) } else { [[0.0; 3]; 3] };
        let far = match exact { Some(e) if look.straight && F & TEX != 0 && e.iter().all(|e| e[2] > 0.0) => Some(e.map(|e| 1.0 / e[2] as f64)), _ => None };
        let q = far.unwrap_or([1.0; 3]);
        let (pu, pv, pq) = if F & TEX != 0 {
            (slope([v[0].u as f64 * q[0], v[1].u as f64 * q[1], v[2].u as f64 * q[2]]), slope([v[0].v as f64 * q[0], v[1].v as f64 * q[1], v[2].v as f64 * q[2]]), slope(q))
        } else { ([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]) };
        let ends = |f: fn(&Vertex) -> i32| { let k = v.each_ref().map(f); (k[0].min(k[1]).min(k[2]), k[0].max(k[1]).max(k[2])) };
        let ((u0, u1), (v0, v1)) = (ends(|v| v.u), ends(|v| v.v));
        let (lo, hi) = ([u0 as f32, v0 as f32], [u1 as f32 + 0.999, v1 as f32 + 0.999]);
        // Un décor posé à plat n'a pas à être adouci : ses points tombent juste.
        let flat = exact.is_none() && (pu[1].abs() - 1.0).abs() < 0.01 && pu[2] == 0.0 && pv[1] == 0.0 && (pv[2].abs() - 1.0).abs() < 0.01;
        let soft = look.smooth_textures && !flat && !direct;

        let mut o = p.map(|p| [p[0] * sf, p[1] * sf]);
        o.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let [t, m, l] = o;
        let edge = |a: [f64; 2], b: [f64; 2]| (a[0], a[1], if b[1] - a[1] < 1e-9 { 0.0 } else { (b[0] - a[0]) / (b[1] - a[1]) });
        let up = |x: f64| (x - 1e-6).ceil() as i32;
        let long = edge(t, l);
        let left = (m[0] - t[0]) * (l[1] - t[1]) - (l[0] - t[0]) * (m[1] - t[1]) <= 0.0;
        for (from, to, short) in [(t[1], m[1], edge(t, m)), (m[1], l[1], edge(m, l))] {
            for y in up(from).max(br.area[1] * s)..up(to).min((br.area[3] + 1) * s) {
                let small = y / s;
                if look.half && br.skip == Some(small & 1) || !mine(small, k, n) { continue }
                let at = |e: (f64, f64, f64)| up(e.0 + e.2 * (y as f64 - e.1));
                let (mut x0, mut x1) = (at(short), at(long));
                if !left { std::mem::swap(&mut x0, &mut x1) }
                let (x0, x1) = (x0.max(br.area[0] * s), x1.min((br.area[2] + 1) * s));
                if x0 >= x1 { continue }
                let (px, py) = ((x0 as f64 + 0.5) / sf - half, (y as f64 + 0.5) / sf - half);
                let start = |p: [f64; 3]| (p[0] + p[1] * px + p[2] * py) as f32;
                let step = |p: [f64; 3]| (p[1] / sf) as f32;
                let (mut c, dc) = (shade.map(|p| ((start(p) + 0.5) * 4096.0) as i32), shade.map(|p| (step(p) * 4096.0) as i32));
                let (mut u, mut w, mut z) = (start(pu), start(pv), start(pq));
                let (du, dw, dz) = (step(pu), step(pv), step(pq));
                let y = (small & 511) * s + y % s;
                let line = self.fine_row(y as usize);
                if look.smooth_colors && br.check == 0 {
                    // Quatre points à la fois. Le dernier point d'image lu sert souvent encore : il est agrandi.
                    let (mut last, mut seen) = ((i32::MIN, 0), 0u16);
                    let every: [f32; 4] = [0.0, 1.0, 2.0, 3.0];
                    let force = (br.force != 0) as u32;
                    for x in (x0..x1).step_by(4) {
                        let count = (x1 - x).min(4) as usize;
                        let far_x = (x - x0) as f32;
                        let ((mut color, mut bits), mut on) = (([[0i32; 4]; 3], [0i32; 4]), [true; 4]);
                        if F & TEX != 0 {
                            let at = every.map(|k| far_x + k);
                            let (mut tu, mut tv) = (at.map(|k| u + du * k), at.map(|k| w + dw * k));
                            if far.is_some() { for i in 0..4 { let r = 1.0 / (z + dz * at[i]); (tu[i], tv[i]) = (tu[i] * r, tv[i] * r) } }
                            let (tu, tv) = (tu.map(|t| (t + 0.5).max(lo[0]).min(hi[0])), tv.map(|t| (t + 0.5).max(lo[1]).min(hi[1])));
                            for i in 0..count {
                                let (c, bit) = if soft {
                                    let Some(t) = self.soft(br, tu[i], tv[i], [u0, u1, v0, v1]) else { on[i] = false; continue };
                                    t
                                } else if direct {
                                    let f = |v: f32| ((v.fract() * s as f32) as usize).min(s as usize - 1);
                                    let t = self.direct(br, tu[i] as i32, tv[i] as i32, f(tu[i]), f(tv[i]));
                                    if t == 0 { on[i] = false; continue }
                                    (split(t), t >> 24 != 0)
                                } else {
                                    let at = (tu[i] as i32, tv[i] as i32);
                                    if at != last { (last, seen) = (at, self.texel(br, at.0, at.1)) }
                                    if seen == 0 { on[i] = false; continue }
                                    (split(expand(seen)), seen >> 15 != 0)
                                };
                                for j in 0..3 { color[j][i] = c[j] }
                                bits[i] = bit as i32;
                            }
                        }
                        if F & TEX == 0 || F & RAW == 0 {
                            for j in 0..3 {
                                let tint: [i32; 4] = if F & SHADE != 0 { std::array::from_fn(|i| (c[j].wrapping_add(dc[j].wrapping_mul(i as i32)) >> 12).clamp(0, 255)) } else { [v[0].c[j]; 4] };
                                color[j] = if F & TEX != 0 { std::array::from_fn(|i| (color[j][i] * tint[i] >> 7).min(255)) } else { tint };
                            }
                        }
                        if F & SHADE != 0 { for j in 0..3 { c[j] = c[j].wrapping_add(dc[j].wrapping_mul(4)) } }
                        let to = &line[x as usize..x as usize + count];
                        if F & SEMI != 0 && (F & TEX == 0 || bits != [0; 4]) {
                            let mut old = [0u32; 4];
                            for (o, p) in old.iter_mut().zip(to) { *o = p.load(Relaxed) }
                            for j in 0..3 {
                                let d = old.map(|o| (o >> (j * 8) & 255) as i32);
                                let a = color[j];
                                let m: [i32; 4] = match br.blend {
                                    0 => std::array::from_fn(|i| (a[i] + d[i]) >> 1),
                                    1 => std::array::from_fn(|i| (a[i] + d[i]).min(255)),
                                    2 => std::array::from_fn(|i| (d[i] - a[i]).max(0)),
                                    _ => std::array::from_fn(|i| (d[i] + (a[i] >> 2)).min(255)),
                                };
                                color[j] = if F & TEX == 0 { m } else { std::array::from_fn(|i| if bits[i] != 0 { m[i] } else { a[i] }) };
                            }
                        }
                        let out: [u32; 4] = std::array::from_fn(|i| color[0][i] as u32 | (color[1][i] as u32) << 8 | (color[2][i] as u32) << 16 | (force | bits[i] as u32) << 24);
                        for (i, p) in to.iter().enumerate() { if F & TEX == 0 || on[i] { p.store(out[i], Relaxed) } }
                    }
                    continue;
                }
                for x in x0..x1 {
                    let tint = if F & SHADE != 0 { let k = c.map(|c| (c >> 12).clamp(0, 255)); for i in 0..3 { c[i] = c[i].wrapping_add(dc[i]) } k } else { v[0].c };
                    let (mut color, mut bit) = ([0; 3], false);
                    if F & TEX != 0 {
                        let (mut tu, mut tv) = (u, w);
                        if far.is_some() { let r = 1.0 / z; (tu, tv) = (u * r, w * r) }
                        (u, w, z) = (u + du, w + dw, z + dz);
                        let (tu, tv) = ((tu + 0.5).clamp(lo[0], hi[0]), (tv + 0.5).clamp(lo[1], hi[1]));
                        if soft {
                            let Some(t) = self.soft(br, tu, tv, [u0, u1, v0, v1]) else { continue };
                            (color, bit) = t;
                        } else if direct {
                            let f = |v: f32| ((v.fract() * s as f32) as usize).min(s as usize - 1);
                            let t = self.direct(br, tu as i32, tv as i32, f(tu), f(tv));
                            if t == 0 { continue }
                            (color, bit) = (split(t), t >> 24 != 0);
                        } else {
                            let t = self.texel(br, tu as i32, tv as i32);
                            if t == 0 { continue }
                            (color, bit) = (split(expand(t)), t >> 15 != 0);
                        }
                    }
                    self.fine_put::<F>(br, look, line, x as usize, y as usize, color, bit, tint);
                }
            }
        }
    }

    /// Un trait garde son épaisseur : un point de la console.
    fn fine_line<const F: u32>(&self, br: &Brush, a: Vertex, b: Vertex, look: &Look, k: usize, n: usize) {
        let s = self.scale as i32;
        let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
        let flat = dx.abs() >= dy.abs();
        let (a, b, dx, dy) = if if flat { dx < 0.0 } else { dy < 0.0 } { (b, a, -dx, -dy) } else { (a, b, dx, dy) };
        let (from, long, side, tilt) = if flat { (a.x, dx, a.y, dy) } else { (a.y, dy, a.x, dx) };
        for i in 0..(long as i32 + 1) * s {
            let t = if long > 0.0 { (((i as f32 + 0.5) / s as f32 - 0.5) / long).clamp(0.0, 1.0) } else { 0.0 };
            let c = if F & SHADE != 0 { std::array::from_fn(|i| (a.c[i] as f32 + (b.c[i] - a.c[i]) as f32 * t) as i32) } else { a.c };
            let across = ((side as f32 + tilt * t) * s as f32).round() as i32;
            for j in across..across + s {
                let (x, y) = if flat { (from * s + i, j) } else { (j, from * s + i) };
                if x < br.area[0] * s || y < br.area[1] * s || x >= (br.area[2] + 1) * s || y >= (br.area[3] + 1) * s { continue }
                let small = y / s;
                if look.half && br.skip == Some(small & 1) || !mine(small, k, n) { continue }
                let y = ((small & 511) * s + y % s) as usize;
                self.fine_put::<F>(br, look, self.fine_row(y), x as usize, y, [0; 3], false, c);
            }
        }
    }
}

// --- Partage du travail ---

/// Des colonnes et des lignes de cases.
#[derive(Clone, Copy)]
pub struct Tiles { cols: u64, rows: u32 }

impl Tiles {
    const NONE: Self = Self { cols: 0, rows: 0 };
    /// Toutes les cases touchées. La mémoire se replie sur ses bords.
    pub fn around(x: i32, y: i32, w: i32, h: i32) -> Self {
        if w <= 0 || h <= 0 { return Self::NONE }
        let span = |at: i32, n: i32, size: i32| -> u64 {
            if n >= size { return !0 }
            let (a, b) = (at.rem_euclid(size) >> 4, (at.rem_euclid(size) + n - 1) >> 4);
            let count = size >> 4;
            (a..=b).fold(0, |m, i| m | 1 << (i % count))
        };
        Self { cols: span(x, w, 1024), rows: span(y, h, 512) as u32 }
    }
    /// Seulement les cases couvertes en entier.
    fn inside(x: i32, y: i32, w: i32, h: i32) -> Self {
        if x < 0 || y < 0 || x + w > 1024 || y + h > 512 { return Self::NONE }
        let (x0, y0, x1, y1) = (x + 15 >> 4, y + 15 >> 4, x + w >> 4, y + h >> 4);
        if x1 <= x0 || y1 <= y0 { return Self::NONE }
        Self::around(x0 * 16, y0 * 16, (x1 - x0) * 16, (y1 - y0) * 16)
    }
    pub fn mask(all: &[Self]) -> [u64; 32] { let mut m = [0; 32]; all.iter().for_each(|t| t.add(&mut m)); m }
    fn lines(self) -> impl Iterator<Item = usize> { (0..32).filter(move |r| self.rows >> r & 1 != 0) }
    fn hits(self, m: &[u64; 32]) -> bool { self.lines().any(|r| m[r] & self.cols != 0) }
    fn within(self, m: &[u64; 32]) -> bool { self.lines().all(|r| m[r] & self.cols == self.cols) }
    fn add(self, m: &mut [u64; 32]) { self.lines().for_each(|r| m[r] |= self.cols) }
    fn clear(self, m: &mut [u64; 32]) { self.lines().for_each(|r| m[r] &= !self.cols) }
}

pub struct Painter {
    pub mem: Arc<Vram>,
    crew: Crew<Order>,
    look: Look,
    /// Cases dont la copie fine est à jour.
    pub fine: [u64; 32],
    /// Ce qu'ont lu et écrit les ordres depuis la dernière attente.
    reads: [u64; 32],
    writes: [u64; 32],
    /// Où écrit chaque lot encore en cours.
    going: Vec<(u64, [u64; 32])>,
    /// La puce graphique, si elle se charge de l'image fine.
    pub chip: Option<Box<Fine>>,
    /// Morceaux d'image reçus, pas encore repris dans l'image fine de la puce, et leurs cases.
    late: Vec<[i32; 4]>,
    late_in: [u64; 32],
}

impl Painter {
    pub fn new(look: Look) -> Self {
        if look.scale > 1 && look.chip && !cfg!(test) && let Some(chip) = Fine::new(look.scale) {
            return Self { look, chip: Some(Box::new(chip)), ..Self::with(Look { scale: 1, ..look }, emu_core::crew::hands(2)) };
        }
        // Seul, un fil suffit à la taille d'origine ; l'image fine demande des bras.
        let n = if cfg!(test) { 2 } else if look.scale > 1 { emu_core::crew::hands(4) } else { emu_core::crew::hands(1) };
        Self::with(look, n)
    }
    /// Une place vide, le temps d'un échange.
    pub fn idle() -> Self { Self::with(Look { scale: 1, smooth_colors: false, smooth_textures: false, straight: false, half: false, chip: false }, 0) }
    fn with(look: Look, n: usize) -> Self {
        let mem = Arc::new(Vram::new(look.scale as usize));
        let m = mem.clone();
        Self { mem, crew: Crew::new(n, Arc::new(move |k, n, o| m.draw(k, n, o))), look, fine: [0; 32], reads: [0; 32], writes: [0; 32], going: vec![], chip: None, late: vec![], late_in: [0; 32] }
    }
    pub fn look(&self) -> Look { self.look }
    pub fn restyle(&mut self, look: Look) {
        if look == self.look { return }
        if look.scale != self.look.scale || look.chip != self.look.chip {
            let all = self.dump();
            *self = Self::new(look);
            self.load(&all);
        }
        self.look = look;
    }

    pub fn wait(&mut self) {
        self.crew.wait();
        (self.reads, self.writes) = ([0; 32], [0; 32]);
        self.going.clear();
    }
    /// Attend seulement que cette partie de la mémoire soit finie : l'image suivante peut continuer.
    pub fn settle(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let t = Tiles::around(x, y, w, h);
        if let Some(mark) = self.going.iter().filter(|g| t.hits(&g.1)).map(|g| g.0).max() { self.crew.wait_for(mark) }
        self.going.retain(|g| !self.crew.done(g.0));
    }
    pub fn send(&mut self) { self.crew.send() }
    pub fn dump(&mut self) -> Vec<u16> {
        self.wait();
        (0..SIZE).map(|i| self.mem.get(i)).collect()
    }
    pub fn load(&mut self, all: &[u16]) {
        self.wait();
        all.iter().enumerate().for_each(|(i, v)| self.mem.set(i, *v));
        self.fine = [0; 32];
        if let Some(c) = &mut self.chip { c.flush(); (c.stale, c.known) = ([!0; 32], [0; 32]) }
        self.late.clear();
        self.late_in = [0; 32];
    }
    /// Demande d'avance cette partie de l'image fine.
    pub fn ask(&mut self, view: [u32; 4]) {
        let [x, y, w, h] = view;
        if w == 0 || h == 0 || self.chip.as_ref().is_none_or(|c| c.asked(view)) { return }
        let tiles = Tiles::mask(&[Tiles::around(x as i32, y as i32, w as i32, h as i32)]);
        self.settle_late(&tiles);
        self.reflect(tiles);
        if let Some(c) = &mut self.chip { c.ask(view, &tiles, &self.fine) }
    }
    /// La puce a lâché : le processeur reprend tout.
    pub fn rescue(&mut self) {
        if !self.chip.as_ref().is_some_and(|c| c.dead()) { return }
        self.chip = None;
        self.late.clear();
        let all = self.dump();
        *self = Self::with(self.look, emu_core::crew::hands(4));
        self.load(&all);
    }
    /// Met à jour le reflet de ces cases dans la puce.
    pub fn reflect(&mut self, tiles: [u64; 32]) {
        let Some(c) = &mut self.chip else { return };
        let need: [u64; 32] = std::array::from_fn(|i| tiles[i] & c.stale[i]);
        if need == [0; 32] { return }
        // Un nouvel exemplaire reprend tout ce que lit le tracé, pas seulement ce qui a changé.
        let wait: [u64; 32] = std::array::from_fn(|i| tiles[i] & !c.known[i]);
        if let Some(mark) = self.going.iter().filter(|g| g.1.iter().zip(&wait).any(|(a, b)| a & b != 0)).map(|g| g.0).max() { self.crew.wait_for(mark) }
        c.mirror(&need, tiles, &self.mem);
    }

    fn push(&mut self, o: Order, reads: [Tiles; 2], write: Tiles) {
        let apart = reads.iter().any(|r| r.hits(&self.writes)) || write.hits(&self.reads);
        if apart { (self.reads, self.writes) = ([0; 32], [0; 32]) }
        reads.iter().for_each(|r| r.add(&mut self.reads));
        write.add(&mut self.writes);
        if let Some(c) = &mut self.chip { write.add(&mut c.stale); write.clear(&mut c.known); c.touch(&Tiles::mask(&[write])) }
        self.crew.push(o, apart);
        let mark = self.crew.mark();
        if self.going.last().is_none_or(|g| g.0 != mark) {
            if self.going.len() > 40 { self.going.retain(|g| !self.crew.done(g.0)) }
            self.going.push((mark, [0; 32]));
        }
        if let Some(g) = self.going.last_mut() { write.add(&mut g.1) }
    }
    /// Reprend les morceaux d'image en attente, si ces cases en ont.
    fn settle_late(&mut self, tiles: &[u64; 32]) {
        if self.late.is_empty() || !tiles.iter().zip(&self.late_in).any(|(a, b)| a & b != 0) { return }
        let (late, all) = (std::mem::take(&mut self.late), std::mem::take(&mut self.late_in));
        // Une case qui n'est plus fine n'a plus rien à reprendre.
        let all = std::array::from_fn(|i| all[i] & self.fine[i]);
        self.reflect(all);
        let Some(c) = &mut self.chip else { return };
        for part in late {
            let here = Tiles::mask(&[Tiles::around(part[0], part[1], part[2] - part[0], part[3] - part[1])]);
            let here = std::array::from_fn(|i| here[i] & all[i]);
            if here != [0; 32] { c.expand(&here, Some(part)) }
        }
    }
    /// Prépare la copie fine avant d'y tracer ; `full` sera de toute façon recouvert.
    fn refine(&mut self, t: Tiles, full: Tiles) {
        if !self.late.is_empty() { self.settle_late(&Tiles::mask(&[t])) }
        if self.look.scale == 1 || t.within(&self.fine) { return }
        full.add(&mut self.fine);
        let mut tiles = [0; 32];
        for r in t.lines() { tiles[r] = t.cols & !self.fine[r] }
        t.add(&mut self.fine);
        if tiles == [0; 32] { return }
        if self.chip.is_some() {
            self.reflect(tiles);
            if let Some(c) = &mut self.chip { c.expand(&tiles, None) }
        } else { self.push(Order::Refine { tiles }, [Tiles::NONE; 2], t) }
    }
    /// Ce que lit une texture, et si elle est elle-même une image fine.
    fn source(&self, b: &Brush, flags: u32, [u0, u1, v0, v1]: [i32; 4]) -> ([Tiles; 2], bool) {
        if flags & TEX == 0 { return ([Tiles::NONE; 2], false) }
        let plain = b.window[0] & 255 == 255 && b.window[1] & 255 == 255;
        let [u0, u1, v0, v1] = if plain && u0 >= 0 && v0 >= 0 && u1 < 256 && v1 < 256 { [u0, u1, v0, v1] } else { [0, 255, 0, 255] };
        let k = 2 - b.depth.min(2);
        let page = Tiles::around(b.page[0] + (u0 >> k), b.page[1] + v0, (u1 >> k) - (u0 >> k) + 1, v1 - v0 + 1);
        let colors = if k == 0 { Tiles::NONE } else { Tiles::around(b.palette[0] as i32, (b.palette[1] / W) as i32, if k == 2 { 16 } else { 256 }, 1) };
        ([page, colors], k == 0 && plain && self.look.scale > 1 && page.within(&self.fine))
    }

    pub fn triangle(&mut self, b: Brush, flags: u32, v: [Vertex; 3], exact: Exact, box_: [i32; 4]) {
        let ends = |f: fn(&Vertex) -> i32| { let k = v.each_ref().map(f); [k[0].min(k[1]).min(k[2]), k[0].max(k[1]).max(k[2])] };
        let ([u0, u1], [v0, v1]) = (ends(|v| v.u), ends(|v| v.v));
        let (reads, direct) = self.source(&b, flags, [u0, u1, v0, v1]);
        // Un point de plus : la position exacte peut déborder un peu.
        let e = exact.is_some() as i32;
        let [x0, y0, x1, y1] = [(box_[0] - e).max(b.area[0]), (box_[1] - e).max(b.area[1]), (box_[2] + e).min(b.area[2]), (box_[3] + e).min(b.area[3])];
        let t = Tiles::around(x0, y0, x1 - x0 + 1, y1 - y0 + 1);
        self.refine(t, Tiles::NONE);
        let (reading, writing) = (Tiles::mask(&reads), Tiles::mask(&[t]));
        if direct { self.settle_late(&reading) } else if self.chip.is_some() { self.reflect(reading) }
        if let Some(c) = &mut self.chip { c.triangle(&b, flags, &v, &exact, &self.look, direct, &reading, &writing) }
        self.push(Order::Triangle { b, flags, v, exact, look: self.look, direct }, reads, t);
    }
    pub fn rectangle(&mut self, b: Brush, flags: u32, v: Vertex, size: [i32; 2], flip: u32) {
        let (reads, direct) = if flip & 3 == 0 { self.source(&b, flags, [v.u, v.u + size[0] - 1, v.v, v.v + size[1] - 1]) } else { self.source(&b, flags, [0, 255, 0, 255]) };
        let (x0, y0) = (v.x.max(b.area[0]), v.y.max(b.area[1]));
        let t = Tiles::around(x0, y0, (v.x + size[0]).min(b.area[2] + 1) - x0, (v.y + size[1]).min(b.area[3] + 1) - y0);
        self.refine(t, Tiles::NONE);
        let (reading, writing) = (Tiles::mask(&reads), Tiles::mask(&[t]));
        if direct { self.settle_late(&reading) } else if self.chip.is_some() { self.reflect(reading) }
        if let Some(c) = &mut self.chip { c.rectangle(&b, flags, v, size, flip, &self.look, direct, &reading, &writing) }
        self.push(Order::Rectangle { b, flags, v, size, flip, look: self.look, direct }, reads, t);
    }
    pub fn line(&mut self, b: Brush, flags: u32, a: Vertex, z: Vertex) {
        let (x0, y0) = (a.x.min(z.x).max(b.area[0]), a.y.min(z.y).max(b.area[1]));
        let t = Tiles::around(x0, y0, a.x.max(z.x).min(b.area[2]) - x0 + 1, a.y.max(z.y).min(b.area[3]) - y0 + 1);
        self.refine(t, Tiles::NONE);
        if let Some(c) = &mut self.chip { c.line(&b, flags, a, z, &self.look, &Tiles::mask(&[t])) }
        self.push(Order::Line { b, flags, a, z, look: self.look }, [Tiles::NONE; 2], t);
    }
    pub fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: u16, skip: Option<i32>) {
        let r = [x as i32, y as i32, w as i32, h as i32];
        let t = Tiles::around(r[0], r[1], r[2], r[3]);
        self.refine(t, if skip.is_none() { Tiles::inside(r[0], r[1], r[2], r[3]) } else { Tiles::NONE });
        if let Some(c) = &mut self.chip { c.fill(x, y, w, h, color, &Tiles::mask(&[t])) }
        self.push(Order::Fill { x, y, w, h, color, skip, half: self.look.half }, [Tiles::NONE; 2], t);
    }
    pub fn copy(&mut self, from: [u32; 2], to: [u32; 2], size: [u32; 2], mask: u16) {
        let area = |p: [u32; 2]| Tiles::around(p[0] as i32, p[1] as i32, size[0] as i32, size[1] as i32);
        let (src, dst, full) = (area(from), area(to), Tiles::inside(to[0] as i32, to[1] as i32, size[0] as i32, size[1] as i32));
        let fine = self.look.scale > 1 && (src.hits(&self.fine) || dst.hits(&self.fine) && !(mask & 2 == 0 && full.cols == dst.cols && full.rows == dst.rows));
        if fine {
            self.refine(src, Tiles::NONE);
            self.refine(dst, if mask & 2 == 0 { full } else { Tiles::NONE });
        } else {
            dst.clear(&mut self.fine);
        }
        // Une copie qui se chevauche se fait dans l'ordre, par un seul.
        let alone = src.cols & dst.cols != 0 && src.rows & dst.rows != 0;
        if alone { (self.reads, self.writes) = ([!0; 32], [!0; 32]) }
        let inside = |p: [u32; 2]| p[0] + size[0] <= W as u32 && p[1] + size[1] <= 512;
        if fine && let Some(c) = &mut self.chip && inside(from) && inside(to) { c.copy(from, to, size) }
        self.push(Order::Copy { from, to, size, mask, fine: fine && self.chip.is_none(), alone }, [src, Tiles::NONE], dst);
        if fine && self.chip.is_some() && !(inside(from) && inside(to)) {
            let tiles = Tiles::mask(&[dst]);
            self.reflect(tiles);
            if let Some(c) = &mut self.chip { c.expand(&tiles, None) }
        }
        if alone { (self.reads, self.writes) = ([!0; 32], [!0; 32]) }
    }
    /// Une image envoyée par le jeu, ou un morceau à partir du point `first`.
    pub fn upload(&mut self, rect: [u32; 4], first: usize, data: Vec<u16>, mask: u16) {
        if data.is_empty() { return }
        let r = rect.map(|v| v as i32);
        let t = Tiles::around(r[0], r[1], r[2], r[3]);
        let whole = mask & 2 == 0 && first == 0 && data.len() == (rect[2] * rect[3]) as usize;
        // Avec la puce, une image reçue en morceaux compte comme une seule, qui s'achève au dernier.
        let chip = self.chip.is_some() && mask & 2 == 0;
        let last = first + data.len() == (rect[2] * rect[3]) as usize;
        if whole || chip && first == 0 { Tiles::inside(r[0], r[1], r[2], r[3]).clear(&mut self.fine) }
        let fine = self.look.scale > 1 && t.hits(&self.fine);
        if fine && !chip { self.refine(t, if whole { Tiles::inside(r[0], r[1], r[2], r[3]) } else { Tiles::NONE }) }
        let noted = self.chip.as_mut().filter(|_| mask & 2 == 0).map(|c| {
            c.note(rect, first, &data, mask);
            // Les cases à moitié recouvertes ne sont sûres que si elles l'étaient déjà.
            let mut sure = [0; 32];
            if last { Tiles::inside(r[0], r[1], r[2], r[3]).add(&mut sure) }
            let around = Tiles::mask(&[t]);
            std::array::from_fn::<u64, 32, _>(|i| sure[i] | c.known[i] & around[i])
        });
        self.push(Order::Upload { rect, first, data, mask, fine: fine && self.chip.is_none() }, [Tiles::NONE; 2], t);
        if let (Some(c), Some(noted)) = (&mut self.chip, noted) { for i in 0..32 { c.known[i] |= noted[i] } }
        if fine && self.chip.is_some() && (last || !chip) {
            // Les cases couvertes en entier ne sont plus fines : il ne reste que les bords.
            let around = Tiles::mask(&[t]);
            let tiles = std::array::from_fn(|i| around[i] & self.fine[i]);
            if tiles == [0; 32] { return }
            // Une vidéo arrive en bandes : on les reprendra d'un coup, si quelque chose en a besoin.
            // Ce qui dépasse d'un bord revient de l'autre : on reprend alors les cases entières.
            self.late.push(if r[0] + r[2] <= 1024 && r[1] + r[3] <= 512 { [r[0], r[1], r[0] + r[2], r[1] + r[3]] } else { [0, 0, 1024, 512] });
            for i in 0..32 { self.late_in[i] |= tiles[i] }
        }
    }
}

impl Persist for Painter {
    fn persist(&mut self, s: &mut StateIo) {
        let mut all = if s.loading() { vec![0; SIZE] } else { self.dump() };
        all.persist(s);
        if s.loading() { self.load(&all) }
    }
}
