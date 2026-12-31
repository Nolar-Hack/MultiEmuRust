//! Puce graphique : reçoit des ordres de dessin, les trace dans sa mémoire,
//! et en montre une partie à l'écran.

use crate::draw::{BARE, Brush, DITHER, Exact, Look, Painter, RAW, SEMI, SHADE, TEX, Vertex, W};
use emu_core::persist;

/// Horloge de la puce, en NTSC et en PAL.
const CLOCKS: [f64; 2] = [53_693_175.0, 53_203_425.0];

impl Vertex {
    fn new(p: u32, c: u32, t: u32) -> Self {
        Self { x: sign11(p), y: sign11(p >> 16), c: [c as i32 & 255, c as i32 >> 8 & 255, c as i32 >> 16 & 255], u: t as i32 & 255, v: t as i32 >> 8 & 255 }
    }
}
fn sign11(v: u32) -> i32 {
    (v << 21) as i32 >> 21
}

/// Positions que vient de calculer la géométrie, avant leur arrondi au point entier.
/// Un tracé retrouve la sienne par cet arrondi, qui lui sert de nom.
///
/// Plusieurs points peuvent tomber au même endroit, devant et derrière : on garde les derniers, et
/// chaque forme prend ceux dont les distances vont ensemble.
pub struct Positions {
    pub on: bool,
    list: Vec<[(u32, u32, [f32; 3]); WAYS]>,
    image: u32,
}
const WAYS: usize = 4;
const SLOTS: usize = 0x4000;

impl Positions {
    fn new() -> Self { Self { on: false, list: vec![], image: 0 } }
    fn slot(key: u32) -> usize { (key.wrapping_mul(0x9E37_79B1) >> 18) as usize }
    pub fn add(&mut self, at: u32, p: [f32; 3]) {
        if self.list.is_empty() { self.list = vec![[(!0, 0, [0.0; 3]); WAYS]; SLOTS] }
        let key = at & 0x07FF_07FF;
        let s = &mut self.list[Self::slot(key)];
        // Le même point recalculé remplace l'ancien.
        let old = s.iter().position(|e| e.0 == key && (e.2[2] - p[2]).abs() < p[2] * 0.02).unwrap_or(WAYS - 1);
        s[..=old].rotate_right(1);
        s[0] = (key, self.image + 6, p);
    }
    fn near(&self, at: u32) -> impl Iterator<Item = [f32; 3]> + '_ {
        let key = at & 0x07FF_07FF;
        self.list.get(Self::slot(key)).into_iter().flatten().filter(move |e| e.0 == key && e.1 >= self.image).map(|e| e.2)
    }
    /// Les positions exactes d'une forme. Un ou deux sommets peuvent manquer : le jeu a coupé la
    /// forme lui-même au bord de l'écran. Ils prennent le milieu de leur point, sans distance.
    fn find(&self, at: &[u32]) -> Option<[[f32; 3]; 4]> {
        let gap = |a: f32, b: f32| if a > b { a / b } else { b / a };
        let n = at.len();
        // Un rectangle bien droit est presque toujours un dessin à plat.
        let same = |a: usize, b: usize, k: u32| at[a] >> k & 0x7FF == at[b] >> k & 0x7FF;
        let flat = n == 4 && same(0, 1, 16) && same(2, 3, 16) && same(0, 2, 0) && same(1, 3, 0);
        let least = if flat { n } else { 2 };
        let mut best: Option<(usize, f32, [[f32; 3]; 4])> = None;
        for lead in 0..=n - least {
            for first in self.near(at[lead]) {
                let (mut out, mut sum, mut found) = ([first; 4], 0.0, 0);
                for (o, p) in out.iter_mut().zip(at) {
                    let close = self.near(*p).map(|e| (gap(e[2], first[2]), e)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|c| c.0 < 8.0);
                    if let Some((g, e)) = close { (*o, sum, found) = (e, sum + g, found + 1) } else { *o = [sign11(*p) as f32 + 0.5, sign11(*p >> 16) as f32 + 0.5, 0.0] }
                }
                if found >= least && best.is_none_or(|b| found > b.0 || found == b.0 && sum < b.1 - 0.001) { best = Some((found, sum, out)) }
            }
            if best.is_some_and(|b| b.0 == n) { break }
        }
        best.map(|b| b.2)
    }
}

