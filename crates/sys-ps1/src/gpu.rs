//! Puce graphique : reçoit des ordres de dessin, les trace dans sa mémoire,
//! et en montre une partie à l'écran.

use emu_core::persist;

pub const W: usize = 1024;
const SIZE: usize = W * 512;
/// Horloge de la puce, en NTSC et en PAL.
const CLOCKS: [f64; 2] = [53_693_175.0, 53_203_425.0];

const TEX: u32 = 1;
const SHADE: u32 = 2;
const SEMI: u32 = 4;
const RAW: u32 = 8;
const DITHER: u32 = 16;

static DITHERS: [[i32; 4]; 4] = [[-4, 0, -3, 1], [2, -2, 3, -1], [-3, 1, -4, 0], [3, -1, 2, -2]];

#[derive(Clone, Copy, Default)]
struct Vertex { x: i32, y: i32, c: [i32; 3], u: i32, v: i32 }

impl Vertex {
    fn new(p: u32, c: u32, t: u32) -> Self {
        Self { x: sign11(p), y: sign11(p >> 16), c: [c as i32 & 255, c as i32 >> 8 & 255, c as i32 >> 16 & 255], u: t as i32 & 255, v: t as i32 >> 8 & 255 }
    }
}
fn sign11(v: u32) -> i32 {
    (v << 21) as i32 >> 21
}

/// Ce qui vaut pour tout un tracé.
struct Brush<'a> {
    vram: &'a mut [u16; SIZE],
    area: [i32; 4],
    /// Lignes à laisser : celles que l'écran montre quand l'image est entrelacée.
    skip: Option<i32>,
    blend: u32,
    depth: u32,
    page: [i32; 2],
    palette: [usize; 2],
    window: [i32; 4],
    check: u16,
    force: u16,
}

pub struct Gpu {
    pub vram: Vec<u16>,
    words: [u32; 16],
    len: usize,
    need: usize,
    poly: bool,
    /// Transfert en cours : 1 vers la puce, 2 depuis la puce.
    copy: u8,
    rect: [u32; 6],
    page: u32,
    window: u32,
    area: [i32; 4],
    offset: [i32; 2],
    mask: u16,
    /// État de l'affichage.
    off: bool,
    dma: u32,
    start: [u32; 2],
    range_x: [u32; 2],
    range_y: [u32; 2],
    mode: u32,
    irq: bool,
    raised: bool,
    latch: u32,
    line: u32,
    field: bool,
    pub vblank: bool,
    cost: u64,
    busy: u64,
}
persist!(Gpu { vram, words, len, need, poly, copy, rect, page, window, area, offset, mask, off, dma, start, range_x, range_y, mode, irq, raised, latch, line, field, vblank, cost, busy });

impl Gpu {
    pub fn new(pal: bool) -> Self {
        Self {
            vram: vec![0; SIZE], words: [0; 16], len: 0, need: 0, poly: false, copy: 0, rect: [0; 6], page: 0, window: 0, area: [0; 4], offset: [0; 2], mask: 0,
            off: true, dma: 0, start: [0; 2], range_x: [0x200, 0xC00], range_y: [0x10, 0x100], mode: (pal as u32) << 3, irq: false, raised: false, latch: 0,
            line: 0, field: false, vblank: true, cost: 0, busy: 0,
        }
    }

    // --- Rythme de l'écran ---

    pub fn pal(&self) -> bool { self.mode >> 3 & 1 != 0 }
    fn interlaced(&self) -> bool { self.mode & 0x24 == 0x24 }
    fn dots(&self) -> u64 {
        if self.mode & 0x40 != 0 { 7 } else { [10, 8, 5, 4][self.mode as usize & 3] }
    }
    fn cycles(&self, n: f64) -> u64 {
        (n * crate::hw::CLOCK as f64 / CLOCKS[self.pal() as usize] * 65536.0) as u64
    }
    pub fn line_time(&self) -> u64 { self.cycles(if self.pal() { 3406.0 } else { 3412.5 }) }
    pub fn dot_time(&self) -> u64 { self.cycles(self.dots() as f64) }