pub struct Gpu {
    pub art: Painter,
    pub exact: Positions,
    /// Points reçus d'une image pas encore complète, et combien sont déjà passés.
    incoming: Vec<u16>,
    /// Reste d'images où l'écran garde la taille fine, même sans rien de fin à montrer.
    fine_for: u8,
    /// Taille de l'image fine montrée la dernière fois, pour demander la prochaine d'avance.
    next: Option<[u32; 2]>,
    /// Image élargie : la géométrie montre plus de décor sur les côtés.
    pub wide: bool,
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
persist!(Gpu { art, words, len, need, poly, copy, rect, page, window, area, offset, mask, off, dma, start, range_x, range_y, mode, irq, raised, latch, line, field, vblank, cost, busy });

pub const PLAIN: Look = Look { scale: 1, smooth_colors: false, smooth_textures: false, straight: false, half: false, chip: false };

impl Gpu {
    pub fn new(pal: bool) -> Self {
        Self {
            art: Painter::new(PLAIN), exact: Positions::new(), incoming: vec![], fine_for: 0, next: None, wide: false, words: [0; 16], len: 0, need: 0, poly: false, copy: 0, rect: [0; 6], page: 0, window: 0, area: [0; 4], offset: [0; 2], mask: 0,
            off: true, dma: 0, start: [0; 2], range_x: [0x200, 0xC00], range_y: [0x10, 0x100], mode: (pal as u32) << 3, irq: false, raised: false, latch: 0,
            line: 0, field: false, vblank: true, cost: 0, busy: 0,
        }
    }

    // --- Rythme de l'écran ---

    pub fn pal(&self) -> bool { self.mode >> 3 & 1 != 0 }
    pub fn interlaced(&self) -> bool { self.mode & 0x24 == 0x24 }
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
                self.deliver();
                let art = std::mem::replace(&mut self.art, Painter::idle());
                let exact = std::mem::replace(&mut self.exact, Positions::new());
                let (line, field, vblank, wide) = (self.line, self.field, self.vblank, self.wide);
                *self = Self { art, exact, line, field, vblank, wide, ..Self::new(false) };
            }
            1 => { self.deliver(); (self.len, self.need, self.poly, self.copy) = (0, 0, false, 0) }
            2 => self.irq = false,
            3 => self.off = v & 1 != 0,
            4 => self.dma = v & 3,
            5 => {
                self.start = [v & 0x3FE, v >> 10 & 0x1FF];
                // Le jeu vient de choisir l'image à montrer : la puce peut déjà la préparer.
                if let Some([w, h]) = self.next { self.art.ask([self.start[0], self.start[1], w, h]) }
            }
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
            self.art.wait();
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
        self.art.mem.get(at) as u32
    }
    #[inline(always)]
    fn pixel_in(&mut self, v: u16) {
        self.incoming.push(v);
        self.at();
        if self.copy == 0 { self.deliver() }
    }
    /// Range en mémoire les points reçus.
    pub fn deliver(&mut self) {
        if self.incoming.is_empty() { return }
        let [x, y, w, h, px, py] = self.rect;
        // Tout est arrivé : la position est revenue au début d'une ligne au-delà de la dernière.
        let end = (py * w + px) as usize;
        let data = std::mem::take(&mut self.incoming);
        self.art.upload([x, y, w, h], end - data.len(), data, self.mask);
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
                self.art.copy([sx, sy], [dx, dy], [tw, th], self.mask);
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
        if w > 0 && h > 0 { self.art.fill(x, y, w, h, color, skip) }
        self.cost += (w * h / 12 + h * 3 + 10) as u64;
    }

    // --- Tracés ---

    fn brush(&self, palette: u32) -> Brush {
        let (skip, page, w) = (self.skip(), self.page, self.window as i32);
        Brush {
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
        let mut at = [0; 4];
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
            at[k] = p;
        }
        let exact = if self.exact.on { self.exact.find(&at[..3 + quad as usize]) } else { None }
            .map(|e| e.map(|e| [e[0] + self.offset[0] as f32, e[1] + self.offset[1] as f32, e[2]]));
        let raw = tex && c & 1 != 0;
        let flags = if tex { TEX } else { 0 } | if shade { SHADE } else { 0 } | if c & 2 != 0 { SEMI } else { 0 } | if raw { RAW } else { 0 }
            | if self.page >> 9 & 1 != 0 && (shade || tex) && !raw { DITHER } else { 0 };
        let b = self.brush(palette);
        let trio = |i: usize| -> Exact { exact.map(|e| [e[i], e[i + 1], e[i + 2]]) };
        let mut n = self.triangle(b, flags, [v[0], v[1], v[2]], trio(0));
        if quad { n += self.triangle(b, flags, [v[1], v[2], v[3]], trio(1)) }
        self.cost += n * if tex || shade { 9 } else { 5 } / 8 + if quad { 60 } else { 40 } + if shade { 90 } else { 0 } + if tex { 60 } else { 0 };
    }

    /// Confie un triangle à l'équipe ; rend le nombre de points qu'il couvre, à peu près.
    fn triangle(&mut self, brush: Brush, flags: u32, v: [Vertex; 3], exact: Exact) -> u64 {
        let [a, b, c] = v;
        let (min_x, max_x) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
        let (min_y, max_y) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        if max_x - min_x >= 1024 || max_y - min_y >= 512 { return 0 }
        let area = ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).unsigned_abs() as u64;
        let [x0, y0, x1, y1] = brush.area;
        if area == 0 || max_x < x0 || min_x > x1 || max_y < y0 || min_y > y1 || x0 > x1 || y0 > y1 { return 0 }
        self.art.triangle(brush, flags, v, exact, [min_x, min_y, max_x, max_y]);
        let seen = (max_x.min(x1) - min_x.max(x0) + 1) as u64 * (max_y.min(y1) - min_y.max(y0) + 1) as u64;
        area * seen / (2 * (max_x - min_x + 1) as u64 * (max_y - min_y + 1) as u64) >> brush.skip.is_some() as u32
    }

    fn draw_line(&mut self) {
        let w = self.words;
        let (c, shade) = (w[0] >> 24, w[0] >> 28 & 1 != 0);
        let mut a = Vertex::new(w[1], w[0], 0);
        let mut b = if shade { Vertex::new(w[3], w[2], 0) } else { Vertex::new(w[2], w[0], 0) };
        for v in [&mut a, &mut b] { (v.x, v.y) = (v.x + self.offset[0], v.y + self.offset[1]) }
        let flags = if shade { SHADE } else { 0 } | if c & 2 != 0 { SEMI } else { 0 } | if self.page >> 9 & 1 != 0 { DITHER } else { 0 };
        let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        if dx >= 1024 || dy >= 512 { return }
        let brush = self.brush(0);
        self.art.line(brush, flags, a, b);
        self.cost += 60 + dx.max(dy) as u64;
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
        let brush = self.brush(w[2]);
        let [x0, y0, x1, y1] = brush.area;
        let (tw, th) = ((v.x + size[0]).min(x1 + 1) - v.x.max(x0), (v.y + size[1]).min(y1 + 1) - v.y.max(y0));
        self.cost += 30;
        if tw <= 0 || th <= 0 { return }
        self.art.rectangle(brush, flags, v, size, flip);
        self.cost += (tw * th) as u64 * 5 / 8;
    }

    // --- Image montrée ---

    /// Remplit l'image ; rend sa taille et la forme de ses pixels.
    pub fn show(&mut self, since: std::time::Instant, out: &mut Vec<[u8; 4]>) -> (usize, usize, f64) {
        self.exact.image += 1;
        let dots = self.dots() as i32;
        let (twice, pal) = (self.interlaced() as usize, self.pal());
        let lines = if pal { 256 } else { 240 };
        let (w, h) = ((2560 / dots as usize) & !1, lines << twice);
        let aspect = 4.0 / 3.0 * h as f64 / w as f64 * if self.wide { 4.0 / 3.0 } else { 1.0 };
        // L'image d'un jeu n'occupe pas toujours tout l'écran : on la centre en largeur.
        let [x0, x1] = self.range_x.map(|v| v as i32);
        let wide = (((x1 - x0) / dots + 2) & !3).clamp(0, 1024) as usize;
        let shift = (wide as i32 - w as i32) / 2;
        let tall = (self.range_y[1] as i32 - self.range_y[0] as i32).clamp(0, 314);
        let top = self.range_y[0] as i32 - if pal { 35 } else { 16 };
        let top = if tall <= lines as i32 { top.clamp(0, lines as i32 - tall) } else { top.clamp(lines as i32 - tall, 0) };
        self.next = None;
        let deep = self.mode >> 4 & 1 != 0;
        let c5 = |v: u16| { let v = v as u8 & 31; v << 3 | v >> 2 };
        let rows = (0..(tall as usize) << twice).map(|y| (y as i32 + (top << twice), self.start[1] as usize + y & 511)).filter(|r| (0..h as i32).contains(&r.0));
        let (x, y, lines) = (self.start[0] as i32, self.start[1] as i32, tall << twice);
        self.art.rescue();
        self.art.settle(x, y, if deep { wide as i32 * 3 / 2 + 2 } else { wide as i32 }, lines);
        // Une vidéo ou un dessin fixe n'ont rien de plus fin à montrer.
        let s = self.art.look().scale as usize;
        let seen = |y: usize| (0..w.min(wide).div_ceil(16)).any(|x| self.art.fine[y / 16] >> ((self.start[0] as usize / 16 + x) & 63) & 1 != 0);
        if s > 1 && !deep && !self.off && rows.clone().step_by(8).any(|r| seen(r.1)) { self.fine_for = 30 } else { self.fine_for = self.fine_for.saturating_sub(1) }
        let s = if self.fine_for > 0 { s } else { 1 };
        let from = shift.max(0) as usize..(w as i32 + shift).min(wide as i32).max(0) as usize;
        // Remettre du noir partout ne sert que si l'image ne couvre pas tout.
        if self.off || out.len() != w * h * s * s || from.len() != w || rows.clone().count() != h {
            out.clear();
            out.resize(w * h * s * s, [0, 0, 0, 255]);
        }
        if self.off { return (w * s, h * s, aspect) }
        if s > 1 && !deep && self.art.chip.is_some() {
            let view = [x as u32, y as u32, wide as u32, lines as u32];
            self.art.ask(view);
            self.next = Some([view[2], view[3]]);
            if let Some(c) = &mut self.art.chip {
                let at = (from.start as i32 - shift) as usize * s;
                let first = (top << twice) * s as i32;
                if let Some(post) = c.take(since, view) {
                    // Le plus souvent l'image remplit l'écran, et se prend telle quelle.
                    if at == 0 && first == 0 && from == (0..w) && (wide, lines as usize) == (w, h) { post.give(out) }
                    else {
                        for (y, src) in post.lines().enumerate() {
                            let y = y as i32 + first;
                            if (0..(h * s) as i32).contains(&y) && !from.is_empty() { out[y as usize * w * s + at..][..from.len() * s].copy_from_slice(&src[from.start * s..from.end * s]) }
                        }
                    }
                }
            }
            return (w * s, h * s, aspect);
        }
        let mem = &self.art.mem;
        // Au bord de l'image, ce qui suit en mémoire n'a rien à voir avec elle.
        let part = |at: i32, n: i32, size: i32| if at + n > size { [0, size as usize * s] } else { [at as usize * s, (at + n) as usize * s] };
        let view = [part(x, wide as i32, W as i32), part(y, lines, 512)];
        for (oy, row) in rows {
            for r in 0..s {
                let dst = &mut out[(oy as usize * s + r) * w * s..][..w * s];
                let dst = &mut dst[(from.start as i32 - shift) as usize * s..];
                if deep {
                    for (sx, d) in from.clone().zip(dst.chunks_exact_mut(s)) {
                        let at = self.start[0] as usize * 2 + sx * 3;
                        let b = |i: usize| (mem.get(row * W + ((at + i >> 1) & 1023)) >> ((at + i & 1) * 8)) as u8;
                        d.fill([b(0), b(1), b(2), 255]);
                    }
                } else if s == 1 {
                    for (sx, d) in from.clone().zip(dst) {
                        let p = mem.get(row * W + (self.start[0] as usize + sx & 1023));
                        *d = [c5(p), c5(p >> 5), c5(p >> 10), 255];
                    }
                } else {
                    let fine = self.art.fine[row / 16];
                    // Par morceaux de seize pixels au plus : chacun est entièrement fin, ou pas du tout.
                    let mut sx = from.start;
                    while sx < from.end {
                        let x = self.start[0] as usize + sx & 1023;
                        let n = (16 - x % 16).min(from.end - sx);
                        let d = &mut dst[(sx - from.start) * s..][..n * s];
                        if fine >> (x / 16) & 1 != 0 {
                            let from = mem.still(row * s + r, x * s..(x + n) * s);
                            for (d, p) in d.iter_mut().zip(from) { *d = (p | 0xFF00_0000).to_le_bytes() }
                            let bare = from.iter().map(|p| p & BARE).sum::<u32>();
                            if bare != 0 { mend(mem, &self.art.fine, view, [x * s, row * s + r], s, bare as usize == BARE as usize * from.len(), d) }
                        } else {
                            for (k, d) in d.chunks_exact_mut(s).enumerate() { let p = mem.get(row * W + x + k); d.fill([c5(p), c5(p >> 5), c5(p >> 10), 255]) }
                        }
                        sx += n;
                    }
                }
            }
        }
        (w * s, h * s, aspect)
    }
}