    /// Passe à la ligne suivante ; dit si l'image vient de finir, puis si elle commence.
    pub fn next_line(&mut self) -> (bool, bool) {
        let total = if self.pal() { 314 } else { 263 };
        self.line += 1;
        // Entrelacée, une image sur deux compte une ligne de moins.
        if self.line >= total - (self.mode >> 5 & 1 != 0 && self.field) as u32 {
            self.line = 0;
            if self.mode >> 5 & 1 != 0 { self.field = !self.field }
        }
        let [top, end] = self.range_y;
        let end = if end > top { end.min(total - 2) } else { total - 2 };
        let was = std::mem::replace(&mut self.vblank, self.line < top.min(end - 1) || self.line >= end);
        (self.vblank && !was, was && !self.vblank)
    }
    fn odd(&self) -> u32 {
        let mut row = self.start[1];
        if !self.vblank { row += if self.interlaced() { !self.field as u32 } else { self.line } }
        row & 1
    }

    // --- Registres ---

    pub fn status(&mut self, now: u64) -> u32 {
        if self.cost > 0 {
            self.busy = self.busy.max(now) + std::mem::take(&mut self.cost);
        }
        let idle = now >= self.busy && self.copy != 1;
        let ready = idle && self.len == 0 && !self.poly && self.copy == 0;
        let fifo = self.copy == 2 || self.len == 0 && idle || self.copy == 1;
        let ask = match self.dma { 1 => true, 2 => fifo, 3 => self.copy == 2, _ => false };
        self.page & 0x7FF | (self.mask as u32) << 11 | (!self.field as u32) << 13 | (self.mode >> 7 & 1) << 14 | (self.page >> 11 & 1) << 15 | (self.mode >> 6 & 1) << 16
            | (self.mode & 0x3F) << 17 | (self.off as u32) << 23 | (self.irq as u32) << 24 | (ask as u32) << 25 | (ready as u32) << 26
            | ((self.copy == 2) as u32) << 27 | (fifo as u32) << 28 | self.dma << 29 | self.odd() << 31
    }
    pub fn take_irq(&mut self) -> bool { std::mem::take(&mut self.raised) }
    pub fn take_cost(&mut self) -> u64 { std::mem::take(&mut self.cost) }

    pub fn gp1(&mut self, v: u32) {
        match v >> 24 & 0x3F {
            0 => {
                let old = std::mem::take(&mut self.vram);
                let (line, field, vblank) = (self.line, self.field, self.vblank);
                *self = Self { vram: old, line, field, vblank, ..Self::new(false) };
            }
            1 => (self.len, self.need, self.poly, self.copy) = (0, 0, false, 0),
            2 => self.irq = false,
            3 => self.off = v & 1 != 0,
            4 => self.dma = v & 3,
            5 => self.start = [v & 0x3FE, v >> 10 & 0x1FF],
            6 => self.range_x = [v & 0xFFF, v >> 12 & 0xFFF],
            7 => self.range_y = [v & 0x3FF, v >> 10 & 0x3FF],
            8 => self.mode = v & 0xFF,
            0x10..=0x1F => match v & 15 {
                2 => self.latch = self.window & 0xF_FFFF,
                3 => self.latch = self.area[0] as u32 | (self.area[1] as u32) << 10,
                4 => self.latch = self.area[2] as u32 | (self.area[3] as u32) << 10,
                5 => self.latch = self.offset[0] as u32 & 0x7FF | (self.offset[1] as u32 & 0x7FF) << 11,
                7 => self.latch = 2,
                8 => self.latch = 0,
                _ => {}
            },
            _ => {}
        }
    }

    pub fn read(&mut self) -> u32 {
        if self.copy == 2 {
            let a = self.pixel_out();
            let b = if self.copy == 2 { self.pixel_out() } else { 0 };
            self.latch = a | b << 16;
        }
        self.latch
    }
    fn at(&mut self) -> usize {
        let [x, y, w, h, px, py] = self.rect;
        let at = ((y + py & 511) * 1024 + (x + px & 1023)) as usize;
        self.rect[4] = px + 1;
        if px + 1 == w {
            (self.rect[4], self.rect[5]) = (0, py + 1);
            if py + 1 == h { self.copy = 0 }
        }
        at
    }
    fn pixel_out(&mut self) -> u32 {
        let at = self.at();
        self.vram[at] as u32
    }
    #[inline(always)]
    fn pixel_in(&mut self, v: u16) {
        let at = self.at();
        if self.mask & 2 == 0 || self.vram[at] >> 15 == 0 { self.vram[at] = v | (self.mask & 1) << 15 }
    }