/// En plus fin, deux morceaux de décor qui se touchaient peuvent laisser un trou entre eux, plus
/// mince qu'un point d'origine. La couleur d'à côté le bouche.
/// `view` : la partie montrée, en colonnes et en lignes ; rien au-dehors ne compte.
fn mend(mem: &crate::draw::Vram, fine: &[u64; 32], view: [[usize; 2]; 2], [x, y]: [usize; 2], s: usize, empty: bool, out: &mut [[u8; 4]]) {
    let at = |x: usize, y: usize| -> u32 {
        let y = y % (512 * s);
        let x = x % (crate::draw::W * s);
        if !(view[0][0]..view[0][1]).contains(&x) || !(view[1][0]..view[1][1]).contains(&y) || fine[y / s / 16] >> (x / s / 16) & 1 == 0 { BARE } else { mem.fine_row(y)[x].load(std::sync::atomic::Ordering::Relaxed) }
    };
    let (w, h) = (crate::draw::W * s, 512 * s);
    // Tout ce morceau est vide : le plus souvent parce qu'il n'y a rien là, et un seul point le dit.
    let mid = x + out.len() / 2;
    if empty && !(1..s + 2).any(|k| at(mid, y + k) & BARE == 0) && !(1..s + 2).any(|k| at(mid, y + h - k) & BARE == 0) { return }
    for (i, d) in out.iter_mut().enumerate() {
        let x = x + i;
        let own = at(x, y);
        if own & BARE == 0 { continue }
        // Dessiné de part et d'autre, à moins d'un point d'origine ? Un peu plus si l'image d'origine, elle, est peinte là.
        let painted = crate::draw::expand(mem.get(y % h / s * crate::draw::W + x / s % crate::draw::W)) & 0xFF_FFFF != own & 0xFF_FFFF;
        let s = if painted { s + 2 } else { s };
        let near = |step: &dyn Fn(usize, bool) -> u32| {
            let a = (1..s).find(|k| step(*k, false) & BARE == 0)?;
            (1..=s - a).any(|k| step(k, true) & BARE == 0).then(|| step(a, false))
        };
        let c = near(&|k, more| at(x, if more { y + k } else { y + h - k })).or_else(|| near(&|k, more| at(if more { x + k } else { x + w - k }, y)));
        if let Some(c) = c { *d = (c | 0xFF00_0000).to_le_bytes() }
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
    fn count(g: &mut Gpu, c: u16) -> usize { g.art.dump().iter().filter(|p| **p == c).count() }

    #[test]
    fn thin_holes_are_mended() {
        let mut g = Gpu::new(false);
        g.art.restyle(Look { scale: 2, ..PLAIN });
        for v in [0xE300_0000, 0xE407_FFFF, 0x0200_0000, 0, 16 << 16 | 64] { g.gp0(v) }
        // Deux bandes séparées d'un demi-point, puis d'un point entier : seule la première fente est un défaut.
        g.art.wait();
        let v = &g.art.mem;
        for (y, x) in (0..32).flat_map(|y| (0..64).map(move |x| (y, x))) { if ![7, 20, 21].contains(&y) { v.fine_row(y)[x].store(0xFF, std::sync::atomic::Ordering::Relaxed) } }
        let look = |y: usize| { let mut o = [[0u8; 4]; 32]; mend(v, &g.art.fine, [[0, 2048], [0, 1024]], [0, y], 2, true, &mut o); o[5][0] };
        assert_eq!([look(7), look(20), look(21)], [255, 0, 0]);
    }

    #[test]
    fn two_triangles_share_their_edge() {
        let mut g = gpu();
        // Un carré de 10 en deux moitiés, additionnées : aucun point n'est peint deux fois.
        g.gp0(0xE100_0020);
        for v in [0x2A08_0808, 0, 10, 10 << 16, 10 << 16 | 10] { g.gp0(v) }
        assert_eq!(count(&mut g, 1 | 1 << 5 | 1 << 10), 100);
    }

    #[test]
    fn pictures_go_in_and_out() {
        let mut g = gpu();
        for v in [0xA000_0000, 5 << 16 | 1022, 1 << 16 | 3, 0x2222_1111, 0x3333] { g.gp0(v) }
        for v in [0xC000_0000, 5 << 16 | 1022, 1 << 16 | 3] { g.gp0(v) }
        assert_eq!((g.read(), g.read()), (0x2222_1111, 0x3333));
        assert_eq!(g.art.mem.get(5 * W), 0x3333);
    }

    #[test]
    fn a_broken_line_stops_at_its_mark() {
        let mut g = gpu();
        for v in [0x48FF_FFFF, 0, 4, 4 << 16 | 4, 0x5555_5555] { g.gp0(v) }
        assert_eq!((count(&mut g, 0x7FFF), g.len), (9, 0));
    }
}