    pub fn gp0(&mut self, v: u32) {
        if self.copy == 1 {
            self.pixel_in(v as u16);
            if self.copy == 1 { self.pixel_in((v >> 16) as u16) }
            return;
        }
        if self.len == 0 {
            let c = v >> 24;
            match c {
                0x02 => self.need = 3,
                0x20..=0x3F => {
                    let n = 3 + (c as usize >> 3 & 1);
                    self.need = 1 + n * (1 + (c as usize >> 2 & 1)) + (c as usize >> 4 & 1) * (n - 1);
                }
                0x40..=0x5F => (self.need, self.poly) = (3 + (c as usize >> 4 & 1), c & 8 != 0),
                0x60..=0x7F => self.need = 2 + (c as usize >> 2 & 1) + (c & 0x18 == 0) as usize,
                0x80..=0x9F => self.need = 4,
                0xA0..=0xDF => self.need = 3,
                0x1F => { self.irq = true; self.raised = true; return }
                0xE1 => { self.page = v & 0x3FFF; return }
                0xE2 => { self.window = v & 0xF_FFFF; return }
                0xE3 => { (self.area[0], self.area[1]) = (v as i32 & 1023, v as i32 >> 10 & 1023); return }
                0xE4 => { (self.area[2], self.area[3]) = (v as i32 & 1023, v as i32 >> 10 & 1023); return }
                0xE5 => { self.offset = [sign11(v), sign11(v >> 11)]; return }
                0xE6 => { self.mask = v as u16 & 3; return }
                _ => return,
            }
        } else if self.poly && self.len == 2 && self.need == 0 && v & 0xF000_F000 == 0x5000_5000 {
            (self.len, self.poly) = (0, false);
            return;
        }
        self.words[self.len] = v;
        self.len += 1;
        if self.poly {
            let need = 3 + (self.words[0] >> 28 & 1) as usize;
            if self.len < need { return }
            self.draw_line();
            // Le trait suivant repart du dernier point ; `need` à zéro dit qu'on peut s'arrêter.
            if need == 4 { self.words[0] = self.words[0] & 0xFF00_0000 | self.words[2] & 0xFF_FFFF }
            self.words[1] = self.words[need - 1];
            (self.len, self.need) = (2, 0);
        } else if self.len >= self.need {
            self.len = 0;
            self.execute();
        }
    }

    fn execute(&mut self) {
        let w = self.words;
        match w[0] >> 24 {
            0x02 => self.fill(),
            0x20..=0x3F => self.draw_polygon(),
            0x40..=0x5F => self.draw_line(),
            0x60..=0x7F => self.draw_rectangle(),
            0x80..=0x9F => {
                let size = |v: u32, m: u32| if v & m == 0 { m + 1 } else { v & m };
                let (tw, th) = (size(w[3], 1023), size(w[3] >> 16, 511));
                let (sx, sy, dx, dy) = (w[1] & 1023, w[1] >> 16 & 511, w[2] & 1023, w[2] >> 16 & 511);
                let mut row = [0u16; 128];
                for y in 0..th {
                    let (from, to) = ((sy + y & 511) * 1024, (dy + y & 511) * 1024);
                    // La puce travaille par morceaux de 128 : cela se voit quand ils se recouvrent.
                    for x in (0..tw).step_by(128) {
                        let n = (tw - x).min(128);
                        for i in 0..n { row[i as usize] = self.vram[(from + (sx + x + i & 1023)) as usize] }
                        for i in 0..n {
                            let p = &mut self.vram[(to + (dx + x + i & 1023)) as usize];
                            if self.mask & 2 == 0 || *p >> 15 == 0 { *p = row[i as usize] | (self.mask & 1) << 15 }
                        }
                    }
                }
                self.cost += (tw * th * 5 / 4) as u64;
            }
            c => {
                let size = |v: u32, m: u32| if v & m == 0 { m + 1 } else { v & m };
                self.rect = [w[1] & 1023, w[1] >> 16 & 511, size(w[2], 1023), size(w[2] >> 16, 511), 0, 0];
                self.copy = if c < 0xC0 { 1 } else { 2 };
            }
        }
    }

    fn skip(&self) -> Option<i32> {
        (self.interlaced() && self.page >> 10 & 1 == 0).then(|| self.odd() as i32)
    }
    fn fill(&mut self) {
        let [c, p, s, ..] = self.words;
        let (x, y) = (p & 0x3F0, p >> 16 & 511);
        let (w, h) = ((s & 1023) + 15 & !15, s >> 16 & 511);
        let color = (c >> 3 & 31 | c >> 6 & 0x3E0 | c >> 9 & 0x7C00) as u16;
        let skip = self.skip();
        for row in y..y + h {
            if skip == Some(row as i32 & 1) { continue }
            let at = (row & 511) as usize * W;
            let line = &mut self.vram[at..at + W];
            if x + w <= 1024 { line[x as usize..(x + w) as usize].fill(color) } else { (x..x + w).for_each(|i| line[(i & 1023) as usize] = color) }
        }
        self.cost += (w * h / 12 + h * 3 + 10) as u64;
    }

    // --- Tracés ---

    fn brush(&mut self, palette: u32) -> Brush<'_> {
        let (skip, page, w) = (self.skip(), self.page, self.window as i32);
        Brush {
            vram: (&mut self.vram[..]).try_into().unwrap(),
            area: [self.area[0], self.area[1], self.area[2], self.area[3].min(1023)],
            skip,
            blend: page >> 5 & 3,
            depth: page >> 7 & 3,
            page: [(page as i32 & 15) * 64, (page as i32 >> 4 & 1) * 256],
            palette: [(palette >> 16 & 63) as usize * 16, (palette >> 22 & 511) as usize * W],
            window: [!((w & 31) * 8), !((w >> 5 & 31) * 8), (w >> 10 & w & 31) * 8, (w >> 15 & w >> 5 & 31) * 8],
            check: self.mask >> 1 & 1,
            force: (self.mask & 1) << 15,
        }
    }

    fn draw_polygon(&mut self) {
        let w = self.words;
        let c = w[0] >> 24;
        let (shade, quad, tex) = (c & 16 != 0, c & 8 != 0, c & 4 != 0);
        let mut v = [Vertex::default(); 4];
        let (mut i, mut palette) = (0, 0);
        for (k, v) in v.iter_mut().enumerate().take(3 + quad as usize) {
            let color = if shade || k == 0 { i += 1; w[i - 1] } else { w[0] };
            let p = w[i];
            i += 1;
            let mut t = 0;
            if tex {
                t = w[i];
                i += 1;
                if k == 0 { palette = t }
                if k == 1 { self.page = self.page & !0x9FF | t >> 16 & 0x9FF }
            }
            *v = Vertex::new(p, color, t);
            v.x += self.offset[0];
            v.y += self.offset[1];
        }
        let raw = tex && c & 1 != 0;
        let flags = if tex { TEX } else { 0 } | if shade { SHADE } else { 0 } | if c & 2 != 0 { SEMI } else { 0 } | if raw { RAW } else { 0 }
            | if self.page >> 9 & 1 != 0 && (shade || tex) && !raw { DITHER } else { 0 };
        let mut b = self.brush(palette);
        let mut n = b.triangle(flags, v[0], v[1], v[2]);
        if quad { n += b.triangle(flags, v[1], v[2], v[3]) }
        self.cost += n * if tex || shade { 9 } else { 5 } / 8 + if quad { 60 } else { 40 } + if shade { 90 } else { 0 } + if tex { 60 } else { 0 };
    }

    fn draw_line(&mut self) {
        let w = self.words;
        let (c, shade) = (w[0] >> 24, w[0] >> 28 & 1 != 0);
        let mut a = Vertex::new(w[1], w[0], 0);
        let mut b = if shade { Vertex::new(w[3], w[2], 0) } else { Vertex::new(w[2], w[0], 0) };
        for v in [&mut a, &mut b] { (v.x, v.y) = (v.x + self.offset[0], v.y + self.offset[1]) }
        let flags = if shade { SHADE } else { 0 } | if c & 2 != 0 { SEMI } else { 0 } | if self.page >> 9 & 1 != 0 { DITHER } else { 0 };
        self.cost += 60 + self.brush(0).line(flags, a, b);
    }

    fn draw_rectangle(&mut self) {
        let w = self.words;
        let (c, flip) = (w[0] >> 24, self.page >> 12);
        let tex = c & 4 != 0;
        let mut v = Vertex::new(w[1], w[0], if tex { w[2] } else { 0 });
        (v.x, v.y) = (sign11((v.x + self.offset[0]) as u32), sign11((v.y + self.offset[1]) as u32));
        let size = match c >> 3 & 3 {
            0 => { let s = w[2 + tex as usize] as i32; [s & 1023, s >> 16 & 511] }
            1 => [1, 1],
            2 => [8, 8],
            _ => [16, 16],
        };
        let flags = if tex { TEX } else { 0 } | if c & 2 != 0 { SEMI } else { 0 } | if tex && c & 1 != 0 { RAW } else { 0 };
        self.cost += 30 + self.brush(w[2]).rectangle(flags, v, size, flip);
    }

    // --- Image montrée ---

    /// Remplit l'image ; rend sa taille et la forme de ses pixels.
    pub fn show(&self, out: &mut Vec<[u8; 4]>) -> (usize, usize, f64) {
        let dots = self.dots() as i32;
        let (twice, pal) = (self.interlaced() as usize, self.pal());
        let lines = if pal { 256 } else { 240 };
        let (w, h) = ((2560 / dots as usize) & !1, lines << twice);
        out.clear();
        out.resize(w * h, [0, 0, 0, 255]);
        let aspect = 4.0 / 3.0 * h as f64 / w as f64;
        if self.off { return (w, h, aspect) }
        // L'image d'un jeu n'occupe pas toujours tout l'écran : on la centre en largeur.
        let [x0, x1] = self.range_x.map(|v| v as i32);
        let wide = (((x1 - x0) / dots + 2) & !3).clamp(0, 1024) as usize;
        let shift = (wide as i32 - w as i32) / 2;
        let tall = (self.range_y[1] as i32 - self.range_y[0] as i32).clamp(0, 314);
        let top = self.range_y[0] as i32 - if pal { 35 } else { 16 };
        let top = if tall <= lines as i32 { top.clamp(0, lines as i32 - tall) } else { top.clamp(lines as i32 - tall, 0) };
        let deep = self.mode >> 4 & 1 != 0;
        let c5 = |v: u16| { let v = v as u8 & 31; v << 3 | v >> 2 };
        for y in 0..(tall as usize) << twice {
            let oy = y as i32 + (top << twice);
            if !(0..h as i32).contains(&oy) { continue }
            let row = (self.start[1] as usize + y & 511) * W;
            let src = &self.vram[row..row + W];
            let dst = &mut out[oy as usize * w..(oy as usize + 1) * w];
            for (x, d) in dst.iter_mut().enumerate() {
                let sx = x as i32 + shift;
                if !(0..wide as i32).contains(&sx) { continue }
                let sx = sx as usize;
                *d = if deep {
                    let at = self.start[0] as usize * 2 + sx * 3;
                    let b = |i: usize| (src[(at + i >> 1) & 1023] >> ((at + i & 1) * 8)) as u8;
                    [b(0), b(1), b(2), 255]
                } else {
                    let p = src[self.start[0] as usize + sx & 1023];
                    [c5(p), c5(p >> 5), c5(p >> 10), 255]
                };
            }
        }
        (w, h, aspect)
    }
}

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
        match $f { $( $n => pick!(@ $s $m $n $a), )* _ => unreachable!() }
    };
    (@ $s:ident $m:ident $n:literal ( $($a:expr),* )) => { $s.$m::<$n>($($a),*) };
}

impl Brush<'_> {
    #[inline(always)]
    fn texel(&self, u: i32, v: i32) -> u16 {
        let u = (u & self.window[0] | self.window[2]) & 255;
        let v = (v & self.window[1] | self.window[3]) & 255;
        let row = ((v + self.page[1]) as usize & 511) * W;
        let at = |x: i32| self.vram[(row + ((self.page[0] + x) as usize & 1023)) & (SIZE - 1)];
        let color = |i: u16| self.vram[(self.palette[1] + (self.palette[0] + i as usize & 1023)) & (SIZE - 1)];
        match self.depth {
            0 => color(at(u >> 2) >> ((u & 3) * 4) & 15),
            1 => color(at(u >> 1) >> ((u & 1) * 8) & 255),
            _ => at(u),
        }
    }

    #[inline(always)]
    fn plot<const F: u32>(&mut self, x: i32, y: i32, c: [i32; 3], u: i32, v: i32) {
        let at = (y as usize * W + x as usize) & (SIZE - 1);
        let (mut force, mut semi) = (self.force, F & SEMI != 0);
        let c = if F & TEX != 0 {
            let t = self.texel(u, v);
            if t == 0 { return }
            semi &= t >> 15 != 0;
            force |= t & 0x8000;
            if F & RAW != 0 {
                return self.put(at, t as u32 & 0x7FFF, semi, force);
            }
            let t = t as i32;
            [(t & 31) * c[0] >> 4, (t >> 5 & 31) * c[1] >> 4, (t >> 10 & 31) * c[2] >> 4]
        } else {
            c
        };
        let c = if F & DITHER != 0 { let d = DITHERS[y as usize & 3][x as usize & 3]; c.map(|c| (c + d).clamp(0, 255) as u32) } else if F & TEX != 0 { c.map(|c| c.min(255) as u32) } else { c.map(|c| c as u32 & 255) };
        self.put(at, c[0] >> 3 | c[1] >> 3 << 5 | c[2] >> 3 << 10, semi, force);
    }
    #[inline(always)]
    fn put(&mut self, at: usize, c: u32, semi: bool, force: u16) {
        let p = &mut self.vram[at];
        if *p >> 15 & self.check != 0 { return }
        let c = if semi { blend(self.blend, c | 0x8000, *p as u32) } else { c };
        *p = c as u16 & 0x7FFF | force;
    }

    fn triangle(&mut self, flags: u32, a: Vertex, b: Vertex, c: Vertex) -> u64 {
        // Tables d'aiguillage : une version par combinaison utile.
        pick!(flags, self.fill_triangle(a, b, c), 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31)
    }
    fn fill_triangle<const F: u32>(&mut self, a: Vertex, b: Vertex, c: Vertex) -> u64 {
        let (min_x, max_x) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
        let (min_y, max_y) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        if max_x - min_x >= 1024 || max_y - min_y >= 512 { return 0 }
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if area == 0 || max_x < self.area[0] || min_x > self.area[2] || max_y < self.area[1] || min_y > self.area[3] { return 0 }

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
        let mut n = 0;
        for (from, to, short) in [(t.y, m.y, edge(t, m)), (m.y, l.y, edge(m, l))] {
            for y in from.max(self.area[1])..to.min(self.area[3] + 1) {
                if self.skip == Some(y & 1) { continue }
                let (mut x0, mut x1) = (at(short, y), at(long, y));
                if !left { std::mem::swap(&mut x0, &mut x1) }
                let (x0, x1) = (x0.max(self.area[0]), x1.min(self.area[2] + 1));
                if x0 >= x1 { continue }
                n += (x1 - x0) as u64;
                let (gx, gy) = (x0 - base.x, y - base.y);
                let start = |k: i32, d: [i32; 2]| ((k << 12) + (1 << 11)).wrapping_add(d[0].wrapping_mul(gx)).wrapping_add(d[1].wrapping_mul(gy));
                let mut c: [i32; 3] = std::array::from_fn(|i| if F & SHADE != 0 { start(base.c[i], dc[i]) } else { base.c[i] << 12 });
                let (mut u, mut v) = (start(base.u, du), start(base.v, dv));
                let y = y & 511;
                for x in x0..x1 {
                    let k = if F & SHADE != 0 { c.map(|c| (c >> 12).clamp(0, 255)) } else { base.c };
                    self.plot::<F>(x, y, k, u >> 12, v >> 12);
                    if F & SHADE != 0 { for i in 0..3 { c[i] = c[i].wrapping_add(dc[i][0]) } }
                    if F & TEX != 0 { (u, v) = (u.wrapping_add(du[0]), v.wrapping_add(dv[0])) }
                }
            }
        }
        n
    }

    fn rectangle(&mut self, flags: u32, v: Vertex, size: [i32; 2], flip: u32) -> u64 {
        pick!(flags, self.fill_rectangle(v, size, flip), 0 1 4 5 9 13)
    }
    fn fill_rectangle<const F: u32>(&mut self, p: Vertex, size: [i32; 2], flip: u32) -> u64 {
        let (x0, x1) = (p.x.max(self.area[0]), (p.x + size[0]).min(self.area[2] + 1));
        let (y0, y1) = (p.y.max(self.area[1]), (p.y + size[1]).min(self.area[3] + 1));
        if x0 >= x1 || y0 >= y1 { return 0 }
        let (u, du) = if flip & 1 != 0 { (p.u | 1, -1) } else { (p.u, 1) };
        let dv = if flip & 2 != 0 { -1 } else { 1 };
        for y in y0..y1 {
            if self.skip == Some(y & 1) { continue }
            let v = p.v + (y - p.y) * dv;
            for x in x0..x1 { self.plot::<F>(x, y & 511, p.c, u + (x - p.x) * du, v) }
        }
        ((x1 - x0) * (y1 - y0)) as u64 * 5 / 8
    }

    fn line(&mut self, flags: u32, a: Vertex, b: Vertex) -> u64 {
        pick!(flags, self.trace(a, b), 0 2 4 6 16 18 20 22)
    }
    fn trace<const F: u32>(&mut self, a: Vertex, b: Vertex) -> u64 {
        let (a, b) = if a.x > b.x || a.x == b.x && a.y > b.y { (b, a) } else { (a, b) };
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        if dx >= 1024 || dy.abs() >= 512 { return 0 }
        let steps = dx.max(dy.abs());
        let slope = |d: i32| { let v = (d as i64) << 32; if steps == 0 { 0 } else { v / steps as i64 + (v % steps as i64).signum() } };
        let (sx, sy) = (slope(dx), slope(dy));
        let mut x = ((a.x as i64) << 32) + (1 << 31) - 1024;
        let mut y = ((a.y as i64) << 32) + (1 << 31) - if sy < 0 { 1024 } else { 0 };
        let mut c = a.c.map(|c| (c << 12) + (1 << 11));
        let dc: [i32; 3] = std::array::from_fn(|i| if steps == 0 { 0 } else { ((b.c[i] - a.c[i]) << 12) / steps });
        for _ in 0..=steps {
            let (px, py) = ((x >> 32) as i32, (y >> 32) as i32);
            if px >= self.area[0] && px <= self.area[2] && py >= self.area[1] && py <= self.area[3] && self.skip != Some(py & 1) {
                self.plot::<F>(px, py & 511, if F & SHADE != 0 { c.map(|c| (c >> 12).clamp(0, 255)) } else { a.c }, 0, 0);
            }
            (x, y) = (x + sx, y + sy);
            for i in 0..3 { c[i] += dc[i] }
        }
        steps as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu() -> Gpu {
        let mut g = Gpu::new(false);
        for v in [0xE300_0000, 0xE407_FFFF] { g.gp0(v) }
        g
    }
    fn count(g: &Gpu, c: u16) -> usize { g.vram.iter().filter(|p| **p == c).count() }

    #[test]
    fn two_triangles_share_their_edge() {
        let mut g = gpu();
        // Un carré de 10 en deux moitiés, additionnées : aucun point n'est peint deux fois.
        g.gp0(0xE100_0020);
        for v in [0x2A08_0808, 0, 10, 10 << 16, 10 << 16 | 10] { g.gp0(v) }
        assert_eq!(count(&g, 1 | 1 << 5 | 1 << 10), 100);
    }

    #[test]
    fn pictures_go_in_and_out() {
        let mut g = gpu();
        for v in [0xA000_0000, 5 << 16 | 1022, 1 << 16 | 3, 0x2222_1111, 0x3333] { g.gp0(v) }
        for v in [0xC000_0000, 5 << 16 | 1022, 1 << 16 | 3] { g.gp0(v) }
        assert_eq!((g.read(), g.read()), (0x2222_1111, 0x3333));
        assert_eq!(g.vram[5 * W], 0x3333);
    }

    #[test]
    fn a_broken_line_stops_at_its_mark() {
        let mut g = gpu();
        for v in [0x48FF_FFFF, 0, 4, 4 << 16 | 4, 0x5555_5555] { g.gp0(v) }
        assert_eq!((count(&g, 0x7FFF), g.len), (9, 0));
    }
}
